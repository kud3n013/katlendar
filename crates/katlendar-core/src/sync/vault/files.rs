//! The files of a vault: finding them, reading them, and replacing one
//! without ever losing what somebody else wrote.

use crate::strings::{tr, trf};
use chrono::NaiveDate;
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, SystemTime};
use std::{fs, io};

/// A file changed more recently than this may still be being written.
pub const SETTLE: Duration = Duration::from_secs(2);
/// A longer note is left alone.
const LARGEST: u64 = 2 * 1024 * 1024;
/// How long copies of changed notes are kept.
const BACKUP_DAYS: i64 = 30;
const TEMP: &str = ".katlendar-";

/// A file as it was seen: its size and when it was changed.
pub type Stamp = (u64, SystemTime);

fn stamp(m: &fs::Metadata) -> Stamp {
    (m.len(), m.modified().unwrap_or(SystemTime::UNIX_EPOCH))
}

/// The notes of a vault.
#[derive(Debug, Default)]
pub struct Notes {
    /// path inside the vault, with `/` between its parts
    pub files: Vec<(String, Stamp)>,
    /// folders that could not be read: nothing is known about what is in
    /// them
    pub unread: Vec<String>,
}

/// Why a note was not written.
#[derive(Clone, Debug, PartialEq)]
pub enum Trouble {
    /// it is not what was read any more; read it again and start over
    Changed,
    /// it isn't there
    Missing,
    /// it can't be written, now or later, and why
    Never(String),
    /// it may work later
    Later(String),
}

#[cfg(test)]
thread_local! {
    /// What another program does between the last look and the change.
    pub(super) static IN_THE_GAP: Moment = const { Moment::new(None) };
    /// While ours is in the note's place, before it is put back.
    pub(super) static BEFORE_BACK: Moment = const { Moment::new(None) };
    /// And after the look at what came out.
    pub(super) static AFTER_IT: Moment = const { Moment::new(None) };
}
#[cfg(test)]
type Moment = std::cell::RefCell<Option<Box<dyn FnOnce()>>>;

/// One folder and what to keep to while writing in it.
#[derive(Clone, Debug)]
pub struct Files {
    /// the folder, with no links left in its path
    pub root: PathBuf,
    pub settle: Duration,
    /// where a copy of a note goes before its first change of the day
    pub backups: Option<PathBuf>,
}

/// Obsidian hides these, or a sync program made them: a copy of a note it
/// could not merge holds each of its tasks a second time.
fn skipped(name: &str) -> bool {
    let low = name.to_lowercase();
    name.starts_with('.') || low.contains(".sync-conflict-") || low.contains("conflicted copy")
}

fn is_note(name: &str) -> bool {
    name.len() > 3 && name.to_lowercase().ends_with(".md")
}

impl Files {
    pub fn open(folder: &Path, backups: Option<PathBuf>) -> io::Result<Files> {
        let root = folder.canonicalize()?;
        if !root.is_dir() {
            return Err(io::ErrorKind::NotADirectory.into());
        }
        Ok(Files {
            root,
            settle: SETTLE,
            backups,
        })
    }

    /// Every note in the folder. Links are not followed, wherever they
    /// lead.
    pub fn walk(&self) -> io::Result<Notes> {
        let mut out = Notes::default();
        let mut todo: Vec<(PathBuf, String)> = vec![(self.root.clone(), String::new())];
        while let Some((dir, rel)) = todo.pop() {
            let list = fs::read_dir(&dir).and_then(|l| l.collect::<io::Result<Vec<_>>>());
            let entries = match list {
                Ok(l) => l,
                Err(e) if rel.is_empty() => return Err(e),
                Err(_) => {
                    out.unread.push(rel);
                    continue;
                }
            };
            for e in entries {
                let name = e.file_name();
                // a name that is no text can't be linked to or kept
                let Some(name) = name.to_str() else { continue };
                if skipped(name) {
                    continue;
                }
                let path = if rel.is_empty() {
                    name.to_string()
                } else {
                    format!("{rel}/{name}")
                };
                // this looks at a link itself, not at what it leads to
                let Ok(m) = e.metadata() else {
                    out.unread.push(path);
                    continue;
                };
                if m.is_dir() {
                    todo.push((e.path(), path));
                } else if m.is_file() && is_note(name) && m.len() <= LARGEST {
                    out.files.push((path, stamp(&m)));
                }
            }
        }
        out.files.sort_by(|a, b| a.0.cmp(&b.0));
        Ok(out)
    }

    /// The full path of a note. None when it would lead out of the folder,
    /// into a hidden one, or through a link.
    pub fn path(&self, rel: &str) -> Option<PathBuf> {
        let mut at = self.root.clone();
        for part in Path::new(rel).components() {
            let Component::Normal(name) = part else {
                return None;
            };
            if name.to_str().is_none_or(skipped) {
                return None;
            }
            at.push(name);
            if fs::symlink_metadata(&at).is_ok_and(|m| m.file_type().is_symlink()) {
                return None;
            }
        }
        (at != self.root).then_some(at)
    }

    /// Whether a file changed at `s` is no longer being written.
    pub fn settled(&self, s: &Stamp) -> bool {
        // a time in the future says nothing about now
        s.1.elapsed().map_or(true, |age| age >= self.settle)
    }

    /// A note's text and stamp. None when it is no text, or was changed
    /// while it was read.
    pub fn read(&self, rel: &str) -> io::Result<Option<(String, Stamp)>> {
        let path = self.path(rel).ok_or(io::ErrorKind::NotFound)?;
        let before = stamp(&fs::symlink_metadata(&path)?);
        let bytes = fs::read(&path)?;
        let after = stamp(&fs::symlink_metadata(&path)?);
        if before != after || bytes.len() as u64 != after.0 {
            return Ok(None);
        }
        Ok(String::from_utf8(bytes).ok().map(|t| (t, after)))
    }

    /// A note's text for changing it, once nobody is writing it. `ours` is
    /// how the last change made from here left the files, which needs no
    /// waiting.
    pub fn read_quiet(&self, rel: &str, ours: &HashMap<String, Stamp>) -> Result<String, Trouble> {
        let busy = || Trouble::Later(trf("“{}” is being changed right now.", &[&rel]));
        let path = self.path(rel).ok_or(Trouble::Missing)?;
        for _ in 0..12 {
            let m = match fs::symlink_metadata(&path) {
                Ok(m) if m.is_file() => m,
                Ok(_) => return Err(Trouble::Missing),
                Err(e) if e.kind() == io::ErrorKind::NotFound => return Err(Trouble::Missing),
                Err(e) => return Err(Trouble::Later(e.to_string())),
            };
            let s = stamp(&m);
            if self.settled(&s) || ours.get(rel) == Some(&s) {
                return match self.read(rel) {
                    Ok(Some((text, _))) => Ok(text),
                    Ok(None) => {
                        let bytes = fs::read(&path).map_err(|e| Trouble::Later(e.to_string()))?;
                        Err(match String::from_utf8(bytes) {
                            Ok(_) => busy(),
                            Err(_) => Trouble::Never(trf(
                                "“{}” is not plain UTF-8 text, so it is left as it is.",
                                &[&rel],
                            )),
                        })
                    }
                    Err(e) => Err(Trouble::Later(e.to_string())),
                };
            }
            std::thread::sleep(self.settle / 4);
        }
        Err(busy())
    }

    /// Puts `new` in the place of a note that held `old`. When it is no
    /// longer `old`, also when another program writes it in that very
    /// moment, it is left as that program wrote it.
    pub fn replace(
        &self,
        rel: &str,
        old: &str,
        new: &str,
        today: NaiveDate,
    ) -> Result<Stamp, Trouble> {
        let later = |e: io::Error| Trouble::Later(e.to_string());
        let path = self.path(rel).ok_or(Trouble::Missing)?;
        let m = fs::symlink_metadata(&path).map_err(|_| Trouble::Missing)?;
        if !m.is_file() {
            return Err(Trouble::Missing);
        }
        if m.permissions().readonly() {
            return Err(Trouble::Never(trf("“{}” is write-protected.", &[&rel])));
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            // a new file would leave the other name with the old text
            if m.nlink() > 1 {
                return Err(Trouble::Never(trf(
                    "“{}” is one file under several names, so it is left as it is.",
                    &[&rel],
                )));
            }
        }
        self.back_up(rel, old, today).map_err(later)?;
        let dir = path.parent().ok_or(Trouble::Missing)?;
        // hidden, so Obsidian does not show it
        let temp = dir.join(format!("{TEMP}{}.tmp", crate::sync::new_uid()));
        let written = (|| {
            // a copy first: it carries the note's rights along
            fs::copy(&path, &temp)?;
            let mut f = fs::OpenOptions::new()
                .write(true)
                .truncate(true)
                .open(&temp)?;
            io::Write::write_all(&mut f, new.as_bytes())?;
            f.sync_all()?;
            drop(f);
            // of this file, as the note may be someone else's again by the
            // time it is in place
            fs::symlink_metadata(&temp).map(|m| stamp(&m))
        })();
        let looked = written.map_err(later).and_then(|ours| {
            let mut held = hold(&path).map_err(|_| Trouble::Changed)?;
            let mut now = vec![];
            io::Read::read_to_end(&mut held, &mut now).map_err(|_| Trouble::Changed)?;
            if now != old.as_bytes() {
                return Err(Trouble::Changed);
            }
            Ok((ours, held))
        });
        match looked {
            // held until the new text is in place
            Ok((ours, _held)) => self.swap_in(rel, &path, &temp, old, today).map(|()| ours),
            Err(e) => {
                let _ = fs::remove_file(&temp);
                Err(e)
            }
        }
    }

    /// The new text in `temp` takes the note's place. A look before that is
    /// not enough: another program can write between the look and the
    /// change. So the two swap places in one step, and what comes out is
    /// looked at.
    ///
    /// A program that is writing into the open note has emptied it by then,
    /// so it is put back and the program goes on in the note. What can still
    /// be lost: text written through a file opened before the swap without
    /// emptying it, when it comes after the look at what came out.
    pub(super) fn swap_in(
        &self,
        rel: &str,
        path: &Path,
        temp: &Path,
        old: &str,
        today: NaiveDate,
    ) -> Result<(), Trouble> {
        let later = |e: io::Error| Trouble::Later(e.to_string());
        let new = fs::read(temp).map_err(later)?;
        #[cfg(test)]
        if let Some(other) = IN_THE_GAP.take() {
            other();
        }
        let swapped = swap(path, temp).and_then(|done| match done {
            true => Ok(true),
            // Not on this disk or system. The look right before has to do:
            // what somebody writes after it is lost. Taking the note away
            // first would save that, but others would see it deleted.
            false => fs::rename(temp, path).map(|()| false),
        });
        match swapped {
            Ok(false) => return Ok(()),
            Ok(true) => {}
            Err(e) => {
                let _ = fs::remove_file(temp);
                return Err(later(e));
            }
        }
        if fs::read(temp).is_ok_and(|was| was == old.as_bytes()) {
            #[cfg(test)]
            if let Some(other) = AFTER_IT.take() {
                other();
            }
            let _ = fs::remove_file(temp);
            return Ok(());
        }
        self.put_back(rel, path, temp, &new, today)
    }

    /// Puts back what another program wrote, now in `temp`, where `ours`
    /// has just been put. If somebody has written over ours as well, that
    /// is the newest and stays, and the one before it is kept as a copy.
    /// When that can't be done as it should, the message says where the
    /// text is.
    ///
    /// A copy is kept of what is put back, too: somebody may have read ours
    /// while it was there, and write over the note with what comes of it.
    pub(super) fn put_back(
        &self,
        rel: &str,
        path: &Path,
        temp: &Path,
        ours: &[u8],
        today: NaiveDate,
    ) -> Result<(), Trouble> {
        #[cfg(test)]
        if let Some(other) = BEFORE_BACK.take() {
            other();
        }
        let theirs = fs::read(temp).unwrap_or_default();
        let swapped = matches!(swap(path, temp), Ok(true));
        if swapped && fs::read(temp).is_ok_and(|was| was == ours) {
            // only now, as the note has to be back first; through the file
            // that has the note's rights
            if !theirs.is_empty() && fs::write(temp, &theirs).is_ok() {
                let _ = self.keep(rel, temp, today);
            }
            let _ = fs::remove_file(temp);
            return Err(Trouble::Changed);
        }
        if swapped {
            let _ = swap(path, temp);
        }
        let kept = self.keep(rel, temp, today);
        // not deleted unless there is a copy: it is nobody's to lose
        if kept.is_ok() {
            let _ = fs::remove_file(temp);
            if swapped {
                return Err(Trouble::Changed);
            }
        }
        let at = kept.unwrap_or_else(|_| temp.to_path_buf());
        let why = trf(
            "Another program changed “{}” at the same moment. What it wrote is in {}.",
            &[&rel, &at.display()],
        );
        // the message goes with the next sync that works; this stays
        eprintln!("{why}");
        Err(Trouble::Later(why))
    }

    /// A copy of `file` beside the day's copy of the note, and where it is.
    fn keep(&self, rel: &str, file: &Path, today: NaiveDate) -> io::Result<PathBuf> {
        let base = self.backups.as_ref().ok_or(io::ErrorKind::NotFound)?;
        let day = base.join(today.format("%Y-%m-%d").to_string());
        let stem = rel.get(..rel.len() - 3).unwrap_or(rel);
        let to = day.join(format!("{stem} {}.md", crate::sync::new_uid()));
        if let Some(dir) = to.parent() {
            fs::create_dir_all(dir)?;
        }
        fs::copy(file, &to).map(|_| to)
    }

    /// Makes a new note; never writes over one that is there.
    pub fn create(&self, rel: &str, text: &str) -> Result<Stamp, Trouble> {
        let later = |e: io::Error| Trouble::Later(e.to_string());
        let path = self
            .path(rel)
            .ok_or_else(|| Trouble::Never(trf("“{}” can’t be the name of a note.", &[&rel])))?;
        let mut f = match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => return Err(Trouble::Changed),
            f => f.map_err(later)?,
        };
        io::Write::write_all(&mut f, text.as_bytes()).map_err(later)?;
        f.sync_all().map_err(later)?;
        fs::symlink_metadata(&path)
            .map(|m| stamp(&m))
            .map_err(later)
    }

    /// Keeps the note as it was before its first change of the day, and
    /// lets go of copies older than a month.
    fn back_up(&self, rel: &str, old: &str, today: NaiveDate) -> io::Result<()> {
        let Some(base) = &self.backups else {
            return Ok(());
        };
        let to = base.join(today.format("%Y-%m-%d").to_string()).join(rel);
        if to.exists() {
            return Ok(());
        }
        if let Some(dir) = to.parent() {
            fs::create_dir_all(dir)?;
        }
        fs::write(&to, old)?;
        for e in fs::read_dir(base)?.flatten() {
            let day = e
                .file_name()
                .to_str()
                .and_then(|n| NaiveDate::parse_from_str(n, "%Y-%m-%d").ok());
            if day.is_some_and(|d| (today - d).num_days() > BACKUP_DAYS) {
                let _ = fs::remove_dir_all(e.path());
            }
        }
        Ok(())
    }
}

/// Lets two files swap places in one step. False when this disk or system
/// has no such step; then nothing was done.
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn swap(note: &Path, temp: &Path) -> io::Result<bool> {
    use rustix::fs::{renameat_with, RenameFlags, CWD};
    use rustix::io::Errno;
    // the note first: what watches the folder then hears of its new text
    // last, and not that it left
    match renameat_with(CWD, note, CWD, temp, RenameFlags::EXCHANGE) {
        Ok(()) => Ok(true),
        Err(e) if [Errno::INVAL, Errno::NOSYS, Errno::NOTSUP, Errno::OPNOTSUPP].contains(&e) => {
            Ok(false)
        }
        Err(e) => Err(e.into()),
    }
}

/// Windows has none: `ReplaceFileW` takes the note away for a moment, which
/// other programs see as deleted. [`hold`] does its part there.
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn swap(_note: &Path, _temp: &Path) -> io::Result<bool> {
    Ok(false)
}

/// Opens a note for the last look. On Windows nobody else can write into it
/// while it is open, only put another file in its place, as is done here;
/// and it can't be opened while somebody is writing.
pub(super) fn hold(note: &Path) -> io::Result<fs::File> {
    let mut how = fs::OpenOptions::new();
    how.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{FILE_SHARE_DELETE, FILE_SHARE_READ};
        how.share_mode(FILE_SHARE_READ | FILE_SHARE_DELETE);
    }
    how.open(note)
}

/// Words for a folder that can't be read.
pub fn folder_error(folder: &str, e: &io::Error) -> String {
    match e.kind() {
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory => trf(
            "The folder {} isn’t there. Its tasks stay here until it is back.",
            &[&folder],
        ),
        io::ErrorKind::PermissionDenied => trf("Katlendar may not read the folder {}.", &[&folder]),
        _ => format!("{} {e}", tr("The folder could not be read.")),
    }
}
