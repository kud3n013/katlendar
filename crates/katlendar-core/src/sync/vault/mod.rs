//! Tasks kept in an Obsidian vault: a folder of Markdown notes on this
//! computer, read and changed without Obsidian, an account or a server.
//!
//! A folder is one task list. Which notes and lines in it are tasks is in
//! [`VaultOptions`]. The formats, and what can go wrong when two programs
//! write into the same files, are in `docs/research/obsidian-vaults.md`.
//!
//! These are people's own notes, so:
//! - a change here replaces the one line, value or tag it is about; every
//!   other byte of the note stays ([`line`], [`props`], [`merge`]);
//! - a note is read again right before it is written, and only written
//!   when it still says what the change was made from ([`files`]);
//! - where the note changed too, the note wins, and the edit made here is
//!   kept beside it, as for every other service;
//! - no note is ever deleted, moved or renamed.

pub mod files;
pub mod line;
pub mod merge;
pub mod props;
mod read;

use super::{Delta, Provider, PushResult, RemoteCalendar, SyncError};
use crate::model::{Account, Data, RemoteKey, Task, VaultLines, VaultOptions};
use crate::strings::{tr, trf};
use chrono::{Datelike, Months, NaiveDate, NaiveDateTime};
use files::{Files, Stamp, Trouble};
use line::Kind;
use merge::Merged;
use props::{Props, Unwritable};
use read::{fields, head, tasks_of, under, Found, Known, Place};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// The id of a folder's one task list.
const LIST: &str = "vault";
/// A task gone from the notes is let go of only when it is still gone this
/// many seconds later: a line cut from one note may be on its way to
/// another, and a sync program may be putting a file back.
const GONE_AFTER_S: i64 = 10;
/// What an account's address starts with, so a copy of the app that does
/// not know vaults can't reach anything with it.
pub const ADDRESS: &str = "obsidian:";

/// What was seen of each folder, so a look at a large vault reads only the
/// notes that changed. In memory only.
#[derive(Clone, Default)]
pub struct VaultCache(Arc<Mutex<HashMap<PathBuf, Seen>>>);

impl VaultCache {
    /// Has every note read again at the next look.
    pub fn read_again(&self) {
        let mut all = self.0.lock().unwrap_or_else(|e| e.into_inner());
        all.values_mut().for_each(|s| s.files.clear());
    }
}

#[derive(Default)]
struct Seen {
    opts: VaultOptions,
    files: HashMap<String, (Stamp, Arc<Vec<Found>>)>,
    /// how the last change made from here left a note
    ours: HashMap<String, Stamp>,
    /// tasks not found any more, since when
    gone: HashMap<String, NaiveDateTime>,
}

pub struct Vault {
    files: Files,
    opts: VaultOptions,
    cache: VaultCache,
    /// the day today, for the marks that say when something was done
    today: NaiveDate,
    /// what was written since the list of known tasks was made
    wrote: HashMap<String, Known>,
    /// tasks to hand on even if their text did not change: what they are
    /// here is not what the note says
    again: HashSet<String>,
}

/// The tasks of a list as the sync last left them, for the pull to compare
/// the notes with.
pub fn known(data: &Data, list: u64) -> String {
    let known: Vec<Known> = data
        .tasks
        .iter()
        .filter(|t| t.list == list)
        .filter_map(|t| {
            Some(Known {
                uid: t.href.clone()?,
                etag: t.etag.clone()?,
                raw: t.raw.clone()?,
            })
        })
        .collect();
    serde_json::to_string(&known).unwrap_or_default()
}

/// Where copies of an account's changed notes are kept.
fn backups(account: u64) -> Option<PathBuf> {
    Some(
        crate::platform::data_base()?
            .join("katlendar/vault-backups")
            .join(account.to_string()),
    )
}

/// The link that opens a task's note in Obsidian; None when the task is
/// not from a vault. Obsidian finds the vault from the note's path.
pub fn note_link(data: &Data, t: &Task) -> Option<String> {
    let l = data.lists.iter().find(|l| l.id == t.list)?;
    let v = data.account(l.account?)?.vault.as_ref()?;
    let place = Place::read(t.etag.as_deref())?;
    let path = Path::new(&v.folder).join(&place.path);
    // without the ending, as Obsidian writes its own links
    let path = path.to_str()?;
    let path = path.strip_suffix(".md").unwrap_or(path);
    Some(format!(
        "obsidian://open?path={}",
        super::oauth::url_encode(path)
    ))
}

/// The vault a folder is in, or is: the nearest one up that Obsidian keeps
/// its settings in.
pub fn vault_of(folder: &Path) -> Option<&Path> {
    folder.ancestors().find(|p| p.join(".obsidian").is_dir())
}

/// The account for the folder typed or chosen in `opts`, not yet in `data`,
/// or why it can't be connected.
pub fn new_account(data: &Data, mut opts: VaultOptions) -> Result<Account, String> {
    let typed = opts.folder.trim();
    if typed.is_empty() {
        return Err(tr("Choose the folder of your notes first.").into());
    }
    let home = crate::platform::home();
    let path = match (typed.strip_prefix('~'), &home) {
        (Some(rest), Some(home)) => home.join(rest.trim_start_matches(['/', '\\'])),
        _ => PathBuf::from(typed),
    };
    if !path.is_absolute() {
        return Err(tr("Give the whole path of the folder, from its beginning.").into());
    }
    let real = path
        .canonicalize()
        .and_then(|p| std::fs::read_dir(&p).map(|_| p))
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory => {
                trf("There is no folder {}.", &[&path.display()])
            }
            _ => files::folder_error(&path.display().to_string(), &e),
        })?;
    // every note on the computer is not a vault
    let whole = real.parent().is_none()
        || home
            .and_then(|h| h.canonicalize().ok())
            .is_some_and(|h| h.starts_with(&real));
    if whole && !real.join(".obsidian").is_dir() {
        return Err(
            tr("That folder holds all your files. Choose your vault, or a folder in it.").into(),
        );
    }
    if folder_taken(data, &real) {
        return Err(tr("This folder is already connected, or is inside one that is.").into());
    }
    // the path as it was chosen, which is how Obsidian knows its vault
    opts.folder = path
        .to_str()
        .ok_or(tr("The folder’s name can’t be read."))?
        .to_string();
    opts.tidy();
    Ok(Account {
        server: format!("{ADDRESS}{}", opts.folder),
        username: path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Obsidian".into()),
        vault: Some(opts),
        ..Default::default()
    })
}

/// Why a folder can't be connected beside the ones that are: one inside
/// another would bring its tasks in twice.
pub fn folder_taken(data: &Data, folder: &Path) -> bool {
    let real = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
    let new = real(folder);
    data.accounts
        .iter()
        .filter_map(|a| a.vault.as_ref())
        .map(|v| real(Path::new(&v.folder)))
        .any(|old| old.starts_with(&new) || new.starts_with(&old))
}

impl From<Unwritable> for Trouble {
    fn from(_: Unwritable) -> Trouble {
        Trouble::Never(
            tr("A property of the note is written in a way Katlendar can’t change.").into(),
        )
    }
}

/// The note's line end: that of its first line.
fn eol(text: &str) -> &'static str {
    if text
        .split_inclusive('\n')
        .next()
        .is_some_and(|l| l.ends_with("\r\n"))
    {
        "\r\n"
    } else {
        "\n"
    }
}

/// `old` with its lines replaced by the merged ones. A line that stays
/// keeps its own end; the last one keeps having or not having one.
fn joined(old: &str, merged: Vec<Merged>, lead: &str, eol: &str) -> String {
    let lines: Vec<&str> = old.split_inclusive('\n').collect();
    let ended = old.is_empty() || old.ends_with('\n');
    let mut out = String::new();
    let last = merged.len();
    for (i, m) in merged.into_iter().enumerate() {
        match m {
            Merged::Theirs(n) => out.push_str(lines[n]),
            Merged::Ours(s, instead) => {
                if s.trim().is_empty() {
                    out.push_str(lead.trim_end());
                } else {
                    out.push_str(lead);
                    out.push_str(&s);
                }
                // a changed line keeps its own line end
                if let Some(l) = instead.and_then(|n| lines.get(n)) {
                    out.push_str(&l[l.trim_end_matches(['\n', '\r']).len()..]);
                }
            }
        }
        if i + 1 < last && !out.ends_with('\n') || i + 1 == last && ended && !out.ends_with('\n') {
            out.push_str(eol);
        }
    }
    if !ended {
        let cut = out.trim_end_matches(['\n', '\r']).len();
        out.truncate(cut);
    }
    out
}

impl Vault {
    pub fn open(a: &Account, cache: VaultCache) -> Result<Vault, SyncError> {
        let opts = a.vault.clone().unwrap_or_default();
        let files = Files::open(Path::new(&opts.folder), backups(a.id))
            .map_err(|e| SyncError::Other(files::folder_error(&opts.folder, &e)))?;
        Ok(Vault::new(
            files,
            opts,
            cache,
            chrono::Local::now().date_naive(),
        ))
    }

    pub fn new(files: Files, opts: VaultOptions, cache: VaultCache, today: NaiveDate) -> Vault {
        Vault {
            files,
            opts,
            cache,
            today,
            wrote: HashMap::new(),
            again: HashSet::new(),
        }
    }

    fn seen<T>(&self, f: impl FnOnce(&mut Seen) -> T) -> T {
        let mut all = self.cache.0.lock().unwrap_or_else(|e| e.into_inner());
        let seen = all.entry(self.files.root.clone()).or_default();
        if seen.opts != self.opts {
            seen.opts = self.opts.clone();
            seen.files.clear();
        }
        f(seen)
    }

    fn quiet_text(&self, rel: &str) -> Result<String, Trouble> {
        let ours = self.seen(|s| s.ours.clone());
        self.files.read_quiet(rel, &ours)
    }

    /// Writes a note and remembers how it was left.
    fn put_text(&self, rel: &str, old: &str, new: &str) -> Result<(), Trouble> {
        if old == new {
            return Ok(());
        }
        let stamp = self.files.replace(rel, old, new, self.today)?;
        self.seen(|s| {
            s.files.remove(rel);
            s.ours.insert(rel.to_string(), stamp);
        });
        Ok(())
    }

    /// The task `raw` in the note as it is now; None when the note does not
    /// hold exactly that line any more, or it is not clear which it is.
    fn find(&self, text: &str, place: &Place, raw: &str) -> Option<Found> {
        let same: Vec<Found> = tasks_of(&place.path, text, &self.opts)
            .into_iter()
            .filter(|f| f.place.note == place.note && (f.place.note || head(&f.raw) == head(raw)))
            .collect();
        match same.len() {
            1 => same.into_iter().next(),
            n if n == place.of => same.into_iter().nth(place.nth),
            _ => None,
        }
    }

    /// Where a line went that is not in its note any more: the one other
    /// note that has it.
    fn find_elsewhere(&self, raw: &str) -> Option<Place> {
        let line = head(raw).trim();
        let mut at = self
            .files
            .walk()
            .ok()?
            .files
            .into_iter()
            .filter_map(|(rel, _)| Some((self.files.read(&rel).ok()??.0, rel)))
            .flat_map(|(text, rel)| tasks_of(&rel, &text, &self.opts))
            .filter(|f| !f.place.note && head(&f.raw).trim() == line);
        at.next().filter(|_| at.next().is_none()).map(|f| f.place)
    }

    fn save(&mut self, t: &Task) -> Result<(Place, String), Trouble> {
        // a note that changes under the pen is read and tried once more
        for _ in 0..3 {
            let r = if t.href.is_some() {
                self.change(t)
            } else {
                self.create(t)
            };
            if r != Err(Trouble::Changed) {
                return r;
            }
        }
        Err(Trouble::Later(
            tr("The note is being changed right now.").into(),
        ))
    }

    /// The task's line when it was changed there as well: the one line with
    /// its title, if what was changed there is not what `t` changes. None
    /// when both changed the same thing; then the note wins.
    fn find_changed(&self, text: &str, place: &Place, base: &str, t: &Task) -> Option<Found> {
        let read = |raw: &str| fields(&place.path, false, raw, &self.opts);
        let old = read(base);
        let mut same = tasks_of(&place.path, text, &self.opts)
            .into_iter()
            .filter(|f| !f.place.note && read(&f.raw).title == old.title);
        let f = same
            .next()
            .filter(|_| same.next().is_none() && place.of <= 1)?;
        let there = read(&f.raw);
        let band = line::band;
        let both = (t.due != old.due && there.due != old.due)
            || (t.earliest != old.earliest && there.earliest != old.earliest)
            || (band(t.priority) != band(old.priority)
                && band(there.priority) != band(old.priority))
            || (t.done != old.done && there.done != old.done)
            || (t.tags != old.tags && there.tags != old.tags);
        (!both).then_some(f)
    }

    /// Writes what changed here into the task's note. `Missing` means the
    /// note does not say any more what the change was made from.
    fn change(&mut self, t: &Task) -> Result<(Place, String), Trouble> {
        let (Some(mut place), Some(base)) = (Place::read(t.etag.as_deref()), t.raw.as_deref())
        else {
            return Err(Trouble::Missing);
        };
        let text = self.quiet_text(&place.path);
        let mut found = text
            .as_ref()
            .ok()
            .and_then(|text| self.find(text, &place, base));
        let mut text = match text {
            Ok(text) => text,
            Err(Trouble::Missing) => String::new(),
            Err(e) => return Err(e),
        };
        if found.is_none() && !place.note {
            found = self.find_changed(&text, &place, base, t);
        }
        if found.is_none() && !place.note {
            // cut from there and put into another note
            let to = self.find_elsewhere(head(base)).ok_or(Trouble::Missing)?;
            text = self.quiet_text(&to.path)?;
            found = self.find(&text, &to, base);
            place = to;
        }
        let f = found.ok_or(Trouble::Missing)?;
        let old = fields(&place.path, place.note, base, &self.opts);
        let (new, at) = if place.note {
            (self.changed_note(&text, base, &old, t)?, 0)
        } else {
            let (block, skip) = self.changed_block(&text, &f, base, &old, t)?;
            let new = format!("{}{block}{}", &text[..f.range.start], &text[f.range.end..]);
            (new, f.range.start + skip)
        };
        // the task has to be found again, and be the only one that moved
        let now = tasks_of(&place.path, &new, &self.opts);
        let me = now
            .into_iter()
            .find(|x| x.range.start == at)
            .ok_or_else(|| {
                Trouble::Never(
                    tr("With this change the note would not hold the task any more.").into(),
                )
            })?;
        self.put_text(&place.path, &text, &new)?;
        Ok((me.place, me.raw))
    }

    /// The task's line and what is under it, with the changes made here;
    /// and how far into it the task's own line now starts.
    fn changed_block(
        &self,
        text: &str,
        f: &Found,
        base: &str,
        old: &read::Fields,
        t: &Task,
    ) -> Result<(String, usize), Trouble> {
        let first = head(&f.raw);
        let mut line = first.to_string();
        if t.title != old.title {
            line = line::set_title(&line, &t.title);
        }
        for tag in old.tags.iter().filter(|x| !t.tags.contains(x)) {
            line = line::remove_tag(&line, tag);
        }
        for tag in t.tags.iter().filter(|x| !old.tags.contains(x)) {
            line = line::add_tag(&line, tag);
        }
        if line::band(t.priority) != line::band(old.priority) {
            line = line::set_priority(&line, t.priority);
        }
        if t.earliest != old.earliest {
            let kind = line::parse(&line).map_or(Kind::Start, |l| l.earliest_kind());
            line = line::set_date(&line, kind, t.earliest);
        }
        if t.due != old.due {
            line = line::set_date(&line, Kind::Due, t.due);
        }
        let mut next = String::new();
        if t.done != old.done {
            let repeats = line::parse(&line).is_some_and(|l| l.mark(Kind::Repeat).is_some());
            if t.done && repeats {
                next = next_line(&line, self.today).ok_or_else(repeats_there)? + eol(text);
            }
            line = line::set_done(&line, t.done, self.today);
        }

        let end = &f.raw[first.len()..];
        let (own_end, below) = match end.find('\n') {
            Some(i) => end.split_at(i + 1),
            None => (end, ""),
        };
        let mut out = format!("{next}{line}{own_end}");
        if t.notes.trim_end() == old.notes.trim_end() {
            out.push_str(below);
            return Ok((out, next.len()));
        }
        let (was, now) = (under(base), under(&f.raw));
        let ours: Vec<&str> = if t.notes.trim().is_empty() {
            vec![]
        } else {
            t.notes
                .trim_end()
                .split('\n')
                .map(|l| l.trim_end_matches('\r'))
                .collect()
        };
        let merged = merge::merge(&was.lines, &ours, &now.lines).ok_or(Trouble::Missing)?;
        let lead = if !now.lead.is_empty() {
            now.lead.clone()
        } else {
            let ws = first.len() - first[line::quote_len(first)..].trim_start().len();
            format!("{}{}", &first[..ws], read::indent_unit(text))
        };
        if !merged.is_empty() && !out.ends_with('\n') {
            // the task was the note's last line, without a line end
            out.push_str(eol(text));
            let mut below = joined("", merged, &lead, eol(text));
            below.truncate(below.trim_end_matches(['\n', '\r']).len());
            out.push_str(&below);
        } else {
            out.push_str(&joined(below, merged, &lead, eol(text)));
        }
        Ok((out, next.len()))
    }

    /// The note with the changes made here to its properties and its text.
    fn changed_note(
        &self,
        text: &str,
        base: &str,
        old: &read::Fields,
        t: &Task,
    ) -> Result<String, Trouble> {
        let mut out = text.to_string();
        let was = Props::of(base);
        // a property changed there too, and not to the same: the note wins
        let free = |p: &Props, name: &str| -> Result<(), Trouble> {
            if p.get(name) == was.get(name) && p.list(name) == was.list(name) {
                Ok(())
            } else {
                Err(Trouble::Missing)
            }
        };
        if t.notes.trim_end() != old.notes.trim_end() {
            let p = Props::of(&out);
            let (theirs, _) = read::body_lines(&out[p.body..]);
            let (lines, r) = read::body_lines(&base[was.body..]);
            let ours: Vec<&str> = lines[..r.start]
                .iter()
                .copied()
                .chain(
                    (!t.notes.trim().is_empty())
                        .then(|| t.notes.trim_end().split('\n'))
                        .into_iter()
                        .flatten()
                        .map(|l| l.trim_end_matches('\r')),
                )
                .chain(lines[r.end..].iter().copied())
                .collect();
            let merged = merge::merge(&lines, &ours, &theirs).ok_or(Trouble::Missing)?;
            let body = joined(&out[p.body..], merged, "", eol(&out));
            out = format!("{}{body}", &out[..p.body]);
        }
        if t.title != old.title && !t.title.trim().is_empty() {
            let p = Props::of(&out);
            free(&p, "title")?;
            out = p.set("title", Some(t.title.trim()))?;
        }
        for (name, new, before) in [
            ("due", t.due, old.due),
            ("scheduled", t.earliest, old.earliest),
        ] {
            if new == before {
                continue;
            }
            let p = Props::of(&out);
            free(&p, name)?;
            out = match new {
                None => p.set(name, None)?,
                Some(d) => {
                    // a time after the day stays
                    let time = p
                        .get(name)
                        .filter(|v| read::day_of(Some(v.clone())).is_some())
                        .and_then(|v| v.get(10..).map(str::to_string))
                        .unwrap_or_default();
                    p.set_raw(name, &format!("{}{time}", d.format("%Y-%m-%d")))?
                }
            };
        }
        if line::band(t.priority) != line::band(old.priority) {
            let p = Props::of(&out);
            free(&p, "priority")?;
            let word = ["none", "high", "normal", "low"][line::band(t.priority) as usize];
            out = p.set("priority", Some(word))?;
        }
        if Some(t.duration_min) != old.minutes {
            let p = Props::of(&out);
            free(&p, "timeEstimate")?;
            out = match t.duration_min {
                Some(m) => p.set_raw("timeEstimate", &m.to_string())?,
                None => p.set("timeEstimate", None)?,
            };
        }
        for tag in old.tags.iter().filter(|x| !t.tags.contains(x)) {
            let p = Props::of(&out);
            let written = p
                .list("tags")
                .into_iter()
                .find(|x| x.trim_start_matches('#') == tag);
            if let Some(w) = written {
                out = p.remove_item("tags", &w)?;
            }
        }
        for tag in t.tags.iter().filter(|x| !old.tags.contains(x)) {
            out = Props::of(&out).add_item("tags", &line::as_tag(tag))?;
        }
        if t.done != old.done {
            let p = Props::of(&out);
            if t.done && p.has("recurrence") {
                return Err(repeats_there());
            }
            let name = read::done_name(&p);
            free(&p, name)?;
            let tick = name != "status"
                || p.get(name)
                    .is_some_and(|v| matches!(v.to_lowercase().as_str(), "true" | "false"));
            let planned = p.has("status");
            out = match (tick, t.done) {
                (true, done) => p.set_raw(name, if done { "true" } else { "false" })?,
                (false, true) => p.set(name, Some("done"))?,
                (false, false) => p.set(name, Some("open"))?,
            };
            // TaskNotes keeps the day beside its status
            let p = Props::of(&out);
            if !t.done {
                out = p.set("completedDate", None)?;
            } else if planned && !tick {
                let day = self.today.format("%Y-%m-%d").to_string();
                out = p.set_raw("completedDate", &day)?;
            }
        }
        Ok(out)
    }

    /// Writes a task made here: a line at the end of the note for new
    /// tasks, or a note of its own.
    fn create(&mut self, t: &Task) -> Result<(Place, String), Trouble> {
        if self.opts.lines == VaultLines::Off {
            return self.create_note(t);
        }
        let rel = format!("{}.md", self.opts.new_note());
        let (text, exists) = match self.quiet_text(&rel) {
            Ok(t) => (t, true),
            Err(Trouble::Missing) => (String::new(), false),
            Err(e) => return Err(e),
        };
        let mut line = "- [ ] ".to_string();
        if self.opts.lines == VaultLines::Tagged {
            line += &format!("#{} ", self.opts.tag);
        }
        line += &t.title.split_whitespace().collect::<Vec<_>>().join(" ");
        for tag in &t.tags {
            line = line::add_tag(&line, tag);
        }
        line = line::set_priority(&line, t.priority);
        line = line::set_date(&line, Kind::Start, t.earliest);
        line = line::set_date(&line, Kind::Due, t.due);
        line = line::set_done(&line, t.done, self.today);
        let nl = eol(&text);
        let unit = read::indent_unit(&text);
        let mut block = format!("{line}{nl}");
        if !t.notes.trim().is_empty() {
            for l in read::reindent(t.notes.trim_end(), &unit).lines() {
                if !l.trim().is_empty() {
                    block += &format!("{unit}{l}");
                }
                block += nl;
            }
        }
        // a send that was cut off may have written it already
        if t.sending.is_some() {
            let there = tasks_of(&rel, &text, &self.opts)
                .into_iter()
                .find(|f| f.raw.trim_end() == block.trim_end());
            if let Some(f) = there {
                return Ok((f.place, f.raw));
            }
        }
        let mut new = text.clone();
        if !new.is_empty() && !new.ends_with('\n') {
            new += nl;
        }
        let last = new.lines().last().unwrap_or("");
        let in_list = last.trim().is_empty()
            || last.trim_start().starts_with(['-', '*', '+'])
            || line::indent(last) > 0;
        if !in_list {
            new += nl;
        }
        let at = new.len();
        new += &block;
        let me = tasks_of(&rel, &new, &self.opts)
            .into_iter()
            .find(|f| f.range.start == at)
            .ok_or_else(|| {
                Trouble::Never(trf(
                    "A task written at the end of “{}” would not count as one.",
                    &[&rel],
                ))
            })?;
        if exists {
            self.put_text(&rel, &text, &new)?;
        } else {
            let stamp = self.files.create(&rel, &new)?;
            self.seen(|s| s.ours.insert(rel.clone(), stamp));
        }
        Ok((me.place, me.raw))
    }

    fn create_note(&mut self, t: &Task) -> Result<(Place, String), Trouble> {
        let name = read::file_name(&t.title);
        let mut text = format!("---\ntags:\n  - {}\n---\n", self.opts.tag);
        for tag in &t.tags {
            text = Props::of(&text).add_item("tags", &line::as_tag(tag))?;
        }
        if name != t.title {
            text = Props::of(&text).set("title", Some(t.title.trim()))?;
        }
        text = Props::of(&text).set("status", Some(if t.done { "done" } else { "open" }))?;
        if line::band(t.priority) > 0 {
            let word = ["none", "high", "normal", "low"][line::band(t.priority) as usize];
            text = Props::of(&text).set("priority", Some(word))?;
        }
        for (name, day) in [("due", t.due), ("scheduled", t.earliest)] {
            if let Some(d) = day {
                text = Props::of(&text).set_raw(name, &d.format("%Y-%m-%d").to_string())?;
            }
        }
        if let Some(m) = t.duration_min {
            text = Props::of(&text).set_raw("timeEstimate", &m.to_string())?;
        }
        if !t.notes.trim().is_empty() {
            text += &format!("\n{}\n", t.notes.trim_end());
        }
        for n in 1..1000 {
            let rel = if n == 1 {
                format!("{name}.md")
            } else {
                format!("{name} {n}.md")
            };
            let mut text = text.clone();
            if n > 1 && name == t.title {
                text = Props::of(&text).set("title", Some(t.title.trim()))?;
            }
            // a send that was cut off may have written it already
            if t.sending.is_some() {
                if let Ok(Some((there, _))) = self.files.read(&rel) {
                    if there == text {
                        return self.whole_note(&rel, text);
                    }
                }
            }
            match self.files.create(&rel, &text) {
                Ok(stamp) => {
                    self.seen(|s| s.ours.insert(rel.clone(), stamp));
                    return self.whole_note(&rel, text);
                }
                Err(Trouble::Changed) => {}
                Err(e) => return Err(e),
            }
        }
        Err(Trouble::Later(
            tr("No free name for the note was found.").into(),
        ))
    }

    fn whole_note(&self, rel: &str, text: String) -> Result<(Place, String), Trouble> {
        let f = tasks_of(rel, &text, &self.opts).into_iter().next();
        f.map(|f| (f.place, f.raw)).ok_or(Trouble::Missing)
    }

    /// Takes a task out of the vault: its line with what is under it. A
    /// note stays, and only loses the tag that makes it a task.
    fn remove(&mut self, place: &Place) -> Result<(), Trouble> {
        let text = self.quiet_text(&place.path)?;
        let all = tasks_of(&place.path, &text, &self.opts);
        let Some(f) = all
            .iter()
            .filter(|f| f.place.note == place.note)
            .find(|f| f.place.sum == place.sum && f.place.nth == place.nth)
            .or_else(|| {
                let mut same = all.iter().filter(|f| f.place.sum == place.sum);
                same.next().filter(|_| same.next().is_none())
            })
            .filter(|f| f.place.note == place.note)
        else {
            return Err(Trouble::Missing);
        };
        let new = if place.note {
            self.untagged(&text)?
        } else {
            format!("{}{}", &text[..f.range.start], &text[f.range.end..])
        };
        self.put_text(&place.path, &text, &new)
    }

    /// The note without the tag that makes it a task.
    fn untagged(&self, text: &str) -> Result<String, Trouble> {
        let mut out = text.to_string();
        for name in ["tags", "tag"] {
            loop {
                let p = Props::of(&out);
                let Some(tag) = p
                    .list(name)
                    .into_iter()
                    .find(|t| line::is_tag(t.trim_start_matches('#'), &self.opts.tag))
                else {
                    break;
                };
                let new = p.remove_item(name, &tag)?;
                if new == out {
                    return Err(Unwritable.into());
                }
                out = new;
            }
        }
        let body = Props::of(&out).body;
        let mut new = out[..body].to_string();
        for l in out[body..].split_inclusive('\n') {
            if line::parse(l.trim_end()).is_some() {
                new.push_str(l);
                continue;
            }
            let mut l = l.to_string();
            while let Some(at) = self.tag_at(&l) {
                l.replace_range(at, "");
            }
            new.push_str(&l);
        }
        if read::note_is_task(&new, &Props::of(&new), &self.opts.tag) {
            return Err(Unwritable.into());
        }
        Ok(new)
    }

    /// Where the task tag is in a line of text, with the space before it.
    fn tag_at(&self, l: &str) -> Option<std::ops::Range<usize>> {
        let tag = line::tags_in(l).find(|t| line::is_tag(t, &self.opts.tag))?;
        let start = tag.as_ptr() as usize - l.as_ptr() as usize - 1;
        let end = start + 1 + tag.len();
        let before = l[..start].trim_end_matches([' ', '\t']).len();
        Some(if before > 0 { before } else { start }..end)
    }
}

fn repeats_there() -> Trouble {
    Trouble::Never(tr("This task repeats in Obsidian in a way Katlendar can’t follow. Tick it there, so its next time is set.").into())
}

/// The line for the next time of a repeating task, as the Tasks plugin
/// makes it when one is ticked: the same line with its days moved on. None
/// for a rule or a day that only the plugin can work out.
fn next_line(line: &str, today: NaiveDate) -> Option<String> {
    let t = line::parse(line)?;
    let rule = t.value(Kind::Repeat)?.trim().to_lowercase();
    if t.value(Kind::OnCompletion)
        .is_some_and(|v| v.eq_ignore_ascii_case("delete"))
    {
        return None;
    }
    let (rule, when_done) = match rule.strip_suffix("when done") {
        Some(r) => (r.trim().to_string(), true),
        None => (rule, false),
    };
    let mut words = rule.strip_prefix("every ")?.split_whitespace();
    let first = words.next()?;
    let (n, unit) = match first.parse::<u32>() {
        Ok(n) if (1..=1000).contains(&n) => (n, words.next()?),
        Ok(_) => return None,
        Err(_) => (1, first),
    };
    if words.next().is_some() {
        return None;
    }
    let kinds = [Kind::Due, Kind::Scheduled, Kind::Start];
    // the first of these counts, and the others keep their distance to it
    let day = kinds.iter().find_map(|k| t.date(*k));
    let mut out = line.to_string();
    if let Some(day) = day {
        let from = if when_done { today } else { day };
        let next = match unit {
            "day" | "days" => from + chrono::Days::new(n.into()),
            "week" | "weeks" => from + chrono::Days::new(7 * u64::from(n)),
            // a month without that day is the plugin's to decide
            "month" | "months" if from.day() <= 28 => from + Months::new(n),
            "year" | "years" if from.day() <= 28 => from + Months::new(12 * n),
            _ => return None,
        };
        for k in kinds {
            if let Some(d) = t.date(k) {
                out = line::set_date(&out, k, Some(next + (d - day)));
            }
        }
    } else if !matches!(
        unit,
        "day" | "days" | "week" | "weeks" | "month" | "months" | "year" | "years"
    ) {
        return None;
    }
    if t.mark(Kind::Created).is_some() {
        out = line::set_date(&out, Kind::Created, Some(today));
    }
    // names that belong to the one line only
    for k in [Kind::Done, Kind::Cancelled] {
        out = line::set_date(&out, k, None);
    }
    for k in [Kind::Id, Kind::DependsOn, Kind::Block] {
        out = line::remove_mark(&out, k);
    }
    Some(line::set_done(&out, false, today))
}

impl Provider for Vault {
    /// The account is listed once it has somewhere it was found.
    fn home(&self) -> Option<String> {
        Some(self.opts.folder.clone())
    }

    /// A folder is one task list, so nothing has to be moved between notes
    /// when a task changes lists here.
    fn list_calendars(&mut self) -> Result<Vec<RemoteCalendar>, SyncError> {
        let name = Path::new(&self.opts.folder)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("Obsidian");
        Ok(vec![RemoteCalendar {
            id: LIST.into(),
            name: name.to_string(),
            tasks: true,
            ..Default::default()
        }])
    }

    fn pull(
        &mut self,
        _cal: &RemoteCalendar,
        _state: Option<&str>,
        _now: NaiveDateTime,
    ) -> Result<Delta, SyncError> {
        Err(SyncError::Other(
            tr("A vault holds tasks, not events.").into(),
        ))
    }

    /// `state` is what [`known`] wrote: the tasks as they were before.
    fn pull_tasks(
        &mut self,
        _cal: &RemoteCalendar,
        state: Option<&str>,
        now: NaiveDateTime,
    ) -> Result<Delta, SyncError> {
        let mut known: Vec<Known> = match state {
            Some(s) => serde_json::from_str(s).map_err(|e| SyncError::Other(e.to_string()))?,
            None => vec![],
        };
        for k in &mut known {
            if let Some(w) = self.wrote.remove(&k.uid) {
                *k = w;
            }
        }
        known.extend(std::mem::take(&mut self.wrote).into_values());

        let notes = self
            .files
            .walk()
            .map_err(|e| SyncError::Other(files::folder_error(&self.opts.folder, &e)))?;
        if notes.files.is_empty() && !known.is_empty() {
            // a disk or a cloud folder that isn't there looks like this
            return Err(SyncError::Other(trf(
                "The folder {} holds no notes any more. Its tasks stay here until they are back.",
                &[&self.opts.folder],
            )));
        }
        // read what changed; what is still being written is left for the
        // next look, and nothing is concluded about it
        let mut unsure: HashSet<String> = HashSet::new();
        let mut now_in: HashMap<String, (Stamp, Arc<Vec<Found>>)> = HashMap::new();
        let (before, ours) = self.seen(|s| (std::mem::take(&mut s.files), s.ours.clone()));
        for (rel, stamp) in notes.files {
            let quiet = self.files.settled(&stamp) || ours.get(&rel) == Some(&stamp);
            if let Some(old) = before.get(&rel).filter(|o| o.0 == stamp) {
                now_in.insert(rel, old.clone());
            } else if !quiet {
                unsure.insert(rel);
            } else {
                match self.files.read(&rel) {
                    Ok(Some((text, stamp))) => {
                        let tasks = tasks_of(&rel, &text, &self.opts);
                        now_in.insert(rel, (stamp, Arc::new(tasks)));
                    }
                    _ => {
                        unsure.insert(rel);
                    }
                }
            }
        }
        let mut found: Vec<Found> = now_in
            .values()
            .flat_map(|(_, f)| f.iter().cloned())
            .collect();
        found.sort_by(|a, b| (&a.place.path, a.range.start).cmp(&(&b.place.path, b.range.start)));
        let unknown = |path: &str| {
            unsure.contains(path)
                || notes.unread.iter().any(|d| {
                    path.strip_prefix(d.as_str())
                        .is_some_and(|r| r.is_empty() || r.starts_with('/'))
                })
        };
        let known: Vec<(Known, Place)> = known
            .into_iter()
            .filter_map(|k| Some((Place::read(Some(&k.etag))?, k)))
            .map(|(p, k)| (k, p))
            .filter(|(_, p)| !unknown(&p.path))
            .collect();
        let before: Vec<(Place, String)> = known
            .iter()
            .map(|(k, p)| (p.clone(), k.raw.clone()))
            .collect();
        let same = read::recognise(&before, &found);

        let mut d = Delta::default();
        let mut taken = vec![None; found.len()];
        let mut gone = self.seen(|s| std::mem::take(&mut s.gone));
        let mut still_gone = HashMap::new();
        for (i, (k, p)) in known.iter().enumerate() {
            match same[i] {
                Some(j) => taken[j] = Some((k, p)),
                None => {
                    let since = gone.remove(&k.uid).unwrap_or(now);
                    if (now - since).num_seconds() >= GONE_AFTER_S {
                        d.deletes.push(RemoteKey::Href(k.uid.clone()));
                    } else {
                        still_gone.insert(k.uid.clone(), since);
                    }
                }
            }
        }
        for (f, t) in found.iter().zip(taken) {
            match t {
                Some((k, p)) => {
                    if k.raw != f.raw || *p != f.place || self.again.contains(&k.uid) {
                        d.tasks.push(read::feed(&k.uid, f, &self.opts));
                    }
                }
                None => d.tasks.push(read::feed(&super::new_uid(), f, &self.opts)),
            }
        }
        self.again.clear();
        self.seen(|s| {
            s.files = now_in;
            s.gone = still_gone;
        });
        Ok(d)
    }

    fn save_task_native(&mut self, _cal: &RemoteCalendar, t: &Task) -> Option<PushResult> {
        let uid = t.href.clone().unwrap_or_else(super::new_uid);
        let made = t.href.is_none();
        self.again.insert(uid.clone());
        Some(match self.save(t) {
            Ok((place, raw)) => {
                let etag = place.write();
                self.wrote.insert(
                    uid.clone(),
                    Known {
                        uid: uid.clone(),
                        etag: etag.clone(),
                        raw: raw.clone(),
                    },
                );
                PushResult::TaskSaved {
                    sent: Task {
                        raw: Some(raw),
                        ..t.clone()
                    },
                    uid: uid.clone(),
                    href: uid,
                    etag: Some(etag),
                }
            }
            Err(Trouble::Missing | Trouble::Changed) => PushResult::TaskConflict { task: t.id },
            // a task that is nowhere yet keeps waiting; an edit is taken
            // back, so it does not fail again every minute
            Err(Trouble::Never(why)) if !made => PushResult::TaskRefused { task: t.id, why },
            Err(Trouble::Never(why) | Trouble::Later(why)) => PushResult::Failed {
                error: SyncError::Other(why),
            },
        })
    }

    fn delete(
        &mut self,
        _cal: &RemoteCalendar,
        _href: &str,
        etag: Option<&str>,
    ) -> Result<(), SyncError> {
        let place = Place::read(etag).ok_or(SyncError::Gone)?;
        match self.remove(&place) {
            Ok(()) => Ok(()),
            // the text changed since, or it can't be taken out: it stays,
            // and comes back in
            Err(Trouble::Missing | Trouble::Never(_)) => Err(SyncError::Conflict),
            Err(Trouble::Changed) => Err(SyncError::Other(
                tr("The note is being changed right now.").into(),
            )),
            Err(Trouble::Later(why)) => Err(SyncError::Other(why)),
        }
    }
}

#[cfg(test)]
mod tests;
