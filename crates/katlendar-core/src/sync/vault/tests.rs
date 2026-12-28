//! The provider on made-up vaults in a temp folder.

use super::*;
use crate::model::Task;
use std::fs;
use std::time::{Duration, SystemTime};

struct Box_ {
    dir: PathBuf,
    cache: VaultCache,
    opts: VaultOptions,
    /// the tasks as Katlendar has them, kept in step as the engine does it
    tasks: Vec<Task>,
    clock: NaiveDateTime,
}

impl Drop for Box_ {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn day(s: &str) -> NaiveDate {
    NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
}

impl Box_ {
    fn new(lines: VaultLines, notes: bool) -> Box_ {
        let dir = std::env::temp_dir().join(format!("katlendar-vault-{}", crate::sync::new_uid()));
        fs::create_dir_all(dir.join("vault/.obsidian")).unwrap();
        Box_ {
            opts: VaultOptions {
                folder: dir.join("vault").to_str().unwrap().into(),
                notes,
                lines,
                ..Default::default()
            },
            dir,
            cache: VaultCache::default(),
            tasks: vec![],
            clock: day("2027-01-10").and_hms_opt(9, 0, 0).unwrap(),
        }
    }
    fn put(&self, rel: &str, text: &str) {
        let p = self.dir.join("vault").join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }
    fn text(&self, rel: &str) -> String {
        fs::read_to_string(self.dir.join("vault").join(rel)).unwrap()
    }
    /// All that is in the copies of the clock's day.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn kept(&self) -> String {
        let day = self.dir.join("backups/2027-01-10");
        fs::read_dir(day)
            .into_iter()
            .flatten()
            .map(|e| fs::read_to_string(e.unwrap().path()).unwrap())
            .collect()
    }
    fn vault(&self) -> Vault {
        let mut files =
            Files::open(Path::new(&self.opts.folder), Some(self.dir.join("backups"))).unwrap();
        files.settle = Duration::ZERO;
        Vault::new(
            files,
            self.opts.clone(),
            self.cache.clone(),
            self.clock.date(),
        )
    }
    fn known(&self) -> String {
        let k: Vec<Known> = self
            .tasks
            .iter()
            .filter_map(|t| {
                Some(Known {
                    uid: t.href.clone()?,
                    etag: t.etag.clone()?,
                    raw: t.raw.clone()?,
                })
            })
            .collect();
        serde_json::to_string(&k).unwrap()
    }
    fn pull_with(&mut self, v: &mut Vault) -> Result<Delta, SyncError> {
        self.clock += chrono::Duration::seconds(60);
        let d = v.pull_tasks(&RemoteCalendar::default(), Some(&self.known()), self.clock)?;
        self.tasks.retain(|t| {
            !d.deletes
                .contains(&RemoteKey::Href(t.href.clone().unwrap()))
        });
        for f in &d.tasks {
            let i = match self.tasks.iter().position(|t| t.href == f.href) {
                Some(i) => i,
                None => {
                    self.tasks.push(Task {
                        id: self.tasks.len() as u64 + 1,
                        ..Default::default()
                    });
                    self.tasks.len() - 1
                }
            };
            let t = &mut self.tasks[i];
            let x = f.extra.clone().unwrap();
            t.title = f.title.clone();
            t.notes = f.notes.clone();
            t.due = f.due;
            t.done = f.done;
            t.priority = f.priority;
            t.tags = x.tags;
            t.earliest = x.earliest.unwrap();
            t.duration_min = x.duration_min.unwrap_or(t.duration_min);
            t.href = f.href.clone();
            t.etag = f.etag.clone();
            t.raw = f.raw.clone();
        }
        Ok(d)
    }
    fn pull(&mut self) -> Delta {
        let mut v = self.vault();
        self.pull_with(&mut v).unwrap()
    }
    fn task(&self, title: &str) -> Task {
        self.tasks
            .iter()
            .find(|t| t.title == title)
            .unwrap_or_else(|| panic!("no {title}: {:?}", self.titles()))
            .clone()
    }
    fn titles(&self) -> Vec<&str> {
        self.tasks.iter().map(|t| t.title.as_str()).collect()
    }
    /// Changes a task here, sends it, and pulls.
    fn change(&mut self, title: &str, f: impl FnOnce(&mut Task)) -> PushResult {
        let mut t = self.task(title);
        f(&mut t);
        self.send(t)
    }
    fn send(&mut self, t: Task) -> PushResult {
        let mut v = self.vault();
        let r = v.save_task_native(&RemoteCalendar::default(), &t).unwrap();
        if let PushResult::TaskSaved {
            sent, href, etag, ..
        } = &r
        {
            let mut t = sent.clone();
            (t.href, t.etag) = (Some(href.clone()), etag.clone());
            match self.tasks.iter_mut().find(|x| x.id == t.id) {
                Some(x) => *x = t,
                None => self.tasks.push(t),
            }
        }
        self.pull_with(&mut v).unwrap();
        r
    }
    fn delete(&mut self, title: &str) -> Result<(), SyncError> {
        let t = self.task(title);
        let mut v = self.vault();
        self.tasks.retain(|x| x.id != t.id);
        v.delete(
            &RemoteCalendar::default(),
            t.href.as_deref().unwrap(),
            t.etag.as_deref(),
        )
    }
}

fn saved(r: &PushResult) -> bool {
    matches!(r, PushResult::TaskSaved { .. })
}

const LIST_NOTE: &str = "# Home\r\n\r\nSome text with #task in it.\n\n- [ ] #task Paint the wall 📅 2027-01-15\r\n\t- [ ] buy paint\n\t\t- [x] pick a colour\r\n\n\t  see [[Colours]]\n- [ ] no tag\n- [ ] #task Last one";

#[test]
fn reads_tagged_lines_with_what_is_under_them() {
    let mut b = Box_::new(VaultLines::Tagged, false);
    b.put("Home.md", LIST_NOTE);
    b.put(
        "a/b/Deep.MD",
        "> [!todo]\n> - [ ] Ask #task\n>   - [ ] sub\n",
    );
    b.put(
        "code.md",
        "```\n- [ ] #task in code\n```\n%%\n- [ ] #task in a comment\n%%\n- [ ] #task after\n",
    );
    b.put(".trash/x.md", "- [ ] #task binned\n");
    b.put(".obsidian/x.md", "- [ ] #task set\n");
    b.put("x.sync-conflict-20270101.md", "- [ ] #task twice\n");
    b.put("notes.txt", "- [ ] #task no note\n");
    b.pull();
    let mut t = b.titles();
    t.sort();
    assert_eq!(t, ["Ask", "Last one", "Paint the wall", "after"]);
    let t = b.task("Paint the wall");
    assert_eq!(t.due, Some(day("2027-01-15")));
    assert_eq!(
        t.notes,
        "- [ ] buy paint\n\t- [x] pick a colour\n\n  see [[Colours]]"
    );
    assert_eq!(b.task("Ask").notes, "- [ ] sub");
    // nothing changed: nothing comes back
    let d = b.pull();
    assert!(d.tasks.is_empty() && d.deletes.is_empty());
}

#[test]
fn every_line_can_be_a_task_but_not_its_subtasks() {
    let mut b = Box_::new(VaultLines::All, false);
    b.put("Home.md", LIST_NOTE);
    b.pull();
    assert_eq!(b.titles(), ["Paint the wall", "no tag", "Last one"]);
}

#[test]
fn a_change_here_touches_only_its_line() {
    let mut b = Box_::new(VaultLines::Tagged, false);
    b.put("Home.md", LIST_NOTE);
    b.pull();
    let uid = b.task("Paint the wall").href;
    assert!(saved(&b.change("Paint the wall", |t| {
        t.done = true;
        t.title = "Paint the door".into();
        t.due = Some(day("2027-02-01"));
        t.priority = 1;
        t.tags = vec!["diy".into()];
    })));
    let want = LIST_NOTE.replace(
        "- [ ] #task Paint the wall 📅 2027-01-15",
        "- [x] #task Paint the door #diy 📅 2027-02-01 ⏫ ✅ 2027-01-10",
    );
    assert_eq!(b.text("Home.md"), want);
    assert_eq!(b.task("Paint the door").href, uid);
    // the last line has no line end, and gets none
    assert!(saved(&b.change("Last one", |t| t.done = true)));
    assert_eq!(
        b.text("Home.md"),
        want.replace("- [ ] #task Last", "- [x] #task Last")
    );
    // a copy from before the first change is kept
    let kept = b.dir.join("backups/2027-01-10/Home.md");
    assert_eq!(fs::read_to_string(kept).unwrap(), LIST_NOTE);
    // nothing else is left lying about
    assert_eq!(fs::read_dir(b.dir.join("vault")).unwrap().count(), 2);
}

#[test]
fn subtasks_change_line_by_line() {
    let mut b = Box_::new(VaultLines::Tagged, false);
    b.put("Home.md", LIST_NOTE);
    b.pull();
    assert!(saved(&b.change("Paint the wall", |t| {
        t.notes = t.notes.replace("[ ] buy", "[x] buy") + "\n- [ ] new\n\t- [ ] deeper";
    })));
    let want = LIST_NOTE.replace("[ ] buy", "[x] buy").replace(
        "[[Colours]]\n",
        "[[Colours]]\n\t- [ ] new\r\n\t\t- [ ] deeper\r\n",
    );
    assert_eq!(b.text("Home.md"), want);
    // the first subtask of a last line without a line end
    assert!(saved(&b.change("Last one", |t| t.notes = "- [ ] a".into())));
    assert_eq!(b.text("Home.md"), want.clone() + "\r\n\t- [ ] a");
    assert!(saved(&b.change("Last one", |t| t.notes = String::new())));
    assert_eq!(b.text("Home.md").trim_end(), want);
}

#[test]
fn both_sides_change_different_lines() {
    let mut b = Box_::new(VaultLines::Tagged, false);
    b.put("Home.md", LIST_NOTE);
    b.pull();
    // Obsidian ticks a subtask and adds lines while the title changes here
    let there = format!(
        "New first line\n{}",
        LIST_NOTE.replace("[ ] buy paint", "[x] buy paint")
    );
    b.put("Home.md", &there);
    assert!(saved(&b.change("Paint the wall", |t| {
        t.title = "Paint it".into();
        t.notes += "\n- [ ] more";
    })));
    assert_eq!(
        b.text("Home.md"),
        there
            .replace("Paint the wall", "Paint it")
            .replace("[[Colours]]\n", "[[Colours]]\n\t- [ ] more\n")
    );
    assert!(b.task("Paint it").notes.starts_with("- [x] buy paint"));
}

#[test]
fn the_same_line_changed_on_both_sides_is_a_conflict() {
    let mut b = Box_::new(VaultLines::Tagged, false);
    b.put("Home.md", LIST_NOTE);
    b.pull();
    let there = LIST_NOTE.replace("Paint the wall", "Paint the walls");
    b.put("Home.md", &there);
    let r = b.change("Paint the wall", |t| t.done = true);
    assert!(matches!(r, PushResult::TaskConflict { .. }));
    assert_eq!(b.text("Home.md"), there);
    // the note's words come in under the same task
    assert_eq!(b.tasks.len(), 2);
    assert!(!b.task("Paint the walls").done);
    // and a subtask
    let there = there.replace("buy paint", "buy red paint");
    b.put("Home.md", &there);
    let r = b.change("Paint the walls", |t| {
        t.notes = t.notes.replace("buy paint", "buy blue paint")
    });
    assert!(matches!(r, PushResult::TaskConflict { .. }));
    assert_eq!(b.text("Home.md"), there);
}

#[test]
fn a_line_is_known_again_after_edits_and_moves() {
    let mut b = Box_::new(VaultLines::All, false);
    b.put(
        "A.md",
        "- [ ] milk\n- [ ] milk\n- [ ] call Anna about the car\n- [ ] keep\n",
    );
    b.put("B.md", "- [ ] other\n");
    b.pull();
    let id = |b: &Box_, t: &str| b.task(t).href;
    let (car, keep, other) = (
        id(&b, "call Anna about the car"),
        id(&b, "keep"),
        id(&b, "other"),
    );
    let milks: Vec<_> = b
        .tasks
        .iter()
        .filter(|t| t.title == "milk")
        .map(|t| t.href.clone())
        .collect();
    // edited, moved within the note, moved to another one, and re-dated
    b.put(
        "A.md",
        "Intro\n- [x] keep 📅 2027-01-20\n- [ ] milk\n- [ ] milk\n",
    );
    b.put("B.md", "- [ ] other\n- [ ] call Anna about the car\n");
    let d = b.pull();
    assert!(d.deletes.is_empty());
    assert_eq!(b.tasks.len(), 5);
    assert_eq!(id(&b, "call Anna about the car"), car);
    assert_eq!(id(&b, "keep"), keep);
    b.put("B.md", "- [ ] other\n- [ ] call Anna about the red car!\n");
    b.pull();
    assert_eq!(id(&b, "call Anna about the red car!"), car);
    // a renamed file keeps even its two lines of milk
    fs::rename(b.dir.join("vault/A.md"), b.dir.join("vault/C.md")).unwrap();
    b.pull();
    let now: Vec<_> = b
        .tasks
        .iter()
        .filter(|t| t.title == "milk")
        .map(|t| t.href.clone())
        .collect();
    assert_eq!(now, milks);
    assert_eq!(id(&b, "other"), other);
    assert_eq!(b.tasks.len(), 5);
}

#[test]
fn a_change_here_follows_a_line_that_moved_to_another_note() {
    let mut b = Box_::new(VaultLines::All, false);
    b.put("A.md", "- [ ] one\n- [ ] two\n");
    b.put("B.md", "text\n");
    b.pull();
    b.put("A.md", "- [ ] two\n");
    b.put("B.md", "text\n- [ ] one\n");
    assert!(saved(&b.change("one", |t| t.done = true)));
    assert_eq!(b.text("B.md"), "text\n- [x] one\n");
    assert_eq!(b.tasks.len(), 2);
}

#[test]
fn the_right_one_of_two_same_lines_is_ticked() {
    let mut b = Box_::new(VaultLines::All, false);
    b.put("A.md", "# Mon\n- [ ] milk\n# Tue\n- [ ] milk\n");
    b.pull();
    let mut second = b.tasks[1].clone();
    second.done = true;
    // one more came in meanwhile: which one is meant is not clear
    b.put("A.md", "- [ ] milk\n# Mon\n- [ ] milk\n# Tue\n- [ ] milk\n");
    let before = b.text("A.md");
    assert!(matches!(
        b.send(second.clone()),
        PushResult::TaskConflict { .. }
    ));
    assert_eq!(b.text("A.md"), before);
    b.put("A.md", "new\n# Mon\n- [ ] milk\n# Tue\n- [ ] milk\n");
    assert!(saved(&b.send(second)));
    assert_eq!(
        b.text("A.md"),
        "new\n# Mon\n- [ ] milk\n# Tue\n- [x] milk\n"
    );
}

#[test]
fn a_task_leaves_only_when_it_stays_gone() {
    let mut b = Box_::new(VaultLines::All, false);
    b.put("A.md", "- [ ] one\n- [ ] two\n");
    b.pull();
    b.put("A.md", "- [ ] two\n");
    let d = b.pull();
    assert!(d.deletes.is_empty());
    assert_eq!(b.pull().deletes.len(), 1);
    assert_eq!(b.titles(), ["two"]);
}

#[test]
fn a_vault_that_is_away_loses_nothing() {
    let mut b = Box_::new(VaultLines::All, false);
    b.put("A.md", "- [ ] one\n");
    b.pull();
    fs::rename(b.dir.join("vault/A.md"), b.dir.join("A.md")).unwrap();
    for _ in 0..3 {
        let mut v = b.vault();
        assert!(b.pull_with(&mut v).is_err());
    }
    let mut v = b.vault();
    fs::remove_dir_all(b.dir.join("vault")).unwrap();
    assert!(b.pull_with(&mut v).is_err());
    assert_eq!(b.tasks.len(), 1);
    fs::create_dir_all(b.dir.join("vault")).unwrap();
    fs::rename(b.dir.join("A.md"), b.dir.join("vault/A.md")).unwrap();
    let d = b.pull();
    assert!(d.tasks.is_empty() && d.deletes.is_empty());
}

#[test]
fn a_note_that_is_being_written_is_left_to_settle() {
    let mut b = Box_::new(VaultLines::All, false);
    b.put("A.md", "- [ ] one\n- [ ] two\n");
    b.pull();
    // a sync program has emptied the file and not filled it again
    b.put("A.md", "");
    for _ in 0..3 {
        let mut v = b.vault();
        v.files.settle = Duration::from_secs(60);
        let d = b.pull_with(&mut v).unwrap();
        assert!(d.deletes.is_empty() && d.tasks.is_empty());
    }
    let mut t = b.task("one");
    t.done = true;
    let mut v = b.vault();
    v.files.settle = Duration::from_millis(400);
    // the rest arrives while the change waits for the file to be quiet
    let path = b.dir.join("vault/A.md");
    let other = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(200));
        fs::write(path, "- [ ] one\n- [ ] two\n- [ ] three\n").unwrap();
    });
    let r = v.save_task_native(&RemoteCalendar::default(), &t).unwrap();
    other.join().unwrap();
    assert!(saved(&r), "{r:?}");
    assert_eq!(b.text("A.md"), "- [x] one\n- [ ] two\n- [ ] three\n");
}

#[test]
fn a_note_changed_in_the_last_moment_is_not_written_over() {
    let b = Box_::new(VaultLines::All, false);
    b.put("A.md", "new words\n");
    let v = b.vault();
    let r = v
        .files
        .replace("A.md", "old words\n", "ours\n", day("2027-01-10"));
    assert_eq!(r, Err(Trouble::Changed));
    assert_eq!(b.text("A.md"), "new words\n");
    assert_eq!(fs::read_dir(b.dir.join("vault")).unwrap().count(), 2);
    assert_eq!(v.files.create("A.md", "x"), Err(Trouble::Changed));
    assert_eq!(b.text("A.md"), "new words\n");
}

/// The same between the last look and the change, where no look helps.
#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn what_is_written_after_the_last_look_is_put_back() {
    let b = Box_::new(VaultLines::All, false);
    let path = b.dir.join("vault/A.md");
    let v = b.vault();
    let today = day("2027-01-10");
    let left = || fs::read_dir(b.dir.join("vault")).unwrap().count();
    let replace = |gap: Box<dyn FnOnce()>| {
        b.put("A.md", "old words\n");
        files::IN_THE_GAP.set(Some(gap));
        v.files.replace("A.md", "old words\n", "ours\n", today)
    };

    // by another file in its place, as careful programs do it
    let (to, new) = (path.clone(), path.with_extension("other"));
    let r = replace(Box::new(move || {
        fs::write(&new, "new words\n").unwrap();
        fs::rename(&new, &to).unwrap();
    }));
    assert_eq!(r, Err(Trouble::Changed));
    assert_eq!(b.text("A.md"), "new words\n");
    assert_eq!(left(), 2);

    // into the file itself
    let to = path.clone();
    let r = replace(Box::new(move || fs::write(to, "new words\n").unwrap()));
    assert_eq!(r, Err(Trouble::Changed));
    assert_eq!(b.text("A.md"), "new words\n");

    // and one that has only begun: it goes on in the note, not in a file
    // that is gone
    let to = path.clone();
    let open = std::rc::Rc::new(std::cell::RefCell::new(None));
    let there = open.clone();
    let r = replace(Box::new(move || {
        *there.borrow_mut() = Some(fs::File::create(to).unwrap());
    }));
    assert_eq!(r, Err(Trouble::Changed));
    let mut f = open.take().unwrap();
    std::io::Write::write_all(&mut f, b"new words\n").unwrap();
    assert_eq!(b.text("A.md"), "new words\n");
    assert_eq!(left(), 2);

    assert!(replace(Box::new(|| ())).is_ok());
    assert_eq!(b.text("A.md"), "ours\n");
    assert_eq!(left(), 2);

    // somebody wrote again before it was back: both are kept
    let temp = b.dir.join("vault/.t.tmp");
    b.put("A.md", "newest\n");
    fs::write(&temp, "new words\n").unwrap();
    let r = v
        .files
        .put_back("A.md", &path, &temp, "ours\n".as_bytes(), today);
    assert_eq!(r, Err(Trouble::Changed));
    assert_eq!(b.text("A.md"), "newest\n");
    assert!(!temp.exists());
    assert!(b.kept().contains("new words\n"));

    // with nowhere to keep it, it stays where it is, and the message says so
    let mut bare = v.files.clone();
    bare.backups = None;
    fs::write(&temp, "new words\n").unwrap();
    let r = bare.put_back("A.md", &path, &temp, "ours\n".as_bytes(), today);
    assert!(matches!(r, Err(Trouble::Later(why)) if why.contains(temp.to_str().unwrap())));
    assert_eq!(b.text("A.md"), "newest\n");
    assert_eq!(fs::read_to_string(&temp).unwrap(), "new words\n");
}

/// Until the note is put back, others see ours in its place. One that reads
/// it then, and writes when it is back, writes over what was put back.
#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn what_was_put_back_is_kept_when_it_is_written_over() {
    let b = Box_::new(VaultLines::All, false);
    let path = b.dir.join("vault/A.md");
    let v = b.vault();
    b.put("A.md", "old words\n");
    let to = path.clone();
    files::IN_THE_GAP.set(Some(Box::new(move || {
        fs::write(to, "old words\nline 1\n").unwrap()
    })));
    let saw = std::rc::Rc::new(std::cell::RefCell::new(String::new()));
    let (there, from) = (saw.clone(), path.clone());
    files::BEFORE_BACK.set(Some(Box::new(move || {
        *there.borrow_mut() = fs::read_to_string(from).unwrap();
    })));
    let r = v
        .files
        .replace("A.md", "old words\n", "ours\n", day("2027-01-10"));
    assert_eq!(r, Err(Trouble::Changed));
    assert_eq!(b.text("A.md"), "old words\nline 1\n");
    assert_eq!(saw.take(), "ours\n");

    fs::write(&path, "ours\nline 2\n").unwrap();
    assert!(b.kept().contains("line 1\n"), "{}", b.kept());

    // nothing to keep of a note that was only emptied
    let before = b.kept();
    b.put("A.md", "old words\n");
    files::IN_THE_GAP.set(Some(Box::new(move || fs::write(path, "").unwrap())));
    let r = v
        .files
        .replace("A.md", "old words\n", "ours\n", day("2027-01-10"));
    assert_eq!(r, Err(Trouble::Changed));
    assert_eq!(b.kept(), before);
    let copies = fs::read_dir(b.dir.join("backups/2027-01-10")).unwrap();
    assert_eq!(copies.count(), 2);
}

/// A write that comes when the swap has been looked at and is done.
#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn a_write_right_after_a_change() {
    use std::io::Write;
    let b = Box_::new(VaultLines::All, false);
    let path = b.dir.join("vault/A.md");
    let v = b.vault();
    let replace = || {
        let r = v
            .files
            .replace("A.md", "old words\n", "ours\n", day("2027-01-10"));
        assert!(r.is_ok());
    };

    // it opens the note now: it writes over ours, as at any other time
    b.put("A.md", "old words\n");
    let to = path.clone();
    files::AFTER_IT.set(Some(Box::new(move || fs::write(to, "theirs\n").unwrap())));
    replace();
    assert_eq!(b.text("A.md"), "theirs\n");

    // it had the note open since before, and did not empty it: this is what
    // can still be lost, as with any program that puts files in place
    b.put("A.md", "old words\n");
    let mut f = fs::OpenOptions::new().append(true).open(&path).unwrap();
    files::AFTER_IT.set(Some(Box::new(move || f.write_all(b"more\n").unwrap())));
    replace();
    assert_eq!(b.text("A.md"), "ours\n");
}

/// On Windows nobody can write into the note from the last look on.
#[cfg(windows)]
#[test]
fn a_note_is_held_from_the_last_look_on() {
    let b = Box_::new(VaultLines::All, false);
    b.put("A.md", "old words\n");
    let path = b.dir.join("vault/A.md");
    let held = files::hold(&path).unwrap();
    assert!(fs::write(&path, "x").is_err());
    let temp = path.with_extension("t");
    fs::write(&temp, "ours\n").unwrap();
    fs::rename(&temp, &path).unwrap();
    drop(held);
    assert_eq!(b.text("A.md"), "ours\n");
    // and it is not taken while somebody is writing
    let writing = fs::OpenOptions::new().write(true).open(&path).unwrap();
    let v = b.vault();
    let change = || {
        v.files
            .replace("A.md", "ours\n", "new\n", day("2027-01-10"))
    };
    assert_eq!(change(), Err(Trouble::Changed));
    drop(writing);
    assert!(change().is_ok());
    assert_eq!(b.text("A.md"), "new\n");
}

/// Another program keeps adding lines while tasks are ticked here: every
/// line it wrote has to be there in the end. Not on Windows, where files
/// can't swap places, and one put in the note's place in the very moment of
/// a change is still lost.
#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn nothing_is_lost_while_another_program_writes() {
    let mut b = Box_::new(VaultLines::All, false);
    let start: String = (0..20).map(|i| format!("- [ ] task {i}\n")).collect();
    b.put("A.md", &start);
    b.pull();
    let path = b.dir.join("vault/A.md");
    let other = std::thread::spawn(move || {
        for i in 0..20 {
            std::thread::sleep(Duration::from_millis(15));
            // as a careful program does it: read, then swap in
            let text = fs::read_to_string(&path).unwrap() + &format!("line {i}\n");
            let temp = path.with_extension("other");
            fs::write(&temp, text).unwrap();
            fs::rename(&temp, &path).unwrap();
        }
    });
    let mut ticked = 0;
    for i in 0..20 {
        let mut t = b.task(&format!("task {i}"));
        t.done = true;
        let mut v = b.vault();
        v.files.settle = Duration::from_millis(4);
        if saved(&v.save_task_native(&RemoteCalendar::default(), &t).unwrap()) {
            ticked += 1;
        }
    }
    other.join().unwrap();
    let text = b.text("A.md");
    let kept = b.kept();
    // the other program can write over a tick, as it reads and writes with
    // no care for us; but no line of either is ever lost: at worst, when it
    // writes twice within one change here, one is in the copy that was kept
    for i in 0..20 {
        assert_eq!(text.matches(&format!("] task {i}\n")).count(), 1, "{text}");
        let line = format!("line {i}\n");
        assert!(text.contains(&line) || kept.contains(&line), "{line}{text}");
    }
    assert!(ticked > 0);
}

#[cfg(unix)]
#[test]
fn links_and_protected_files_are_left_alone() {
    use std::os::unix::fs::{symlink, PermissionsExt};
    let mut b = Box_::new(VaultLines::All, false);
    fs::create_dir_all(b.dir.join("outside")).unwrap();
    fs::write(b.dir.join("outside/x.md"), "- [ ] outside\n").unwrap();
    b.put("A.md", "- [ ] one\n");
    b.put("P.md", "- [ ] locked\n");
    b.put("H.md", "- [ ] twice\n");
    symlink(b.dir.join("outside"), b.dir.join("vault/dir")).unwrap();
    symlink(b.dir.join("outside/x.md"), b.dir.join("vault/file.md")).unwrap();
    b.pull();
    assert_eq!(b.titles(), ["one", "twice", "locked"]);
    let v = b.vault();
    for p in [
        "dir/x.md",
        "file.md",
        "../outside/x.md",
        "/etc/x.md",
        ".obsidian/x.md",
        "",
    ] {
        assert_eq!(v.files.path(p), None, "{p}");
    }
    // a file swapped for a link after it was read
    let a = b.dir.join("vault/A.md");
    fs::remove_file(&a).unwrap();
    symlink(b.dir.join("outside/x.md"), &a).unwrap();
    assert!(!saved(&b.change("one", |t| t.done = true)));
    assert_eq!(
        fs::read_to_string(b.dir.join("outside/x.md")).unwrap(),
        "- [ ] outside\n"
    );
    // a locked file: the change is refused, and what the note says is back
    let p = b.dir.join("vault/P.md");
    fs::set_permissions(&p, fs::Permissions::from_mode(0o444)).unwrap();
    let r = b.change("locked", |t| t.done = true);
    assert!(matches!(r, PushResult::TaskRefused { .. }));
    assert!(!b.task("locked").done);
    fs::hard_link(b.dir.join("vault/H.md"), b.dir.join("H2.md")).unwrap();
    let r = b.change("twice", |t| t.done = true);
    assert!(matches!(r, PushResult::TaskRefused { .. }));
    // rights are kept
    b.put("R.md", "- [ ] rights\n");
    let p = b.dir.join("vault/R.md");
    fs::set_permissions(&p, fs::Permissions::from_mode(0o640)).unwrap();
    b.pull();
    assert!(saved(&b.change("rights", |t| t.done = true)));
    assert_eq!(
        fs::metadata(&p).unwrap().permissions().mode() & 0o777,
        0o640
    );
}

#[test]
fn text_that_is_not_utf8_is_left_alone() {
    let mut b = Box_::new(VaultLines::All, false);
    b.put("A.md", "\u{feff}- [ ] one\n");
    let latin = b"- [ ] caf\xe9\n";
    fs::write(b.dir.join("vault/L.md"), latin).unwrap();
    b.pull();
    assert_eq!(b.titles(), ["one"]);
    assert!(saved(&b.change("one", |t| t.done = true)));
    assert_eq!(b.text("A.md"), "\u{feff}- [x] one\n");
    assert_eq!(fs::read(b.dir.join("vault/L.md")).unwrap(), latin);
}

#[test]
fn deleting_a_line_takes_what_is_under_it() {
    let mut b = Box_::new(VaultLines::Tagged, false);
    b.put("Home.md", LIST_NOTE);
    b.pull();
    b.delete("Paint the wall").unwrap();
    assert_eq!(
        b.text("Home.md"),
        "# Home\r\n\r\nSome text with #task in it.\n\n- [ ] no tag\n- [ ] #task Last one"
    );
    // a line that got another subtask since is not thrown away
    b.pull();
    b.put("Home.md", "- [ ] #task Last one\n\t- [ ] new\n");
    assert_eq!(b.delete("Last one"), Err(SyncError::Conflict));
    assert_eq!(b.text("Home.md"), "- [ ] #task Last one\n\t- [ ] new\n");
    b.pull();
    assert_eq!(b.titles(), ["Last one"]);
}

#[test]
fn new_tasks_go_to_the_end_of_their_note() {
    let mut b = Box_::new(VaultLines::Tagged, true);
    let t = Task {
        id: 9,
        title: "Call  Bob".into(),
        due: Some(day("2027-01-12")),
        priority: 5,
        tags: vec!["work".into()],
        notes: "- [ ] find number\nask about\n\nthe car".into(),
        ..Default::default()
    };
    assert!(saved(&b.send(t.clone())));
    let first = "- [ ] #task Call Bob #work 🔼 📅 2027-01-12\n\t- [ ] find number\n\task about\n\n\tthe car\n";
    assert_eq!(b.text("Tasks.md"), first);
    assert_eq!(b.titles(), ["Call Bob"]);
    assert_eq!(b.task("Call Bob").notes, t.notes);
    // after text there is a blank line between, after a list there is none
    b.put("Tasks.md", "# Inbox\nwords");
    let two = Task {
        id: 10,
        title: "Two".into(),
        ..Default::default()
    };
    assert!(saved(&b.send(two.clone())));
    assert_eq!(b.text("Tasks.md"), "# Inbox\nwords\n\n- [ ] #task Two\n");
    // a send whose reply was lost does not make it twice
    let again = Task {
        sending: Some(b.clock),
        ..two
    };
    b.tasks.clear();
    assert!(saved(&b.send(again)));
    assert_eq!(b.text("Tasks.md"), "# Inbox\nwords\n\n- [ ] #task Two\n");
}

const NOTE: &str = "---\ntags: [task, home]\nstatus: in-progress\npriority: normal\ndue: 2027-01-15\nscheduled: 2027-01-14T09:00\ntimeEstimate: 60\n---\n\n# Plan\n\n- [ ] first\n\t- [ ] deeper\n\nSome words.\n";

#[test]
fn a_tagged_note_is_a_task() {
    let mut b = Box_::new(VaultLines::Tagged, true);
    b.put("Work/Review report.md", NOTE);
    b.put("In text.md", "Do this #task/big soon.\n- [ ] one\n");
    b.put("Only a line.md", "Words\n- [ ] #task a line\n");
    b.pull();
    let mut t = b.titles();
    t.sort();
    assert_eq!(t, ["In text", "Review report", "a line"]);
    let t = b.task("Review report");
    assert_eq!(t.tags, ["home"]);
    assert_eq!(t.priority, 5);
    assert_eq!(t.earliest, Some(day("2027-01-14")));
    assert_eq!(t.duration_min, Some(60));
    assert_eq!(
        t.notes,
        "# Plan\n\n- [ ] first\n\t- [ ] deeper\n\nSome words."
    );
    assert!(saved(&b.change("Review report", |t| {
        t.done = true;
        t.earliest = Some(day("2027-01-16"));
        t.title = "Review it".into();
        t.duration_min = Some(90);
        t.tags = vec!["work".into()];
        t.notes = t.notes.replace("[ ] deeper", "[x] deeper");
    })));
    assert_eq!(
        b.text("Work/Review report.md"),
        NOTE.replace("in-progress", "done")
            .replace("2027-01-14T09:00", "2027-01-16T09:00")
            .replace(
                ": 60\n",
                ": 90\ntitle: Review it\ncompletedDate: 2027-01-10\n"
            )
            .replace("[task, home]", "[task, work]")
            .replace("[ ] deeper", "[x] deeper")
    );
    // a renamed note is the same task
    let uid = b.task("Review it").href;
    fs::rename(
        b.dir.join("vault/Work/Review report.md"),
        b.dir.join("vault/Report.md"),
    )
    .unwrap();
    b.pull();
    assert_eq!(b.task("Review it").href, uid);
}

#[test]
fn a_note_changed_on_both_sides_merges_or_is_kept() {
    let mut b = Box_::new(VaultLines::Off, true);
    b.put("R.md", NOTE);
    b.pull();
    let there = NOTE
        .replace("Some words.", "Other words.")
        .replace("normal", "high");
    b.put("R.md", &there);
    assert!(saved(&b.change("R", |t| {
        t.due = Some(day("2027-02-01"));
        t.notes = t.notes.replace("[ ] first", "[x] first");
    })));
    let now = there
        .replace("2027-01-15", "2027-02-01")
        .replace("[ ] first", "[x] first");
    assert_eq!(b.text("R.md"), now);
    let there = now.replace("2027-02-01", "2027-03-01");
    b.put("R.md", &there);
    let r = b.change("R", |t| t.due = Some(day("2027-02-02")));
    assert!(matches!(r, PushResult::TaskConflict { .. }));
    assert_eq!(b.text("R.md"), there);
    assert_eq!(b.task("R").due, Some(day("2027-03-01")));
}

#[test]
fn a_deleted_note_task_only_loses_its_tag() {
    let mut b = Box_::new(VaultLines::Off, true);
    b.put("R.md", NOTE);
    b.put("T.md", "Do this #task soon. #tasks\n- [ ] #task line\n");
    b.pull();
    b.delete("R").unwrap();
    b.delete("T").unwrap();
    assert_eq!(b.text("R.md"), NOTE.replace("[task, home]", "[home]"));
    assert_eq!(b.text("T.md"), "Do this soon. #tasks\n- [ ] #task line\n");
    b.pull();
    assert!(b.tasks.is_empty());
}

#[test]
fn a_new_task_can_be_a_note_of_its_own() {
    let mut b = Box_::new(VaultLines::Off, true);
    b.put("Plan 1-2.md", "mine\n");
    let t = Task {
        id: 9,
        title: "Plan: 1/2?".into(),
        due: Some(day("2027-01-12")),
        priority: 1,
        notes: "- [ ] a".into(),
        ..Default::default()
    };
    assert!(saved(&b.send(t)));
    assert_eq!(
        b.text("Plan 1 2.md"),
        "---\ntags:\n  - task\ntitle: \"Plan: 1/2?\"\nstatus: open\npriority: high\ndue: 2027-01-12\n---\n\n- [ ] a\n"
    );
    assert_eq!(b.titles(), ["Plan: 1/2?"]);
    // a note that is there is never written over
    b.put("Same.md", "mine\n");
    let t = Task {
        id: 10,
        title: "Same".into(),
        ..Default::default()
    };
    assert!(saved(&b.send(t)));
    assert_eq!(b.text("Same.md"), "mine\n");
    assert!(b.text("Same 2.md").contains("title: Same"));
}

#[test]
fn a_repeating_line_moves_on() {
    let mut b = Box_::new(VaultLines::All, false);
    b.put(
        "A.md",
        "- [ ] water 🔁 every 2 weeks 🛫 2027-01-10 📅 2027-01-12 ^x\n\t- [ ] sub\n- [ ] odd 🔁 every month on the last Friday 📅 2027-01-29\n",
    );
    b.pull();
    let uid = b.task("water").href;
    assert!(saved(&b.change("water", |t| t.done = true)));
    let text = b.text("A.md");
    assert!(text.starts_with("- [ ] water 🔁 every 2 weeks 🛫 2027-01-24 📅 2027-01-26\n- [x] water 🔁 every 2 weeks 🛫 2027-01-10 📅 2027-01-12 ✅ 2027-01-10 ^x\n\t- [ ] sub\n"), "{text}");
    let done = b.tasks.iter().find(|t| t.href == uid).unwrap();
    assert!(done.done);
    assert_eq!(b.tasks.len(), 3);
    let r = b.change("odd", |t| t.done = true);
    assert!(matches!(r, PushResult::TaskRefused { .. }));
    assert!(!b.task("odd").done);
    assert_eq!(b.text("A.md"), text);
}

#[test]
fn a_large_vault_is_read_once() {
    let mut b = Box_::new(VaultLines::Tagged, true);
    let words = "Some words in a note, and a [[link]].\n".repeat(20);
    for i in 0..5000 {
        let task = if i % 5 == 0 {
            format!("- [ ] #task job {i} 📅 2027-01-15\n")
        } else {
            String::new()
        };
        b.put(&format!("{}/{i}.md", i % 50), &format!("{words}{task}"));
    }
    let at = std::time::Instant::now();
    b.pull();
    let first = at.elapsed();
    assert_eq!(b.tasks.len(), 1000);
    let at = std::time::Instant::now();
    let d = b.pull();
    let second = at.elapsed();
    assert!(d.tasks.is_empty() && d.deletes.is_empty());
    eprintln!("5000 notes: {first:?}, then {second:?}");
    // generous, for a busy test machine
    assert!(second < Duration::from_secs(5));
}

#[test]
fn a_link_opens_the_note() {
    let mut b = Box_::new(VaultLines::All, false);
    b.put("Übung/A & B.md", "- [ ] one\n");
    b.pull();
    let mut data = Data::sample(day("2027-01-10"));
    data.accounts.push(Account {
        id: 5,
        vault: Some(VaultOptions {
            folder: "/home/me/My vault".into(),
            ..Default::default()
        }),
        ..Default::default()
    });
    let list = data.add_synced_list(5, LIST.into(), "My vault", None, false);
    let mut t = b.task("one");
    t.list = list;
    assert_eq!(
        note_link(&data, &t).as_deref(),
        Some("obsidian://open?path=%2Fhome%2Fme%2FMy%20vault%2F%C3%9Cbung%2FA%20%26%20B")
    );
    t.list = 0;
    assert_eq!(note_link(&data, &t), None);
}

#[test]
fn old_copies_of_notes_go_after_a_month() {
    let mut b = Box_::new(VaultLines::All, false);
    b.put("A.md", "- [ ] one\n");
    b.pull();
    let old = b.dir.join("backups/2026-11-01");
    let mine = b.dir.join("backups/keep me");
    for d in [&old, &mine] {
        fs::create_dir_all(d).unwrap();
    }
    assert!(saved(&b.change("one", |t| t.done = true)));
    assert!(!old.exists() && mine.exists());
    let _ = SystemTime::now();
}
