//! A task list or calendar that disappears from a CalDAV server, from end to
//! end: the window's way of noting changes, the sync engine, the CalDAV
//! client and a stand-in server. What becomes of the blocks of its tasks,
//! and of what was not sent yet.

use chrono::{Duration, NaiveDate, NaiveDateTime};
use katlendar_core::edits::Shadow;
use katlendar_core::model::*;
use katlendar_core::sync::{caldav::CalDav, PushResult, SyncEngine};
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
            "PROPFIND" if url == "/dav/" => {
                // the home itself is always there
                let mut parts = vec![found(
                    url,
                    "<d:resourcetype><d:collection/></d:resourcetype>".into(),
                )];
                parts.extend(self.collections.iter().map(|(address, tasks)| {
                    let kind = if *tasks { "VTODO" } else { "VEVENT" };
                    found(address, format!("<d:resourcetype><d:collection/><cal:calendar/></d:resourcetype><d:displayname>{address}</d:displayname><cal:supported-calendar-component-set><cal:comp name=\"{kind}\"/></cal:supported-calendar-component-set>"))
                }));
                all(parts)
            }
            "PROPFIND" => all(vec![found(url, String::new())]),
            "REPORT" => {
                let kind = if body.contains("VTODO") {
                    "BEGIN:VTODO"
                } else {
                    "BEGIN:VEVENT"
                };
                all(self
                    .objects
                    .iter()
                    .filter(|(a, o)| a.starts_with(url) && o.contains(kind))
                    .map(|(a, o)| found(a, format!("<d:getetag>\"1\"</d:getetag><cal:calendar-data>{o}</cal:calendar-data>")))
                    .collect())
            }
            "GET" => match self.objects.get(url) {
                Some(o) => (200, o.clone()),
                None => (404, String::new()),
            },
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
        self.d.sync_blocks(task);
    }

    /// Notes what changed here, syncs, and takes a new shadow, as the
    /// window does. Returns what the person is told.
    fn sync(&mut self) -> Vec<String> {
        self.shadow.note(&mut self.d);
        let taken = self.engine.sync_now(&mut self.d, self.now);
        self.shadow = Shadow::of(&self.d);
        taken.iter().filter_map(|t| t.message()).collect()
    }

    /// Changes a task's notes here, without a sync.
    fn edit(&mut self, title: &str, notes: &str) -> u64 {
        let id = self.task(title).unwrap().id;
        self.d.task_mut(id).unwrap().notes = notes.into();
        self.d.sync_blocks(id);
        id
    }

    /// The tasks under a name in one list, by the list's name there; the
    /// Inbox is "".
    fn tasks_in(&self, list: &str, title: &str) -> Vec<&Task> {
        let named = |id: u64| self.d.lists.iter().find(|l| l.id == id).map(|l| &l.name);
        self.d
            .tasks
            .iter()
            .filter(|t| t.title == title && named(t.list).map_or("", |n| n.as_str()) == list)
            .collect()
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

#[test]
fn the_time_worked_on_a_moved_task_goes_with_it_without_a_block_too() {
    // the list it went to is read, or can't be at first
    for unread in [false, true] {
        let mut app = App::new(&[TODO, LATER], &["Report", "Taxes"]);
        let (moved, deleted) = (
            app.task("Taxes").unwrap().id,
            app.task("Report").unwrap().id,
        );
        app.d.events.clear();
        app.sync();
        app.d.focus.worked.extend([(moved, 600), (deleted, 300)]);
        app.d.focus.off.insert(moved);
        {
            let mut dav = app.dav.lock().unwrap();
            dav.move_task("Taxes", TODO, LATER);
            dav.delete_collection(TODO);
            dav.broken = unread.then_some(LATER);
        }
        app.sync();
        app.d = Data::from_json(&serde_json::to_string(&app.d).unwrap()).unwrap();
        if unread {
            assert!(app.d.tasks.is_empty());
            assert_eq!(app.d.focus.worked.len(), 2, "nothing is known yet");
            app.dav.lock().unwrap().broken = None;
            app.sync();
        }
        let [there] = app.tasks_in(LATER, "Taxes")[..] else {
            panic!("in the other list")
        };
        let there = there.id;
        assert_ne!(there, moved);
        // what is kept of the deleted one goes with the next start
        app.d = Data::from_json(&serde_json::to_string(&app.d).unwrap()).unwrap();
        assert!(app.d.focus.off.iter().eq([&there]));
        assert!(app.d.focus.worked.iter().eq([(&there, &600)]));
        assert!(app.d.dropped.is_empty());
    }
}

/// Nothing of a server is left on it, and nothing of it waits to be sent.
fn is_local(t: &Task) -> bool {
    t.list == 0
        && !t.dirty
        && t.sending.is_none()
        && (&t.uid, &t.href, &t.etag, &t.raw) == (&None, &None, &None, &None)
}

#[test]
fn unsent_work_of_a_deleted_list_is_kept_in_the_inbox_with_its_blocks() {
    // with another list to look for it in, and without
    for lists in [&[TODO, LATER][..], &[TODO]] {
        let mut app = App::new(lists, &["Report", "Taxes"]);
        let edited = app.edit("Report", "Written here");
        let list = app.task("Report").unwrap().list;
        let new = Task {
            id: app.d.new_id(),
            list,
            title: "Unsent".into(),
            notes: "- [ ] one\n- [x] two".into(),
            tags: vec!["home".into()],
            due: Some(app.now.date()),
            repeat: Repeat::Weekly,
            ..Default::default()
        };
        app.d.tasks.push(new.clone());
        app.schedule(new.id);
        app.dav.lock().unwrap().delete_collection(TODO);
        let told = app.sync();
        assert_eq!(
            told,
            ["A task list is no longer on the server. 2 tasks with unsent changes were kept in the Inbox."]
        );
        for _ in 0..3 {
            let held = |id| [(-1, Some(id)), (1, Some(id)), (2, Some(id))];
            let [kept] = app.tasks_in("", "Report")[..] else {
                panic!("one copy in the Inbox")
            };
            assert!(is_local(kept));
            assert_eq!((kept.id, kept.notes.as_str()), (edited, "Written here"));
            assert_eq!(app.blocks("Report"), held(edited));
            let [kept] = app.tasks_in("", "Unsent")[..] else {
                panic!("one task in the Inbox")
            };
            assert!(is_local(kept));
            assert!(kept.same_content(&new) && kept.repeat == new.repeat);
            assert_eq!(app.blocks("Unsent"), held(new.id));
            // what had no unsent change goes as before
            assert!(app.task("Taxes").is_none());
            assert_eq!(app.blocks("Taxes"), [(-1, None)]);
            assert!(app.d.dropped.is_empty());
            assert_eq!(app.sync(), Vec::<String>::new(), "told once");
        }
        let dav = app.dav.lock().unwrap();
        assert!(
            !dav.objects.values().any(|o| o.contains("VTODO")),
            "not sent"
        );
        assert_eq!((dav.events("Report"), dav.events("Unsent")), (1, 1));
        assert_eq!(dav.events("Taxes"), 0);
    }
}

#[test]
fn a_deleted_list_that_comes_back_does_not_copy_what_was_kept_again() {
    let mut app = App::new(&[TODO, LATER], &["Report"]);
    app.edit("Report", "Written here");
    let before = app.dav.lock().unwrap().objects.clone();
    app.dav.lock().unwrap().delete_collection(TODO);
    app.sync();
    {
        let mut dav = app.dav.lock().unwrap();
        dav.collections.push((TODO, true));
        let back = before.into_iter().filter(|o| o.0.starts_with(TODO));
        dav.objects.extend(back);
    }
    for _ in 0..3 {
        app.sync();
        assert_eq!(app.tasks_in(TODO, "Report").len(), 1);
        assert_eq!(app.tasks_in(TODO, "Report")[0].notes, "");
        assert_eq!(app.tasks_in("", "Report").len(), 1);
        assert_eq!(app.tasks_in("", "Report")[0].notes, "Written here");
    }
    // and goes again, with nothing unsent this time
    app.dav.lock().unwrap().delete_collection(TODO);
    app.sync();
    assert_eq!(app.d.tasks.len(), 1);
}

/// Changed on both sides: the server's task keeps its version and has the
/// blocks, the edit is a copy.
#[test]
fn an_edited_task_moved_out_of_a_deleted_list_has_its_edit_kept_beside_it() {
    for unread in [false, true] {
        let mut app = App::new(&[TODO, LATER], &["Report"]);
        let edited = app.edit("Report", "Written here");
        {
            let mut dav = app.dav.lock().unwrap();
            dav.move_task("Report", TODO, LATER);
            dav.delete_collection(TODO);
            dav.broken = unread.then_some(LATER);
        }
        app.sync();
        if unread {
            // where it went is not known yet: the edit is safe already
            assert_eq!(app.d.tasks.len(), 1);
            assert_eq!(app.blocks("Report").len(), 3);
            assert!(app.blocks("Report").iter().all(|b| b.1 == Some(edited)));
            app.d = Data::from_json(&serde_json::to_string(&app.d).unwrap()).unwrap();
            app.dav.lock().unwrap().broken = None;
            app.sync();
        }
        for _ in 0..2 {
            let [moved] = app.tasks_in(LATER, "Report")[..] else {
                panic!("in the other list")
            };
            assert_eq!(moved.notes, "", "the server's version");
            let moved = moved.id;
            assert_eq!(app.blocks("Report").len(), 3);
            assert!(app.blocks("Report").iter().all(|b| b.1 == Some(moved)));
            let [kept] = app.tasks_in("", "Report")[..] else {
                panic!("one copy in the Inbox")
            };
            assert!(is_local(kept) && kept.notes == "Written here");
            assert!(app.d.dropped.is_empty());
            app.sync();
        }
    }
}

/// The same when only the task moved, and its list stays.
#[test]
fn an_edited_task_moved_on_the_server_has_its_edit_kept_beside_it() {
    let mut app = App::new(&[TODO, LATER], &["Report"]);
    let id = app.edit("Report", "Written here");
    app.dav.lock().unwrap().move_task("Report", TODO, LATER);
    let list = app.task("Report").unwrap().list;
    let results = vec![PushResult::TaskConflict { task: id }];
    app.d.take_push_results(list, results);
    app.sync();
    let moved = app.tasks_in(LATER, "Report")[0].id;
    assert!(app.blocks("Report").iter().all(|b| b.1 == Some(moved)));
    assert_eq!(app.tasks_in("", "Report")[0].notes, "Written here");
}

/// A sync that was still sending when the list went reports afterwards.
#[test]
fn a_late_report_on_a_kept_task_or_event_makes_no_second_copy() {
    let mut app = App::new(&[TODO], &["Report"]);
    let task = app.edit("Report", "Written here");
    let list = app.task("Report").unwrap().list;
    let work = app.d.calendars.iter().find(|c| c.account.is_some());
    let work = work.unwrap().id;
    let event = app.d.events.iter().find(|e| e.calendar == work);
    let event = event.unwrap().id;
    {
        let mut dav = app.dav.lock().unwrap();
        dav.delete_collection(TODO);
        dav.delete_collection(WORK);
    }
    app.sync();
    let count = (app.d.tasks.len(), app.d.events.len());
    assert_eq!(count, (1, 3), "the block's note was not sent either");
    let late = vec![PushResult::TaskConflict { task }];
    app.d.take_push_results(list, late);
    app.d
        .take_push_results(work, vec![PushResult::Conflict { event }]);
    assert_eq!((app.d.tasks.len(), app.d.events.len()), count);
}

#[test]
fn the_blocks_of_a_kept_task_stay_when_the_account_is_removed_meanwhile() {
    let mut app = App::new(&[TODO, LATER], &["Report"]);
    let id = app.edit("Report", "Written here");
    {
        let mut dav = app.dav.lock().unwrap();
        dav.delete_collection(TODO);
        dav.broken = Some(LATER);
    }
    app.sync();
    app.d.remove_account(app.account);
    // the one in the account's own calendar goes with that calendar
    assert_eq!(app.blocks("Report"), [(-1, Some(id)), (1, Some(id))]);
}

#[test]
fn unsent_events_of_a_deleted_calendar_are_kept_in_ones_own() {
    let mut app = App::new(&[], &[]);
    let work = app.d.calendars.iter().find(|c| c.account.is_some());
    let work = work.unwrap().id;
    let add = |app: &mut App, title: &str| {
        let id = app.d.new_id();
        app.d.events.push(Event {
            id,
            calendar: work,
            title: title.into(),
            start: app.now,
            end: app.now + Duration::hours(1),
            ..Default::default()
        });
        id
    };
    let edited = add(&mut app, "Edited");
    add(&mut app, "Sent");
    app.sync();
    app.d.event_mut(edited).unwrap().notes = "Written here".into();
    add(&mut app, "New");
    app.dav.lock().unwrap().delete_collection(WORK);
    let own = app.d.first_own_calendar();
    let name = app.d.calendar(own).unwrap().name.clone();
    assert_eq!(
        app.sync(),
        [format!("A calendar is no longer on the server. 2 events with unsent changes were kept in {name}.")]
    );
    for _ in 0..2 {
        let mut left: Vec<_> = app.d.events.iter().collect();
        left.sort_by_key(|e| e.title.clone());
        let titles: Vec<_> = left.iter().map(|e| e.title.as_str()).collect();
        assert_eq!(titles, ["Edited", "New"]);
        assert_eq!(left[0].notes, "Written here");
        for e in left {
            assert!(e.calendar == own && !e.dirty && !e.remote);
            assert!(e.href.is_none() && e.uid.is_none() && e.raw.is_none());
        }
        assert_eq!(app.sync(), Vec::<String>::new());
    }
    assert!(app.dav.lock().unwrap().objects.is_empty(), "nothing sent");
}

/// Taking an account or a list away here is the person's own doing: the
/// blocks go with it at once, and nothing waits.
#[test]
fn an_account_or_list_removed_by_hand_takes_all_its_blocks() {
    for account in [true, false] {
        let mut app = App::new(&[TODO, LATER], &["Report"]);
        app.edit("Report", "Written here");
        app.shadow.note(&mut app.d);
        if account {
            app.d.remove_account(app.account);
        } else {
            let list = app.d.lists.iter().find(|l| l.name == TODO).unwrap().id;
            app.d.remove_synced_list(list);
        }
        assert!(app.blocks("Report").is_empty());
        assert!(app.d.tasks.is_empty(), "unsent edits go too");
        assert!(app.d.dropped.is_empty() && app.d.outbox.is_empty());
        let dav = app.dav.lock().unwrap();
        assert_eq!(dav.events("Report"), 1, "the server keeps its copy");
    }
}

/// The data file is cut off: the app starts empty. The server must not
/// take that for deletions, and signed in to again it gives all back.
#[test]
fn an_empty_start_after_a_damaged_file_leaves_the_server_as_it_is() {
    let mut app = App::new(&[TODO], &["Report", "Taxes"]);
    let there = app.dav.lock().unwrap().objects.clone();
    let dir = std::env::temp_dir().join(format!("katlendar-blank-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (data_file, config_file) = (dir.join("data.json"), dir.join("config.json"));
    app.d.save_to(&data_file, &config_file);
    let text = std::fs::read_to_string(&data_file).unwrap();
    std::fs::write(&data_file, &text[..text.len() / 2]).unwrap();

    let old = app.d.accounts[0].clone();
    let (blank, aside) = Data::start(&data_file, &config_file, app.now.date());
    assert_eq!(aside.len(), 1);
    app.d = blank;
    // whether the window noted its changes against the old data or the new
    app.sync();
    app.shadow = Shadow::of(&app.d);
    app.sync();
    assert!(app.d.outbox.is_empty());
    assert_eq!(app.dav.lock().unwrap().objects, there);

    let id = app.d.new_id();
    assert_ne!(id, old.id, "the old password keeps its name");
    app.account = id;
    app.d.accounts.push(Account {
        id,
        server: old.server,
        username: old.username,
        ..Default::default()
    });
    app.sync();
    app.sync();
    assert!(app.task("Report").is_some() && app.task("Taxes").is_some());
    assert_eq!(app.dav.lock().unwrap().objects, there);
    let _ = std::fs::remove_dir_all(&dir);
}
