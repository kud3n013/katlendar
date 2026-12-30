use super::*;
use chrono_tz::{America::New_York, Europe::Amsterdam, Tz};

fn day(y: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, d).unwrap()
}
fn t(d: u32, h: u32, min: u32) -> NaiveDateTime {
    day(2026, 11, d).and_hms_opt(h, min, 0).unwrap()
}
fn at(local: NaiveDateTime) -> DateTime<Tz> {
    Amsterdam.from_local_datetime(&local).earliest().unwrap()
}

/// Two calendars, "Work" (1) and "Private" (2), and a list "Home" (5).
fn data() -> Data {
    let cal = |id, name: &str| Calendar {
        id,
        name: name.into(),
        visible: true,
        ..Default::default()
    };
    Data {
        events: vec![],
        tasks: vec![],
        calendars: vec![cal(1, "Work"), cal(2, "Private")],
        lists: vec![TaskList {
            id: 5,
            name: "Home".into(),
            ..Default::default()
        }],
        frames: vec![],
        accounts: vec![],
        outbox: vec![],
        dropped: vec![],
        prefs: Prefs::default(),
        focus: Default::default(),
        next_id: 100,
        examples: false,
    }
}
fn event(id: u64, title: &str, start: NaiveDateTime) -> Event {
    Event {
        id,
        title: title.into(),
        start,
        end: start + Duration::hours(1),
        calendar: 1,
        ..Default::default()
    }
}
fn task(id: u64, title: &str, due: Option<NaiveDate>) -> Task {
    Task {
        id,
        title: title.into(),
        due,
        ..Default::default()
    }
}
/// Reminders of an app that was last awake at `last`.
fn awake(d: &Data, last: NaiveDateTime) -> Reminders {
    let mut r = Reminders::default();
    assert!(r.check(d, &at(last)).is_empty(), "the first look is quiet");
    r
}
fn titles(v: &[Reminder]) -> Vec<&str> {
    v.iter().map(|r| r.title.as_str()).collect()
}

#[test]
fn an_event_reminds_once_before_it_starts() {
    let mut d = data();
    d.events.push(event(10, "Dentist", t(16, 14, 0)));
    let mut r = awake(&d, t(16, 9, 0));
    assert_eq!(
        r.next(&d, &at(t(16, 9, 0))),
        Some(at(t(16, 13, 50)).to_utc())
    );
    assert!(r.check(&d, &at(t(16, 13, 49))).is_empty());
    let v = r.check(&d, &at(t(16, 13, 50)));
    assert_eq!(titles(&v), ["Dentist"]);
    assert_eq!(v[0].body, "Starts at 14:00");
    assert_eq!(v[0].task, None);
    assert!(r.check(&d, &at(t(16, 13, 50))).is_empty());
    assert!(r.check(&d, &at(t(16, 14, 30))).is_empty());
    assert_eq!(r.next(&d, &at(t(16, 13, 51))), None);
}

#[test]
fn lead_times_are_set_for_all_and_per_calendar() {
    let mut d = data();
    d.events.push(event(10, "Work thing", t(16, 14, 0)));
    d.events.push(Event {
        calendar: 2,
        ..event(11, "Private thing", t(16, 14, 0))
    });
    d.prefs.notify.event_before = Some(30);
    d.prefs.notify.calendars.push(NotifyFor {
        id: 2,
        on: true,
        before: Lead::Min(0),
    });
    let mut r = awake(&d, t(16, 9, 0));
    assert_eq!(titles(&r.check(&d, &at(t(16, 13, 30)))), ["Work thing"]);
    assert_eq!(titles(&r.check(&d, &at(t(16, 14, 0)))), ["Private thing"]);
    // a day before keeps the clock time
    d.events.push(event(12, "Far", t(18, 14, 0)));
    d.prefs.notify.event_before = Some(1440);
    let v = r.check(&d, &at(t(17, 14, 0)));
    assert_eq!(titles(&v), ["Far"]);
    assert_eq!(v[0].body, "Starts tomorrow at 14:00");
}

#[test]
fn no_lead_time_is_no_reminder() {
    let mut d = data();
    d.events.push(event(10, "Quiet", t(16, 14, 0)));
    d.prefs.notify.event_before = None;
    let mut r = awake(&d, t(16, 9, 0));
    assert!(r.check(&d, &at(t(16, 14, 1))).is_empty());
    d.events[0].start = t(16, 16, 0);
    d.events[0].end = t(16, 17, 0);
    d.prefs.notify.event_before = Some(10);
    d.prefs.notify.calendars.push(NotifyFor {
        id: 1,
        on: true,
        before: Lead::Never,
    });
    assert!(r.check(&d, &at(t(16, 16, 1))).is_empty());
}

#[test]
fn a_moved_event_reminds_at_its_new_time_and_takes_the_old_one_back() {
    let mut d = data();
    d.events.push(event(10, "Meeting", t(16, 14, 0)));
    let mut r = awake(&d, t(16, 9, 0));
    let shown = r.check(&d, &at(t(16, 13, 50)));
    let now = at(t(16, 13, 52));
    assert!(Reminders::holds(&d, &now, &shown[0].items));
    d.events[0].start = t(16, 16, 0);
    d.events[0].end = t(16, 17, 0);
    assert!(!Reminders::holds(&d, &now, &shown[0].items));
    assert!(r.check(&d, &now).is_empty());
    assert_eq!(titles(&r.check(&d, &at(t(16, 15, 50)))), ["Meeting"]);
}

#[test]
fn a_moved_event_never_reminds_at_its_old_time() {
    let mut d = data();
    d.events.push(event(10, "Meeting", t(16, 14, 0)));
    let mut r = awake(&d, t(16, 9, 0));
    d.events[0].start = t(16, 16, 0);
    d.events[0].end = t(16, 17, 0);
    assert!(r.check(&d, &at(t(16, 13, 50))).is_empty());
}

#[test]
fn a_deleted_event_is_silent_and_its_notification_goes() {
    let mut d = data();
    d.events.push(event(10, "Meeting", t(16, 14, 0)));
    let mut r = awake(&d, t(16, 9, 0));
    let shown = r.check(&d, &at(t(16, 13, 50)));
    d.events.clear();
    let now = at(t(16, 13, 51));
    assert!(!Reminders::holds(&d, &now, &shown[0].items));
    r.snooze(&shown[0].items, 10, &now);
    assert!(r.check(&d, &at(t(16, 14, 1))).is_empty());
}

fn feed(uid: &str, title: &str, start: NaiveDateTime, alarms: Vec<i64>) -> crate::ics::FeedEvent {
    crate::ics::FeedEvent {
        title: title.into(),
        start,
        end: start + Duration::hours(1),
        all_day: false,
        notes: String::new(),
        place: None,
        uid: uid.into(),
        recurrence_id: None,
        href: None,
        etag: None,
        alarms,
    }
}

#[test]
fn synced_again_an_event_does_not_remind_again() {
    let mut d = data();
    let sent = || vec![feed("u1", "Stand-up", t(16, 14, 0), vec![])];
    d.apply_full(1, sent());
    let mut r = awake(&d, t(16, 9, 0));
    assert_eq!(r.check(&d, &at(t(16, 13, 50))).len(), 1);
    d.apply_full(1, sent());
    assert!(r.check(&d, &at(t(16, 13, 51))).is_empty());
    // the calendar taken away and added again: the event has a new id
    d.events.clear();
    d.apply_full(1, sent());
    assert_ne!(d.events[0].id, 100);
    assert!(r.check(&d, &at(t(16, 13, 52))).is_empty());
}

#[test]
fn reminders_set_on_an_event_replace_the_lead_time() {
    let mut d = data();
    d.apply_full(1, vec![feed("u1", "Flight", t(16, 14, 0), vec![120, 30])]);
    let mut r = awake(&d, t(16, 9, 0));
    assert_eq!(titles(&r.check(&d, &at(t(16, 12, 0)))), ["Flight"]);
    assert_eq!(titles(&r.check(&d, &at(t(16, 13, 30)))), ["Flight"]);
    assert!(r.check(&d, &at(t(16, 13, 55))).is_empty());
    // switched off, the usual lead time counts
    d.prefs.notify.event_alarms = false;
    let mut r = awake(&d, t(16, 9, 0));
    assert!(r.check(&d, &at(t(16, 13, 30))).is_empty());
    assert_eq!(r.check(&d, &at(t(16, 13, 50))).len(), 1);
}

#[test]
fn several_missed_times_of_one_event_come_once() {
    let mut d = data();
    d.apply_full(
        1,
        vec![feed("u1", "Flight", t(16, 14, 0), vec![120, 60, 30])],
    );
    let mut r = awake(&d, t(16, 9, 0));
    assert_eq!(r.check(&d, &at(t(16, 13, 40))).len(), 1);
    assert!(r.check(&d, &at(t(16, 13, 41))).is_empty());
}

#[test]
fn an_invitation_that_comes_in_late_still_reminds_once() {
    let mut d = data();
    let mut r = awake(&d, t(16, 9, 0));
    r.check(&d, &at(t(16, 13, 54)));
    d.apply_full(
        1,
        vec![
            feed("u1", "Quick call", t(16, 14, 0), vec![]),
            // its reminder was yesterday, and it is hours away
            feed("u2", "Later", t(16, 20, 0), vec![1440]),
        ],
    );
    assert_eq!(titles(&r.check(&d, &at(t(16, 13, 55)))), ["Quick call"]);
    assert!(r.check(&d, &at(t(16, 13, 56))).is_empty());
}

#[test]
fn one_made_here_after_its_time_stays_quiet() {
    let mut d = data();
    let mut r = awake(&d, t(16, 9, 0));
    r.check(&d, &at(t(16, 13, 54)));
    d.events.push(Event {
        dirty: true,
        remote: true,
        ..event(10, "Just made", t(16, 14, 0))
    });
    d.tasks
        .push(task(20, "Just made too", Some(day(2026, 11, 16))));
    assert!(r.check(&d, &at(t(16, 13, 55))).is_empty());
    // nor once it was sent to its server
    d.events[0].dirty = false;
    assert!(r.check(&d, &at(t(16, 13, 56))).is_empty());
}

#[test]
fn a_restart_does_not_repeat_what_was_shown() {
    let dir = std::env::temp_dir().join(format!("katlendar-reminders-{}", std::process::id()));
    let path = dir.join("reminders.json");
    let mut d = data();
    d.events.push(event(10, "Dentist", t(16, 14, 0)));
    d.tasks.push(task(20, "Taxes", Some(day(2026, 11, 16))));
    let mut r = Reminders::load(&path);
    assert!(r.check(&d, &at(t(16, 7, 0))).is_empty());
    assert_eq!(titles(&r.check(&d, &at(t(16, 8, 0)))), ["Taxes"]);
    let v = r.check(&d, &at(t(16, 13, 50)));
    assert_eq!(titles(&v), ["Dentist"]);
    r.save();
    let mut r = Reminders::load(&path);
    assert!(r.check(&d, &at(t(16, 13, 50))).is_empty());
    assert!(r.check(&d, &at(t(16, 13, 51))).is_empty());
    // a snooze lives through one too
    r.snooze(&v[0].items, 5, &at(t(16, 13, 51)));
    r.save();
    let mut r = Reminders::load(&path);
    assert_eq!(
        r.next(&d, &at(t(16, 13, 52))),
        Some(at(t(16, 13, 56)).to_utc())
    );
    assert_eq!(titles(&r.check(&d, &at(t(16, 13, 56)))), ["Dentist"]);
    assert!(r.check(&d, &at(t(16, 13, 57))).is_empty());
    // a broken file is a first run: nothing old comes up
    std::fs::write(&path, "{ no").unwrap();
    assert!(Reminders::load(&path)
        .check(&d, &at(t(16, 13, 58)))
        .is_empty());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn what_was_missed_comes_only_while_it_matters() {
    let mut d = data();
    d.events.push(event(10, "Over", t(16, 10, 0)));
    d.events.push(event(11, "Running", t(16, 13, 30)));
    d.tasks.push(task(20, "Old", Some(day(2026, 11, 10))));
    d.tasks.push(task(21, "Friday's", Some(day(2026, 11, 13))));
    let mut r = awake(&d, t(12, 18, 0));
    let v = r.check(&d, &at(t(16, 14, 0)));
    assert_eq!(titles(&v), ["Running", "Friday's"]);
    assert_eq!(v[0].body, "Started at 13:30");
    assert_eq!(v[1].body, "Was due Fri, Nov 13");
}

#[test]
fn many_at_once_are_one_notification() {
    let mut d = data();
    for i in 0..7 {
        d.events.push(event(10 + i, &format!("E{i}"), t(16, 14, 0)));
    }
    for i in 0..3 {
        d.tasks
            .push(task(30 + i, &format!("T{i}"), Some(day(2026, 11, 16))));
    }
    let mut r = awake(&d, t(15, 18, 0));
    let v = r.check(&d, &at(t(16, 14, 0)));
    assert_eq!(titles(&v), ["7 reminders", "3 tasks are due today"]);
    assert_eq!(
        v[0].body,
        "14:00 E0\n14:00 E1\n14:00 E2\n14:00 E3\n14:00 E4\nand 2 more"
    );
    assert_eq!(v[1].body, "T0\nT1\nT2");
    assert_eq!((v[0].items.len(), v[0].task), (7, None));
    // all of them are snoozed together
    r.snooze(&v[1].items, 10, &at(t(16, 14, 0)));
    d.tasks[1].done = true;
    let v = r.check(&d, &at(t(16, 14, 10)));
    assert_eq!(titles(&v), ["2 tasks are due today"]);
}

#[test]
fn each_day_of_a_repeating_event_reminds() {
    let text = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:r1\r\nSUMMARY:Stand-up\r\nDTSTART:20261116T090000\r\nDTEND:20261116T091500\r\nRRULE:FREQ=DAILY;COUNT=3\r\nBEGIN:VALARM\r\nACTION:DISPLAY\r\nTRIGGER:-PT5M\r\nEND:VALARM\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
    let mut d = data();
    let feed = crate::ics::parse(text, t(16, 0, 0)).unwrap().events;
    d.apply_full(1, feed);
    let mut r = awake(&d, t(15, 18, 0));
    for n in 16..19 {
        assert!(r.check(&d, &at(t(n, 8, 54))).is_empty());
        assert_eq!(r.check(&d, &at(t(n, 8, 55))).len(), 1, "day {n}");
    }
    assert!(r.check(&d, &at(t(19, 9, 0))).is_empty());
}

#[test]
fn whole_day_events_come_at_the_set_time() {
    let mut d = data();
    let whole = |id, title: &str, d: u32| Event {
        all_day: true,
        end: t(d + 1, 0, 0),
        ..event(id, title, t(d, 0, 0))
    };
    d.events.push(whole(10, "Birthday", 17));
    let mut r = awake(&d, t(16, 9, 0));
    assert!(r.check(&d, &at(t(17, 7, 59))).is_empty());
    let v = r.check(&d, &at(t(17, 8, 0)));
    assert_eq!(titles(&v), ["Birthday"]);
    assert_eq!(v[0].body, "All day, Tue, Nov 17");
    // the day before, at another time
    d.prefs.notify.all_day = AllDayOn::DayBefore;
    d.prefs.notify.day_at_min = 20 * 60;
    d.events.push(whole(11, "Trip", 19));
    d.events.push(whole(12, "Fair", 19));
    let v = r.check(&d, &at(t(18, 20, 0)));
    assert_eq!(titles(&v), ["2 all-day events"]);
    // with a reminder of its own: nine in the morning, from midnight on
    d.events.push(Event {
        alarms: vec![-9 * 60],
        ..whole(13, "Own", 20)
    });
    assert!(r.check(&d, &at(t(20, 8, 59))).is_empty());
    assert_eq!(titles(&r.check(&d, &at(t(20, 9, 0)))), ["Own"]);
    d.prefs.notify.all_day = AllDayOn::Never;
    d.events.push(whole(14, "Never", 21));
    assert!(r.check(&d, &at(t(21, 21, 0))).is_empty());
}

#[test]
fn ten_minutes_are_ten_minutes_when_the_clocks_change() {
    let on = |y, m, d, h, min| day(y, m, d).and_hms_opt(h, min, 0).unwrap();
    // 02:00 becomes 03:00 on 29 March 2026: ten to three is not there
    let mut d = data();
    d.events.push(event(10, "Early", on(2026, 3, 29, 3, 5)));
    let r = Reminders::default();
    let now = at(on(2026, 3, 28, 12, 0));
    let next = r.next(&d, &now).unwrap().with_timezone(&Amsterdam);
    assert_eq!(next.naive_local(), on(2026, 3, 29, 1, 55));
    // a day before keeps the clock time, though it is 23 hours
    d.events[0] = event(10, "Lunch", on(2026, 3, 29, 12, 0));
    d.prefs.notify.event_before = Some(1440);
    let next = r.next(&d, &at(on(2026, 3, 28, 9, 0))).unwrap();
    assert_eq!(
        next.with_timezone(&Amsterdam).naive_local(),
        on(2026, 3, 28, 12, 0)
    );
    // 03:00 becomes 02:00 on 25 October: 02:30 comes twice, and reminds
    // before the first
    d.events[0] = event(10, "Night", on(2026, 10, 25, 2, 30));
    d.prefs.notify.event_before = Some(10);
    let mut r = Reminders::default();
    r.check(&d, &at(on(2026, 10, 24, 12, 0)));
    let utc = |h, min| on(2026, 10, 25, h, min).and_utc().with_timezone(&Amsterdam);
    assert_eq!(r.check(&d, &utc(0, 20)).len(), 1);
    assert!(r.check(&d, &utc(1, 20)).is_empty(), "the second 02:20");
    // an event at a time that is skipped still reminds
    d.events[0] = event(10, "Lost hour", on(2027, 3, 28, 2, 30));
    let mut r = Reminders::default();
    r.check(&d, &at(on(2027, 3, 27, 12, 0)));
    assert_eq!(r.check(&d, &at(on(2027, 3, 28, 3, 20))).len(), 1);
}

#[test]
fn another_time_zone_does_not_repeat_a_reminder() {
    let mut d = data();
    d.apply_full(1, vec![feed("u1", "Call", t(16, 14, 0), vec![])]);
    let mut r = awake(&d, t(16, 9, 0));
    assert_eq!(r.check(&d, &at(t(16, 13, 50))).len(), 1);
    // the laptop's clock moves to New York, and a sync puts the event at
    // its time there: the same moment
    d.apply_full(1, vec![feed("u1", "Call", t(16, 8, 0), vec![])]);
    let now = at(t(16, 13, 51)).with_timezone(&New_York);
    assert!(r.check(&d, &now).is_empty());
}

#[test]
fn a_clock_set_back_repeats_nothing() {
    let mut d = data();
    d.events.push(event(10, "Dentist", t(16, 14, 0)));
    let mut r = awake(&d, t(16, 9, 0));
    assert_eq!(r.check(&d, &at(t(16, 13, 50))).len(), 1);
    assert!(r.check(&d, &at(t(16, 13, 0))).is_empty());
    assert!(r.check(&d, &at(t(16, 13, 50))).is_empty());
}

/// A task with a block at 14:00 on the 16th.
fn planned(d: &mut Data, list: u64) {
    d.tasks.push(Task {
        list,
        ..task(20, "Write report", None)
    });
    d.events.push(Event {
        task_id: Some(20),
        ..event(10, "Write report", t(16, 14, 0))
    });
}

#[test]
fn a_planned_task_reminds_by_its_lists_settings() {
    let mut d = data();
    planned(&mut d, 5);
    d.prefs.notify.event_before = None;
    d.prefs.notify.task_before = Some(5);
    let mut r = awake(&d, t(16, 9, 0));
    let v = r.check(&d, &at(t(16, 13, 55)));
    assert_eq!(titles(&v), ["Write report"]);
    assert_eq!(
        (v[0].body.as_str(), v[0].task),
        ("Planned for 14:00", Some(20))
    );
    d.prefs.notify.lists.push(NotifyFor {
        id: 5,
        on: true,
        before: Lead::Min(20),
    });
    let mut r = awake(&d, t(16, 9, 0));
    assert_eq!(r.check(&d, &at(t(16, 13, 40))).len(), 1);
    d.prefs.notify.lists[0].on = false;
    let mut r = awake(&d, t(16, 9, 0));
    assert!(r.check(&d, &at(t(16, 13, 40))).is_empty());
}

#[test]
fn a_task_done_or_planned_anew_is_silent() {
    let mut d = data();
    planned(&mut d, 0);
    d.tasks[0].due = Some(day(2026, 11, 17));
    let mut r = awake(&d, t(16, 9, 0));
    let shown = r.check(&d, &at(t(16, 13, 50)));
    // planned anew
    d.events[0].start = t(16, 17, 0);
    d.events[0].end = t(16, 18, 0);
    let now = at(t(16, 13, 51));
    assert!(!Reminders::holds(&d, &now, &shown[0].items));
    assert_eq!(r.check(&d, &at(t(16, 16, 50))).len(), 1);
    // done, before its due day and with a snooze waiting
    let shown = r.check(&d, &at(t(17, 8, 0)));
    assert_eq!(titles(&shown), ["Write report"]);
    r.snooze(&shown[0].items, 10, &at(t(17, 8, 1)));
    d.tasks[0].done = true;
    assert!(!Reminders::holds(&d, &at(t(17, 8, 2)), &shown[0].items));
    assert!(r.check(&d, &at(t(17, 8, 30))).is_empty());
    assert!(r.check(&d, &at(t(18, 9, 0))).is_empty());
    assert!(r.entries.iter().all(|e| e.snoozed.is_none()));
}

#[test]
fn due_and_overdue_tasks_come_in_the_morning_once() {
    let mut d = data();
    d.tasks.push(task(20, "Taxes", Some(day(2026, 11, 17))));
    let mut r = awake(&d, t(16, 9, 0));
    let v = r.check(&d, &at(t(17, 8, 0)));
    assert_eq!(
        (v[0].title.as_str(), v[0].body.as_str()),
        ("Taxes", "Due today")
    );
    assert_eq!(v[0].task, Some(20));
    assert!(r.check(&d, &at(t(17, 12, 0))).is_empty());
    let o = r.check(&d, &at(t(18, 8, 0)));
    assert_eq!(o[0].body, "Was due Tue, Nov 17");
    // the notification of yesterday is replaced, and holds no longer
    assert_eq!(o[0].key, v[0].key);
    assert!(!Reminders::holds(&d, &at(t(18, 8, 0)), &v[0].items));
    for n in 19..25 {
        assert!(r.check(&d, &at(t(n, 8, 0))).is_empty(), "day {n}");
    }
    // put off: it is due again
    d.tasks[0].due = Some(day(2026, 11, 26));
    assert_eq!(r.check(&d, &at(t(26, 8, 0))).len(), 1);
    // either can be switched off
    d.prefs.notify.due = false;
    d.prefs.notify.overdue = false;
    d.tasks.push(task(21, "Quiet", Some(day(2026, 11, 27))));
    assert!(r.check(&d, &at(t(27, 9, 0))).is_empty());
    assert!(r.check(&d, &at(t(28, 9, 0))).is_empty());
}

#[test]
fn an_overdue_task_found_days_later_can_be_snoozed() {
    let mut d = data();
    d.tasks.push(task(20, "Taxes", Some(day(2026, 11, 10))));
    let mut r = awake(&d, t(9, 9, 0));
    let v = r.check(&d, &at(t(20, 9, 0)));
    assert_eq!(v.len(), 1);
    r.snooze(&v[0].items, 10, &at(t(20, 9, 0)));
    assert_eq!(r.check(&d, &at(t(20, 9, 10))).len(), 1);
    assert!(r.check(&d, &at(t(20, 9, 11))).is_empty());
}

#[test]
fn one_event_in_two_calendars_reminds_once() {
    let mut d = data();
    d.events.push(event(10, "All hands", t(16, 14, 0)));
    d.events.push(Event {
        calendar: 2,
        ..event(11, "All hands", t(16, 14, 0))
    });
    let mut r = awake(&d, t(16, 9, 0));
    assert_eq!(r.check(&d, &at(t(16, 13, 50))).len(), 1);
    // each with a reminder of its own: both count, in one notification
    let mut r = awake(&d, t(16, 9, 0));
    d.events[0].alarms = vec![30];
    d.events[1].alarms = vec![10];
    let a = r.check(&d, &at(t(16, 13, 30)));
    let b = r.check(&d, &at(t(16, 13, 50)));
    assert_eq!((a.len(), b.len()), (1, 1));
    assert_eq!(a[0].key, b[0].key);
    let mut r = awake(&d, t(16, 9, 0));
    assert_eq!(r.check(&d, &at(t(16, 13, 55))).len(), 1);
    // two tasks of one name are two tasks
    d.tasks.push(task(20, "Call", Some(day(2026, 11, 17))));
    d.tasks.push(task(21, "Call", Some(day(2026, 11, 17))));
    assert_eq!(
        titles(&r.check(&d, &at(t(17, 8, 0)))),
        ["2 tasks are due today"]
    );
}

#[test]
fn a_snooze_comes_back_even_when_the_event_has_begun() {
    let mut d = data();
    d.events.push(event(10, "Dentist", t(16, 14, 0)));
    let mut r = awake(&d, t(16, 9, 0));
    let v = r.check(&d, &at(t(16, 13, 50)));
    r.snooze(&v[0].items, 15, &at(t(16, 13, 50)));
    assert!(r.check(&d, &at(t(16, 14, 4))).is_empty());
    let v = r.check(&d, &at(t(16, 14, 5)));
    assert_eq!(v[0].body, "Started at 14:00");
    // long over by the time the computer wakes: dropped
    r.snooze(&v[0].items, 5, &at(t(16, 14, 5)));
    assert!(r.check(&d, &at(t(16, 19, 0))).is_empty());
    // moved meanwhile: the snooze goes with the old time
    let mut r = awake(&d, t(16, 9, 0));
    let v = r.check(&d, &at(t(16, 13, 50)));
    r.snooze(&v[0].items, 15, &at(t(16, 13, 50)));
    d.events[0].start = t(16, 15, 0);
    d.events[0].end = t(16, 16, 0);
    assert!(r.check(&d, &at(t(16, 14, 5))).is_empty());
    assert_eq!(r.check(&d, &at(t(16, 14, 50))).len(), 1);
}

#[test]
fn hidden_skipped_and_switched_off_are_silent() {
    let mut d = data();
    d.events.push(event(10, "Work thing", t(16, 14, 0)));
    d.events.push(Event {
        calendar: 2,
        ..event(11, "Private thing", t(16, 14, 0))
    });
    d.tasks.push(Task {
        list: 5,
        ..task(20, "Home", Some(day(2026, 11, 16)))
    });
    let look = |d: &Data| {
        let mut r = awake(d, t(15, 9, 0));
        let v = r.check(d, &at(t(16, 13, 50)));
        v.into_iter().map(|r| r.title).collect::<Vec<_>>()
    };
    assert_eq!(look(&d), ["Work thing", "Private thing", "Home"]);
    d.calendars[1].visible = false;
    assert_eq!(look(&d), ["Work thing", "Home"]);
    d.events[0].skipped = true;
    assert_eq!(look(&d), ["Home"]);
    d.prefs.notify.lists.push(NotifyFor {
        id: 5,
        on: false,
        before: Lead::Usual,
    });
    assert!(look(&d).is_empty());
    d.calendars[1].visible = true;
    d.prefs.notify.calendars.push(NotifyFor {
        id: 2,
        on: false,
        before: Lead::Usual,
    });
    assert!(look(&d).is_empty());
    d.prefs.notify = NotifyPrefs {
        on: false,
        ..Default::default()
    };
    d.events[0].skipped = false;
    assert!(look(&d).is_empty());
}

#[test]
fn names_can_be_left_out() {
    let mut d = data();
    d.prefs.notify.titles = false;
    d.events.push(Event {
        place: Place::of("Secret street 1", None),
        ..event(10, "Secret", t(16, 14, 0))
    });
    planned(&mut d, 0);
    d.events[1].id = 12;
    for i in 0..2 {
        d.tasks
            .push(task(30 + i, "Secret too", Some(day(2026, 11, 16))));
    }
    d.tasks
        .push(task(40, "Secret late", Some(day(2026, 11, 15))));
    let mut r = awake(&d, t(15, 9, 0));
    let v = r.check(&d, &at(t(16, 13, 50)));
    assert_eq!(
        titles(&v),
        [
            "An event starts at 14:00",
            "A task is planned for 14:00",
            "2 tasks are due today",
            "1 task is overdue"
        ]
    );
    assert!(v.iter().all(|r| r.body.is_empty()));
    // nor in the one for many
    for i in 0..5 {
        d.events
            .push(event(50 + i, "Secret", t(17, 9 + i as u32, 0)));
    }
    let v = r.check(&d, &at(t(17, 12, 55)));
    assert!(v.iter().all(|r| !format!("{r:?}").contains("Secret")));
}

/// The focus timer has a word of its own when a task's time comes, so a
/// reminder at that very moment would say it twice.
#[test]
fn the_focus_timer_speaks_for_a_task_that_begins_now() {
    let mut d = data();
    d.tasks.push(task(20, "Write report", None));
    d.events.push(Event {
        task_id: Some(20),
        ..event(10, "Write report", t(16, 14, 0))
    });
    d.prefs.notify.task_before = Some(0);
    let shown = |d: &Data| {
        let mut r = awake(d, t(16, 13, 0));
        r.check(d, &at(t(16, 14, 0))).len()
    };
    assert_eq!(shown(&d), 0);
    // unless the timer does not start by itself here, or says nothing
    d.focus.off.insert(20);
    assert_eq!(shown(&d), 1);
    d.focus.off.clear();
    d.prefs.focus_notify = false;
    assert_eq!(shown(&d), 1);
    d.prefs.focus_notify = true;
    d.prefs.focus_timer = false;
    assert_eq!(shown(&d), 1);
    // one some minutes before stays, as the timer says nothing then
    d.prefs.focus_timer = true;
    d.prefs.notify.task_before = Some(10);
    assert_eq!(shown(&d), 1);
}
