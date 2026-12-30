//! Which block goes along when a task is put at another time, and what
//! moving it does.

use chrono::{Duration, NaiveDate, NaiveDateTime};
use katlendar_core::api::*;
use katlendar_core::focus::FocusAction;
use katlendar_core::model::*;

fn day(n: i64) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 11, 11).unwrap() + Duration::days(n)
}

fn at(n: i64, h: u32) -> NaiveDateTime {
    day(n).and_hms_opt(h, 0, 0).unwrap()
}

/// Half past one on the first day.
fn now() -> NaiveDateTime {
    at(0, 13) + Duration::minutes(30)
}

/// One's own data with a task that has a block of an hour at each time.
fn a_task(blocks: &[NaiveDateTime]) -> (Data, u64, Vec<u64>) {
    let mut d = Data::sample(day(0));
    d.events.clear();
    let id = d.tasks.iter().find(|t| !t.done).unwrap().id;
    let t = d.task_mut(id).unwrap();
    (t.due, t.repeat, t.duration_min) = (None, Repeat::None, Some(60));
    let made = blocks.iter().map(|b| schedule(&mut d, id, *b)).collect();
    (d, id, made)
}

fn schedule(d: &mut Data, task: u64, start: NaiveDateTime) -> u64 {
    match d.run(Command::ScheduleTask { task, start }, now()) {
        Ok(Outcome::TaskScheduled { event, .. }) => event,
        o => panic!("{o:?}"),
    }
}

#[test]
fn the_next_block_moves_and_one_that_is_over_stays() {
    let moves = |blocks: &[NaiveDateTime]| {
        let (d, task, made) = a_task(blocks);
        let id = d.block_to_move(task, now())?;
        Some(blocks[made.iter().position(|m| *m == id).unwrap()])
    };
    assert_eq!(moves(&[]), None);
    assert_eq!(moves(&[at(0, 9), at(-1, 9)]), None);
    assert_eq!(moves(&[at(3, 9), at(0, 9), at(1, 9)]), Some(at(1, 9)));
    // one that is on moves only when nothing is still to come
    assert_eq!(moves(&[at(0, 13)]), Some(at(0, 13)));
    assert_eq!(moves(&[at(0, 13), at(2, 9)]), Some(at(2, 9)));
}

/// A new block is right beside one the focus timer counts, a repeat's, one
/// set aside, and one on a calendar that can't be changed here.
#[test]
fn some_blocks_never_go_along() {
    let (mut d, task, made) = a_task(&[at(0, 13)]);
    d.prefs.focus_timer = true;
    let start = FocusAction::Start { task: Some(task) };
    let _ = d.run(Command::Focus { focus: start }, now());
    assert_eq!(d.focus.run.as_ref().and_then(|r| r.block), Some(made[0]));
    assert_eq!(d.block_to_move(task, now()), None);

    let kept = |change: &dyn Fn(&mut Data, u64)| {
        let (mut d, task, made) = a_task(&[at(1, 9)]);
        assert_eq!(d.block_to_move(task, now()), Some(made[0]));
        change(&mut d, made[0]);
        assert_eq!(d.block_to_move(task, now()), None);
    };
    kept(&|d, id| d.event_mut(id).unwrap().series = Some(1));
    kept(&|d, id| d.event_mut(id).unwrap().skipped = true);
    kept(&|d, id| {
        let cal = d.event(id).unwrap().calendar;
        d.calendar_mut(cal).unwrap().url = Some("https://example.org/a.ics".into());
    });
}

#[test]
fn a_moved_session_keeps_its_length_and_the_due_date_follows_the_settings() {
    let (mut d, task, made) = a_task(&[at(1, 9)]);
    let id = made[0];
    d.event_mut(id).unwrap().end = at(1, 11);
    let go = |start| Command::MoveSession { id, start };
    // its due date came from scheduling, on the first day
    assert_eq!(d.task(task).unwrap().due, Some(day(1)));
    for (rule, asks, due) in [
        (DueMove::Never, None, day(1)),
        (DueMove::Ask, Some(day(3)), day(1)),
        (DueMove::Always, None, day(3)),
    ] {
        d.prefs.due_move = rule;
        d.run(go(at(2, 8)), now()).unwrap();
        d.task_mut(task).unwrap().choose_due(Some(day(1)));
        let o = d.run(go(at(3, 14)), now()).unwrap();
        assert_eq!(
            o,
            Outcome::SessionMoved {
                start: at(3, 14),
                ask_due: asks
            }
        );
        assert!(o.message().unwrap().starts_with("Moved to"));
        assert_eq!(d.task(task).unwrap().due, Some(due));
        let e = d.event(id).unwrap();
        assert_eq!((e.start, e.end), (at(3, 14), at(3, 16)));
    }
    assert_eq!(d.events.len(), 1);
    assert_eq!(d.run(go(at(3, 14)), now()), Ok(Outcome::Unchanged));
}

#[test]
fn only_a_session_that_can_be_changed_is_moved() {
    let (mut d, _, made) = a_task(&[at(1, 9)]);
    let go = |id| Command::MoveSession {
        id,
        start: at(2, 9),
    };
    assert_eq!(d.run(go(999_999), now()), Err(Refusal::NotFound));
    let cal = d.event(made[0]).unwrap().calendar;
    d.calendar_mut(cal).unwrap().url = Some("https://example.org/a.ics".into());
    let r = d.run(go(made[0]), now());
    assert!(matches!(r, Err(Refusal::Locked { .. })));
    // an event is no session
    d.calendar_mut(cal).unwrap().url = None;
    d.event_mut(made[0]).unwrap().task_id = None;
    assert_eq!(d.run(go(made[0]), now()), Err(Refusal::NotFound));
}

/// What agents ask for by name adds a block each time, as it always did:
/// a task can have several sessions.
#[test]
fn scheduling_a_task_by_command_adds_a_block_each_time() {
    let (d, task, made) = a_task(&[at(1, 9), at(2, 9)]);
    assert_eq!(made.len(), 2);
    let mine = d.events.iter().filter(|e| e.task_id == Some(task));
    assert_eq!(mine.count(), 2);
}
