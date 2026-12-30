//! Planning again: sessions of flexible tasks may move, but planned time is
//! never lost, and what need not move stays exactly as it was.

use chrono::{Duration, NaiveDate, NaiveDateTime};
use katlendar_core::api::Command;
use katlendar_core::edits::Shadow;
use katlendar_core::model::{Account, Calendar, Data, Event, Frame, FrameFilter, Task};

/// A day and time in November 2026; the 16th is a Monday.
fn at(day: u32, hour: u32, min: u32) -> NaiveDateTime {
    NaiveDate::from_ymd_opt(2026, 11, day)
        .unwrap()
        .and_hms_opt(hour, min, 0)
        .unwrap()
}

fn empty() -> Data {
    let mut d = Data::sample(at(16, 8, 0).date());
    d.events.clear();
    d.tasks.clear();
    d.frames.clear();
    d
}

fn flexible(d: &mut Data, title: &str, minutes: i64) -> u64 {
    let id = d.new_id();
    d.tasks.push(Task {
        id,
        title: title.into(),
        duration_min: Some(minutes),
        flexible: true,
        ..Default::default()
    });
    id
}

fn block(d: &mut Data, task: u64, start: NaiveDateTime, minutes: i64) -> u64 {
    let id = d.new_id();
    d.events.push(Event {
        id,
        title: d.task(task).unwrap().title.clone(),
        start,
        end: start + Duration::minutes(minutes),
        calendar: d.task_calendar(),
        task_id: Some(task),
        ..Default::default()
    });
    id
}

fn busy(d: &mut Data, start: NaiveDateTime, end: NaiveDateTime) {
    let id = d.new_id();
    d.events.push(Event {
        id,
        title: "Busy".into(),
        start,
        end,
        ..Default::default()
    });
}

/// Every working day from the 16th to `last` is full.
fn full_until(d: &mut Data, last: u32) {
    for day in 16..=last {
        busy(d, at(day, 7, 0), at(day, 19, 0));
    }
}

/// Plans, and gives what the window says and whether it offers an undo.
fn plan(d: &mut Data, now: NaiveDateTime) -> (String, bool) {
    let done = d.run(Command::Plan { list: None }, now).unwrap();
    (done.message().unwrap(), done.changed())
}

fn times(d: &Data, id: u64) -> (NaiveDateTime, NaiveDateTime) {
    let e = d.event(id).expect("the block is still there");
    (e.start, e.end)
}

fn synced_calendar(d: &mut Data) -> u64 {
    d.accounts.push(Account {
        id: 77,
        ..Default::default()
    });
    let id = d.new_id();
    d.calendars.push(Calendar {
        id,
        name: "Shared".into(),
        account: Some(77),
        visible: true,
        ..Default::default()
    });
    id
}

#[test]
fn a_block_that_is_fine_is_left_alone() {
    let mut d = empty();
    let shared = synced_calendar(&mut d);
    let t = flexible(&mut d, "Write", 60);
    let b = block(&mut d, t, at(16, 8, 15), 60);
    let e = d.event_mut(b).unwrap();
    e.calendar = shared;
    e.href = Some("/a.ics".into());
    d.task_mut(t).unwrap().due = Some(at(20, 0, 0).date());
    let before = d.events.clone();
    let mut shadow = Shadow::of(&d);
    assert_eq!(
        plan(&mut d, at(16, 8, 1)),
        ("Nothing to plan".into(), false)
    );
    shadow.note(&mut d);
    assert_eq!(d.events, before);
    assert!(d.outbox.is_empty(), "nothing goes to the server");
}

#[test]
fn a_moved_block_stays_the_same_event_on_its_server() {
    let mut d = empty();
    let shared = synced_calendar(&mut d);
    let t = flexible(&mut d, "Write", 60);
    let b = block(&mut d, t, at(16, 8, 0), 60);
    let e = d.event_mut(b).unwrap();
    e.calendar = shared;
    e.href = Some("/a.ics".into());
    e.color = Some([1, 2, 3]);
    let mut shadow = Shadow::of(&d);
    busy(&mut d, at(16, 8, 0), at(16, 9, 0));
    shadow.note(&mut d);
    let now = at(16, 7, 0);
    assert_eq!(plan(&mut d, now), ("Moved 1 session".into(), true));
    shadow.note(&mut d);
    assert_eq!(times(&d, b), (at(16, 9, 0), at(16, 10, 0)));
    let e = d.event(b).unwrap();
    assert_eq!((e.calendar, e.color), (shared, Some([1, 2, 3])));
    assert_eq!(e.href.as_deref(), Some("/a.ics"));
    assert!(e.dirty, "sent as a change");
    assert!(d.outbox.is_empty(), "not deleted and made again");
}

#[test]
fn a_past_block_does_not_cost_the_one_ahead() {
    let mut d = empty();
    let t = flexible(&mut d, "Report", 120);
    let past = block(&mut d, t, at(13, 9, 0), 60);
    let ahead = block(&mut d, t, at(17, 9, 0), 60);
    let (said, undo) = plan(&mut d, at(16, 8, 0));
    assert_eq!((said.as_str(), undo), ("Moved 1 session", true));
    assert_eq!(times(&d, past), (at(13, 9, 0), at(13, 10, 0)));
    assert_eq!(times(&d, ahead), (at(16, 8, 0), at(16, 9, 0)));
    assert_eq!(d.events.len(), 2);
}

#[test]
fn a_block_without_a_better_time_stays() {
    let mut d = empty();
    let t = flexible(&mut d, "Report", 60);
    let b = block(&mut d, t, at(25, 9, 0), 60);
    full_until(&mut d, 24);
    let before = d.events.clone();
    assert_eq!(
        plan(&mut d, at(16, 8, 0)),
        ("Nothing to plan".into(), false)
    );
    assert_eq!(times(&d, b), (at(25, 9, 0), at(25, 10, 0)));
    assert_eq!(d.events, before);
}

#[test]
fn an_evening_block_does_not_move_to_a_later_day() {
    let mut d = empty();
    let t = flexible(&mut d, "Read", 60);
    let b = block(&mut d, t, at(16, 20, 0), 60);
    busy(&mut d, at(16, 7, 0), at(16, 19, 0));
    plan(&mut d, at(16, 8, 0));
    assert_eq!(times(&d, b), (at(16, 20, 0), at(16, 21, 0)));
}

#[test]
fn blocks_keep_the_length_they_were_given() {
    let mut d = empty();
    let t = flexible(&mut d, "Report", 60);
    let long = block(&mut d, t, at(17, 9, 0), 120);
    let second = block(&mut d, t, at(18, 9, 0), 60);
    plan(&mut d, at(16, 8, 0));
    assert_eq!(times(&d, long), (at(16, 8, 0), at(16, 10, 0)));
    assert_eq!(times(&d, second), (at(16, 10, 0), at(16, 11, 0)));
}

#[test]
fn a_task_made_longer_gets_the_missing_time() {
    let mut d = empty();
    let t = flexible(&mut d, "Report", 90);
    let b = block(&mut d, t, at(17, 9, 0), 60);
    plan(&mut d, at(16, 8, 0));
    assert_eq!(times(&d, b), (at(16, 8, 0), at(16, 9, 30)));
}

#[test]
fn a_more_urgent_task_takes_the_time_and_the_other_finds_new() {
    let mut d = empty();
    let t = flexible(&mut d, "Tidy", 60);
    let b = block(&mut d, t, at(16, 9, 0), 60);
    // the only free hour of the next three days is the one Tidy has
    busy(&mut d, at(16, 7, 0), at(16, 9, 0));
    busy(&mut d, at(16, 10, 0), at(16, 19, 0));
    busy(&mut d, at(17, 7, 0), at(17, 19, 0));
    busy(&mut d, at(18, 7, 0), at(18, 19, 0));
    let urgent = d.new_id();
    d.tasks.push(Task {
        id: urgent,
        title: "Tax".into(),
        duration_min: Some(60),
        due: Some(at(16, 0, 0).date()),
        ..Default::default()
    });
    let (said, undo) = plan(&mut d, at(16, 8, 0));
    assert_eq!(
        (said.as_str(), undo),
        ("Planned 1 session; 1 session moved", true)
    );
    let tax = d.events.iter().find(|e| e.task_id == Some(urgent)).unwrap();
    assert_eq!(tax.start, at(16, 9, 0));
    assert_eq!(
        times(&d, b),
        (at(19, 8, 0), at(19, 9, 0)),
        "further ahead than new tasks are planned, rather than nowhere"
    );
}

#[test]
fn with_no_room_at_all_the_block_stays_and_that_is_said() {
    let mut d = empty();
    let t = flexible(&mut d, "Report", 60);
    let b = block(&mut d, t, at(17, 9, 0), 60);
    full_until(&mut d, 27);
    assert_eq!(
        plan(&mut d, at(16, 8, 0)),
        (
            "Planned 0 sessions; 1 task did not fit in the next 3 days".into(),
            false
        )
    );
    assert_eq!(times(&d, b), (at(17, 9, 0), at(17, 10, 0)));
}

#[test]
fn tasks_without_a_due_date_keep_their_blocks_when_those_are_not_planned() {
    let mut d = empty();
    d.prefs.plan_without_due = false;
    let t = flexible(&mut d, "Read", 60);
    block(&mut d, t, at(17, 9, 0), 60);
    plan(&mut d, at(16, 8, 0));
    assert_eq!(d.events.len(), 1);
}

#[test]
fn repeated_locked_and_set_aside_blocks_are_not_moved() {
    let mut d = empty();
    let weekly = flexible(&mut d, "Gym", 60);
    for day in [17, 24] {
        let b = block(&mut d, weekly, at(day, 9, 0), 60);
        d.event_mut(b).unwrap().series = Some(5);
    }
    let shared = synced_calendar(&mut d);
    d.calendar_mut(shared).unwrap().read_only = true;
    let locked = flexible(&mut d, "Shift", 60);
    let b = block(&mut d, locked, at(17, 11, 0), 60);
    d.event_mut(b).unwrap().calendar = shared;
    let aside = flexible(&mut d, "Maybe", 60);
    let b = block(&mut d, aside, at(17, 13, 0), 60);
    d.event_mut(b).unwrap().skipped = true;
    let before = d.events.clone();
    plan(&mut d, at(16, 8, 0));
    assert_eq!(d.events, before);
}

#[test]
fn planning_twice_changes_nothing_more() {
    let mut d = empty();
    for (title, minutes) in [("A", 60), ("B", 240), ("C", 30), ("D", 400)] {
        flexible(&mut d, title, minutes);
    }
    busy(&mut d, at(16, 10, 0), at(16, 11, 0));
    busy(&mut d, at(17, 12, 0), at(17, 13, 0));
    plan(&mut d, at(16, 8, 0));
    let before = d.events.clone();
    assert_eq!(
        plan(&mut d, at(16, 8, 0)),
        ("Nothing to plan".into(), false)
    );
    assert_eq!(d.events, before);
}

#[test]
fn a_block_moves_into_the_frame_made_for_its_task() {
    let mut d = empty();
    let t = flexible(&mut d, "Write", 60);
    d.task_mut(t).unwrap().tags = vec!["deep".into()];
    let b = block(&mut d, t, at(16, 9, 0), 60);
    let cal = d.task_calendar();
    d.frames.push(Frame {
        id: 900,
        calendar: cal,
        enabled: true,
        days: 1 << 2,
        start_min: 9 * 60,
        end_min: 11 * 60,
        filter: FrameFilter {
            tags: vec!["deep".into()],
            ..Default::default()
        },
        ..Default::default()
    });
    plan(&mut d, at(16, 8, 0));
    assert_eq!(times(&d, b), (at(18, 9, 0), at(18, 10, 0)));
}

#[test]
fn a_session_after_its_due_date_is_said() {
    let mut d = empty();
    busy(&mut d, at(16, 7, 0), at(16, 19, 0));
    let t = flexible(&mut d, "Tax", 60);
    d.task_mut(t).unwrap().due = Some(at(16, 0, 0).date());
    assert_eq!(
        plan(&mut d, at(16, 8, 0)).0,
        "Planned 1 session. “Tax” is due today but only fits tomorrow, 08:00."
    );
}

/// Of several, the one due first is named and the others are counted; one
/// task in two pieces is one.
#[test]
fn the_most_pressing_late_task_is_named() {
    let mut d = empty();
    for day in 16..18 {
        busy(&mut d, at(day, 7, 0), at(day, 19, 0));
    }
    for (title, due) in [("Tax", 17), ("Report", 16), ("Letter", 17)] {
        let t = flexible(&mut d, title, 60);
        d.task_mut(t).unwrap().due = Some(at(due, 0, 0).date());
    }
    let text = plan(&mut d, at(16, 8, 0)).0;
    assert!(
        text.contains("“Report” is due today but only fits"),
        "{text}"
    );
    assert!(
        text.ends_with("2 more tasks come after their due dates."),
        "{text}"
    );
}

/// Many made-up weeks, planned three times each.
#[test]
fn planned_time_is_never_lost() {
    let mut seed = 7u64;
    let mut roll = |n: u64| {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        (seed >> 33) % n
    };
    for week in 0..300 {
        let mut d = empty();
        for i in 0..roll(20) {
            let from = at(16 + roll(10) as u32, 7 + roll(11) as u32, 0);
            busy(
                &mut d,
                from,
                from + Duration::minutes(30 * (1 + roll(8) as i64)),
            );
            if i % 3 == 0 {
                let t = flexible(&mut d, "New", 30 * (1 + roll(10) as i64));
                d.task_mut(t).unwrap().flexible = roll(2) == 0;
                d.task_mut(t).unwrap().priority = roll(4) as u8;
            }
        }
        for _ in 0..roll(6) {
            let t = flexible(&mut d, "Work", 30 * (1 + roll(10) as i64));
            for _ in 0..=roll(3) {
                let from = at(14 + roll(12) as u32, 7 + roll(14) as u32, 15);
                block(&mut d, t, from, 15 * (1 + roll(16) as i64));
            }
        }
        let planned = |d: &Data| -> Vec<(u64, i64)> {
            d.tasks
                .iter()
                .map(|t| {
                    let blocks = d.events.iter().filter(|e| e.task_id == Some(t.id));
                    (t.id, blocks.map(|e| e.minutes()).sum())
                })
                .collect()
        };
        for (day, hour) in [(16, 8), (17, 11), (19, 15)] {
            let before = planned(&d);
            let ids: Vec<u64> = d.events.iter().map(|e| e.id).collect();
            plan(&mut d, at(day, hour, 5));
            for ((t, was), (_, is)) in before.iter().zip(planned(&d)) {
                assert!(is >= *was, "week {week}: task {t} had {was}, has {is}");
            }
            assert!(ids.iter().all(|id| d.event(*id).is_some()));
            // a due date the plan has set may change the order once more
            let mut settled = false;
            for _ in 0..8 {
                let before = d.events.clone();
                plan(&mut d, at(day, hour, 5));
                settled = d.events == before;
                if settled {
                    break;
                }
            }
            assert!(settled, "week {week}: the plan keeps changing");
        }
    }
}
