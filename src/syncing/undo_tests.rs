//! Undo beside a sync, against a stand-in CalDAV server: what it is asked
//! to write or delete, and what it holds afterwards.

use super::*;
use crate::api::Command;
use crate::model::Data;
use crate::sync::caldav::CalDav;
use chrono::Duration;
use std::sync::{Arc, Mutex};

#[path = "../../crates/katlendar-core/tests/dav/mod.rs"]
mod dav;
use dav::{serve, Dav};

const WORK: &str = "/dav/work/";
const HOME: &str = "/dav/home/";
const TODO: &str = "/dav/todo/";

struct Win {
    ctx: egui::Context,
    app: App,
    dav: Arc<Mutex<Dav>>,
}

/// A window signed in to two calendars and a list with one item each, and a
/// local task and event.
fn win() -> Win {
    let mut d = Dav {
        collections: vec![(WORK, false), (HOME, false), (TODO, true)],
        ..Default::default()
    };
    d.put_event(WORK, "w", "Review");
    d.put_event(HOME, "h", "Dinner");
    d.put_task(TODO, "Taxes");
    let dav = Arc::new(Mutex::new(d));
    let base = serve(dav.clone());
    let mut app = App::new(Some(std::path::PathBuf::from("unused.png")));
    app.data.events.clear();
    app.data.tasks.retain(|t| t.list == 0);
    let id = app.data.new_id();
    app.data.accounts.push(Account {
        id,
        server: base.clone(),
        username: "u".into(),
        ..Default::default()
    });
    app.sync.connect = Some(Arc::new(move |_| {
        Ok(Box::new(CalDav::new(&base, "u", "p", Some(base.clone()))))
    }));
    let mut w = Win {
        ctx: egui::Context::default(),
        app,
        dav,
    };
    w.sync();
    w.writes();
    assert_eq!((w.app.data.events.len(), w.titles("Taxes")), (2, 1));
    w
}

impl Win {
    /// A sync, taken in as the window does.
    fn sync(&mut self) {
        let before = self.app.data.clone();
        self.app.sync.sync_now(&mut self.app.data, App::now());
        self.app.commit_synced(&before);
    }
    /// What the server was asked to write since the last time.
    fn writes(&self) -> Vec<String> {
        std::mem::take(&mut self.dav.lock().unwrap().writes)
    }
    fn undo(&mut self) {
        self.app.do_undo(&self.ctx.clone());
    }
    fn on_server<R>(&self, f: impl FnOnce(&mut Dav) -> R) -> R {
        f(&mut self.dav.lock().unwrap())
    }
    fn event(&self, title: &str) -> &Event {
        let all = &self.app.data.events;
        all.iter().find(|e| e.title == title).expect(title)
    }
    fn task(&self, title: &str) -> &Task {
        let all = &self.app.data.tasks;
        all.iter().find(|t| t.title == title).expect(title)
    }
    /// How many events and tasks here have this name.
    fn titles(&self, title: &str) -> usize {
        let d = &self.app.data;
        d.events.iter().filter(|e| e.title == title).count()
            + d.tasks.iter().filter(|t| t.title == title).count()
    }
    fn step(&mut self, change: impl FnOnce(&mut Data)) {
        self.app.snapshot();
        change(&mut self.app.data);
        self.app.commit();
    }
    fn calendar(&self, address: &str) -> u64 {
        let ends = |c: &&Calendar| c.remote_id.as_ref().is_some_and(|r| r.ends_with(address));
        self.app.data.calendars.iter().find(ends).unwrap().id
    }
    /// A step that has nothing to do with the server.
    fn local_step(&mut self) {
        let id = self.app.data.new_id();
        self.step(|d| {
            d.tasks.push(Task {
                id,
                title: "Local".into(),
                ..Default::default()
            })
        });
    }
}

#[test]
fn what_a_sync_brings_is_neither_gone_nor_deleted_after_undo() {
    let mut w = win();
    w.local_step();
    w.on_server(|d| {
        d.put_event(WORK, "new", "From a colleague");
        d.put_task(TODO, "New task");
        d.put_event(WORK, "w", "Review, later");
        d.collections.push(("/dav/club/", false));
        d.put_event("/dav/club/", "c", "Match");
        d.collections.push(("/dav/more/", true));
        d.put_task("/dav/more/", "Other list");
    });
    w.sync();
    let there = w.on_server(|d| d.objects.clone());
    w.undo();
    assert_eq!(w.titles("Local"), 0, "the step is undone");
    w.sync();
    w.sync();
    for title in [
        "From a colleague",
        "New task",
        "Review, later",
        "Match",
        "Other list",
        "Dinner",
        "Taxes",
    ] {
        assert_eq!(w.titles(title), 1, "{title}");
    }
    assert!(w.writes().is_empty(), "the server is asked for nothing");
    assert_eq!(w.on_server(|d| d.objects.clone()), there);
}

#[test]
fn what_a_sync_removes_does_not_come_back_with_undo() {
    let mut w = win();
    // steps from before, one of them on what will be gone
    let review = w.event("Review").id;
    w.step(|d| d.event_mut(review).unwrap().notes = "Bring the slides".into());
    w.sync();
    let dinner = w.event("Dinner").id;
    w.app.act(Command::DeleteEvent { id: dinner }).unwrap();
    w.sync();
    w.local_step();
    w.writes();
    w.on_server(|d| {
        d.objects.remove(&format!("{WORK}w.ics"));
        d.objects.remove(&format!("{TODO}Taxes.ics"));
        d.delete_collection(HOME);
    });
    w.sync();
    for _ in 0..3 {
        w.undo();
        w.sync();
    }
    assert!(w.app.undo.is_empty());
    for title in ["Review", "Taxes", "Dinner", "Local"] {
        assert_eq!(w.titles(title), 0, "{title}");
    }
    assert!(w.writes().is_empty(), "nothing is sent as new");
}

#[test]
fn a_deletion_undone_before_it_is_sent_never_reaches_the_server() {
    let mut w = win();
    let there = w.on_server(|d| d.objects.clone());
    let (e, t) = (w.event("Review").id, w.task("Taxes").id);
    w.app.act(Command::DeleteEvent { id: e }).unwrap();
    w.app.act(Command::DeleteTask { id: t }).unwrap();
    assert_eq!(w.app.data.outbox.len(), 2);
    w.undo();
    w.undo();
    assert!(w.app.data.outbox.is_empty());
    assert!(w.event("Review").href.is_some() && !w.event("Review").dirty);
    w.sync();
    assert_eq!((w.titles("Review"), w.titles("Taxes")), (1, 1));
    assert!(w.writes().is_empty());
    assert_eq!(w.on_server(|d| d.objects.clone()), there);
}

#[test]
fn a_deletion_undone_while_it_is_on_its_way_leaves_one() {
    let mut w = win();
    let e = w.event("Review").id;
    w.app.act(Command::DeleteEvent { id: e }).unwrap();
    let work = w.calendar(WORK);
    w.app.sync.syncing.insert(work);
    w.undo();
    w.app.sync.syncing.remove(&work);
    w.sync();
    w.sync();
    assert_eq!(w.titles("Review"), 1);
    assert_eq!(w.on_server(|d| d.events("Review")), 1);
}

#[test]
fn a_deletion_undone_after_it_was_sent_makes_it_anew() {
    let mut w = win();
    let e = w.event("Review").id;
    w.app.act(Command::DeleteEvent { id: e }).unwrap();
    w.sync();
    assert_eq!(w.on_server(|d| d.events("Review")), 0);
    w.undo();
    w.sync();
    w.sync();
    assert_eq!(w.titles("Review"), 1);
    assert_eq!(w.on_server(|d| d.events("Review")), 1);
}

#[test]
fn a_move_between_calendars_is_undone_before_and_after_it_is_sent() {
    for sent in [false, true] {
        let mut w = win();
        let (e, home, work) = (w.event("Review").id, w.calendar(HOME), w.calendar(WORK));
        w.step(|d| d.event_mut(e).unwrap().calendar = home);
        if sent {
            w.sync();
        }
        w.undo();
        w.sync();
        w.sync();
        assert_eq!(w.titles("Review"), 1, "sent: {sent}");
        assert_eq!(w.event("Review").calendar, work);
        let at = w.on_server(|d| {
            let has = |o: &String| o.contains("SUMMARY:Review");
            let all = d.objects.iter().filter(|(_, o)| has(o));
            all.map(|(a, _)| a.clone()).collect::<Vec<_>>()
        });
        assert_eq!(at.len(), 1, "sent: {sent}, {at:?}");
        assert!(at[0].starts_with(WORK));
        if !sent {
            assert!(w.writes().is_empty(), "nothing had to be said");
        }
    }
}

/// Undo takes back what the person changed. A field the server changed
/// since is the server's, and undo does not write over it.
#[test]
fn undo_of_something_the_server_changed_since() {
    let mut w = win();
    let e = w.event("Review").id;
    let (start, end) = (w.event("Review").start, w.event("Review").end);
    w.step(|d| {
        let e = d.event_mut(e).unwrap();
        e.start += Duration::hours(4);
        e.end += Duration::hours(4);
        e.notes = "Mine".into();
    });
    w.sync();
    w.on_server(|d| {
        let o = d.objects.get_mut(&format!("{WORK}w.ics")).unwrap();
        *o = o.replace("SUMMARY:Review", "SUMMARY:Renamed there");
    });
    w.sync();
    w.writes();
    w.undo();
    let now = w.event("Renamed there");
    assert_eq!((now.start, now.end), (start, end), "one's own change goes");
    assert!(now.notes.is_empty() && now.dirty);
    w.sync();
    assert_eq!(w.writes(), [format!("PUT {WORK}w.ics")]);
    assert_eq!(w.on_server(|d| d.events("Renamed there")), 1);
}

#[test]
fn a_time_the_server_changed_since_is_taken_whole() {
    let mut w = win();
    let e = w.event("Review").id;
    w.step(|d| {
        let e = d.event_mut(e).unwrap();
        e.start += Duration::hours(4);
        e.end += Duration::hours(4);
    });
    w.sync();
    // only the end is another one there
    let (start, end) = (
        w.event("Review").start,
        w.event("Review").end + Duration::hours(1),
    );
    let before = w.app.data.clone();
    w.app.data.event_mut(e).unwrap().end = end;
    w.app.commit_synced(&before);
    w.undo();
    let now = w.event("Review");
    assert_eq!((now.start, now.end), (start, end));
}

#[test]
fn a_deleted_event_changed_on_the_server_is_there_once_after_undo() {
    let mut w = win();
    let old = w.event("Review").clone();
    w.app.act(Command::DeleteEvent { id: old.id }).unwrap();
    // it stayed there, and came back under a new id
    let before = w.app.data.clone();
    w.app.data.outbox.clear();
    let id = w.app.data.new_id();
    w.app.data.events.push(Event {
        id,
        title: "Changed there".into(),
        ..old
    });
    w.app.commit_synced(&before);
    w.undo();
    assert_eq!((w.titles("Review"), w.titles("Changed there")), (0, 1));
    w.sync();
    let deleted = w.writes().iter().any(|x| x.starts_with("DELETE"));
    assert!(!deleted);
}

#[test]
fn a_sync_waits_for_the_end_of_a_drag() {
    let mut w = win();
    let e = w.event("Review").id;
    let start = w.event("Review").start;
    w.app.synced_on_start = true;
    w.app.snapshot();
    w.app.drag = Some(crate::Drag::Move { id: e, grab_min: 0 });
    w.app.data.event_mut(e).unwrap().start = start + Duration::hours(1);
    w.app
        .sync_tx
        .send(SyncDone::LinkKept {
            cal: 0,
            res: Ok(()),
        })
        .unwrap();
    let frame = |w: &mut Win, down: bool| {
        let input = egui::RawInput {
            events: vec![
                egui::Event::PointerMoved(egui::pos2(9.0, 9.0)),
                egui::Event::PointerButton {
                    pos: egui::pos2(9.0, 9.0),
                    button: egui::PointerButton::Primary,
                    pressed: down,
                    modifiers: Default::default(),
                },
            ],
            ..Default::default()
        };
        let ctx = w.ctx.clone();
        let mut out = ctx.run_ui(input, |ui| w.app.poll_sync(ui.ctx()));
        out.textures_delta.clear();
    };
    frame(&mut w, true);
    // let go where it was when the sync came
    w.app.drag = None;
    w.app.commit();
    frame(&mut w, false);
    assert!(w.app.sync_rx.try_recv().is_err(), "taken in by now");
    assert!(w.event("Review").dirty, "the move is sent");
    w.undo();
    assert_eq!(w.event("Review").start, start);
}

#[test]
fn renaming_a_tag_is_undone_with_its_colour_and_nothing_else() {
    let mut w = win();
    let t = w.task("Taxes").id;
    w.app.data.task_mut(t).unwrap().tags = vec!["home".into()];
    w.app.data.prefs.tag_colors.insert("home".into(), [1, 2, 3]);
    w.app.data.prefs.frame_first_tags = vec!["home".into()];
    w.app.commit();
    w.app
        .act(Command::RenameTags {
            from: vec!["home".into()],
            to: "house".into(),
        })
        .unwrap();
    assert!(!w.app.data.prefs.tag_colors.contains_key("home"));
    w.app.data.prefs.hour12 = true;
    w.app.commit();
    w.undo();
    let p = &w.app.data.prefs;
    assert_eq!(p.tag_colors.get("home"), Some(&[1, 2, 3]));
    assert_eq!(p.frame_first_tags, ["home"]);
    assert_eq!(w.task("Taxes").tags, ["home"]);
    assert!(p.hour12);
}

/// Complete on a notification is a step of its own, sent and taken back like
/// any other; Snooze is none.
#[test]
fn a_task_completed_on_a_notification_is_undone_before_and_after_a_sync() {
    use crate::reminding::tests::press;
    for sent in [false, true] {
        let mut w = win();
        let ctx = w.ctx.clone();
        w.local_step();
        let task = w.task("Taxes").id;
        press(&mut w.app, &ctx, task, true);
        assert!(w.task("Taxes").done, "sent: {sent}");
        w.on_server(|d| d.put_event(WORK, "new", "From a colleague"));
        if sent {
            w.sync();
            assert_eq!(w.writes().len(), 1, "the tick");
        } else {
            // one that brings the event, but not from the task's list
            let before = w.app.data.clone();
            let e = w.event("Review").clone();
            let id = w.app.data.new_id();
            w.app.data.events.push(Event {
                id,
                title: "From a colleague".into(),
                uid: Some("new".into()),
                href: Some(e.href.unwrap().replace("w.ics", "new.ics")),
                ..e
            });
            w.app.commit_synced(&before);
        }
        press(&mut w.app, &ctx, task, false);
        w.undo();
        assert!(
            !w.task("Taxes").done,
            "the tick, not the snooze or the sync"
        );
        assert_eq!(w.titles("Local"), 1, "and not the step before it");
        w.sync();
        w.sync();
        assert!(!w.task("Taxes").done, "sent: {sent}");
        assert_eq!(w.titles("Taxes"), 1);
        assert_eq!(w.titles("From a colleague"), 1);
        // what was never sent is not taken back there either
        assert!(w.writes().len() <= 1);
        w.on_server(|d| {
            let there = d.objects.iter().find(|(k, _)| k.contains("Taxes"));
            assert!(!format!("{there:?}").contains("COMPLETED"));
        });
        w.undo();
        assert_eq!((w.titles("Local"), w.titles("Taxes")), (0, 1));
        assert!(w.app.undo.is_empty(), "a snooze is no step");
    }
}

/// What went missing here with no change on the server comes back with a
/// re-sync, what the server no longer has goes, and an edit that was not
/// sent yet is sent, not written over.
#[test]
fn a_resync_puts_right_what_a_refresh_does_not_see() {
    let mut w = win();
    w.on_server(|d| d.tag = Some("1"));
    w.sync();
    let work = w.calendar(WORK);
    w.app.data.events.retain(|e| e.title != "Review");
    w.app.data.tasks.retain(|t| t.title != "Taxes");
    let stray = w.app.data.new_id();
    w.app.data.events.push(Event {
        id: stray,
        title: "Stray".into(),
        start: App::now(),
        end: App::now() + Duration::hours(1),
        calendar: work,
        remote: true,
        uid: Some("stray".into()),
        href: Some(format!("{WORK}stray.ics")),
        ..Default::default()
    });
    w.app.reshadow();
    let dinner = w.event("Dinner").id;
    w.step(|d| d.event_mut(dinner).unwrap().title = "Late dinner".into());
    let there = |w: &Win| ["Review", "Taxes", "Stray", "Late dinner"].map(|t| w.titles(t));
    w.sync();
    assert_eq!(there(&w), [0, 0, 1, 1], "a refresh sees no change");

    w.step(|d| d.event_mut(dinner).unwrap().title = "Early dinner".into());
    w.app.sync.read_again(&w.app.data);
    w.sync();
    let there = ["Review", "Taxes", "Stray", "Early dinner"].map(|t| w.titles(t));
    assert_eq!(there, [1, 1, 0, 1]);
    assert_eq!(w.event("Early dinner").id, dinner);
    let writes = w.writes();
    assert!(
        writes.iter().all(|x| !x.starts_with("DELETE")),
        "{writes:?}"
    );
    assert!(w.on_server(|d| d
        .objects
        .values()
        .any(|o| format!("{o:?}").contains("Early dinner"))));
}
