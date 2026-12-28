//! Map tiles from OpenStreetMap. A tile is fetched on a worker thread the
//! first time it is shown, and kept in memory as a texture while it is
//! being looked at. It is also kept on disk for as long as the server says
//! (a week when it says nothing, as its tile policy asks), and deleted
//! some time after that. Nothing is fetched before it is needed on screen.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use eframe::egui;

use super::USER_AGENT;

/// The side of a tile, in pixels.
pub const TILE: f64 = 256.0;
/// Who to thank, under every map, and where that is explained.
pub const ATTRIBUTION: &str = "© OpenStreetMap contributors";
pub const COPYRIGHT: &str = "https://www.openstreetmap.org/copyright";
/// The closest zoom the tile server draws.
pub const MAX_ZOOM: u8 = 19;

/// Textures kept in memory; the ones looked at longest ago go first.
const IN_MEMORY: usize = 256;
/// Tiles waiting to be fetched; past this the oldest wish is dropped,
/// as it is likely scrolled out of sight.
const QUEUE: usize = 64;
const WORKERS: usize = 2;
/// How long a tile is kept when the server says nothing: a week.
const KEEP_SECS: i64 = 7 * 24 * 3600;
/// How long a tile gone stale stays on disk, for when there is no
/// connection, before it is deleted: 30 days.
const STALE_SECS: i64 = 30 * 24 * 3600;
/// The most all tiles may take on disk, in bytes; past it the ones that
/// go stale first are deleted.
const ON_DISK: u64 = 256 << 20;
/// The folder is tidied again after this many tiles fetched, or a day, so
/// that it stays small while the app runs for weeks.
const TIDY_TILES: usize = 500;
const TIDY_EVERY: Duration = Duration::from_secs(24 * 3600);
/// How long a tile that could not be had is left before it is tried again.
const RETRY: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct TileId {
    pub z: u8,
    pub x: u32,
    pub y: u32,
}

impl TileId {
    /// The tile one zoom out that covers this one.
    pub fn parent(self) -> Option<TileId> {
        (self.z > 0).then(|| TileId {
            z: self.z - 1,
            x: self.x / 2,
            y: self.y / 2,
        })
    }
    fn valid(self) -> bool {
        self.z <= MAX_ZOOM && self.x < 1 << self.z && self.y < 1 << self.z
    }
    fn url(self) -> String {
        format!(
            "https://tile.openstreetmap.org/{}/{}/{}.png",
            self.z, self.x, self.y
        )
    }
    /// Where the tile is kept under the cache folder.
    fn path(self, dir: &Path) -> PathBuf {
        dir.join("osm")
            .join(self.z.to_string())
            .join(self.x.to_string())
            .join(format!("{}.png", self.y))
    }
}

enum Slot {
    /// asked for, not here yet
    Waiting,
    /// here, and the frame it was last drawn in
    Ready(egui::TextureHandle, u64),
    /// could not be had, at that time
    Failed(Instant),
}

#[derive(Default)]
struct State {
    slots: HashMap<TileId, Slot>,
    /// the last one in is fetched first: it is the one just asked for
    queue: Vec<TileId>,
    started: bool,
    /// tiles fetched since the folder was tidied, and when that was
    fetched: usize,
    tidied: Option<Instant>,
}

pub struct Tiles {
    state: Mutex<State>,
    wake: Condvar,
    /// the window's context; a window opened again from the tray has a new one
    ctx: Mutex<egui::Context>,
    dir: PathBuf,
}

static TILES: OnceLock<Arc<Tiles>> = OnceLock::new();

/// The app's one set of tiles.
pub fn tiles(ctx: &egui::Context) -> Arc<Tiles> {
    TILES
        .get_or_init(|| {
            Arc::new(Tiles {
                state: Mutex::default(),
                wake: Condvar::new(),
                ctx: Mutex::new(ctx.clone()),
                dir: cache_dir(),
            })
        })
        .clone()
}

/// A window opened again: the tiles' textures belonged to the old one, so
/// they are fetched again for this one.
pub fn rebind(ctx: &egui::Context) {
    if let Some(t) = TILES.get() {
        *t.ctx.lock().unwrap_or_else(|e| e.into_inner()) = ctx.clone();
        let mut s = t.lock();
        s.slots.retain(|_, slot| matches!(slot, Slot::Waiting));
    }
}

/// Whether a tile is on its way; a picture of the app waits for it.
pub fn busy() -> bool {
    TILES.get().is_some_and(|t| {
        let s = t.lock();
        s.slots.values().any(|s| matches!(s, Slot::Waiting))
    })
}

/// With what can be fetched again: `…/katlendar/tiles`.
fn cache_dir() -> PathBuf {
    crate::model::cache_dir().join("tiles")
}

/// Deletes the tiles no longer needed, off the window's thread: those long
/// stale, and those versions before 0.1.0-beta.13 kept beside the data.
pub fn tidy() {
    crate::worker::spawn("tiles-tidy", || {
        let (old, dir) = (
            crate::model::data_path().with_file_name("tiles"),
            cache_dir(),
        );
        if old != dir {
            for tile in saved(&old) {
                tile.delete();
            }
            // these go only when nothing else is in them
            let _ = std::fs::remove_dir(old.join("osm"));
            let _ = std::fs::remove_dir(&old);
        }
        shrink(&dir, chrono::Utc::now().timestamp(), ON_DISK);
    });
}

/// A tile on disk.
struct Saved {
    path: PathBuf,
    /// when it goes stale; 0 when its note is missing
    expires: i64,
    bytes: u64,
}

impl Saved {
    /// Deletes the tile, its note, and the folders that leaves empty.
    fn delete(&self) {
        for ext in ["png", "meta", "part"] {
            let _ = std::fs::remove_file(self.path.with_extension(ext));
        }
        for dir in self.path.ancestors().skip(1).take(2) {
            let _ = std::fs::remove_dir(dir);
        }
    }
}

/// The tiles saved under `dir`: only files named as [`TileId::path`] names
/// them, and never through a link, so nothing else is ever deleted.
fn saved(dir: &Path) -> Vec<Saved> {
    fn real_dir(p: &Path) -> bool {
        std::fs::symlink_metadata(p).is_ok_and(|m| m.is_dir())
    }
    /// The folders in `dir` named by a number.
    fn numbered(dir: &Path) -> Vec<(u32, PathBuf)> {
        std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| Some((e.file_name().to_str()?.parse().ok()?, e.path())))
            .filter(|(_, p)| real_dir(p))
            .collect()
    }
    let osm = dir.join("osm");
    let mut found = Vec::new();
    if !real_dir(dir) || !real_dir(&osm) {
        return found;
    }
    for (z, zoom) in numbered(&osm) {
        for (x, column) in numbered(&zoom) {
            for e in std::fs::read_dir(column).into_iter().flatten().flatten() {
                let path = e.path();
                let y = path.file_stem().and_then(|s| s.to_str()?.parse().ok());
                let (Ok(z), Some(y)) = (u8::try_from(z), y) else {
                    continue;
                };
                let id = TileId { z, x, y };
                if !id.valid() || id.path(dir) != path {
                    continue;
                }
                let Some(meta) = e.metadata().ok().filter(|m| m.is_file()) else {
                    continue;
                };
                let expires = std::fs::read_to_string(path.with_extension("meta"))
                    .map_or(0, |m| read_meta(&m).0);
                found.push(Saved {
                    path,
                    expires,
                    bytes: meta.len(),
                });
            }
        }
    }
    found
}

/// Deletes the tiles under `dir` that went stale long before `now`, and
/// then those that go stale first until the rest take at most `most` bytes.
fn shrink(dir: &Path, now: i64, most: u64) {
    let mut tiles = saved(dir);
    tiles.sort_unstable_by_key(|t| t.expires);
    let mut left: u64 = tiles.iter().map(|t| t.bytes).sum();
    for t in tiles {
        // one with no note yet is just being written
        let stale = t.expires > 0 && t.expires.saturating_add(STALE_SECS) < now;
        if stale || left > most {
            t.delete();
            left -= t.bytes;
        }
    }
}

impl Tiles {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn ctx(&self) -> egui::Context {
        self.ctx.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// The tile's texture when it is here; else it is asked for, once.
    pub fn get(self: &Arc<Self>, id: TileId) -> Option<egui::TextureId> {
        if let Some(t) = self.peek(id) {
            return Some(t);
        }
        let mut s = self.lock();
        match s.slots.get(&id) {
            Some(Slot::Waiting | Slot::Ready(..)) => return None,
            Some(Slot::Failed(at)) if at.elapsed() < RETRY => return None,
            _ if !id.valid() => return None,
            _ => {}
        }
        s.slots.insert(id, Slot::Waiting);
        s.queue.push(id);
        if s.queue.len() > QUEUE {
            let old = s.queue.remove(0);
            s.slots.remove(&old);
        }
        self.start(s);
        None
    }

    /// Starts the workers the first time, and wakes one.
    fn start(self: &Arc<Self>, mut s: MutexGuard<'_, State>) {
        // tests ask for tiles without fetching them
        let start = !std::mem::replace(&mut s.started, true) && !cfg!(test);
        drop(s);
        if start {
            for i in 0..WORKERS {
                let me = self.clone();
                crate::worker::spawn(&format!("tiles-{i}"), move || me.work());
            }
        }
        self.wake.notify_one();
    }

    /// Whether the tile was asked for and could not be had.
    pub fn failed(&self, id: TileId) -> bool {
        matches!(self.lock().slots.get(&id), Some(Slot::Failed(_)))
    }

    /// The tile's texture when it is here, without asking for it.
    pub fn peek(&self, id: TileId) -> Option<egui::TextureId> {
        let frame = self.ctx().cumulative_frame_nr();
        match self.lock().slots.get_mut(&id) {
            Some(Slot::Ready(t, used)) => {
                *used = frame;
                Some(t.id())
            }
            _ => None,
        }
    }

    fn work(&self) {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(20)))
            .http_status_as_error(false)
            .build()
            .into();
        loop {
            let id = {
                let mut s = self.lock();
                loop {
                    if let Some(id) = s.queue.pop() {
                        break id;
                    }
                    s = self.wake.wait(s).unwrap_or_else(|e| e.into_inner());
                }
            };
            let slot = match fetch(&agent, id, &self.dir) {
                Some(img) => {
                    let name = format!("tile {}/{}/{}", id.z, id.x, id.y);
                    let ctx = self.ctx();
                    Slot::Ready(
                        ctx.load_texture(name, img, egui::TextureOptions::LINEAR),
                        ctx.cumulative_frame_nr(),
                    )
                }
                None => Slot::Failed(Instant::now()),
            };
            let mut s = self.lock();
            s.slots.insert(id, slot);
            forget_old(&mut s.slots);
            s.fetched += 1;
            let since = *s.tidied.get_or_insert_with(Instant::now);
            if s.fetched >= TIDY_TILES || since.elapsed() >= TIDY_EVERY {
                (s.fetched, s.tidied) = (0, Some(Instant::now()));
                tidy();
            }
            drop(s);
            self.ctx().request_repaint();
        }
    }
}

/// Lets go of the textures looked at longest ago, past [`IN_MEMORY`].
fn forget_old(slots: &mut HashMap<TileId, Slot>) {
    let mut ready: Vec<(u64, TileId)> = slots
        .iter()
        .filter_map(|(id, s)| match s {
            Slot::Ready(_, used) => Some((*used, *id)),
            _ => None,
        })
        .collect();
    if ready.len() <= IN_MEMORY {
        return;
    }
    ready.sort_unstable_by_key(|r| r.0);
    for (_, id) in &ready[..ready.len() - IN_MEMORY] {
        slots.remove(id);
    }
}

/// A tile from the disk while it is fresh, else from the server: asked
/// for only if changed when there is a copy, which is kept and used when
/// the server can't be reached.
fn fetch(agent: &ureq::Agent, id: TileId, dir: &Path) -> Option<egui::ColorImage> {
    let path = id.path(dir);
    let meta_path = path.with_extension("meta");
    let now = chrono::Utc::now().timestamp();
    let (expires, etag) = std::fs::read_to_string(&meta_path)
        .map(|m| read_meta(&m))
        .unwrap_or((0, None));
    let from_disk = || std::fs::read(&path).ok().and_then(|b| decode(&b));
    if expires > now {
        if let Some(img) = from_disk() {
            return Some(img);
        }
    }
    let have = path.is_file();
    let mut req = agent.get(id.url()).header("User-Agent", USER_AGENT);
    if let (true, Some(tag)) = (have, etag.as_deref()) {
        req = req.header("If-None-Match", tag);
    }
    let Ok(mut resp) = req.call() else {
        return from_disk();
    };
    let header = |k: &str| {
        resp.headers()
            .get(k)
            .and_then(|v| v.to_str().ok())
            .map(str::to_string)
    };
    let keep = expiry(
        header("cache-control").as_deref(),
        header("expires").as_deref(),
        now,
    );
    let new_tag = header("etag");
    match resp.status().as_u16() {
        200 => {
            let bytes = resp
                .body_mut()
                .with_config()
                .limit(4 << 20)
                .read_to_vec()
                .ok()?;
            let img = decode(&bytes)?;
            save(&path, &bytes, &write_meta(keep, new_tag.as_deref()));
            Some(img)
        }
        304 if have => {
            let _ = std::fs::write(
                &meta_path,
                write_meta(keep, new_tag.as_deref().or(etag.as_deref())),
            );
            from_disk()
        }
        _ => from_disk(),
    }
}

/// Writes the tile beside a note of when it goes stale. The picture goes
/// through a temporary file, so a half-written one is never read.
fn save(path: &Path, png: &[u8], meta: &str) {
    let Some(dir) = path.parent() else { return };
    if std::fs::create_dir_all(dir).is_err() {
        return;
    }
    let tmp = path.with_extension("part");
    if std::fs::write(&tmp, png).is_ok() && std::fs::rename(&tmp, path).is_ok() {
        let _ = std::fs::write(path.with_extension("meta"), meta);
    }
}

fn decode(png: &[u8]) -> Option<egui::ColorImage> {
    let img = image::load_from_memory_with_format(png, image::ImageFormat::Png)
        .ok()?
        .to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    Some(egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw()))
}

/// When a reply goes stale, in seconds since 1970: as Cache-Control's
/// max-age says, else as Expires says, else a week from `now`.
/// no-cache and no-store make it stale at once.
pub fn expiry(cache_control: Option<&str>, expires: Option<&str>, now: i64) -> i64 {
    if let Some(cc) = cache_control {
        for part in cc.split(',').map(|p| p.trim().to_ascii_lowercase()) {
            if part == "no-cache" || part == "no-store" {
                return now;
            }
            if let Some(secs) = part
                .strip_prefix("max-age=")
                .and_then(|v| v.trim_matches('"').parse::<i64>().ok())
            {
                return now + secs.max(0);
            }
        }
    }
    match expires {
        // a date that can't be read, such as "0", means stale already
        Some(e) => chrono::DateTime::parse_from_rfc2822(e.trim())
            .map(|d| d.timestamp())
            .unwrap_or(now),
        None => now + KEEP_SECS,
    }
}

/// The note kept beside a tile: when it goes stale, and its ETag.
fn write_meta(expires: i64, etag: Option<&str>) -> String {
    format!("{expires}\n{}\n", etag.unwrap_or(""))
}

fn read_meta(text: &str) -> (i64, Option<String>) {
    let mut lines = text.lines();
    let expires = lines
        .next()
        .and_then(|l| l.trim().parse().ok())
        .unwrap_or(0);
    let etag = lines
        .next()
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(str::to_string);
    (expires, etag)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn staleness_follows_the_server() {
        let now = 1_000_000;
        assert_eq!(expiry(Some("public, max-age=3600"), None, now), now + 3600);
        assert_eq!(
            expiry(
                Some("max-age=60"),
                Some("Thu, 01 Jan 1970 00:00:00 GMT"),
                now
            ),
            now + 60,
            "max-age wins over Expires"
        );
        assert_eq!(expiry(Some("no-cache"), None, now), now);
        assert_eq!(
            expiry(None, Some("Sun, 06 Nov 1994 08:49:37 GMT"), now),
            784111777
        );
        assert_eq!(expiry(None, Some("0"), now), now);
        assert_eq!(
            expiry(None, None, now),
            now + 7 * 24 * 3600,
            "a week when nothing is said"
        );
        assert_eq!(expiry(Some("public"), None, now), now + 7 * 24 * 3600);
    }

    #[test]
    fn notes_read_back() {
        assert_eq!(
            read_meta(&write_meta(42, Some("\"abc\""))),
            (42, Some("\"abc\"".into()))
        );
        assert_eq!(read_meta(&write_meta(42, None)), (42, None));
        assert_eq!(read_meta(""), (0, None));
    }

    #[test]
    fn tiles_have_a_place() {
        let t = TileId { z: 3, x: 5, y: 2 };
        assert_eq!(t.url(), "https://tile.openstreetmap.org/3/5/2.png");
        assert_eq!(t.path(Path::new("/c")), Path::new("/c/osm/3/5/2.png"));
        assert_eq!(t.parent(), Some(TileId { z: 2, x: 2, y: 1 }));
        assert_eq!(TileId { z: 0, x: 0, y: 0 }.parent(), None);
        assert!(!TileId { z: 3, x: 8, y: 0 }.valid());
        assert!(!TileId { z: 20, x: 0, y: 0 }.valid());
        assert!(USER_AGENT.starts_with("katlendar/") && USER_AGENT.contains("github.com"));
    }

    #[test]
    fn tiles_long_stale_are_deleted() {
        let dir = std::env::temp_dir().join(format!("katlendar-tiles-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let now = 100 * 24 * 3600;
        let tile = |x| TileId { z: 5, x, y: 2 }.path(&dir);
        save(&tile(1), b"png", &write_meta(now - STALE_SECS - 1, None));
        save(&tile(2), b"png", &write_meta(now - STALE_SECS + 1, None));
        save(&tile(3), b"png", &write_meta(now + 60, None));
        shrink(&dir, now, u64::MAX);
        assert!(!tile(1).exists() && !tile(1).parent().unwrap().exists());
        assert!(tile(2).exists() && tile(3).exists());
        // too many: the one that goes stale first goes
        shrink(&dir, now, 3);
        assert!(!tile(2).exists() && tile(3).exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn only_tiles_are_deleted_and_no_link_is_followed() {
        let base = std::env::temp_dir().join(format!("katlendar-own-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (dir, away) = (base.join("tiles"), base.join("away"));
        let tile = |dir: &Path, x| TileId { z: 5, x, y: 2 }.path(dir);
        save(&tile(&dir, 1), b"png", &write_meta(1, None));
        save(&tile(&away, 1), b"png", &write_meta(1, None));
        let mine = [
            dir.join("osm/5/1/holiday.png"),
            dir.join("osm/5/1/02.png"),
            dir.join("osm/5/notes.png"),
            dir.join("osm/99999/1/2.png"),
        ];
        for p in &mine {
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, "mine").unwrap();
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            symlink(away.join("osm/5/1"), dir.join("osm/5/7")).unwrap();
            symlink(&away, base.join("linked")).unwrap();
            shrink(&base.join("linked"), i64::MAX, 0);
        }
        shrink(&dir, i64::MAX, 0);
        assert!(!tile(&dir, 1).exists());
        assert!(mine.iter().all(|p| p.exists()));
        assert!(tile(&away, 1).exists());
        std::fs::remove_dir_all(&base).unwrap();
    }
}
