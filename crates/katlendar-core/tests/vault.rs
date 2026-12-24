//! An Obsidian vault through the sync engine, from the notes on the disk to
//! the data and back, with no window.

use chrono::{Duration, NaiveDate, NaiveDateTime};
use katlendar_core::edits::Shadow;
use katlendar_core::model::*;
use katlendar_core::sync::{SyncEngine, Taken};
use std::fs;
use std::path::PathBuf;

struct Setup {
    dir: PathBuf,
    data: Data,
    shadow: Shadow,
    engine: SyncEngine,
    list: u64,
    now: NaiveDateTime,
}

impl Drop for Setup {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

impl Setup {
    fn new(notes: &[(&str, &str)]) -> Setup {
        // copies of changed notes must not go into the person's own data
        static DATA: std::sync::OnceLock<()> = std::sync::OnceLock::new();
        let base = std::env::temp_dir().join("katlendar-vault-tests");
        DATA.get_or_init(|| std::env::set_var("XDG_DATA_HOME", base.join("data")));
        let dir = base.join(katlendar_core::sync::new_uid());
        let now = NaiveDate::from_ymd_opt(2027, 1, 10)
            .unwrap()
            .and_hms_opt(9, 0, 0)
            .unwrap();
        let mut data = Data::sample(now.date());
        data.accounts.clear();
        data.lists.clear();
        data.tasks.clear();
        data.calendars
            .retain(|c| c.url.is_none() && c.account.is_none());
        let account = data.new_id();
        data.accounts.push(Account {
            id: account,
            vault: Some(VaultOptions {
                folder: dir.to_str().unwrap().into(),
                ..Default::default()
            }),
            ..Default::default()
        });
        fs::create_dir_all(&dir).unwrap();
        let mut s = Setup {
            dir,
            shadow: Shadow::of(&data),
            data,
            engine: SyncEngine::default(),
            list: 0,
            now,
        };
        for (name, text) in notes {
            s.put(name, text);
        }
        s.sync();
        s.list = s.data.lists[0].id;
        s
    }
    /// Writes a note that nobody has touched for a while.
    fn put(&self, name: &str, text: &str) {
        let p = self.dir.join(name);
        fs::write(&p, text).unwrap();
        self.age(name);
    }
    fn age(&self, name: &str) {
        let f = fs::File::options()
            .write(true)
            .open(self.dir.join(name))
            .unwrap();
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(60);
        f.set_modified(old).unwrap();
    }
    fn text(&self, name: &str) -> String {
        fs::read_to_string(self.dir.join(name)).unwrap()
    }
    /// What the window does on a save and the sync after it.
    fn sync(&mut self) -> Vec<Taken> {
        self.shadow.note(&mut self.data);
        self.now += Duration::seconds(60);
        let taken = self.engine.sync_now(&mut self.data, self.now);
        self.shadow = Shadow::of(&self.data);
        taken
    }
    fn task(&mut self, title: &str) -> &mut Task {
        self.data
            .tasks
            .iter_mut()
            .find(|t| t.title == title)
            .unwrap_or_else(|| panic!("no {title}"))
    }
}

const HOME: &str = "# Home\n- [ ] #task Paint 📅 2027-01-15\n    - [ ] buy paint\n- [ ] milk\n";

#[test]
fn a_vault_comes_in_and_changes_go_back() {
    let mut s = Setup::new(&[("Home.md", HOME)]);
    assert_eq!(s.data.lists.len(), 1);
    assert_eq!(
        s.data.list_title(s.list),
        format!(
            "Obsidian - {}",
            s.dir.file_name().unwrap().to_str().unwrap()
        )
    );
    let t = s.task("Paint");
    let id = t.id;
    t.done = true;
    t.earliest = NaiveDate::from_ymd_opt(2027, 1, 12);
    // kept here alone: a line has no place for a length
    t.duration_min = Some(45);
    s.sync();
    let today = chrono::Local::now().format("%Y-%m-%d");
    assert_eq!(
        s.text("Home.md"),
        HOME.replace(
            "- [ ] #task Paint 📅 2027-01-15",
            &format!("- [x] #task Paint 📅 2027-01-15 🛫 2027-01-12 ✅ {today}")
        )
    );
    let t = s.task("Paint");
    assert_eq!((t.id, t.duration_min, t.dirty), (id, Some(45), false));
    // edited in Obsidian: the same task, with its length and blocks
    let there = s.text("Home.md").replace("Paint", "Paint walls");
    s.put("Home.md", &there);
    s.sync();
    let t = s.task("Paint walls");
    assert_eq!((t.id, t.duration_min), (id, Some(45)));
}

#[test]
fn a_changed_length_alone_is_kept_here() {
    let mut s = Setup::new(&[("Home.md", HOME)]);
    s.task("Paint").duration_min = Some(30);
    s.sync();
    assert_eq!(s.text("Home.md"), HOME);
    assert_eq!(s.task("Paint").duration_min, Some(30));
}

#[test]
fn a_conflict_keeps_the_note_and_a_copy_in_the_inbox() {
    let mut s = Setup::new(&[("Home.md", HOME)]);
    let there = HOME.replace("Paint", "Paint soon");
    s.put("Home.md", &there);
    s.task("Paint").title = "Paint later".into();
    let taken = s.sync();
    let said: Vec<String> = taken.iter().filter_map(Taken::message).collect();
    assert!(said.iter().any(|m| m.contains("left as it is")), "{said:?}");
    assert_eq!(s.text("Home.md"), there);
    let (list, id) = (s.list, s.task("Paint soon").id);
    assert_eq!(s.task("Paint soon").list, list);
    assert_eq!(s.task("Paint later").list, 0);
    assert_ne!(s.task("Paint later").id, id);
}

#[test]
fn a_refused_change_is_taken_back_and_said() {
    let line = "- [ ] #task Bins 🔁 every month on the last Friday 📅 2027-01-29\n";
    let mut s = Setup::new(&[("Home.md", line)]);
    s.task("Bins").done = true;
    let taken = s.sync();
    assert!(taken
        .iter()
        .filter_map(Taken::message)
        .any(|m| m.contains("repeats in Obsidian")));
    assert!(!s.task("Bins").done);
    assert_eq!(s.text("Home.md"), line);
    assert_eq!(s.data.tasks.len(), 1);
}

#[test]
fn tasks_move_in_and_out_of_a_vault() {
    let mut s = Setup::new(&[("Home.md", HOME)]);
    let (list, id) = (s.list, s.data.new_id());
    s.data.tasks.push(Task {
        id,
        title: "Mine".into(),
        list,
        ..Default::default()
    });
    s.task("Paint").list = 0;
    s.sync();
    assert_eq!(s.text("Tasks.md"), "- [ ] #task Mine\n");
    assert_eq!(s.text("Home.md"), "# Home\n- [ ] milk\n");
    assert_eq!(s.task("Paint").notes, "- [ ] buy paint");
    assert_eq!(s.data.tasks.len(), 2);
    // deleted here
    s.data.tasks.retain(|t| t.id != id);
    s.sync();
    assert_eq!(s.text("Tasks.md"), "");
    assert!(s.data.outbox.is_empty());
}

#[test]
fn a_missing_folder_changes_nothing_and_is_tried_again() {
    let mut s = Setup::new(&[("Home.md", HOME)]);
    let away = s.dir.with_extension("away");
    fs::rename(&s.dir, &away).unwrap();
    s.task("Paint").done = true;
    s.sync();
    s.sync();
    assert!(s.data.accounts[0]
        .error
        .as_deref()
        .unwrap()
        .contains("isn’t there"));
    assert_eq!(s.data.tasks.len(), 1);
    fs::rename(&away, &s.dir).unwrap();
    // no long wait as after a server's failure
    let account = s.data.accounts[0].id;
    s.engine.backoff.insert(account, (3, 1e9));
    assert_eq!(s.engine.due(&s.data, 0.0).1, [account]);
    s.sync();
    assert!(s.data.accounts[0].error.is_none());
    assert!(s.text("Home.md").contains("- [x] #task Paint"));
}

#[test]
fn planned_blocks_follow_a_line_and_wait_for_one_that_is_gone() {
    let mut s = Setup::new(&[("Home.md", HOME), ("B.md", "words\n")]);
    let id = s.task("Paint").id;
    let block = s.data.new_id();
    let own = s.data.first_own_calendar();
    s.data.events.push(Event {
        id: block,
        title: "Paint".into(),
        start: s.now + Duration::days(1),
        end: s.now + Duration::days(1) + Duration::hours(1),
        calendar: own,
        task_id: Some(id),
        ..Default::default()
    });
    // cut from one note, and pasted into the other a look later
    let cut = "    - [ ] buy paint\n- [ ] milk\n";
    s.put("Home.md", &format!("# Home\n{cut}"));
    s.sync();
    assert_eq!(s.data.event(block).unwrap().task_id, Some(id));
    s.put("B.md", "words\n- [ ] #task Paint 📅 2027-01-15\n");
    s.sync();
    assert_eq!(s.task("Paint").id, id);
    // gone for good: its block goes with it
    s.put("B.md", "words\n");
    s.sync();
    assert_eq!(s.data.tasks.len(), 1);
    s.sync();
    assert!(s.data.tasks.is_empty());
    assert!(s.data.event(block).is_none());
}

#[test]
fn a_file_from_a_copy_that_forgot_the_vault_is_read() {
    let mut s = Setup::new(&[("Home.md", HOME)]);
    let folder = s.dir.to_str().unwrap().to_string();
    s.data.accounts[0].server = format!("obsidian:{folder}");
    s.data.accounts[0].vault = None;
    s.data.migrate_accounts();
    assert_eq!(s.data.accounts[0].vault.as_ref().unwrap().folder, folder);
}
