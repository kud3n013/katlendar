//! A task list that disappears from a CalDAV server, from end to end: the
//! window's way of noting changes, the sync engine, the CalDAV client and a
//! stand-in server. What becomes of the blocks of its tasks.

use chrono::{Duration, NaiveDate, NaiveDateTime};
use katlendar_core::edits::Shadow;
use katlendar_core::model::*;
use katlendar_core::sync::{caldav::CalDav, SyncEngine};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

const NS: &str = r#"xmlns:d="DAV:" xmlns:cal="urn:ietf:params:xml:ns:caldav""#;

/// A CalDAV server as far as these tests need it: it has no change tags, so
/// each sync reads everything.
#[derive(Default)]
struct Dav {
    /// address, and whether it holds tasks rather than events
    collections: Vec<(&'static str, bool)>,
    /// what each address holds, as iCalendar text
    objects: BTreeMap<String, String>,
    /// the collection that answers every read with an error
    broken: Option<&'static str>,
}

impl Dav {
    fn put_task(&mut self, list: &str, uid: &str) {
        self.objects.insert(
            format!("{list}{uid}.ics"),
            format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:x\r\nBEGIN:VTODO\r\nUID:{uid}\r\nDTSTAMP:20261101T000000Z\r\nSUMMARY:{uid}\r\nEND:VTODO\r\nEND:VCALENDAR\r\n"),
        );
    }

    /// A task moved to another list in another app.
    fn move_task(&mut self, uid: &str, from: &str, to: &str) {
        let task = self.objects.remove(&format!("{from}{uid}.ics")).unwrap();
        self.objects.insert(format!("{to}{uid}.ics"), task);
    }

    /// A collection deleted with all it holds.
    fn delete_collection(&mut self, address: &str) {
        self.collections.retain(|c| c.0 != address);
        self.objects.retain(|a, _| !a.starts_with(address));
    }

    /// How many events the server has under a name.
    fn events(&self, title: &str) -> usize {
        let name = format!("SUMMARY:{title}\r\n");
        self.objects
            .values()
            .filter(|o| o.contains("BEGIN:VEVENT") && o.contains(&name))
            .count()
    }

    fn answer(&mut self, method: &str, url: &str, body: &str) -> (u16, String) {
        let found = |address: &str, prop: String| {
            format!("<d:response><d:href>{address}</d:href><d:propstat><d:prop>{prop}</d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>")
        };
        let all = |parts: Vec<String>| {
            let parts = parts.concat();
            (
                207,
                format!("<?xml version=\"1.0\"?><d:multistatus {NS}>{parts}</d:multistatus>"),
            )
        };
        if self.broken == Some(url) {
            return (500, String::new());
        }
        match method {
            "PROPFIND" if url == "/dav/" => all(self
                .collections
                .iter()
                .map(|(address, tasks)| {
                    let kind = if *tasks { "VTODO" } else { "VEVENT" };
                    found(address, format!("<d:resourcetype><d:collection/><cal:calendar/></d:resourcetype><d:displayname>{address}</d:displayname><cal:supported-calendar-component-set><cal:comp name=\"{kind}\"/></cal:supported-calendar-component-set>"))
                })
                .collect()),
            "PROPFIND" => all(vec![found(url, String::new())]),
            "REPORT" => {
                let kind = if body.contains("VTODO") { "BEGIN:VTODO" } else { "BEGIN:VEVENT" };
                all(self
                    .objects
                    .iter()
                    .filter(|(a, o)| a.starts_with(url) && o.contains(kind))
                    .map(|(a, o)| found(a, format!("<d:getetag>\"1\"</d:getetag><cal:calendar-data>{o}</cal:calendar-data>")))
                    .collect())
            }
            "PUT" => {
                self.objects.insert(url.into(), body.into());
                (201, String::new())
            }
            "DELETE" => match self.objects.remove(url) {
                Some(_) => (204, String::new()),
                None => (404, String::new()),
            },
            _ => (405, String::new()),
        }
    }
}

/// The stand-in, served on a free local port; returns its base address.
fn serve(dav: Arc<Mutex<Dav>>) -> String {
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let port = server.server_addr().to_ip().unwrap().port();
    std::thread::spawn(move || {
        for mut req in server.incoming_requests() {
            let mut body = String::new();
            req.as_reader().read_to_string(&mut body).unwrap();
            let (code, text) = dav
                .lock()
                .unwrap()
                .answer(req.method().as_str(), req.url(), &body);
            let etag = tiny_http::Header::from_bytes("ETag", "\"1\"").unwrap();
            let _ = req.respond(
                tiny_http::Response::from_string(text)
                    .with_status_code(code)
                    .with_header(etag),
            );
        }
    });
    format!("http://127.0.0.1:{port}/dav/")
}

const WORK: &str = "/dav/work/";
const TODO: &str = "/dav/todo/";
const LATER: &str = "/dav/later/";

struct App {
    dav: Arc<Mutex<Dav>>,
    d: Data,
    shadow: Shadow,
    engine: SyncEngine,
    now: NaiveDateTime,
    account: u64,
}

impl App {
    /// Signed in to a server with a calendar and these lists. Each task in
    /// `TODO`, the list that will disappear, has a block yesterday and one
    /// tomorrow here, and one the day after in the synced calendar.
    fn new(lists: &[&'static str], tasks: &[&str]) -> App {
        let mut dav = Dav {
            collections: vec![(WORK, false)],
            ..Default::default()
        };
        dav.collections.extend(lists.iter().map(|l| (*l, true)));
        for uid in tasks {
            dav.put_task(TODO, uid);
        }
        let dav = Arc::new(Mutex::new(dav));
        let base = serve(dav.clone());
        let now = NaiveDate::from_ymd_opt(2026, 11, 20)
            .unwrap()
            .and_hms_opt(9, 0, 0)
            .unwrap();
        let mut d = Data::sample(now.date());
        d.accounts.clear();
        d.events.clear();
        d.tasks.clear();
        d.calendars
            .retain(|c| c.url.is_none() && c.account.is_none());
        let account = d.new_id();
        d.accounts.push(Account {
            id: account,
            server: base.clone(),
            username: "u".into(),
            ..Default::default()
        });
        let engine = SyncEngine {
            connect: Some(Arc::new(move |_| {
                Ok(Box::new(CalDav::new(&base, "u", "p", Some(base.clone()))))
            })),
            ..Default::default()
        };
        let mut app = App {
            dav,
            shadow: Shadow::of(&d),
            d,
            engine,
            now,
            account,
        };
        app.sync();
        for uid in tasks {
            let task = app.task(uid).expect("the task came in").id;
            app.schedule(task);
        }
        app.sync();
        for uid in tasks {
            assert_eq!(app.dav.lock().unwrap().events(uid), 1, "on the server");
        }
        app
    }

    fn schedule(&mut self, task: u64) {
        let title = self.d.task(task).unwrap().title.clone();
        let own = self.d.first_own_calendar();
        let work = self.d.calendars.iter().find(|c| c.account.is_some());
        let work = work.unwrap().id;
        for (days, calendar) in [(-1, own), (1, own), (2, work)] {
            let start = self.now + Duration::days(days);
            let id = self.d.new_id();
            self.d.events.push(Event {
                id,
                calendar,
                task_id: Some(task),
                title: title.clone(),
                start,
                end: start + Duration::hours(1),
                ..Default::default()
            });
        }
    }

    /// Notes what changed here, syncs, and takes a new shadow, as the
    /// window does.
    fn sync(&mut self) {
        self.shadow.note(&mut self.d);
        self.engine.sync_now(&mut self.d, self.now);
        self.shadow = Shadow::of(&self.d);
    }

    fn task(&self, title: &str) -> Option<&Task> {
        self.d.tasks.iter().find(|t| t.title == title)
    }

    /// The blocks under a name: days from today, and the task of each.
    fn blocks(&self, title: &str) -> Vec<(i64, Option<u64>)> {
        let mut all: Vec<_> = self
            .d
            .events
            .iter()
            .filter(|e| e.title == title)
            .map(|e| ((e.start - self.now).num_days(), e.task_id))
            .collect();
        all.sort();
        all
    }

    /// Only yesterday's block is left, as an ordinary event, and the
    /// server's one is gone for good.
    fn let_go_of(&mut self, title: &str) {
        assert_eq!(self.blocks(title), [(-1, None)], "{title}");
        self.sync();
        assert_eq!(self.dav.lock().unwrap().events(title), 0, "{title}");
        self.sync();
        assert_eq!(self.blocks(title), [(-1, None)], "{title} stays that way");
        assert!(self.d.dropped.is_empty() && self.d.outbox.is_empty());
    }
}

#[test]
fn a_deleted_list_frees_the_time_ahead_and_a_moved_task_keeps_its_blocks() {
    let mut app = App::new(&[TODO, LATER], &["Report", "Taxes"]);
    {
        let mut dav = app.dav.lock().unwrap();
        dav.move_task("Taxes", TODO, LATER);
        dav.delete_collection(TODO);
    }
    app.sync();
    assert!(app.task("Report").is_none());
    let moved = app.task("Taxes").expect("in the other list").id;
    let held = [(-1, Some(moved)), (1, Some(moved)), (2, Some(moved))];
    assert_eq!(app.blocks("Taxes"), held);
    app.let_go_of("Report");
    assert_eq!(app.blocks("Taxes"), held);
    assert_eq!(app.dav.lock().unwrap().events("Taxes"), 1);
}

#[test]
fn the_only_list_of_an_account_deleted_leaves_no_block_waiting() {
    let mut app = App::new(&[TODO], &["Report"]);
    app.dav.lock().unwrap().delete_collection(TODO);
    app.sync();
    assert!(app.d.lists.iter().all(|l| l.account.is_none()));
    app.let_go_of("Report");
}

#[test]
fn a_task_moved_to_a_list_made_when_the_only_one_was_deleted_keeps_its_blocks() {
    let mut app = App::new(&[TODO], &["Report"]);
    {
        let mut dav = app.dav.lock().unwrap();
        dav.collections.push((LATER, true));
        dav.move_task("Report", TODO, LATER);
        dav.delete_collection(TODO);
    }
    app.sync();
    let moved = app.task("Report").expect("in the new list").id;
    assert_eq!(app.blocks("Report").len(), 3);
    assert!(app.blocks("Report").iter().all(|b| b.1 == Some(moved)));
}

#[test]
fn blocks_of_a_deleted_list_wait_while_another_list_cannot_be_read() {
    let mut app = App::new(&[TODO, LATER], &["Report"]);
    {
        let mut dav = app.dav.lock().unwrap();
        dav.delete_collection(TODO);
        dav.broken = Some(LATER);
    }
    app.sync();
    app.sync();
    assert!(app.task("Report").is_none());
    assert_eq!(app.blocks("Report").len(), 3, "nothing is known yet");
    assert_eq!(app.dav.lock().unwrap().events("Report"), 1);
    // the wait outlives the app
    app.d = Data::from_json(&serde_json::to_string(&app.d).unwrap()).unwrap();
    app.dav.lock().unwrap().broken = None;
    app.sync();
    app.let_go_of("Report");
}

/// A task never sent has no name on the server to look for.
#[test]
fn a_task_never_sent_leaves_its_past_block_when_its_list_is_deleted() {
    let mut app = App::new(&[TODO, LATER], &[]);
    let list = app.d.lists.iter().find(|l| l.name == TODO).unwrap().id;
    let id = app.d.new_id();
    app.d.tasks.push(Task {
        id,
        list,
        title: "Unsent".into(),
        ..Default::default()
    });
    app.schedule(id);
    app.dav.lock().unwrap().delete_collection(TODO);
    app.sync();
    assert!(app.task("Unsent").is_none());
    app.let_go_of("Unsent");
}

/// Taking an account or a list away here is the person's own doing: the
/// blocks go with it at once, and nothing waits.
#[test]
fn an_account_or_list_removed_by_hand_takes_all_its_blocks() {
    for account in [true, false] {
        let mut app = App::new(&[TODO, LATER], &["Report"]);
        if account {
            app.d.remove_account(app.account);
        } else {
            let list = app.d.lists.iter().find(|l| l.name == TODO).unwrap().id;
            app.d.remove_synced_list(list);
        }
        assert!(app.blocks("Report").is_empty());
        assert!(app.d.dropped.is_empty() && app.d.outbox.is_empty());
        let dav = app.dav.lock().unwrap();
        assert_eq!(dav.events("Report"), 1, "the server keeps its copy");
    }
}
