//! ClickUp from end to end: the window's way of changing tasks (`Data::run`,
//! then `Shadow::note`), the sync engine, the ClickUp provider, and a
//! stand-in ClickUp server that keeps its tasks the way ClickUp does. Each
//! test syncs several times over and checks that nothing is lost, sent twice
//! or brought in twice, and that ticking a task off reaches ClickUp.

use chrono::{Duration, NaiveDate, NaiveDateTime, TimeZone};
use katlendar_core::api::{Command, Outcome, TaskRequest};
use katlendar_core::edits::Shadow;
use katlendar_core::model::*;
use katlendar_core::sync::{clickup::ClickUp, Delta, Report, SyncEngine, SyncError, Taken};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

const LIST: &str = "901";
/// A second list, there only in the tests that move a task to it.
const OTHER: &str = "902";
/// ClickUp's page size for a list's tasks.
const PAGE: usize = 100;

/// What the stand-in does wrong on purpose, once each.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Fault {
    /// makes the task, then answers 502 as if a gateway lost the reply
    LoseCreateReply,
    /// answers 502 to a read of the list's tasks
    FailListRead,
}

/// ClickUp as far as katlendar uses it: one team, one space, one list or two.
#[derive(Default)]
struct Fake {
    /// ClickUp's clock, Unix milliseconds; each change moves it on
    clock: i64,
    next_id: u64,
    tasks: BTreeMap<String, Value>,
    faults: Vec<Fault>,
    /// the space has the list `OTHER` too
    two_lists: bool,
    /// the list `LIST` was deleted, with the tasks still in it
    list_gone: bool,
    /// moving a task leaves its `date_updated` as it was
    quiet_moves: bool,
    /// "METHOD path" of each request, in order
    log: Vec<String>,
}

/// The list's statuses: one open, one custom, one in the Done group, and
/// the Closed one every list has.
fn statuses() -> Value {
    json!([
        {"status":"to do","type":"open","orderindex":0},
        {"status":"in progress","type":"custom","orderindex":1},
        {"status":"complete","type":"done","orderindex":2},
        {"status":"closed","type":"closed","orderindex":3}
    ])
}

fn status(name: &str) -> Value {
    statuses()
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["status"] == name)
        .cloned()
        .unwrap_or_else(|| panic!("no status {name}"))
}

fn query(url: &str) -> BTreeMap<String, String> {
    url.split_once('?')
        .map(|(_, q)| q)
        .unwrap_or("")
        .split('&')
        .filter_map(|kv| kv.split_once('='))
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

impl Fake {
    fn tick(&mut self) -> i64 {
        self.clock += 1000;
        self.clock
    }

    /// A task made in ClickUp itself, as a person there would.
    fn add(&mut self, name: &str, parent: Option<&str>) -> String {
        self.next_id += 1;
        let id = format!("86c{:05}", self.next_id);
        let now = self.tick();
        self.tasks.insert(
            id.clone(),
            json!({"id": id, "name": name, "markdown_description": "",
                "status": status("to do"), "date_created": now.to_string(),
                "date_updated": now.to_string(), "archived": false,
                "tags": [], "priority": null, "due_date": null, "time_estimate": null,
                "parent": parent, "list": {"id": LIST}}),
        );
        id
    }

    /// A change made in ClickUp itself.
    fn edit(&mut self, id: &str, f: impl FnOnce(&mut Value)) {
        let now = self.tick();
        let t = self.tasks.get_mut(id).expect("no such task");
        f(t);
        t["date_updated"] = json!(now.to_string());
    }

    /// A task moved to the other list in ClickUp itself.
    fn move_away(&mut self, id: &str) {
        let updated = self.tasks[id]["date_updated"].clone();
        self.edit(id, |t| t["list"]["id"] = json!(OTHER));
        if self.quiet_moves {
            self.tasks.get_mut(id).unwrap()["date_updated"] = updated;
        }
    }

    /// The first list deleted in ClickUp itself.
    fn delete_list(&mut self) {
        self.tasks.retain(|_, t| t["list"]["id"] != LIST);
        self.list_gone = true;
    }

    fn set_fields(t: &mut Value, body: &Value) {
        for (k, v) in body.as_object().unwrap() {
            match k.as_str() {
                "name" => t["name"] = v.clone(),
                "markdown_content" => t["markdown_description"] = v.clone(),
                "description" => t["markdown_description"] = json!(v.as_str().unwrap_or("").trim()),
                "priority" => {
                    t["priority"] = match v.as_i64() {
                        Some(p) => json!({"id": p.to_string()}),
                        None => Value::Null,
                    }
                }
                "due_date" => {
                    t["due_date"] = match v.as_i64() {
                        Some(ms) => json!(ms.to_string()),
                        None => Value::Null,
                    }
                }
                "due_date_time" => {}
                "time_estimate" => t["time_estimate"] = v.clone(),
                "status" => t["status"] = status(v.as_str().unwrap()),
                "tags" => {
                    t["tags"] = json!(v
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|n| json!({"name": n}))
                        .collect::<Vec<_>>())
                }
                other => panic!("ClickUp has no field {other}"),
            }
        }
    }

    fn fault(&mut self, f: Fault) -> bool {
        let i = self.faults.iter().position(|x| *x == f);
        i.map(|i| self.faults.remove(i)).is_some()
    }

    fn answer(&mut self, method: &str, url: &str, body: &str) -> (u16, Value) {
        let path = url.split('?').next().unwrap();
        let path = path.strip_prefix("/api/v2").unwrap_or(path);
        self.log.push(format!("{method} {path}"));
        let parts: Vec<&str> = path.trim_matches('/').split('/').collect();
        let gone = (404, json!({"err": "Task not found", "ECODE": "ITEM_013"}));
        match (method, parts.as_slice()) {
            ("GET", ["team"]) => (200, json!({"teams": [{"id": "1"}]})),
            ("GET", ["team", "1", "space"]) => {
                (200, json!({"spaces": [{"id": "7", "name": "Work"}]}))
            }
            ("GET", ["space", "7", "folder"]) => (200, json!({"folders": []})),
            ("GET", ["space", "7", "list"]) => {
                let mut lists = vec![];
                if !self.list_gone {
                    lists.push(json!({"id": LIST, "name": "Launch"}));
                }
                if self.two_lists {
                    lists.push(json!({"id": OTHER, "name": "Later"}));
                }
                (200, json!({ "lists": lists }))
            }
            ("GET", ["list", LIST]) => (200, json!({"id": LIST, "statuses": statuses()})),
            ("GET", ["list", list @ (LIST | OTHER), "task"]) => {
                if self.fault(Fault::FailListRead) {
                    return (502, json!({"err": "Bad gateway"}));
                }
                let q = query(url);
                let closed = q.get("include_closed").map(String::as_str) == Some("true");
                let subtasks = q.get("subtasks").map(String::as_str) == Some("true");
                let since: Option<i64> = q.get("date_updated_gt").map(|s| s.parse().unwrap());
                let made_since: Option<i64> = q.get("date_created_gt").map(|s| s.parse().unwrap());
                let page: usize = q.get("page").map_or(0, |p| p.parse().unwrap());
                let mut all: Vec<&Value> = self
                    .tasks
                    .values()
                    .filter(|t| t["list"]["id"] == *list)
                    .filter(|t| closed || t["status"]["type"] != "closed")
                    .filter(|t| subtasks || t["parent"].is_null())
                    .filter(|t| {
                        made_since.is_none_or(|s| {
                            t["date_created"].as_str().unwrap().parse::<i64>().unwrap() > s
                        })
                    })
                    .filter(|t| {
                        since.is_none_or(|s| {
                            t["date_updated"].as_str().unwrap().parse::<i64>().unwrap() > s
                        })
                    })
                    .collect();
                // newest change first, as order_by=updated asks
                all.sort_by_key(|t| {
                    std::cmp::Reverse(t["date_updated"].as_str().unwrap().parse::<i64>().unwrap())
                });
                let chunk: Vec<Value> = all
                    .iter()
                    .skip(page * PAGE)
                    .take(PAGE)
                    .map(|t| (*t).clone())
                    .collect();
                let last = (page + 1) * PAGE >= all.len();
                (200, json!({"tasks": chunk, "last_page": last}))
            }
            ("POST", ["list", LIST, "task"]) => {
                let body: Value = serde_json::from_str(body).unwrap();
                let id = self.add(body["name"].as_str().unwrap(), None);
                let t = self.tasks.get_mut(&id).unwrap();
                Fake::set_fields(t, &body);
                let made = t.clone();
                if self.fault(Fault::LoseCreateReply) {
                    return (502, json!({"err": "Bad gateway"}));
                }
                (200, made)
            }
            ("GET", ["task", id]) => match self.tasks.get(*id) {
                Some(t) => (200, t.clone()),
                None => gone,
            },
            ("PUT", ["task", id]) => {
                if !self.tasks.contains_key(*id) {
                    return gone;
                }
                let body: Value = serde_json::from_str(body).unwrap();
                self.edit(id, |t| Fake::set_fields(t, &body));
                (200, self.tasks[*id].clone())
            }
            ("POST", ["task", id, "tag", name]) => {
                if !self.tasks.contains_key(*id) {
                    return gone;
                }
                let name = name.to_string();
                self.edit(id, |t| {
                    t["tags"]
                        .as_array_mut()
                        .unwrap()
                        .push(json!({"name": name}))
                });
                (200, json!({}))
            }
            ("DELETE", ["task", id, "tag", name]) => {
                if !self.tasks.contains_key(*id) {
                    return gone;
                }
                let name = name.to_string();
                self.edit(id, |t| {
                    t["tags"]
                        .as_array_mut()
                        .unwrap()
                        .retain(|x| x["name"] != name.as_str())
                });
                (200, json!({}))
            }
            ("DELETE", ["task", id]) => match self.tasks.remove(*id) {
                Some(_) => (204, Value::Null),
                None => gone,
            },
            _ => panic!("ClickUp has no {method} {url}"),
        }
    }
}

/// The stand-in, served on a free local port; returns its base address.
fn serve(fake: Arc<Mutex<Fake>>) -> String {
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let port = server.server_addr().to_ip().unwrap().port();
    std::thread::spawn(move || {
        for mut req in server.incoming_requests() {
            assert_eq!(
                req.headers()
                    .iter()
                    .find(|h| h.field.equiv("Authorization"))
                    .map(|h| h.value.as_str().to_string())
                    .as_deref(),
                Some("pk_test_token"),
                "the personal token goes as it is"
            );
            let mut body = String::new();
            req.as_reader().read_to_string(&mut body).unwrap();
            let (code, reply) =
                fake.lock()
                    .unwrap()
                    .answer(req.method().as_str(), req.url(), &body);
            let text = if reply.is_null() {
                String::new()
            } else {
                reply.to_string()
            };
            let resp = tiny_http::Response::from_string(text)
                .with_status_code(code)
                .with_header(
                    tiny_http::Header::from_bytes("Content-Type", "application/json").unwrap(),
                );
            let _ = req.respond(resp);
        }
    });
    format!("http://127.0.0.1:{port}/api/v2")
}

/// The app's side: the data, the shadow that notes edits, the sync engine.
struct App {
    d: Data,
    shadow: Shadow,
    engine: SyncEngine,
    now: NaiveDateTime,
    list: u64,
}

impl App {
    fn new(fake: &Arc<Mutex<Fake>>) -> App {
        let base = serve(fake.clone());
        let now = NaiveDate::from_ymd_opt(2026, 11, 20)
            .unwrap()
            .and_hms_opt(9, 0, 0)
            .unwrap();
        // ClickUp's clock starts where this one is
        fake.lock().unwrap().clock = chrono::Local
            .from_local_datetime(&now)
            .earliest()
            .unwrap()
            .timestamp_millis();
        let mut d = Data::sample(now.date());
        d.accounts.clear();
        d.calendars
            .retain(|c| c.url.is_none() && c.account.is_none());
        let account = d.new_id();
        d.accounts.push(Account {
            id: account,
            server: base.clone(),
            username: "ClickUp".into(),
            clickup: true,
            ..Default::default()
        });
        let engine = SyncEngine {
            connect: Some(Arc::new(move |_| {
                Ok(Box::new(ClickUp::at(&base, "pk_test_token".into())))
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
        };
        app.sync();
        app.list = app
            .d
            .lists
            .iter()
            .find(|l| l.account == Some(account) && l.remote_id.as_deref() == Some(LIST))
            .expect("the ClickUp list was found")
            .id;
        app
    }

    /// Notes what changed here, syncs, and takes a new shadow, as the
    /// window does. Returns what the engine said.
    fn sync(&mut self) -> Vec<Taken> {
        self.shadow.note(&mut self.d);
        let taken = self.engine.sync_now(&mut self.d, self.now);
        self.shadow = Shadow::of(&self.d);
        taken
    }

    /// Syncs a day later, when ClickUp's lists are read whole again.
    fn sync_next_day(&mut self) -> Vec<Taken> {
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

    fn errors(&self) -> Option<String> {
        self.d
            .lists
            .iter()
            .find(|l| l.id == self.list)
            .and_then(|l| l.error.clone())
    }
}

fn on_server<'a>(fake: &'a Fake, name: &str) -> Vec<&'a Value> {
    fake.tasks.values().filter(|t| t["name"] == name).collect()
}

/// Every task here is one task on the server, and the other way round.
fn in_step(app: &App, fake: &Fake) {
    let here: Vec<&str> = app
        .tasks()
        .iter()
        .map(|t| t.href.as_deref().expect("every task was sent"))
        .collect();
    let mut sorted = here.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(sorted.len(), here.len(), "a task is here twice: {here:?}");
    let there: Vec<&str> = fake
        .tasks
        .values()
        .filter(|t| t["list"]["id"] == LIST)
        .map(|t| t["id"].as_str().unwrap())
        .collect();
    assert_eq!(sorted, there, "here and in ClickUp differ");
    for t in app.tasks() {
        let s = &fake.tasks[t.href.as_deref().unwrap()];
        assert_eq!(s["name"], t.title.as_str());
        let done = matches!(s["status"]["type"].as_str(), Some("closed" | "done"));
        assert_eq!(done, t.done, "{} is done in one place only", t.title);
    }
}

#[test]
fn a_task_made_here_is_made_once_and_stays_one() {
    let fake = Arc::new(Mutex::new(Fake::default()));
    let mut app = App::new(&fake);
    assert!(app.tasks().is_empty());
    let id = app.add("Write launch notes");
    app.sync();
    for _ in 0..3 {
        app.sync();
    }
    app.sync_next_day();
    app.sync();
    let f = fake.lock().unwrap();
    assert_eq!(on_server(&f, "Write launch notes").len(), 1);
    assert_eq!(app.named("Write launch notes").len(), 1);
    assert_eq!(
        app.named("Write launch notes")[0].id,
        id,
        "the same task, not a copy"
    );
    assert!(!app.d.task(id).unwrap().dirty);
    let creates = f.log.iter().filter(|l| *l == "POST /list/901/task").count();
    assert_eq!(creates, 1, "made once");
    in_step(&app, &f);
    assert_eq!(app.errors(), None);
}

#[test]
fn many_tasks_on_many_pages_come_in_once_each() {
    let fake = Arc::new(Mutex::new(Fake::default()));
    {
        let mut f = fake.lock().unwrap();
        for i in 0..250 {
            f.add(&format!("Task {i}"), None);
        }
    }
    let mut app = App::new(&fake);
    assert_eq!(app.tasks().len(), 250);
    app.sync();
    // changed in ClickUp between reads: comes in once, changed
    fake.lock()
        .unwrap()
        .edit("86c00007", |t| t["name"] = json!("Task 6, renamed"));
    app.sync();
    app.sync_next_day();
    assert_eq!(app.tasks().len(), 250);
    assert_eq!(app.named("Task 6, renamed").len(), 1);
    assert!(app.named("Task 6").is_empty());
    in_step(&app, &fake.lock().unwrap());
}

#[test]
fn a_subtask_comes_in_once_as_its_own_task() {
    let fake = Arc::new(Mutex::new(Fake::default()));
    {
        let mut f = fake.lock().unwrap();
        let parent = f.add("Launch", None);
        f.add("Book the room", Some(&parent));
    }
    let mut app = App::new(&fake);
    app.sync();
    app.sync_next_day();
    assert_eq!(app.named("Launch").len(), 1);
    assert_eq!(app.named("Book the room").len(), 1);
    in_step(&app, &fake.lock().unwrap());
}

/// Subtasks come in as tasks of their own and are shown under their parent;
/// nothing about that is sent, and one moved in ClickUp moves here.
#[test]
fn subtasks_are_shown_under_their_parent() {
    let fake = Arc::new(Mutex::new(Fake::default()));
    let (launch, room) = {
        let mut f = fake.lock().unwrap();
        let launch = f.add("Launch", None);
        let room = f.add("Book the room", Some(&launch));
        f.add("Ask for the key", Some(&room));
        f.add("Dinner", None);
        (launch, room)
    };
    let mut app = App::new(&fake);
    app.sync();
    let shown = |app: &App| {
        // whatever order they came in
        let mut ids: Vec<u64> = app.tasks().iter().map(|t| t.id).collect();
        ids.sort_by_key(|id| app.d.task(*id).unwrap().title.clone());
        app.d
            .nested(&ids)
            .into_iter()
            .map(|(id, depth)| (app.d.task(id).unwrap().title.clone(), depth))
            .collect::<Vec<_>>()
    };
    let tree = |t: &[(&str, usize)]| -> Vec<(String, usize)> {
        t.iter().map(|(n, d)| (n.to_string(), *d)).collect()
    };
    assert_eq!(
        shown(&app),
        tree(&[
            ("Dinner", 0),
            ("Launch", 0),
            ("Book the room", 1),
            ("Ask for the key", 2)
        ])
    );
    // changed here, both keep their parent there
    let id = app.named("Book the room")[0].id;
    app.d.task_mut(id).unwrap().title = "Book the hall".into();
    app.sync();
    assert_eq!(fake.lock().unwrap().tasks[&room]["parent"], json!(launch));
    // under another one in ClickUp: here too, and no copies
    let dinner = app.named("Dinner")[0].href.clone().unwrap();
    fake.lock()
        .unwrap()
        .edit(&room, |t| t["parent"] = json!(dinner));
    app.sync();
    app.sync_next_day();
    assert_eq!(
        shown(&app),
        tree(&[
            ("Dinner", 0),
            ("Book the hall", 1),
            ("Ask for the key", 2),
            ("Launch", 0)
        ])
    );
    in_step(&app, &fake.lock().unwrap());
}

#[test]
fn ticking_off_here_closes_the_task_in_clickup_and_unticking_opens_it() {
    let fake = Arc::new(Mutex::new(Fake::default()));
    let mut app = App::new(&fake);
    let id = app.add("Send invoices");
    app.sync();
    let href = app.d.task(id).unwrap().href.clone().unwrap();

    app.run(Command::ToggleTask { id });
    assert!(app.d.task(id).unwrap().done);
    app.sync();
    assert_eq!(
        fake.lock().unwrap().tasks[&href]["status"]["type"],
        "closed"
    );
    // a later read does not open it again
    app.sync();
    app.sync_next_day();
    assert!(
        app.d.task(id).unwrap().done,
        "still done after reading ClickUp"
    );
    in_step(&app, &fake.lock().unwrap());

    app.run(Command::ToggleTask { id });
    app.sync();
    let f = fake.lock().unwrap();
    assert_eq!(
        f.tasks[&href]["status"]["status"], "to do",
        "the list's open status"
    );
    assert!(!app.d.task(id).unwrap().done);
    in_step(&app, &f);
    assert_eq!(app.errors(), None);
}

#[test]
fn a_task_made_here_already_done_is_closed_in_clickup() {
    let fake = Arc::new(Mutex::new(Fake::default()));
    let mut app = App::new(&fake);
    let id = app.add("Already done");
    app.run(Command::ToggleTask { id });
    app.sync();
    app.sync();
    let f = fake.lock().unwrap();
    let there = on_server(&f, "Already done");
    assert_eq!(there.len(), 1);
    assert_eq!(there[0]["status"]["type"], "closed");
    in_step(&app, &f);
}

#[test]
fn a_task_closed_or_completed_in_clickup_is_done_here() {
    let fake = Arc::new(Mutex::new(Fake::default()));
    let (closed, complete, started) = {
        let mut f = fake.lock().unwrap();
        (
            f.add("Closed one", None),
            f.add("Completed one", None),
            f.add("Started one", None),
        )
    };
    let mut app = App::new(&fake);
    assert!(app.tasks().iter().all(|t| !t.done));
    {
        let mut f = fake.lock().unwrap();
        f.edit(&closed, |t| t["status"] = status("closed"));
        // the Done group of newer lists: complete, though not closed
        f.edit(&complete, |t| t["status"] = status("complete"));
        f.edit(&started, |t| t["status"] = status("in progress"));
    }
    app.sync();
    assert!(app.named("Closed one")[0].done);
    assert!(
        app.named("Completed one")[0].done,
        "a Done-group status is done"
    );
    assert!(
        !app.named("Started one")[0].done,
        "a custom status is still open"
    );
    app.sync_next_day();
    in_step(&app, &fake.lock().unwrap());

    // unticked here: opened again in ClickUp
    let id = app.named("Completed one")[0].id;
    app.run(Command::ToggleTask { id });
    app.sync();
    let f = fake.lock().unwrap();
    assert_eq!(f.tasks[&complete]["status"]["type"], "open");
    in_step(&app, &f);
}

#[test]
fn a_lost_reply_to_a_new_task_does_not_make_it_twice() {
    let fake = Arc::new(Mutex::new(Fake::default()));
    let mut app = App::new(&fake);
    fake.lock().unwrap().faults.push(Fault::LoseCreateReply);
    let id = app.add("Call the printer");
    app.sync();
    // ClickUp made it, but the reply was lost: the next syncs must find it
    // rather than make a second one
    app.sync();
    app.sync();
    app.sync_next_day();
    let f = fake.lock().unwrap();
    assert_eq!(
        on_server(&f, "Call the printer").len(),
        1,
        "made twice in ClickUp: {:?}",
        f.log
    );
    assert_eq!(app.named("Call the printer").len(), 1, "here twice");
    assert_eq!(app.named("Call the printer")[0].id, id);
    in_step(&app, &f);
}

#[test]
fn edits_on_both_sides_meet_without_copies_in_the_list() {
    let fake = Arc::new(Mutex::new(Fake::default()));
    let mut app = App::new(&fake);
    let a = app.add("Draft agenda");
    let b = app.add("Order badges");
    app.sync();
    // renamed here; in ClickUp the other one is tagged and given a due date
    app.run(Command::RenameTask {
        id: a,
        title: "Draft the agenda".into(),
    });
    let b_href = app.d.task(b).unwrap().href.clone().unwrap();
    fake.lock().unwrap().edit(&b_href, |t| {
        t["tags"] = json!([{"name": "print"}]);
        t["due_date"] = json!("1795500000000");
    });
    app.sync();
    app.sync();
    assert_eq!(app.d.task(a).unwrap().title, "Draft the agenda");
    assert_eq!(app.d.task(b).unwrap().tags, vec!["print".to_string()]);
    assert!(app.d.task(b).unwrap().due.is_some());
    in_step(&app, &fake.lock().unwrap());

    // the same task changed on both sides: ClickUp's copy wins in the list,
    // the edit made here is kept in the Inbox, and nothing is doubled
    app.run(Command::RenameTask {
        id: a,
        title: "Agenda, my way".into(),
    });
    let a_href = app.d.task(a).unwrap().href.clone().unwrap();
    fake.lock()
        .unwrap()
        .edit(&a_href, |t| t["name"] = json!("Agenda, their way"));
    app.sync();
    app.sync();
    assert_eq!(app.named("Agenda, their way").len(), 1);
    assert!(app.named("Agenda, my way").is_empty());
    assert_eq!(
        app.d
            .tasks
            .iter()
            .filter(|t| t.title == "Agenda, my way" && t.list == 0)
            .count(),
        1,
        "the edit made here is kept once, in the Inbox"
    );
    in_step(&app, &fake.lock().unwrap());
}

#[test]
fn a_task_deleted_on_either_side_goes_from_both() {
    let fake = Arc::new(Mutex::new(Fake::default()));
    let mut app = App::new(&fake);
    let a = app.add("Delete me here");
    app.add("Delete me there");
    app.sync();
    app.run(Command::DeleteTask { id: a });
    app.sync();
    assert!(on_server(&fake.lock().unwrap(), "Delete me here").is_empty());
    let there = app.named("Delete me there")[0].href.clone().unwrap();
    fake.lock().unwrap().tasks.remove(&there);
    // ClickUp tells nothing of deletes: the next whole read drops it
    app.sync_next_day();
    assert!(app.named("Delete me there").is_empty());
    assert!(app.d.outbox.is_empty());
    in_step(&app, &fake.lock().unwrap());
}

#[test]
fn a_lost_reply_and_a_failed_read_still_make_the_task_once() {
    let fake = Arc::new(Mutex::new(Fake::default()));
    let mut app = App::new(&fake);
    fake.lock()
        .unwrap()
        .faults
        .extend([Fault::LoseCreateReply, Fault::FailListRead]);
    let id = app.add("Renew the domain");
    app.sync();
    // edited here before the next sync: the edit reaches the task ClickUp made
    app.run(Command::RenameTask {
        id,
        title: "Renew the domain".into(),
    });
    app.run(Command::ToggleTask { id });
    app.sync();
    app.sync();
    app.sync_next_day();
    let f = fake.lock().unwrap();
    let there = on_server(&f, "Renew the domain");
    assert_eq!(there.len(), 1, "made twice in ClickUp: {:?}", f.log);
    assert_eq!(
        there[0]["status"]["type"], "closed",
        "the later edit was sent"
    );
    assert_eq!(app.named("Renew the domain").len(), 1);
    assert!(app.d.task(id).unwrap().sending.is_none());
    in_step(&app, &f);
}

#[test]
fn a_task_of_the_same_name_made_earlier_in_clickup_is_not_taken_over() {
    let fake = Arc::new(Mutex::new(Fake::default()));
    let mut app = App::new(&fake);
    // a task of the same name was there already, and is known here
    fake.lock().unwrap().add("Groceries", None);
    app.sync();
    assert_eq!(app.named("Groceries").len(), 1);
    // made here again on purpose: a second, separate task
    app.add("Groceries");
    app.sync();
    app.sync();
    let f = fake.lock().unwrap();
    assert_eq!(on_server(&f, "Groceries").len(), 2);
    assert_eq!(app.named("Groceries").len(), 2);
    in_step(&app, &f);
}

#[test]
fn an_account_whose_clickup_mark_was_dropped_is_clickup_again_on_load() {
    let mut d = Data::sample(NaiveDate::from_ymd_opt(2026, 11, 20).unwrap());
    d.accounts.clear();
    for (id, server) in [
        (1, katlendar_core::sync::clickup::API),
        (2, katlendar_core::sync::todoist::API),
        (3, "https://dav.example.org/"),
    ] {
        d.accounts.push(Account {
            id,
            server: server.into(),
            username: "someone".into(),
            clickup: id == 1,
            todoist: id == 2,
            ..Default::default()
        });
    }
    // a copy of the app from before ClickUp and Todoist saved the file
    // without their marks
    let mut file: Value = serde_json::to_value(&d).unwrap();
    for a in file["accounts"].as_array_mut().unwrap() {
        let a = a.as_object_mut().unwrap();
        a.remove("clickup");
        a.remove("todoist");
    }
    let back = Data::from_json(&file.to_string()).expect("the file reads");
    let a = |id: u64| back.accounts.iter().find(|a| a.id == id).unwrap();
    assert!(a(1).clickup && !a(1).todoist, "ClickUp again");
    assert!(a(2).todoist && !a(2).clickup, "Todoist again");
    assert!(!a(3).tasks_only(), "a CalDAV server stays one");
}

/// A task made in ClickUp, with a session yesterday and one tomorrow.
fn scheduled(two_lists: bool, quiet_moves: bool) -> (Arc<Mutex<Fake>>, App, String) {
    let fake = Arc::new(Mutex::new(Fake {
        two_lists,
        quiet_moves,
        ..Default::default()
    }));
    let id = fake.lock().unwrap().add("Write report", None);
    let mut app = App::new(&fake);
    let task = app.named("Write report")[0].id;
    for days in [-1, 1] {
        let start = app.now + Duration::days(days);
        app.run(Command::ScheduleTask { task, start });
    }
    app.sync();
    (fake, app, id)
}

/// The sessions of the task: when each starts, and its task's id.
fn sessions(app: &App) -> Vec<(NaiveDateTime, Option<u64>)> {
    let mut all: Vec<_> = app
        .d
        .events
        .iter()
        .filter(|e| e.title == "Write report")
        .map(|e| (e.start, e.task_id))
        .collect();
    all.sort();
    all
}

#[test]
fn a_task_deleted_or_archived_in_clickup_leaves_only_what_was_done() {
    for (two_lists, archived) in [(false, false), (true, false), (true, true)] {
        let (fake, mut app, id) = scheduled(two_lists, false);
        let done = app.now - Duration::days(1);
        // read whole on the day tomorrow's session is still ahead
        app.now += Duration::hours(1);
        if archived {
            fake.lock()
                .unwrap()
                .edit(&id, |t| t["archived"] = json!(true));
        } else {
            fake.lock().unwrap().tasks.remove(&id);
            for l in &mut app.d.lists {
                l.sync_state = None;
            }
        }
        app.sync();
        assert!(app.named("Write report").is_empty());
        app.sync();
        assert_eq!(sessions(&app), vec![(done, None)], "{two_lists} {archived}");
        assert!(app.d.dropped.is_empty());
    }
}

#[test]
fn a_task_moved_to_another_clickup_list_keeps_its_sessions() {
    for quiet_moves in [false, true] {
        let (fake, mut app, id) = scheduled(true, quiet_moves);
        fake.lock().unwrap().move_away(&id);
        // only the old list is due to be read whole
        let list = app.list;
        for l in app.d.lists.iter_mut().filter(|l| l.id == list) {
            l.sync_state = None;
        }
        app.sync();
        assert!(app.named("Write report").is_empty(), "gone from the old");
        app.sync();
        let moved: Vec<&Task> = app
            .d
            .tasks
            .iter()
            .filter(|t| t.title == "Write report")
            .collect();
        assert_eq!(moved.len(), 1, "and in the other one");
        let held = sessions(&app);
        assert_eq!(held.len(), 2, "quiet moves: {quiet_moves}");
        assert!(held.iter().all(|s| s.1 == Some(moved[0].id)));
        assert!(app.d.dropped.is_empty());
    }
}

#[test]
fn sessions_wait_while_one_of_the_lists_cannot_be_read() {
    let (fake, mut app, id) = scheduled(true, false);
    fake.lock().unwrap().tasks.remove(&id);
    let list = app.list;
    let other = app
        .d
        .lists
        .iter()
        .find(|l| l.remote_id.as_deref() == Some(OTHER))
        .unwrap()
        .id;
    let gone = Delta {
        full: true,
        ..Default::default()
    };
    let error = SyncError::Network("down".into());
    let take = |app: &mut App, list: u64, res: Result<Delta, SyncError>| {
        let report = Report::PulledTasks { list, res };
        app.engine.take(&mut app.d, report, app.now, 0.0);
    };
    take(&mut app, other, Err(error.clone()));
    take(&mut app, list, Ok(gone.clone()));
    assert_eq!(sessions(&app).len(), 2);
    take(&mut app, other, Ok(gone.clone()));
    assert_eq!(
        sessions(&app).len(),
        2,
        "the other list is read whole first"
    );
    take(&mut app, other, Ok(gone));
    assert_eq!(sessions(&app).len(), 1, "then the one ahead goes");
}

#[test]
fn a_list_deleted_in_clickup_leaves_only_what_was_done() {
    for two_lists in [false, true] {
        let (fake, mut app, _) = scheduled(two_lists, false);
        let done = app.now - Duration::days(1);
        fake.lock().unwrap().delete_list();
        app.sync();
        assert!(app.tasks().is_empty());
        if two_lists {
            assert_eq!(
                sessions(&app).len(),
                2,
                "the other list is read whole first"
            );
            app.sync();
        }
        assert_eq!(sessions(&app), vec![(done, None)], "two lists: {two_lists}");
        assert!(app.d.dropped.is_empty());
    }
}

#[test]
fn a_task_moved_out_of_a_clickup_list_before_it_was_deleted_keeps_its_sessions() {
    for quiet_moves in [false, true] {
        let (fake, mut app, id) = scheduled(true, quiet_moves);
        fake.lock().unwrap().move_away(&id);
        fake.lock().unwrap().delete_list();
        app.sync();
        app.sync();
        let moved: Vec<&Task> = app
            .d
            .tasks
            .iter()
            .filter(|t| t.title == "Write report")
            .collect();
        assert_eq!(moved.len(), 1);
        let held = sessions(&app);
        assert_eq!(held.len(), 2, "quiet moves: {quiet_moves}");
        assert!(held.iter().all(|s| s.1 == Some(moved[0].id)));
        assert!(app.d.dropped.is_empty());
    }
}

/// Every task under a name here: the name of its list ("" for the Inbox)
/// and its id.
fn everywhere(app: &App, title: &str) -> Vec<(String, u64)> {
    let list = |id: u64| app.d.lists.iter().find(|l| l.id == id);
    app.d
        .tasks
        .iter()
        .filter(|t| t.title == title)
        .map(|t| (list(t.list).map_or(String::new(), |l| l.name.clone()), t.id))
        .collect()
}

#[test]
fn unsent_work_of_a_list_deleted_in_clickup_is_kept_in_the_inbox() {
    for (two_lists, moved, quiet_moves) in [
        (false, false, false),
        (true, false, false),
        (true, true, false),
        (true, true, true),
    ] {
        let (fake, mut app, id) = scheduled(two_lists, quiet_moves);
        let edited = app.named("Write report")[0].id;
        app.run(Command::RenameTask {
            id: edited,
            title: "Edited here".into(),
        });
        let new = app.add("Never sent");
        if moved {
            fake.lock().unwrap().move_away(&id);
        }
        fake.lock().unwrap().delete_list();
        fake.lock().unwrap().log.clear();
        let told: Vec<String> = app.sync().iter().filter_map(|t| t.message()).collect();
        assert_eq!(
            told,
            ["A task list is no longer on the server. 2 tasks with unsent changes were kept in the Inbox."]
        );
        for _ in 0..3 {
            app.sync();
            assert_eq!(everywhere(&app, "Edited here"), [("".into(), edited)]);
            assert_eq!(everywhere(&app, "Never sent"), [("".into(), new)]);
            let there = everywhere(&app, "Write report");
            assert_eq!(there.len(), moved as usize, "the server's version");
            let holder = there.first().map_or(edited, |t| t.1);
            let held: Vec<_> = app.d.events.iter().filter_map(|e| e.task_id).collect();
            assert_eq!(held.iter().filter(|t| **t == holder).count(), 2);
            assert!(moved == held.iter().all(|t| *t != edited));
            assert!(app.d.dropped.is_empty());
        }
        for id in [edited, new] {
            let t = app.d.task(id).unwrap();
            assert!(t.href.is_none() && t.uid.is_none() && t.raw.is_none());
            assert!(!t.dirty && t.sending.is_none());
        }
        let f = fake.lock().unwrap();
        assert!(f.log.iter().all(|l| l.starts_with("GET ")), "nothing sent");
    }
}

/// A send whose reply was lost may have made the task there. When its list
/// goes, the task here is kept; when the list comes back, what is there
/// comes in once more, and only once.
#[test]
fn a_task_sent_without_a_reply_is_kept_once_when_its_list_goes_and_returns() {
    let fake = Arc::new(Mutex::new(Fake::default()));
    let mut app = App::new(&fake);
    let id = app.add("Call the bank");
    fake.lock().unwrap().faults = vec![Fault::LoseCreateReply, Fault::FailListRead];
    app.sync();
    assert!(app.d.task(id).unwrap().sending.is_some());
    // archived in ClickUp, with its task
    fake.lock().unwrap().list_gone = true;
    app.sync();
    app.sync();
    assert_eq!(everywhere(&app, "Call the bank"), [("".into(), id)]);
    assert!(app.d.task(id).unwrap().sending.is_none());
    fake.lock().unwrap().list_gone = false;
    for _ in 0..3 {
        app.sync();
        assert_eq!(everywhere(&app, "Call the bank").len(), 2);
    }
    let f = fake.lock().unwrap();
    assert_eq!(on_server(&f, "Call the bank").len(), 1);
}
