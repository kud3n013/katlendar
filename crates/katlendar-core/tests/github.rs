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
    /// the person's review is wanted
    asked: bool,
    /// it is the person's own
    own: bool,
    /// who else is asked for a review
    others: Vec<u64>,
    /// who sent a review, its state and when
    reviews: Vec<(u64, &'static str, String)>,
    /// who was asked for a review, and when
    asks: Vec<(u64, String)>,
}

impl Issue {
    fn wants_changes(&self) -> bool {
        let mut last = HashMap::new();
        for (who, state, _) in &self.reviews {
            if !["COMMENTED", "PENDING"].contains(state) {
                last.insert(who, *state);
            }
        }
        last.values().any(|s| *s == "CHANGES_REQUESTED")
    }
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
    /// what the search has not caught up with: pull requests it still
    /// names, and ones it does not name yet
    still: Vec<u64>,
    not_yet: Vec<u64>,
    /// the search ran out of time
    incomplete: bool,
    /// what the clock of the reviews says
    tick: u32,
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
            "user": {"id": if i.own { ME } else { 3 }},
        });
        if i.pull {
            v["pull_request"] = json!({
                "url": format!("{base}/repos/{}/pulls/{}", i.repo, i.number),
                "merged_at": null,
            });
        }
        v
    }

    fn clock(&mut self) -> String {
        self.tick += 1;
        let (h, m) = (self.tick / 60, self.tick % 60);
        format!("2026-12-21T{h:02}:{m:02}:00Z")
    }

    /// One page of `all`, with the address of the next one.
    fn page(&self, base: &str, url: &str, all: Vec<Value>) -> (Vec<Value>, Vec<(String, String)>) {
        let (path, query) = url.split_once('?').unwrap();
        let (of, rest): (Vec<&str>, Vec<&str>) =
            query.split('&').partition(|q| q.starts_with("page="));
        let page: usize = of.first().map_or(1, |p| p[5..].parse().unwrap());
        let n = self.per_page.max(1);
        let mut heads = vec![];
        if all.len() > page * n {
            let next = format!("{base}{path}?{}&page={}", rest.join("&"), page + 1);
            heads.push(("Link".into(), format!("<{next}>; rel=\"next\"")));
        }
        let part = all.into_iter().skip((page - 1) * n).take(n).collect();
        (part, heads)
    }

    /// What is under a pull request's address, if `path` is one.
    fn pull(&self, base: &str, url: &str) -> Option<Answer> {
        let path = url.split('?').next().unwrap();
        for i in self.issues.iter().filter(|i| i.pull) {
            if self.hidden.contains(&i.repo) {
                continue;
            }
            let pull = format!("/repos/{}/pulls/{}", i.repo, i.number);
            let person = |id: &u64| json!({"id": id, "login": "someone"});
            let list = if path == pull {
                let mut v = self.json(base, i);
                // a pull request has another number than its issue
                v["id"] = json!(5000 + i.id);
                v["url"] = json!(format!("{base}{pull}"));
                v.as_object_mut().unwrap().remove("pull_request");
                let mut who = i.others.clone();
                who.extend(i.asked.then_some(ME));
                v["requested_reviewers"] = who.iter().map(person).collect();
                v["requested_teams"] = json!([{"id": ME}]);
                return Some((200, v.to_string(), vec![]));
            } else if path == format!("{pull}/reviews") {
                let one = |(who, state, at): &(u64, &str, String)| {
                    let mut v = json!({"id": 1, "user": person(who), "state": state});
                    if *state != "PENDING" {
                        v["submitted_at"] = json!(at);
                    }
                    v
                };
                let mut all = vec![
                    json!({"id": 1, "user": null, "state": "COMMENTED", "submitted_at": "2026-12-01T00:00:00Z"}),
                ];
                all.extend(i.reviews.iter().map(one));
                all
            } else if path == format!("/repos/{}/issues/{}/events", i.repo, i.number) {
                let mut all = vec![
                    json!({"event": "labeled", "created_at": "2026-12-01T00:00:00Z"}),
                    json!({"event": "review_requested", "created_at": "2026-12-31T00:00:00Z", "requested_team": {"id": ME}}),
                ];
                all.extend(i.asks.iter().map(|(who, at)| json!({"event": "review_requested", "created_at": at, "requested_reviewer": person(who)})));
                all
            } else {
                continue;
            };
            let (part, heads) = self.page(base, url, list);
            return Some((200, Value::from(part).to_string(), heads));
        }
        None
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
            let all: Vec<Value> = self
                .issues
                .iter()
                .filter(|i| i.open && i.mine && !self.hidden.contains(&i.repo))
                .filter(|i| !self.skipped.contains(&i.id))
                .map(|i| self.json(base, i))
                .collect();
            let (part, mut heads) = self.page(base, url, all);
            if self.partial {
                heads.push((
                    "X-GitHub-SSO".into(),
                    "partial-results; organizations=1".into(),
                ));
            }
            return (200, Value::from(part).to_string(), heads);
        }
        if path == "/search/issues" {
            // an app that does not say which of the two it looks for is refused
            for q in ["is%3Apull-request", "state%3Aopen"] {
                assert!(query.contains(q), "{query}");
            }
            let to_review = query.contains("user-review-requested%3A%40me&");
            if !to_review {
                assert!(query.contains("+author%3A%40me+review%3Achanges_requested&"));
            }
            let all: Vec<Value> = (self.issues.iter())
                .filter(|i| i.pull && !self.hidden.contains(&i.repo))
                .filter(|i| {
                    let names = if to_review {
                        i.asked
                    } else {
                        // someone's last word, asked to look again or not
                        i.own && i.wants_changes()
                    };
                    to_review != i.own && self.still.contains(&i.id)
                        || i.open && names && !self.not_yet.contains(&i.id)
                })
                .map(|i| self.json(base, i))
                .collect();
            let count = all.len();
            let (part, heads) = self.page(base, url, all);
            let body =
                json!({"total_count": count, "incomplete_results": self.incomplete, "items": part});
            return (200, body.to_string(), heads);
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
        if let Some(answer) = self.pull(base, url) {
            return answer;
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

    /// Someone asks the person for a review.
    fn ask(&self, id: u64) {
        let at = self.at(id).clock();
        self.change(id, |i| {
            i.asked = true;
            i.asks.push((ME, at));
        });
    }

    /// The person sends one, which ends the request.
    fn review(&self, id: u64, state: &'static str) {
        let at = self.at(id).clock();
        self.change(id, |i| {
            i.asked = false;
            i.reviews.push((ME, state, at));
        });
    }

    /// A reviewer says something about the person's pull request.
    fn says(&self, id: u64, who: u64, state: &'static str) {
        let at = self.at(id).clock();
        self.change(id, |i| {
            i.others.retain(|o| *o != who);
            i.reviews.push((who, state, at));
        });
    }

    /// What is here from GitHub, in any list.
    fn all(&self) -> Vec<String> {
        let account = Some(self.d.accounts[0].id);
        let lists = self.d.lists.iter().filter(|l| l.account == account);
        let lists: Vec<u64> = lists.map(|l| l.id).collect();
        let mut t: Vec<String> = (self.d.tasks.iter())
            .filter(|t| lists.contains(&t.list))
            .map(|t| t.title.clone())
            .collect();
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
        asked: false,
        own: false,
        others: vec![4],
        reviews: vec![],
        asks: vec![],
    }
}

/// A pull request of someone else's, that waits for the person's review.
fn request(id: u64, title: &str) -> Issue {
    Issue {
        pull: true,
        mine: false,
        asked: true,
        asks: vec![(ME, "2026-12-20T00:00:00Z".into())],
        ..issue(id, title)
    }
}

/// A pull request of the person's own.
fn own(id: u64, title: &str) -> Issue {
    Issue {
        pull: true,
        mine: false,
        own: true,
        others: vec![],
        ..issue(id, title)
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

#[test]
fn a_request_for_a_review_comes_into_the_list_with_a_tag() {
    let mut a = App::new(vec![
        issue(1, "Crash"),
        Issue {
            labels: vec!["good first issue"],
            ..request(2, "Look at this")
        },
        Issue {
            mine: true,
            ..request(3, "Assigned as well")
        },
        Issue {
            asked: false,
            ..request(4, "For the team or someone else")
        },
    ]);
    for _ in 0..4 {
        a.sync();
        a.restart();
    }
    assert_eq!(a.all(), ["Assigned as well", "Crash", "Look at this"]);
    assert_eq!(a.d.lists.iter().filter(|l| l.account.is_some()).count(), 1);
    assert!(a.task("Assigned as well").tags.is_empty());
    let t = a.task("Look at this");
    assert_eq!(t.tags, ["review", "good-first-issue"]);
    assert_eq!(t.notes, "[o/r#2](https://github.com/o/r/pull/2)");
    let l = a.d.lists.iter().find(|l| l.id == t.list).unwrap();
    assert!(l.read_only && l.error.is_none());
    // it can't be deleted while it is wanted, nor leave its list
    let (id, list) = (t.id, t.list);
    let no = a.run(Command::DeleteTask { id });
    assert!(matches!(no, Err(Refusal::Locked { why }) if why.contains("GitHub")));
    let mut edit = a.d.task(id).unwrap().clone();
    edit.list = 0;
    a.run(Command::SaveTask { task: edit }).unwrap();
    assert_eq!(a.task("Look at this").list, list);
}

#[test]
fn a_review_sent_ends_the_task_and_a_new_request_opens_it_again() {
    for state in ["APPROVED", "CHANGES_REQUESTED", "COMMENTED", "DISMISSED"] {
        let mut a = App::new(vec![issue(1, "One"), request(2, "Two")]);
        let id = a.plan("Two");
        // one that is only begun changes nothing
        a.change(2, |i| i.reviews.push((ME, "PENDING", String::new())));
        a.sync();
        assert!(!a.task("Two").done);
        a.review(2, state);
        a.sync();
        a.planned("Two", id);
        assert!(a.task("Two").done, "{state}");
        // the search has not heard of it yet: it does not open again
        a.fake.lock().unwrap().still = vec![2];
        a.sync();
        a.restart();
        a.sync();
        assert!(a.task("Two").done);
        a.fake.lock().unwrap().still.clear();
        a.sync();
        a.ask(2);
        a.sync();
        a.planned("Two", id);
        assert!(!a.task("Two").done);
        // the second request is taken back: the first review is not its answer
        a.change(2, |i| i.asked = false);
        a.sync();
        assert_eq!(a.all(), ["One"]);
        assert_eq!(a.blocks(id), 0);
    }
}

#[test]
fn a_review_sent_and_wanted_again_between_two_syncs_stays_open() {
    let mut a = App::new(vec![request(2, "Two")]);
    let id = a.plan("Two");
    a.review(2, "COMMENTED");
    a.ask(2);
    a.sync();
    a.planned("Two", id);
    assert!(!a.task("Two").done);
}

#[test]
fn a_request_taken_back_leaves_and_a_closed_one_is_done() {
    let mut a = App::new((1..=3).map(|n| request(n, &format!("R{n}"))).collect());
    let (one, two) = (a.plan("R1"), a.plan("R2"));
    // someone else reviewed it, which is not the person's answer
    a.change(1, |i| {
        i.asked = false;
        i.reviews
            .push((3, "APPROVED", "2026-12-21T01:00:00Z".into()));
    });
    a.change(2, |i| i.open = false);
    a.sync();
    assert_eq!(a.all(), ["R2", "R3"]);
    assert_eq!(a.blocks(one), 0);
    a.planned("R2", two);
    assert!(a.task("R2").done && !a.task("R3").done);
    a.change(2, |i| i.open = true);
    a.sync();
    a.planned("R2", two);
    assert!(!a.task("R2").done, "reopened");
}

#[test]
fn what_the_search_leaves_out_or_has_too_much_of_changes_nothing() {
    let mut a = App::new(vec![request(1, "One"), request(2, "Two")]);
    let id = a.plan("One");
    {
        let mut f = a.fake.lock().unwrap();
        (f.not_yet, f.incomplete) = (vec![1, 2], true);
        // still named, although closed, taken back or given to someone
        f.issues.push(Issue {
            open: false,
            ..request(3, "Closed")
        });
        f.issues.push(Issue {
            asked: false,
            ..request(4, "Taken back")
        });
        f.still = vec![3, 4];
    }
    a.sync();
    a.sync();
    a.planned("One", id);
    assert_eq!(a.all(), ["One", "Two"]);
    assert!(!a.task("One").done && !a.task("Two").done);
}

#[test]
fn a_lost_or_odd_answer_about_reviews_changes_nothing() {
    for fault in [
        Fault::Status(500, &[]),
        Fault::Status(502, &[]),
        Fault::Status(422, &[]),
        Fault::Html,
        Fault::Odd,
    ] {
        for path in [
            "/search/issues",
            "/repos/o/r/issues/1",
            "/repos/o/r/pulls/1",
            "/repos/o/r/pulls/1/reviews",
            "/repos/o/r/issues/1/events",
            "/repos/o/r/pulls/3",
        ] {
            let mut a = App::new(vec![issue(9, "Mine"), request(1, "One"), request(2, "Two")]);
            let (one, two) = (a.plan("One"), a.plan("Two"));
            a.review(1, "APPROVED");
            a.fake.lock().unwrap().issues.push(request(3, "Three"));
            a.change(9, |i| i.open = false);
            a.fault(path, fault);
            a.sync();
            assert!(a.fake.lock().unwrap().faults.is_empty(), "{path} was asked");
            a.planned("One", one);
            a.planned("Two", two);
            assert!(!a.task("Two").done, "{path}");
            // what is here is looked at without the search
            assert_eq!(a.task("One").done, !path.contains("/1"), "{path}");
            assert!(a.d.accounts[0].error.is_some(), "{path} is told");
            // all but the issue itself is asked apart from what is assigned,
            // which went on and is not made to wait
            let apart = path != "/repos/o/r/issues/1";
            assert_eq!(a.task("Mine").done, apart, "{path}");
            assert_eq!(a.engine.backoff.is_empty(), apart, "{path}");
            a.sync();
            assert_eq!(a.all(), ["Mine", "One", "Three", "Two"], "{path}");
            assert!(a.task("One").done && !a.task("Two").done);
            assert!(a.d.accounts[0].error.is_none());
        }
    }
}

#[test]
fn a_review_that_is_assigned_too_is_one_task_whose_tag_comes_and_goes() {
    let mut a = App::new(vec![issue(1, "One"), request(2, "Two")]);
    let id = a.plan("Two");
    let mut edit = a.task("Two").clone();
    edit.tags.push("own".into());
    a.run(Command::SaveTask { task: edit }).unwrap();
    for _ in 0..2 {
        a.change(2, |i| i.mine = true);
        a.sync();
        a.planned("Two", id);
        assert_eq!(a.task("Two").tags, ["mine", "own"]);
        // no longer assigned, and the search is late
        a.change(2, |i| i.mine = false);
        a.fake.lock().unwrap().not_yet = vec![2];
        for _ in 0..2 {
            a.sync();
            a.planned("Two", id);
            assert_eq!(a.task("Two").tags, ["mine", "own", "review"]);
            a.fake.lock().unwrap().not_yet.clear();
        }
        a.restart();
    }
    assert_eq!(a.all(), ["One", "Two"]);
    // reviewed, so done; then assigned, so there is something to do again
    a.review(2, "APPROVED");
    a.sync();
    assert!(a.task("Two").done);
    a.change(2, |i| i.mine = true);
    a.sync();
    a.planned("Two", id);
    assert!(!a.task("Two").done);
    // the review was given, and nothing else is left
    a.change(2, |i| i.mine = false);
    a.sync();
    a.planned("Two", id);
    assert!(a.task("Two").done);
}

#[test]
fn the_searchs_own_limit_does_not_hold_up_what_is_assigned() {
    let mut a = App::new(vec![issue(1, "One"), request(2, "Two")]);
    let id = a.plan("Two");
    let spent = &[
        ("X-RateLimit-Remaining", "0"),
        ("X-RateLimit-Resource", "search"),
        ("Retry-After", "2"),
    ];
    a.fault("/search/issues", Fault::Status(403, spent));
    a.sync();
    a.planned("Two", id);
    assert!(a.engine.backoff.is_empty());
    let searches = |a: &App| {
        let f = a.fake.lock().unwrap();
        f.log.iter().filter(|l| l.starts_with("/search")).count()
    };
    let before = searches(&a);
    a.change(1, |i| i.open = false);
    a.fake.lock().unwrap().issues.push(issue(3, "Three"));
    a.sync();
    assert!(a.task("One").done);
    assert_eq!(a.all(), ["One", "Three", "Two"]);
    assert_eq!(searches(&a), before, "the search is left in peace");
    std::thread::sleep(std::time::Duration::from_millis(2100));
    a.sync();
    assert_eq!(searches(&a), before + 2, "reviews and own ones");
    assert!(a.d.accounts[0].error.is_none());
}

#[test]
fn a_list_of_reviews_from_a_test_build_joins_the_one_list() {
    let mut a = App::new(vec![
        issue(1, "One"),
        request(2, "Two"),
        request(3, "Three"),
    ]);
    let (one, two) = (a.plan("One"), a.plan("Two"));
    let three = a.plan("Three");
    let look = |a: &App| serde_json::to_value(a.d.lists.iter().find(|l| l.id == a.list)).unwrap();
    let was = look(&a);
    // as the test build kept them, without the tag
    let old = a.d.new_id();
    let mut list = a.d.lists.iter().find(|l| l.id == a.list).unwrap().clone();
    (list.id, list.name) = (old, "GitHub reviews".into());
    list.remote_id = Some("reviews".into());
    a.d.lists.push(list);
    for t in
        a.d.tasks
            .iter_mut()
            .filter(|t| [two, three].contains(&t.id))
    {
        t.list = old;
        t.tags.retain(|x| x != "review");
        t.raw = t.raw.as_ref().map(|r| r.replace("\"review\"", ""));
    }
    // and one is here twice, after an undo
    let mut twin = a.task("Three").clone();
    (twin.id, twin.list, twin.due) = (a.d.new_id(), a.list, None);
    a.d.tasks.push(twin);
    a.restart();
    // also when the search has nothing to say at that moment
    a.fault("/search/issues", Fault::Status(500, &[]));
    for _ in 0..3 {
        a.sync();
        a.restart();
        assert_eq!(a.titles(), ["One", "Three", "Two"]);
        a.planned("One", one);
        a.planned("Two", two);
        a.planned("Three", three);
        assert_eq!(a.task("Two").tags, ["mine", "review"]);
        assert!(a.d.lists.iter().all(|l| l.id != old));
        assert_eq!(look(&a), was);
    }
}

#[test]
fn many_requests_and_long_histories_are_read_whole() {
    let mut a = App::new((1..=23).map(|n| request(n, &format!("R{n:02}"))).collect());
    a.fake.lock().unwrap().per_page = 5;
    // the person's review, and the request it answers, are on later pages
    a.change(7, |i| {
        for n in 0..12 {
            i.reviews
                .push((3, "COMMENTED", format!("2026-12-20T01:{n:02}:00Z")));
            i.asks.push((3, format!("2026-12-20T01:{n:02}:00Z")));
        }
    });
    a.ask(7);
    a.review(7, "APPROVED");
    a.sync();
    assert_eq!(a.all().len(), 23);
    assert!(a.task("R07").done);
    assert_eq!(
        a.d.tasks
            .iter()
            .filter(|t| t.done && t.title.starts_with('R') && t.uid.is_some())
            .count(),
        1
    );
    a.ask(7);
    a.change(7, |i| i.asked = false);
    a.change(8, |i| i.asked = false);
    a.sync();
    assert_eq!(a.all().len(), 22, "8 was taken back, 7 is over for good");
}

#[test]
fn reviews_outlive_an_app_that_sees_nothing_and_single_sign_on() {
    let mut a = App::new(vec![request(2, "Two")]);
    let id = a.plan("Two");
    a.fake.lock().unwrap().partial = true;
    a.fake.lock().unwrap().hidden = vec!["o/r".into()];
    a.sync();
    a.planned("Two", id);
    a.fake.lock().unwrap().partial = false;
    let base = a.d.accounts[0].server.clone();
    a.engine.connect = Some(Arc::new(move |_| {
        Ok(Box::new(GitHub::at(&base, "test_token").signed_in()))
    }));
    a.sync();
    a.planned("Two", id);
    let said = a.d.accounts[0].error.clone().unwrap();
    assert!(said.contains("can’t see any repository"), "{said}");
    // installed elsewhere, so this one was taken from it
    a.fake.lock().unwrap().installs = vec![false];
    a.sync();
    assert!(a.all().is_empty());
}

#[test]
fn a_renamed_repository_keeps_a_review_too() {
    let mut a = App::new(vec![request(2, "Two")]);
    let id = a.plan("Two");
    a.change(2, |i| i.repo = "o/new-name".into());
    a.fake.lock().unwrap().moved.insert(
        "/repos/o/r/issues/2".into(),
        "/repos/o/new-name/issues/2".into(),
    );
    a.review(2, "APPROVED");
    a.sync();
    a.planned("Two", id);
    assert!(a.task("Two").done);
    assert!(a.task("Two").notes.starts_with("[o/new-name#2]"));
}

#[test]
fn ones_own_pull_request_comes_in_when_changes_are_wanted() {
    let mut a = App::new(vec![issue(1, "One"), own(2, "Mine"), own(3, "Other")]);
    a.says(3, 5, "COMMENTED");
    a.says(3, 6, "APPROVED");
    a.sync();
    assert_eq!(a.all(), ["One"], "nothing to change");
    a.says(2, 5, "CHANGES_REQUESTED");
    a.sync();
    assert!(a.task("Mine").tags.is_empty());
    assert_eq!(
        a.task("Mine").notes,
        "[o/r#2](https://github.com/o/r/pull/2)"
    );
    let id = a.plan("Mine");
    // someone else approves, and the reviewer adds a comment
    a.says(2, 6, "APPROVED");
    a.says(2, 5, "COMMENTED");
    a.sync();
    a.planned("Mine", id);
    assert!(!a.task("Mine").done);
    let no = a.run(Command::DeleteTask { id });
    assert!(matches!(no, Err(Refusal::Locked { .. })));
    for _ in 0..2 {
        // asked to look again: done, although the search goes on naming it
        a.change(2, |i| i.others = vec![5]);
        for _ in 0..3 {
            a.sync();
            a.restart();
            a.planned("Mine", id);
            assert!(a.task("Mine").done);
        }
        // not good enough yet: the same task again
        a.says(2, 5, "CHANGES_REQUESTED");
        a.sync();
        a.planned("Mine", id);
        assert!(!a.task("Mine").done);
    }
    assert_eq!(a.all(), ["Mine", "One"]);
}

#[test]
fn a_new_review_that_only_comments_makes_it_the_authors_turn_again() {
    let mut a = App::new(vec![own(2, "Mine")]);
    a.says(2, 5, "CHANGES_REQUESTED");
    a.sync();
    let id = a.plan("Mine");
    for _ in 0..2 {
        a.change(2, |i| i.others = vec![5]);
        a.sync();
        a.planned("Mine", id);
        assert!(a.task("Mine").done);
        // it answers the request, but takes nothing back
        a.says(2, 5, "COMMENTED");
        for _ in 0..2 {
            a.sync();
            a.restart();
            a.planned("Mine", id);
            assert!(!a.task("Mine").done);
        }
    }
    a.says(2, 5, "APPROVED");
    a.sync();
    a.planned("Mine", id);
    assert!(a.task("Mine").done);
}

#[test]
fn changes_that_are_dealt_with_in_any_way_end_the_task() {
    type Change = fn(&mut Issue);
    let ways: [(&str, Change); 5] = [
        ("merged or closed", |i| i.open = false),
        ("asked again", |i| i.others = vec![5]),
        ("approved without being asked", |i| {
            i.reviews
                .push((5, "APPROVED", "2026-12-22T00:00:00Z".into()))
        }),
        ("dismissed", |i| i.reviews[0].1 = "DISMISSED"),
        ("asked again and closed", |i| {
            (i.open, i.others) = (false, vec![5])
        }),
    ];
    for (way, how) in ways {
        let mut a = App::new(vec![own(2, "Mine")]);
        a.says(2, 5, "CHANGES_REQUESTED");
        a.sync();
        let id = a.plan("Mine");
        a.change(2, how);
        a.sync();
        a.sync();
        a.planned("Mine", id);
        assert!(a.task("Mine").done, "{way}");
    }
}

#[test]
fn each_of_two_reviewers_has_to_be_asked_again() {
    let mut a = App::new(vec![own(2, "Mine")]);
    a.says(2, 5, "CHANGES_REQUESTED");
    a.says(2, 6, "CHANGES_REQUESTED");
    a.sync();
    a.change(2, |i| i.others = vec![5]);
    a.sync();
    assert!(!a.task("Mine").done);
    a.change(2, |i| i.others = vec![5, 6]);
    a.sync();
    assert!(a.task("Mine").done);
}

#[test]
fn ones_own_pull_request_that_is_assigned_too_is_one_task() {
    let mut a = App::new(vec![
        Issue {
            mine: true,
            ..own(2, "Mine")
        },
        Issue {
            mine: true,
            ..own(3, "Never reviewed")
        },
    ]);
    let id = a.plan("Mine");
    a.says(2, 5, "CHANGES_REQUESTED");
    a.sync();
    assert_eq!(a.all(), ["Mine", "Never reviewed"]);
    // assigned, it is open until it is merged or closed
    a.change(2, |i| i.others = vec![5]);
    a.sync();
    a.planned("Mine", id);
    assert!(!a.task("Mine").done);
    a.says(2, 5, "CHANGES_REQUESTED");
    a.change(2, |i| i.mine = false);
    a.change(3, |i| i.mine = false);
    a.sync();
    a.planned("Mine", id);
    assert!(!a.task("Mine").done, "still to change");
    assert_eq!(a.all(), ["Mine"]);
    a.change(2, |i| i.others = vec![5]);
    a.sync();
    assert!(a.task("Mine").done);
    // assigned again, there is something to do again
    a.change(2, |i| i.mine = true);
    a.sync();
    a.planned("Mine", id);
    assert!(!a.task("Mine").done);
}

#[test]
fn a_late_search_or_a_lost_answer_leaves_ones_own_pull_requests_alone() {
    let start = || {
        let mut a = App::new(vec![issue(1, "One"), own(2, "Mine"), own(3, "New")]);
        a.says(2, 5, "CHANGES_REQUESTED");
        a.sync();
        let id = a.plan("Mine");
        a.says(3, 5, "CHANGES_REQUESTED");
        (a, id)
    };
    let (mut a, id) = start();
    a.fake.lock().unwrap().not_yet = vec![2, 3];
    a.sync();
    a.planned("Mine", id);
    assert!(!a.task("Mine").done);
    assert_eq!(a.all(), ["Mine", "One"]);
    for fault in [
        Fault::Status(500, &[]),
        Fault::Status(422, &[]),
        Fault::Html,
        Fault::Odd,
    ] {
        for path in [
            "/search/issues",
            "/repos/o/r/pulls/3",
            "/repos/o/r/pulls/3/reviews",
        ] {
            let (mut a, id) = start();
            a.change(1, |i| i.open = false);
            a.change(2, |i| i.others = vec![5]);
            if path == "/search/issues" {
                // the search for reviews, which comes first or second
                a.fault(path, fault);
            }
            a.fault(path, fault);
            a.sync();
            assert!(a.fake.lock().unwrap().faults.is_empty(), "{path}");
            // the list went on without the search, and the account says so
            a.planned("Mine", id);
            assert!(a.task("One").done && a.task("Mine").done, "{path}");
            assert_eq!(a.all(), ["Mine", "One"]);
            assert!(a.d.accounts[0].error.is_some());
            assert!(a.engine.backoff.is_empty());
            a.sync();
            assert_eq!(a.all(), ["Mine", "New", "One"], "{path}");
            assert!(a.d.accounts[0].error.is_none());
        }
        for path in [
            "/repos/o/r/issues/2",
            "/repos/o/r/pulls/2",
            "/repos/o/r/pulls/2/reviews",
        ] {
            let (mut a, id) = start();
            a.change(2, |i| i.others = vec![5]);
            a.fault(path, fault);
            a.sync();
            a.planned("Mine", id);
            assert!(!a.task("Mine").done, "{path}");
            a.sync();
            a.planned("Mine", id);
            assert!(a.task("Mine").done, "{path}");
        }
    }
    // one that GitHub won't show for a moment stays as well
    let (mut a, id) = start();
    a.fault("/repos/o/r/pulls/2", Fault::Status(403, &[]));
    a.sync();
    a.planned("Mine", id);
    assert!(!a.task("Mine").done);
}

#[test]
fn a_sync_searches_twice_and_no_more() {
    let mut a = App::new(vec![issue(1, "One"), own(2, "Mine"), request(3, "Theirs")]);
    a.says(2, 5, "CHANGES_REQUESTED");
    a.sync();
    a.fake.lock().unwrap().log.clear();
    a.sync();
    let f = a.fake.lock().unwrap();
    let to = |p: &str| f.log.iter().filter(|l| l.starts_with(p)).count();
    assert_eq!((to("/search"), to("/issues?")), (2, 1));
    // the issue, the pull request and its reviews, for the one to change
    assert_eq!(to("/repos/"), 3);
}
