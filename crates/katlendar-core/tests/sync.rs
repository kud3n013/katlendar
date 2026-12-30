//! Syncing the way a command line would: no window, no threads. The server
//! is a feed served from this test, or reports made up in it.

use chrono::{Duration, NaiveDate, NaiveDateTime};
use katlendar_core::model::*;
use katlendar_core::sync::{self, Report, SyncEngine, Taken};
use std::io::{Read, Write};

fn now() -> NaiveDateTime {
    NaiveDate::from_ymd_opt(2026, 11, 11)
        .unwrap()
        .and_hms_opt(9, 30, 0)
        .unwrap()
}

/// Sample data with nothing synced in it.
fn data() -> Data {
    let mut d = Data::sample(now().date());
    d.accounts.clear();
    d.calendars
        .retain(|c| c.url.is_none() && c.account.is_none());
    d
}

/// Serves `body` once over HTTP on a free local port; returns its address.
fn serve_once(body: &'static str) -> String {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/team.ics", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        let (mut s, _) = listener.accept().unwrap();
        let mut buf = [0u8; 4096];
        let _ = s.read(&mut buf);
        let head = format!("HTTP/1.1 200 OK\r\nContent-Type: text/calendar\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
        s.write_all(head.as_bytes()).unwrap();
        s.write_all(body.as_bytes()).unwrap();
    });
    url
}

const FEED: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nX-WR-CALNAME:Team\r\nBEGIN:VEVENT\r\nUID:standup@x\r\nDTSTART:20261112T090000\r\nDTEND:20261112T093000\r\nSUMMARY:Stand-up\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

#[test]
fn a_feed_is_read_and_a_failure_waits_longer_each_time() {
    let mut d = data();
    let url = serve_once(FEED);
    let cal = d.new_id();
    d.calendars.push(Calendar {
        id: cal,
        name: katlendar_core::ics::default_name(&url),
        url: Some(url),
        visible: true,
        ..Default::default()
    });

    let mut engine = SyncEngine::default();
    let taken = engine.sync_now(&mut d, now());
    assert_eq!(
        taken,
        vec![Taken::FeedPulled {
            name: "Team".into(),
            count: 1
        }],
        "a feed that names itself is renamed"
    );
    assert_eq!(taken[0].message().as_deref(), Some("Team: 1 event"));
    assert!(d
        .events
        .iter()
        .any(|e| e.calendar == cal && e.title == "Stand-up"));
    assert_eq!(
        d.calendar(cal).unwrap().last_sync.as_deref(),
        Some("Wed, Nov 11, 09:30")
    );
    assert!(engine.syncing.is_empty());

    // a failure shows on the calendar and puts off the next automatic try
    let job = engine.feed(&d, cal, now()).unwrap();
    assert!(
        engine.feed(&d, cal, now()).is_none(),
        "not read twice at once"
    );
    drop(job);
    let failed = engine.take(
        &mut d,
        Report::Pulled {
            cal,
            res: Err(sync::SyncError::Network("down".into())),
        },
        now(),
        100.0,
    );
    assert!(matches!(&failed, Taken::FeedFailed { name, .. } if name == "Team"));
    assert!(d.calendar(cal).unwrap().error.is_some());
    assert_eq!(engine.due(&d, 100.0).0, Vec::<u64>::new());
    assert_eq!(engine.due(&d, 100.0 + SYNC_EVERY_S * 2.0).0, vec![cal]);
    engine.take(
        &mut d,
        Report::Pulled {
            cal,
            res: Err(sync::SyncError::RateLimited),
        },
        now(),
        200.0,
    );
    assert_eq!(
        engine.backoff[&cal],
        (2, 200.0 + SYNC_EVERY_S * 4.0),
        "twice as long"
    );

    // what is gone meanwhile is let be
    d.calendars.retain(|c| c.id != cal);
    assert_eq!(
        engine.take(
            &mut d,
            Report::Pulled {
                cal,
                res: Ok(Default::default())
            },
            now(),
            0.0
        ),
        Taken::Gone
    );
}

#[test]
fn an_accounts_calendars_and_lists_follow_the_server() {
    let mut d = data();
    let account = d.new_id();
    d.accounts.push(Account {
        id: account,
        server: "https://dav.example/".into(),
        username: "me".into(),
        ..Default::default()
    });
    let remote = |id: &str, events: bool, tasks: bool| sync::RemoteCalendar {
        id: id.into(),
        name: id.into(),
        events,
        tasks,
        ..Default::default()
    };
    let mut engine = SyncEngine::default();
    engine.syncing.insert(account);

    let list = vec![
        remote("work", true, false),
        remote("chores", false, true),
        remote("both", true, true),
    ];
    let taken = engine.take(
        &mut d,
        Report::Listed {
            account,
            first: true,
            home: Some("https://dav.example/me/".into()),
            res: Ok(list),
        },
        now(),
        0.0,
    );
    assert_eq!(
        taken,
        Taken::Listed {
            account,
            first: true,
            count: 3,
            tasks: false,
            kept: Default::default(),
        }
    );
    assert_eq!(taken.message().as_deref(), Some("Connected: 3 calendars"));
    assert!(engine.syncing.is_empty());
    let mine = |d: &Data| {
        d.calendars
            .iter()
            .filter(|c| c.account == Some(account))
            .map(|c| c.name.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(mine(&d), vec!["work", "both"]);
    let both = d.calendars.iter().find(|c| c.name == "both").unwrap().id;
    assert!(
        d.lists.iter().any(|l| l.name == "chores"),
        "a collection of only tasks is a list"
    );
    assert!(
        !d.calendar_tasks_on(both),
        "a calendar's tasks come in only when asked"
    );
    assert_eq!(
        d.account(account).unwrap().home.as_deref(),
        Some("https://dav.example/me/")
    );

    // gone on the server: gone here
    let taken = engine.take(
        &mut d,
        Report::Listed {
            account,
            first: false,
            home: None,
            res: Ok(vec![remote("both", true, true)]),
        },
        now(),
        0.0,
    );
    assert_eq!(taken.message(), None);
    assert_eq!(mine(&d), vec!["both"]);
    assert!(d.lists.iter().all(|l| l.account != Some(account)));

    // a failed first sign-in keeps nothing and says why
    let other = d.new_id();
    d.accounts.push(Account {
        id: other,
        todoist: true,
        ..Default::default()
    });
    let taken = engine.take(
        &mut d,
        Report::Listed {
            account: other,
            first: true,
            home: None,
            res: Err(sync::SyncError::Auth),
        },
        now(),
        0.0,
    );
    assert!(
        matches!(&taken, Taken::SignInFailed { tasks: true, error, .. } if error.contains("Todoist"))
    );
    assert!(d.account(other).is_none());
    // ClickUp likewise, and its refusal says where the personal token is
    let other = d.new_id();
    d.accounts.push(Account {
        id: other,
        clickup: true,
        ..Default::default()
    });
    let taken = engine.take(
        &mut d,
        Report::Listed {
            account: other,
            first: true,
            home: None,
            res: Err(sync::SyncError::Auth),
        },
        now(),
        0.0,
    );
    assert!(
        matches!(&taken, Taken::SignInFailed { tasks: true, error, .. }
            if error.contains("ClickUp") && error.contains("Settings > Apps"))
    );
    assert!(d.account(other).is_none());
    // a later failure is kept on the account, and waits
    engine.take(
        &mut d,
        Report::Listed {
            account,
            first: false,
            home: None,
            res: Err(sync::SyncError::Auth),
        },
        now(),
        0.0,
    );
    assert!(d.account(account).unwrap().error.is_some());
    assert!(engine.due(&d, 1.0).1.is_empty());
}

#[test]
fn a_task_service_says_it_connected_task_lists() {
    let mut d = data();
    let account = d.new_id();
    d.accounts.push(Account {
        id: account,
        server: sync::clickup::API.into(),
        username: "ClickUp".into(),
        clickup: true,
        ..Default::default()
    });
    let list = |id: &str| sync::RemoteCalendar {
        id: id.into(),
        name: id.into(),
        tasks: true,
        events: false,
        ..Default::default()
    };
    let mut engine = SyncEngine::default();
    let taken = engine.take(
        &mut d,
        Report::Listed {
            account,
            first: true,
            home: Some(sync::clickup::API.into()),
            res: Ok(vec![list("Work / Launch"), list("Home / Errands")]),
        },
        now(),
        0.0,
    );
    assert_eq!(
        taken,
        Taken::Listed {
            account,
            first: true,
            count: 2,
            tasks: true,
            kept: Default::default(),
        }
    );
    assert_eq!(taken.message().as_deref(), Some("Connected: 2 task lists"));
    assert_eq!(
        d.lists
            .iter()
            .filter(|l| l.account == Some(account))
            .count(),
        2,
        "each List is a task list"
    );
    assert!(d.calendars.iter().all(|c| c.account != Some(account)));
    // one reads as one
    let one = Taken::Listed {
        account,
        first: true,
        count: 1,
        tasks: true,
        kept: Default::default(),
    };
    assert_eq!(one.message().as_deref(), Some("Connected: 1 task list"));
    // a later failure says what to do about the token
    engine.take(
        &mut d,
        Report::Listed {
            account,
            first: false,
            home: None,
            res: Err(sync::SyncError::Auth),
        },
        now(),
        0.0,
    );
    let error = d
        .account(account)
        .unwrap()
        .error
        .clone()
        .unwrap_or_default();
    assert!(
        error.starts_with("ClickUp refused the API token"),
        "{error}"
    );
}

#[test]
fn a_conflict_keeps_the_edit_as_a_copy_and_a_lost_write_is_undone() {
    let mut d = data();
    let account = d.new_id();
    d.accounts.push(Account {
        id: account,
        ..Default::default()
    });
    let cal = d.new_id();
    d.calendars.push(Calendar {
        id: cal,
        name: "Synced".into(),
        visible: true,
        account: Some(account),
        remote_id: Some("c".into()),
        ..Default::default()
    });
    let ev = d.new_id();
    d.events.push(Event {
        id: ev,
        title: "Mine".into(),
        start: now(),
        end: now() + Duration::hours(1),
        calendar: cal,
        remote: true,
        dirty: true,
        href: Some("e.ics".into()),
        ..Default::default()
    });
    let mut engine = SyncEngine::default();

    let before = d.events.len();
    let taken = engine.take(
        &mut d,
        Report::Pushed {
            cal,
            results: vec![sync::PushResult::Conflict { event: ev }],
        },
        now(),
        0.0,
    );
    let own = d.calendar(d.first_own_calendar()).unwrap().name.clone();
    assert!(matches!(
        &taken,
        Taken::Pushed {
            conflicts: 1,
            outbox_changed: false,
            ..
        }
    ));
    assert!(taken.message().unwrap().contains(&own));
    assert_eq!(d.events.len(), before + 1);
    assert!(!d.event(ev).unwrap().dirty, "the server's copy may come in");

    // written while it was deleted here: the server's copy goes too
    let mut gone = d.event(ev).unwrap().clone();
    gone.id = 9_999_999;
    let taken = engine.take(
        &mut d,
        Report::Pushed {
            cal,
            results: vec![sync::PushResult::Saved {
                sent: gone,
                uid: "g".into(),
                href: "g.ics".into(),
                etag: Some("1".into()),
            }],
        },
        now(),
        0.0,
    );
    assert!(matches!(
        taken,
        Taken::Pushed {
            outbox_changed: true,
            ..
        }
    ));
    assert_eq!(
        d.outbox,
        vec![PendingDelete {
            calendar: cal,
            href: "g.ics".into(),
            etag: Some("1".into())
        }]
    );

    // a failure shows on the calendar and says it will be tried again
    let taken = engine.take(
        &mut d,
        Report::Pushed {
            cal,
            results: vec![sync::PushResult::Failed {
                error: sync::SyncError::RateLimited,
            }],
        },
        now(),
        0.0,
    );
    assert!(taken
        .message()
        .unwrap()
        .starts_with("A change could not be sent"));
    assert!(d.calendar(cal).unwrap().error.is_some());
}

#[test]
fn a_saved_task_keeps_the_servers_copy_while_it_is_edited_again() {
    let mut d = data();
    let account = d.new_id();
    d.accounts.push(Account {
        id: account,
        clickup: true,
        ..Default::default()
    });
    let list = d.new_id();
    d.lists.push(TaskList {
        id: list,
        name: "Launch".into(),
        account: Some(account),
        remote_id: Some("901".into()),
        ..Default::default()
    });
    let t = d.new_id();
    d.tasks.push(Task {
        id: t,
        title: "Ship".into(),
        list,
        uid: Some("abc".into()),
        href: Some("abc".into()),
        raw: Some(r#"{"date_updated":"1"}"#.into()),
        dirty: true,
        ..Default::default()
    });
    let sent = d.task(t).unwrap().clone();
    // edited again here while the write was on its way
    d.task_mut(t).unwrap().title = "Ship it".into();
    let mut engine = SyncEngine::default();
    engine.take(
        &mut d,
        Report::Pushed {
            cal: list,
            results: vec![sync::PushResult::TaskSaved {
                sent: Task {
                    raw: Some(r#"{"date_updated":"2"}"#.into()),
                    ..sent
                },
                uid: "abc".into(),
                href: "abc".into(),
                etag: None,
            }],
        },
        now(),
        0.0,
    );
    let task = d.task(t).unwrap();
    assert!(task.dirty, "the second edit is still to be sent");
    assert_eq!(task.title, "Ship it");
    // the next write is compared with what the first one left on the
    // server, not with the copy read before it
    assert_eq!(task.raw.as_deref(), Some(r#"{"date_updated":"2"}"#));
}

#[test]
fn a_refused_reply_leaves_lists_and_tasks_alone() {
    // a provider that cannot read the service's answer (a captive portal's
    // HTML, a cut-off body, `{}`) reports an error; taking that error in
    // must not drop a list or a task, unsent ones included
    let mut d = data();
    let account = d.new_id();
    d.accounts.push(Account {
        id: account,
        server: sync::clickup::API.into(),
        username: "ClickUp".into(),
        clickup: true,
        ..Default::default()
    });
    let mut engine = SyncEngine::default();
    engine.take(
        &mut d,
        Report::Listed {
            account,
            first: true,
            home: Some(sync::clickup::API.into()),
            res: Ok(vec![sync::RemoteCalendar {
                id: "L1".into(),
                name: "Errands".into(),
                tasks: true,
                events: false,
                ..Default::default()
            }]),
        },
        now(),
        0.0,
    );
    let list = d
        .lists
        .iter()
        .find(|l| l.account == Some(account))
        .unwrap()
        .id;
    let task = d.new_id();
    d.tasks.push(Task {
        id: task,
        title: "Not sent yet".into(),
        list,
        ..Default::default()
    });
    let before = (d.lists.len(), d.tasks.len());
    fn unread<T>() -> Result<T, sync::SyncError> {
        Err(sync::SyncError::Other(
            "ClickUp's answer could not be read.".into(),
        ))
    }
    engine.take(
        &mut d,
        Report::Listed {
            account,
            first: false,
            home: None,
            res: unread(),
        },
        now(),
        0.0,
    );
    engine.take(
        &mut d,
        Report::PulledTasks {
            list,
            res: unread(),
        },
        now(),
        0.0,
    );
    assert_eq!((d.lists.len(), d.tasks.len()), before);
    assert!(d.tasks.iter().any(|t| t.id == task && t.list == list));
    assert!(d
        .lists
        .iter()
        .find(|l| l.id == list)
        .unwrap()
        .error
        .is_some());
}

/// A calendar synced by a copy of the app that didn't read reminders yet
/// is read whole once, so the events kept from then get theirs. An edit
/// waiting here and what the person set on an event stay.
#[test]
fn reminders_of_events_kept_from_before_come_in_once() {
    use std::sync::{Arc, Mutex};
    struct Server(Arc<Mutex<Vec<Option<String>>>>);
    impl sync::Provider for Server {
        fn list_calendars(&mut self) -> Result<Vec<sync::RemoteCalendar>, sync::SyncError> {
            Ok(vec![sync::RemoteCalendar {
                id: "work".into(),
                name: "Work".into(),
                ctag: Some("7".into()),
                events: true,
                ..Default::default()
            }])
        }
        fn pull(
            &mut self,
            cal: &sync::RemoteCalendar,
            state: Option<&str>,
            now: NaiveDateTime,
        ) -> Result<sync::Delta, sync::SyncError> {
            self.0.lock().unwrap().push(state.map(str::to_string));
            assert_eq!(cal.ctag.is_some(), state.is_some());
            let start = now + Duration::days(1);
            let event = katlendar_core::ics::FeedEvent {
                title: "Review".into(),
                start,
                end: start + Duration::hours(1),
                all_day: false,
                notes: String::new(),
                place: None,
                uid: "r1".into(),
                recurrence_id: None,
                href: Some("/work/r1".into()),
                etag: Some("1".into()),
                alarms: vec![30],
            };
            Ok(sync::Delta {
                full: state.is_none(),
                upserts: state.is_none().then_some(event).into_iter().collect(),
                state: Some("s8".into()),
                ctag: Some("7".into()),
                ..Default::default()
            })
        }
    }
    let mut d = data();
    d.events.clear();
    let (account, cal, event) = (d.new_id(), d.new_id(), d.new_id());
    d.accounts.push(Account {
        id: account,
        ..Default::default()
    });
    d.calendars.push(Calendar {
        id: cal,
        name: "Work".into(),
        visible: true,
        account: Some(account),
        remote_id: Some("work".into()),
        sync_state: Some("s7".into()),
        ctag: Some("7".into()),
        ..Default::default()
    });
    d.events.push(Event {
        id: event,
        title: "Review".into(),
        start: now() + Duration::days(1),
        end: now() + Duration::days(1) + Duration::hours(1),
        calendar: cal,
        remote: true,
        uid: Some("r1".into()),
        side_notes: "my own".into(),
        ..Default::default()
    });
    let asked = Arc::new(Mutex::new(vec![]));
    let log = asked.clone();
    let mut engine = SyncEngine {
        connect: Some(Arc::new(move |_| Ok(Box::new(Server(log.clone()))))),
        ..Default::default()
    };
    engine.sync_now(&mut d, now());
    engine.sync_now(&mut d, now());
    assert_eq!(*asked.lock().unwrap(), [None, Some("s8".to_string())]);
    let e = d.event(event).expect("the same event, with its id");
    assert_eq!(
        (&e.alarms[..], e.side_notes.as_str()),
        (&[30][..], "my own")
    );
}

/// Asked to read everything again, the next pull of a calendar and of a
/// task list goes without what was kept of the last one. It stays asked
/// for through a pull that was under way and through one that failed.
#[test]
fn everything_is_read_again_when_asked() {
    use std::sync::{Arc, Mutex};
    #[derive(Default)]
    struct Log {
        asked: Vec<(String, bool)>,
        down: bool,
    }
    struct Server(Arc<Mutex<Log>>);
    impl Server {
        fn read(
            &self,
            cal: &sync::RemoteCalendar,
            state: Option<&str>,
        ) -> Result<sync::Delta, sync::SyncError> {
            let mut log = self.0.lock().unwrap();
            let whole = (state, &cal.ctag, &cal.labels_state) == (None, &None, &None);
            log.asked.push((cal.id.clone(), whole));
            if log.down {
                return Err(sync::SyncError::Other("down".into()));
            }
            Ok(sync::Delta {
                full: state.is_none(),
                state: Some("s".into()),
                ctag: Some("7".into()),
                ..Default::default()
            })
        }
    }
    impl sync::Provider for Server {
        fn list_calendars(&mut self) -> Result<Vec<sync::RemoteCalendar>, sync::SyncError> {
            let named = |id: &str, tasks: bool| sync::RemoteCalendar {
                id: id.into(),
                name: id.into(),
                events: !tasks,
                tasks,
                ..Default::default()
            };
            Ok(vec![named("work", false), named("todo", true)])
        }
        fn pull(
            &mut self,
            cal: &sync::RemoteCalendar,
            state: Option<&str>,
            _now: NaiveDateTime,
        ) -> Result<sync::Delta, sync::SyncError> {
            self.read(cal, state)
        }
        fn pull_tasks(
            &mut self,
            cal: &sync::RemoteCalendar,
            state: Option<&str>,
            _now: NaiveDateTime,
        ) -> Result<sync::Delta, sync::SyncError> {
            self.read(cal, state)
        }
    }
    let mut d = data();
    let account = d.new_id();
    d.accounts.push(Account {
        id: account,
        ..Default::default()
    });
    let log = Arc::new(Mutex::new(Log::default()));
    let server = log.clone();
    let mut engine = SyncEngine {
        connect: Some(Arc::new(move |_| Ok(Box::new(Server(server.clone()))))),
        ..Default::default()
    };
    let asked = || std::mem::take(&mut log.lock().unwrap().asked);
    let both = |whole| [("work".to_string(), whole), ("todo".to_string(), whole)];

    engine.sync_now(&mut d, now());
    assert_eq!(asked(), both(true), "the first read");
    engine.sync_now(&mut d, now());
    assert_eq!(asked(), both(false));

    // asked for while a pull is on its way: that one is not it
    let under_way = engine.pull(&mut d, account, now()).unwrap();
    engine.read_again(&d);
    let reports = std::cell::RefCell::new(vec![]);
    under_way.run(&|r| reports.borrow_mut().push(r));
    for r in reports.into_inner() {
        engine.take(&mut d, r, now(), 0.0);
    }
    assert_eq!(asked(), both(false));
    // nor is one that fails
    log.lock().unwrap().down = true;
    engine.sync_now(&mut d, now());
    log.lock().unwrap().down = false;
    assert_eq!(asked(), both(true));
    engine.sync_now(&mut d, now());
    assert_eq!(asked(), both(true));
    // once it worked, only what changed is asked for again
    engine.sync_now(&mut d, now());
    assert_eq!(asked(), both(false));
}
