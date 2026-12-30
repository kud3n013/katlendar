use super::*;
use crate::api::{Answer, Command, Outcome, Query};
use chrono::NaiveDate;
use chrono_tz::{Europe::Berlin, Tz};

const Z: &Tz = &Berlin;

fn on(month: u32, day: u32, h: u32, m: u32) -> NaiveDateTime {
    NaiveDate::from_ymd_opt(2026, month, day)
        .unwrap()
        .and_hms_opt(h, m, 0)
        .unwrap()
}
fn local(h: u32, m: u32) -> NaiveDateTime {
    on(11, 11, h, m)
}
/// The moment it is `h:m` on the test's day.
fn at(h: u32, m: u32) -> DateTime<Utc> {
    moment(Z, local(h, m))
}
fn sec(t: DateTime<Utc>, s: i64) -> DateTime<Utc> {
    t + Duration::seconds(s)
}

/// Hours and minutes.
type Clock = (u32, u32);

/// Nothing but these tasks, each with one block (id 100 more) on the day.
fn data(blocks: &[(u64, Clock, Clock)]) -> Data {
    let mut d = Data::sample(local(0, 0).date());
    d.events.clear();
    d.tasks.clear();
    for (id, from, to) in blocks {
        d.tasks.push(Task {
            id: *id,
            title: format!("Task {id}"),
            ..Default::default()
        });
        d.events.push(Event {
            id: id + 100,
            title: format!("Task {id}"),
            start: local(from.0, from.1),
            end: local(to.0, to.1),
            calendar: 1,
            task_id: Some(*id),
            ..Default::default()
        });
    }
    d.next_id = 1000;
    d
}
fn tick(d: &mut Data, now: DateTime<Utc>) -> Vec<What> {
    let seen = d.focus_settle_in(now, Z, true);
    seen.into_iter().map(|c| c.what).collect()
}
fn act(d: &mut Data, a: FocusAction, now: DateTime<Utc>) -> Result<FocusState, Refusal> {
    d.focus_act_in(a, now, Z)
}
fn see(d: &Data, now: DateTime<Utc>) -> FocusState {
    d.focus_state_in(now, Z)
}
const START: FocusAction = FocusAction::Start { task: None };
fn work(round: u32, minutes: i64) -> What {
    What::Work { round, minutes }
}
fn over(block: u64) -> What {
    What::Ended(End::Over {
        block: Some(block),
        paused: false,
    })
}

#[test]
fn work_and_breaks_take_turns_until_the_block_ends() {
    let mut d = data(&[(1, (10, 0), (11, 0))]);
    assert_eq!(tick(&mut d, at(9, 59)), []);
    assert_eq!(d.focus_next_in(at(9, 59), Z), Some(at(10, 0)));
    assert_eq!(tick(&mut d, sec(at(10, 0), 3)), [work(1, 25)]);
    let s = see(&d, at(10, 10));
    assert_eq!((s.state, s.round, s.left_s), (Phase::Work, 1, 15 * 60));
    assert_eq!((s.task, s.block), (Some(1), Some(101)));
    assert_eq!(s.title.as_deref(), Some("Task 1"));
    assert_eq!((s.until, s.ends), (Some(at(10, 25)), Some(at(11, 0))));
    assert_eq!(d.focus_next_in(at(10, 10), Z), Some(at(10, 25)));
    assert_eq!(tick(&mut d, at(10, 25)), [What::Break { minutes: 5 }]);
    assert_eq!(tick(&mut d, at(10, 30)), [work(2, 25)]);
    assert_eq!(tick(&mut d, at(10, 55)), [What::Break { minutes: 5 }]);
    assert_eq!(tick(&mut d, at(11, 0)), [over(101)]);
    assert_eq!(see(&d, at(11, 0)).state, Phase::Off);
    assert_eq!(d.focus_worked_s(1, at(11, 0)), 50 * 60);
    assert_eq!(tick(&mut d, at(11, 1)), []);
    assert_eq!(d.focus_next_in(at(11, 1), Z), None);
}

/// However late or often it is looked at, the timer is the same.
#[test]
fn a_long_gap_gives_the_same_as_a_look_every_minute() {
    let mut often = data(&[(1, (10, 0), (12, 10))]);
    let mut once = often.clone();
    for m in 0..=97 {
        tick(&mut often, at(10, 0) + Duration::minutes(m));
    }
    tick(&mut once, at(10, 0));
    // asleep from 10:00 to 11:37
    let slept = tick(&mut once, at(11, 37));
    assert_eq!(slept.len(), 6);
    assert_eq!(often.focus, once.focus);
    let s = see(&once, at(11, 37));
    assert_eq!((s.state, s.round, s.left_s), (Phase::Work, 4, 18 * 60));
    // a reader that saves nothing sees the same from the old file
    let mut stale = data(&[(1, (10, 0), (12, 10))]);
    tick(&mut stale, at(10, 0));
    assert_eq!(see(&stale, at(11, 37)), s);
    assert_eq!(stale.focus.rev, 1, "reading changes nothing");
}

#[test]
fn a_restart_goes_on_running_or_paused() {
    let reopen = |d: &Data| {
        let mut back = Data::from_json(&serde_json::to_string(d).unwrap()).unwrap();
        back.prefs = d.prefs.clone();
        back
    };
    let mut d = data(&[(1, (10, 0), (11, 0))]);
    tick(&mut d, at(10, 0));
    let mut back = reopen(&d);
    assert_eq!(back.focus, d.focus);
    assert_eq!(tick(&mut back, at(10, 27)), [What::Break { minutes: 5 }]);
    assert_eq!(see(&back, at(10, 27)).left_s, 3 * 60);

    act(&mut d, FocusAction::Pause, at(10, 5)).unwrap();
    let mut back = reopen(&d);
    assert_eq!(tick(&mut back, at(10, 40)), []);
    let s = see(&back, at(10, 40));
    assert!(s.paused);
    assert_eq!((s.left_s, s.until), (20 * 60, None));
    act(&mut back, FocusAction::Continue, at(10, 40)).unwrap();
    // 20 minutes are left of the round, and of the block too
    assert_eq!(see(&back, at(10, 50)).left_s, 10 * 60);
    assert_eq!(back.focus_worked_s(1, at(10, 50)), 15 * 60);
}

#[test]
fn a_pause_over_the_end_of_the_block_ends_with_it() {
    let mut d = data(&[(1, (10, 0), (11, 0))]);
    tick(&mut d, at(10, 0));
    act(&mut d, FocusAction::Pause, at(10, 20)).unwrap();
    // the block has less left than the round
    assert_eq!(see(&d, at(10, 58)).left_s, 2 * 60);
    assert_eq!(d.focus_next_in(at(10, 30), Z), Some(at(11, 0)));
    let seen = d.focus_settle_in(at(12, 0), Z, true);
    let end = End::Over {
        block: Some(101),
        paused: true,
    };
    assert_eq!((seen[0].at, seen[0].what), (at(11, 0), What::Ended(end)));
    assert_eq!(seen[0].notice(true), None, "it is not in the way");
    assert_eq!(d.focus_worked_s(1, at(12, 0)), 20 * 60);
}

#[test]
fn the_middle_of_a_block_counts_from_now() {
    let mut d = data(&[(1, (10, 0), (11, 0))]);
    assert_eq!(tick(&mut d, at(10, 42)), [work(1, 18)]);
    let s = see(&d, at(10, 42));
    assert_eq!((s.left_s, s.worked_s), (18 * 60, 0));
    // a frame that came a little late does not
    let mut d = data(&[(1, (10, 0), (11, 0))]);
    tick(&mut d, at(10, 1));
    assert_eq!(see(&d, at(10, 1)).left_s, 24 * 60);
}

#[test]
fn a_block_shorter_than_a_round_is_all_work() {
    let mut d = data(&[(1, (10, 0), (10, 15))]);
    let seen = d.focus_settle_in(at(10, 0), Z, true);
    assert_eq!(seen[0].what, work(1, 15));
    assert_eq!(seen[0].notice(true).unwrap().1, "Work for 15m");
    let s = see(&d, at(10, 5));
    assert_eq!((s.left_s, s.length_s), (10 * 60, 15 * 60));
    assert_eq!(tick(&mut d, at(10, 15)), [over(101)]);
}

#[test]
fn touching_and_overlapping_blocks_take_turns() {
    // touching: the next one starts at round 1, at once
    let mut d = data(&[(1, (10, 0), (10, 30)), (2, (10, 30), (11, 0))]);
    tick(&mut d, at(10, 0));
    tick(&mut d, at(10, 25));
    assert_eq!(tick(&mut d, at(10, 30)), [over(101), work(1, 25)]);
    assert_eq!(see(&d, at(10, 30)).task, Some(2));

    // overlapping: the one that runs stays until its block ends
    let mut d = data(&[(1, (10, 0), (10, 40)), (2, (10, 20), (11, 0))]);
    tick(&mut d, at(10, 0));
    tick(&mut d, at(10, 30));
    assert_eq!(see(&d, at(10, 30)).task, Some(1));
    assert_eq!(tick(&mut d, at(10, 40)), [over(101), work(1, 20)]);
    assert_eq!(see(&d, at(10, 40)).task, Some(2));

    // at the same time: the more important one
    let mut d = data(&[(1, (10, 0), (11, 0)), (2, (10, 0), (11, 0))]);
    d.task_mut(2).unwrap().priority = 1;
    tick(&mut d, at(10, 0));
    assert_eq!(see(&d, at(10, 0)).task, Some(2));
}

#[test]
fn a_block_changed_while_it_runs() {
    let running = || {
        let mut d = data(&[(1, (10, 0), (11, 0))]);
        tick(&mut d, at(10, 0));
        d
    };
    // stretched: it goes on, with the new end
    let mut d = running();
    d.event_mut(101).unwrap().end = local(12, 0);
    assert_eq!(tick(&mut d, at(10, 10)), []);
    assert_eq!(see(&d, at(10, 10)).ends, Some(at(12, 0)));
    // stretched after it was over: it starts again
    let mut d = running();
    tick(&mut d, at(11, 0));
    d.event_mut(101).unwrap().end = local(11, 30);
    assert_eq!(tick(&mut d, at(11, 5)), [work(1, 25)]);
    // cut to end now or earlier, as "end now" does
    let mut d = running();
    d.event_mut(101).unwrap().end = local(10, 15);
    assert_eq!(tick(&mut d, at(10, 17)), [over(101)]);
    assert_eq!(d.focus_worked_s(1, at(10, 17)), 15 * 60);
    // moved to later: it ends, and starts when the block comes
    let mut d = running();
    let e = d.event_mut(101).unwrap();
    (e.start, e.end) = (local(14, 0), local(15, 0));
    assert_eq!(tick(&mut d, at(10, 10)), [What::Ended(End::Gone)]);
    assert_eq!(d.focus_next_in(at(10, 10), Z), Some(at(14, 0)));
    assert_eq!(tick(&mut d, at(14, 0)), [work(1, 25)]);
    // deleted, skipped, made all-day
    for change in [
        (|d: &mut Data| d.events.clear()) as fn(&mut Data),
        |d| d.event_mut(101).unwrap().skipped = true,
        |d| d.event_mut(101).unwrap().all_day = true,
    ] {
        let mut d = running();
        change(&mut d);
        assert_eq!(tick(&mut d, at(10, 10)), [What::Ended(End::Gone)]);
        assert_eq!(d.focus_worked_s(1, at(10, 10)), 10 * 60);
        assert_eq!(tick(&mut d, at(10, 11)), []);
    }
}

#[test]
fn a_task_ticked_off_or_deleted_elsewhere_ends_it() {
    let mut d = data(&[(1, (10, 0), (11, 0)), (2, (10, 30), (11, 30))]);
    tick(&mut d, at(10, 0));
    d.run(Command::ToggleTask { id: 1 }, local(10, 20)).unwrap();
    // even a reader that saves nothing sees that it is over
    assert_eq!(see(&d, at(10, 20)).state, Phase::Off);
    assert_eq!(tick(&mut d, at(10, 20)), [What::Ended(End::Done)]);
    assert_eq!(d.focus_worked_s(1, at(10, 20)), 20 * 60);
    assert_eq!(tick(&mut d, at(10, 30)), [work(1, 25)]);
    d.run(Command::DeleteTask { id: 2 }, local(10, 40)).unwrap();
    assert_eq!(tick(&mut d, at(10, 40)), [What::Ended(End::Gone)]);
}

#[test]
fn stop_keeps_it_from_starting_again() {
    let mut d = data(&[(1, (10, 0), (11, 0)), (2, (10, 10), (11, 10))]);
    tick(&mut d, at(10, 0));
    act(&mut d, FocusAction::Stop, at(10, 15)).unwrap();
    // nor does the other block that is on jump in
    assert_eq!(tick(&mut d, at(10, 16)), []);
    assert_eq!(d.focus_next_in(at(10, 16), Z), None);
    // moved to later, it is planned anew
    let e = d.event_mut(101).unwrap();
    (e.start, e.end) = (local(12, 0), local(13, 0));
    assert_eq!(tick(&mut d, at(12, 0)), [work(1, 25)]);
    // by hand it can be started in a stopped block
    let mut d = data(&[(1, (10, 0), (11, 0))]);
    tick(&mut d, at(10, 0));
    act(&mut d, FocusAction::Stop, at(10, 15)).unwrap();
    let s = act(&mut d, START, at(10, 20)).unwrap();
    assert_eq!((s.task, s.block, s.round), (Some(1), Some(101), 1));
    // the time worked before counts too
    assert_eq!(see(&d, at(10, 30)).worked_s, 25 * 60);
}

#[test]
fn started_by_hand() {
    let mut d = data(&[(1, (10, 0), (11, 0)), (2, (14, 0), (15, 0))]);
    assert_eq!(
        act(&mut d, START, at(9, 0)),
        Err(Refusal::NothingPlannedNow)
    );
    let two = FocusAction::Start { task: Some(2) };
    let s = act(&mut d, two, at(9, 0)).unwrap();
    assert_eq!((s.task, s.block, s.ends), (Some(2), None, None));
    // another task's block does not push it aside
    assert_eq!(tick(&mut d, at(10, 0)).len(), 4);
    assert_eq!(see(&d, at(10, 0)).task, Some(2));
    // started for the other one: it takes over
    let s = act(&mut d, FocusAction::Start { task: Some(1) }, at(10, 5)).unwrap();
    assert_eq!((s.task, s.block), (Some(1), Some(101)));
    assert_eq!(tick(&mut d, at(10, 6)), []);

    // joins its own block when that begins, and ends with it
    let mut d = data(&[(1, (10, 0), (11, 0))]);
    act(&mut d, FocusAction::Start { task: Some(1) }, at(9, 50)).unwrap();
    assert_eq!(d.focus_next_in(at(9, 50), Z), Some(at(10, 0)));
    assert_eq!(tick(&mut d, at(10, 0)), []);
    let s = see(&d, at(10, 0));
    assert_eq!((s.block, s.round, s.left_s), (Some(101), 1, 15 * 60));
    assert_eq!(tick(&mut d, at(11, 0)).last(), Some(&over(101)));

    // one that was forgotten ends
    let mut d = data(&[(1, (10, 0), (11, 0))]);
    act(&mut d, FocusAction::Start { task: Some(1) }, at(12, 0)).unwrap();
    assert_ne!(see(&d, at(19, 59)).state, Phase::Off);
    assert_eq!(see(&d, at(20, 0)).state, Phase::Off);

    d.task_mut(1).unwrap().done = true;
    let one = FocusAction::Start { task: Some(1) };
    assert_eq!(act(&mut d, one, at(20, 0)), Err(Refusal::TaskDone));
    let none = FocusAction::Start { task: Some(77) };
    assert_eq!(act(&mut d, none, at(20, 0)), Err(Refusal::NotFound));
}

/// The window and a script ask for the same at once, or cross each other.
#[test]
fn two_callers_do_not_trip_over_each_other() {
    let mut d = data(&[(1, (10, 0), (11, 0))]);
    tick(&mut d, at(10, 0));
    let first = act(&mut d, FocusAction::Pause, at(10, 5)).unwrap();
    let second = act(&mut d, FocusAction::Pause, at(10, 7)).unwrap();
    assert_eq!(first.rev, second.rev, "a second pause changes nothing");
    assert_eq!(second.left_s, 20 * 60);
    let first = act(&mut d, FocusAction::Continue, at(10, 10)).unwrap();
    let second = act(&mut d, FocusAction::Continue, at(10, 11)).unwrap();
    assert_eq!((first.rev, second.left_s), (second.rev, 19 * 60));
    // both skip the break; the second one must not cut the work
    tick(&mut d, at(10, 31));
    assert_eq!(see(&d, at(10, 31)).state, Phase::Break);
    let s = act(&mut d, FocusAction::SkipBreak, at(10, 32)).unwrap();
    assert_eq!((s.state, s.round), (Phase::Work, 2));
    let before = d.focus.clone();
    assert_eq!(
        act(&mut d, FocusAction::SkipBreak, at(10, 32)),
        Err(Refusal::NoBreak)
    );
    assert_eq!(d.focus, before, "a refusal leaves it as it was");
    act(&mut d, FocusAction::Stop, at(10, 40)).unwrap();
    let rev = d.focus.rev;
    assert_eq!(act(&mut d, FocusAction::Stop, at(10, 40)).unwrap().rev, rev);
    for gone in [
        FocusAction::Pause,
        FocusAction::Continue,
        FocusAction::SkipBreak,
    ] {
        assert_eq!(act(&mut d, gone, at(10, 41)), Err(Refusal::NoTimer));
    }
}

#[test]
fn turned_off_for_one_task_for_all_or_only_by_hand() {
    let mut d = data(&[(1, (10, 0), (11, 0))]);
    tick(&mut d, at(10, 0));
    let off = FocusAction::SetTask { task: 1, on: false };
    let s = act(&mut d, off, at(10, 5)).unwrap();
    assert_eq!(s.state, Phase::Off);
    assert_eq!(tick(&mut d, at(10, 6)), []);
    assert_eq!(d.focus_next_in(at(9, 0), Z), None);
    // asked for by hand it runs all the same
    act(&mut d, START, at(10, 7)).unwrap();
    assert_eq!(tick(&mut d, at(10, 8)), []);
    assert_eq!(see(&d, at(10, 8)).task, Some(1));
    act(&mut d, FocusAction::Stop, at(10, 9)).unwrap();
    // on again: the block that is on gets its timer
    act(
        &mut d,
        FocusAction::SetTask { task: 1, on: true },
        at(10, 10),
    )
    .unwrap();
    assert_eq!(tick(&mut d, at(10, 10)), [work(1, 25)]);

    d.prefs.focus_timer = false;
    assert_eq!(see(&d, at(10, 20)).state, Phase::Off);
    assert_eq!(tick(&mut d, at(10, 20)), [What::Ended(End::Stopped)]);
    assert!(!see(&d, at(10, 20)).enabled);
    assert_eq!(act(&mut d, START, at(10, 20)), Err(Refusal::FocusOff));

    let mut d = data(&[(1, (10, 0), (11, 0))]);
    d.prefs.focus_auto = false;
    assert_eq!(tick(&mut d, at(10, 0)), []);
    assert_eq!(act(&mut d, START, at(10, 0)).unwrap().block, Some(101));
}

#[test]
fn a_changed_length_counts_from_the_next_part() {
    let mut d = data(&[(1, (10, 0), (12, 0))]);
    tick(&mut d, at(10, 0));
    d.prefs.focus_work_min = 1;
    d.prefs.focus_break_min = 10;
    assert_eq!(tick(&mut d, at(10, 10)), []);
    assert_eq!(tick(&mut d, at(10, 25)), [What::Break { minutes: 10 }]);
    assert_eq!(tick(&mut d, at(10, 35)), [work(2, 1)]);
}

/// 25 minutes stay 25 minutes while the clocks change, and a block ends
/// when the clock on the wall says so.
#[test]
fn over_the_change_of_the_clocks() {
    // on 29 March 2026, 02:00 becomes 03:00
    let m = |h, min| moment(Z, on(3, 29, h, min));
    let mut d = data(&[(1, (10, 0), (11, 0))]);
    let e = d.event_mut(101).unwrap();
    (e.start, e.end) = (on(3, 29, 1, 50), on(3, 29, 3, 30));
    tick(&mut d, m(1, 50));
    let s = see(&d, m(1, 50));
    assert_eq!((s.until, s.left_s), (Some(m(3, 15)), 25 * 60));
    // 40 minutes in all, not 100
    assert_eq!(s.ends, Some(m(1, 50) + Duration::minutes(40)));
    assert_eq!(tick(&mut d, m(3, 15)), [What::Break { minutes: 5 }]);
    // a time that is left out is the moment the clocks go forward
    assert_eq!(m(2, 30), m(3, 0));

    // on 25 October 2026, 03:00 becomes 02:00 and the hour comes twice
    let m = |h, min| moment(Z, on(10, 25, h, min));
    let e = d.event_mut(101).unwrap();
    (e.start, e.end) = (on(10, 25, 2, 50), on(10, 25, 3, 30));
    d.focus = Focus::default();
    tick(&mut d, m(2, 50));
    let s = see(&d, m(2, 50) + Duration::minutes(10));
    assert_eq!(s.left_s, 15 * 60, "02:00 again, 10 minutes later");
    assert_eq!(s.ends, Some(m(2, 50) + Duration::minutes(100)));
}

#[test]
fn older_files_have_a_timer_that_is_on() {
    let d = data(&[(1, (10, 0), (11, 0))]);
    let mut json = serde_json::to_value(&d).unwrap();
    assert!(json.get("focus").is_none(), "nothing timed, nothing saved");
    json["prefs"] = serde_json::json!({ "snap_min": 5 });
    let mut old = Data::from_json(&json.to_string()).unwrap();
    assert_eq!(old.prefs.snap_min, 5);
    assert!(old.prefs.focus_timer && old.prefs.focus_auto);
    assert_eq!(old.prefs.focus_work_min, 25);
    assert_eq!(tick(&mut old, at(10, 0)), [work(1, 25)]);
    // and what is kept of tasks and blocks that are gone goes with them
    old.focus.worked.insert(1, 60);
    old.focus.worked.insert(9, 60);
    old.focus.off.insert(9);
    old.focus.stopped.insert(9, at(10, 0));
    let old = Data::from_json(&serde_json::to_string(&old).unwrap()).unwrap();
    assert_eq!(old.focus.worked.len(), 1);
    assert!(old.focus.off.is_empty() && old.focus.stopped.is_empty());
}

#[test]
fn the_next_time_of_a_repeating_task_starts_without_worked_time() {
    let mut d = data(&[(1, (10, 0), (11, 0))]);
    let t = d.task_mut(1).unwrap();
    t.repeat = Repeat::Daily;
    t.due = Some(local(0, 0).date());
    d.focus.off.insert(1);
    d.focus.worked.insert(1, 60);
    let Ok(Outcome::TaskToggled {
        next: Some(next), ..
    }) = d.run(Command::ToggleTask { id: 1 }, local(11, 0))
    else {
        panic!()
    };
    assert!(d.focus.off.contains(&next), "it stays without a timer");
    assert_eq!(d.focus_worked_s(next, at(11, 0)), 0);
}

/// The front door, on this computer's own time zone.
#[test]
fn through_command_and_query() {
    let mut d = data(&[(1, (10, 0), (11, 0))]);
    let Ok(Outcome::Focus { timer }) = d.run(Command::Focus { focus: START }, local(10, 0)) else {
        panic!()
    };
    assert_eq!((timer.state, timer.left_s), (Phase::Work, 25 * 60));
    let now = local(10, 26);
    let Answer::FocusTimer { timer } = d.ask(Query::FocusTimer { now }) else {
        panic!()
    };
    assert_eq!((timer.state, timer.left_s), (Phase::Break, 4 * 60));
    let json = serde_json::to_value(Answer::FocusTimer { timer }).unwrap();
    assert_eq!(json["state"], "break");
    assert_eq!(json["title"], "Task 1");
    let back: Answer = serde_json::from_value(json).unwrap();
    assert!(matches!(back, Answer::FocusTimer { .. }));
    assert!(d.focus_starts(101));
}

/// Switched off and on again right after its start, the time before is not
/// counted a second time.
#[test]
fn off_and_on_again_counts_no_moment_twice() {
    let mut d = data(&[(1, (10, 0), (11, 0))]);
    d.focus_settle_in(at(10, 0), Z, true);
    let set = |on| FocusAction::SetTask { task: 1, on };
    d.focus_act_in(set(false), sec(at(10, 0), 30), Z).unwrap();
    d.focus_act_in(set(true), sec(at(10, 0), 40), Z).unwrap();
    d.focus_settle_in(sec(at(10, 0), 40), Z, true);
    let worked = d.focus_worked_s(1, sec(at(10, 0), 70));
    assert!(worked <= 70, "{worked}");

    // the same with the whole timer
    let mut d = data(&[(1, (10, 0), (11, 0))]);
    d.focus_settle_in(at(10, 0), Z, true);
    d.prefs.focus_timer = false;
    d.focus_settle_in(sec(at(10, 0), 30), Z, true);
    d.prefs.focus_timer = true;
    d.focus_settle_in(sec(at(10, 0), 40), Z, true);
    let worked = d.focus_worked_s(1, sec(at(10, 0), 70));
    assert!(worked <= 70, "{worked}");

    // a clock set back meanwhile does not keep the next one waiting
    let mut d = data(&[(1, (10, 0), (11, 0))]);
    d.focus.ended = Some(at(12, 0));
    d.focus_settle_in(at(10, 5), Z, true);
    assert_eq!(d.focus_state_in(at(10, 5), Z).left_s, 25 * 60);
}

/// Planning again moves the sessions still to come, not the one the timer
/// runs for, and the timer starts for a moved one at its new time.
#[test]
fn planning_again_leaves_the_running_block_alone() {
    let mut d = data(&[(1, (10, 0), (11, 0)), (2, (15, 0), (15, 30))]);
    d.frames.clear();
    for t in &mut d.tasks {
        t.flexible = true;
    }
    let later = Event {
        id: 103,
        start: local(14, 0),
        end: local(14, 30),
        ..d.events[0].clone()
    };
    d.events.push(later);
    tick(&mut d, at(10, 0));
    let before = d.focus.clone();
    d.plan_tasks_in(local(10, 10), None);
    let times = |d: &Data, id| d.event(id).map(|e| (e.start, e.end));
    assert_eq!(times(&d, 101), Some((local(10, 0), local(11, 0))));
    assert_eq!(times(&d, 103), Some((local(11, 0), local(11, 30))));
    assert_eq!(times(&d, 102), Some((local(11, 30), local(12, 0))));
    assert_eq!(tick(&mut d, at(10, 10)), []);
    assert_eq!(d.focus, before);
    tick(&mut d, at(11, 0));
    assert_eq!(see(&d, at(11, 0)).block, Some(103));
    tick(&mut d, at(11, 30));
    assert_eq!(see(&d, at(11, 30)).block, Some(102));
}

/// Ticked off by mistake and undone: the round goes on, and the time in
/// between is no work.
#[test]
fn undoing_the_tick_goes_on_with_the_round() {
    let mut d = data(&[(1, (10, 0), (12, 0)), (2, (14, 0), (15, 0))]);
    let done = |d: &mut Data, on: bool| d.tasks[0].done = on;
    tick(&mut d, at(10, 0));
    // twelve minutes into the second round
    assert_eq!(tick(&mut d, at(10, 42)).len(), 2);
    done(&mut d, true);
    assert_eq!(tick(&mut d, at(10, 42)), [What::Ended(End::Done)]);
    assert!(d.focus_ticked());
    let ended = d.clone();
    done(&mut d, false);
    d.focus_go_on_in(at(10, 45), Z);
    assert_eq!(tick(&mut d, at(10, 45)), [], "no new start, so no news");
    let s = see(&d, at(10, 45));
    assert_eq!((s.state, s.round, s.left_s), (Phase::Work, 2, 13 * 60));
    assert_eq!((s.block, s.worked_s), (Some(101), 37 * 60));
    assert_eq!(tick(&mut d, at(10, 58)), [What::Break { minutes: 5 }]);
    assert_eq!(d.focus_worked_s(1, at(10, 58)), 50 * 60);

    // a break that was paused is one again, with as much left
    act(&mut d, FocusAction::Pause, at(11, 0)).unwrap();
    done(&mut d, true);
    tick(&mut d, at(11, 1));
    done(&mut d, false);
    d.focus_go_on_in(at(11, 9), Z);
    let s = see(&d, at(11, 9));
    assert_eq!((s.state, s.paused, s.left_s), (Phase::Break, true, 180));
    assert_eq!(s.worked_s, 50 * 60);

    // not after its block, and not once another timer ran
    let mut late = ended.clone();
    done(&mut late, false);
    late.focus_go_on_in(at(12, 0), Z);
    assert_eq!(see(&late, at(12, 0)).state, Phase::Off);
    let mut other = ended.clone();
    act(&mut other, FocusAction::Start { task: Some(2) }, at(10, 43)).unwrap();
    assert!(!other.focus_ticked());
    done(&mut other, false);
    other.focus_go_on_in(at(10, 44), Z);
    assert_eq!(see(&other, at(10, 44)).task, Some(2));
    // stopped by hand is not ticked off
    let mut d = data(&[(1, (10, 0), (11, 0))]);
    tick(&mut d, at(10, 0));
    act(&mut d, FocusAction::Stop, at(10, 5)).unwrap();
    d.focus_go_on_in(at(10, 6), Z);
    assert_eq!(see(&d, at(10, 6)).state, Phase::Off);
}

/// Moves block 101 to these hours, as a drag does.
fn block_to(d: &mut Data, from: Clock, to: Clock) {
    let e = d.event_mut(101).unwrap();
    (e.start, e.end) = (local(from.0, from.1), local(to.0, to.1));
}
/// The part, its round, the minutes left in it and the minutes worked.
fn brief(d: &Data, now: DateTime<Utc>) -> (Phase, u32, i64, i64) {
    let s = see(d, now);
    (s.state, s.round, s.left_s / 60, s.worked_s / 60)
}

#[test]
fn it_follows_when_the_start_of_its_block_moves() {
    use Phase::*;
    let mut d = data(&[(1, (10, 0), (12, 0))]);
    d.focus.worked.insert(1, 600);
    tick(&mut d, at(10, 0));
    assert_eq!(brief(&d, at(10, 22)), (Work, 1, 3, 32));
    // the work began later than planned
    block_to(&mut d, (10, 15), (12, 15));
    // a reader that saves nothing sees it too
    assert_eq!(brief(&d, at(10, 22)), (Work, 1, 18, 17));
    assert_eq!(tick(&mut d, at(10, 22)), [], "it is no news");
    assert_eq!(brief(&d, at(10, 22)), (Work, 1, 18, 17));
    let rev = d.focus.rev;
    assert_eq!(tick(&mut d, at(10, 23)), []);
    assert_eq!(d.focus.rev, rev, "once is enough");
    // or earlier: back in the second round, as if planned so
    block_to(&mut d, (9, 50), (12, 0));
    tick(&mut d, at(10, 23));
    assert_eq!(brief(&d, at(10, 23)), (Work, 2, 22, 10 + 28));
    assert_eq!(see(&d, at(10, 23)).ends, Some(at(12, 0)));
    // from the second round back into the first
    block_to(&mut d, (10, 20), (12, 0));
    tick(&mut d, at(10, 23));
    assert_eq!(brief(&d, at(10, 23)), (Work, 1, 22, 13));
    // only the end: the round stays as it is
    block_to(&mut d, (10, 20), (13, 0));
    assert_eq!(tick(&mut d, at(10, 24)), []);
    assert_eq!(brief(&d, at(10, 24)), (Work, 1, 21, 14));
}

#[test]
fn a_moved_block_keeps_pauses_and_skipped_breaks() {
    use Phase::*;
    // ten minutes paused
    let mut d = data(&[(1, (10, 0), (12, 0))]);
    tick(&mut d, at(10, 0));
    act(&mut d, FocusAction::Pause, at(10, 5)).unwrap();
    act(&mut d, FocusAction::Continue, at(10, 15)).unwrap();
    assert_eq!(brief(&d, at(10, 20)), (Work, 1, 15, 10));
    block_to(&mut d, (9, 55), (12, 0));
    tick(&mut d, at(10, 20));
    assert_eq!(brief(&d, at(10, 20)), (Work, 1, 10, 15));
    // still paused after the move, where it was paused
    act(&mut d, FocusAction::Pause, at(10, 20)).unwrap();
    block_to(&mut d, (10, 0), (12, 0));
    tick(&mut d, at(10, 40));
    assert!(see(&d, at(10, 40)).paused);
    assert_eq!(brief(&d, at(10, 40)), (Work, 1, 15, 10));
    act(&mut d, FocusAction::Continue, at(10, 40)).unwrap();
    assert_eq!(brief(&d, at(10, 45)), (Work, 1, 10, 15));
    // moved to begin after the pause did: nothing is done yet
    let mut d = data(&[(1, (10, 0), (12, 0))]);
    tick(&mut d, at(10, 0));
    act(&mut d, FocusAction::Pause, at(10, 5)).unwrap();
    block_to(&mut d, (10, 10), (12, 0));
    tick(&mut d, at(10, 20));
    assert_eq!(brief(&d, at(10, 20)), (Work, 1, 25, 0));

    // a break cut short by four minutes, running or paused
    for pause in [false, true] {
        let mut d = data(&[(1, (10, 0), (12, 0))]);
        tick(&mut d, at(10, 0));
        tick(&mut d, at(10, 26));
        if pause {
            act(&mut d, FocusAction::Pause, at(10, 26)).unwrap();
        }
        let skip = if pause { at(10, 28) } else { at(10, 26) };
        act(&mut d, FocusAction::SkipBreak, skip).unwrap();
        let now = skip + Duration::minutes(10);
        assert_eq!(brief(&d, now), (Work, 2, 15, 35));
        block_to(&mut d, (9, 55), (12, 0));
        tick(&mut d, now);
        assert_eq!(brief(&d, now), (Work, 2, 10, 40), "paused: {pause}");
    }
}

#[test]
fn one_started_late_or_by_hand_follows_only_to_a_later_start() {
    use Phase::*;
    let late = |d: &mut Data| assert_eq!(tick(d, at(10, 10)), [work(1, 25)]);
    let by_hand = |d: &mut Data| {
        d.prefs.focus_auto = false;
        act(d, START, at(10, 10)).unwrap();
    };
    for begin in [late as fn(&mut Data), by_hand] {
        let mut d = data(&[(1, (10, 0), (12, 0))]);
        begin(&mut d);
        for from in [(9, 30), (10, 5)] {
            block_to(&mut d, from, (12, 0));
            tick(&mut d, at(10, 20));
            assert_eq!(brief(&d, at(10, 20)), (Work, 1, 15, 10));
        }
        block_to(&mut d, (10, 15), (12, 0));
        tick(&mut d, at(10, 20));
        assert_eq!(brief(&d, at(10, 20)), (Work, 1, 20, 5));
    }
    // nor into the time of the timer before it
    let mut d = data(&[(1, (11, 0), (12, 0)), (2, (10, 0), (11, 0))]);
    tick(&mut d, at(10, 0));
    tick(&mut d, at(11, 0));
    block_to(&mut d, (10, 45), (12, 0));
    tick(&mut d, at(11, 10));
    assert_eq!(brief(&d, at(11, 10)), (Work, 1, 15, 10));
    // one begun before its block keeps what was done
    let mut d = data(&[(1, (10, 0), (12, 0))]);
    act(&mut d, FocusAction::Start { task: Some(1) }, at(9, 50)).unwrap();
    tick(&mut d, at(10, 0));
    block_to(&mut d, (10, 5), (12, 0));
    tick(&mut d, at(10, 10));
    assert_eq!(brief(&d, at(10, 10)), (Work, 1, 5, 20));
}

/// Undone, saved and handed over, it still follows its block.
#[test]
fn it_follows_after_an_undone_tick_and_a_restart() {
    let mut d = data(&[(1, (10, 0), (12, 0)), (2, (15, 0), (16, 0))]);
    tick(&mut d, at(10, 0));
    d.tasks[0].done = true;
    tick(&mut d, at(10, 10));
    d.tasks[0].done = false;
    d.focus_go_on_in(at(10, 12), Z);
    let prefs = d.prefs.clone();
    let mut d = Data::from_json(&serde_json::to_string(&d).unwrap()).unwrap();
    d.prefs = prefs;
    // another task's time comes to this one's
    d.focus.worked.insert(2, 1200);
    d.focus.hand(2, 1);
    block_to(&mut d, (10, 5), (12, 0));
    tick(&mut d, at(10, 15));
    // ten minutes since the new start, two of them after the tick
    assert_eq!(brief(&d, at(10, 15)), (Phase::Work, 1, 17, 28));
}
