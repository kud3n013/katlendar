//! The made-up vault of `support/sample_vault.rs` through the sync engine:
//! what is read, and that a change touches the task's own lines alone.

use chrono::{Duration, NaiveDate, NaiveDateTime};
use katlendar_core::carry::carry;
use katlendar_core::edits::Shadow;
use katlendar_core::model::*;
use katlendar_core::sync::vault::new_account;
use katlendar_core::sync::SyncEngine;
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

#[path = "support/sample_vault.rs"]
mod sample_vault;

struct Run {
    base: PathBuf,
    data: Data,
    shadow: Shadow,
    engine: SyncEngine,
    now: NaiveDateTime,
}

impl Drop for Run {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.base);
    }
}

type Files = BTreeMap<String, Vec<u8>>;

/// Every file under `dir`, links not followed.
fn files(dir: &Path) -> Files {
    fn walk(root: &Path, dir: &Path, out: &mut Files) {
        for e in fs::read_dir(dir).unwrap().map(|e| e.unwrap()) {
            let (p, kind) = (e.path(), e.file_type().unwrap());
            if kind.is_dir() {
                walk(root, &p, out);
            } else {
                let name = p.strip_prefix(root).unwrap().to_str().unwrap();
                let name = name.replace('\\', "/");
                let bytes = if kind.is_file() {
                    fs::read(&p).unwrap()
                } else {
                    b"a link".to_vec()
                };
                out.insert(name, bytes);
            }
        }
    }
    let mut out = Files::new();
    walk(dir, dir, &mut out);
    out
}

impl Run {
    fn new(more: usize) -> Run {
        static DATA: std::sync::OnceLock<()> = std::sync::OnceLock::new();
        let all = std::env::temp_dir().join("katlendar-vault-whole");
        DATA.get_or_init(|| std::env::set_var("XDG_DATA_HOME", all.join("data")));
        let base = all.join(katlendar_core::sync::new_uid());
        sample_vault::make(&base.join("My vault"), Some(&base.join("outside")), more);
        let now = NaiveDate::from_ymd_opt(2026, 12, 24)
            .and_then(|d| d.and_hms_opt(9, 0, 0))
            .unwrap();
        let mut data = Data::sample(now.date());
        data.accounts.clear();
        data.lists.clear();
        data.tasks.clear();
        data.calendars.retain(|c| c.is_local());
        let id = data.new_id();
        let folder = base.join("My vault").to_str().unwrap().to_string();
        let account = new_account(
            &data,
            VaultOptions {
                folder,
                ..Default::default()
            },
        )
        .unwrap();
        data.accounts.push(Account { id, ..account });
        let mut r = Run {
            base,
            shadow: Shadow::of(&data),
            data,
            engine: SyncEngine::default(),
            now,
        };
        r.age();
        r.sync();
        r
    }
    fn dir(&self) -> PathBuf {
        self.base.join("My vault")
    }
    /// As if nobody had written for a while.
    fn age(&self) {
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(60);
        for name in files(&self.dir()).keys() {
            let p = self.dir().join(name);
            if fs::symlink_metadata(&p).unwrap().is_file() {
                let f = fs::File::options().write(true).open(p).unwrap();
                f.set_modified(old).unwrap();
            }
        }
    }
    fn sync(&mut self) -> Vec<String> {
        self.shadow.note(&mut self.data);
        self.now += Duration::seconds(60);
        let taken = self.engine.sync_now(&mut self.data, self.now);
        self.shadow = Shadow::of(&self.data);
        for a in &self.data.accounts {
            assert_eq!(a.error, None);
        }
        taken.iter().filter_map(|t| t.message()).collect()
    }
    /// Undoes to `step` as the window does, after the syncs since were
    /// carried into it.
    fn undo(&mut self, step: Data) {
        let now = std::mem::replace(&mut self.data, step);
        self.data.outbox = now.outbox;
        self.shadow.take_back(&mut self.data, &HashSet::new());
        self.data.next_id = self.data.next_id.max(now.next_id);
        self.shadow.note(&mut self.data);
    }
    fn path_of(&self, t: &Task) -> String {
        let v: serde_json::Value = serde_json::from_str(t.etag.as_deref().unwrap()).unwrap();
        v["path"].as_str().unwrap().to_string()
    }
}

/// The lines that are only in one of two texts. Every other one is in both,
/// in the same order.
fn changed(a: &[u8], b: &[u8]) -> (Vec<String>, Vec<String>) {
    let lines = |x: &[u8]| -> Vec<String> {
        String::from_utf8(x.to_vec())
            .unwrap()
            .split_inclusive('\n')
            .map(str::to_string)
            .collect()
    };
    let (a, b) = (lines(a), lines(b));
    // the same at both ends, so of two equal lines only one counts
    let head = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let tail = (a[head..].iter().rev())
        .zip(b[head..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    let (a, b) = (&a[head..a.len() - tail], &b[head..b.len() - tail]);
    let only = |a: &[String], b: &[String]| -> (Vec<String>, Vec<String>) {
        a.iter().cloned().partition(|l| !b.contains(l))
    };
    let ((gone, stay), (new, kept)) = (only(a, b), only(b, a));
    assert_eq!(stay, kept, "other lines moved");
    (gone, new)
}

#[test]
fn exactly_its_tasks_are_read_and_nothing_is_written() {
    let mut r = Run::new(0);
    let before = files(&r.dir());
    for _ in 0..3 {
        assert_eq!(r.sync(), Vec::<String>::new());
    }
    let mut found: Vec<(String, String)> = (r.data.tasks.iter())
        .map(|t| (r.path_of(t), t.title.clone()))
        .collect();
    let mut wanted: Vec<(String, String)> = (sample_vault::TASKS.iter())
        .map(|(p, t)| (p.to_string(), t.to_string()))
        .collect();
    found.sort();
    wanted.sort();
    let not_in = |a: &[(String, String)], b: &[(String, String)]| -> Vec<(String, String)> {
        a.iter().filter(|x| !b.contains(x)).cloned().collect()
    };
    assert_eq!(not_in(&wanted, &found), [], "not read");
    assert_eq!(not_in(&found, &wanted), [], "read by mistake");
    assert_eq!(found, wanted);
    assert!(before == files(&r.dir()));
}

/// One change to a task.
type Change = (&'static str, fn(&mut Task));

const CHANGES: &[Change] = &[
    ("tick", |t| t.done = !t.done),
    ("rename", |t| t.title += " again"),
    ("due", |t| t.due = NaiveDate::from_ymd_opt(2027, 5, 6)),
    ("no due", |t| t.due = None),
    ("priority", |t| {
        t.priority = if t.priority == 1 { 9 } else { 1 }
    }),
    ("earliest", |t| {
        t.earliest = NaiveDate::from_ymd_opt(2027, 5, 1)
    }),
    ("tag", |t| t.tags.push("extra".into())),
];

/// Each change to each task, and back again: only its own note is written,
/// only a line or two of it are others (a note says in two properties that
/// it is done), and taking the change back gives the same task.
#[test]
fn every_change_to_every_task_touches_one_line() {
    let mut r = Run::new(0);
    let start = files(&r.dir());
    let ids: Vec<u64> = r.data.tasks.iter().map(|t| t.id).collect();
    let (mut written, mut moved, mut refused) = (0, 0, vec![]);
    for id in ids {
        for (what, change) in CHANGES {
            let was = r.data.task(id).unwrap().clone();
            let note = r.path_of(&was);
            let is_note = was.etag.as_deref().unwrap().contains("\"note\":true");
            change(r.data.task_mut(id).unwrap());
            let said = r.sync();
            r.age();
            let after = files(&r.dir());
            let name = format!("{what} {} in {note}: {said:?}", was.title);
            let others = |f: &Files| -> Files {
                let mut f = f.clone();
                f.remove(&note);
                f
            };
            assert!(others(&start) == others(&after), "{name}");
            if start == after {
                refused.push(name.clone());
            } else {
                written += 1;
                let (a, b) = changed(&start[&note], &after[&note]);
                // a note without properties gets its first ones
                let room = if b.first().is_some_and(|l| l == "---\n") {
                    4
                } else {
                    2
                };
                assert!(a.len() <= 2 && b.len() <= room, "{name}: {a:?} {b:?}");
                let ends = |l: &[String]| l.iter().any(|l| l.ends_with("\r\n"));
                assert!(!ends(&a) || ends(&b), "{name}: {b:?}");
            }
            // and back
            let t = r.data.task_mut(id).unwrap();
            (t.done, t.title, t.due) = (was.done, was.title.clone(), was.due);
            (t.priority, t.earliest, t.tags) = (was.priority, was.earliest, was.tags.clone());
            r.sync();
            r.age();
            let back = files(&r.dir());
            assert!(others(&start) == others(&back), "{name}, taken back");
            let t = r.data.task(id).unwrap();
            assert_eq!(
                (
                    &t.title,
                    t.due,
                    t.done,
                    priority_name(t.priority),
                    t.earliest,
                    &t.notes
                ),
                (
                    &was.title,
                    was.due,
                    was.done,
                    priority_name(was.priority),
                    was.earliest,
                    &was.notes
                ),
                "{name}, taken back"
            );
            if start != back {
                // a mark or property that was taken away and put back may
                // stand elsewhere on its line or among the properties
                let words = |f: &Files| {
                    let text = String::from_utf8(f[&note].clone()).unwrap();
                    let mut w: Vec<String> = text.split_whitespace().map(str::to_string).collect();
                    w.sort();
                    w
                };
                // "highest" and "high" are the same here. A tick taken back
                // leaves an empty box, whatever sign was in it, and the next
                // line of a repeating task stays, as in Obsidian.
                let raw = was.raw.as_deref().unwrap();
                let next = *what == "tick" && (!raw.contains("[ ] #task") || raw.contains('🔁'));
                assert!(
                    is_note || *what == "priority" || next || words(&start) == words(&back),
                    "{name}, taken back"
                );
                moved += 1;
                fs::write(r.dir().join(&note), &start[&note]).unwrap();
                r.age();
                r.sync();
            }
        }
    }
    // the rest asked for what the note says already, but for one: a repeat
    // that can't be worked out here is not ticked, and the reason is said
    let said: Vec<&String> = refused.iter().filter(|r| !r.ends_with("[]")).collect();
    assert!(
        matches!(&said[..], [one] if one.starts_with("tick Renew the passport")),
        "{said:?}"
    );
    println!("{written} written, {moved} of them not to the letter as before once taken back");
    assert!(start == files(&r.dir()));
}

#[test]
fn a_vault_of_thousands_is_read_and_left_alone() {
    let mut r = Run::new(3000);
    assert_eq!(r.data.tasks.len(), sample_vault::TASKS.len() + 300);
    let before = files(&r.dir());
    let id = (r.data.tasks.iter())
        .find(|t| t.title == "Archive job 1230")
        .unwrap()
        .id;
    r.data.task_mut(id).unwrap().done = true;
    let clock = std::time::Instant::now();
    r.sync();
    println!("a sync with one change: {:?}", clock.elapsed());
    let after = files(&r.dir());
    let other: Vec<&String> = (before.iter())
        .filter(|(k, v)| after[*k] != **v)
        .map(|(k, _)| k)
        .collect();
    assert_eq!(other, ["Archive/2005/7/Note 1230.md"]);
}

#[test]
fn tasks_made_together_are_written_in_order_and_indented_as_the_note() {
    let mut r = Run::new(0);
    let list = r.data.lists[0].id;
    let note = r.dir().join("Tasks.md");
    fs::write(&note, "# Mine\n- [ ] #task Old\n  - [ ] two spaces\n").unwrap();
    r.age();
    r.sync();
    for title in ["First", "Second"] {
        let id = r.data.new_id();
        // new ones stand at the top here
        r.data.tasks.insert(
            0,
            Task {
                id,
                title: title.into(),
                list,
                notes: "- [ ] one\n    - [ ] two\n\n    words".into(),
                ..Default::default()
            },
        );
    }
    r.sync();
    let under = "  - [ ] one\n    - [ ] two\n\n    words\n";
    assert_eq!(
        fs::read_to_string(&note).unwrap(),
        format!(
            "# Mine\n- [ ] #task Old\n  - [ ] two spaces\n- [ ] #task First\n{under}- [ ] #task Second\n{under}"
        )
    );
}

#[test]
fn a_name_from_here_and_a_date_from_there_meet_on_one_line() {
    for settled in [true, false] {
        let mut r = Run::new(0);
        let t = (r.data.tasks.iter_mut())
            .find(|t| t.title == "In a callout")
            .unwrap();
        t.title = "In a callout, renamed here".into();
        let note = r.dir().join("Reference/Syntax.md");
        let there = fs::read_to_string(&note).unwrap();
        let there = there.replace("2027-01-30", "2027-02-28");
        fs::write(&note, &there).unwrap();
        if settled {
            r.age();
        }
        r.sync();
        if !settled {
            r.age();
            r.sync();
        }
        assert_eq!(
            fs::read_to_string(&note).unwrap(),
            there.replace("In a callout", "In a callout, renamed here"),
            "settled: {settled}"
        );
        let t = (r.data.tasks.iter())
            .find(|t| t.title == "In a callout, renamed here")
            .unwrap();
        assert_eq!(t.due, NaiveDate::from_ymd_opt(2027, 2, 28));
        assert_eq!(r.data.tasks.len(), sample_vault::TASKS.len());
    }
}

/// Undo beside a sync: a deletion, a new name and a task that came from the
/// notes meanwhile.
#[test]
fn undo_puts_a_note_back_and_leaves_what_came_from_it() {
    for synced in [false, true] {
        for delete in [false, true] {
            let mut r = Run::new(0);
            let note = r.dir().join("Reference/Syntax.md");
            let first = fs::read_to_string(&note).unwrap();
            let mut steps = vec![r.data.clone()];
            let at = (r.data.tasks.iter())
                .position(|t| t.title == "In a callout")
                .unwrap();
            if delete {
                r.data.tasks.remove(at);
            } else {
                r.data.tasks[at].title = "Renamed".into();
            }
            r.shadow.note(&mut r.data);
            // and a new line in another note
            let other = r.dir().join("From elsewhere.md");
            fs::write(&other, "- [ ] Written in Obsidian #task\n").unwrap();
            r.age();
            if synced {
                let before = r.data.clone();
                r.sync();
                assert_ne!(fs::read_to_string(&note).unwrap(), first);
                carry(&before, &r.data, &mut steps);
                r.age();
            }
            r.undo(steps.pop().unwrap());
            r.sync();
            r.age();
            r.sync();
            let what = format!("synced: {synced}, delete: {delete}");
            let count = |title: &str| r.data.tasks.iter().filter(|t| t.title == title).count();
            assert_eq!(count("In a callout"), 1, "{what}");
            assert_eq!(count("Renamed"), 0, "{what}");
            assert_eq!(count("Written in Obsidian"), 1, "{what}");
            assert_eq!(r.data.tasks.len(), sample_vault::TASKS.len() + 1, "{what}");
            assert!(r.data.outbox.is_empty(), "{what}");
            assert!(other.exists(), "{what}");
            // a line that was taken out already comes back as a new one,
            // where new tasks go
            if !(synced && delete) {
                assert_eq!(fs::read_to_string(&note).unwrap(), first, "{what}");
            }
        }
    }
}
