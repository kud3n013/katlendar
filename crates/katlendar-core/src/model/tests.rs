use super::data::write_json_result;
use super::*;
use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime};

#[test]
fn old_data_file_moves_settings_to_config() {
    let dir = std::env::temp_dir().join(format!("katlendar-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::env::set_var("XDG_DATA_HOME", dir.join("data"));
    std::env::set_var("XDG_CONFIG_HOME", dir.join("config"));
    let today = NaiveDate::from_ymd_opt(2026, 11, 14).unwrap();

    // an older data.json, with the settings inside it
    let mut old = Data::sample(today);
    old.prefs.sidebar_side = PanelSide::Right;
    old.prefs
        .keybinds
        .insert("settings".into(), "Ctrl+P".into());
    let mut v = serde_json::to_value(&old).unwrap();
    v["prefs"] = serde_json::to_value(&old.prefs).unwrap();
    write_json_result(&data_path(), v.to_string()).unwrap();

    let (d, _) = Data::load_or_sample(today);
    assert_eq!(d.prefs.sidebar_side, PanelSide::Right);
    assert!(config_path().exists());
    let data_text = std::fs::read_to_string(data_path()).unwrap();
    assert!(
        !data_text.contains("\"prefs\""),
        "settings left in data.json"
    );

    // and they come back from config.json alone
    let (again, _) = Data::load_or_sample(today);
    assert_eq!(
        again.prefs.keybinds.get("settings").map(|s| s.as_str()),
        Some("Ctrl+P")
    );
    let _ = std::fs::remove_dir_all(&dir);
}

fn ymd(m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, m, d).unwrap()
}

/// Two own calendars, no events; 2026-11-16 is a Monday.
fn empty() -> Data {
    let mut d = Data::sample(ymd(11, 16));
    d.events.clear();
    d.tasks.clear();
    d.frames.clear();
    d
}

/// `cal` is the calendar's place in the sample list; its id is one more.
fn frame(id: u64, cal: u64) -> Frame {
    Frame {
        id,
        name: format!("F{id}"),
        calendar: cal + 1,
        from: ymd(11, 16),
        ..Default::default()
    }
}

#[test]
fn old_data_loads_and_saves_frames() {
    let mut v = serde_json::to_value(Data::sample(ymd(11, 16))).unwrap();
    v.as_object_mut().unwrap().remove("frames");
    let d: Data = serde_json::from_value(v).expect("old data.json without frames");
    assert!(d.frames.is_empty());
    let out = serde_json::to_value(&d).unwrap();
    assert_eq!(out["frames"], serde_json::json!([]));
    // a frame written with only a few fields still loads
    let f: Frame = serde_json::from_str(r#"{"id":3,"name":"Deep work"}"#).unwrap();
    assert_eq!(
        (f.every_weeks, f.days, f.enabled, f.exclusive),
        (1, FRAME_WEEKDAYS, true, true)
    );
}

#[test]
fn frame_weekday_bits() {
    let mut f = frame(1, 0);
    f.days = 0b000_0101; // Monday and Wednesday
    assert!(Data::frame_occurs_on(&f, ymd(11, 16)));
    assert!(!Data::frame_occurs_on(&f, ymd(11, 17)));
    assert!(Data::frame_occurs_on(&f, ymd(11, 18)));
    f.days = 1 << 6; // Sunday
    assert!(Data::frame_occurs_on(&f, ymd(11, 22)));
    assert!(!Data::frame_occurs_on(&f, ymd(11, 21)));
}

#[test]
fn frame_every_two_weeks_from_until_skip() {
    let mut f = frame(1, 0);
    f.from = ymd(11, 18); // a Wednesday; its week starts on 11-16
    f.every_weeks = 2;
    assert!(!Data::frame_occurs_on(&f, ymd(11, 16)), "before from");
    assert!(Data::frame_occurs_on(&f, ymd(11, 18)));
    assert!(!Data::frame_occurs_on(&f, ymd(11, 23)), "odd week");
    assert!(Data::frame_occurs_on(&f, ymd(11, 30)));
    f.until = Some(ymd(11, 30));
    assert!(Data::frame_occurs_on(&f, ymd(11, 30)), "until is inclusive");
    assert!(!Data::frame_occurs_on(&f, ymd(12, 14)));
    f.skip.push(ymd(11, 30));
    assert!(!Data::frame_occurs_on(&f, ymd(11, 30)));
    f.enabled = false;
    assert!(!Data::frame_occurs_on(&f, ymd(11, 18)));
}

#[test]
fn frames_on_hides_hidden_calendars_and_sorts() {
    let mut d = empty();
    let mut a = frame(1, 0);
    a.start_min = 14 * 60;
    a.end_min = 15 * 60;
    let b = frame(2, 1);
    d.frames = vec![a, b];
    let on: Vec<u64> = d.frames_on(ymd(11, 16)).iter().map(|o| o.frame).collect();
    assert_eq!(on, vec![2, 1]);
    let o = d.frames_on(ymd(11, 16))[0];
    assert_eq!(
        (o.start, o.end),
        (
            ymd(11, 16).and_hms_opt(9, 0, 0).unwrap(),
            ymd(11, 16).and_hms_opt(11, 0, 0).unwrap()
        )
    );
    d.calendars[1].visible = false;
    assert_eq!(d.frames_on(ymd(11, 16)).len(), 1);
    assert!(d.frames_on(ymd(11, 21)).is_empty(), "Saturday");
}

#[test]
fn frame_filter_matching() {
    let mut f = frame(1, 0);
    let t = Task {
        list: 1,
        tags: vec!["Deep-Work".into(), "x".into()],
        duration_min: Some(45),
        ..Default::default()
    };
    assert!(f.matches(&t, 60), "empty filter takes all");
    f.filter.lists = vec![0];
    assert!(!f.matches(&t, 60));
    f.filter.lists = vec![0, 1];
    assert!(f.matches(&t, 60));
    f.filter.tags = vec!["nope".into()];
    assert!(!f.matches(&t, 60), "list and tags picked: both are needed");
    f.filter.lists = vec![0];
    f.filter.tags = vec!["x".into()];
    assert!(!f.matches(&t, 60));
    f.filter.lists = vec![0, 1];
    f.filter.tags = vec!["deep-work".into(), "y".into()];
    assert!(f.matches(&t, 60), "any tag, case does not matter");
    f.filter.tags_all = true;
    assert!(!f.matches(&t, 60));
    f.filter.tags = vec!["DEEP-WORK".into(), "x".into()];
    assert!(f.matches(&t, 60));
    f.filter.max_min = Some(30);
    assert!(!f.matches(&t, 60));
    f.filter.max_min = Some(45);
    assert!(f.matches(&t, 60));
    let no_len = Task {
        duration_min: None,
        ..t.clone()
    };
    assert!(!f.matches(&no_len, 60), "default length counts");
    assert!(f.matches(&no_len, 30));
    assert_eq!(f.filter.specificity(), 3);
}

/// Tasks that are subtasks on their server come right under their parent,
/// whatever is odd about it: each is shown once, none is lost.
#[test]
fn tasks_under_their_servers_parent() {
    let mut d = Data {
        tasks: vec![],
        ..Data::sample(ymd(11, 16))
    };
    let t = |id: u64, list: u64, parent: Option<&str>| Task {
        id,
        list,
        href: Some(format!("h{id}")),
        parent_href: parent.map(str::to_string),
        ..Default::default()
    };
    d.tasks = vec![
        t(1, 1, Some("h3")), // before its parent
        t(2, 1, None),
        t(3, 1, None),
        t(4, 1, Some("h1")),   // two deep
        t(5, 1, Some("gone")), // its parent isn't here
        t(6, 2, Some("h2")),   // its parent is in another list
        t(7, 1, Some("h7")),   // its own parent
        t(8, 1, Some("h9")),   // a ring
        t(9, 1, Some("h8")),
        t(10, 1, Some("h3")),
    ];
    let all: Vec<u64> = (1..=10).collect();
    let shown = d.nested(&all);
    assert_eq!(
        shown,
        [
            (2, 0),
            (3, 0),
            (1, 1),
            (4, 2),
            (10, 1),
            (5, 0),
            (6, 0),
            (7, 0),
            (8, 0),
            (9, 0)
        ]
    );
    // a parent that isn't among those shown
    assert_eq!(d.nested(&[4, 2]), [(4, 0), (2, 0)]);
}

fn sessions(d: &Data) -> Vec<String> {
    let mut v: Vec<String> = d
        .events
        .iter()
        .filter(|e| e.task_id.is_some())
        .map(|e| {
            format!(
                "{} {} {} c{}",
                e.start.format("%a %H:%M"),
                e.end.format("%H:%M"),
                e.title,
                d.calendars.iter().position(|c| c.id == e.calendar).unwrap()
            )
        })
        .collect();
    v.sort();
    v
}

#[test]
fn plan_without_frames_is_unchanged() {
    let now = ymd(11, 18).and_hms_opt(8, 0, 0).unwrap();
    let mut d = Data::sample(now.date());
    d.frames.clear();
    // recorded when tasks without a time took an hour
    d.prefs.default_task_min = 60;
    for (title, mins) in [("Big job", 240), ("Huge job", 400), ("Too big", 2000)] {
        let id = d.new_id();
        d.tasks.push(Task {
            id,
            title: title.into(),
            duration_min: Some(mins),
            due: Some(ymd(11, 30)),
            ..Default::default()
        });
    }
    // recorded from the planner before frames existed
    assert_eq!(d.plan_tasks(now), (14, 1));
    let want = [
        "Fri 08:00 08:15 Renew library card c3",
        "Fri 09:30 10:40 Huge job c3",
        "Fri 12:00 13:00 Tidy up the notes c3",
        "Thu 08:00 08:30 Huge job c3",
        "Thu 09:30 13:30 Big job c3",
        "Thu 13:30 14:00 Huge job c3",
        "Thu 14:45 18:00 Huge job c3",
        "Wed 08:00 08:30 Send the invoice c3",
        "Wed 08:30 09:30 Write the monthly report c3",
        "Wed 11:30 12:00 Reply to open emails c3",
        "Wed 13:00 13:45 Review the budget c3",
        "Wed 13:45 14:00 Book train tickets c3",
        "Wed 14:00 15:30 Prepare slides c3",
        "Wed 15:30 16:45 Read chapter 4 c3",
        "Wed 16:45 18:00 Huge job c3",
    ];
    assert_eq!(sessions(&d), want);
}

fn add_task(d: &mut Data, title: &str, mins: i64, tags: &[&str]) -> u64 {
    let id = d.new_id();
    d.tasks.push(Task {
        id,
        title: title.into(),
        duration_min: Some(mins),
        tags: tags.iter().map(|s| s.to_string()).collect(),
        ..Default::default()
    });
    id
}

fn deep_frame(id: u64, cal: u64, start_h: i64, end_h: i64) -> Frame {
    let mut f = frame(id, cal);
    f.start_min = start_h * 60;
    f.end_min = end_h * 60;
    f.filter.tags = vec!["deep".into()];
    f
}

fn monday_8() -> NaiveDateTime {
    ymd(11, 16).and_hms_opt(8, 0, 0).unwrap()
}

#[test]
fn matching_task_goes_into_its_frame() {
    let mut d = empty();
    d.frames.push(deep_frame(1, 1, 14, 16));
    add_task(&mut d, "Write", 60, &["Deep"]);
    assert_eq!(d.plan_tasks(monday_8()), (1, 0));
    assert_eq!(sessions(&d), ["Mon 14:00 15:00 Write c1"]);
}

#[test]
fn a_task_waits_for_its_own_frame() {
    // its frame runs on Fridays only: neither an open frame nor free
    // time earlier in the week takes it
    let mut d = empty();
    let mut fri = deep_frame(1, 1, 9, 11);
    fri.days = 1 << 4;
    let mut any = deep_frame(2, 0, 9, 11);
    any.filter = FrameFilter::default();
    d.frames = vec![fri, any];
    add_task(&mut d, "Write", 60, &["deep"]);
    let other = add_task(&mut d, "Email", 60, &[]);
    d.plan_tasks(monday_8());
    assert_eq!(
        sessions(&d),
        ["Fri 09:00 10:00 Write c1", "Mon 09:00 10:00 Email c0"]
    );
    // and the frame that keeps others out says so
    let t = d.task(other).unwrap().clone();
    let fri9 = ymd(11, 20).and_hms_opt(9, 30, 0).unwrap();
    assert!(d
        .frame_keeping_out(&t, fri9, fri9 + Duration::minutes(30))
        .is_some());
    assert!(d
        .frame_keeping_out(&t, fri9 + Duration::hours(3), fri9 + Duration::hours(4))
        .is_none());
}

#[test]
fn a_closed_frame_cuts_into_an_open_one() {
    let mut d = empty();
    let deep = deep_frame(1, 1, 9, 10);
    let mut any = deep_frame(2, 0, 9, 11);
    any.filter = FrameFilter::default();
    d.frames = vec![deep, any];
    add_task(&mut d, "Email", 60, &[]);
    d.plan_tasks(monday_8());
    assert_eq!(sessions(&d), ["Mon 10:00 11:00 Email c0"]);
}

#[test]
fn other_tasks_keep_out_of_exclusive_frames() {
    let mut d = empty();
    d.frames.push(deep_frame(1, 1, 8, 12));
    add_task(&mut d, "Email", 60, &[]);
    d.plan_tasks(monday_8());
    assert_eq!(sessions(&d), ["Mon 12:00 13:00 Email c3"]);

    let mut d = empty();
    let mut f = deep_frame(1, 1, 8, 12);
    f.exclusive = false;
    d.frames.push(f);
    add_task(&mut d, "Email", 60, &[]);
    d.plan_tasks(monday_8());
    assert_eq!(sessions(&d), ["Mon 08:00 09:00 Email c3"]);
}

#[test]
fn no_frame_fits_and_leave_unplanned() {
    let mut d = empty();
    d.prefs.plan_outside_frames = false;
    d.frames.push(deep_frame(1, 1, 8, 12));
    add_task(&mut d, "Email", 60, &[]);
    add_task(&mut d, "Write", 60, &["deep"]);
    assert_eq!(d.plan_tasks(monday_8()), (1, 1));
    assert_eq!(sessions(&d), ["Mon 08:00 09:00 Write c1"]);

    // switching frames off plans as before ("Write" now has a due date)
    d.events.clear();
    d.prefs.use_frames = false;
    assert_eq!(d.plan_tasks(monday_8()), (2, 0));
    assert_eq!(
        sessions(&d),
        ["Mon 08:00 09:00 Write c3", "Mon 09:00 10:00 Email c3"]
    );
}

#[test]
fn long_task_splits_across_frames() {
    let mut d = empty();
    let mut a = deep_frame(1, 1, 9, 11);
    a.filter = FrameFilter::default();
    let mut b = deep_frame(2, 1, 14, 16);
    b.filter = FrameFilter::default();
    d.frames = vec![a, b];
    add_task(&mut d, "Thesis", 180, &[]);
    assert_eq!(d.plan_tasks(monday_8()), (2, 0));
    assert_eq!(
        sessions(&d),
        ["Mon 09:00 11:00 Thesis c1", "Mon 14:00 15:00 Thesis c1"]
    );
}

#[test]
fn earliest_day_holds_in_frames() {
    let mut d = empty();
    d.frames.push(deep_frame(1, 1, 9, 11));
    let id = add_task(&mut d, "Write", 60, &["deep"]);
    d.task_mut(id).unwrap().earliest = Some(ymd(11, 18));
    d.plan_tasks(monday_8());
    assert_eq!(sessions(&d), ["Wed 09:00 10:00 Write c1"]);
}

#[test]
fn events_take_room_from_frames() {
    let mut d = empty();
    d.frames.push(deep_frame(1, 1, 9, 11));
    d.events.push(Event {
        id: 99,
        title: "Call".into(),
        start: ymd(11, 16).and_hms_opt(9, 0, 0).unwrap(),
        end: ymd(11, 16).and_hms_opt(10, 30, 0).unwrap(),
        ..Default::default()
    });
    add_task(&mut d, "Write", 60, &["deep"]);
    add_task(&mut d, "Sketch", 30, &["deep"]);
    assert_eq!(d.plan_tasks(monday_8()), (2, 0));
    assert_eq!(
        sessions(&d),
        ["Mon 10:30 11:00 Sketch c1", "Tue 09:00 10:00 Write c1"]
    );
}

#[test]
fn more_specific_frame_wins_a_tie() {
    let mut d = empty();
    let mut any = deep_frame(1, 0, 9, 11);
    any.filter = FrameFilter::default();
    let deep = deep_frame(2, 1, 9, 11);
    d.frames = vec![any, deep];
    add_task(&mut d, "Write", 60, &["deep"]);
    d.plan_tasks(monday_8());
    assert_eq!(sessions(&d), ["Mon 09:00 10:00 Write c1"]);
}

#[test]
fn next_free_slot_prefers_frames() {
    let mut d = empty();
    d.frames.push(deep_frame(1, 1, 14, 16));
    let id = add_task(&mut d, "Write", 60, &["deep"]);
    let t = d.task(id).cloned();
    let at = |h| Some(ymd(11, 16).and_hms_opt(h, 0, 0).unwrap());
    assert_eq!(d.next_free_slot(monday_8(), 60, t.as_ref()), at(14));
    assert_eq!(d.next_free_slot(monday_8(), 60, None), at(8));
}

#[test]
fn removing_a_calendar_keeps_the_others() {
    let mut d = Data::sample(ymd(11, 16));
    d.frames = vec![frame(1, 0), frame(2, 1), frame(3, 3)];
    let before: Vec<(u64, String)> = d
        .events
        .iter()
        .filter(|e| e.calendar != 2)
        .map(|e| (e.id, d.calendar(e.calendar).unwrap().name.clone()))
        .collect();
    d.remove_calendar(2);
    let v: Vec<(u64, u64)> = d.frames.iter().map(|f| (f.id, f.calendar)).collect();
    assert_eq!(v, vec![(1, 1), (3, 4)]);
    let after: Vec<(u64, String)> = d
        .events
        .iter()
        .map(|e| (e.id, d.calendar(e.calendar).unwrap().name.clone()))
        .collect();
    assert_eq!(before, after, "an event moved to another calendar");
    // putting the calendars in another order moves nothing either
    d.calendars.reverse();
    let again: Vec<(u64, String)> = d
        .events
        .iter()
        .map(|e| (e.id, d.calendar(e.calendar).unwrap().name.clone()))
        .collect();
    assert_eq!(before, again);
}

/// A data file as written before calendars had ids.
fn old_format(d: &Data) -> String {
    let mut v = serde_json::to_value(d).unwrap();
    let ids: Vec<u64> = d.calendars.iter().map(|c| c.id).collect();
    let place = |id: &serde_json::Value| ids.iter().position(|x| Some(*x) == id.as_u64()).unwrap();
    for c in v["calendars"].as_array_mut().unwrap() {
        let c = c.as_object_mut().unwrap();
        c.remove("id");
        c.remove("read_only");
    }
    for key in ["events", "frames"] {
        for e in v[key].as_array_mut().unwrap() {
            e["calendar"] = place(&e["calendar"]).into();
        }
    }
    v.to_string()
}

#[test]
fn old_data_file_gets_calendar_ids() {
    let mut sample = Data::sample(ymd(11, 16));
    sample.calendars.push(Calendar {
        id: 5,
        name: "Feed".into(),
        url: Some("https://example.org/a.ics".into()),
        visible: true,
        ..Default::default()
    });
    let names = |d: &Data| -> Vec<(u64, String, String)> {
        let mut v: Vec<_> = d
            .events
            .iter()
            .map(|e| {
                (
                    e.id,
                    e.title.clone(),
                    d.calendar(e.calendar)
                        .expect("event without calendar")
                        .name
                        .clone(),
                )
            })
            .collect();
        v.extend(d.frames.iter().map(|f| {
            (
                f.id,
                f.name.clone(),
                d.calendar(f.calendar)
                    .expect("frame without calendar")
                    .name
                    .clone(),
            )
        }));
        v
    };
    let want = names(&sample);
    let loaded = Data::from_json(&old_format(&sample)).expect("old data.json");
    assert!(loaded.calendars.iter().all(|c| c.id != 0));
    let mut ids: Vec<u64> = loaded.calendars.iter().map(|c| c.id).collect();
    ids.dedup();
    assert_eq!(ids.len(), 5, "calendar ids must differ");
    assert!(loaded.calendars[4].read_only && !loaded.calendars[0].read_only);
    assert_eq!(names(&loaded), want);
    // saved and read again, nothing moves and the ids stay
    let again = Data::from_json(&serde_json::to_string(&loaded).unwrap()).unwrap();
    assert_eq!(names(&again), want);
    assert_eq!(
        again.calendars.iter().map(|c| c.id).collect::<Vec<_>>(),
        loaded.calendars.iter().map(|c| c.id).collect::<Vec<_>>()
    );
    assert_eq!(again.next_id, loaded.next_id);
}

fn feed_event(uid: &str, rid: Option<&str>, title: &str, h: u32) -> crate::ics::FeedEvent {
    let start = ymd(11, 16).and_hms_opt(h, 0, 0).unwrap();
    crate::ics::FeedEvent {
        title: title.into(),
        start,
        end: start + Duration::hours(1),
        all_day: false,
        notes: String::new(),
        uid: uid.into(),
        recurrence_id: rid.map(|s| s.to_string()),
        href: None,
        etag: None,
        place: None,
        alarms: vec![],
    }
}

#[test]
fn refreshing_a_feed_keeps_event_ids() {
    let mut d = empty();
    let own = d.events.len();
    let feed = || {
        vec![
            feed_event("a", None, "A", 9),
            feed_event("r", Some("1"), "R", 10),
            feed_event("r", Some("2"), "R", 11),
        ]
    };
    d.apply_full(2, feed());
    let ids: Vec<u64> = d.events.iter().map(|e| e.id).collect();
    assert_eq!(ids.len(), own + 3);
    d.event_mut(ids[0]).unwrap().color = Some([1, 2, 3]);
    d.apply_full(2, feed());
    assert_eq!(d.events.iter().map(|e| e.id).collect::<Vec<_>>(), ids);
    assert_eq!(
        d.event(ids[0]).unwrap().color,
        Some([1, 2, 3]),
        "own colour lost"
    );

    // one changed, one gone, one new
    d.apply_full(
        2,
        vec![
            feed_event("a", None, "A moved", 14),
            feed_event("r", Some("2"), "R", 11),
            feed_event("n", None, "N", 12),
        ],
    );
    let a = d.event(ids[0]).expect("changed event kept its id");
    assert_eq!((a.title.as_str(), a.start.hour()), ("A moved", 14));
    assert!(d.event(ids[1]).is_none(), "event gone from the feed stays");
    assert!(d.event(ids[2]).is_some());
    assert_eq!(d.events.len(), 3);

    // a change on its own, and deletes by key
    d.apply_delta(
        2,
        vec![feed_event("n", None, "N2", 13)],
        &[RemoteKey::Uid("r".into(), Some("2".into()))],
    );
    assert_eq!(d.events.len(), 2);
    assert!(d.events.iter().any(|e| e.title == "N2"));
    // a changed address keeps only what it still holds
    let at = |uid: &str, rid: &str, href: &str| {
        let mut f = feed_event(uid, Some(rid), "S", 9);
        f.href = Some(href.into());
        f
    };
    let mut s = empty();
    s.apply(
        3,
        crate::sync::Delta {
            upserts: vec![
                at("s", "1", "/a.ics"),
                at("s", "2", "/a.ics"),
                at("t", "1", "/b.ics"),
            ],
            full: true,
            state: Some("x".into()),
            ..Default::default()
        },
    );
    let kept = s
        .events
        .iter()
        .find(|e| e.recurrence_id.as_deref() == Some("2"))
        .unwrap()
        .id;
    s.apply(
        3,
        crate::sync::Delta {
            upserts: vec![at("s", "2", "/a.ics")],
            changed: vec!["/a.ics".into()],
            state: Some("y".into()),
            ..Default::default()
        },
    );
    assert_eq!(
        s.events.len(),
        2,
        "the occurrence taken out of the series goes"
    );
    assert!(s.event(kept).is_some());
    assert_eq!(s.calendar(3).unwrap().sync_state.as_deref(), Some("y"));
    s.apply(
        3,
        crate::sync::Delta {
            deletes: vec![RemoteKey::Href("/b.ics".into())],
            ..Default::default()
        },
    );
    assert_eq!(s.events.len(), 1);
    // another calendar's events are never touched
    d.apply_full(1, vec![]);
    assert_eq!(d.events.len(), 2);
}

#[test]
fn a_windowed_refresh_keeps_events_it_did_not_fetch() {
    let mut d = empty();
    let old = ymd(8, 1).and_hms_opt(9, 0, 0).unwrap();
    d.events.push(Event {
        id: 5,
        title: "Old".into(),
        start: old,
        end: old + Duration::hours(1),
        calendar: 2,
        remote: true,
        uid: Some("old".into()),
        ..Default::default()
    });
    let far = ymd(11, 16).and_hms_opt(9, 0, 0).unwrap() + Duration::days(500);
    d.events.push(Event {
        id: 6,
        title: "Far".into(),
        start: far,
        end: far + Duration::hours(1),
        calendar: 2,
        remote: true,
        uid: Some("far".into()),
        href: Some("/far.ics".into()),
        ..Default::default()
    });
    let near = ymd(11, 16).and_hms_opt(10, 0, 0).unwrap();
    d.events.push(Event {
        id: 7,
        title: "Gone".into(),
        start: near,
        end: near + Duration::hours(1),
        calendar: 2,
        remote: true,
        uid: Some("gone".into()),
        ..Default::default()
    });
    let window = crate::ics::sync_window(ymd(11, 16).and_hms_opt(12, 0, 0).unwrap());
    d.apply(
        2,
        crate::sync::Delta {
            upserts: vec![feed_event("a", None, "A", 9)],
            full: true,
            window: Some(window),
            ..Default::default()
        },
    );
    assert!(
        d.event(5).is_some() && d.event(6).is_some(),
        "outside the window stays"
    );
    assert!(d.event(7).is_none(), "missing inside the window goes");
    assert!(d.events.iter().any(|e| e.title == "A"));
    // a changed address whose event was parsed away is not a deletion either
    d.apply(
        2,
        crate::sync::Delta {
            changed: vec!["/far.ics".into()],
            window: Some(window),
            ..Default::default()
        },
    );
    assert!(d.event(6).is_some());
}

#[test]
fn a_change_that_moves_an_event_past_the_window_updates_it() {
    let mut d = empty();
    let near = ymd(11, 16).and_hms_opt(10, 0, 0).unwrap();
    d.events.push(Event {
        id: 7,
        title: "Soon".into(),
        start: near,
        end: near + Duration::hours(1),
        calendar: 2,
        remote: true,
        uid: Some("soon".into()),
        href: Some("/soon.ics".into()),
        ..Default::default()
    });
    let window = crate::ics::sync_window(ymd(11, 16).and_hms_opt(12, 0, 0).unwrap());
    let far = near + Duration::days(500);
    let mut moved = feed_event("soon", None, "Later", 10);
    moved.start = far;
    moved.end = far + Duration::hours(1);
    moved.href = Some("/soon.ics".into());
    d.apply(
        2,
        crate::sync::Delta {
            upserts: vec![moved],
            changed: vec!["/soon.ics".into()],
            window: Some(window),
            ..Default::default()
        },
    );
    let e = d.event(7).expect("moved past the window stays");
    assert_eq!((e.title.as_str(), e.start), ("Later", far));
}

#[test]
fn a_task_block_takes_its_list_colour() {
    let mut d = Data::sample(ymd(11, 18));
    d.lists.push(TaskList {
        id: 9005,
        color: [1, 2, 3],
        ..Default::default()
    });
    d.tasks.push(Task {
        id: 9007,
        list: 9005,
        ..Default::default()
    });
    let block = Event {
        task_id: Some(9007),
        ..Default::default()
    };
    assert_eq!(d.event_color(&block), [1, 2, 3]);
    let painted = Event {
        color: Some([9, 9, 9]),
        ..block.clone()
    };
    assert_eq!(
        d.event_color(&painted),
        [9, 9, 9],
        "a colour picked for the block wins"
    );
    let plain = Event::default();
    assert_eq!(d.event_color(&plain), d.calendar_color(plain.calendar));
}

#[test]
fn a_planned_block_carries_its_task_note() {
    let mut d = empty();
    let id = add_task(&mut d, "Write", 60, &[]);
    d.task_mut(id).unwrap().notes = "Chapter two".into();
    d.plan_tasks(monday_8());
    let block = d.events.iter().find(|e| e.task_id == Some(id)).unwrap();
    assert_eq!(block.notes, "Chapter two");
}

#[test]
fn an_older_block_note_is_kept_in_its_task() {
    let mut d = empty();
    d.tasks.push(Task {
        id: 70,
        title: "Write".into(),
        notes: "Outline".into(),
        ..Default::default()
    });
    d.events.push(Event {
        id: 71,
        task_id: Some(70),
        notes: "Bring the draft".into(),
        ..Default::default()
    });
    d.events.push(Event {
        id: 72,
        task_id: Some(70),
        ..Default::default()
    });
    d.tasks.push(Task {
        id: 80,
        title: "Read".into(),
        ..Default::default()
    });
    d.events.push(Event {
        id: 81,
        task_id: Some(80),
        notes: "Page 40".into(),
        ..Default::default()
    });
    d.events.push(Event {
        id: 82,
        task_id: Some(80),
        notes: "Page 40".into(),
        ..Default::default()
    });
    let d = Data::from_json(&serde_json::to_string(&d).unwrap()).unwrap();
    assert_eq!(d.task(70).unwrap().notes, "Outline\n\nBring the draft");
    assert_eq!(
        d.task(80).unwrap().notes,
        "Page 40",
        "the same note is not added twice"
    );
    for e in &d.events {
        let t = d.task(e.task_id.unwrap()).unwrap();
        assert_eq!(
            (&e.title, &e.notes),
            (&t.title, &t.notes),
            "every block shows its task"
        );
    }
}

#[test]
fn a_task_changed_on_the_server_updates_its_blocks() {
    let mut d = empty();
    d.lists.push(TaskList {
        id: 60,
        ..Default::default()
    });
    d.tasks.push(Task {
        id: 61,
        list: 60,
        title: "Old".into(),
        uid: Some("t".into()),
        href: Some("/t.ics".into()),
        ..Default::default()
    });
    d.events.push(Event {
        id: 62,
        task_id: Some(61),
        title: "Old".into(),
        ..Default::default()
    });
    let task = crate::ics::FeedTask {
        uid: "t".into(),
        title: "New".into(),
        notes: "Server note".into(),
        due: None,
        priority: 0,
        done: false,
        href: Some("/t.ics".into()),
        etag: None,
        ..Default::default()
    };
    d.apply_tasks(
        60,
        crate::sync::Delta {
            tasks: vec![task],
            ..Default::default()
        },
    );
    let e = d.event(62).unwrap();
    assert_eq!((e.title.as_str(), e.notes.as_str()), ("New", "Server note"));
}

#[test]
fn a_window_save_keeps_what_sync_brought_in() {
    let open = Event {
        id: 1,
        title: "Old".into(),
        etag: Some("1".into()),
        href: Some("/a.ics".into()),
        ..Default::default()
    };
    let mut live = Event {
        etag: Some("2".into()),
        color: Some([1, 2, 3]),
        ..open.clone()
    };
    // the colour is the window's now; one picked elsewhere reached it already
    live.take_edits(Event {
        title: "New".into(),
        notes: "n".into(),
        color: Some([4, 5, 6]),
        ..open
    });
    assert_eq!(
        (
            live.title.as_str(),
            live.notes.as_str(),
            live.etag.as_deref(),
            live.color
        ),
        ("New", "n", Some("2"), Some([4, 5, 6]))
    );

    let open = Task {
        id: 1,
        title: "Old".into(),
        etag: Some("1".into()),
        ..Default::default()
    };
    let mut live = Task {
        etag: Some("2".into()),
        uid: Some("u".into()),
        ..open.clone()
    };
    live.take_edits(Task {
        title: "New".into(),
        tags: vec!["x".into()],
        ..open
    });
    assert_eq!(
        (
            live.title.as_str(),
            live.tags.len(),
            live.etag.as_deref(),
            live.uid.as_deref()
        ),
        ("New", 1, Some("2"), Some("u"))
    );
}

#[test]
fn a_full_frame_today_waits_for_the_next_one_or_goes_now() {
    // today's deep frame is taken, free time follows it
    let busy = |d: &mut Data| {
        d.events.push(Event {
            id: 99,
            title: "Call".into(),
            start: ymd(11, 16).and_hms_opt(9, 0, 0).unwrap(),
            end: ymd(11, 16).and_hms_opt(11, 0, 0).unwrap(),
            ..Default::default()
        });
    };
    let mut d = empty();
    d.frames.push(deep_frame(1, 1, 9, 11));
    busy(&mut d);
    let id = add_task(&mut d, "Write", 60, &["deep"]);
    d.plan_tasks(monday_8());
    assert_eq!(sessions(&d), ["Tue 09:00 10:00 Write c1"]);
    let t = d.task(id).cloned();
    assert_eq!(
        d.next_free_slot(monday_8(), 60, t.as_ref()),
        Some(ymd(11, 17).and_hms_opt(10, 0, 0).unwrap())
    );

    let mut d = empty();
    d.prefs.frame_full = FrameFull::Now;
    d.frames.push(deep_frame(1, 1, 9, 11));
    busy(&mut d);
    let id = add_task(&mut d, "Write", 60, &["deep"]);
    d.plan_tasks(monday_8());
    assert_eq!(sessions(&d), ["Mon 08:00 09:00 Write c3"]);
    let t = d.task(id).cloned();
    assert_eq!(
        d.next_free_slot(monday_8(), 60, t.as_ref()),
        Some(ymd(11, 16).and_hms_opt(11, 0, 0).unwrap())
    );
}

#[test]
fn frame_time_goes_first_to_high_priority_or_chosen_tags() {
    // one hour of frame for two tasks of an hour
    let two = |d: &mut Data| {
        d.frames.push(deep_frame(1, 1, 9, 10));
        let low = add_task(d, "Low", 60, &["deep"]);
        d.task_mut(low).unwrap().due = Some(ymd(11, 16));
        let high = add_task(d, "High", 60, &["deep", "focus"]);
        d.task_mut(high).unwrap().priority = 1;
        d.task_mut(high).unwrap().due = Some(ymd(11, 18));
    };
    let mut d = empty();
    two(&mut d);
    d.plan_tasks(monday_8());
    assert_eq!(
        sessions(&d),
        ["Mon 09:00 10:00 High c1", "Tue 09:00 10:00 Low c1"]
    );

    let mut d = empty();
    d.prefs.frame_first = FrameFirst::Due;
    two(&mut d);
    d.plan_tasks(monday_8());
    assert_eq!(
        sessions(&d),
        ["Mon 09:00 10:00 Low c1", "Tue 09:00 10:00 High c1"]
    );

    let mut d = empty();
    d.prefs.frame_first = FrameFirst::Tags;
    d.prefs.frame_first_tags = vec!["Focus".into()];
    two(&mut d);
    d.plan_tasks(monday_8());
    assert_eq!(
        sessions(&d),
        ["Mon 09:00 10:00 High c1", "Tue 09:00 10:00 Low c1"]
    );
}

#[test]
fn planning_one_list_leaves_the_others() {
    let mut d = empty();
    d.lists.push(TaskList {
        id: 50,
        ..Default::default()
    });
    let a = add_task(&mut d, "Work", 60, &[]);
    d.task_mut(a).unwrap().list = 50;
    add_task(&mut d, "Home", 60, &[]);
    assert_eq!(d.plan_tasks_in(monday_8(), Some(50)).made, 1);
    assert_eq!(sessions(&d), ["Mon 08:00 09:00 Work c3"]);
}

#[test]
fn archiving_puts_away_only_completed_tasks() {
    let mut d = empty();
    d.tasks.push(Task {
        id: 1,
        done: true,
        ..Default::default()
    });
    d.tasks.push(Task {
        id: 2,
        ..Default::default()
    });
    d.tasks.push(Task {
        id: 3,
        done: true,
        archived: true,
        ..Default::default()
    });
    assert_eq!(d.archive_done(), 1);
    assert!(d.task(1).unwrap().archived);
    assert!(!d.task(2).unwrap().archived);
    assert_eq!(d.archive_done(), 0);
}

#[test]
fn a_skipped_event_leaves_its_time_free() {
    let mut d = empty();
    let day = ymd(11, 17);
    let at = |h| day.and_hms_opt(h, 0, 0).unwrap();
    let cal = d.first_own_calendar();
    d.events.push(Event {
        id: 1,
        start: at(10),
        end: at(12),
        calendar: cal,
        ..Default::default()
    });
    assert!(d
        .free_gaps_in(at(9), at(13))
        .iter()
        .all(|g| *g != (at(9), at(13))));
    d.events[0].skipped = true;
    assert_eq!(d.free_gaps_in(at(9), at(13)), vec![(at(9), at(13))]);
    // kept here only: a server never sees it
    let mut o = d.events[0].clone();
    o.side_notes = "mine".into();
    assert!(o.same_content(&d.events[0]));
}

#[test]
fn a_repeat_lists_the_days_after_up_to_the_last() {
    let d = |m, day| NaiveDate::from_ymd_opt(2026, m, day).unwrap();
    assert_eq!(
        Repeat::Weekly.days_after(d(11, 2), d(11, 23)),
        vec![d(11, 9), d(11, 16), d(11, 23)]
    );
    // a monthly one keeps its day where the month has it
    assert_eq!(
        Repeat::Monthly.days_after(d(1, 31), d(3, 31)),
        vec![d(2, 28), d(3, 31)]
    );
    assert!(Repeat::None.days_after(d(11, 2), d(12, 2)).is_empty());
    assert!(Repeat::Daily.days_after(d(11, 2), d(11, 1)).is_empty());
}

#[test]
fn new_events_start_in_the_picked_default_calendar() {
    let mut d = empty();
    let own = d.first_own_calendar();
    d.calendars.push(Calendar {
        id: 7,
        name: "Work".into(),
        visible: true,
        ..Default::default()
    });
    d.calendars.push(Calendar {
        id: 8,
        name: "Feed".into(),
        url: Some("https://example.org/a.ics".into()),
        visible: true,
        ..Default::default()
    });
    assert_eq!(d.default_calendar(), own);
    d.prefs.default_calendar = Some(7);
    assert_eq!(d.default_calendar(), 7);
    // a feed can't take events, and a removed one is gone
    d.prefs.default_calendar = Some(8);
    assert_eq!(d.default_calendar(), own);
    d.prefs.default_calendar = Some(99);
    assert_eq!(d.default_calendar(), own);
}

#[test]
fn a_task_block_takes_its_list_colour_and_an_event_its_calendars() {
    let mut d = empty();
    let cal = d.first_own_calendar();
    let cal_col = d.calendar_color(cal);
    d.lists.push(TaskList {
        id: 4242,
        color: [1, 2, 3],
        ..Default::default()
    });
    d.tasks.push(Task {
        id: 1,
        list: 4242,
        ..Default::default()
    });
    d.tasks.push(Task {
        id: 2,
        list: 0,
        ..Default::default()
    });
    let block = |task| Event {
        task_id: Some(task),
        calendar: cal,
        ..Default::default()
    };
    assert_eq!(d.event_color(&block(1)), [1, 2, 3]);
    // the Inbox is a list too, with its own colour
    assert_eq!(d.event_color(&block(2)), INBOX_COLOR);
    d.prefs.inbox_color = Some([5, 5, 5]);
    assert_eq!(d.event_color(&block(2)), [5, 5, 5]);
    // a block's own colour comes first, then its task's
    assert_eq!(
        d.event_color(&Event {
            color: Some([9, 9, 9]),
            ..block(1)
        }),
        [9, 9, 9]
    );
    d.tasks[1].color = Some([8, 8, 8]);
    assert_eq!(d.event_color(&block(2)), [8, 8, 8]);
    // an event that is no task's takes its calendar's; with that gone, the main one
    assert_eq!(
        d.event_color(&Event {
            task_id: None,
            ..block(1)
        }),
        cal_col
    );
    d.prefs.main_color = Some([7, 7, 7]);
    assert_eq!(
        d.event_color(&Event {
            calendar: 999,
            task_id: None,
            ..block(1)
        }),
        [7, 7, 7]
    );
}

#[test]
fn a_custom_repeat_comes_on_the_picked_weekdays() {
    let d = |m, day| NaiveDate::from_ymd_opt(2026, m, day).unwrap();
    // Monday and Wednesday, from Monday 2 November
    let mo_we = Repeat::Custom(0b101);
    assert_eq!(
        mo_we.days_after(d(11, 2), d(11, 11)),
        vec![d(11, 4), d(11, 9), d(11, 11)]
    );
    assert_eq!(mo_we.next(d(11, 4)), d(11, 9));
    assert_eq!(mo_we.label(), "Every Mo, We");
    assert_eq!(Repeat::custom_from(d(11, 4)), Repeat::Custom(0b100));
    // none picked: once a week
    assert_eq!(Repeat::Custom(0).next(d(11, 4)), d(11, 11));
}

#[test]
fn tags_gather_rename_merge_remove() {
    let mut d = empty();
    add_task(&mut d, "a", 30, &["Admin", "email"]);
    add_task(&mut d, "b", 30, &["admin", "Email", "admin"]);
    add_task(&mut d, "c", 30, &[]);
    let mut f = frame(1, 1);
    f.filter.tags = vec!["EMAIL".into(), "focus".into()];
    d.frames.push(f);
    d.prefs.frame_first_tags = vec!["Focus".into()];
    let names: Vec<(String, usize, usize)> = d
        .all_tags()
        .into_iter()
        .map(|u| (u.name, u.tasks, u.frames))
        .collect();
    assert_eq!(
        names,
        [
            ("Admin".into(), 2, 0),
            ("email".into(), 2, 1),
            ("focus".into(), 0, 1)
        ]
    );

    // rename, whatever the case it is typed in
    assert_eq!(d.rename_tags(&["ADMIN".into()], "#ops"), 2);
    assert_eq!(d.tasks[1].tags, ["ops", "Email"]);
    assert_eq!(d.rename_tags(&["x".into()], "two words"), 0);

    // merging two into one keeps each task's tag once
    assert_eq!(d.rename_tags(&["ops".into(), "email".into()], "work"), 2);
    assert_eq!(d.tasks[0].tags, ["work"]);
    assert_eq!(d.tasks[1].tags, ["work"]);
    assert_eq!(d.frames[0].filter.tags, ["work", "focus"]);

    assert_eq!(d.remove_tags(&["FOCUS".into(), "work".into()]), 2);
    assert!(d.tasks.iter().all(|t| t.tags.is_empty()));
    assert!(d.frames[0].filter.tags.is_empty());
    assert!(d.prefs.frame_first_tags.is_empty());
    assert!(d.all_tags().is_empty());
}

/// A Work-calendar meeting on Monday 2026-11-16, 10:00 to 11:00.
fn meeting(d: &mut Data, id: u64, cal: u64) {
    d.events.push(Event {
        id,
        title: "Client visit".into(),
        start: ymd(11, 16).and_hms_opt(10, 0, 0).unwrap(),
        end: ymd(11, 16).and_hms_opt(11, 0, 0).unwrap(),
        calendar: cal,
        ..Default::default()
    });
}

fn hm(h: u32, m: u32) -> NaiveDateTime {
    ymd(11, 16).and_hms_opt(h, m, 0).unwrap()
}

#[test]
fn buffers_come_from_chosen_calendars_only() {
    let mut d = empty();
    meeting(&mut d, 90, 2);
    meeting(&mut d, 91, 1);
    assert!(
        d.buffers_on(ymd(11, 16)).is_empty(),
        "no buffers until switched on"
    );
    *d.prefs.buffer_mut(2) = CalBuffer {
        calendar: 2,
        enabled: true,
        before_min: 30,
        after_min: 15,
    };
    let b = d.buffers_on(ymd(11, 16));
    assert_eq!(
        b,
        [
            BufferOcc {
                event: 90,
                start: hm(9, 30),
                end: hm(10, 0),
                before: true
            },
            BufferOcc {
                event: 90,
                start: hm(11, 0),
                end: hm(11, 15),
                before: false
            },
        ]
    );
    // switched off, a hidden calendar, an all-day event or a task session: none
    d.prefs.buffer_mut(2).enabled = false;
    assert!(d.buffers_on(ymd(11, 16)).is_empty());
    d.prefs.buffer_mut(2).enabled = true;
    d.calendar_mut(2).unwrap().visible = false;
    assert!(d.buffers_on(ymd(11, 16)).is_empty());
    d.calendar_mut(2).unwrap().visible = true;
    d.event_mut(90).unwrap().all_day = true;
    assert!(d.buffers_on(ymd(11, 16)).is_empty());
    let e = d.event_mut(90).unwrap();
    e.all_day = false;
    e.task_id = Some(5);
    assert!(d.buffers_on(ymd(11, 16)).is_empty());
}

#[test]
fn a_dragged_event_stops_where_its_buffer_meets_anothers() {
    let mut d = empty();
    meeting(&mut d, 90, 2);
    meeting(&mut d, 91, 2);
    (d.events[1].start, d.events[1].end) = (hm(13, 0), hm(14, 0));
    *d.prefs.buffer_mut(2) = CalBuffer {
        calendar: 2,
        enabled: true,
        before_min: 30,
        after_min: 15,
    };
    // 10:00-11:00 with 15 after meets 13:00-14:00 with 30 before at 12:30
    assert_eq!(
        d.buffer_clear_start(90, hm(11, 0)),
        hm(11, 0),
        "clear: it goes where it is dragged"
    );
    assert_eq!(
        d.buffer_clear_start(90, hm(12, 0)),
        hm(11, 15),
        "down into the other's buffer: pushed back up"
    );
    assert_eq!(
        d.buffer_clear_start(90, hm(13, 30)),
        hm(11, 15),
        "onto the other: still on its own side"
    );
    assert_eq!(
        d.buffer_clear_start(90, hm(15, 0)),
        hm(15, 0),
        "past it and clear: it may go there"
    );
    // from below, it is pushed back down
    (d.events[0].start, d.events[0].end) = (hm(16, 0), hm(17, 0));
    assert_eq!(d.buffer_clear_start(90, hm(14, 0)), hm(14, 45));
    // a longer end stops short of the next buffer
    (d.events[0].start, d.events[0].end) = (hm(10, 0), hm(11, 0));
    assert_eq!(d.buffer_clear_end(90, hm(13, 0)), hm(12, 15));
    assert_eq!(d.buffer_clear_end(90, hm(12, 0)), hm(12, 0));
    // without buffers on either, events may overlap as before
    d.events[0].buffer = Some(EventBuffer::default());
    assert_eq!(d.buffer_clear_start(90, hm(13, 0)), hm(13, 0));
    d.events[0].buffer = None;
    d.events[1].buffer = Some(EventBuffer::default());
    assert_eq!(d.buffer_clear_start(90, hm(13, 0)), hm(13, 0));
    // two already overlapping are let be, so either can be dragged apart
    d.events[1].buffer = None;
    (d.events[1].start, d.events[1].end) = (hm(10, 30), hm(11, 30));
    assert_eq!(d.buffer_clear_start(90, hm(10, 15)), hm(10, 15));
}

#[test]
fn buffer_running_past_midnight_shows_on_both_days() {
    let mut d = empty();
    d.events.push(Event {
        id: 90,
        title: "Late show".into(),
        start: hm(22, 0),
        end: hm(23, 30),
        calendar: 2,
        ..Default::default()
    });
    *d.prefs.buffer_mut(2) = CalBuffer {
        calendar: 2,
        enabled: true,
        before_min: 0,
        after_min: 60,
    };
    assert_eq!(d.buffers_on(ymd(11, 16)).len(), 1);
    assert_eq!(d.buffers_on(ymd(11, 17)).len(), 1);
    assert!(d.buffers_on(ymd(11, 18)).is_empty());
}

#[test]
fn planner_keeps_tasks_out_of_buffers() {
    let mut d = empty();
    meeting(&mut d, 90, 2);
    *d.prefs.buffer_mut(2) = CalBuffer {
        calendar: 2,
        enabled: true,
        before_min: 30,
        after_min: 15,
    };
    assert_eq!(d.next_free_slot(hm(9, 0), 60, None), Some(hm(11, 15)));
    add_task(&mut d, "Write", 60, &[]);
    // 09:00 to 09:30 is too short; after the meeting the buffer runs to 11:15
    assert_eq!(d.plan_tasks(hm(9, 0)), (1, 0));
    assert_eq!(sessions(&d), ["Mon 11:15 12:15 Write c3"]);
    assert!(d.buffer_keeping_out(hm(9, 45), hm(10, 0)).is_some());
    assert!(d.buffer_keeping_out(hm(11, 15), hm(12, 0)).is_none());
}

#[test]
fn tasks_may_be_let_into_buffers() {
    let mut d = empty();
    meeting(&mut d, 90, 2);
    *d.prefs.buffer_mut(2) = CalBuffer {
        calendar: 2,
        enabled: true,
        before_min: 30,
        after_min: 15,
    };
    d.prefs.buffers_keep_out = false;
    add_task(&mut d, "Write", 60, &[]);
    d.plan_tasks(hm(9, 0));
    assert_eq!(sessions(&d), ["Mon 09:00 10:00 Write c3"]);
    assert!(d.buffer_keeping_out(hm(9, 45), hm(10, 0)).is_none());
}

#[test]
fn buffers_cut_into_frames() {
    let mut d = empty();
    d.frames.push(deep_frame(1, 1, 9, 11));
    d.events.push(Event {
        id: 90,
        title: "Drive".into(),
        start: hm(11, 0),
        end: hm(12, 0),
        calendar: 2,
        ..Default::default()
    });
    *d.prefs.buffer_mut(2) = CalBuffer {
        calendar: 2,
        enabled: true,
        before_min: 60,
        after_min: 0,
    };
    add_task(&mut d, "Write", 90, &["deep"]);
    // the frame keeps 09:00 to 10:00 once the hour before the drive is gone
    d.plan_tasks(monday_8());
    assert_eq!(sessions(&d), ["Tue 09:00 10:30 Write c1"]);
}

#[test]
fn old_settings_keep_tasks_out_of_buffers() {
    let p: Prefs = serde_json::from_str("{\"hour12\": true}").unwrap();
    assert!(p.buffers.is_empty());
    assert!(p.buffers_keep_out);
}

/// Scheduled tasks stay in their lists now, also for settings saved when
/// they left by default; turning it off is kept under the new name.
#[test]
fn scheduled_tasks_stay_in_their_lists() {
    let old: Prefs = serde_json::from_str("{\"show_scheduled_tasks\": false}").unwrap();
    assert!(old.show_scheduled_tasks);
    let saved = serde_json::to_value(&old).unwrap();
    assert_eq!(saved["keep_scheduled_tasks"], true);
    assert!(
        saved.get("show_scheduled_tasks").is_none(),
        "the old name goes"
    );
    let off: Prefs = serde_json::from_str("{\"keep_scheduled_tasks\": false}").unwrap();
    assert!(!off.show_scheduled_tasks);
}

#[test]
fn an_event_may_have_its_own_buffer() {
    let mut d = empty();
    meeting(&mut d, 90, 1);
    // its calendar has none, yet the event asks for an hour before
    d.events[0].buffer = Some(EventBuffer {
        before_min: 60,
        after_min: 0,
    });
    assert_eq!(
        d.buffers_on(ymd(11, 16)),
        [BufferOcc {
            event: 90,
            start: hm(9, 0),
            end: hm(10, 0),
            before: true
        }]
    );
    assert_eq!(d.next_free_slot(hm(9, 0), 60, None), Some(hm(11, 0)));
}

#[test]
fn an_events_own_buffer_overrides_its_calendar() {
    let mut d = empty();
    meeting(&mut d, 90, 2);
    meeting(&mut d, 91, 2);
    d.events[1].start = hm(14, 0);
    d.events[1].end = hm(15, 0);
    *d.prefs.buffer_mut(2) = CalBuffer {
        calendar: 2,
        enabled: true,
        before_min: 30,
        after_min: 15,
    };
    d.events[0].buffer = Some(EventBuffer {
        before_min: 0,
        after_min: 45,
    });
    // switched off for this one event only
    d.events[1].buffer = Some(EventBuffer::default());
    assert_eq!(
        d.buffers_on(ymd(11, 16)),
        [BufferOcc {
            event: 90,
            start: hm(11, 0),
            end: hm(11, 45),
            before: false
        }]
    );
    add_task(&mut d, "Write", 60, &[]);
    d.plan_tasks(hm(9, 0));
    assert_eq!(sessions(&d), ["Mon 09:00 10:00 Write c3"]);
}

#[test]
fn an_events_buffer_is_kept_but_only_when_set() {
    let mut e = Event {
        id: 1,
        ..Default::default()
    };
    assert!(
        !serde_json::to_string(&e).unwrap().contains("buffer"),
        "old data stays as it was"
    );
    let old: Event = serde_json::from_str(&serde_json::to_string(&e).unwrap()).unwrap();
    assert_eq!(old.buffer, None);
    e.buffer = Some(EventBuffer {
        before_min: 20,
        after_min: 0,
    });
    let back: Event = serde_json::from_str(&serde_json::to_string(&e).unwrap()).unwrap();
    assert_eq!(back.buffer, e.buffer);
    // the editor's save takes it, and the server never hears of it
    let mut live = Event {
        id: 1,
        ..Default::default()
    };
    assert!(live.same_content(&e));
    live.take_edits(e.clone());
    assert_eq!(live.buffer, e.buffer);
}

/// A list's icon is saved as its code point, which older versions of the app
/// read too: each must go on standing for what it did when it was picked.
#[test]
fn a_saved_list_icon_keeps_its_meaning() {
    let since_the_first_beta = [
        ("\u{e0f7}", "inbox"),
        ("\u{e062}", "briefcase"),
        ("\u{e0f5}", "home"),
        ("\u{e19f}", "user"),
        ("\u{e0f2}", "heart"),
        ("\u{e176}", "star"),
        ("\u{e05f}", "book"),
        ("\u{e234}", "school"),
        ("\u{e093}", "code"),
        ("\u{e1c2}", "bulb"),
        ("\u{e15c}", "shopping-cart"),
        ("\u{e204}", "wallet"),
        ("\u{e0d7}", "folder"),
        ("\u{e3a1}", "barbell"),
        ("\u{e34c}", "music"),
        ("\u{e1de}", "plane"),
        ("\u{e096}", "coffee"),
        ("\u{e1b1}", "tool"),
        ("\u{e2de}", "leaf"),
    ];
    let source = include_str!("../icons.rs");
    for (icon, drawing) in since_the_first_beta {
        assert!(crate::icons::LIST_ICONS.contains(&icon), "{drawing}");
        let row = format!("\"{}\", // {drawing}\n", icon.escape_unicode());
        assert!(
            source.contains(&row),
            "{drawing} is drawn as something else"
        );
        // read, shown and saved again, it is the same
        let mut d = empty();
        d.lists = vec![TaskList {
            id: 1,
            icon: icon.into(),
            ..Default::default()
        }];
        d.prefs.inbox_icon = icon.into();
        let mut back: Data = serde_json::from_str(&serde_json::to_string(&d).unwrap()).unwrap();
        // the settings, with the Inbox's icon, are a file of their own
        back.prefs = serde_json::from_str(&serde_json::to_string(&d.prefs).unwrap()).unwrap();
        for id in [0, 1] {
            assert_eq!(back.list_look(id).2, icon, "{drawing}");
        }
    }
    let logos = [
        (crate::icons::TODOIST, "\u{f8e0}"),
        (crate::icons::NEXTCLOUD, "\u{f8e1}"),
        (crate::icons::CLICKUP, "\u{f8e2}"),
        (crate::icons::GITHUB, "\u{f8e3}"),
        (crate::icons::OBSIDIAN, "\u{f8e4}"),
        (crate::icons::PROTON, "\u{f8e5}"),
        (crate::icons::SERVER, "\u{e153}"),
    ];
    assert!(logos.iter().all(|(now, then)| now == then));
}

#[test]
fn a_synced_list_shows_its_services_logo_until_another_icon_is_picked() {
    let mut d = empty();
    d.accounts = vec![
        Account {
            id: 50,
            todoist: true,
            ..Default::default()
        },
        Account {
            id: 51,
            server: "https://dav.example.org".into(),
            ..Default::default()
        },
        Account {
            id: 52,
            clickup: true,
            ..Default::default()
        },
    ];
    d.lists = vec![
        TaskList {
            id: 1,
            name: "Errands".into(),
            account: Some(50),
            ..Default::default()
        },
        TaskList {
            id: 2,
            name: "Home".into(),
            account: Some(51),
            ..Default::default()
        },
        TaskList {
            id: 3,
            name: "Mine".into(),
            ..Default::default()
        },
        TaskList {
            id: 4,
            name: "Launch".into(),
            account: Some(52),
            ..Default::default()
        },
    ];
    assert_eq!(d.list_look(1).2, crate::icons::TODOIST);
    assert_eq!(d.list_look(4).2, crate::icons::CLICKUP);
    assert_eq!(d.list_look(2).2, crate::icons::SERVER);
    assert_eq!(d.list_look(3).2, "");
    // picking another icon keeps it; picking the logo again goes back to none
    let look = d.list_look(1);
    d.set_list_look(
        1,
        (
            look.0.clone(),
            look.1,
            crate::icons::LIST_ICONS[2].to_string(),
        ),
    );
    assert_eq!(d.list_look(1).2, crate::icons::LIST_ICONS[2]);
    d.set_list_look(1, (look.0, look.1, crate::icons::TODOIST.to_string()));
    assert!(d.lists[0].icon.is_empty());
}

#[test]
fn a_clickup_account_survives_a_round_trip_and_old_files_have_none() {
    // data.json from before ClickUp: no field, so no ClickUp
    let old: Account = serde_json::from_str(
        r#"{"id":7,"server":"https://api.todoist.com/api/v1","username":"Todoist","todoist":true}"#,
    )
    .unwrap();
    assert!(old.todoist && !old.clickup);
    assert!(old.tasks_only());
    let a = Account {
        id: 8,
        server: crate::sync::clickup::API.into(),
        username: "ClickUp".into(),
        home: Some(crate::sync::clickup::API.into()),
        clickup: true,
        ..Default::default()
    };
    let back: Account = serde_json::from_str(&serde_json::to_string(&a).unwrap()).unwrap();
    assert!(back.clickup && !back.todoist);
    assert!(back.tasks_only());
    assert_eq!(back.service(), "ClickUp");
    assert_eq!(back.icon(), crate::icons::CLICKUP);
    assert_eq!(
        back.label(),
        "ClickUp",
        "a token account shows its service, not a server"
    );
    assert!(!Account::default().tasks_only());
}

#[test]
fn a_synced_lists_title_starts_with_its_service() {
    let mut d = empty();
    d.accounts = vec![
        Account {
            id: 50,
            todoist: true,
            ..Default::default()
        },
        Account {
            id: 51,
            server: "https://dav.example.org".into(),
            ..Default::default()
        },
    ];
    d.lists = vec![
        TaskList {
            id: 1,
            name: "Inbox".into(),
            account: Some(50),
            ..Default::default()
        },
        TaskList {
            id: 2,
            name: "Home".into(),
            account: Some(51),
            ..Default::default()
        },
        TaskList {
            id: 3,
            name: "Mine".into(),
            ..Default::default()
        },
    ];
    assert_eq!(d.list_title(1), "Todoist - Inbox");
    d.accounts.push(Account {
        id: 52,
        clickup: true,
        ..Default::default()
    });
    d.lists.push(TaskList {
        id: 4,
        name: "Work / Launch".into(),
        account: Some(52),
        ..Default::default()
    });
    assert_eq!(d.list_title(4), "ClickUp - Work / Launch");
    assert_eq!(d.list_title(2), "CalDAV - Home");
    assert_eq!(d.list_title(3), "Mine");
    // the name itself is kept as it was, for the editor and the server
    assert_eq!(d.list_look(1).0, "Inbox");
}

#[test]
fn old_where_lines_become_places() {
    let mut d = empty();
    d.tasks.push(Task {
        id: 70,
        title: "Write".into(),
        notes: "Where: Library\nChapter two".into(),
        ..Default::default()
    });
    d.events.push(Event {
        id: 71,
        title: "Lunch".into(),
        notes: "Where: Corner café\r\nBring the list".into(),
        ..Default::default()
    });
    d.events.push(Event {
        id: 72,
        title: "Call".into(),
        notes: "Say where: at home".into(),
        ..Default::default()
    });
    // a place already set is left alone, notes and all
    d.events.push(Event {
        id: 73,
        notes: "Where: Old".into(),
        place: Place::named("New"),
        ..Default::default()
    });
    let d = Data::from_json(&serde_json::to_string(&d).unwrap()).unwrap();
    let t = d.task(70).unwrap();
    assert_eq!(
        (t.place.clone(), t.notes.as_str()),
        (Place::named("Library"), "Chapter two")
    );
    let e = d.event(71).unwrap();
    assert_eq!(
        (e.place.clone(), e.notes.as_str()),
        (Place::named("Corner café"), "Bring the list")
    );
    assert_eq!(
        (
            d.event(72).unwrap().place.clone(),
            d.event(72).unwrap().notes.as_str()
        ),
        (None, "Say where: at home")
    );
    assert_eq!(
        (
            d.event(73).unwrap().place.clone(),
            d.event(73).unwrap().notes.as_str()
        ),
        (Place::named("New"), "Where: Old")
    );
    // saved and read again, it stays put, with its spot on the map
    let mut d = d;
    d.event_mut(71).unwrap().place.as_mut().unwrap().geo = Some((48.85, 2.35));
    let json = serde_json::to_string(&d).unwrap();
    let again = Data::from_json(&json).unwrap();
    assert_eq!(
        again.event(71).unwrap().place,
        Some(Place {
            text: "Corner café".into(),
            geo: Some((48.85, 2.35)),
            ..Default::default()
        })
    );
    assert!(
        !json.contains("\"geo\":null"),
        "no place, no spot: nothing is written"
    );
}

#[test]
fn a_service_without_places_keeps_the_one_here() {
    let mut d = empty();
    d.lists.push(TaskList {
        id: 60,
        ..Default::default()
    });
    d.tasks.push(Task {
        id: 61,
        list: 60,
        title: "Old".into(),
        place: Place::named("Gym"),
        uid: Some("t".into()),
        href: Some("/t".into()),
        ..Default::default()
    });
    d.events.push(Event {
        id: 62,
        task_id: Some(61),
        title: "Old".into(),
        place: Place::named("Gym"),
        ..Default::default()
    });
    // Todoist sends no place
    let task = crate::ics::FeedTask {
        uid: "t".into(),
        title: "New".into(),
        href: Some("/t".into()),
        place: None,
        ..Default::default()
    };
    d.apply_tasks(
        60,
        crate::sync::Delta {
            tasks: vec![task.clone()],
            ..Default::default()
        },
    );
    assert_eq!(d.task(61).unwrap().place, Place::named("Gym"));
    assert_eq!(
        d.event(62).unwrap().place,
        Place::named("Gym"),
        "its block too"
    );
    // a server that keeps places and has none clears it
    d.apply_tasks(
        60,
        crate::sync::Delta {
            tasks: vec![crate::ics::FeedTask {
                place: Some(None),
                ..task
            }],
            ..Default::default()
        },
    );
    assert_eq!(d.task(61).unwrap().place, None);
    assert_eq!(d.event(62).unwrap().place, None);
}

#[test]
fn deadlines_go_by_priority_until_put_in_order_by_hand() {
    let mut d = empty();
    let day = ymd(11, 20);
    let due = |id: u64, priority: u8| Task {
        id,
        title: format!("t{id}"),
        due: Some(day),
        priority,
        ..Default::default()
    };
    // none, low, high, medium; a finished one and one due elsewhere are left out
    d.tasks = vec![
        due(1, 0),
        due(2, 7),
        due(3, 1),
        due(4, 5),
        Task {
            done: true,
            ..due(5, 1)
        },
        Task {
            due: Some(ymd(11, 21)),
            ..due(6, 1)
        },
    ];
    assert_eq!(d.deadlines_on(day), vec![3, 4, 2, 1]);

    // by hand: the low one first, the high one last
    d.order_deadlines(day, &[2, 1, 4, 3]);
    assert_eq!(d.deadlines_on(day), vec![2, 1, 4, 3]);

    // a new one goes before the first of a lower priority: here the low one
    d.tasks.push(due(7, 4));
    assert_eq!(d.deadlines_on(day), vec![7, 2, 1, 4, 3]);

    // an order kept for another day does not count once the due date moves
    d.task_mut(1).unwrap().due_order = Some((ymd(11, 19), 0));
    assert_eq!(d.deadlines_on(day), vec![7, 2, 4, 3, 1]);
}

#[test]
fn new_tasks_go_to_the_picked_default_list() {
    let mut d = empty();
    d.lists.push(TaskList {
        id: 7,
        name: "Work".into(),
        ..Default::default()
    });
    d.lists.push(TaskList {
        id: 8,
        name: "Shared".into(),
        read_only: true,
        ..Default::default()
    });
    // the Inbox unless another is picked
    assert_eq!(d.default_list(), 0);
    d.prefs.default_list = Some(7);
    assert_eq!(d.default_list(), 7);
    // one that can't take tasks, or is gone, is the Inbox again
    d.prefs.default_list = Some(8);
    assert_eq!(d.default_list(), 0);
    d.prefs.default_list = Some(99);
    assert_eq!(d.default_list(), 0);
    // a removed list's tasks go to the default list
    d.lists.push(TaskList {
        id: 9,
        name: "Old".into(),
        ..Default::default()
    });
    d.tasks.push(Task {
        id: 1,
        list: 9,
        ..Default::default()
    });
    d.prefs.default_list = Some(7);
    assert_eq!(d.removed_tasks_go(9), "Its tasks go to Work");
    assert_eq!(
        d.removed_tasks_go(7),
        format!("Its tasks go to {}", d.prefs.inbox_name())
    );
    d.remove_own_list(9);
    assert_eq!(d.task(1).unwrap().list, 7);
    // and to the Inbox when it was the default
    d.tasks.push(Task {
        id: 2,
        list: 7,
        ..Default::default()
    });
    d.remove_own_list(7);
    assert_eq!(d.task(2).unwrap().list, 0);
}

#[test]
fn a_second_copy_of_the_app_cannot_take_the_data() {
    let dir = std::env::temp_dir().join(format!("katlendar-lock-{}", std::process::id()));
    let p = dir.join("katlendar.lock");
    let first = super::data::lock_at(&p).unwrap();
    assert!(first.is_some());
    assert_eq!(super::data::lock_at(&p).err(), Some(AlreadyOpen));
    // once the first copy is gone, the next one opens
    drop(first);
    assert!(super::data::lock_at(&p).unwrap().is_some());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn settings_from_a_newer_version_survive_an_older_one() {
    let p: Prefs =
        serde_json::from_str(r#"{"default_list": 7, "some_new_setting": {"on": true}}"#).unwrap();
    assert_eq!(p.default_list, Some(7));
    let back: serde_json::Value =
        serde_json::from_str(&serde_json::to_string(&p).unwrap()).unwrap();
    assert_eq!(back["some_new_setting"]["on"], true);
    assert_eq!(back["default_list"], 7);
}

#[test]
fn a_block_takes_the_first_colour_of_the_priority_list() {
    let mut d = empty();
    let cal = d.first_own_calendar();
    let cal_col = d.calendar_color(cal);
    d.lists.push(TaskList {
        id: 4242,
        color: [1, 2, 3],
        ..Default::default()
    });
    d.tasks.push(Task {
        id: 1,
        list: 4242,
        tags: vec!["Admin".into()],
        ..Default::default()
    });
    d.set_tag_color("admin", Some([7, 7, 7]));
    let block = Event {
        task_id: Some(1),
        calendar: cal,
        ..Default::default()
    };
    // lists first, as before
    assert_eq!(d.event_color(&block), [1, 2, 3]);
    let s = |source, on| SourcePref { source, on };
    d.prefs.color_order = vec![
        s(ColorSource::Tags, true),
        s(ColorSource::Calendars, true),
        s(ColorSource::Lists, true),
    ];
    assert_eq!(d.event_color(&block), [7, 7, 7]);
    // a source switched off is passed over
    d.prefs.color_order[0].on = false;
    assert_eq!(d.event_color(&block), cal_col);
    // and with none on, the main colour
    d.prefs.color_order.iter_mut().for_each(|p| p.on = false);
    assert_eq!(d.event_color(&block), d.main_color());
    // a colour picked for the task or the block always wins
    d.task_mut(1).unwrap().color = Some([9, 9, 9]);
    assert_eq!(d.event_color(&block), [9, 9, 9]);
    assert_eq!(
        d.event_paint(&Event {
            color: Some([4, 4, 4]),
            ..block
        }),
        BlockPaint::Solid([4, 4, 4])
    );
}

#[test]
fn a_missing_source_is_added_to_the_priority_list_once() {
    let mut p = Prefs::default();
    p.color_order = vec![
        SourcePref {
            source: ColorSource::Calendars,
            on: false,
        },
        SourcePref {
            source: ColorSource::Calendars,
            on: true,
        },
    ];
    let order = p.color_order();
    assert_eq!(order.len(), 3);
    assert_eq!(
        order[0],
        SourcePref {
            source: ColorSource::Calendars,
            on: false
        }
    );
    assert!(order[1..].iter().all(|o| o.on));
}

#[test]
fn a_dynamic_block_is_a_gradient_of_its_colours() {
    let (l, t, c) = ([1, 1, 1], [2, 2, 2], [3, 3, 3]);
    let all = BlockColors {
        list: Some(l),
        tag: Some(t),
        cal: Some(c),
    };
    // the list along the top, the tag from the bottom left, the calendar from the bottom right
    assert_eq!(all.corners(), Some([l, l, t, c]));
    assert_eq!(
        BlockColors { tag: None, ..all }.corners(),
        Some([l, l, c, c])
    );
    assert_eq!(
        BlockColors { list: None, ..all }.corners(),
        Some([t, c, t, c])
    );
    assert_eq!(BlockColors::default().corners(), None);

    let mut p = Prefs {
        block_scheme: BlockScheme::Dynamic,
        ..Default::default()
    };
    assert_eq!(
        p.paint_of(&all, [0, 0, 0]),
        BlockPaint::Gradient([l, l, t, c])
    );
    // one colour alone is no gradient
    assert_eq!(
        p.paint_of(
            &BlockColors {
                cal: Some(c),
                ..Default::default()
            },
            [0, 0, 0]
        ),
        BlockPaint::Solid(c)
    );
    // a source switched off leaves the gradient
    p.color_order = vec![SourcePref {
        source: ColorSource::Tags,
        on: false,
    }];
    assert_eq!(
        p.paint_of(&all, [0, 0, 0]),
        BlockPaint::Gradient([l, l, c, c])
    );
    p.block_scheme = BlockScheme::Primary;
    assert_eq!(p.paint_of(&all, [0, 0, 0]), BlockPaint::Solid(l));
}

#[test]
fn a_tag_has_a_colour_of_its_own_until_one_is_picked() {
    let mut d = empty();
    assert_eq!(d.tag_color("Admin"), auto_tag_color("admin"));
    assert_ne!(
        auto_tag_color("admin"),
        EVENT_COLORS[EVENT_COLORS.len() - 1].0,
        "never the grey"
    );
    d.set_tag_color("ADMIN", Some([7, 7, 7]));
    assert_eq!(d.tag_color("admin"), [7, 7, 7]);
    d.set_tag_color("admin", None);
    assert_eq!(d.tag_color("admin"), auto_tag_color("admin"));
}

#[test]
fn a_picked_tag_colour_follows_a_rename_and_goes_with_a_removal() {
    let mut d = empty();
    d.tasks.push(Task {
        id: 1,
        tags: vec!["old".into(), "gone".into()],
        ..Default::default()
    });
    d.set_tag_color("old", Some([7, 7, 7]));
    d.set_tag_color("gone", Some([8, 8, 8]));
    d.rename_tags(&["old".into()], "new");
    assert_eq!(d.tag_picked("new"), Some([7, 7, 7]));
    assert_eq!(d.tag_picked("old"), None);
    d.remove_tags(&["gone".into()]);
    assert_eq!(d.tag_picked("gone"), None);
}

#[test]
fn a_colour_is_written_and_read_as_hex() {
    assert_eq!(hex([0x9f, 0x7f, 0xa7]), "#9f7fa7");
    assert_eq!(parse_hex(" #9F7FA7 "), Some([0x9f, 0x7f, 0xa7]));
    assert_eq!(parse_hex("9f7fa7"), Some([0x9f, 0x7f, 0xa7]));
    assert_eq!(parse_hex("#3585e1ff"), Some([0x35, 0x85, 0xe1]));
    assert_eq!(parse_hex("#f80"), Some([0xff, 0x88, 0x00]));
    for bad in ["", "#", "#12345", "#gg0000", "#1234567", "#éé0000"] {
        assert_eq!(parse_hex(bad), None, "{bad}");
    }
    assert_eq!(parse_hex(&hex([1, 2, 3])), Some([1, 2, 3]));
}

#[test]
fn a_synced_calendar_follows_its_servers_colour_until_one_is_picked_here() {
    use crate::sync::RemoteCalendar;
    let now = ymd(11, 16).and_hms_opt(9, 0, 0).unwrap();
    let mut d = empty();
    let remote = |color: [u8; 3]| RemoteCalendar {
        id: "/cal/".into(),
        name: "Work".into(),
        color: Some(color),
        events: true,
        tasks: true,
        ..Default::default()
    };
    let both = |d: &Data| {
        let c = d
            .calendars
            .iter()
            .find(|c| c.remote_id.as_deref() == Some("/cal/"))
            .unwrap()
            .color;
        let l = d
            .lists
            .iter()
            .find(|l| l.remote_id.as_deref() == Some("/cal/"))
            .unwrap()
            .color;
        (c, l)
    };
    d.take_calendar_list(9, None, &[remote([1, 1, 1])], now);
    let cal = d
        .calendars
        .iter()
        .find(|c| c.remote_id.is_some())
        .unwrap()
        .id;
    d.add_synced_list(9, "/cal/".into(), "Work", Some([1, 1, 1]), false);
    // changed on the server: it comes in
    d.take_calendar_list(9, None, &[remote([2, 2, 2])], now);
    assert_eq!(both(&d), ([2, 2, 2], [2, 2, 2]));
    // picked here: it stays, whatever the server does next
    d.calendars.iter_mut().find(|c| c.id == cal).unwrap().color = [5, 5, 5];
    d.lists
        .iter_mut()
        .find(|l| l.remote_id.is_some())
        .unwrap()
        .color = [6, 6, 6];
    d.take_calendar_list(9, None, &[remote([3, 3, 3])], now);
    assert_eq!(both(&d), ([5, 5, 5], [6, 6, 6]));

    // data from before the server's colour was kept: followed only while they match
    let (mut color, mut taken) = ([1, 1, 1], None);
    follow_color(&mut color, &mut taken, Some([2, 2, 2]));
    assert_eq!(
        (color, taken),
        ([1, 1, 1], None),
        "maybe picked here: left alone"
    );
    color = [2, 2, 2];
    follow_color(&mut color, &mut taken, Some([2, 2, 2]));
    follow_color(&mut color, &mut taken, Some([4, 4, 4]));
    assert_eq!((color, taken), ([4, 4, 4], Some([4, 4, 4])));
    // a server that gives none changes nothing
    follow_color(&mut color, &mut taken, None);
    assert_eq!(color, [4, 4, 4]);
}

#[test]
fn an_event_takes_the_colour_of_the_label_it_carries_on_its_server() {
    use crate::sync::{Delta, LabelDelta};
    let mut d = empty();
    let cal = d.first_own_calendar();
    let cal_col = d.calendar_color(cal);
    let gym = EventLabel {
        id: "L1".into(),
        name: "Gym".into(),
        color: [9, 9, 9],
    };
    let ev = |id: u64, uid: &str, rid: Option<&str>| Event {
        id,
        calendar: cal,
        uid: Some(uid.into()),
        recurrence_id: rid.map(str::to_string),
        ..Default::default()
    };
    let (plain, series_day, moved_day) = (
        ev(1, "a", None),
        ev(2, "s", Some("20261118T090000Z")),
        ev(3, "s", Some("20261119T090000Z")),
    );
    let labels = |events: Vec<(&str, Option<&str>)>, full: bool| Delta {
        labels: Some(LabelDelta {
            labels: vec![
                gym.clone(),
                EventLabel {
                    id: "L2".into(),
                    color: [8, 8, 8],
                    ..Default::default()
                },
            ],
            events: events
                .into_iter()
                .map(|(k, l)| (k.to_string(), l.map(str::to_string)))
                .collect(),
            full,
            state: Some("t".into()),
        }),
        ..Default::default()
    };
    d.apply(
        cal,
        labels(
            vec![
                ("a", Some("L1")),
                ("s", Some("L1")),
                ("s 20261119T090000Z", Some("L2")),
            ],
            true,
        ),
    );
    assert_eq!(d.event_label(&plain), Some(&gym));
    assert_eq!(d.event_color(&plain), [9, 9, 9]);
    assert_eq!(d.event_paint(&plain), BlockPaint::Solid([9, 9, 9]));
    // an occurrence carries its series' label, or its own
    assert_eq!(d.event_color(&series_day), [9, 9, 9]);
    assert_eq!(d.event_color(&moved_day), [8, 8, 8]);
    // a colour picked here comes first
    assert_eq!(
        d.event_color(&Event {
            color: Some([1, 2, 3]),
            ..plain.clone()
        }),
        [1, 2, 3]
    );
    assert_eq!(d.calendar(cal).unwrap().labels_state.as_deref(), Some("t"));
    // a change takes one off; a full read starts over
    d.apply(cal, labels(vec![("a", None)], false));
    assert_eq!(d.event_color(&plain), cal_col);
    assert_eq!(d.event_color(&series_day), [9, 9, 9]);
    d.apply(cal, labels(vec![("a", Some("L2"))], true));
    assert_eq!(
        (d.event_color(&plain), d.event_color(&series_day)),
        ([8, 8, 8], cal_col)
    );
    // a pull that could not read the labels leaves them
    d.apply(cal, Delta::default());
    assert_eq!(d.event_color(&plain), [8, 8, 8]);
    // kept with the calendar, and nothing written for one without
    let json = serde_json::to_string(&d).unwrap();
    let again = Data::from_json(&json).unwrap();
    assert_eq!(again.event_color(&plain), [8, 8, 8]);
    assert!(!serde_json::to_string(&Calendar::default())
        .unwrap()
        .contains("labels"));
}

#[test]
fn the_panel_names_a_tasks_next_block_else_its_last() {
    let mut d = empty();
    assert!(
        d.shown_block(5, hm(8, 0)).is_none(),
        "no block, nothing named"
    );
    for (id, h) in [(1, 9), (2, 14), (3, 11)] {
        d.events.push(Event {
            id,
            task_id: Some(5),
            start: hm(h, 0),
            end: hm(h + 1, 0),
            calendar: 1,
            ..Default::default()
        });
    }
    let shown = |d: &Data, now| d.shown_block(5, now).map(|(e, n)| (e.id, n));
    assert_eq!(shown(&d, hm(8, 0)), Some((1, 3)), "the first still ahead");
    assert_eq!(shown(&d, hm(9, 30)), Some((1, 3)), "one under way counts");
    assert_eq!(shown(&d, hm(10, 0)), Some((3, 3)), "by time, not by id");
    assert_eq!(shown(&d, hm(20, 0)), Some((2, 3)), "all past: the last");
}

fn starting_on(first_day: u8) -> Prefs {
    Prefs {
        first_day,
        ..Prefs::default()
    }
}

/// The number of the week `(y, m, d)` is in, with weeks starting on
/// `first_day` (0 for Sunday).
fn week_no(first_day: u8, (y, m, d): (i32, u32, u32)) -> u32 {
    starting_on(first_day).week_number(NaiveDate::from_ymd_opt(y, m, d).unwrap())
}

#[test]
fn a_week_is_numbered_by_most_of_its_days() {
    // Sunday 20 to Saturday 26 December 2026
    assert_eq!(week_no(0, (2026, 12, 20)), 52);
    assert_eq!(week_no(0, (2026, 12, 26)), 52);
    assert_eq!(week_no(0, (2026, 12, 19)), 51);
    // from Monday that Sunday ends week 51, and from Saturday it is in 52
    assert_eq!(week_no(1, (2026, 12, 20)), 51);
    assert_eq!(week_no(1, (2026, 12, 21)), 52);
    assert_eq!(week_no(6, (2026, 12, 18)), 51);
    assert_eq!(week_no(6, (2026, 12, 19)), 52);
    assert_eq!(week_no(6, (2026, 12, 25)), 52);
}

#[test]
fn week_numbers_at_the_turn_of_the_year() {
    // 2026 has a week 53
    assert_eq!(week_no(1, (2026, 12, 28)), 53);
    assert_eq!(week_no(1, (2027, 1, 3)), 53);
    assert_eq!(week_no(1, (2027, 1, 4)), 1);
    assert_eq!(week_no(0, (2026, 12, 27)), 53);
    assert_eq!(week_no(0, (2027, 1, 2)), 53);
    assert_eq!(week_no(0, (2027, 1, 3)), 1);
    assert_eq!(week_no(6, (2026, 12, 26)), 53);
    assert_eq!(week_no(6, (2027, 1, 1)), 53);
    assert_eq!(week_no(6, (2027, 1, 2)), 1);
    // 2027 has none
    assert_eq!(week_no(1, (2027, 12, 31)), 52);
    assert_eq!(week_no(1, (2028, 1, 3)), 1);
    assert_eq!(week_no(0, (2028, 1, 1)), 52);
    assert_eq!(week_no(0, (2028, 1, 2)), 1);
    assert_eq!(week_no(6, (2027, 12, 31)), 52);
    assert_eq!(week_no(6, (2028, 1, 1)), 1);
}

/// A view of a few days asks for its first day's number, so every day of
/// a week has to give the one the week view shows.
#[test]
fn every_day_of_a_week_has_its_number() {
    let from = NaiveDate::from_ymd_opt(2025, 12, 1).unwrap();
    for first_day in 0..7 {
        let p = starting_on(first_day);
        for d in from.iter_days().take(3 * 366) {
            let week: Vec<u32> = p
                .week_start(d)
                .iter_days()
                .take(7)
                .map(|d| d.iso_week().week())
                .collect();
            let n = p.week_number(d);
            let days = week.iter().filter(|w| **w == n).count();
            assert!(days >= 4, "{d}, weeks from {first_day}: W{n} of {week:?}");
            if first_day == 1 {
                assert_eq!(n, d.iso_week().week(), "{d}");
            }
        }
    }
}

/// Two lists of one account, a synced calendar, and a task "t" in the first
/// list with a block that is past, one ahead, and one ahead on the server.
fn scheduled_in_a_synced_list() -> Data {
    let mut d = empty();
    d.next_id = 1000;
    d.accounts.push(Account {
        id: 50,
        ..Default::default()
    });
    d.calendars.push(Calendar {
        id: 51,
        account: Some(50),
        ..Default::default()
    });
    for id in [60, 70] {
        d.lists.push(TaskList {
            id,
            account: Some(50),
            sync_state: Some("s".into()),
            ..Default::default()
        });
    }
    d.tasks.push(Task {
        id: 61,
        list: 60,
        title: "Report".into(),
        uid: Some("t".into()),
        href: Some("/60/t".into()),
        ..Default::default()
    });
    for (id, day, calendar) in [(62, 12, 4), (63, 18, 4), (64, 19, 51)] {
        let remote = calendar == 51;
        d.events.push(Event {
            id,
            task_id: Some(61),
            title: "Report".into(),
            start: ymd(11, day).and_hms_opt(9, 0, 0).unwrap(),
            end: ymd(11, day).and_hms_opt(10, 0, 0).unwrap(),
            calendar,
            remote,
            href: remote.then(|| "/cal/64".into()),
            etag: remote.then(|| "1".into()),
            ..Default::default()
        });
    }
    d
}

fn pulled(uids: &[&str]) -> crate::sync::Delta {
    crate::sync::Delta {
        full: true,
        tasks: uids
            .iter()
            .map(|u| crate::ics::FeedTask {
                uid: u.to_string(),
                title: "Report".into(),
                href: Some(format!("/new/{u}")),
                ..Default::default()
            })
            .collect(),
        ..Default::default()
    }
}

fn noon() -> NaiveDateTime {
    ymd(11, 16).and_hms_opt(12, 0, 0).unwrap()
}

#[test]
fn a_task_deleted_on_the_server_frees_the_time_ahead_and_keeps_the_past() {
    let mut d = scheduled_in_a_synced_list();
    // a block left from long ago, and one of a task that stays
    let mut old = d.event(63).unwrap().clone();
    (old.id, old.task_id) = (80, Some(999));
    d.events.push(old);
    d.apply_tasks(60, pulled(&[]));
    assert!(d.task(61).is_none());
    assert_eq!(d.events.len(), 4, "the blocks wait for the other lists");
    // the note of it is kept with the data
    let mut d = Data::from_json(&serde_json::to_string(&d).unwrap()).unwrap();
    d.apply_tasks(70, pulled(&[]));
    d.settle_dropped(50, noon());
    let past = d.event(62).expect("what was done stays on the calendar");
    assert_eq!(past.task_id, None, "as an ordinary event");
    assert!(d.event(63).is_none() && d.event(64).is_none());
    assert_eq!(
        d.outbox,
        vec![PendingDelete {
            calendar: 51,
            href: "/cal/64".into(),
            etag: Some("1".into())
        }],
        "the one on the server goes there too"
    );
    assert!(
        d.event(80).is_some(),
        "only this pull's tasks are looked at"
    );
    assert!(d.dropped.is_empty());
}

#[test]
fn the_blocks_of_a_task_moved_to_another_list_follow_it() {
    // whichever of the two lists is read first
    for order in [[60, 70], [70, 60]] {
        let mut d = scheduled_in_a_synced_list();
        for list in order {
            d.apply_tasks(list, pulled(if list == 70 { &["t"] } else { &[] }));
        }
        d.settle_dropped(50, noon());
        assert_eq!(d.tasks.len(), 1);
        let id = d.tasks[0].id;
        assert_eq!(d.tasks[0].list, 70);
        assert_eq!(d.events.len(), 3, "{order:?}");
        assert!(d.events.iter().all(|e| e.task_id == Some(id)));
        assert!(d.outbox.is_empty() && d.dropped.is_empty());
    }
}

/// Closed and opened again.
fn reopened(d: &Data) -> Data {
    Data::from_json(&serde_json::to_string(d).unwrap()).unwrap()
}

/// So many minutes after nine on the day of [`noon`], in UTC.
fn after_nine(minutes: i64) -> chrono::DateTime<chrono::Utc> {
    ymd(11, 16).and_hms_opt(9, 0, 0).unwrap().and_utc() + Duration::minutes(minutes)
}

/// The task of [`scheduled_in_a_synced_list`], ten minutes worked on, never
/// timed by itself, and with a timer that began at nine: for its block then,
/// or by hand where it has no block at all.
fn timed_in_a_synced_list(blocks: bool) -> Data {
    let mut d = scheduled_in_a_synced_list();
    if blocks {
        let mut on = d.event(62).unwrap().clone();
        on.id = 65;
        on.start = after_nine(0).naive_utc();
        on.end = after_nine(120).naive_utc();
        d.events.push(on);
    } else {
        d.events.clear();
    }
    d.focus.worked.insert(61, 600);
    d.focus.off.insert(61);
    let start = crate::focus::FocusAction::Start { task: Some(61) };
    let s = d.focus_act_in(start, after_nine(0), &chrono::Utc).unwrap();
    assert_eq!(s.block, blocks.then_some(65));
    d
}

#[test]
fn the_time_worked_and_a_timer_follow_a_moved_task_with_blocks_or_without() {
    use crate::focus::{FocusAction, Phase};
    let zone = &chrono::Utc;
    for (blocks, paused) in [(true, false), (true, true), (false, false), (false, true)] {
        // whichever of the two lists is read first
        for order in [[60, 70], [70, 60]] {
            let case = format!("blocks {blocks}, paused {paused}, {order:?}");
            let mut d = timed_in_a_synced_list(blocks);
            if paused {
                d.focus_act_in(FocusAction::Pause, after_nine(5), zone)
                    .unwrap();
            }
            let rev = d.focus.rev;
            for (i, list) in order.into_iter().enumerate() {
                d.apply_tasks(list, pulled(if list == 70 { &["t"] } else { &[] }));
                // what the window does after each of them, and the next start
                let now = after_nine(5 + i as i64);
                assert_eq!(d.focus_settle_in(now, zone, true), [], "{case}");
                d = reopened(&d);
                assert_eq!(d.focus_settle_in(now, zone, true), [], "{case}");
                let s = d.focus_state_in(now, zone);
                assert_eq!((s.state, s.paused), (Phase::Work, paused), "{case}");
                assert_eq!(s.title.as_deref(), Some("Report"), "{case}");
                assert_eq!(s.block, blocks.then_some(65), "{case}");
                let part = if paused { 5 } else { 5 + i as i64 };
                assert_eq!(s.worked_s, (10 + part) * 60, "{case}");
            }
            assert!(d.dropped.is_empty(), "{case}");
            let [t] = &d.tasks[..] else {
                panic!("one task: {case}")
            };
            assert_eq!((t.list, t.id == 61), (70, false), "{case}");
            let id = t.id;
            assert_eq!(d.focus.run.as_ref().unwrap().task, id, "{case}");
            assert_eq!(d.focus_worked_s(61, after_nine(6)), 0, "nothing twice");
            assert!(d.focus.off.contains(&id) && d.focus.off.len() == 1);
            assert!(d.focus.rev > rev, "a reader that waits hears of it");
            // and it can be stopped, with all of the time kept
            let last = after_nine(20);
            if paused {
                d.focus_act_in(FocusAction::Continue, after_nine(15), zone)
                    .unwrap();
            }
            d.focus_act_in(FocusAction::Stop, last, zone).unwrap();
            let worked = if paused { 20 } else { 30 };
            assert_eq!(d.focus_worked_s(id, last), worked * 60, "{case}");
            assert_eq!(d.focus.worked.len(), 1, "{case}");
        }
    }
}

#[test]
fn each_thing_kept_of_a_moved_task_without_a_block_is_enough_to_follow_it() {
    for order in [[60, 70], [70, 60]] {
        for what in ["worked", "off"] {
            let mut d = scheduled_in_a_synced_list();
            d.events.clear();
            if what == "worked" {
                d.focus.worked.insert(61, 600);
            } else {
                d.focus.off.insert(61);
            }
            for list in order {
                d.apply_tasks(list, pulled(if list == 70 { &["t"] } else { &[] }));
                d = reopened(&d);
            }
            let id = d.tasks[0].id;
            let worked: Vec<_> = d.focus.worked.into_iter().collect();
            let off: Vec<_> = d.focus.off.into_iter().collect();
            if what == "worked" {
                assert_eq!((worked, off), (vec![(id, 600)], vec![]), "{order:?}");
            } else {
                assert_eq!((worked, off), (vec![], vec![id]), "{order:?}");
            }
            assert!(d.dropped.is_empty());
        }
    }
}

#[test]
fn the_time_worked_follows_a_task_whose_whole_list_went() {
    for (blocks, edited) in [(true, false), (false, false), (false, true)] {
        let mut d = timed_in_a_synced_list(blocks);
        d.task_mut(61).unwrap().dirty = edited;
        assert_eq!(d.drop_synced_list(50, 60), edited as usize);
        d = reopened(&d);
        assert_eq!(d.focus_settle_in(after_nine(5), &chrono::Utc, true), []);
        d.apply_tasks(70, pulled(&["t"]));
        d.settle_dropped(50, noon());
        let id = d.tasks.iter().find(|t| t.list == 70).unwrap().id;
        assert_eq!(d.focus_worked_s(id, after_nine(5)), 900);
        assert!(d.focus.off.contains(&id));
        // the edit kept in the Inbox begins anew
        assert_eq!(d.focus_worked_s(61, after_nine(5)), 0);
        assert!(d.dropped.is_empty());
    }
}

#[test]
fn a_kept_copy_without_a_block_has_the_time_worked() {
    let mut d = timed_in_a_synced_list(false);
    d.task_mut(61).unwrap().notes = "Written here".into();
    d.take_push_results(60, vec![crate::sync::PushResult::TaskConflict { task: 61 }]);
    d.apply_tasks(60, pulled(&[]));
    d.settle_dropped(50, noon());
    assert_eq!((d.tasks.len(), d.tasks[0].list), (1, 0), "the Inbox copy");
    let id = d.tasks[0].id;
    assert_eq!(d.focus_worked_s(id, after_nine(5)), 900);
    assert!(d.focus.off.contains(&id) && d.dropped.is_empty());
}

#[test]
fn a_timer_ends_and_its_time_goes_with_a_task_deleted_on_the_server() {
    use crate::focus::{End, Phase, What};
    let zone = &chrono::Utc;
    for blocks in [true, false] {
        let mut d = timed_in_a_synced_list(blocks);
        d.focus.worked.insert(999, 60);
        d.apply_tasks(60, pulled(&[]));
        d = reopened(&d);
        assert_eq!(d.dropped.len(), 1, "until the other list is read");
        assert_eq!(d.focus_worked_s(61, after_nine(5)), 900);
        d.apply_tasks(70, pulled(&[]));
        let rev = d.focus.rev;
        d.settle_dropped(50, noon());
        assert!(d.dropped.is_empty() && d.tasks.is_empty());
        let told: Vec<What> = d
            .focus_settle_in(after_nine(5), zone, true)
            .into_iter()
            .map(|c| c.what)
            .collect();
        assert_eq!(told, [What::Ended(End::Gone)]);
        let s = d.focus_state_in(after_nine(5), zone);
        assert_eq!((s.state, s.title), (Phase::Off, None));
        assert!(d.focus.rev > rev, "a reader that waits hears of it");
        // later pulls bring nothing of it back
        for list in [60, 70] {
            d.apply_tasks(list, pulled(&[]));
            d.settle_dropped(50, noon());
        }
        assert!(d.dropped.is_empty() && d.tasks.is_empty());
        d = reopened(&d);
        assert!(d.focus.worked.is_empty() && d.focus.off.is_empty());
    }
}

#[test]
fn a_task_with_nothing_to_hand_over_is_not_waited_for() {
    let mut d = scheduled_in_a_synced_list();
    d.events.clear();
    d.focus.worked.insert(999, 600);
    d.apply_tasks(60, pulled(&[]));
    assert!(d.tasks.is_empty() && d.dropped.is_empty());
}

#[test]
fn a_timer_can_be_stopped_while_its_task_is_looked_for() {
    use crate::focus::{FocusAction, Phase};
    let zone = &chrono::Utc;
    let mut d = timed_in_a_synced_list(true);
    d.focus.off.clear();
    d.apply_tasks(60, pulled(&[]));
    let pause = d.focus_act_in(FocusAction::Pause, after_nine(5), zone);
    assert!(pause.unwrap().paused);
    let on = d.focus_act_in(FocusAction::Start { task: None }, after_nine(5), zone);
    assert!(!on.unwrap().paused);
    d.focus_act_in(FocusAction::Stop, after_nine(5), zone)
        .unwrap();
    d.apply_tasks(70, pulled(&["t"]));
    // its block is still on, but doesn't start the timer again
    assert_eq!(d.focus_settle_in(after_nine(6), zone, true), []);
    let s = d.focus_state_in(after_nine(6), zone);
    assert_eq!(s.state, Phase::Off);
    assert_eq!(d.focus_worked_s(d.tasks[0].id, after_nine(6)), 900);
}

#[test]
fn the_kept_copy_of_an_edit_takes_the_blocks_of_the_task_deleted_there() {
    let mut d = scheduled_in_a_synced_list();
    d.task_mut(61).unwrap().notes = "Written here".into();
    d.take_push_results(60, vec![crate::sync::PushResult::TaskConflict { task: 61 }]);
    d.apply_tasks(60, pulled(&[]));
    d.settle_dropped(50, noon());
    assert_eq!((d.tasks.len(), d.tasks[0].list), (1, 0), "the Inbox copy");
    let id = d.tasks[0].id;
    assert_eq!(d.events.len(), 3);
    assert!(d.events.iter().all(|e| e.task_id == Some(id)));
}

#[test]
fn a_block_that_cannot_be_deleted_on_its_server_becomes_an_event() {
    let mut d = scheduled_in_a_synced_list();
    d.calendar_mut(51).unwrap().read_only = true;
    d.apply_tasks(60, pulled(&[]));
    d.settle_dropped(50, noon());
    assert_eq!(d.event(64).unwrap().task_id, None);
    assert!(d.event(63).is_none() && d.outbox.is_empty());
}

#[test]
fn removing_a_list_leaves_blocks_that_wait_for_their_task() {
    let mut d = scheduled_in_a_synced_list();
    d.apply_tasks(60, pulled(&[]));
    d.lists.push(TaskList {
        id: 75,
        account: Some(50),
        ..Default::default()
    });
    d.remove_synced_list(75);
    assert_eq!(d.events.len(), 3);
    d.remove_account(50);
    assert!(d.events.is_empty() && d.dropped.is_empty());
}

/// A folder for one test's files, and the two files in it.
fn files(name: &str) -> (std::path::PathBuf, std::path::PathBuf, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!("katlendar-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (data, config) = (dir.join("data.json"), dir.join("config.json"));
    (dir, data, config)
}

/// Writes the settings with one of them changed; gives the file's text.
fn with_setting(file: &std::path::Path, key: &str, value: serde_json::Value) -> String {
    let text = std::fs::read_to_string(file).unwrap();
    let mut v: serde_json::Value = serde_json::from_str(&text).unwrap();
    v[key] = value;
    std::fs::write(file, v.to_string()).unwrap();
    v.to_string()
}

fn set_aside_files(dir: &std::path::Path) -> usize {
    std::fs::read_dir(dir)
        .unwrap()
        .filter(|e| {
            let name = e.as_ref().unwrap().file_name();
            name.to_string_lossy().contains("unreadable")
        })
        .count()
}

#[test]
fn one_unreadable_setting_costs_no_other() {
    let (dir, data_file, config_file) = files("one-setting");
    let mut d = empty();
    d.prefs.hour12 = true;
    d.prefs.ui_scale = 1.5;
    d.prefs.keybinds.insert("plan".into(), "Ctrl+P".into());
    d.prefs.unknown.insert("newer".into(), 7.into());
    for (key, bad) in [
        ("theme", serde_json::json!("HighContrast")),
        ("open_places_in", serde_json::json!("Waze")),
        ("day_max_events", serde_json::json!(-1)),
    ] {
        d.save_to(&data_file, &config_file);
        let text = with_setting(&config_file, key, bad);
        let (read, aside) = Data::start(&data_file, &config_file, ymd(11, 16));
        assert!(read.prefs.hour12 && read.prefs.ui_scale == 1.5, "{key}");
        assert_eq!(read.prefs.keybinds["plan"], "Ctrl+P");
        assert_eq!(read.prefs.unknown["newer"], 7);
        assert!(read.prefs.theme == Theme::System && read.prefs.day_max_events == 4);
        assert_eq!(aside.len(), 1, "said");
        assert!(aside[0].what == Kept::Settings && aside[0].why == Why::Unknown);
        let copy = aside[0].copy.clone().expect("a copy");
        assert_eq!(std::fs::read_to_string(&copy).unwrap(), text);
        // met again before it was saved over: no second copy
        let again = Data::start(&data_file, &config_file, ymd(11, 16)).1;
        assert_eq!(again[0].copy, Some(copy));
    }
    // three different files were met, and none was lost
    assert_eq!(set_aside_files(&dir), 3);

    // no settings file at all is nothing to speak of
    std::fs::remove_file(&config_file).unwrap();
    assert!(Data::open(&data_file, &config_file).unwrap().1.is_none());
    // one that is no JSON gives the defaults
    std::fs::write(&config_file, "{\"hour12\": tr").unwrap();
    let (read, why) = Data::open(&data_file, &config_file).unwrap();
    assert!(!read.prefs.hour12 && why == Some(Why::Damaged));
    let _ = std::fs::remove_dir_all(&dir);
}

/// The kinds of choice the notifications add: one that only a later version
/// knows costs neither the other notifications nor any other setting.
#[test]
fn a_notification_choice_of_a_newer_version_costs_only_itself() {
    let (dir, data_file, config_file) = files("newer-notify");
    let mut d = empty();
    d.prefs.hour12 = true;
    d.prefs.notify.titles = false;
    d.save_to(&data_file, &config_file);
    let mut notify = serde_json::to_value(&d.prefs.notify).unwrap();
    notify["all_day"] = serde_json::json!({"day_before": 1080});
    notify["calendars"] = serde_json::json!([
        {"id": 1, "on": false, "before": {"at_noon": true}},
        {"id": 2, "on": true, "before": {"min": 15}},
    ]);
    notify["lists"] = serde_json::json!([{"id": 3, "on": true, "before": "never"}]);
    with_setting(&config_file, "notify", notify);
    let (read, why) = Data::open(&data_file, &config_file).unwrap();
    assert_eq!(why, Some(Why::Unknown), "so the file is copied first");
    let (p, usual) = (&read.prefs, NotifyPrefs::default());
    assert!(p.hour12 && !p.notify.titles);
    assert!(p.notify.all_day == usual.all_day);
    let before = |of: &[NotifyFor]| {
        let one = |n: &NotifyFor| (n.id, n.on, n.before);
        of.iter().map(one).collect::<Vec<_>>()
    };
    assert_eq!(
        before(&p.notify.calendars),
        [(1, false, Lead::Usual), (2, true, Lead::Min(15))]
    );
    assert_eq!(before(&p.notify.lists), [(3, true, Lead::Never)]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_bad_entry_in_a_list_or_map_costs_only_itself() {
    let (dir, data_file, config_file) = files("bad-entry");
    let mut d = empty();
    d.prefs.hour12 = true;
    d.save_to(&data_file, &config_file);
    let json = |t: &str| serde_json::from_str::<serde_json::Value>(t).unwrap();
    with_setting(
        &config_file,
        "keybinds",
        json(r#"{"plan": "Ctrl+P", "focus": {"keys": ["F9"]}, "undo": "Ctrl+Z"}"#),
    );
    with_setting(
        &config_file,
        "color_order",
        json(
            r#"[{"source": "Tags", "on": true}, {"source": "Focus", "on": true}, {"source": "Calendars", "on": false}]"#,
        ),
    );
    with_setting(
        &config_file,
        "tag_colors",
        json(r#"{"home": [1, 2, 3], "work": "teal"}"#),
    );
    with_setting(
        &config_file,
        "calendar_maps",
        json(
            r#"[{"calendar": 1, "provider": "Petal", "open_in": "OpenStreetMap"}, {"calendar": 2}]"#,
        ),
    );
    let p = Data::open(&data_file, &config_file).unwrap().0.prefs;
    assert!(p.hour12);
    assert_eq!(p.keybinds.len(), 2);
    assert_eq!(p.keybinds["undo"], "Ctrl+Z");
    let sources: Vec<_> = p.color_order.iter().map(|s| (s.source, s.on)).collect();
    assert_eq!(
        sources,
        [(ColorSource::Tags, true), (ColorSource::Calendars, false)]
    );
    assert_eq!(p.tag_colors.len(), 1);
    assert_eq!(p.calendar_maps.len(), 2);
    assert!(p.calendar_maps[0].provider.is_none());
    assert_eq!(p.calendar_maps[0].open_in, Some(OpenIn::OpenStreetMap));
    let _ = std::fs::remove_dir_all(&dir);
}

/// The settings a later version adds, met by this one: new names are kept as
/// they are, and a new choice under an old name costs that one only.
#[test]
fn settings_of_a_newer_version_are_kept() {
    let (dir, data_file, config_file) = files("newer");
    let mut d = empty();
    d.prefs.hour12 = true;
    d.save_to(&data_file, &config_file);
    let json = |t: &str| serde_json::from_str::<serde_json::Value>(t).unwrap();
    let new = json(
        r#"{"on": true, "all_day": {"day_before": 1080}, "calendars": [{"id": 1, "on": true, "before": {"min": 15}}]}"#,
    );
    with_setting(&config_file, "from_later", new.clone());
    with_setting(&config_file, "from_later_min", 25.into());
    let (read, why) = Data::open(&data_file, &config_file).unwrap();
    assert!(why.is_none(), "nothing to say");
    read.save_to(&data_file, &config_file);
    let p = Data::open(&data_file, &config_file).unwrap().0.prefs;
    assert_eq!(p.unknown["from_later"], new);
    assert_eq!(p.unknown["from_later_min"], 25);

    with_setting(&config_file, "initial_view", "Year".into());
    let (read, why) = Data::open(&data_file, &config_file).unwrap();
    assert_eq!(why, Some(Why::Unknown));
    assert!(read.prefs.hour12 && read.prefs.initial_view == View::Week);
    assert_eq!(read.prefs.unknown["from_later"], new);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn unreadable_data_is_set_aside_and_an_empty_calendar_shown() {
    let (dir, data_file, config_file) = files("unreadable-data");
    let mut d = empty();
    d.prefs.hour12 = true;
    d.save_to(&data_file, &config_file);
    let text = std::fs::read_to_string(&data_file).unwrap();
    let mut newer: serde_json::Value = serde_json::from_str(&text).unwrap();
    newer["calendars"] = serde_json::json!([{"id": 1, "name": ["new"]}]);
    for (bad, why) in [
        (text[..text.len() - 5].to_string(), Why::Damaged),
        (String::new(), Why::Damaged),
        (newer.to_string(), Why::Unknown),
    ] {
        std::fs::write(&data_file, &bad).unwrap();
        assert_eq!(
            Data::open(&data_file, &config_file).err(),
            Some(LoadError::Unreadable(why))
        );
        let (blank, aside) = Data::start(&data_file, &config_file, ymd(11, 16));
        assert!(blank.prefs.hour12, "the settings are still read");
        assert!(blank.events.is_empty() && blank.tasks.is_empty() && blank.lists.is_empty());
        assert_eq!(blank.calendars.len(), 1);
        assert!(blank.next_id > 1_000_000, "no id of the old data");
        assert_eq!((aside.len(), aside[0].why), (1, why));
        blank.save_to(&data_file, &config_file);
        let copy = aside[0].copy.as_ref().expect("a copy");
        assert_eq!(std::fs::read_to_string(copy).unwrap(), bad);
    }
    assert_eq!(set_aside_files(&dir), 3, "none took another's place");
    // text in another encoding is damaged, not shut
    std::fs::write(&data_file, [0xff, 0xfe, 0x00]).unwrap();
    assert_eq!(
        Data::open(&data_file, &config_file).err(),
        Some(LoadError::Unreadable(Why::Damaged))
    );

    // the first start of all says nothing and shows the sample
    std::fs::remove_file(&data_file).unwrap();
    let (sample, aside) = Data::start(&data_file, &config_file, ymd(11, 16));
    assert!(aside.is_empty() && !sample.events.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

/// One that can't be opened may be whole: it is neither copied nor moved,
/// and with no copy the window writes nothing.
#[test]
fn a_file_that_cannot_be_opened_is_left_alone() {
    let (dir, data_file, config_file) = files("shut");
    // a folder under its name can't be opened on any system, whoever asks
    std::fs::create_dir(&data_file).unwrap();
    std::fs::create_dir(&config_file).unwrap();
    let (blank, aside) = Data::start(&data_file, &config_file, ymd(11, 16));
    assert!(blank.events.is_empty());
    assert_eq!(aside.len(), 2);
    assert!(aside.iter().all(|a| a.why == Why::Shut && a.copy.is_none()));
    assert!(data_file.is_dir() && config_file.is_dir());
    assert_eq!(set_aside_files(&dir), 0);
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn a_copy_has_the_rights_of_the_file_and_a_failed_one_is_said() {
    use std::os::unix::fs::PermissionsExt;
    let (dir, data_file, config_file) = files("rights");
    let mode = |p: &std::path::Path, m| {
        std::fs::set_permissions(p, std::fs::Permissions::from_mode(m)).unwrap()
    };
    std::fs::write(&data_file, "{").unwrap();
    mode(&data_file, 0o400);
    // nothing can be made in a folder without the right to write
    mode(&dir, 0o500);
    let root = std::fs::write(dir.join("probe"), "").is_ok();
    if !root {
        let aside = Data::start(&data_file, &config_file, ymd(11, 16)).1;
        assert!(aside[0].why == Why::Damaged && aside[0].copy.is_none());
        assert_eq!(set_aside_files(&dir), 0, "no half copy");
    }
    mode(&dir, 0o700);
    let aside = Data::start(&data_file, &config_file, ymd(11, 16)).1;
    let copy = aside[0].copy.as_ref().expect("a copy");
    let got = std::fs::metadata(copy).unwrap().permissions().mode();
    assert_eq!(got & 0o777, 0o400);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn what_leaves_with_an_account_is_counted_as_it_goes() {
    let mut d = Data::sample(noon().date());
    let at = |cal: u64, id: u64| Event {
        id,
        calendar: cal,
        ..Default::default()
    };
    d.accounts.push(Account {
        id: 50,
        ..Default::default()
    });
    for (id, account, url) in [
        (51, Some(50), None),
        (52, Some(50), None),
        (53, None, Some("https://example.org/a.ics".to_string())),
    ] {
        d.calendars.push(Calendar {
            id,
            account,
            url,
            ..Default::default()
        });
    }
    d.lists.push(TaskList {
        id: 60,
        account: Some(50),
        ..Default::default()
    });
    d.tasks.push(Task {
        id: 61,
        list: 60,
        dirty: true,
        ..Default::default()
    });
    d.events.extend([
        Event {
            dirty: true,
            ..at(51, 62)
        },
        at(51, 63),
        // a block for its task in a calendar that stays
        Event {
            task_id: Some(61),
            ..at(1, 64)
        },
        at(53, 65),
    ]);
    d.frames.push(Frame {
        id: 66,
        calendar: 51,
        ..Default::default()
    });
    d.outbox.push(PendingDelete {
        calendar: 51,
        href: "/gone.ics".into(),
        etag: None,
    });
    let going = d.leaves_with_account(50);
    assert_eq!(
        going,
        Leaving {
            account: true,
            vault: false,
            calendars: 2,
            events: 2,
            lists: 1,
            tasks: 1,
            planned_here: false,
            blocks: 1,
            frames: 1,
            unsent: 3,
        }
    );
    assert_eq!(
        going.text(),
        "This removes 2 calendars with 2 events and 1 task list with 1 task from Katlendar. \
         They stay in your account. It also deletes 1 block planned for its tasks and 1 frame. \
         You can’t undo this, but you can sign in again."
    );
    assert_eq!(
        going.warning().unwrap(),
        "3 changes were not sent yet and will be lost."
    );
    // GitHub never hears of a due date, so it is not in the account
    d.account_mut(50).unwrap().github = true;
    let said = d.leaves_with_account(50).text();
    assert!(said.contains("Due dates and notes you gave these tasks go too."));
    let feed = d.leaves_with_calendar(53);
    assert_eq!(
        feed.text(),
        "This removes its 1 event from Katlendar. The calendar itself stays where it is."
    );
    assert_eq!(feed.warning(), None);
    // asking changes nothing
    assert!(d.account(50).is_some() && d.calendar(53).is_some());
}

#[test]
fn a_search_finds_the_next_of_a_repeat_and_what_is_near_first() {
    let now = NaiveDate::from_ymd_opt(2026, 12, 30)
        .unwrap()
        .and_hms_opt(10, 0, 0)
        .unwrap();
    let ev = |id: u64, title: &str, hours: i64| Event {
        id,
        title: title.into(),
        start: now + Duration::hours(hours),
        end: now + Duration::hours(hours + 1),
        ..Default::default()
    };
    let mut d = Data::sample(now.date());
    d.events.clear();
    // a weekly one of this app, one from a server, and single ones
    for week in -3..=3 {
        let mut e = ev((10 + week) as u64, "Team sync", week * 168 + 2);
        e.series = Some(1);
        d.events.push(e);
        let mut e = ev((20 + week) as u64, "Sync notes", week * 168 - 30);
        e.uid = Some("a@server".into());
        e.recurrence_id = Some(format!("{week}"));
        d.events.push(e);
    }
    d.events.push(ev(30, "Sync with the bank", -1000));
    d.events.push(ev(31, "Bike sync", -20));
    d.events.push(ev(32, "Resync the clock", 0));
    // all of today, stored without a length
    let mut e = ev(33, "All-day sync", -10);
    (e.end, e.all_day) = (e.start, true);
    d.events.push(e);
    // a repeat that is over is found by its last
    for id in [40, 41] {
        let mut e = ev(id, "Old sync", id as i64 * 10 - 1000);
        e.series = Some(2);
        d.events.push(e);
    }
    let found = |q: &str| {
        d.find_events(q, now)
            .iter()
            .map(|e| e.id)
            .collect::<Vec<_>>()
    };
    assert_eq!(found(" SYNC "), [32, 10, 33, 21, 31, 41, 30]);
    assert_eq!(found("bank"), [30]);
    assert!(found("  ").is_empty() && found("nowhere").is_empty());
}

/// Starting empty takes the sample out, with what was planned for it, and
/// leaves what the person made or named, where it is.
#[test]
fn start_empty_keeps_what_the_person_made() {
    let today = ymd(11, 16);
    let mut d = Data::sample(today);
    assert!(!d.shows_examples(), "only a first start asks");
    d.examples = true;
    assert!(d.shows_examples());
    d.plan_tasks_in(today.and_hms_opt(8, 0, 0).unwrap(), None);
    let mut all = d.clone();
    all.start_empty();
    assert!(all.is_bare() && !all.shows_examples());
    assert_eq!((all.calendars.len(), all.lists.len()), (1, 0));
    assert!(all.frames.is_empty());

    let own = d.new_id();
    let study = d.lists.iter().find(|l| l.name == "Study").unwrap().id;
    d.tasks.push(Task {
        id: own,
        title: "Read chapter 4".into(),
        list: study,
        ..Default::default()
    });
    let dentist = d.events.iter_mut().find(|e| e.title == "Dentist").unwrap();
    dentist.title = "Dentist, Mrs Lang".into();
    let (named, family) = (dentist.id, 3);
    dentist.calendar = family;
    d.start_empty();
    let left: Vec<u64> = d.tasks.iter().map(|t| t.id).collect();
    assert_eq!(left, [own]);
    let left: Vec<u64> = d.events.iter().map(|e| e.id).collect();
    assert_eq!(left, [named]);
    assert_eq!(d.lists.iter().map(|l| l.id).collect::<Vec<_>>(), [study]);
    assert!(d.calendar(family).is_some());
    assert!(!d.is_bare());
}

/// A first start says its content is an example, and keeps saying so until
/// the person answers; data from before it did is the person's own.
#[test]
fn a_first_start_is_marked_as_examples() {
    let dir = std::env::temp_dir().join(format!("katlendar-first-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (data, config) = (dir.join("data.json"), dir.join("config.json"));
    let (d, _) = Data::start(&data, &config, ymd(11, 16));
    assert!(d.shows_examples());
    let text = serde_json::to_string(&d).unwrap();
    assert!(Data::from_json(&text).unwrap().shows_examples());
    let old = serde_json::to_string(&Data::sample(ymd(11, 16))).unwrap();
    assert!(!old.contains("examples"));
    assert!(!Data::from_json(&old).unwrap().shows_examples());
    let _ = std::fs::remove_dir_all(&dir);
}
