//! The front door used the way a command line would: no window, no egui.

use chrono::{NaiveDate, NaiveDateTime};
use katlendar_core::api::*;
use katlendar_core::model::*;
use katlendar_core::store::{OpenError, Store};

fn day() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 11, 11).unwrap()
}

fn at(h: u32, m: u32) -> NaiveDateTime {
    day().and_hms_opt(h, m, 0).unwrap()
}

fn open_task(d: &Data) -> u64 {
    d.tasks.iter().find(|t| !t.done && d.task_is_scheduled(t.id) == false).unwrap().id
}

#[test]
fn a_task_goes_on_the_calendar_and_moves_on() {
    let mut d = Data::sample(day());
    let task = open_task(&d);
    let Ok(Outcome::TaskScheduled { event, .. }) = d.run(Command::ScheduleTask { task, start: at(15, 0) }, at(9, 0)) else { panic!() };
    assert_eq!(d.event(event).unwrap().task_id, Some(task));

    let Ok(Outcome::SessionMoved { start }) = d.run(Command::RescheduleSession { id: event }, at(9, 0)) else { panic!() };
    assert!(start >= d.event(event).map(|e| e.start).unwrap());
    let Ok(Outcome::FollowUpBooked { event: next, .. }) = d.run(Command::FollowUp { id: event }, at(9, 0)) else { panic!() };
    assert_ne!(next, event);

    assert_eq!(d.run(Command::DeleteTask { id: task }, at(9, 0)), Ok(Outcome::TaskDeleted));
    assert!(d.task(task).is_none());
    assert!(d.events.iter().all(|e| e.task_id != Some(task)), "its blocks go with it");
}

#[test]
fn a_refused_command_changes_nothing() {
    let mut d = Data::sample(day());
    let before = serde_json::to_string(&d).unwrap();
    assert_eq!(d.run(Command::DeleteEvent { id: 999_999 }, at(9, 0)), Err(Refusal::NotFound));
    let plain = d.events.iter().find(|e| e.task_id.is_none()).unwrap().id;
    assert_eq!(d.run(Command::SplitSession { id: plain }, at(9, 0)), Err(Refusal::NotRunning));
    assert_eq!(d.run(Command::RescheduleSession { id: plain }, at(9, 0)), Err(Refusal::NotFound));
    assert_eq!(serde_json::to_string(&d).unwrap(), before);
    assert_eq!(Refusal::NotFound.message(), None, "a vanished target is dropped quietly");
}

#[test]
fn ticking_a_repeating_task_leaves_the_next_one() {
    let mut d = Data::sample(day());
    let id = open_task(&d);
    let t = d.task_mut(id).unwrap();
    t.due = Some(day());
    t.repeat = Repeat::Daily;
    let Ok(Outcome::TaskToggled { done: true, next: Some(next) }) = d.run(Command::ToggleTask { id }, at(9, 0)) else { panic!() };
    assert_eq!(d.task(next).unwrap().due, Some(day().succ_opt().unwrap()));
    assert_eq!(d.task(id).unwrap().repeat, Repeat::None);
}

#[test]
fn commands_and_answers_travel_as_json() {
    let cmd = Command::DeleteFromSeries { id: 7, scope: SeriesScope::Following };
    let text = serde_json::to_string(&cmd).unwrap();
    assert_eq!(text, r#"{"command":"delete_from_series","id":7,"scope":"following"}"#);
    assert_eq!(serde_json::from_str::<Command>(&text).unwrap(), cmd);
    let d = Data::sample(day());
    let Answer::Tasks { tasks } = d.ask(Query::Tasks { list: None, open: true }) else { panic!() };
    assert!(!tasks.is_empty() && tasks.iter().all(|t| !t.done));
    let Answer::Events { events } = d.ask(Query::Agenda { from: day(), days: 7 }) else { panic!() };
    assert!(!events.is_empty());
    assert!(serde_json::to_string(&d.ask(Query::Collections)).unwrap().contains("\"answer\":\"collections\""));
}

#[test]
fn a_store_saves_each_change_and_keeps_one_writer() {
    let dir = std::env::temp_dir().join(format!("katlendar-store-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (data_file, config_file) = (dir.join("data.json"), dir.join("config.json"));
    assert_eq!(Store::open_at(data_file.clone(), config_file.clone()).err(), Some(OpenError::NoData));

    Data::sample(day()).save_to(&data_file, &config_file);
    let mut store = Store::open_at(data_file.clone(), config_file.clone()).unwrap();
    assert_eq!(Store::open_at(data_file.clone(), config_file.clone()).err(), Some(OpenError::AlreadyOpen));
    let id = open_task(&store.data);
    store.run(Command::DeleteTask { id }, at(9, 0)).unwrap();
    drop(store);

    let again = Store::open_at(data_file.clone(), config_file.clone()).unwrap();
    assert!(again.data.task(id).is_none(), "the change was saved");
    assert!(!dir.join("data.json.tmp").exists(), "a save leaves no half file behind");
    drop(again);
    let _ = std::fs::remove_dir_all(&dir);
}
