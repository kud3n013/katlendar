//! The features built side by side, together: GitHub and an Obsidian vault in
//! one app, with reminders and the focus timer on the tasks of both.

use chrono::{DateTime, Duration, NaiveDate, NaiveDateTime, Utc};
use katlendar_core::api::{Command, Refusal};
use katlendar_core::edits::Shadow;
use katlendar_core::focus::{End, FocusAction, Phase, What};
use katlendar_core::model::*;
use katlendar_core::reminders::Reminders;
use katlendar_core::sync::{github::GitHub, vault::Vault, SyncEngine};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// What GitHub says: title, open, mine; by number. From 100 on they are pull
/// requests that wait for the person's review. From 200 on they are the
/// person's own, a reviewer wants changes, and the last word is whether they
/// were asked to look again.
type Issues = Arc<Mutex<Vec<(u64, &'static str, bool, bool)>>>;

fn serve(issues: Issues) -> String {
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let base = format!(
        "http://127.0.0.1:{}",
        server.server_addr().to_ip().unwrap().port()
    );
    let own = base.clone();
    std::thread::spawn(move || {
        for req in server.incoming_requests() {
            assert_eq!(req.method().as_str(), "GET", "GitHub is only read");
            let one = |i: &(u64, &str, bool, bool)| {
                let mut v = json!({
                    "id": 1000 + i.0, "number": i.0, "title": i.1,
                    "state": if i.2 { "open" } else { "closed" },
                    "url": format!("{own}/repos/sam/demo/issues/{}", i.0),
                    "html_url": format!("https://github.com/sam/demo/issues/{}", i.0),
                    "labels": [],
                    // an old milestone, for those far up
                    "milestone": (50..100).contains(&i.0).then(|| json!({"state": "open", "due_on": "2027-01-12T00:00:00Z"})),
                    "assignees": if i.3 { json!([{"id": 7}]) } else { json!([]) },
                });
                if i.0 >= 100 {
                    let url = format!("{own}/repos/sam/demo/pulls/{}", i.0);
                    v["pull_request"] = json!({ "url": url });
                    v["requested_reviewers"] = json!([{"id": 7}]);
                }
                if i.0 >= 200 {
                    v["user"] = json!({"id": 7});
                    v["assignees"] = json!([]);
                    v["requested_reviewers"] = if i.3 { json!([{"id": 5}]) } else { json!([]) };
                }
                v
            };
            let all = issues.lock().unwrap().clone();
            let url = req.url().to_string();
            let body = if url == "/user" {
                json!({"id": 7, "login": "me"})
            } else if url.starts_with("/issues?") {
                Value::from(
                    all.iter()
                        .filter(|i| i.2 && i.3 && i.0 < 200)
                        .map(one)
                        .collect::<Vec<_>>(),
                )
            } else if url.starts_with("/search/issues?") {
                let ids = if url.contains("author") {
                    200..300
                } else {
                    100..200
                };
                let of = all.iter().filter(|i| i.2 && ids.contains(&i.0));
                let wait: Vec<_> = of.map(one).collect();
                json!({"total_count": wait.len(), "incomplete_results": false, "items": wait})
            } else if url.contains("/reviews?") {
                json!([{"id": 1, "user": {"id": 5}, "state": "CHANGES_REQUESTED", "submitted_at": "2027-01-11T09:00:00Z"}])
            } else {
                let n: u64 = url.rsplit('/').next().unwrap().parse().unwrap();
                one(all.iter().find(|i| i.0 == n).unwrap())
            };
            let _ = req.respond(tiny_http::Response::from_string(body.to_string()));
        }
    });
    base
}

struct Both {
    dir: PathBuf,
    d: Data,
    shadow: Shadow,
    engine: SyncEngine,
    issues: Issues,
    now: NaiveDateTime,
}

impl Drop for Both {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

const NOTE: &str = "# Home\n- [ ] #task Paint the door\n    - [ ] buy paint\n- [ ] milk\n";

impl Both {
    fn new() -> Both {
        static DATA: std::sync::OnceLock<()> = std::sync::OnceLock::new();
        let base = std::env::temp_dir().join("katlendar-joined-tests");
        DATA.get_or_init(|| std::env::set_var("XDG_DATA_HOME", base.join("data")));
        let dir = base.join(katlendar_core::sync::new_uid());
        std::fs::create_dir_all(&dir).unwrap();
        let issues: Issues = Arc::new(Mutex::new(vec![
            (1, "Crash on quit", true, true),
            (2, "Faster start", true, true),
        ]));
        let url = serve(issues.clone());
        let now = NaiveDate::from_ymd_opt(2027, 1, 12)
            .unwrap()
            .and_hms_opt(9, 0, 0)
            .unwrap();
        let mut d = Data::sample(now.date());
        d.accounts.clear();
        d.lists.clear();
        d.tasks.clear();
        d.events.clear();
        d.calendars
            .retain(|c| c.url.is_none() && c.account.is_none());
        let (a, b) = (d.new_id(), d.new_id());
        d.accounts.push(Account {
            id: a,
            username: "GitHub".into(),
            github: true,
            ..Default::default()
        });
        d.accounts.push(Account {
            id: b,
            username: "Notes".into(),
            vault: Some(VaultOptions {
                folder: dir.to_str().unwrap().into(),
                ..Default::default()
            }),
            ..Default::default()
        });
        let engine = SyncEngine {
            connect: Some(Arc::new(move |a: &Account| {
                Ok(match a.github {
                    true => Box::new(GitHub::at(&url, "t")),
                    false => Box::new(Vault::open(a, Default::default())?),
                })
            })),
            ..Default::default()
        };
        let mut s = Both {
            dir,
            shadow: Shadow::of(&d),
            d,
            engine,
            issues,
            now,
        };
        s.put(NOTE);
        s.sync();
        s
    }

    fn put(&self, text: &str) {
        let p = self.dir.join("Home.md");
        std::fs::write(&p, text).unwrap();
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(60);
        let f = std::fs::File::options().write(true).open(p).unwrap();
        f.set_modified(old).unwrap();
    }

    fn note(&self) -> String {
        std::fs::read_to_string(self.dir.join("Home.md")).unwrap()
    }

    fn sync(&mut self) {
        self.shadow.note(&mut self.d);
        self.engine.sync_now(&mut self.d, self.now);
        self.shadow = Shadow::of(&self.d);
        for a in &self.d.accounts {
            assert_eq!(a.error, None, "{}", a.username);
        }
    }

    fn id(&self, title: &str) -> u64 {
        let of: Vec<_> = self.d.tasks.iter().filter(|t| t.title == title).collect();
        assert_eq!(of.len(), 1, "{title} is here {} times", of.len());
        of[0].id
    }

    /// A block for the task, `min` minutes from now.
    fn block(&mut self, title: &str, min: i64) -> (u64, u64) {
        let id = self.id(title);
        let (event, _) = (self.d)
            .place_task(id, self.now + Duration::minutes(min))
            .unwrap();
        (id, event)
    }

    fn utc(&self) -> DateTime<Utc> {
        self.now.and_utc()
    }

    fn timer(&mut self) -> Vec<What> {
        let now = self.utc();
        (self.d.focus_settle_in(now, &Utc, true).into_iter())
            .map(|c| c.what)
            .collect()
    }

    fn act(&mut self, c: Command) -> Result<(), Refusal> {
        self.d.run(c, self.now).map(|_| ())
    }
}

#[test]
fn tasks_of_both_services_remind_and_are_ticked_off_from_there() {
    let mut s = Both::new();
    assert_eq!(s.d.lists.len(), 2, "a list for each");
    for title in ["Crash on quit", "Paint the door"] {
        let mut r = Reminders::default();
        let (task, _) = s.block(title, 60);
        assert!(r.check(&s.d, &s.utc()).is_empty());
        let at = s.now;
        s.now += Duration::minutes(51);
        let shown = r.check(&s.d, &s.utc());
        assert_eq!(shown.len(), 1, "{title}");
        assert_eq!(shown[0].task, Some(task), "it can be ticked off");
        assert!(shown[0].title.contains(title));
        assert!(Reminders::holds(&s.d, &s.utc(), &shown[0].items));
        s.act(Command::ToggleTask { id: task }).unwrap();
        assert!(!Reminders::holds(&s.d, &s.utc(), &shown[0].items));
        s.sync();
        s.sync();
        assert!(s.d.task(task).unwrap().done, "{title} stays done");
        s.now = at;
    }
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    let first = s.note().lines().nth(1).unwrap().replace(&today, "");
    assert!(first.starts_with("- [x] #task Paint the door"), "{first}");
    assert!(s.note().ends_with("    - [ ] buy paint\n- [ ] milk\n"));
}

#[test]
fn due_tasks_of_both_come_in_one_notification() {
    let mut s = Both::new();
    let day = s.now.date();
    for title in ["Crash on quit", "Paint the door"] {
        let id = s.id(title);
        s.d.task_mut(id).unwrap().due = Some(day);
    }
    s.sync();
    assert!(s.note().contains(&format!("📅 {day}")), "{}", s.note());
    let mut r = Reminders::default();
    s.now = day.and_hms_opt(7, 0, 0).unwrap();
    assert!(r.check(&s.d, &s.utc()).is_empty());
    s.now = day.and_hms_opt(8, 0, 1).unwrap();
    let shown = r.check(&s.d, &s.utc());
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].items.len(), 2);
}

#[test]
fn a_whole_milestone_overdue_at_once_is_one_notification() {
    let mut s = Both::new();
    let day = s.now.date();
    let mut r = Reminders::default();
    let mut shown = vec![];
    for n in 50..90 {
        s.issues
            .lock()
            .unwrap()
            .push((n, "In the milestone", true, true));
    }
    s.sync();
    let due = |s: &Both| s.d.tasks.iter().filter(|t| t.due == Some(day)).count();
    assert_eq!(due(&s), 40);
    // looked at every hour, over three days
    s.now = day.and_hms_opt(0, 30, 0).unwrap();
    for _ in 0..72 {
        shown.extend(r.check(&s.d, &s.utc()).into_iter().map(|x| x.items.len()));
        s.sync();
        s.now += Duration::hours(1);
    }
    assert_eq!(shown, [40, 40], "one on the day and one when it is over");
    // and none for a milestone that was over long before it came in
    let mut s = Both::new();
    s.now = (day + Duration::days(60)).and_hms_opt(9, 0, 0).unwrap();
    let mut r = Reminders::default();
    r.check(&s.d, &s.utc());
    for n in 50..90 {
        s.issues
            .lock()
            .unwrap()
            .push((n, "In the milestone", true, true));
    }
    s.sync();
    assert_eq!(due(&s), 40);
    s.now += Duration::hours(30);
    assert!(r.check(&s.d, &s.utc()).is_empty());
}

#[test]
fn the_timer_runs_for_both_and_outlives_a_sync() {
    let mut s = Both::new();
    for title in ["Crash on quit", "Paint the door"] {
        let (task, event) = s.block(title, 0);
        assert!(matches!(s.timer()[..], [What::Work { round: 1, .. }]));
        s.now += Duration::minutes(10);
        s.sync();
        assert!(s.timer().is_empty(), "a sync leaves it alone");
        let state = s.d.focus_state_in(s.utc(), &Utc);
        assert_eq!(state.task, Some(task));
        assert_eq!(state.worked_s, 600);
        // ticked off from the timer
        s.act(Command::ToggleTask { id: task }).unwrap();
        assert_eq!(s.timer(), [What::Ended(End::Done)]);
        s.sync();
        assert!(s.timer().is_empty());
        assert_eq!(s.d.focus.worked.get(&task), Some(&600));
        s.d.events.retain(|e| e.id != event);
    }
    assert!(s.note().contains("- [x] #task Paint the door"));
}

#[test]
fn closed_on_github_or_ticked_in_the_note_ends_the_timer() {
    let mut s = Both::new();
    let (_, event) = s.block("Crash on quit", 0);
    s.timer();
    s.now += Duration::minutes(5);
    s.issues.lock().unwrap()[0].2 = false;
    s.sync();
    assert_eq!(s.timer(), [What::Ended(End::Done)]);
    s.d.events.retain(|e| e.id != event);

    s.block("Paint the door", 0);
    s.timer();
    s.now += Duration::minutes(5);
    s.put(&NOTE.replace("- [ ] #task", "- [x] #task"));
    s.sync();
    assert_eq!(s.timer(), [What::Ended(End::Done)]);
}

#[test]
fn an_issue_taken_from_me_ends_its_timer_and_its_reminder() {
    let mut s = Both::new();
    let (task, event) = s.block("Crash on quit", 0);
    let (_, later) = s.block("Crash on quit", 120);
    s.timer();
    let mut r = Reminders::default();
    r.check(&s.d, &s.utc());
    s.now += Duration::minutes(5);
    s.issues.lock().unwrap()[0].3 = false;
    s.sync();
    assert!(s.d.task(task).is_none());
    assert_eq!(s.timer(), [What::Ended(End::Gone)]);
    assert!(s.d.event(event).is_some(), "what was begun stays");
    assert!(s.d.event(later).is_none());
    s.now += Duration::minutes(110);
    assert!(r.check(&s.d, &s.utc()).is_empty());
}

#[test]
fn a_task_of_a_note_renamed_there_keeps_its_timer() {
    let mut s = Both::new();
    let (task, _) = s.block("Paint the door", 0);
    s.timer();
    s.now += Duration::minutes(5);
    s.put(&NOTE.replace("Paint the door", "Paint the front door"));
    s.sync();
    assert!(s.timer().is_empty());
    let state = s.d.focus_state_in(s.utc(), &Utc);
    assert_eq!((state.task, state.state), (Some(task), Phase::Work));
    assert_eq!(state.title.as_deref(), Some("Paint the front door"));
}

/// The box is taken back when Obsidian's rule can't be followed; the block
/// is still on, so the timer goes on as well.
#[test]
fn a_tick_that_is_taken_back_starts_the_timer_again() {
    let mut s = Both::new();
    s.put("- [ ] #task Bins 🔁 every month on the last Friday 📅 2027-01-29\n");
    s.sync();
    s.sync();
    let (task, _) = s.block("Bins", 0);
    s.timer();
    s.now += Duration::minutes(5);
    s.act(Command::ToggleTask { id: task }).unwrap();
    assert_eq!(s.timer(), [What::Ended(End::Done)]);
    s.sync();
    assert!(!s.d.task(task).unwrap().done);
    assert!(matches!(s.timer()[..], [What::Work { round: 1, .. }]));
    assert!(s.d.focus.worked[&task] >= 300, "the time worked is kept");
}

#[test]
fn a_github_task_stays_in_its_list_and_a_note_can_leave_its() {
    let mut s = Both::new();
    let (issue, line) = (s.id("Faster start"), s.id("Paint the door"));
    let vault = s.d.task(line).unwrap().list;
    let github = s.d.task(issue).unwrap().list;
    // dropped beside a task of the other list
    let to = |id, next_to, list| Command::MoveTask {
        id,
        next_to,
        after: true,
        list: Some(list),
    };
    let before = s.d.tasks.len();
    let _ = s.act(to(issue, line, vault));
    assert_eq!(s.d.task(issue).unwrap().list, github);
    let _ = s.act(to(line, issue, github));
    assert_eq!(s.d.task(line).unwrap().list, vault, "GitHub is only read");
    s.sync();
    assert_eq!(s.d.tasks.len(), before);
    assert_eq!(s.note(), NOTE);
}

#[test]
fn both_outlive_a_restart_with_the_timer_on() {
    let mut s = Both::new();
    let (task, _) = s.block("Faster start", 0);
    s.timer();
    let text = serde_json::to_string(&s.d).unwrap();
    s.d = Data::from_json(&text).unwrap();
    s.shadow = Shadow::of(&s.d);
    s.now += Duration::minutes(26);
    assert!(matches!(s.timer()[..], [What::Break { minutes: 5 }]));
    s.sync();
    assert_eq!(s.d.focus.run.as_ref().map(|r| r.task), Some(task));
    s.act(Command::Focus {
        focus: FocusAction::SetTask { task, on: false },
    })
    .unwrap();
}

#[test]
fn the_timer_runs_on_while_a_review_is_assigned_too_and_ends_with_it() {
    let mut s = Both::new();
    let waits = (100, "Look at this", true, false);
    s.issues.lock().unwrap().push(waits);
    s.sync();
    let before = s.d.tasks.len();
    let (task, _) = s.block("Look at this", 0);
    assert!(matches!(s.timer()[..], [What::Work { round: 1, .. }]));
    let mut r = Reminders::default();
    r.check(&s.d, &s.utc());
    for (mine, min) in [(true, 5), (false, 10)] {
        s.now += Duration::minutes(5);
        s.issues.lock().unwrap().last_mut().unwrap().3 = mine;
        s.sync();
        assert!(s.timer().is_empty(), "the timer goes on");
        let state = s.d.focus_state_in(s.utc(), &Utc);
        assert_eq!((state.task, state.worked_s), (Some(task), min * 60));
        assert_eq!(s.d.task(task).unwrap().tags.is_empty(), mine);
        assert!(
            r.check(&s.d, &s.utc()).is_empty(),
            "and nothing is said twice"
        );
        assert_eq!(s.d.tasks.len(), before);
    }
    // merged
    s.issues.lock().unwrap().last_mut().unwrap().2 = false;
    s.sync();
    assert!(s.d.task(task).unwrap().done);
    assert_eq!(s.timer(), [What::Ended(End::Done)]);
    assert_eq!(s.d.focus.worked.get(&task), Some(&600));
    assert_eq!(s.note(), NOTE);
}

#[test]
fn asking_for_a_new_review_ends_the_timer_on_ones_own_pull_request() {
    let mut s = Both::new();
    s.issues.lock().unwrap().push((200, "Mine", true, false));
    s.sync();
    let (task, _) = s.block("Mine", 60);
    let mut r = Reminders::default();
    assert!(r.check(&s.d, &s.utc()).is_empty());
    s.now += Duration::minutes(51);
    let shown = r.check(&s.d, &s.utc());
    assert_eq!((shown.len(), shown[0].task), (1, Some(task)));
    s.now += Duration::minutes(9);
    assert!(matches!(s.timer()[..], [What::Work { round: 1, .. }]));
    s.now += Duration::minutes(10);
    s.sync();
    assert!(s.timer().is_empty(), "the timer goes on");
    s.issues.lock().unwrap().last_mut().unwrap().3 = true;
    s.sync();
    assert!(s.d.task(task).unwrap().done);
    assert_eq!(s.timer(), [What::Ended(End::Done)]);
    assert_eq!(s.d.focus.worked.get(&task), Some(&600));
    // changes are wanted again: the same task, with the time worked
    s.issues.lock().unwrap().last_mut().unwrap().3 = false;
    s.sync();
    assert_eq!(s.id("Mine"), task);
    assert!(!s.d.task(task).unwrap().done);
    assert_eq!(s.d.focus.worked.get(&task), Some(&600));
    assert_eq!(s.note(), NOTE);
}
