//! What becomes of a task's due date when it is unscheduled.

use chrono::{Duration, NaiveDate, NaiveDateTime};
use katlendar_core::api::*;
use katlendar_core::model::*;

fn day(n: i64) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 11, 11).unwrap() + Duration::days(n)
}

fn at(n: i64) -> NaiveDateTime {
    day(n).and_hms_opt(15, 0, 0).unwrap()
}

/// One's own data with a task that has no due date and no session.
fn a_task() -> (Data, u64) {
    let mut d = Data::sample(day(0));
    d.events.retain(|e| e.task_id.is_none());
    let id = d.tasks.iter().find(|t| !t.done).unwrap().id;
    let t = d.task_mut(id).unwrap();
    (t.due, t.repeat) = (None, Repeat::None);
    (d, id)
}

fn schedule(d: &mut Data, task: u64, start: NaiveDateTime) -> u64 {
    match d.run(Command::ScheduleTask { task, start }, at(0)) {
        Ok(Outcome::TaskScheduled { event, .. }) => event,
        o => panic!("{o:?}"),
    }
}

fn due(d: &Data, task: u64) -> Option<NaiveDate> {
    d.task(task).unwrap().due
}

/// Unschedules a session, as every way to do it does.
fn unschedule(d: &mut Data, event: u64) -> Option<DueLeft> {
    match d.run(Command::DeleteEvent { id: event }, at(0)) {
        Ok(Outcome::EventDeleted { session: true, due }) => due,
        o => panic!("{o:?}"),
    }
}

fn set_due(d: &mut Data, task: u64, day: Option<NaiveDate>) {
    d.run(Command::SetDue { task, due: day }, at(0)).unwrap();
}

/// As data from before it was kept who set a date, or from a service.
fn nobodys_due(d: &mut Data, task: u64, day: NaiveDate) {
    let t = d.task_mut(task).unwrap();
    (t.due, t.due_by) = (Some(day), None);
}

fn removed(task: u64, n: i64) -> Option<DueLeft> {
    Some(DueLeft {
        task,
        day: day(n),
        removed: true,
    })
}

fn asked(task: u64, n: i64) -> Option<DueLeft> {
    Some(DueLeft {
        task,
        day: day(n),
        removed: false,
    })
}

#[test]
fn a_due_date_from_scheduling_goes_with_the_last_session() {
    let (mut d, task) = a_task();
    let event = schedule(&mut d, task, at(2));
    assert_eq!(due(&d, task), Some(day(2)));
    let o = d.run(Command::DeleteEvent { id: event }, at(0)).unwrap();
    assert_eq!(
        o.message().as_deref(),
        Some("Session unscheduled; due date removed")
    );
    assert!(matches!(o, Outcome::EventDeleted { due, .. } if due == removed(task, 2)));
    assert_eq!(due(&d, task), None);
    // and it can start over
    let event = schedule(&mut d, task, at(4));
    assert_eq!(due(&d, task), Some(day(4)));
    assert_eq!(unschedule(&mut d, event), removed(task, 4));
}

#[test]
fn a_date_of_nobodys_is_asked_about_on_the_sessions_day_only() {
    for (n, left) in [(2, true), (1, false), (3, false)] {
        let (mut d, task) = a_task();
        nobodys_due(&mut d, task, day(n));
        d.prefs.due_move = DueMove::Never;
        let event = schedule(&mut d, task, at(2));
        let o = d.run(Command::DeleteEvent { id: event }, at(0)).unwrap();
        assert_eq!(o.message().as_deref(), Some("Session unscheduled"));
        let want = asked(task, 2).filter(|_| left);
        assert!(matches!(o, Outcome::EventDeleted { due, .. } if due == want));
        assert_eq!(due(&d, task), Some(day(n)), "it is only asked about");
    }
}

#[test]
fn a_date_a_person_set_stays_without_a_question() {
    // set on its own, on the day it is then scheduled for
    let (mut d, task) = a_task();
    set_due(&mut d, task, Some(day(2)));
    let event = schedule(&mut d, task, at(2));
    assert_eq!(unschedule(&mut d, event), None);
    assert_eq!(due(&d, task), Some(day(2)));

    // in the editor, over the one scheduling gave, and even set back to it
    let (mut d, task) = a_task();
    let event = schedule(&mut d, task, at(2));
    for n in [5, 2] {
        let mut t = d.task(task).unwrap().clone();
        t.due = Some(day(n));
        d.run(Command::SaveTask { task: t }, at(0)).unwrap();
    }
    assert_eq!(unschedule(&mut d, event), None);
    assert_eq!(due(&d, task), Some(day(2)));

    // said to be right: "Keep", or an agent setting the same day
    let (mut d, task) = a_task();
    let event = schedule(&mut d, task, at(2));
    set_due(&mut d, task, Some(day(2)));
    assert_eq!(unschedule(&mut d, event), None);
    assert_eq!(due(&d, task), Some(day(2)));

    // a new task that came with one
    let (mut d, _) = a_task();
    let request = TaskRequest {
        title: "Report".into(),
        due: Some(day(2)),
        start: Some(at(2)),
        ..Default::default()
    };
    let Ok(Outcome::TaskAdded {
        task,
        event: Some(event),
    }) = d.run(Command::CreateTask { request }, at(0))
    else {
        panic!()
    };
    assert_eq!(unschedule(&mut d, event), None);
    assert_eq!(due(&d, task), Some(day(2)));
}

#[test]
fn an_edit_of_something_else_leaves_the_date_schedulings() {
    let (mut d, task) = a_task();
    let id = schedule(&mut d, task, at(2));
    let mut t = d.task(task).unwrap().clone();
    t.title = "Renamed".into();
    d.run(Command::SaveTask { task: t.clone() }, at(0)).unwrap();
    // and beside its block
    t.priority = 1;
    let mut event = d.event(id).unwrap().clone();
    event.end += Duration::minutes(15);
    let save = Command::SaveEvent {
        event,
        task: Some(t),
        repeat: Repeat::None,
        ends: Ends::Never,
        scope: None,
        base: None,
    };
    d.run(save, at(0)).unwrap();
    assert_eq!(unschedule(&mut d, id), removed(task, 2));
}

#[test]
fn nothing_changes_while_another_session_is_there() {
    let (mut d, task) = a_task();
    let first = schedule(&mut d, task, at(2));
    let Ok(Outcome::FollowUpBooked { event: second, .. }) =
        d.run(Command::FollowUp { id: first }, at(0))
    else {
        panic!()
    };
    assert_eq!(unschedule(&mut d, first), None);
    assert_eq!(due(&d, task), Some(day(2)));
    // the last one, whichever day it is on
    assert_eq!(unschedule(&mut d, second), removed(task, 2));
    assert_eq!(due(&d, task), None);
}

#[test]
fn a_session_that_was_moved_still_takes_schedulings_date_along() {
    // to the next free time, which asks nothing
    let (mut d, task) = a_task();
    let event = schedule(&mut d, task, at(2));
    d.run(Command::RescheduleSession { id: event }, at(3))
        .unwrap();
    assert_ne!(d.event(event).unwrap().start.date(), day(2));
    assert_eq!(due(&d, task), Some(day(2)));
    assert_eq!(unschedule(&mut d, event), removed(task, 2));

    // dragged earlier or later, by each setting
    for (to, how, then) in [
        (1, DueMove::Always, 2),
        (5, DueMove::Always, 5),
        (5, DueMove::Never, 2),
        (5, DueMove::Ask, 2),
    ] {
        let (mut d, task) = a_task();
        d.prefs.due_move = how;
        let event = schedule(&mut d, task, at(2));
        let e = d.event_mut(event).unwrap();
        (e.start, e.end) = (at(to), at(to) + Duration::hours(1));
        let ask = d.after_task_scheduled(task, day(to));
        assert_eq!(ask, (how == DueMove::Ask).then(|| day(5)));
        assert_eq!(due(&d, task), Some(day(then)));
        assert_eq!(
            unschedule(&mut d, event),
            removed(task, then),
            "{to} {how:?}"
        );
    }

    // "Move due date" in answer to the question
    let (mut d, task) = a_task();
    let event = schedule(&mut d, task, at(2));
    d.move_due_along(task, day(5));
    assert_eq!(unschedule(&mut d, event), removed(task, 5));
}

/// It is still the person's deadline, only later: it neither goes nor
/// turns back to a day that may have passed.
#[test]
fn a_persons_date_moved_with_a_session_stays_where_it_is() {
    let (mut d, task) = a_task();
    d.prefs.due_move = DueMove::Always;
    set_due(&mut d, task, Some(day(1)));
    let event = schedule(&mut d, task, at(3));
    assert_eq!(due(&d, task), Some(day(3)));
    assert_eq!(unschedule(&mut d, event), None);
    assert_eq!(due(&d, task), Some(day(3)));

    // one of nobody's stays nobody's
    nobodys_due(&mut d, task, day(1));
    let event = schedule(&mut d, task, at(3));
    assert_eq!(unschedule(&mut d, event), asked(task, 3));
}

#[test]
fn repeating_and_finished_tasks_keep_theirs() {
    // a repeat counts from the due date
    let (mut d, _) = a_task();
    let event = Event {
        id: d.new_id(),
        title: "Water the plants".into(),
        start: at(2),
        end: at(2) + Duration::hours(1),
        ..Default::default()
    };
    let id = event.id;
    let add = Command::AddTaskBlock {
        event,
        task: Task::default(),
        due: None,
        repeat: Repeat::Weekly,
        ends: Ends::Never,
    };
    d.run(add, at(0)).unwrap();
    let task = d.event(id).unwrap().task_id.unwrap();
    assert_eq!(unschedule(&mut d, id), None);
    assert_eq!(due(&d, task), Some(day(2)));
    // and so does the next time, put on its day
    let Ok(Outcome::TaskToggled {
        next: Some(next), ..
    }) = d.run(Command::ToggleTask { id: task }, at(2))
    else {
        panic!()
    };
    let event = schedule(&mut d, next, at(9));
    assert_eq!(unschedule(&mut d, event), None);
    assert_eq!(due(&d, next), Some(day(9)));

    let (mut d, task) = a_task();
    let event = schedule(&mut d, task, at(2));
    d.run(Command::ToggleTask { id: task }, at(2)).unwrap();
    assert_eq!(unschedule(&mut d, event), None);
    assert_eq!(due(&d, task), Some(day(2)));
}

#[test]
fn a_block_drawn_for_a_new_task_counts_as_scheduling() {
    let (mut d, _) = a_task();
    let event = Event {
        id: d.new_id(),
        start: at(2),
        end: at(2) + Duration::hours(1),
        ..Default::default()
    };
    let id = event.id;
    let add = Command::AddTaskBlock {
        event,
        task: Task::default(),
        due: None,
        repeat: Repeat::None,
        ends: Ends::Never,
    };
    d.run(add, at(0)).unwrap();
    let task = d.event(id).unwrap().task_id.unwrap();
    assert_eq!(due(&d, task), Some(day(2)));
    assert_eq!(unschedule(&mut d, id), removed(task, 2));
}

#[test]
fn blocks_deleted_together_are_looked_at_together() {
    let (mut d, task) = a_task();
    let first = schedule(&mut d, task, at(2));
    let second = schedule(&mut d, task, at(3));
    for id in [first, second] {
        d.event_mut(id).unwrap().series = Some(900);
    }
    let mut asking = d.clone();
    nobodys_due(&mut asking, task, day(3));
    let all = Command::DeleteFromSeries {
        id: first,
        scope: SeriesScope::All,
    };
    let one = Command::DeleteFromSeries {
        id: first,
        scope: SeriesScope::This,
    };
    assert_eq!(
        d.clone().run(one, at(0)),
        Ok(Outcome::SeriesDeleted {
            count: 1,
            due: None
        })
    );
    let o = d.run(all.clone(), at(0)).unwrap();
    assert_eq!(
        o.message().as_deref(),
        Some("Deleted 2 events; due date removed")
    );
    assert_eq!(due(&d, task), None);
    assert_eq!(
        asking.run(all, at(0)),
        Ok(Outcome::SeriesDeleted {
            count: 2,
            due: asked(task, 3)
        })
    );
}

#[test]
fn the_planner_gives_dates_and_takes_none() {
    let (mut d, task) = a_task();
    d.tasks.retain(|t| t.id == task);
    let t = d.task_mut(task).unwrap();
    (t.flexible, t.earliest) = (true, None);
    d.run(Command::Plan { list: None }, at(0)).unwrap();
    let given = due(&d, task).unwrap();
    // its session has to make room, and moves
    let e = d.events.iter().find(|e| e.task_id == Some(task)).unwrap();
    let (id, start, end) = (e.id, e.start, e.end);
    let event = Event {
        id: d.new_id(),
        title: "Call".into(),
        start,
        end,
        ..Default::default()
    };
    let add = Command::AddEvent {
        event,
        repeat: Repeat::None,
        ends: Ends::Never,
    };
    d.run(add, at(0)).unwrap();
    d.run(Command::Plan { list: None }, at(0)).unwrap();
    assert_ne!(d.event(id).unwrap().start, start);
    assert_eq!(due(&d, task), Some(given));
    while let Some(e) = d.events.iter().find(|e| e.task_id == Some(task)) {
        let id = e.id;
        unschedule(&mut d, id);
    }
    assert_eq!(due(&d, task), None);
}

/// Nobody is there to be told, so a date never goes because of a sync.
#[test]
fn a_block_deleted_on_its_server_leaves_the_date() {
    use katlendar_core::sync::Delta;
    let (mut d, task) = a_task();
    let id = schedule(&mut d, task, at(2));
    let cal = d.event(id).unwrap().calendar;
    let e = d.event_mut(id).unwrap();
    (e.remote, e.uid) = (true, Some("block".into()));
    let all = Delta {
        full: true,
        ..Default::default()
    };
    d.apply(cal, all);
    assert!(!d.task_is_scheduled(task));
    assert_eq!(due(&d, task), Some(day(2)));
    // it is still scheduling's, for the next time
    let event = schedule(&mut d, task, at(2));
    assert_eq!(unschedule(&mut d, event), removed(task, 2));
}

#[test]
fn a_date_from_a_service_is_not_schedulings() {
    use katlendar_core::{ics::FeedTask, sync::Delta};
    let (mut d, task) = a_task();
    let list = d.new_id();
    d.lists.push(TaskList {
        id: list,
        ..Default::default()
    });
    let t = d.task_mut(task).unwrap();
    (t.list, t.uid, t.href) = (list, Some("u".into()), Some("h".into()));
    let event = schedule(&mut d, task, at(2));
    let pull = |d: &mut Data, n: i64| {
        d.task_mut(task).unwrap().dirty = false;
        let f = FeedTask {
            uid: "u".into(),
            title: "Report".into(),
            href: Some("h".into()),
            due: Some(day(n)),
            ..Default::default()
        };
        let delta = Delta {
            tasks: vec![f],
            ..Default::default()
        };
        d.apply_tasks(list, delta);
    };
    // the server hands back what it was sent: still scheduling's
    pull(&mut d, 2);
    assert_eq!(unschedule(&mut d.clone(), event), removed(task, 2));
    // it was changed there, and back
    pull(&mut d, 6);
    assert_eq!(unschedule(&mut d.clone(), event), None);
    pull(&mut d, 2);
    assert_eq!(unschedule(&mut d, event), asked(task, 2));
    assert_eq!(due(&d, task), Some(day(2)));
}

#[test]
fn it_is_kept_who_set_a_date_and_older_data_loads() {
    let (mut d, task) = a_task();
    let event = schedule(&mut d, task, at(2));
    let json = serde_json::to_string(&d).unwrap();
    let mut back = Data::from_json(&json).unwrap();
    assert_eq!(unschedule(&mut back, event), removed(task, 2));

    let mut old = serde_json::to_value(&d).unwrap();
    for t in old["tasks"].as_array_mut().unwrap() {
        t.as_object_mut().unwrap().remove("due_by");
    }
    let mut old = Data::from_json(&old.to_string()).unwrap();
    assert_eq!(unschedule(&mut old, event), asked(task, 2));

    // what a copy from before this says over the socket
    let said = r#"{"outcome":"event_deleted","session":true}"#;
    assert_eq!(
        serde_json::from_str::<Outcome>(said).unwrap(),
        Outcome::EventDeleted {
            session: true,
            due: None
        }
    );
}

#[test]
fn a_locked_session_and_a_plain_event_change_no_date() {
    let (mut d, task) = a_task();
    let id = schedule(&mut d, task, at(2));
    let cal = d.event(id).unwrap().calendar;
    d.calendar_mut(cal).unwrap().read_only = true;
    d.calendar_mut(cal).unwrap().account = Some(1);
    d.event_mut(id).unwrap().remote = true;
    let r = d.run(Command::DeleteEvent { id }, at(0));
    assert!(matches!(r, Err(Refusal::Locked { .. })), "{r:?}");
    assert_eq!(due(&d, task), Some(day(2)));

    let (mut d, _) = a_task();
    let plain = d.events.iter().find(|e| e.task_id.is_none()).unwrap().id;
    assert_eq!(
        d.run(Command::DeleteEvent { id: plain }, at(0)),
        Ok(Outcome::EventDeleted {
            session: false,
            due: None
        })
    );
}
