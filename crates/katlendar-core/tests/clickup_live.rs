//! Sync with the real ClickUp, through the same engine and provider the
//! window uses, checked on both sides: what Katlendar holds and what
//! ClickUp's own API says.
//!
//! Every test here is ignored, so `cargo test` never reaches ClickUp. To run
//! them, name a ClickUp List that may be written to and say where the token
//! is, then ask for the ignored tests one at a time:
//!
//! ```bash
//! KATLENDAR_LIVE_CLICKUP_LIST=<list id> KATLENDAR_LIVE_CLICKUP_ACCOUNT=<account id> \
//!   cargo test -p katlendar-core --test clickup_live -- --ignored --test-threads=1
//! ```
//!
//! `KATLENDAR_LIVE_CLICKUP_ACCOUNT` is the id of a ClickUp account in
//! Katlendar's data, whose token is read from the keyring as the app reads
//! it; `KATLENDAR_LIVE_CLICKUP_TOKEN` gives one instead. The token is never
//! printed. Only the named List is synced: the account's other Lists are
//! left out before anything is pulled or sent. Every task made here is named
//! "Katlendar live test …" and deleted again when its test ends, and tasks
//! of that name left by a run that was stopped are deleted at the start.

use chrono::{Duration, Local, NaiveDateTime};
use katlendar_core::api::{Command, Outcome, TaskRequest};
use katlendar_core::edits::Shadow;
use katlendar_core::model::*;
use katlendar_core::sync::{
    clickup::{ClickUp, API},
    Delta, Provider, PushResult, RemoteCalendar, SyncEngine, SyncError,
};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use std::time::Instant;

const PREFIX: &str = "Katlendar live test";

struct Live {
    token: String,
    list: String,
}

fn live() -> Live {
    let list = std::env::var("KATLENDAR_LIVE_CLICKUP_LIST")
        .expect("KATLENDAR_LIVE_CLICKUP_LIST names the ClickUp List to test in");
    let token = match std::env::var("KATLENDAR_LIVE_CLICKUP_TOKEN") {
        Ok(t) => t,
        Err(_) => {
            let id: u64 = std::env::var("KATLENDAR_LIVE_CLICKUP_ACCOUNT")
                .expect("KATLENDAR_LIVE_CLICKUP_ACCOUNT or KATLENDAR_LIVE_CLICKUP_TOKEN is set")
                .parse()
                .expect("an account id is a number");
            katlendar_core::secrets::get(&katlendar_core::secrets::account_key(id), false)
                .unwrap_or_else(|_| panic!("the keyring holds no token for account {id}"))
        }
    };
    Live { token, list }
}

/// ClickUp's API asked directly, apart from Katlendar's code: what the tests
/// check against, and how they change things "in ClickUp".
struct Raw {
    token: String,
    list: String,
    last: Mutex<Instant>,
}

impl Raw {
    fn call(&self, method: &str, path: &str, body: Option<Value>) -> Value {
        for _ in 0..8 {
            // ClickUp takes 100 requests a minute from one token
            {
                let mut last = self.last.lock().unwrap();
                let wait = std::time::Duration::from_millis(700).saturating_sub(last.elapsed());
                std::thread::sleep(wait);
                *last = Instant::now();
            }
            let agent: ureq::Agent = ureq::Agent::config_builder()
                .http_status_as_error(false)
                .build()
                .into();
            let url = format!("{API}{path}");
            let req = ureq::http::Request::builder()
                .method(method)
                .uri(&url)
                .header("Authorization", &self.token)
                .header("Content-Type", "application/json");
            let res = match &body {
                Some(b) => agent.run(req.body(b.to_string()).unwrap()),
                None => agent.run(req.body(()).unwrap()),
            };
            let mut res = match res {
                Ok(r) => r,
                Err(e) => {
                    eprintln!("ClickUp could not be reached ({e}); trying again");
                    std::thread::sleep(std::time::Duration::from_secs(5));
                    continue;
                }
            };
            let status = res.status().as_u16();
            let text = res.body_mut().read_to_string().unwrap_or_default();
            if status == 429 || status >= 500 {
                eprintln!("ClickUp said {status}; waiting a minute");
                std::thread::sleep(std::time::Duration::from_secs(60));
                continue;
            }
            assert!(
                status < 300 || (method == "DELETE" && status == 404),
                "{method} {path}: ClickUp said {status}: {text}"
            );
            return serde_json::from_str(&text).unwrap_or(Value::Null);
        }
        panic!("{method} {path}: ClickUp kept refusing");
    }

    /// Every task of the List, closed ones and subtasks too.
    fn tasks(&self) -> Vec<Value> {
        let mut all = vec![];
        for page in 0.. {
            let v = self.call(
                "GET",
                &format!(
                    "/list/{}/task?include_closed=true&subtasks=true&page={page}",
                    self.list
                ),
                None,
            );
            let got = v["tasks"].as_array().cloned().unwrap_or_default();
            let n = got.len();
            all.extend(got);
            if v["last_page"].as_bool().unwrap_or(n < 100) || n == 0 {
                break;
            }
        }
        all
    }

    fn named(&self, name: &str) -> Vec<Value> {
        self.tasks()
            .into_iter()
            .filter(|t| t["name"] == name)
            .collect()
    }

    fn task(&self, id: &str) -> Value {
        self.call("GET", &format!("/task/{id}"), None)
    }

    fn make(&self, name: &str, parent: Option<&str>) -> String {
        // an ordinary task: a List's custom type is capped on ClickUp's free plan
        let mut body = json!({ "name": name, "custom_item_id": 0 });
        if let Some(p) = parent {
            body["parent"] = json!(p);
        }
        let v = self.call("POST", &format!("/list/{}/task", self.list), Some(body));
        v["id"]
            .as_str()
            .expect("ClickUp said which task it made")
            .to_string()
    }

    fn status_of(&self, kind: &str) -> String {
        let v = self.call("GET", &format!("/list/{}", self.list), None);
        v["statuses"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["type"] == kind)
            .unwrap_or_else(|| panic!("the List has a status of type {kind}"))["status"]
            .as_str()
            .unwrap()
            .to_string()
    }

    fn set(&self, id: &str, body: Value) {
        self.call("PUT", &format!("/task/{id}"), Some(body));
    }

    fn delete(&self, id: &str) {
        self.call("DELETE", &format!("/task/{id}"), None);
    }

    /// Deletes every task whose name starts with `prefix`.
    fn sweep(&self, prefix: &str) {
        let mut ids: Vec<(bool, String)> = self
            .tasks()
            .into_iter()
            .filter(|t| t["name"].as_str().unwrap_or("").starts_with(prefix))
            .map(|t| {
                (
                    t["parent"].is_string(),
                    t["id"].as_str().unwrap().to_string(),
                )
            })
            .collect();
        // subtasks first, so none is left without its parent
        ids.sort_by_key(|(sub, _)| !*sub);
        for (_, id) in ids {
            self.delete(&id);
        }
    }
}

fn is_done(t: &Value) -> bool {
    matches!(t["status"]["type"].as_str(), Some("closed" | "done"))
}

/// The ClickUp provider with every List but the one under test left out,
/// and anything sent elsewhere refused.
struct Only {
    inner: ClickUp,
    list: String,
}

impl Only {
    fn check(&self, cal: &RemoteCalendar) {
        assert_eq!(cal.id, self.list, "something was sent to another List");
    }
}

impl Provider for Only {
    fn list_calendars(&mut self) -> Result<Vec<RemoteCalendar>, SyncError> {
        let all = self.inner.list_calendars()?;
        let mine: Vec<RemoteCalendar> = all.into_iter().filter(|c| c.id == self.list).collect();
        assert_eq!(mine.len(), 1, "the token reaches the List under test");
        Ok(mine)
    }
    fn pull(
        &mut self,
        cal: &RemoteCalendar,
        state: Option<&str>,
        now: NaiveDateTime,
    ) -> Result<Delta, SyncError> {
        self.check(cal);
        self.inner.pull(cal, state, now)
    }
    fn pull_tasks(
        &mut self,
        cal: &RemoteCalendar,
        state: Option<&str>,
        now: NaiveDateTime,
    ) -> Result<Delta, SyncError> {
        self.check(cal);
        self.inner.pull_tasks(cal, state, now)
    }
    fn home(&self) -> Option<String> {
        self.inner.home()
    }
    fn save_task_native(&mut self, cal: &RemoteCalendar, t: &Task) -> Option<PushResult> {
        self.check(cal);
        self.inner.save_task_native(cal, t)
    }
    fn delete(
        &mut self,
        cal: &RemoteCalendar,
        href: &str,
        etag: Option<&str>,
    ) -> Result<(), SyncError> {
        self.check(cal);
        self.inner.delete(cal, href, etag)
    }
}

/// The app's side, as in `tests/clickup.rs`, against the real ClickUp.
struct App {
    d: Data,
    shadow: Shadow,
    engine: SyncEngine,
    now: NaiveDateTime,
    list: u64,
    raw: Arc<Raw>,
    run: String,
}

impl App {
    fn new(test: &str) -> App {
        let Live { token, list } = live();
        let raw = Arc::new(Raw {
            token: token.clone(),
            list: list.clone(),
            last: Mutex::new(Instant::now()),
        });
        // what a stopped run left behind
        raw.sweep(PREFIX);
        let now = Local::now().naive_local();
        let mut d = Data::sample(now.date());
        d.accounts.clear();
        d.calendars
            .retain(|c| c.url.is_none() && c.account.is_none());
        let account = d.new_id();
        d.accounts.push(Account {
            id: account,
            server: API.into(),
            username: "ClickUp".into(),
            clickup: true,
            ..Default::default()
        });
        let (t, l) = (token, list);
        let engine = SyncEngine {
            connect: Some(Arc::new(move |_| {
                Ok(Box::new(Only {
                    inner: ClickUp::new(t.clone()),
                    list: l.clone(),
                }))
            })),
            ..Default::default()
        };
        let shadow = Shadow::of(&d);
        let mut app = App {
            d,
            shadow,
            engine,
            now,
            list: 0,
            raw,
            run: format!("{PREFIX} {test} {}", now.format("%H%M%S")),
        };
        app.sync();
        app.list = app
            .d
            .lists
            .iter()
            .find(|l| l.account == Some(account))
            .expect("the List was found")
            .id;
        assert!(
            app.tasks().iter().all(|t| !t.title.starts_with(PREFIX)),
            "nothing of an earlier run is left"
        );
        app
    }

    /// A task name of this run.
    fn name(&self, what: &str) -> String {
        format!("{} {what}", self.run)
    }

    /// Notes what changed here and syncs as the window does, at the clock's
    /// time; waits and tries again while ClickUp asks to slow down.
    fn sync(&mut self) {
        for _ in 0..6 {
            self.now = self.now.max(Local::now().naive_local());
            self.shadow.note(&mut self.d);
            self.engine.sync_now(&mut self.d, self.now);
            self.shadow = Shadow::of(&self.d);
            let errors: Vec<String> = self
                .d
                .lists
                .iter()
                .filter(|l| l.account.is_some())
                .filter_map(|l| l.error.clone())
                .chain(self.d.accounts.iter().filter_map(|a| a.error.clone()))
                .collect();
            if errors.is_empty() {
                return;
            }
            eprintln!("sync said {errors:?}; trying again in a minute");
            std::thread::sleep(std::time::Duration::from_secs(60));
        }
        panic!("the sync kept failing");
    }

    /// Syncs as a day later, when ClickUp's Lists are read whole again.
    fn sync_next_day(&mut self) {
        self.now += Duration::days(1) + Duration::minutes(1);
        self.sync()
    }

    fn run(&mut self, cmd: Command) -> Outcome {
        let out = self.d.run(cmd, self.now).expect("the command was taken");
        self.shadow.note(&mut self.d);
        out
    }

    fn add(&mut self, title: &str) -> u64 {
        let request = TaskRequest {
            title: title.into(),
            list: Some(self.list),
            ..Default::default()
        };
        match self.run(Command::CreateTask { request }) {
            Outcome::TaskAdded { task, .. } => task,
            other => panic!("{other:?}"),
        }
    }

    fn tasks(&self) -> Vec<&Task> {
        self.d
            .tasks
            .iter()
            .filter(|t| t.list == self.list)
            .collect()
    }

    fn named(&self, title: &str) -> Vec<&Task> {
        self.tasks()
            .into_iter()
            .filter(|t| t.title == title)
            .collect()
    }

    fn one(&self, title: &str) -> &Task {
        let found = self.named(title);
        assert_eq!(found.len(), 1, "{title} is here once");
        found[0]
    }

    /// Every task of this run is here once and in ClickUp once, the same
    /// task with the same name and the same done.
    fn in_step(&self) {
        let here: Vec<&Task> = self
            .tasks()
            .into_iter()
            .filter(|t| t.title.starts_with(&self.run))
            .collect();
        let mut ids: Vec<&str> = here
            .iter()
            .map(|t| t.href.as_deref().expect("every task was sent"))
            .collect();
        ids.sort();
        let n = ids.len();
        ids.dedup();
        assert_eq!(ids.len(), n, "a task is here twice");
        let there: Vec<Value> = self
            .raw
            .tasks()
            .into_iter()
            .filter(|t| t["name"].as_str().unwrap_or("").starts_with(&self.run))
            .collect();
        let mut there_ids: Vec<&str> = there.iter().map(|t| t["id"].as_str().unwrap()).collect();
        there_ids.sort();
        assert_eq!(ids, there_ids, "here and in ClickUp differ");
        for t in here {
            let s = there
                .iter()
                .find(|s| s["id"] == t.href.as_deref().unwrap())
                .unwrap();
            assert_eq!(s["name"], t.title.as_str());
            assert_eq!(is_done(s), t.done, "{} is done in one place only", t.title);
        }
    }
}

impl Drop for App {
    fn drop(&mut self) {
        self.raw.sweep(&self.run);
    }
}

#[test]
#[ignore = "talks to the real ClickUp"]
fn live_a_task_made_here_is_made_once() {
    let mut app = App::new("made once");
    let name = app.name("Write the brief");
    app.add(&name);
    app.sync();
    app.sync();
    app.sync();
    assert_eq!(app.raw.named(&name).len(), 1, "made once in ClickUp");
    app.one(&name);
    assert!(app.one(&name).sending.is_none(), "the send was finished");
    app.in_step();
}

#[test]
#[ignore = "talks to the real ClickUp"]
fn live_ticking_here_closes_in_clickup_and_unticking_opens() {
    let mut app = App::new("tick");
    let name = app.name("Send the invoice");
    let id = app.add(&name);
    app.sync();
    let href = app.one(&name).href.clone().unwrap();
    assert!(!is_done(&app.raw.task(&href)));
    app.run(Command::ToggleTask { id });
    app.sync();
    assert!(is_done(&app.raw.task(&href)), "closed in ClickUp");
    assert!(app.d.task(id).unwrap().done);
    app.run(Command::ToggleTask { id });
    app.sync();
    assert!(!is_done(&app.raw.task(&href)), "open again in ClickUp");
    assert!(!app.d.task(id).unwrap().done);
    app.sync();
    app.in_step();
}

#[test]
#[ignore = "talks to the real ClickUp"]
fn live_a_task_made_done_here_is_closed_in_clickup() {
    let mut app = App::new("made done");
    let name = app.name("Already handled");
    let id = app.add(&name);
    app.run(Command::ToggleTask { id });
    app.sync();
    let there = app.raw.named(&name);
    assert_eq!(there.len(), 1);
    assert!(is_done(&there[0]), "made closed");
    app.in_step();
}

#[test]
#[ignore = "talks to the real ClickUp"]
fn live_quick_ticks_between_syncs_end_as_the_last_one() {
    let mut app = App::new("quick ticks");
    let name = app.name("Flip flop");
    let id = app.add(&name);
    app.sync();
    for _ in 0..3 {
        app.run(Command::ToggleTask { id });
    }
    app.sync();
    let href = app.one(&name).href.clone().unwrap();
    assert!(is_done(&app.raw.task(&href)), "three ticks end done");
    for _ in 0..4 {
        app.run(Command::ToggleTask { id });
    }
    app.sync();
    assert!(
        is_done(&app.raw.task(&href)),
        "four more end where they began"
    );
    app.in_step();
}

#[test]
#[ignore = "talks to the real ClickUp"]
fn live_closing_and_reopening_in_clickup_shows_here() {
    let mut app = App::new("closed there");
    let name = app.name("Call the client");
    let href = app.raw.make(&name, None);
    app.sync();
    assert!(!app.one(&name).done);
    let closed = app.raw.status_of("closed");
    app.raw.set(&href, json!({ "status": closed }));
    app.sync();
    assert!(app.one(&name).done, "done here");
    let open = app.raw.status_of("open");
    app.raw.set(&href, json!({ "status": open }));
    app.sync();
    assert!(!app.one(&name).done, "open here again");
    // and read whole the next day, still one
    app.sync_next_day();
    app.one(&name);
    app.in_step();
}

#[test]
#[ignore = "talks to the real ClickUp"]
fn live_renames_on_either_side_meet_without_copies() {
    let mut app = App::new("renames");
    let first = app.name("Draft");
    let id = app.add(&first);
    app.sync();
    let href = app.one(&first).href.clone().unwrap();
    let second = app.name("Draft, renamed here");
    app.run(Command::RenameTask {
        id,
        title: second.clone(),
    });
    app.sync();
    assert_eq!(app.raw.task(&href)["name"], second.as_str());
    let third = app.name("Draft, renamed in ClickUp");
    app.raw.set(&href, json!({ "name": third }));
    app.sync();
    app.one(&third);
    assert!(app.named(&first).is_empty() && app.named(&second).is_empty());
    app.in_step();
}

#[test]
#[ignore = "talks to the real ClickUp"]
fn live_ticked_in_clickup_while_renamed_here_ends_alike_and_once() {
    let mut app = App::new("both sides");
    let name = app.name("Review the deck");
    let id = app.add(&name);
    app.sync();
    let href = app.one(&name).href.clone().unwrap();
    let closed = app.raw.status_of("closed");
    app.raw.set(&href, json!({ "status": closed }));
    app.run(Command::RenameTask {
        id,
        title: app.name("Review the deck again"),
    });
    app.sync();
    app.sync();
    assert_eq!(
        app.tasks()
            .iter()
            .filter(|t| t.title.starts_with(&app.run))
            .count(),
        1,
        "one task here"
    );
    app.in_step();
}

#[test]
#[ignore = "talks to the real ClickUp"]
fn live_a_lost_reply_does_not_make_the_task_twice() {
    let mut app = App::new("lost reply");
    let name = app.name("Book the venue");
    let id = app.add(&name);
    // the first send reached ClickUp and its reply never came back: the
    // task is there, and here it is marked as being sent, with no id
    let sent_at = app.now;
    app.raw.make(&name, None);
    app.d.tasks.iter_mut().find(|t| t.id == id).unwrap().sending = Some(sent_at);
    app.sync();
    app.sync();
    assert_eq!(app.raw.named(&name).len(), 1, "not made a second time");
    let t = app.one(&name);
    assert!(t.href.is_some() && t.sending.is_none());
    // and a later edit goes to that one task
    app.run(Command::ToggleTask { id });
    app.sync();
    let there = app.raw.named(&name);
    assert_eq!(there.len(), 1);
    assert!(is_done(&there[0]));
    app.in_step();
}

#[test]
#[ignore = "talks to the real ClickUp"]
fn live_a_task_of_the_same_name_is_not_taken_over() {
    let mut app = App::new("same name");
    let name = app.name("Groceries");
    app.raw.make(&name, None);
    app.sync();
    app.one(&name);
    app.add(&name);
    app.sync();
    app.sync();
    assert_eq!(app.raw.named(&name).len(), 2, "two in ClickUp");
    assert_eq!(app.named(&name).len(), 2, "two here");
    app.in_step();
}

#[test]
#[ignore = "talks to the real ClickUp"]
fn live_deleting_on_either_side_removes_from_both() {
    let mut app = App::new("deletes");
    let here = app.name("Delete here");
    let there = app.name("Delete in ClickUp");
    let a = app.add(&here);
    app.add(&there);
    app.sync();
    let href = app.one(&there).href.clone().unwrap();
    app.run(Command::DeleteTask { id: a });
    app.sync();
    assert!(app.raw.named(&here).is_empty(), "gone from ClickUp");
    app.raw.delete(&href);
    app.sync_next_day();
    assert!(app.named(&there).is_empty(), "gone from here");
    app.in_step();
}

#[test]
#[ignore = "talks to the real ClickUp"]
fn live_a_subtask_comes_in_once_and_ticks_through() {
    let mut app = App::new("subtask");
    let parent = app.name("Launch");
    let child = app.name("Launch: press release");
    let p = app.raw.make(&parent, None);
    let c = app.raw.make(&child, Some(&p));
    app.sync();
    app.one(&parent);
    let id = app.one(&child).id;
    app.run(Command::ToggleTask { id });
    app.sync();
    assert!(
        is_done(&app.raw.task(&c)),
        "the subtask is closed in ClickUp"
    );
    assert!(!is_done(&app.raw.task(&p)), "its parent is not");
    app.sync_next_day();
    app.one(&parent);
    app.one(&child);
    app.in_step();
}

#[test]
#[ignore = "talks to the real ClickUp"]
fn live_many_tasks_made_here_at_once_are_made_once_each() {
    let mut app = App::new("many here");
    let names: Vec<String> = (1..=15)
        .map(|i| app.name(&format!("Item {i:02}")))
        .collect();
    for n in &names {
        app.add(n);
    }
    app.sync();
    app.sync();
    let there = app.raw.tasks();
    for n in &names {
        assert_eq!(
            there.iter().filter(|t| t["name"] == n.as_str()).count(),
            1,
            "{n} is in ClickUp once"
        );
        app.one(n);
    }
    app.in_step();
}

#[test]
#[ignore = "talks to the real ClickUp"]
fn live_more_than_a_page_of_tasks_comes_in_once_each() {
    let mut app = App::new("pages");
    let names: Vec<String> = (1..=105)
        .map(|i| app.name(&format!("Row {i:03}")))
        .collect();
    for n in &names {
        app.raw.make(n, None);
    }
    app.sync();
    for n in &names {
        app.one(n);
    }
    app.sync_next_day();
    for n in &names {
        app.one(n);
    }
    app.in_step();
}

#[test]
#[ignore = "talks to the real ClickUp"]
fn live_the_token_reaches_the_list() {
    // reads only: run it first
    let Live { token, list } = live();
    let raw = Raw {
        token,
        list: list.clone(),
        last: Mutex::new(Instant::now()),
    };
    let l = raw.call("GET", &format!("/list/{list}"), None);
    assert_eq!(l["id"], list.as_str());
    let statuses: Vec<&str> = l["statuses"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["type"].as_str().unwrap_or(""))
        .collect();
    eprintln!(
        "List {:?}: {} tasks, status types {statuses:?}",
        l["name"],
        raw.tasks().len()
    );
}

#[test]
#[ignore = "talks to the real ClickUp"]
fn live_every_kind_of_status_in_clickup_reads_rightly_here() {
    let mut app = App::new("statuses");
    let name = app.name("Status walk");
    let href = app.raw.make(&name, None);
    app.sync();
    let v = app
        .raw
        .call("GET", &format!("/list/{}", app.raw.list), None);
    let statuses: Vec<(String, String)> = v["statuses"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| {
            (
                s["status"].as_str().unwrap().to_string(),
                s["type"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    for (status, kind) in &statuses {
        app.raw.set(&href, json!({ "status": status }));
        app.sync();
        let done = matches!(kind.as_str(), "closed" | "done");
        assert_eq!(app.one(&name).done, done, "status {status} ({kind})");
    }
    app.in_step();
}

/// Tasks in the List that are not this suite's: none is changed by a run.
#[test]
#[ignore = "talks to the real ClickUp"]
fn live_other_tasks_of_the_list_are_left_alone() {
    let Live { token, list } = live();
    let raw = Raw {
        token,
        list,
        last: Mutex::new(Instant::now()),
    };
    let before: Vec<(String, String)> = raw
        .tasks()
        .into_iter()
        .filter(|t| !t["name"].as_str().unwrap_or("").starts_with(PREFIX))
        .map(|t| {
            (
                t["id"].as_str().unwrap().into(),
                t["date_updated"].to_string(),
            )
        })
        .collect();
    {
        let mut app = App::new("others");
        let id = app.add(&app.name("Passing through"));
        app.sync();
        app.run(Command::ToggleTask { id });
        app.sync_next_day();
        app.sync();
    }
    let mut after: Vec<(String, String)> = raw
        .tasks()
        .into_iter()
        .filter(|t| !t["name"].as_str().unwrap_or("").starts_with(PREFIX))
        .map(|t| {
            (
                t["id"].as_str().unwrap().into(),
                t["date_updated"].to_string(),
            )
        })
        .collect();
    let mut before = before;
    before.sort();
    after.sort();
    assert_eq!(before, after, "the List's own tasks are as they were");
}
