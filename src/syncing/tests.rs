use super::*;
use crate::api::Command;
use chrono::Duration;
use std::path::PathBuf;

/// An app with one account whose first calendar takes changes and
/// holds one synced event (id 500).
fn synced_app() -> App {
    let mut app = App::new(Some(PathBuf::from("unused.png")));
    app.data.events.clear();
    app.data.accounts.push(Account {
        id: 900,
        home: Some("https://x.example/dav/".into()),
        ..Default::default()
    });
    app.data.calendars.push(Calendar {
        id: 901,
        name: "Synced".into(),
        visible: true,
        account: Some(900),
        remote_id: Some("https://x.example/dav/c/".into()),
        ..Default::default()
    });
    app.data.calendars.push(Calendar {
        id: 902,
        name: "Locked".into(),
        visible: true,
        account: Some(900),
        read_only: true,
        ..Default::default()
    });
    let start = App::now();
    app.data.events.push(Event {
        id: 500,
        title: "Synced".into(),
        start,
        end: start + Duration::hours(1),
        calendar: 901,
        remote: true,
        uid: Some("u1".into()),
        href: Some("https://x.example/dav/c/u1.ics".into()),
        etag: Some("\"1\"".into()),
        ..Default::default()
    });
    app.reshadow();
    app
}

#[test]
fn edits_in_a_synced_calendar_are_marked_to_send() {
    let mut app = synced_app();
    app.commit();
    assert!(!app.data.event(500).unwrap().dirty, "nothing changed yet");
    assert!(app.outbox_changed.is_none());

    // a change
    app.data.event_mut(500).unwrap().title = "Renamed".into();
    app.commit();
    assert!(app.data.event(500).unwrap().dirty);
    assert!(app.outbox_changed.is_some());

    // a new event, and one in a local calendar
    let own = app.data.first_own_calendar();
    app.data.events.push(Event {
        id: 501,
        title: "New".into(),
        calendar: 901,
        ..Default::default()
    });
    app.data.events.push(Event {
        id: 502,
        title: "Own".into(),
        calendar: own,
        ..Default::default()
    });
    app.commit();
    assert!(app.data.event(501).unwrap().dirty && !app.data.event(502).unwrap().dirty);

    // a copy of a synced event is a new event, not a second name for the old one
    let mut copy = app.data.event(500).unwrap().clone();
    copy.id = 503;
    app.data.events.push(copy);
    app.commit();
    let c = app.data.event(503).unwrap();
    assert!(c.dirty && c.href.is_none() && c.uid.is_none() && !c.remote);

    // what a server sends is not an edit
    app.data.event_mut(500).unwrap().dirty = false;
    app.data.event_mut(500).unwrap().title = "From the server".into();
    app.reshadow();
    app.commit();
    assert!(!app.data.event(500).unwrap().dirty);

    // a deletion is noted with the version it was read at
    app.data.events.retain(|e| e.id != 500);
    app.commit();
    assert_eq!(
        app.data.outbox,
        vec![PendingDelete {
            calendar: 901,
            href: "https://x.example/dav/c/u1.ics".into(),
            etag: Some("\"1\"".into())
        }]
    );
    app.commit();
    assert_eq!(app.data.outbox.len(), 1, "noted once");
}

#[test]
fn moving_an_event_out_of_a_synced_calendar_deletes_it_there() {
    let mut app = synced_app();
    let own = app.data.first_own_calendar();
    app.data.event_mut(500).unwrap().calendar = own;
    app.commit();
    let e = app.data.event(500).unwrap();
    assert!(!e.dirty && !e.remote && e.href.is_none());
    assert_eq!(app.data.outbox.len(), 1);
    // and back in: it is a new event for the server
    app.data.event_mut(500).unwrap().calendar = 901;
    app.commit();
    let e = app.data.event(500).unwrap();
    assert!(e.dirty && e.href.is_none());
}

#[test]
fn task_edits_in_a_synced_list_are_marked_to_send() {
    let ctx = egui::Context::default();
    let mut app = synced_app();
    app.data.tasks.clear();
    app.data.lists.push(TaskList {
        id: 950,
        name: "Synced".into(),
        account: Some(900),
        remote_id: Some("https://x.example/dav/t/".into()),
        ..Default::default()
    });
    // what the server sends comes in without being marked
    let ft = |uid: &str, title: &str, done: bool| ics::FeedTask {
        uid: uid.into(),
        title: title.into(),
        done,
        href: Some(format!("https://x.example/dav/t/{uid}.ics")),
        etag: Some("\"1\"".into()),
        ..Default::default()
    };
    app.data.apply_tasks(
        950,
        sync::Delta {
            tasks: vec![ft("a", "A", false), ft("b", "B", false)],
            full: true,
            state: Some("s".into()),
            ..Default::default()
        },
    );
    app.reshadow();
    app.commit();
    assert_eq!(app.data.tasks.len(), 2);
    assert!(app.data.tasks.iter().all(|t| !t.dirty && t.list == 950));
    let (a, b) = (app.data.tasks[0].id, app.data.tasks[1].id);

    // ticking one off marks it; a new one is marked too; a task elsewhere is not
    app.data.task_mut(a).unwrap().done = true;
    app.data.tasks.push(Task {
        id: 960,
        title: "New".into(),
        list: 950,
        ..Default::default()
    });
    app.data.tasks.push(Task {
        id: 961,
        title: "Own".into(),
        list: 1,
        ..Default::default()
    });
    app.commit();
    assert!(
        app.data.task(a).unwrap().dirty
            && app.data.task(960).unwrap().dirty
            && !app.data.task(961).unwrap().dirty
            && !app.data.task(b).unwrap().dirty
    );
    assert!(app.outbox_changed.is_some());

    // a pull does not write over the edit, and brings the rest up to date
    app.data.apply_tasks(
        950,
        sync::Delta {
            tasks: vec![
                ft("a", "A from the server", false),
                ft("b", "B renamed", false),
            ],
            changed: vec![
                "https://x.example/dav/t/a.ics".into(),
                "https://x.example/dav/t/b.ics".into(),
            ],
            state: Some("s2".into()),
            ..Default::default()
        },
    );
    assert!(app.data.task(a).unwrap().done && app.data.task(a).unwrap().title == "A");
    assert_eq!(app.data.task(b).unwrap().title, "B renamed");
    assert!(
        app.data.task(960).is_some(),
        "a task not sent yet stays through a pull"
    );

    // saved: the flag goes; a conflict keeps the edit in the Inbox
    let sent = app.data.task(a).unwrap().clone();
    app.take_report(
        &ctx,
        sync::Report::Pushed {
            cal: 950,
            results: vec![sync::PushResult::TaskSaved {
                sent,
                uid: "a".into(),
                href: "https://x.example/dav/t/a.ics".into(),
                etag: Some("\"2\"".into()),
            }],
        },
        0.0,
    );
    assert!(
        !app.data.task(a).unwrap().dirty
            && app.data.task(a).unwrap().etag.as_deref() == Some("\"2\"")
    );
    app.reshadow();
    app.data.task_mut(b).unwrap().title = "My B".into();
    app.commit();
    app.take_report(
        &ctx,
        sync::Report::Pushed {
            cal: 950,
            results: vec![sync::PushResult::TaskConflict { task: b }],
        },
        0.0,
    );
    let copy = app.data.tasks.last().unwrap();
    assert_eq!(
        (copy.title.as_str(), copy.list, copy.href.is_none()),
        ("My B", 0, true)
    );
    assert!(!app.data.task(b).unwrap().dirty);
    app.reshadow();

    // deleting one is noted; moving one out deletes it on the server and makes it one's own
    app.data.tasks.retain(|t| t.id != a);
    app.data.task_mut(b).unwrap().list = 1;
    app.commit();
    let hrefs: Vec<&str> = app.data.outbox.iter().map(|d| d.href.as_str()).collect();
    assert!(
        hrefs.contains(&"https://x.example/dav/t/a.ics")
            && hrefs.contains(&"https://x.example/dav/t/b.ics"),
        "{hrefs:?}"
    );
    assert!(app.data.task(b).unwrap().href.is_none() && !app.data.task(b).unwrap().dirty);

    // a full pull drops what the server no longer has, but not what was never sent
    app.data.outbox.clear();
    app.data.apply_tasks(
        950,
        sync::Delta {
            tasks: vec![],
            full: true,
            ..Default::default()
        },
    );
    let left: Vec<u64> = app
        .data
        .tasks
        .iter()
        .filter(|t| t.list == 950)
        .map(|t| t.id)
        .collect();
    assert_eq!(left, vec![960]);

    // taking the list away here says nothing to the server
    app.reshadow();
    app.data.tasks.push(Task {
        id: 970,
        title: "Kept on the server".into(),
        list: 950,
        href: Some("h".into()),
        uid: Some("k".into()),
        ..Default::default()
    });
    app.reshadow();
    app.data.remove_synced_list(950);
    app.commit();
    assert!(app.data.outbox.is_empty() && app.data.tasks.iter().all(|t| t.list != 950));
}

#[test]
fn locked_events() {
    let mut app = synced_app();
    assert!(app.data.locked(app.data.event(500).unwrap()).is_none());
    app.data.event_mut(500).unwrap().recurrence_id = Some("20261116T080000Z".into());
    assert!(
        app.data.locked(app.data.event(500).unwrap()).is_some(),
        "an occurrence of a repeating event"
    );
    app.data.event_mut(500).unwrap().recurrence_id = None;
    app.data.event_mut(500).unwrap().calendar = 902;
    assert!(
        app.data.locked(app.data.event(500).unwrap()).is_some(),
        "a calendar the server does not let one write"
    );
    assert_eq!(app.data.writable_or_own(902), app.data.first_own_calendar());
    assert_eq!(app.data.writable_or_own(901), 901);
}

#[test]
fn push_results_are_taken_in() {
    let ctx = egui::Context::default();
    let mut app = synced_app();
    // saved: the server's name and version are kept, and the flag goes
    app.data.events.push(Event {
        id: 501,
        title: "New".into(),
        calendar: 901,
        ..Default::default()
    });
    app.commit();
    let sent = app.data.event(501).unwrap().clone();
    app.take_report(
        &ctx,
        sync::Report::Pushed {
            cal: 901,
            results: vec![sync::PushResult::Saved {
                sent: sent.clone(),
                uid: "n".into(),
                href: "h".into(),
                etag: Some("e".into()),
            }],
        },
        0.0,
    );
    let e = app.data.event(501).unwrap();
    assert!(
        !e.dirty && e.remote && e.href.as_deref() == Some("h") && e.etag.as_deref() == Some("e")
    );
    // changed again while on its way: it stays marked
    app.data.event_mut(501).unwrap().title = "Newer".into();
    app.take_report(
        &ctx,
        sync::Report::Pushed {
            cal: 901,
            results: vec![sync::PushResult::Saved {
                sent,
                uid: "n".into(),
                href: "h".into(),
                etag: Some("e2".into()),
            }],
        },
        0.0,
    );
    assert!(app.data.event(501).unwrap().dirty);

    // a conflict: the edit is kept as a copy in one's own calendar
    app.data.event_mut(500).unwrap().title = "My edit".into();
    app.commit();
    let before = app.data.events.len();
    app.take_report(
        &ctx,
        sync::Report::Pushed {
            cal: 901,
            results: vec![sync::PushResult::Conflict { event: 500 }],
        },
        0.0,
    );
    assert_eq!(app.data.events.len(), before + 1);
    let copy = app.data.events.last().unwrap();
    assert_eq!(
        (copy.title.as_str(), copy.calendar, copy.href.is_none()),
        ("My edit", app.data.first_own_calendar(), true)
    );
    assert!(
        !app.data.event(500).unwrap().dirty,
        "the server's copy may now come in"
    );
    assert!(app
        .toast
        .as_ref()
        .is_some_and(|t| t.text.contains("Conflict")));
    // the server's copy then replaces the original
    let mut f = ics::FeedEvent {
        title: "Server's".into(),
        start: App::now(),
        end: App::now(),
        all_day: false,
        notes: String::new(),
        uid: "u1".into(),
        recurrence_id: None,
        href: Some("https://x.example/dav/c/u1.ics".into()),
        etag: Some("\"2\"".into()),
        place: None,
        alarms: vec![],
    };
    app.data.apply_delta(901, vec![f.clone()], &[]);
    assert_eq!(app.data.event(500).unwrap().title, "Server's");
    // but an edit not yet sent is not written over by a pull
    app.data.event_mut(500).unwrap().title = "Mine again".into();
    app.data.event_mut(500).unwrap().dirty = true;
    f.title = "Server's, later".into();
    app.data.apply_delta(901, vec![f], &[]);
    assert_eq!(app.data.event(500).unwrap().title, "Mine again");

    // an event that was removed here while it was being written: the
    // server's fresh copy is deleted too, at its new version
    let mut gone = app.data.event(501).unwrap().clone();
    gone.id = 777;
    app.take_report(
        &ctx,
        sync::Report::Pushed {
            cal: 901,
            results: vec![sync::PushResult::Saved {
                sent: gone.clone(),
                uid: "g".into(),
                href: "gone".into(),
                etag: Some("1".into()),
            }],
        },
        0.0,
    );
    assert_eq!(
        app.data.outbox,
        vec![PendingDelete {
            calendar: 901,
            href: "gone".into(),
            etag: Some("1".into())
        }]
    );
    app.take_report(
        &ctx,
        sync::Report::Pushed {
            cal: 901,
            results: vec![sync::PushResult::Saved {
                sent: gone,
                uid: "g".into(),
                href: "gone".into(),
                etag: Some("2".into()),
            }],
        },
        0.0,
    );
    assert_eq!(
        app.data.outbox,
        vec![PendingDelete {
            calendar: 901,
            href: "gone".into(),
            etag: Some("2".into())
        }]
    );
    assert!(app.outbox_changed.is_some());

    // deletions leave the outbox either way
    app.data.outbox = vec![
        PendingDelete {
            calendar: 901,
            href: "a".into(),
            etag: None,
        },
        PendingDelete {
            calendar: 901,
            href: "b".into(),
            etag: None,
        },
    ];
    app.take_report(
        &ctx,
        sync::Report::Pushed {
            cal: 901,
            results: vec![
                sync::PushResult::Deleted { href: "a".into() },
                sync::PushResult::DeleteConflict { href: "b".into() },
            ],
        },
        0.0,
    );
    assert!(app.data.outbox.is_empty());
    // a failure keeps the event marked and shows on the calendar
    app.take_report(
        &ctx,
        sync::Report::Pushed {
            cal: 901,
            results: vec![sync::PushResult::Failed {
                error: sync::SyncError::RateLimited,
            }],
        },
        0.0,
    );
    assert!(app.data.calendar(901).unwrap().error.is_some() && app.data.event(500).unwrap().dirty);
}

#[test]
fn a_task_dragged_onto_the_calendar_keeps_its_note() {
    let ctx = egui::Context::default();
    let mut app = App::new(Some(PathBuf::from("unused.png")));
    app.data.tasks.push(Task {
        id: 7000,
        title: "Call".into(),
        notes: "Ask about the invoice".into(),
        ..Default::default()
    });
    app.schedule_task(&ctx, 7000, App::now());
    let block = app
        .data
        .events
        .iter()
        .find(|e| e.task_id == Some(7000))
        .unwrap()
        .clone();
    assert_eq!(block.notes, "Ask about the invoice");

    // the block window edits the task's note, and every block shows it
    app.edit_event(block.id);
    assert_eq!(
        app.editor.as_ref().unwrap().ev.notes,
        "Ask about the invoice"
    );
}

/// The person is told, and what was kept is one's own: the next save marks
/// nothing of it to send or to delete.
#[test]
fn unsent_work_of_a_vanished_list_and_calendar_is_kept_and_told() {
    let ctx = egui::Context::default();
    let mut app = synced_app();
    app.data.tasks.clear();
    app.data.lists.push(TaskList {
        id: 950,
        name: "Synced".into(),
        account: Some(900),
        remote_id: Some("https://x.example/dav/t/".into()),
        ..Default::default()
    });
    app.data.tasks.push(Task {
        id: 960,
        list: 950,
        title: "Sent".into(),
        uid: Some("a".into()),
        href: Some("https://x.example/dav/t/a.ics".into()),
        ..Default::default()
    });
    app.reshadow();
    app.data.task_mut(960).unwrap().title = "My task".into();
    app.data.event_mut(500).unwrap().title = "My event".into();
    app.commit();
    app.take_report(
        &ctx,
        sync::Report::Listed {
            account: 900,
            first: false,
            home: None,
            res: Ok(vec![]),
        },
        0.0,
    );
    app.reshadow();
    app.commit();
    let own = app.data.first_own_calendar();
    let (t, e) = (app.data.task(960).unwrap(), app.data.event(500).unwrap());
    assert_eq!((t.title.as_str(), t.list, t.dirty), ("My task", 0, false));
    assert_eq!(
        (e.title.as_str(), e.calendar, e.dirty),
        ("My event", own, false)
    );
    assert!(t.href.is_none() && e.href.is_none() && !e.remote);
    assert!(app.data.outbox.is_empty());
    let told = &app.toast.as_ref().unwrap().text;
    assert!(
        told.contains("1 event with unsent changes was kept in")
            && told.contains("1 task with unsent changes was kept in the Inbox."),
        "{told}"
    );
}

/// Signing in to GitHub again goes to the account there is: a second one
/// would bring every task a second time, without its plans.
#[test]
fn signing_in_to_github_again_keeps_the_account() {
    let ctx = egui::Context::default();
    let mut app = App::new(Some(PathBuf::from("unused.png")));
    app.data.accounts.retain(|a| !a.github);
    let tokens = |access: &str| sync::oauth::Tokens {
        access: access.into(),
        refresh: Some("ghr".into()),
        expires_in: 28800,
    };
    app.keep_github(&ctx, tokens("one"));
    let ids = |app: &App| -> Vec<u64> {
        let github = app.data.accounts.iter().filter(|a| a.github);
        github.map(|a| a.id).collect()
    };
    let first = ids(&app);
    assert_eq!(first.len(), 1);
    app.keep_github(&ctx, tokens("two"));
    assert_eq!(ids(&app), first);
    let cache = app.sync.tokens.lock().unwrap();
    assert_eq!(cache[&first[0]].0, "two", "the newest sign-in is used");
}

#[test]
fn closed_to_the_tray_a_change_goes_out_without_notifications_too() {
    if !crate::tray::CLOSES_TO_HIDE {
        return; // the hidden window goes on as one that shows
    }
    let mut app = synced_app();
    let ctx = egui::Context::default();
    app.data.prefs.notify.on = false;
    app.hidden = true;
    app.synced_on_start = true;
    app.last_auto_sync = -2.0 * SYNC_EVERY_S;
    app.poll_unseen(&ctx);
    assert!(app.last_auto_sync < 0.0, "nothing is fetched for nothing");

    // as from the command line
    app.data.event_mut(500).unwrap().title = "Renamed".into();
    app.commit();
    app.poll_unseen(&ctx);
    let at = app.outbox_changed.expect("not sent yet");
    assert!(at <= app.sync_time() + PUSH_AFTER_S);
    app.outbox_changed = Some(0.0); // that moment has come
    app.poll_unseen(&ctx);
    assert!(app.outbox_changed.is_none(), "sent");
    assert!(app.last_auto_sync < 0.0);
}

/// What a sync brings while the app is open, as the engine hands it over.
fn from_server(app: &mut App, change: impl FnOnce(&mut crate::model::Data)) {
    let before = app.data.clone();
    change(&mut app.data);
    app.commit_synced(&before);
}

#[test]
fn undo_leaves_what_a_sync_brought() {
    let ctx = egui::Context::default();
    let mut app = synced_app();
    let task = app.data.tasks[0].id;
    let done = app.data.tasks[0].done;
    app.act(Command::ToggleTask { id: task }).unwrap();
    from_server(&mut app, |d| {
        let mut e = d.event(500).unwrap().clone();
        e.id = d.new_id();
        e.title = "From a colleague".into();
        e.uid = Some("u2".into());
        e.href = Some("https://x.example/dav/c/u2.ics".into());
        d.events.push(e);
        d.event_mut(500).unwrap().title = "Renamed there".into();
    });
    app.do_undo(&ctx);
    assert_eq!(
        app.data.task(task).unwrap().done,
        done,
        "the step is undone"
    );
    assert!(app
        .data
        .events
        .iter()
        .any(|e| e.title == "From a colleague"));
    let e = app.data.event(500).unwrap();
    assert!(e.title == "Renamed there" && !e.dirty);
    assert!(app.data.outbox.is_empty(), "nothing is deleted there");
}

#[test]
fn undo_takes_back_an_edit_the_server_has_taken() {
    let ctx = egui::Context::default();
    let mut app = synced_app();
    app.snapshot();
    app.data.event_mut(500).unwrap().title = "Mine".into();
    app.commit();
    from_server(&mut app, |d| {
        let e = d.event_mut(500).unwrap();
        e.dirty = false;
        e.etag = Some("\"2\"".into());
    });
    app.do_undo(&ctx);
    let e = app.data.event(500).unwrap();
    assert_eq!(e.title, "Synced");
    assert!(e.dirty, "sent again");
    assert_eq!(
        e.etag.as_deref(),
        Some("\"2\""),
        "over the version there now"
    );
    assert!(app.data.outbox.is_empty());
}

#[test]
fn undo_of_a_new_event_the_server_has_deletes_it_there() {
    let ctx = egui::Context::default();
    let mut app = synced_app();
    app.snapshot();
    let id = app.data.new_id();
    app.data.events.push(Event {
        id,
        title: "New".into(),
        calendar: 901,
        ..Default::default()
    });
    app.commit();
    from_server(&mut app, |d| {
        let e = d.event_mut(id).unwrap();
        e.dirty = false;
        e.href = Some("https://x.example/dav/c/new.ics".into());
    });
    app.do_undo(&ctx);
    assert!(app.data.event(id).is_none());
    assert_eq!(app.data.outbox.len(), 1);
    assert_ne!(app.data.new_id(), id, "its id is not given out again");
}

#[test]
fn an_event_deleted_and_brought_back_is_there_once() {
    let ctx = egui::Context::default();
    let mut app = synced_app();
    app.act(Command::DeleteEvent { id: 500 }).unwrap();
    assert_eq!(app.data.outbox.len(), 1);
    app.do_undo(&ctx);
    // the deletion was not sent yet, so there is nothing to say
    let e = app.data.event(500).unwrap();
    assert!(!e.dirty && e.href.is_some());
    assert!(app.data.outbox.is_empty());
}

#[test]
fn undo_leaves_settings_and_accounts() {
    let ctx = egui::Context::default();
    let mut app = synced_app();
    app.data.prefs.local_api = true;
    app.commit();
    let task = app.data.tasks[0].id;
    let done = app.data.tasks[0].done;
    app.act(Command::ToggleTask { id: task }).unwrap();
    app.act(Command::AddList { name: "Own".into() }).unwrap();
    // changed in the settings window, which takes no step
    app.data.prefs.ui_scale = 1.25;
    app.data.prefs.local_api = false;
    app.data
        .prefs
        .keybinds
        .insert("plan".into(), "Ctrl+P".into());
    app.data.calendars[0].name = "Renamed".into();
    app.commit();
    app.data.accounts.push(Account {
        id: 990,
        ..Default::default()
    });
    // not saved yet when undo comes
    app.data.prefs.theme = crate::model::Theme::Dark;
    app.do_undo(&ctx);
    app.do_undo(&ctx);
    assert!(app.undo.is_empty());
    assert_eq!(app.data.task(task).unwrap().done, done);
    assert!(!app.data.lists.iter().any(|l| l.name == "Own"));
    let p = &app.data.prefs;
    assert!(p.theme == crate::model::Theme::Dark && p.ui_scale == 1.25);
    assert!(!p.local_api && p.keybinds["plan"] == "Ctrl+P");
    assert_eq!(app.data.calendars[0].name, "Renamed");
    assert!(app.data.account(990).is_some());
}

#[test]
fn undo_leaves_the_focus_timer() {
    use katlendar_core::focus::FocusAction;
    let ctx = egui::Context::default();
    let mut app = synced_app();
    let task = app.data.tasks.iter().find(|t| !t.done).unwrap().id;
    let focus = |focus| Command::Focus { focus };
    app.act(Command::AddList { name: "Own".into() }).unwrap();
    app.act(focus(FocusAction::Start { task: Some(task) }))
        .unwrap();
    app.act(Command::AddList {
        name: "Other".into(),
    })
    .unwrap();
    app.act(focus(FocusAction::Pause)).unwrap();
    // a setting of the timer is no step either
    app.data.prefs.focus_work_min = 50;
    app.commit();
    let now = app.data.focus.clone();
    assert!(now.run.is_some());
    app.do_undo(&ctx);
    app.do_undo(&ctx);
    assert!(app.undo.is_empty(), "the timer made no step");
    assert!(app.data.lists.iter().all(|l| l.name != "Own"));
    assert!(app.data.focus == now, "it goes on");
    assert_eq!(app.data.prefs.focus_work_min, 50);
}

#[test]
fn undo_steps_come_back_one_by_one() {
    let ctx = egui::Context::default();
    let mut app = synced_app();
    for title in ["One", "Two", "Three"] {
        app.snapshot();
        app.data.event_mut(500).unwrap().title = title.into();
        app.commit();
    }
    for title in ["Two", "One", "Synced"] {
        app.do_undo(&ctx);
        assert_eq!(app.data.event(500).unwrap().title, title);
    }
}

#[test]
fn a_sync_during_a_drag_leaves_the_drag_one_step() {
    let ctx = egui::Context::default();
    let mut app = synced_app();
    let own = app.data.first_own_calendar();
    let start = App::now();
    app.data.events.push(Event {
        id: 600,
        title: "Dragged".into(),
        start,
        end: start + Duration::hours(1),
        calendar: own,
        ..Default::default()
    });
    app.commit();
    app.snapshot();
    app.data.event_mut(600).unwrap().start = start - Duration::hours(2);
    from_server(&mut app, |d| {
        d.event_mut(500).unwrap().title = "Renamed there".into()
    });
    app.data.event_mut(600).unwrap().start = start - Duration::hours(3);
    app.commit();
    app.do_undo(&ctx);
    assert_eq!(app.data.event(600).unwrap().start, start);
    assert_eq!(app.data.event(500).unwrap().title, "Renamed there");
}

#[test]
fn an_edit_saved_as_it_is_typed_is_one_step() {
    let ctx = egui::Context::default();
    let mut app = synced_app();
    let was = app.data.lists[0].name.clone();
    for (i, name) in ["G", "Ga", "Gar"].into_iter().enumerate() {
        if i == 0 {
            app.snapshot();
        } else {
            app.same_step();
        }
        app.data.lists[0].name = name.into();
        app.commit();
    }
    app.do_undo(&ctx);
    assert_eq!(app.data.lists[0].name, was);
    assert!(app.undo.is_empty());
}

#[test]
fn undo_brings_back_no_spot_from_google() {
    let ctx = egui::Context::default();
    let mut app = synced_app();
    let day = chrono::NaiveDate::from_ymd_opt(2026, 11, 17).unwrap();
    // a data file from before spots from Google were let go
    let mut old = app.data.clone();
    old.event_mut(500).unwrap().place = Some(crate::model::Place {
        text: "Corner café".into(),
        geo: Some((48.8566, 2.3522)),
        google_id: Some("PID".into()),
        geo_from_google: Some(day),
    });
    app.data = crate::model::Data::from_json(&serde_json::to_string(&old).unwrap()).unwrap();
    app.commit();
    app.snapshot();
    app.data.event_mut(500).unwrap().place = None;
    app.commit();
    from_server(&mut app, |d| {
        d.event_mut(500).unwrap().title = "Renamed there".into();
    });
    app.do_undo(&ctx);
    let e = app.data.event(500).unwrap();
    assert_eq!(e.title, "Renamed there");
    let p = e.place.as_ref().unwrap();
    assert_eq!((p.google_id.as_deref(), p.geo), (Some("PID"), None));
}

/// Started over with an empty calendar, nothing tells a server to delete
/// what is no longer here, and a calendar signed in to again fills up.
#[test]
fn an_empty_start_after_an_unreadable_file_deletes_nothing_on_a_server() {
    let ctx = egui::Context::default();
    let mut app = synced_app();
    let old = std::mem::replace(&mut app.data, crate::model::Data::blank());
    app.synced_on_start = false;
    app.poll_sync(&ctx);
    app.commit();
    assert!(app.data.outbox.is_empty() && app.outbox_changed.is_none());
    let ids: Vec<u64> = old.accounts.iter().map(|a| a.id).collect();
    let id = app.data.new_id();
    assert!(!ids.contains(&id), "its password is kept under a new name");
}

/// Whatever failed is named, with why and since when, until it works again.
#[test]
fn what_is_not_synced_is_named_until_it_is() {
    let mut app = synced_app();
    let time = 0.0;
    let ctx = egui::Context::default();
    app.data.account_mut(900).unwrap().home = Some("https://x.example/dav/".into());
    let name = app.data.account(900).unwrap().label();
    app.data.calendars.push(Calendar {
        id: 950,
        name: "Holidays".into(),
        url: Some("https://y.example/h.ics".into()),
        visible: true,
        last_sync: Some("Tue, Nov 10, 18:00".into()),
        ..Default::default()
    });
    assert!(app.sync_trouble_lines().is_empty());
    let down = || sync::SyncError::Network("io: failed to lookup address".into());
    let feed = |res| sync::Report::Pulled { cal: 950, res };
    app.take_report(&ctx, feed(Err(down())), time);
    let said = app.toast.as_ref().unwrap().text.clone();
    assert!(
        said.starts_with("Holidays: ") && !said.contains("io:"),
        "{said}"
    );
    let listed = sync::Report::Listed {
        account: 900,
        first: false,
        home: None,
        res: Err(down()),
    };
    app.take_report(&ctx, listed, time);
    let why = "Could not reach the server. Is this computer online?";
    assert_eq!(
        app.sync_trouble_lines(),
        [
            format!("{name}: {why} Never updated so far."),
            format!("Holidays: {why} Last updated Tue, Nov 10, 18:00."),
        ]
    );
    // a calendar of the account says no more than the account does
    app.data.calendar_mut(901).unwrap().error = Some("Broken".into());
    assert_eq!(app.sync_trouble_lines().len(), 2);
    app.take_report(&ctx, feed(Ok(Default::default())), time);
    app.data.account_mut(900).unwrap().error = None;
    let left = app.sync_trouble_lines();
    assert!(left.len() == 1 && left[0].contains("Broken"), "{left:?}");
    app.data.calendar_mut(901).unwrap().error = None;
    assert!(app.sync_trouble_lines().is_empty());
}
