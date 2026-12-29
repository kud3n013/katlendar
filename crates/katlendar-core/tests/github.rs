//! GitHub from end to end: the sync engine, the GitHub provider, and a
//! stand-in GitHub that keeps issues the way GitHub does. Each test checks
//! that an issue is here exactly once, and that what the person set on its
//! task outlives the sync.

use chrono::{Duration, NaiveDate, NaiveDateTime};
use katlendar_core::api::{Command, Outcome, Refusal};
use katlendar_core::edits::Shadow;
use katlendar_core::model::*;
use katlendar_core::sync::{github::GitHub, SyncEngine, Taken};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

const ME: u64 = 7;

#[derive(Clone)]
struct Issue {
    id: u64,
    repo: String,
    number: u64,
    title: String,
    /// when its milestone is due, and whether that is open
    milestone: Option<(&'static str, bool)>,
    labels: Vec<&'static str>,
    open: bool,
    mine: bool,
    pull: bool,
}

/// What goes wrong with one request.
#[derive(Clone, Copy, PartialEq)]
enum Fault {
    /// this status, with these headers
    Status(u16, &'static [(&'static str, &'static str)]),
    /// a 200 that is no JSON
    Html,
    /// a 200 with JSON that is not what was asked for
    Odd,
}

#[derive(Default)]
struct Fake {
    issues: Vec<Issue>,
    /// where an old address leads now, as path to path
    moved: HashMap<String, String>,
    deleted: Vec<String>,
    /// repositories the token can't see
    hidden: Vec<String>,
    /// organisations are left out for want of single sign-on
    partial: bool,
    per_page: usize,
    /// what the next requests whose path starts so meet
    faults: Vec<(&'static str, Fault)>,
    /// issues left out of the list although they are in it
    skipped: Vec<u64>,
    log: Vec<String>,
    /// where the app is installed, and whether each is suspended
    installs: Vec<bool>,
}

type Answer = (u16, String, Vec<(String, String)>);

impl Fake {
    fn json(&self, base: &str, i: &Issue) -> Value {
        let kind = if i.pull { "pull" } else { "issues" };
        let mut v = json!({
            "id": i.id, "number": i.number, "title": i.title,
            "milestone": i.milestone.map(|(at, open)| json!({
                "title": "1.0",
                "state": if open { "open" } else { "closed" },
                "due_on": (!at.is_empty()).then_some(at),
            })),
            "state": if i.open { "open" } else { "closed" },
            "url": format!("{base}/repos/{}/issues/{}", i.repo, i.number),
            "html_url": format!("https://github.com/{}/{kind}/{}", i.repo, i.number),
            "labels": i.labels.iter().map(|l| json!({"name": l})).collect::<Vec<_>>(),
            "assignees": if i.mine { json!([{"id": 3}, {"id": ME}]) } else { json!([{"id": 3}]) },
            "body": "words of the issue",
        });
        if i.pull {
            v["pull_request"] = json!({ "merged_at": null });
        }
        v
    }

    fn answer(&mut self, base: &str, url: &str) -> Answer {
        self.log.push(url.to_string());
        if let Some(at) = self.faults.iter().position(|(p, _)| url.starts_with(p)) {
            return match self.faults.remove(at).1 {
                Fault::Status(code, heads) => (
                    code,
                    json!({"message": "no"}).to_string(),
                    heads
                        .iter()
                        .map(|(k, v)| (k.to_string(), v.to_string()))
                        .collect(),
                ),
                Fault::Html => (200, "<html>sign in</html>".into(), vec![]),
                Fault::Odd => (200, "{}".into(), vec![]),
            };
        }
        if url == "/user" {
            return (200, json!({"id": ME, "login": "me"}).to_string(), vec![]);
        }
        let (path, query) = url.split_once('?').unwrap_or((url, ""));
        if path == "/issues" {
            assert!(query.contains("filter=assigned") && query.contains("state=open"));
            let page: usize = query
                .split('&')
                .find_map(|q| q.strip_prefix("page="))
                .map_or(1, |p| p.parse().unwrap());
            let all: Vec<&Issue> = self
                .issues
                .iter()
                .filter(|i| i.open && i.mine && !self.hidden.contains(&i.repo))
                .filter(|i| !self.skipped.contains(&i.id))
                .collect();
            let n = self.per_page.max(1);
            let part: Vec<Value> = all
                .iter()
                .skip((page - 1) * n)
                .take(n)
                .map(|i| self.json(base, i))
                .collect();
            let mut heads = vec![];
            if all.len() > page * n {
                let q = "filter=assigned&state=open&page";
                heads.push((
                    "Link".to_string(),
                    format!("<{base}/issues?{q}={}>; rel=\"next\"", page + 1),
                ));
            }
            if self.partial {
                heads.push((
                    "X-GitHub-SSO".into(),
                    "partial-results; organizations=1".into(),
                ));
            }
            return (200, Value::from(part).to_string(), heads);
        }
        if path == "/user/installations" {
            let all: Vec<Value> = (self.installs.iter())
                .map(|off| json!({"id": 1, "suspended_at": off.then_some("2026-12-01T00:00:00Z")}))
                .collect();
            let body = json!({"total_count": all.len(), "installations": all});
            return (200, body.to_string(), vec![]);
        }
        let no = |code| (code, json!({"message": "Not Found"}).to_string(), vec![]);
        if let Some(to) = self.moved.get(path) {
            return (
                301,
                json!({"message": "Moved Permanently"}).to_string(),
                vec![("Location".into(), format!("{base}{to}"))],
            );
        }
        if self.deleted.iter().any(|d| d == path) {
            return no(410);
        }
        match self
            .issues
            .iter()
            .find(|i| format!("/repos/{}/issues/{}", i.repo, i.number) == path)
        {
            Some(i) if !self.hidden.contains(&i.repo) => {
                (200, self.json(base, i).to_string(), vec![])
            }
            _ => no(404),
        }
    }
}

fn serve(fake: Arc<Mutex<Fake>>) -> String {
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let base = format!(
        "http://127.0.0.1:{}",
        server.server_addr().to_ip().unwrap().port()
    );
    let own = base.clone();
    std::thread::spawn(move || {
        for req in server.incoming_requests() {
            let head = |name: &'static str| {
                req.headers()
                    .iter()
                    .find(|h| h.field.equiv(name))
                    .map(|h| h.value.as_str().to_string())
                    .unwrap_or_default()
            };
            assert_eq!(req.method().as_str(), "GET", "GitHub is only read");
            assert_eq!(head("Authorization"), "Bearer test_token");
            assert_eq!(head("User-Agent"), "katlendar");
            assert_eq!(head("X-GitHub-Api-Version"), "2026-03-10");
            let (code, body, heads) = fake.lock().unwrap().answer(&own, req.url());
            let mut resp = tiny_http::Response::from_string(body).with_status_code(code);
            for (k, v) in heads {
                resp.add_header(tiny_http::Header::from_bytes(k, v).unwrap());
            }
            let _ = req.respond(resp);
        }
    });
    base
}

struct App {
    d: Data,
    shadow: Shadow,
    engine: SyncEngine,
    now: NaiveDateTime,
    list: u64,
    fake: Arc<Mutex<Fake>>,
}

fn engine(base: &str) -> SyncEngine {
    let base = base.to_string();
    SyncEngine {
        connect: Some(Arc::new(move |_| {
            Ok(Box::new(GitHub::at(&base, "test_token")))
        })),
        ..Default::default()
    }
}

impl App {
    fn new(issues: Vec<Issue>) -> App {
        let fake = Arc::new(Mutex::new(Fake {
            issues,
            per_page: 100,
            ..Default::default()
        }));
        let base = serve(fake.clone());
        let now = NaiveDate::from_ymd_opt(2026, 12, 21)
            .unwrap()
            .and_hms_opt(9, 0, 0)
            .unwrap();
        let mut d = Data::sample(now.date());
        d.accounts.clear();
        d.calendars
            .retain(|c| c.url.is_none() && c.account.is_none());
        let account = d.new_id();
        d.accounts.push(Account {
            id: account,
            server: base.clone(),
            username: "GitHub".into(),
            github: true,
            ..Default::default()
        });
        let shadow = Shadow::of(&d);
        let mut app = App {
            d,
            shadow,
            engine: engine(&base),
            now,
            list: 0,
            fake,
        };
        app.sync();
        app.list = app
            .d
            .lists
            .iter()
            .find(|l| l.account == Some(account))
            .expect("the GitHub list")
            .id;
        app
    }

    fn sync(&mut self) -> Vec<Taken> {
        self.shadow.note(&mut self.d);
        let taken = self.engine.sync_now(&mut self.d, self.now);
        self.shadow = Shadow::of(&self.d);
        taken
    }

    /// Saves, quits and starts again: what is not in the files is gone.
    fn restart(&mut self) {
        let text = serde_json::to_string(&self.d).unwrap();
        self.d = Data::from_json(&text).unwrap();
        self.shadow = Shadow::of(&self.d);
        let base = self.d.accounts[0].server.clone();
        self.engine = engine(&base);
    }

    fn run(&mut self, cmd: Command) -> Result<(), Refusal> {
        self.d.run(cmd, self.now).map(|_| ())?;
        self.shadow.note(&mut self.d);
        Ok(())
    }

    fn at(&self, id: u64) -> std::sync::MutexGuard<'_, Fake> {
        let f = self.fake.lock().unwrap();
        assert!(f.issues.iter().any(|i| i.id == id));
        f
    }

    fn change(&self, id: u64, how: impl FnOnce(&mut Issue)) {
        how(self.at(id).issues.iter_mut().find(|i| i.id == id).unwrap());
    }

    fn fault(&self, path: &'static str, f: Fault) {
        self.fake.lock().unwrap().faults.push((path, f));
    }

    fn tasks(&self) -> Vec<&Task> {
        self.d
            .tasks
            .iter()
            .filter(|t| t.list == self.list)
            .collect()
    }

    fn titles(&self) -> Vec<String> {
        let mut t: Vec<String> = self.tasks().iter().map(|t| t.title.clone()).collect();
        t.sort();
        t
    }

    fn task(&self, title: &str) -> &Task {
        let all: Vec<&Task> = self.d.tasks.iter().filter(|t| t.title == title).collect();
        assert_eq!(all.len(), 1, "{title} is here {} times", all.len());
        all[0]
    }

    /// Gives a task a due date, a length and a priority, a session
    /// yesterday and one tomorrow, as a person would.
    fn plan(&mut self, title: &str) -> u64 {
        let id = self.task(title).id;
        let due = self.now.date() + Duration::days(5);
        let t = self.d.task_mut(id).unwrap();
        (t.due, t.duration_min, t.priority) = (Some(due), Some(90), 1);
        t.tags.push("mine".into());
        t.notes += "\n\nmy own words";
        for days in [-1, 1] {
            let start = self.now + Duration::days(days);
            let (event, _) = self.d.place_task(id, start).unwrap();
            assert!(self.d.event(event).is_some());
        }
        id
    }

    fn planned(&self, title: &str, id: u64) {
        let t = self.task(title);
        assert_eq!(t.id, id, "the same task");
        assert_eq!(t.due, Some(self.now.date() + Duration::days(5)));
        assert_eq!((t.duration_min, t.priority), (Some(90), 1));
        assert!(t.tags.contains(&"mine".to_string()));
        assert!(t.notes.ends_with("my own words"));
        assert_eq!(self.blocks(id), 2);
    }

    fn blocks(&self, id: u64) -> usize {
        self.d
            .events
            .iter()
            .filter(|e| e.task_id == Some(id))
            .count()
    }
}

fn issue(id: u64, title: &str) -> Issue {
    Issue {
        id,
        repo: "o/r".into(),
        number: id,
        title: title.into(),
        milestone: None,
        labels: vec![],
        open: true,
        mine: true,
        pull: false,
    }
}

fn two() -> App {
    App::new(vec![issue(1, "One"), issue(2, "Two")])
}

#[test]
fn issues_and_pull_requests_come_in_once_with_labels_and_link() {
    let mut a = App::new(vec![
        Issue {
            labels: vec!["bug", "good first issue"],
            ..issue(1, "Crash on start")
        },
        Issue {
            pull: true,
            ..issue(2, "Fix the crash")
        },
        Issue {
            mine: false,
            ..issue(3, "Someone else's")
        },
    ]);
    for _ in 0..4 {
        a.sync();
        a.restart();
    }
    assert_eq!(a.titles(), ["Crash on start", "Fix the crash"]);
    let t = a.task("Crash on start");
    assert_eq!(t.tags, ["bug", "good-first-issue"]);
    assert_eq!(t.notes, "[o/r#1](https://github.com/o/r/issues/1)");
    assert!(!t.done && t.due.is_none());
    assert_eq!(
        a.task("Fix the crash").notes,
        "[o/r#2](https://github.com/o/r/pull/2)"
    );
    assert_eq!(a.d.list_title(a.list), "GitHub");
    // nothing of the issue's text is kept
    assert!(!serde_json::to_string(&a.d)
        .unwrap()
        .contains("words of the issue"));
}

#[test]
fn what_the_person_set_outlives_every_sync() {
    let mut a = two();
    let id = a.plan("One");
    a.sync();
    a.planned("One", id);
    a.change(1, |i| {
        i.title = "One, renamed".into();
        i.labels = vec!["bug"];
    });
    a.sync();
    a.planned("One, renamed", id);
    assert_eq!(a.task("One, renamed").tags, ["mine", "bug"]);
    a.change(1, |i| i.labels = vec!["docs"]);
    a.sync();
    assert_eq!(a.task("One, renamed").tags, ["mine", "docs"]);
    // its blocks took the new title
    assert!(a
        .d
        .events
        .iter()
        .filter(|e| e.task_id == Some(id))
        .all(|e| e.title == "One, renamed"));
    // a title of one's own stays until GitHub's changes
    a.d.task_mut(id).unwrap().title = "Mine".into();
    a.sync();
    a.planned("Mine", id);
}

fn day(m: u32, d: u32) -> Option<NaiveDate> {
    NaiveDate::from_ymd_opt(2027, m, d)
}

#[test]
fn a_milestones_date_is_the_due_date_and_moves_with_it() {
    let mut a = App::new(vec![
        Issue {
            milestone: Some(("2027-01-10T00:00:00Z", true)),
            ..issue(1, "One")
        },
        // one without a date, and one that is over
        Issue {
            milestone: Some(("", true)),
            ..issue(2, "Two")
        },
        Issue {
            milestone: Some(("2020-01-10T00:00:00Z", false)),
            pull: true,
            ..issue(3, "Three")
        },
    ]);
    assert_eq!(a.task("One").due, day(1, 10));
    assert_eq!((a.task("Two").due, a.task("Three").due), (None, None));
    // the milestone moves, the issue goes to another, whose stamp is an old
    // one, leaves it, and comes back
    for (at, due) in [
        (Some(("2027-01-12T00:00:00Z", true)), day(1, 12)),
        (Some(("2027-03-31T07:00:00Z", true)), day(3, 31)),
        (None, None),
        (Some(("2027-01-12T00:00:00Z", true)), day(1, 12)),
        (Some(("2027-01-12T00:00:00Z", false)), None),
        (Some(("2027-01-12T00:00:00Z", true)), day(1, 12)),
        (Some(("", true)), None),
    ] {
        a.change(1, |i| i.milestone = at);
        a.sync();
        assert_eq!(a.task("One").due, due, "{at:?}");
        a.restart();
        a.sync();
        assert_eq!(a.task("One").due, due, "{at:?} once more");
    }
}

#[test]
fn a_due_date_of_ones_own_outlives_the_milestone() {
    // set, moved to another day and removed
    for own in [day(2, 1), day(1, 5), None] {
        let mut a = App::new(vec![Issue {
            milestone: Some(("2027-01-10T00:00:00Z", true)),
            ..issue(1, "One")
        }]);
        let task = a.task("One").id;
        a.run(Command::SetDue { task, due: own }).unwrap();
        // the last but one happens to be the person's day
        for at in [
            "2027-01-10T00:00:00Z",
            "2027-01-12T00:00:00Z",
            "2027-02-01T00:00:00Z",
            "2027-02-20T00:00:00Z",
        ] {
            a.change(1, |i| i.milestone = Some((at, true)));
            a.sync();
            a.restart();
            assert_eq!(a.task("One").due, own, "{at}");
        }
        a.change(1, |i| i.milestone = None);
        a.sync();
        assert_eq!(a.task("One").due, own);
    }
}

#[test]
fn tasks_from_before_milestones_take_the_date_unless_they_have_one() {
    let mut a = App::new((1..=3).map(|n| issue(n, &format!("T{n}"))).collect());
    let (own, same) = (a.task("T2").id, a.task("T3").id);
    a.run(Command::SetDue {
        task: own,
        due: day(2, 1),
    })
    .unwrap();
    a.run(Command::SetDue {
        task: same,
        due: day(1, 10),
    })
    .unwrap();
    for t in &a.d.tasks {
        let raw = t.raw.as_deref().unwrap_or("");
        assert!(!raw.contains("due"), "as an older Katlendar wrote it");
    }
    for at in ["2027-01-10T00:00:00Z", "2027-01-20T00:00:00Z"] {
        for id in 1..=3 {
            a.change(id, |i| i.milestone = Some((at, true)));
        }
        a.sync();
        a.restart();
        assert_eq!(a.task("T2").due, day(2, 1));
        assert_eq!(a.task("T3").due, day(1, 10), "theirs, although the same");
    }
    assert_eq!(a.task("T1").due, day(1, 20));
}

/// An issue without a milestone, scheduled for the 22nd, which gives it that
/// day as its due date; with its task and the block.
fn scheduled() -> (App, u64, u64) {
    let mut a = App::new(vec![issue(1, "One")]);
    a.d.prefs.auto_due = true;
    let task = a.task("One").id;
    schedule(&mut a, task);
    a.sync();
    a.restart();
    a.sync();
    assert_eq!(a.task("One").due_by(), Some(DueBy::Scheduling));
    let event = a.d.events.iter().find(|e| e.task_id == Some(task));
    let event = event.unwrap().id;
    (a, task, event)
}

fn schedule(a: &mut App, task: u64) {
    let start = a.now + Duration::days(1);
    a.run(Command::ScheduleTask { task, start }).unwrap();
    assert_eq!(a.task("One").due, Some(start.date()));
}

/// Deletes the block and says what that did to the due date.
fn unschedule(a: &mut App, id: u64) -> Option<DueLeft> {
    let done = a.d.run(Command::DeleteEvent { id }, a.now).unwrap();
    a.shadow.note(&mut a.d);
    match done {
        Outcome::EventDeleted { due, .. } => due,
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_milestones_date_replaces_one_that_only_scheduling_gave() {
    // another day than the block's, and the very same one
    for (at, due) in [
        ("2027-01-10T00:00:00Z", day(1, 10)),
        (
            "2026-12-22T00:00:00Z",
            NaiveDate::from_ymd_opt(2026, 12, 22),
        ),
    ] {
        let (mut a, task, event) = scheduled();
        a.change(1, |i| i.milestone = Some((at, true)));
        a.sync();
        assert_eq!((a.task("One").due, a.task("One").due_by()), (due, None));
        // unscheduling takes only scheduling's own dates along
        let left = unschedule(&mut a, event);
        assert!(left.is_none_or(|l| !l.removed), "{at}");
        for _ in 0..2 {
            a.sync();
            a.restart();
            assert_eq!(a.task("One").due, due, "{at}");
        }
        // it follows the milestone like any other
        a.change(1, |i| i.milestone = Some(("2027-01-20T00:00:00Z", true)));
        a.sync();
        assert_eq!(a.task("One").due, day(1, 20));
        a.change(1, |i| i.milestone = None);
        a.sync();
        assert_eq!(a.task("One").due, None);
        // and scheduling may give one again, which a sync leaves alone
        schedule(&mut a, task);
        a.sync();
        assert_eq!(a.task("One").due_by(), Some(DueBy::Scheduling));
    }
}

#[test]
fn unscheduled_before_the_milestone_came_it_takes_the_date_too() {
    let (mut a, _, event) = scheduled();
    assert!(unschedule(&mut a, event).unwrap().removed);
    a.change(1, |i| i.milestone = Some(("2027-01-10T00:00:00Z", true)));
    a.sync();
    assert_eq!(a.task("One").due, day(1, 10));
}

#[test]
fn a_date_the_person_set_or_removed_outlives_scheduling_and_milestones() {
    // set over scheduling's
    let (mut a, task, event) = scheduled();
    let own = day(2, 1);
    a.run(Command::SetDue { task, due: own }).unwrap();
    a.change(1, |i| i.milestone = Some(("2027-01-10T00:00:00Z", true)));
    a.sync();
    assert_eq!(unschedule(&mut a, event), None);
    a.sync();
    a.restart();
    a.sync();
    assert_eq!(a.task("One").due, own);
    // the milestone's removed, then scheduled, with and without a sync
    // between: the milestone's does not come back
    for sync in [true, false] {
        let mut a = App::new(vec![Issue {
            milestone: Some(("2027-01-10T00:00:00Z", true)),
            ..issue(1, "One")
        }]);
        a.d.prefs.auto_due = true;
        let task = a.task("One").id;
        a.run(Command::SetDue { task, due: None }).unwrap();
        if sync {
            a.sync();
        }
        schedule(&mut a, task);
        a.change(1, |i| i.milestone = Some(("2027-01-12T00:00:00Z", true)));
        for _ in 0..2 {
            a.sync();
            a.restart();
            assert_eq!(a.task("One").due_by(), Some(DueBy::Scheduling));
        }
        let event = a.d.events.iter().find(|e| e.task_id == Some(task));
        let event = event.unwrap().id;
        assert!(unschedule(&mut a, event).unwrap().removed);
        a.sync();
        assert_eq!(a.task("One").due, None);
    }
}

#[test]
fn the_answer_about_a_milestones_date_after_unscheduling_holds() {
    for remove in [true, false] {
        // the milestone's date is the day of the block, so it is asked about
        let (mut a, task, event) = scheduled();
        a.change(1, |i| i.milestone = Some(("2026-12-22T00:00:00Z", true)));
        a.sync();
        let due = a.task("One").due;
        let left = unschedule(&mut a, event).expect("a question");
        assert!(!left.removed);
        // the two answers, as the message gives them
        let answer = due.filter(|_| !remove);
        a.run(Command::SetDue { task, due: answer }).unwrap();
        for _ in 0..2 {
            a.sync();
            a.restart();
            assert_eq!(a.task("One").due, answer);
        }
        // it is the person's now, so it stays when the milestone moves
        a.change(1, |i| i.milestone = Some(("2027-01-20T00:00:00Z", true)));
        a.sync();
        assert_eq!(a.task("One").due, answer);
        // out of the milestone and into another: one that was removed is
        // forgotten then, one that was kept is still theirs
        a.change(1, |i| i.milestone = None);
        a.sync();
        assert_eq!(a.task("One").due, answer);
        a.change(1, |i| i.milestone = Some(("2027-03-01T00:00:00Z", true)));
        a.sync();
        assert_eq!(a.task("One").due, answer.or(day(3, 1)));
    }
}

#[test]
fn an_odd_milestone_changes_nothing() {
    let mut a = two();
    let id = a.plan("One");
    a.change(1, |i| i.milestone = Some(("soon", true)));
    a.change(2, |i| i.open = false);
    a.sync();
    a.planned("One", id);
    assert!(!a.task("Two").done && a.d.accounts[0].error.is_some());
}

#[test]
fn a_closed_issue_is_done_and_a_reopened_one_open_again() {
    let mut a = two();
    let id = a.plan("One");
    a.change(1, |i| i.open = false);
    a.sync();
    assert!(a.task("One").done);
    a.planned("One", id);
    // it is not asked for again
    a.fake.lock().unwrap().log.clear();
    a.sync();
    assert!(!a
        .fake
        .lock()
        .unwrap()
        .log
        .iter()
        .any(|l| l.contains("/repos/")));
    a.change(1, |i| i.open = true);
    a.restart();
    a.sync();
    assert!(!a.task("One").done);
    a.planned("One", id);
    assert_eq!(a.titles(), ["One", "Two"]);
}

#[test]
fn a_tick_here_stays_here() {
    let mut a = two();
    let id = a.task("One").id;
    a.run(Command::ToggleTask { id }).unwrap();
    a.sync();
    a.restart();
    a.sync();
    assert!(a.task("One").done, "GitHub still has it open");
    // closed there too, then opened again: that is news
    a.change(1, |i| i.open = false);
    a.sync();
    assert!(a.task("One").done);
    a.change(1, |i| i.open = true);
    a.sync();
    assert!(!a.task("One").done);
}

#[test]
fn no_longer_assigned_leaves_with_the_blocks_ahead() {
    let mut a = two();
    let id = a.plan("One");
    let before = a.d.events.len();
    a.change(1, |i| i.mine = false);
    a.sync();
    assert_eq!(a.titles(), ["Two"]);
    assert_eq!(a.blocks(id), 0);
    assert_eq!(
        a.d.events.len(),
        before - 1,
        "yesterday's stays, as an event"
    );
    // assigned again: it comes in once, as a new task
    a.change(1, |i| i.mine = true);
    a.sync();
    a.sync();
    assert_eq!(a.titles(), ["One", "Two"]);
}

#[test]
fn an_issue_moved_to_another_repository_stays_one_task() {
    // GitHub does not say whether a moved issue keeps its id: both ways
    for new_id in [1, 91] {
        let mut a = two();
        let id = a.plan("One");
        a.change(1, |i| {
            i.id = new_id;
            i.repo = "o/other".into();
            i.number = 40;
        });
        a.fake.lock().unwrap().moved.insert(
            "/repos/o/r/issues/1".into(),
            "/repos/o/other/issues/40".into(),
        );
        a.sync();
        a.restart();
        a.sync();
        a.planned("One", id);
        assert_eq!(a.titles(), ["One", "Two"]);
        assert!(a
            .task("One")
            .notes
            .starts_with("[o/other#40](https://github.com/o/other/issues/40)"));
    }
}

/// While GitHub does not say where the old issue went, the moved one is here
/// a second time. Once it does, nothing worked on either is lost.
#[test]
fn an_issue_here_twice_becomes_one_with_the_time_worked_on_both() {
    use chrono::Utc;
    use katlendar_core::focus::{FocusAction, What};
    // the timer runs on the copy that goes, or on the one that stays
    for on_the_new in [true, false] {
        let mut a = two();
        let old = a.plan("One");
        a.change(1, |i| (i.id, i.number, i.repo) = (91, 40, "o/other".into()));
        a.fake.lock().unwrap().moved.insert(
            "/repos/o/r/issues/1".into(),
            "/repos/o/other/issues/40".into(),
        );
        a.fault("/repos/o/r/issues/1", Fault::Status(403, &[]));
        a.sync();
        assert_eq!(a.titles(), ["One", "One", "Two"]);
        let new = (a.tasks().iter())
            .find(|t| t.title == "One" && t.id != old)
            .unwrap()
            .id;
        a.d.focus.worked = [(old, 600), (new, 300)].into();
        let task = if on_the_new { new } else { old };
        a.d.place_task(task, a.now).unwrap();
        let now = a.now.and_utc();
        let start = FocusAction::Start { task: Some(task) };
        a.d.focus_act_in(start, now, &Utc).unwrap();

        a.sync();
        assert_eq!(a.titles(), ["One", "Two"]);
        assert_eq!((a.task("One").id, a.blocks(old)), (old, 3));
        let later = now + Duration::minutes(5);
        let seen = a.d.focus_settle_in(later, &Utc, true);
        assert!(seen.is_empty(), "the timer goes on: {seen:?}");
        let state = a.d.focus_state_in(later, &Utc);
        assert_eq!(state.task, Some(old));
        assert_eq!(state.worked_s, 600 + 300 + 300);
        a.restart();
        let end = a.d.focus_settle_in(now + Duration::minutes(25), &Utc, true);
        assert!(matches!(end[0].what, What::Break { .. }), "{end:?}");
        assert_eq!(a.d.focus.worked, [(old, 600 + 300 + 1500)].into());
    }
}

#[test]
fn an_issue_moved_and_closed_or_given_away_is_not_a_second_one() {
    let mut a = two();
    let (one, two) = (a.plan("One"), a.plan("Two"));
    for (id, open, mine) in [(1, false, true), (2, true, false)] {
        a.change(id, |i| {
            (i.id, i.repo) = (90 + id, "o/other".into());
            (i.open, i.mine) = (open, mine);
        });
        a.fake.lock().unwrap().moved.insert(
            format!("/repos/o/r/issues/{id}"),
            format!("/repos/o/other/issues/{id}"),
        );
    }
    a.sync();
    a.sync();
    assert_eq!(a.titles(), ["One"]);
    assert!(a.task("One").done);
    a.planned("One", one);
    assert_eq!(a.blocks(two), 0);
}

#[test]
fn a_renamed_repository_changes_only_the_link() {
    let mut a = two();
    let id = a.plan("One");
    for i in &mut a.fake.lock().unwrap().issues {
        i.repo = "o/new-name".into();
    }
    a.sync();
    a.sync();
    a.planned("One", id);
    assert_eq!(a.titles(), ["One", "Two"]);
    assert!(a.task("One").notes.starts_with("[o/new-name#1]"));
    // closed after the rename, and the old name leads there: still the same
    a.change(1, |i| i.open = false);
    a.sync();
    assert!(a.task("One").done);
    a.planned("One", id);
}

#[test]
fn a_deleted_issue_leaves_and_one_of_its_number_is_another() {
    let mut a = two();
    a.plan("One");
    a.fake.lock().unwrap().issues.retain(|i| i.id != 1);
    a.fake
        .lock()
        .unwrap()
        .deleted
        .push("/repos/o/r/issues/1".into());
    a.sync();
    assert_eq!(a.titles(), ["Two"]);
    // the repository was deleted, and one of its name has a new issue 2
    a.change(2, |i| {
        i.id = 50;
        i.title = "Another".into();
    });
    let old = a.plan("Two");
    a.sync();
    assert_eq!(a.titles(), ["Another"]);
    assert_eq!(a.blocks(old), 0);
    assert!(a.task("Another").due.is_none());
}

#[test]
fn an_answer_that_is_lost_or_odd_changes_nothing() {
    const LIMIT: &[(&str, &str)] = &[];
    for fault in [
        Fault::Status(500, LIMIT),
        Fault::Status(502, LIMIT),
        Fault::Html,
        Fault::Odd,
    ] {
        for path in ["/issues", "/repos/", "/user"] {
            let mut a = two();
            let id = a.plan("One");
            a.change(2, |i| i.open = false);
            // the first /user is the listing's, and the second the pull's
            a.fault(path, fault);
            a.sync();
            assert_eq!(a.titles(), ["One", "Two"], "after a fault at {path}");
            a.planned("One", id);
            assert!(!a.task("Two").done);
            a.sync();
            a.sync();
            assert_eq!(a.titles(), ["One", "Two"]);
            a.planned("One", id);
            assert!(a.task("Two").done, "the next sync catches up");
            assert!(a.d.accounts[0].error.is_none());
        }
    }
}

#[test]
fn an_issue_left_out_of_the_list_is_asked_for_before_it_goes() {
    let mut a = two();
    let id = a.plan("One");
    a.fake.lock().unwrap().skipped = vec![1, 2];
    a.sync();
    a.planned("One", id);
    assert_eq!(a.titles(), ["One", "Two"]);
}

#[test]
fn organisations_left_out_for_single_sign_on_keep_their_tasks() {
    let mut a = two();
    let id = a.plan("One");
    {
        let mut f = a.fake.lock().unwrap();
        f.partial = true;
        f.hidden = vec!["o/r".into()];
    }
    a.sync();
    a.planned("One", id);
    // without that word from GitHub, what can't be seen is gone
    a.fake.lock().unwrap().partial = false;
    a.sync();
    assert!(a.titles().is_empty());
}

#[test]
fn many_pages_are_read_whole() {
    let mut a = App::new((1..=23).map(|n| issue(n, &format!("T{n:02}"))).collect());
    a.fake.lock().unwrap().per_page = 5;
    a.fake.lock().unwrap().log.clear();
    a.sync();
    assert_eq!(a.tasks().len(), 23);
    let f = a.fake.lock().unwrap();
    assert_eq!(f.log.iter().filter(|l| l.starts_with("/issues")).count(), 5);
}

#[test]
fn nothing_is_sent_before_the_time_github_names() {
    let mut a = two();
    a.fault("/user", Fault::Status(403, &[("Retry-After", "2")]));
    a.sync();
    a.fake.lock().unwrap().log.clear();
    a.sync();
    a.sync();
    assert!(a.fake.lock().unwrap().log.is_empty());
    assert_eq!(a.titles(), ["One", "Two"]);
    std::thread::sleep(std::time::Duration::from_millis(2100));
    a.sync();
    assert!(!a.fake.lock().unwrap().log.is_empty());
    assert!(a.d.accounts[0].error.is_none());
}

#[test]
fn a_refused_token_says_so_and_keeps_the_tasks() {
    let mut a = two();
    let id = a.plan("One");
    a.fault("/user", Fault::Status(401, &[]));
    a.sync();
    assert!(a.d.accounts[0]
        .error
        .as_deref()
        .unwrap()
        .contains("Connect again under Settings"));
    a.planned("One", id);
    // a token without the permission: what to give it
    a.fault("/issues", Fault::Status(403, &[]));
    a.sync();
    assert!(a.d.accounts[0]
        .error
        .as_deref()
        .unwrap()
        .contains("read access"));
    a.planned("One", id);
}

#[test]
fn a_new_token_replaces_one_that_ran_out() {
    let mut a = two();
    let id = a.plan("One");
    let account = a.d.accounts[0].id;
    let paste = |a: &mut App| {
        let job = a.engine.account(&a.d, account, Some("new".into())).unwrap();
        let got = Mutex::new(vec![]);
        job.run(&|r| got.lock().unwrap().push(r));
        for r in got.into_inner().unwrap() {
            let taken = a.engine.take(&mut a.d, r, a.now, 0.0);
            assert!(!matches!(taken, Taken::SignInFailed { .. }));
        }
    };
    // one that GitHub refuses too must not take the account away
    a.fault("/user", Fault::Status(401, &[]));
    paste(&mut a);
    assert!(a.d.accounts[0].error.is_some());
    a.planned("One", id);
    paste(&mut a);
    assert!(a.d.accounts[0].error.is_none());
    a.sync();
    a.planned("One", id);
    assert_eq!(a.titles(), ["One", "Two"]);
}

#[test]
fn an_undo_or_an_old_backup_does_not_double_anything() {
    let mut a = two();
    let id = a.plan("One");
    let old = a.d.clone();
    a.change(1, |i| i.open = false);
    a.change(2, |i| i.mine = false);
    a.fake.lock().unwrap().issues.push(issue(3, "Three"));
    a.sync();
    assert_eq!(a.titles(), ["One", "Three"]);
    a.d = old;
    a.shadow = Shadow::of(&a.d);
    a.sync();
    a.sync();
    assert_eq!(a.titles(), ["One", "Three"]);
    assert!(a.task("One").done);
    a.planned("One", id);
}

#[test]
fn a_github_task_stays_in_its_list() {
    let mut a = two();
    let id = a.plan("One");
    let other = a.d.tasks.iter().find(|t| t.list == 0).unwrap().id;
    let locked = |r: Result<(), Refusal>| assert!(matches!(r, Err(Refusal::Locked { .. })));
    locked(a.run(Command::DeleteTask { id }));
    locked(a.run(Command::MoveTask {
        id,
        next_to: other,
        after: true,
        list: Some(0),
    }));
    // the task window saves the rest and leaves the list
    let mut edit = a.d.task(id).unwrap().clone();
    (edit.list, edit.duration_min) = (0, Some(30));
    a.run(Command::SaveTask { task: edit }).unwrap();
    assert_eq!(a.task("One").list, a.list);
    assert_eq!(a.task("One").duration_min, Some(30));
    a.sync();
    assert_eq!(a.titles(), ["One", "Two"]);
    // closed on GitHub, it can go, and does not come back
    a.change(1, |i| i.open = false);
    a.sync();
    a.run(Command::DeleteTask { id }).unwrap();
    a.sync();
    assert_eq!(a.titles(), ["Two"]);
}

#[test]
fn a_repeat_set_here_leaves_a_task_of_ones_own() {
    let mut a = two();
    let id = a.plan("One");
    a.d.task_mut(id).unwrap().repeat = Repeat::Daily;
    a.run(Command::ToggleTask { id }).unwrap();
    a.change(1, |i| i.open = false);
    a.sync();
    a.sync();
    let of_github: Vec<&Task> =
        a.d.tasks
            .iter()
            .filter(|t| t.uid.as_deref() == Some("1"))
            .collect();
    assert_eq!(of_github.len(), 1);
    assert!(of_github[0].done);
    assert_eq!(a.titles(), ["One", "One", "Two"], "the next time, open");
}

#[test]
fn an_account_whose_mark_was_dropped_is_github_again_on_load() {
    let mut a = two();
    a.d.accounts[0].server = katlendar_core::sync::github::API.into();
    let mut v = serde_json::to_value(&a.d).unwrap();
    v["accounts"][0].as_object_mut().unwrap().remove("github");
    let d = Data::from_json(&v.to_string()).unwrap();
    assert!(d.accounts[0].github);
}

#[test]
fn an_app_installed_nowhere_drops_no_task() {
    let mut a = two();
    let id = a.plan("One");
    let base = a.d.accounts[0].server.clone();
    // the person signs in to the app, which sees no repository yet
    a.engine.connect = Some(Arc::new(move |_| {
        Ok(Box::new(GitHub::at(&base, "test_token").signed_in()))
    }));
    let repos: Vec<String> = {
        let mut f = a.fake.lock().unwrap();
        f.hidden = f.issues.iter().map(|i| i.repo.clone()).collect();
        f.installs = vec![true]; // suspended counts as none
        f.hidden.clone()
    };
    a.sync();
    a.planned("One", id);
    assert_eq!(a.tasks().len(), 2);
    let said = a.d.accounts[0].error.clone().unwrap();
    assert!(said.contains("can’t see any repository"), "{said}");
    // once it is installed all is as before
    {
        let mut f = a.fake.lock().unwrap();
        (f.hidden, f.installs) = (vec![], vec![false]);
    }
    a.sync();
    a.planned("One", id);
    assert_eq!(a.d.accounts[0].error, None);
    // and what it may no longer see while installed leaves the list
    a.fake.lock().unwrap().hidden = repos;
    a.sync();
    assert!(a.tasks().is_empty());
}
