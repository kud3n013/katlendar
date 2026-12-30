//! Everything the app keeps, how it is saved and loaded, and the changes
//! that come in from servers.

use super::*;
use crate::strings::tr;
use chrono::{Duration, NaiveDate, NaiveDateTime};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Clone, Serialize, Deserialize)]
pub struct Data {
    pub events: Vec<Event>,
    pub tasks: Vec<Task>,
    pub calendars: Vec<Calendar>,
    #[serde(default)]
    pub lists: Vec<TaskList>,
    #[serde(default)]
    pub frames: Vec<Frame>,
    #[serde(default)]
    pub accounts: Vec<Account>,
    /// deletions waiting to be sent to a server
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub outbox: Vec<PendingDelete>,
    /// tasks a sync dropped whose blocks wait to hear what became of them
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dropped: Vec<DroppedTask>,
    /// the focus timer, and the time worked on tasks
    #[serde(default, skip_serializing_if = "crate::focus::Focus::is_new")]
    pub focus: crate::focus::Focus,
    /// settings live in config.json; this stays readable for old data files
    #[serde(default, skip_serializing)]
    pub prefs: Prefs,
    pub next_id: u64,
    /// it began with the sample, and the person has not yet said whether
    /// that goes or stays
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub examples: bool,
}

/// A folder named "<program>.home" beside the program is used as the home
/// folder when it exists, so everything can travel with the program.
fn portable_home() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let mut home = exe.into_os_string();
    home.push(".home");
    let home = PathBuf::from(home);
    home.is_dir().then_some(home)
}

/// Where the calendar and task data is kept:
/// $XDG_DATA_HOME/katlendar/data.json, usually ~/.local/share/katlendar/
/// (%APPDATA%\katlendar on Windows, ~/Library/Application Support/katlendar
/// on macOS).
pub fn data_path() -> PathBuf {
    let base = portable_home()
        .map(|h| h.join(".local/share"))
        .unwrap_or_else(|| crate::platform::data_base().unwrap_or_else(|| PathBuf::from(".")));
    own_dir(&base).join("data.json")
}

/// Where what can be fetched again is kept: $XDG_CACHE_HOME/katlendar,
/// usually ~/.cache/katlendar (%LOCALAPPDATA%\katlendar on Windows,
/// ~/Library/Caches/katlendar on macOS).
pub fn cache_dir() -> PathBuf {
    portable_home()
        .map(|h| h.join(".cache"))
        .or_else(crate::platform::cache_base)
        .unwrap_or_else(std::env::temp_dir)
        .join("katlendar")
}

/// The app's folder under `base`. The app used to be called kalendar, so a
/// folder left under that name is moved over the first time it is needed.
fn own_dir(base: &Path) -> PathBuf {
    let dir = base.join("katlendar");
    let old = base.join("kalendar");
    if !dir.exists() && old.is_dir() {
        let _ = std::fs::rename(&old, &dir);
    }
    dir
}

/// Another copy of the app has the data open.
#[derive(Debug, PartialEq)]
pub struct AlreadyOpen;

/// A failure while replacing one of the on-disk JSON files.
///
/// The error deliberately contains only the affected path and OS error kind;
/// it never contains the JSON being written (which may contain private data).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StorageError {
    Io {
        path: PathBuf,
        operation: &'static str,
        kind: io::ErrorKind,
    },
    Serialize {
        file: &'static str,
    },
}

/// Why a file that is there can't be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// It can't be opened just now: no rights, or another program holds it.
    /// Nothing may be wrong with it, so it is not touched.
    Shut,
    /// What is in it is no JSON: empty, cut off or damaged.
    Damaged,
    /// It is whole, but holds something this version doesn't know, as one
    /// saved by a newer version may.
    Unknown,
}

/// Why there is no data to start from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadError {
    /// There is no data file yet.
    NoData,
    /// There is one, but it can't be read. It is left as it is.
    Unreadable(Why),
}

/// What is kept in a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kept {
    /// the calendar and tasks
    Data,
    /// the settings, of which the readable ones stay
    Settings,
    /// passwords and private links, when they are not in a keyring
    Passwords,
}

/// A file that could not be read when the window started, and the copy of
/// it that was made before anything else is written under its name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SetAside {
    pub what: Kept,
    pub why: Why,
    pub file: PathBuf,
    /// None when there is no copy, because the file can't be opened or the
    /// copying failed: then nothing may be written in its place
    pub copy: Option<PathBuf>,
}

impl SetAside {
    pub(crate) fn of(file: &Path, what: Kept, why: Why) -> Self {
        SetAside {
            what,
            why,
            file: file.to_path_buf(),
            copy: match why {
                Why::Shut => None,
                _ => set_aside(file, what == Kept::Passwords).ok(),
            },
        }
    }

    /// One to show in a picture.
    pub fn example(what: Kept, why: Why) -> Self {
        let (dir, name) = match what {
            Kept::Data => ("/home/sam/.local/share/katlendar", "data.json"),
            Kept::Settings => ("/home/sam/.config/katlendar", "config.json"),
            Kept::Passwords => ("/home/sam/.local/share/katlendar", "secrets.json"),
        };
        let copy = Path::new(dir).join(format!("{name}.unreadable"));
        SetAside {
            what,
            why,
            file: Path::new(dir).join(name),
            copy: (why != Why::Shut).then_some(copy),
        }
    }
}

/// Copies `file` to `<name>.unreadable` beside it, or to a numbered name
/// when that is taken by another. The same file is copied once, however
/// often it is met. A `private` copy can be read by its owner alone,
/// whatever the rights of the file are.
pub(crate) fn set_aside(file: &Path, private: bool) -> io::Result<PathBuf> {
    let bytes = std::fs::read(file)?;
    for n in 1..1000 {
        let mut name = file.as_os_str().to_owned();
        name.push(".unreadable");
        if n > 1 {
            name.push(format!("-{n}"));
        }
        let to = PathBuf::from(name);
        if to.symlink_metadata().is_ok() {
            if std::fs::read(&to).is_ok_and(|t| t == bytes) && (!private || own_only(&to).is_ok()) {
                return Ok(to);
            }
            continue;
        }
        if private {
            write_new(&to, &bytes, true)?;
            return Ok(to);
        }
        // with the rights of the file itself, and safely on the disk before
        // anything is written over that
        let made = std::fs::copy(file, &to).and_then(|_| {
            match std::fs::OpenOptions::new().write(true).open(&to) {
                Ok(f) => f.sync_all(),
                // a file its owner may only read makes a copy like it
                Err(_) => Ok(()),
            }
        });
        if let Err(e) = made {
            // half a copy is none
            let _ = std::fs::remove_file(&to);
            return Err(e);
        }
        return Ok(to);
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

/// Lets only its owner read a file. On Windows the app's files are in the
/// person's own profile folder, which others can't open.
fn own_only(_file: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(_file, std::fs::Permissions::from_mode(0o600))?;
    }
    Ok(())
}

/// Makes a new file and has it safely on the disk, or leaves none. A
/// `private` one is never open to others, not even while it is written.
fn write_new(file: &Path, bytes: &[u8], private: bool) -> io::Result<()> {
    use std::io::Write;
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    if private {
        std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
    }
    #[cfg(not(unix))]
    let _ = private;
    let mut f = opts.open(file)?;
    let written = f.write_all(bytes).and_then(|_| f.sync_all());
    drop(f);
    if written.is_err() {
        let _ = std::fs::remove_file(file);
    }
    written
}

/// The text of a file; None when there is no such file. A virus scanner or
/// a backup may hold it for a moment, so it is asked for more than once.
pub(crate) fn read_text(file: &Path) -> Result<Option<String>, Why> {
    for wait_ms in [100, 300, 0] {
        match std::fs::read(file) {
            Ok(b) => return String::from_utf8(b).map(Some).map_err(|_| Why::Damaged),
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(_) => std::thread::sleep(std::time::Duration::from_millis(wait_ms)),
        }
    }
    Err(Why::Shut)
}

/// The settings in this file, and why some could not be read; None when
/// there is no such file. What can't be read, such as a choice only a newer
/// version knows, is at its default and costs nothing else.
fn read_prefs(file: &Path) -> Option<(Prefs, Option<Why>)> {
    let text = match read_text(file) {
        Ok(Some(t)) => t,
        Ok(None) => return None,
        Err(why) => return Some((Prefs::default(), Some(why))),
    };
    if let Ok(p) = serde_json::from_str(&text) {
        return Some((p, None));
    }
    let Ok(all) = serde_json::from_str::<Value>(&text) else {
        return Some((Prefs::default(), Some(Why::Damaged)));
    };
    let read = |v: &Value| serde_json::from_value::<Prefs>(v.clone()).ok();
    let prefs = readable(all, &|v| read(v).is_some()).and_then(|v| read(&v));
    Some((prefs.unwrap_or_default(), Some(Why::Unknown)))
}

/// What of `v` can be read: without the entries of its lists and objects,
/// and of those inside them, that `reads` refuses.
fn readable(v: Value, reads: &dyn Fn(&Value) -> bool) -> Option<Value> {
    if reads(&v) {
        return Some(v);
    }
    match v {
        Value::Array(all) => {
            let mut kept = vec![];
            for one in all {
                let with = |x: &Value| {
                    let mut all = kept.clone();
                    all.push(x.clone());
                    reads(&all.into())
                };
                if let Some(x) = readable(one, &with) {
                    kept.push(x);
                }
            }
            Some(kept.into()).filter(|v| reads(v))
        }
        Value::Object(all) => {
            // all but one entry first, as an object may need the others
            for k in all.keys() {
                let with = |x: Option<&Value>| {
                    let mut all = all.clone();
                    match x {
                        Some(x) => all.insert(k.clone(), x.clone()),
                        None => all.remove(k),
                    };
                    Value::from(all)
                };
                if reads(&with(None)) {
                    let better = readable(all[k].clone(), &|x| reads(&with(Some(x))));
                    return Some(with(better.as_ref()));
                }
            }
            let mut kept = serde_json::Map::new();
            for (k, one) in all {
                let with = |x: &Value| {
                    let mut all = kept.clone();
                    all.insert(k.clone(), x.clone());
                    reads(&all.into())
                };
                if let Some(x) = readable(one, &with) {
                    kept.insert(k, x);
                }
            }
            Some(kept.into()).filter(|v| reads(v))
        }
        _ => None,
    }
}

/// Takes the lock that keeps a second copy of the app off the same data.
/// Each copy writes all it holds whenever something changes, so two would
/// undo each other's changes, settings too. The lock lasts while the file is
/// kept; None means that locking was unavailable (the window keeps its old
/// best-effort behaviour, while agents fail closed in `Store`).
pub fn lock_data() -> Result<Option<std::fs::File>, AlreadyOpen> {
    lock_at(&data_path().with_file_name("katlendar.lock"))
}

pub fn lock_at(p: &Path) -> Result<Option<std::fs::File>, AlreadyOpen> {
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let Ok(f) = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(p)
    else {
        return Ok(None);
    };
    match f.try_lock() {
        Ok(()) => Ok(Some(f)),
        Err(std::fs::TryLockError::WouldBlock) => Err(AlreadyOpen),
        Err(std::fs::TryLockError::Error(_)) => Ok(None),
    }
}

/// Where the settings are kept:
/// $XDG_CONFIG_HOME/katlendar/config.json, usually ~/.config/katlendar/
/// (beside the data on Windows and macOS).
pub fn config_path() -> PathBuf {
    let base = portable_home()
        .map(|h| h.join(".config"))
        .unwrap_or_else(|| crate::platform::config_base().unwrap_or_else(|| PathBuf::from(".")));
    own_dir(&base).join("config.json")
}

#[cfg(test)]
#[test]
fn old_folder_moves_to_the_new_name() {
    let base = std::env::temp_dir().join(format!("katlendar-rename-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(base.join("kalendar")).unwrap();
    std::fs::write(base.join("kalendar/data.json"), "{}").unwrap();
    let dir = own_dir(&base);
    assert_eq!(
        std::fs::read_to_string(dir.join("data.json")).unwrap(),
        "{}"
    );
    assert!(!base.join("kalendar").exists());
    // a folder already under the new name is left alone
    std::fs::create_dir_all(base.join("kalendar")).unwrap();
    assert_eq!(own_dir(&base), dir);
    assert!(base.join("kalendar").exists());
    let _ = std::fs::remove_dir_all(&base);
}

fn io_error(path: &Path, operation: &'static str, error: io::Error) -> StorageError {
    StorageError::Io {
        path: path.to_path_buf(),
        operation,
        kind: error.kind(),
    }
}

static TEMP_SERIAL: AtomicU64 = AtomicU64::new(0);

/// Replaces `p` without ever writing a partial JSON document at `p`.
/// Unix rename is an atomic replacement. Windows uses MoveFileEx with
/// replacement enabled because std::fs::rename refuses an existing target.
pub(crate) fn write_json_result(p: &Path, s: String) -> Result<(), StorageError> {
    replace_file(p, &s, false)
}

/// The same for any text; a `private` file can be read by its owner alone.
pub(crate) fn replace_file(p: &Path, s: &str, private: bool) -> Result<(), StorageError> {
    if let Some(dir) = p.parent() {
        std::fs::create_dir_all(dir).map_err(|e| io_error(dir, "create directory", e))?;
    }

    let serial = TEMP_SERIAL.fetch_add(1, Ordering::Relaxed);
    let mut tmp = p.as_os_str().to_owned();
    tmp.push(format!(".tmp-{}-{}", std::process::id(), serial));
    let tmp = PathBuf::from(tmp);
    write_new(&tmp, s.as_bytes(), private)
        .map_err(|e| io_error(&tmp, "write temporary file", e))?;

    #[cfg(not(windows))]
    let replaced = std::fs::rename(&tmp, p);
    #[cfg(windows)]
    let replaced = replace_windows(&tmp, p);
    if let Err(error) = replaced {
        let _ = std::fs::remove_file(&tmp);
        return Err(io_error(p, "replace file", error));
    }
    #[cfg(unix)]
    if let Some(dir) = p.parent() {
        // Persist the directory entry as well as the file contents.
        let dir_file = std::fs::File::open(dir).map_err(|e| io_error(dir, "open directory", e))?;
        dir_file
            .sync_all()
            .map_err(|e| io_error(dir, "sync directory", e))?;
    }
    Ok(())
}

#[cfg(windows)]
fn replace_windows(from: &Path, to: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{
        MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
    };
    let from: Vec<u16> = from.as_os_str().encode_wide().chain(Some(0)).collect();
    let to: Vec<u16> = to.as_os_str().encode_wide().chain(Some(0)).collect();
    if unsafe {
        MoveFileExW(
            from.as_ptr(),
            to.as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    } == 0
    {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

impl Data {
    /// The data and settings the window starts with: the kept ones, or a
    /// sample the first time. A file that is there but can't be read is set
    /// aside before anything is written in its place.
    pub fn load_or_sample(today: NaiveDate) -> (Data, Vec<SetAside>) {
        Data::start(&data_path(), &config_path(), today)
    }

    pub fn start(data_file: &Path, config_file: &Path, today: NaiveDate) -> (Data, Vec<SetAside>) {
        let (mut data, lost) = match Data::open(data_file, config_file) {
            Ok((data, why)) => {
                let aside = why.map(|w| SetAside::of(config_file, Kept::Settings, w));
                return (data, aside.into_iter().collect());
            }
            Err(LoadError::NoData) => {
                let mut data = Data::sample(today);
                data.examples = true;
                (data, None)
            }
            // not the sample: it would look like the person's own
            Err(LoadError::Unreadable(why)) => (
                Data::blank(),
                Some(SetAside::of(data_file, Kept::Data, why)),
            ),
        };
        let (prefs, why) = read_prefs(config_file).unwrap_or_default();
        data.prefs = prefs;
        let aside = why.map(|w| SetAside::of(config_file, Kept::Settings, w));
        (data, lost.into_iter().chain(aside).collect())
    }

    /// The data and settings kept in these files; None when there is no
    /// data file yet, or none that can be read.
    pub fn load_from(data_file: &Path, config_file: &Path) -> Option<Data> {
        Data::open(data_file, config_file).ok().map(|(d, _)| d)
    }

    /// The data and settings kept in these files. Settings that can't be
    /// read are at their defaults, and it says why; the file they are in
    /// must then not be written over before it is set aside.
    pub fn open(data_file: &Path, config_file: &Path) -> Result<(Data, Option<Why>), LoadError> {
        let text = read_text(data_file)
            .map_err(LoadError::Unreadable)?
            .ok_or(LoadError::NoData)?;
        let mut data = Data::from_json(&text).ok_or_else(|| {
            LoadError::Unreadable(match serde_json::from_str::<serde::de::IgnoredAny>(&text) {
                Ok(_) => Why::Unknown,
                Err(_) => Why::Damaged,
            })
        })?;
        // settings come from their own file; an older data.json carries
        // them inside, and they are moved out to config.json right away
        let mut unread = None;
        match read_prefs(config_file) {
            Some((p, why)) => (data.prefs, unread) = (p, why),
            None => data.save_to(data_file, config_file),
        }
        Ok((data, unread))
    }

    pub fn save(&self) {
        self.save_to(&data_path(), &config_path());
    }

    pub fn save_to(&self, data_file: &Path, config_file: &Path) {
        let _ = self.save_to_result(data_file, config_file);
    }

    /// Saves both JSON files, reporting failures instead of silently falling
    /// back to an in-place write.
    pub fn save_to_result(&self, data_file: &Path, config_file: &Path) -> Result<(), StorageError> {
        self.save_data(data_file)?;
        let s = serde_json::to_string_pretty(&self.prefs).map_err(|_| StorageError::Serialize {
            file: "config.json",
        })?;
        write_json_result(config_file, s)
    }

    /// Saves the calendar and tasks alone, when the settings must not be
    /// written over.
    pub fn save_data(&self, data_file: &Path) -> Result<(), StorageError> {
        // private links stay in the keyring
        let mut out = self.clone();
        for c in out.calendars.iter_mut().filter(|c| c.url_secret) {
            c.url = Some(SECRET_URL.into());
        }
        let s = serde_json::to_string_pretty(&out)
            .map_err(|_| StorageError::Serialize { file: "data.json" })?;
        write_json_result(data_file, s)
    }

    pub fn new_id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    pub fn task(&self, id: u64) -> Option<&Task> {
        self.tasks.iter().find(|t| t.id == id)
    }
    pub fn task_mut(&mut self, id: u64) -> Option<&mut Task> {
        self.tasks.iter_mut().find(|t| t.id == id)
    }
    pub fn event(&self, id: u64) -> Option<&Event> {
        self.events.iter().find(|e| e.id == id)
    }
    pub fn event_mut(&mut self, id: u64) -> Option<&mut Event> {
        self.events.iter_mut().find(|e| e.id == id)
    }
    /// How many other events were laid out from the same repeat as the
    /// event `id`.
    pub fn series_others(&self, id: u64) -> usize {
        let Some(s) = self.event(id).and_then(|e| e.series) else {
            return 0;
        };
        self.events
            .iter()
            .filter(|e| e.series == Some(s) && e.id != id)
            .count()
    }
    /// Removes the events of the event `id`'s repeat that `scope` names,
    /// it among them; returns those that went.
    pub fn delete_from_series(&mut self, id: u64, scope: SeriesScope) -> Vec<Event> {
        let Some(e) = self.event(id) else {
            return vec![];
        };
        let (series, from) = (e.series, e.start.date());
        let reached = |e: &Event| {
            e.id == id
                || (e.series.is_some()
                    && e.series == series
                    && match scope {
                        SeriesScope::This => false,
                        SeriesScope::All => true,
                        SeriesScope::Following => e.start.date() >= from,
                    })
        };
        let (gone, stay) = std::mem::take(&mut self.events)
            .into_iter()
            .partition(reached);
        self.events = stay;
        gone
    }
    /// Saves `new`, the edited event `new.id` that was `base`, to the
    /// events of its repeat that `scope` names. "This and following" makes
    /// them a repeat of their own, so a later edit of the earlier ones
    /// leaves them be.
    pub fn save_to_series(&mut self, base: &Event, new: &Event, scope: SeriesScope) {
        let Some(series) = self.event(new.id).and_then(|e| e.series) else {
            return;
        };
        let from = base.start.date();
        let split = (scope == SeriesScope::Following).then(|| self.new_id());
        for e in self
            .events
            .iter_mut()
            .filter(|e| e.series == Some(series) && e.id != new.id)
        {
            let reached = match scope {
                SeriesScope::This => false,
                SeriesScope::All => true,
                SeriesScope::Following => e.start.date() >= from,
            };
            if reached {
                e.take_series_edits(base, new);
                if split.is_some() {
                    e.series = split;
                }
            }
        }
        if let (Some(s), Some(e)) = (split, self.event_mut(new.id)) {
            e.series = Some(s);
        }
    }
    pub fn task_is_scheduled(&self, id: u64) -> bool {
        self.events.iter().any(|e| e.task_id == Some(id))
    }
    /// The block of a task's that the panel names: the next one still to
    /// end, else the last one, with how many blocks the task has in all.
    pub fn shown_block(&self, id: u64, now: NaiveDateTime) -> Option<(&Event, usize)> {
        let mut blocks: Vec<&Event> = self
            .events
            .iter()
            .filter(|e| e.task_id == Some(id))
            .collect();
        blocks.sort_by_key(|e| e.start);
        let n = blocks.len();
        let shown = blocks
            .iter()
            .find(|e| e.end > now)
            .or(blocks.last())
            .copied()?;
        Some((shown, n))
    }
    /// The block that moves when a person puts the task at another time: the
    /// next one still to begin, else one that is on. None when a new block
    /// is right: what is over is work done, and what the focus timer counts
    /// is under way. The blocks of a repeat, those set aside and those that
    /// can't be changed here stay too, as they do for the planner.
    pub fn block_to_move(&self, id: u64, now: NaiveDateTime) -> Option<u64> {
        let timed = self.focus.run.as_ref().and_then(|r| r.block);
        self.events
            .iter()
            .filter(|e| e.task_id == Some(id) && e.end > now)
            .filter(|e| !e.all_day && !e.skipped && e.series.is_none())
            .filter(|e| timed != Some(e.id) && self.locked(e).is_none())
            .min_by_key(|e| (e.start <= now, e.start))
            .map(|e| e.id)
    }
    /// An event's own colour, else its label's, else for a task's block its task's, else the
    /// colour of the first source in the colour priority (by default its
    /// list's, the Inbox being a list too, then its tag's, then its
    /// calendar's), else the main colour. A gradient block gives its first
    /// source's colour here, for dots and chips.
    pub fn event_color(&self, e: &Event) -> [u8; 3] {
        self.event_own_color(e)
            .unwrap_or_else(|| self.block_color(e.task_id.and_then(|t| self.task(t)), e.calendar))
    }
    /// The colour of a task's block in a calendar: the task's own, else the
    /// first in the colour priority; with no task, the calendar's.
    pub fn block_color(&self, task: Option<&Task>, cal: u64) -> [u8; 3] {
        task.and_then(|t| t.color)
            .unwrap_or_else(|| self.primary_color(&self.block_colors(task, cal)))
    }
    /// The main colour picked under Appearance, else the app's own.
    pub fn main_color(&self) -> [u8; 3] {
        self.prefs.main_color.unwrap_or(MAIN_COLOR)
    }
    /// Reads a data file, bringing an older one up to date.
    pub fn from_json(text: &str) -> Option<Data> {
        let mut d: Data = serde_json::from_str(text).ok()?;
        d.migrate();
        d.migrate_accounts();
        d.migrate_places();
        d.forget_google_spots();
        d.fold_block_notes();
        d.focus.prune(&d.tasks, &d.events, &d.dropped);
        Some(d)
    }
    /// A block shows its task's name and note. Older blocks could hold a
    /// note of their own: it is added to the task's, so nothing is lost
    /// when the blocks are brought in line.
    pub fn fold_block_notes(&mut self) {
        let mut extra: Vec<(u64, String)> = vec![];
        for e in &self.events {
            let (Some(tid), own) = (e.task_id, e.notes.trim()) else {
                continue;
            };
            let Some(t) = self.task(tid) else { continue };
            let have = extra
                .iter()
                .filter(|(id, _)| *id == tid)
                .any(|(_, n)| n.contains(own));
            if !own.is_empty() && !t.notes.contains(own) && !have {
                extra.push((tid, own.to_string()));
            }
        }
        for (tid, own) in extra {
            if let Some(t) = self.task_mut(tid) {
                t.notes = if t.notes.trim().is_empty() {
                    own
                } else {
                    format!("{}\n\n{}", t.notes.trim_end(), own)
                };
            }
        }
        let ids: Vec<u64> = self.tasks.iter().map(|t| t.id).collect();
        for id in ids {
            self.sync_blocks(id);
        }
    }
    /// Gives every block of a task the task's name, note and place.
    pub fn sync_blocks(&mut self, task: u64) {
        let Some((title, notes, place)) = self
            .task(task)
            .map(|t| (t.title.clone(), t.notes.clone(), t.place.clone()))
        else {
            return;
        };
        for e in self.events.iter_mut().filter(|e| e.task_id == Some(task)) {
            if e.title != title {
                e.title = title.clone();
            }
            if e.notes != notes {
                e.notes = notes.clone();
            }
            if e.place != place {
                e.place = place.clone();
            }
        }
    }
    /// Lets go of the spots from Google that older versions kept.
    fn forget_google_spots(&mut self) {
        for p in self
            .events
            .iter_mut()
            .filter_map(|e| e.place.as_mut())
            .chain(self.tasks.iter_mut().filter_map(|t| t.place.as_mut()))
        {
            p.forget_google_spot();
        }
    }
    /// Older data files kept the place as a first line "Where: …" in the
    /// notes. Moves it to the place of its own.
    pub fn migrate_places(&mut self) {
        for e in self.events.iter_mut().filter(|e| e.place.is_none()) {
            let (place, notes) = split_where(&e.notes);
            if place.is_some() {
                (e.place, e.notes) = (place, notes);
            }
        }
        for t in self.tasks.iter_mut().filter(|t| t.place.is_none()) {
            let (place, notes) = split_where(&t.notes);
            if place.is_some() {
                (t.place, t.notes) = (place, notes);
            }
        }
    }
    /// A copy of the app from before ClickUp drops the mark that says an
    /// account is one, and a copy that knows it reads the file back with
    /// the mark off, so it calls ClickUp as a CalDAV server and is refused.
    /// The address says what the account is: the mark is put back from it,
    /// for Todoist too.
    pub fn migrate_accounts(&mut self) {
        use crate::sync::{clickup, github, todoist};
        for a in &mut self.accounts {
            let kind = a.google || a.microsoft || a.nextcloud || a.proton;
            if kind || a.tasks_only() {
                continue;
            }
            let server = a.server.trim_end_matches('/');
            if server == clickup::API {
                a.clickup = true;
            } else if server == todoist::API {
                a.todoist = true;
            } else if server == github::API {
                a.github = true;
            } else if let Some(folder) = a.server.strip_prefix(crate::sync::vault::ADDRESS) {
                a.vault = Some(VaultOptions {
                    folder: folder.to_string(),
                    ..Default::default()
                });
            }
        }
    }
    /// Older data files had no calendar ids: events and frames held the
    /// calendar's place in the list. Gives every calendar an id, in list
    /// order, and points events and frames at the ids.
    pub fn migrate(&mut self) {
        if self.calendars.iter().all(|c| c.id != 0) {
            return;
        }
        let old = self.calendars.iter().all(|c| c.id == 0);
        for i in 0..self.calendars.len() {
            if self.calendars[i].id == 0 {
                self.calendars[i].id = self.new_id();
            }
            if self.calendars[i].url.is_some() {
                self.calendars[i].read_only = true;
            }
        }
        if !old {
            return;
        }
        let ids: Vec<u64> = self.calendars.iter().map(|c| c.id).collect();
        let first = ids.first().copied().unwrap_or(0);
        let at = |i: u64| ids.get(i as usize).copied().unwrap_or(first);
        for e in &mut self.events {
            e.calendar = at(e.calendar);
        }
        for f in &mut self.frames {
            f.calendar = at(f.calendar);
        }
    }
    pub fn calendar(&self, id: u64) -> Option<&Calendar> {
        self.calendars.iter().find(|c| c.id == id)
    }
    /// Why an event cannot be changed here, if it cannot.
    pub fn locked(&self, e: &Event) -> Option<&'static str> {
        let c = self.calendar(e.calendar)?;
        if c.url.is_some() {
            Some(tr(
                "This event comes from a subscribed calendar and can’t be changed here",
            ))
        } else if c.account.is_some() && c.read_only {
            Some(tr(
                "This calendar is read-only on its server, so the event can’t be changed here",
            ))
        } else if e.remote && e.recurrence_id.is_some() {
            Some(tr(
                "Repeating events from an account can’t be changed here yet",
            ))
        } else {
            None
        }
    }
    /// The calendar an event of one's own can go to when its own cannot
    /// take it.
    pub fn writable_or_own(&self, cal: u64) -> u64 {
        if self.calendar(cal).is_some_and(|c| c.writable()) {
            cal
        } else {
            self.first_own_calendar()
        }
    }
    pub fn calendar_mut(&mut self, id: u64) -> Option<&mut Calendar> {
        self.calendars.iter_mut().find(|c| c.id == id)
    }
    /// The calendar task sessions go to: the one named "Tasks", else the
    /// first calendar of one's own.
    pub fn task_calendar(&self) -> u64 {
        self.calendars
            .iter()
            .find(|c| c.is_local() && c.name == "Tasks")
            .map(|c| c.id)
            .unwrap_or_else(|| self.first_own_calendar())
    }
    /// The calendar new events start in: the one picked under Active
    /// calendars while it can take them, else the first of one's own.
    /// The task list a task goes to when none is picked for it: the one
    /// set in Settings while it is there and takes tasks, else the Inbox.
    pub fn default_list(&self) -> u64 {
        self.prefs
            .default_list
            .filter(|id| self.lists.iter().any(|l| l.id == *id && !l.read_only))
            .unwrap_or(0)
    }
    pub fn default_calendar(&self) -> u64 {
        self.prefs
            .default_calendar
            .filter(|id| self.calendar(*id).is_some_and(|c| c.writable()))
            .unwrap_or_else(|| self.first_own_calendar())
    }
    /// The first calendar new events can be written to.
    pub fn first_own_calendar(&self) -> u64 {
        self.calendars
            .iter()
            .find(|c| c.is_local())
            .or(self.calendars.first())
            .map(|c| c.id)
            .unwrap_or(0)
    }
    /// Brings a calendar in line with what the server sent: `upserts` are
    /// new or changed events, `deletes` are gone. An event already here is
    /// matched by UID and occurrence, and keeps its id and own colour.
    pub fn apply_delta(
        &mut self,
        cal: u64,
        upserts: Vec<crate::ics::FeedEvent>,
        deletes: &[RemoteKey],
    ) {
        use std::collections::{HashMap, VecDeque};
        if !deletes.is_empty() {
            self.events.retain(|e| {
                !(e.remote && e.calendar == cal && deletes.iter().any(|k| k.matches(e)))
            });
        }
        // a feed may repeat a key; each copy takes the next match
        let mut have: HashMap<(String, Option<String>), VecDeque<usize>> = HashMap::new();
        for (i, e) in self.events.iter().enumerate() {
            if e.remote && e.calendar == cal {
                if let Some(uid) = &e.uid {
                    have.entry((uid.clone(), e.recurrence_id.clone()))
                        .or_default()
                        .push_back(i);
                }
            }
        }
        for f in upserts {
            let found = have
                .get_mut(&(f.uid.clone(), f.recurrence_id.clone()))
                .and_then(|q| q.pop_front());
            let i = match found {
                Some(i) => i,
                None => {
                    let id = self.new_id();
                    self.events.push(Event {
                        id,
                        calendar: cal,
                        remote: true,
                        ..Default::default()
                    });
                    self.events.len() - 1
                }
            };
            let e = &mut self.events[i];
            if e.dirty {
                // changed here and not sent yet: the edit is not written
                // over; sending it settles which copy wins
                continue;
            }
            e.title = f.title;
            e.start = f.start;
            e.end = f.end;
            e.all_day = f.all_day;
            e.notes = f.notes;
            e.place = super::place::from_server(e.place.take(), f.place);
            e.uid = Some(f.uid);
            e.recurrence_id = f.recurrence_id;
            e.href = f.href;
            e.etag = f.etag;
            e.alarms = f.alarms;
            // a block's name, note and place are its task's
            if let Some(tid) = e.task_id {
                let (title, notes, place) = (e.title.clone(), e.notes.clone(), e.place.clone());
                if let Some(t) = self.task_mut(tid) {
                    if !title.trim().is_empty() {
                        t.title = title;
                    }
                    t.notes = notes;
                    t.place = place;
                }
                self.sync_blocks(tid);
            }
        }
    }
    /// Takes in what a pull brought back and remembers where it stopped.
    pub fn apply(&mut self, cal: u64, mut d: crate::sync::Delta) {
        // what is waiting to be deleted on the server does not come back
        d.upserts.retain(|f| {
            !f.href.as_ref().is_some_and(|h| {
                self.outbox
                    .iter()
                    .any(|o| o.calendar == cal && &o.href == h)
            })
        });
        if d.full {
            if let Some(c) = self.calendar_mut(cal) {
                c.alarms_read = true;
            }
            self.apply_full_in(cal, d.upserts, d.window);
        } else {
            if !d.changed.is_empty() {
                // of a changed address, only what it still holds stays
                let keep: std::collections::HashSet<(Option<&str>, &str, Option<&str>)> = d
                    .upserts
                    .iter()
                    .map(|f| {
                        (
                            f.href.as_deref(),
                            f.uid.as_str(),
                            f.recurrence_id.as_deref(),
                        )
                    })
                    .collect();
                let window = d.window;
                self.events.retain(|e| {
                    let changed = e.remote
                        && e.calendar == cal
                        && e.href.as_ref().is_some_and(|h| d.changed.contains(h));
                    !changed
                        || outside_window(e, window)
                        || keep.contains(&(
                            e.href.as_deref(),
                            e.uid.as_deref().unwrap_or(""),
                            e.recurrence_id.as_deref(),
                        ))
                });
            }
            self.apply_delta(cal, d.upserts, &d.deletes);
        }
        if let Some(c) = self.calendar_mut(cal) {
            c.sync_state = d.state;
            c.ctag = d.ctag;
            if let Some(l) = d.labels {
                if l.full {
                    c.event_labels.clear();
                }
                for (key, label) in l.events {
                    match label {
                        Some(id) => c.event_labels.insert(key, id),
                        None => c.event_labels.remove(&key),
                    };
                }
                c.labels = l.labels;
                c.labels_state = l.state;
            }
        }
    }
    /// Takes in the tasks a pull brought back for a synced list. A task
    /// already here is matched by its UID; one changed here and not yet
    /// sent is left alone. The blocks of a task that goes stay until
    /// `settle_dropped`.
    pub fn apply_tasks(&mut self, list: u64, d: crate::sync::Delta) {
        use std::collections::HashSet;
        if d.mirror {
            let (state, ctag) = (d.state.clone(), d.ctag.clone());
            let gone = self.apply_mirrored(list, d);
            return self.tasks_taken(list, state, ctag, gone);
        }
        let got: HashSet<&str> = d.tasks.iter().map(|t| t.uid.as_str()).collect();
        let stays = |t: &Task| {
            if t.list != list || t.dirty {
                return true;
            }
            let Some(href) = &t.href else { return true }; // not sent yet
            let named = t.uid.as_deref().is_some_and(|u| got.contains(u));
            if d.full {
                named
            } else {
                // gone, or its address changed and no longer holds it
                !(d.deletes.contains(&RemoteKey::Href(href.clone()))
                    || (d.changed.contains(href) && !named))
            }
        };
        let gone: Vec<Task> = self.tasks.iter().filter(|t| !stays(t)).cloned().collect();
        self.tasks.retain(stays);
        for f in d.tasks {
            let known = |t: &Task| t.list == list && t.uid.as_deref() == Some(f.uid.as_str());
            // made there by a send whose reply never came: the task sent
            // takes the server's copy over, keeping what was changed here
            // since, which goes out on the next push
            let sent = |t: &Task| {
                t.list == list && t.sending.is_some() && t.href.is_none() && t.title == f.title
            };
            let i = match self.tasks.iter().position(known) {
                Some(i) => i,
                None if f.href.is_some() && self.tasks.iter().any(sent) => {
                    let t = self.tasks.iter_mut().find(|t| sent(t)).unwrap();
                    t.sending = None;
                    t.dirty = true;
                    t.uid = Some(f.uid);
                    (t.href, t.etag, t.raw) = (f.href, f.etag, f.raw);
                    continue;
                }
                None => {
                    let id = self.new_id();
                    self.tasks.push(Task {
                        id,
                        list,
                        ..Default::default()
                    });
                    self.tasks.len() - 1
                }
            };
            let t = &mut self.tasks[i];
            if t.dirty {
                continue;
            }
            t.title = f.title;
            t.notes = f.notes;
            if let Some(place) = f.place {
                t.place = super::place::from_server(t.place.take(), place);
            }
            t.due_from_service(f.due);
            t.priority = f.priority;
            t.done = f.done;
            t.uid = Some(f.uid);
            t.href = f.href;
            t.etag = f.etag;
            t.raw = f.raw;
            if let Some(x) = f.extra {
                t.tags = x.tags;
                t.duration_min = x.duration_min.unwrap_or(t.duration_min);
                t.earliest = x.earliest.unwrap_or(t.earliest);
                t.parent_href = x.parent;
            }
            let id = t.id;
            self.sync_blocks(id);
        }
        self.tasks_taken(list, d.state, d.ctag, gone);
    }
    /// Ends the taking in of a list's tasks: `gone` are those that went.
    fn tasks_taken(
        &mut self,
        list: u64,
        state: Option<String>,
        ctag: Option<String>,
        gone: Vec<Task>,
    ) {
        let mut account = None;
        if let Some(l) = self.lists.iter_mut().find(|l| l.id == list) {
            l.sync_state = state;
            l.ctag = ctag;
            l.error = None;
            account = l.account;
        }
        if let Some(account) = account {
            self.note_dropped(account, gone);
            self.follow_moved(account);
        }
    }
    /// Removes a synced task list with its tasks and their blocks, when the
    /// person takes it away here. The server keeps the tasks.
    pub fn remove_synced_list(&mut self, list: u64) {
        self.outbox.retain(|d| d.calendar != list);
        // its own tasks' blocks go; another task's may be waiting to follow it
        let gone: std::collections::HashSet<u64> = self
            .tasks
            .iter()
            .filter(|t| t.list == list)
            .map(|t| t.id)
            .collect();
        self.tasks.retain(|t| t.list != list);
        self.events
            .retain(|e| e.task_id.is_none_or(|t| !gone.contains(&t)));
        self.lists.retain(|l| l.id != list);
    }
    /// Removes an account with its calendars.
    pub fn remove_account(&mut self, id: u64) {
        let lists: Vec<u64> = self
            .lists
            .iter()
            .filter(|l| l.account == Some(id))
            .map(|l| l.id)
            .collect();
        for l in lists {
            self.remove_synced_list(l);
        }
        let cals: Vec<u64> = self
            .calendars
            .iter()
            .filter(|c| c.account == Some(id))
            .map(|c| c.id)
            .collect();
        for c in cals {
            self.remove_calendar(c);
        }
        let waiting: Vec<u64> = self
            .dropped
            .iter()
            .filter(|d| d.account == id && self.task(d.id).is_none())
            .map(|d| d.id)
            .collect();
        self.events
            .retain(|e| e.task_id.is_none_or(|t| !waiting.contains(&t)));
        self.dropped.retain(|d| d.account != id);
        self.accounts.retain(|a| a.id != id);
    }
    pub fn account(&self, id: u64) -> Option<&Account> {
        self.accounts.iter().find(|a| a.id == id)
    }
    pub fn account_mut(&mut self, id: u64) -> Option<&mut Account> {
        self.accounts.iter_mut().find(|a| a.id == id)
    }
    /// Makes a calendar hold exactly the events of a freshly fetched feed.
    pub fn apply_full(&mut self, cal: u64, feed: Vec<crate::ics::FeedEvent>) {
        self.apply_full_in(cal, feed, None);
    }

    /// The same, keeping events that fall entirely outside `window`: the
    /// feed never included them, so their absence is not a deletion.
    fn apply_full_in(
        &mut self,
        cal: u64,
        feed: Vec<crate::ics::FeedEvent>,
        window: Option<(NaiveDateTime, NaiveDateTime)>,
    ) {
        use std::collections::HashMap;
        // how many of each key the feed holds; extra copies here go
        let mut want: HashMap<(String, Option<String>), usize> = HashMap::new();
        for f in &feed {
            *want
                .entry((f.uid.clone(), f.recurrence_id.clone()))
                .or_default() += 1;
        }
        self.events.retain(|e| {
            if !(e.remote && e.calendar == cal) || outside_window(e, window) {
                return true;
            }
            let Some(uid) = &e.uid else { return false };
            match want.get_mut(&(uid.clone(), e.recurrence_id.clone())) {
                Some(n) if *n > 0 => {
                    *n -= 1;
                    true
                }
                _ => false,
            }
        });
        self.apply_delta(cal, feed, &[]);
    }
    /// Removes a calendar with its events and frames.
    pub fn remove_calendar(&mut self, cal: u64) {
        self.outbox.retain(|d| d.calendar != cal);
        self.events.retain(|e| e.calendar != cal);
        self.frames.retain(|f| f.calendar != cal);
        self.calendars.retain(|c| c.id != cal);
    }
    pub fn calendar_color(&self, id: u64) -> [u8; 3] {
        self.calendar(id)
            .map(|c| c.color)
            .unwrap_or_else(|| self.main_color())
    }
    /// Archives the completed tasks; returns how many.
    pub fn archive_done(&mut self) -> usize {
        let mut n = 0;
        for t in self.tasks.iter_mut().filter(|t| t.done && !t.archived) {
            t.archived = true;
            n += 1;
        }
        n
    }

    /// What is not up to date because its last sync failed: accounts,
    /// subscribed calendars, and a calendar or task list of an account that
    /// is fine otherwise.
    pub fn sync_troubles(&self) -> Vec<SyncTrouble> {
        let trouble = |name: String, why: &Option<String>, last: &Option<String>| {
            why.as_ref().map(|why| SyncTrouble {
                name,
                why: why.clone(),
                last: last.clone(),
            })
        };
        // one still signing in for the first time is not listed yet
        let accounts = self.accounts.iter().filter(|a| a.home.is_some());
        let mut all: Vec<SyncTrouble> = accounts
            .filter_map(|a| trouble(a.label(), &a.error, &a.last_sync))
            .collect();
        let fine = |id: Option<u64>| {
            id.and_then(|id| self.account(id))
                .is_none_or(|a| a.error.is_none())
        };
        // a hidden calendar of an account is not synced
        let calendars = self
            .calendars
            .iter()
            .filter(|c| c.url.is_some() || (c.account.is_some() && c.visible && fine(c.account)));
        all.extend(calendars.filter_map(|c| trouble(c.name.clone(), &c.error, &c.last_sync)));
        let lists = self.lists.iter().filter(|l| fine(l.account));
        all.extend(lists.filter_map(|l| {
            let of = l.account.and_then(|a| self.account(a));
            let last = of.and_then(|a| a.last_sync.clone());
            trouble(self.list_title(l.id), &l.error, &last)
        }));
        all
    }

    /// The events whose title holds `words`, for a search: of a repeat only
    /// the one that runs or comes next, or its last. What is ahead comes
    /// first, soonest on top, then what is past, latest on top.
    pub fn find_events(&self, words: &str, now: NaiveDateTime) -> Vec<&Event> {
        use std::collections::HashMap;
        #[derive(PartialEq, Eq, Hash)]
        enum Of<'a> {
            Series(u64),
            Server(&'a str),
            One(u64),
        }
        let words = words.trim().to_lowercase();
        // near things first: ahead before past, then by how far away
        let order = |e: &Event| {
            // an all-day event may be stored without a length
            let end = match e.all_day {
                true => e.end.max(e.start + Duration::days(1)),
                false => e.end,
            };
            (end <= now, (e.start - now).num_seconds().abs())
        };
        let mut found: HashMap<Of, &Event> = HashMap::new();
        for e in &self.events {
            if words.is_empty() || !e.title.to_lowercase().contains(&words) {
                continue;
            }
            let of = match (e.series, &e.uid) {
                (Some(s), _) => Of::Series(s),
                (_, Some(uid)) => Of::Server(uid),
                _ => Of::One(e.id),
            };
            let kept = found.entry(of).or_insert(e);
            if order(e) < order(kept) {
                *kept = e;
            }
        }
        let mut found: Vec<&Event> = found.into_values().collect();
        found.sort_by_key(|e| (order(e), e.id));
        found
    }

    pub fn event_visible(&self, e: &Event) -> bool {
        if !self.calendar(e.calendar).map(|c| c.visible).unwrap_or(true) {
            return false;
        }
        if let Some(t) = e.task_id.and_then(|id| self.task(id)) {
            if t.done && !self.prefs.show_completed_tasks {
                return false;
            }
        }
        true
    }

    /// Timed events that touch a day, sorted "start, -duration, title".
    pub fn timed_on(&self, day: NaiveDate) -> Vec<&Event> {
        let a = day.and_hms_opt(0, 0, 0).unwrap();
        let b = a + Duration::days(1);
        let mut v: Vec<&Event> = self
            .events
            .iter()
            .filter(|e| !e.all_day && e.start < b && e.end > a && self.event_visible(e))
            .collect();
        v.sort_by(|x, y| {
            x.start
                .cmp(&y.start)
                .then(y.minutes().cmp(&x.minutes()))
                .then(x.calendar.cmp(&y.calendar))
                .then(y.title.cmp(&x.title))
        });
        v
    }

    pub fn all_day_on(&self, day: NaiveDate) -> Vec<&Event> {
        let mut v: Vec<&Event> = self
            .events
            .iter()
            .filter(|e| {
                e.all_day
                    && e.start.date() <= day
                    && day < e.end.date().max(e.start.date() + Duration::days(1))
                    && self.event_visible(e)
            })
            .collect();
        v.sort_by(|x, y| x.start.cmp(&y.start).then(x.title.cmp(&y.title)));
        v
    }
}

/// An event the pull's range does not cover. Its absence from the result
/// means it was not fetched, not that the server dropped it.
fn outside_window(e: &Event, window: Option<(NaiveDateTime, NaiveDateTime)>) -> bool {
    match window {
        Some((from, to)) => e.end < from || e.start > to,
        None => false,
    }
}
