//! The front door used the way a command line would: no window, no egui.

use chrono::{NaiveDate, NaiveDateTime};
use katlendar_core::api::*;
use katlendar_core::checklist::Spot;
use katlendar_core::model::*;
use katlendar_core::store::{OpenError, Store};

fn day() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 11, 11).unwrap()
}

fn at(h: u32, m: u32) -> NaiveDateTime {
    day().and_hms_opt(h, m, 0).unwrap()
}

fn open_task(d: &Data) -> u64 {
    d.tasks
        .iter()
        .find(|t| !t.done && d.task_is_scheduled(t.id) == false)
        .unwrap()
        .id
}

#[test]
fn a_task_goes_on_the_calendar_and_moves_on() {
    let mut d = Data::sample(day());
    let task = open_task(&d);
    let Ok(Outcome::TaskScheduled { event, .. }) = d.run(
        Command::ScheduleTask {
            task,
            start: at(15, 0),
        },
        at(9, 0),
    ) else {
        panic!()
    };
    assert_eq!(d.event(event).unwrap().task_id, Some(task));

    let Ok(Outcome::SessionMoved { start, .. }) =
        d.run(Command::RescheduleSession { id: event }, at(9, 0))
    else {
        panic!()
    };
    assert!(start >= d.event(event).map(|e| e.start).unwrap());
    let Ok(Outcome::FollowUpBooked { event: next, .. }) =
        d.run(Command::FollowUp { id: event }, at(9, 0))
    else {
        panic!()
    };
    assert_ne!(next, event);

    assert_eq!(
        d.run(Command::DeleteTask { id: task }, at(9, 0)),
        Ok(Outcome::TaskDeleted)
    );
    assert!(d.task(task).is_none());
    assert!(
        d.events.iter().all(|e| e.task_id != Some(task)),
        "its blocks go with it"
    );
}

#[test]
fn a_refused_command_changes_nothing() {
    let mut d = Data::sample(day());
    let before = serde_json::to_string(&d).unwrap();
    assert_eq!(
        d.run(Command::DeleteEvent { id: 999_999 }, at(9, 0)),
        Err(Refusal::NotFound)
    );
    let plain = d.events.iter().find(|e| e.task_id.is_none()).unwrap().id;
    assert_eq!(
        d.run(Command::SplitSession { id: plain }, at(9, 0)),
        Err(Refusal::NotRunning)
    );
    assert_eq!(
        d.run(Command::RescheduleSession { id: plain }, at(9, 0)),
        Err(Refusal::NotFound)
    );
    assert_eq!(serde_json::to_string(&d).unwrap(), before);
    assert_eq!(
        Refusal::NotFound.message(),
        None,
        "a vanished target is dropped quietly"
    );
}

#[test]
fn ticking_a_repeating_task_leaves_the_next_one() {
    let mut d = Data::sample(day());
    let id = open_task(&d);
    let t = d.task_mut(id).unwrap();
    t.due = Some(day());
    t.repeat = Repeat::Daily;
    let Ok(Outcome::TaskToggled {
        done: true,
        next: Some(next),
    }) = d.run(Command::ToggleTask { id }, at(9, 0))
    else {
        panic!()
    };
    assert_eq!(d.task(next).unwrap().due, Some(day().succ_opt().unwrap()));
    assert_eq!(d.task(id).unwrap().repeat, Repeat::None);
}

#[test]
fn commands_and_answers_travel_as_json() {
    let cmd = Command::DeleteFromSeries {
        id: 7,
        scope: SeriesScope::Following,
    };
    let text = serde_json::to_string(&cmd).unwrap();
    assert_eq!(
        text,
        r#"{"command":"delete_from_series","id":7,"scope":"following"}"#
    );
    assert_eq!(serde_json::from_str::<Command>(&text).unwrap(), cmd);
    let d = Data::sample(day());
    let Answer::Tasks { tasks } = d.ask(Query::Tasks {
        list: None,
        open: true,
    }) else {
        panic!()
    };
    assert!(!tasks.is_empty() && tasks.iter().all(|t| !t.done));
    let Answer::Events { events } = d.ask(Query::Agenda {
        from: day(),
        days: 7,
    }) else {
        panic!()
    };
    assert!(!events.is_empty());
    assert!(serde_json::to_string(&d.ask(Query::Collections))
        .unwrap()
        .contains("\"answer\":\"collections\""));
}

/// What `collections` calls read-only is what the commands refuse.
#[test]
fn read_only_collections_are_those_that_refuse() {
    let mut d = Data::sample(day());
    // subscribed, synced and read-only there, synced, and one's own
    d.calendars[0].url = Some("https://example.test/feed.ics".into());
    d.calendars[1].account = Some(900);
    d.calendars[1].read_only = true;
    d.calendars[2].account = Some(900);
    d.lists[0].account = Some(900);
    d.lists[0].read_only = true;
    let Answer::Collections { calendars, lists } = d.ask(Query::Collections) else {
        panic!()
    };
    let marks = |all: &[Collection]| all.iter().map(|c| c.read_only).collect::<Vec<_>>();
    assert_eq!(
        marks(&calendars)[..3],
        [Some(true), Some(true), Some(false)]
    );
    assert_eq!(marks(&lists)[..2], [Some(true), Some(false)]);
    for c in calendars {
        let request = EventRequest {
            title: "Probe".into(),
            start: at(9, 0),
            end: at(10, 0),
            calendar: Some(c.id),
            all_day: false,
            notes: String::new(),
        };
        let said = d.run(Command::CreateEvent { request }, at(9, 0));
        let refused = said == Err(Refusal::InvalidCalendar);
        assert_eq!(c.read_only, Some(refused), "{}: {said:?}", c.name);
    }
    for l in lists {
        let request = TaskRequest {
            title: "Probe".into(),
            list: Some(l.id),
            ..Default::default()
        };
        let said = d.run(Command::CreateTask { request }, at(9, 0));
        let refused = said == Err(Refusal::InvalidList);
        assert_eq!(l.read_only, Some(refused), "{}: {said:?}", l.name);
    }
}

/// The window and the helper programs can be of different versions.
#[test]
fn collections_are_read_across_versions() {
    let old = r#"{"answer":"collections","calendars":[{"id":1,"name":"Main","color":[1,2,3]}],"lists":[]}"#;
    let answer: Answer = serde_json::from_str(old).unwrap();
    let Answer::Collections { calendars, .. } = &answer else {
        panic!()
    };
    assert_eq!(calendars[0].read_only, None, "not known, so not claimed");
    assert_eq!(serde_json::to_string(&answer).unwrap(), old);

    // `Collection` as it was before the field
    #[derive(serde::Deserialize)]
    struct Old {
        id: u64,
        name: String,
        color: [u8; 3],
    }
    let new = Collection {
        read_only: Some(true),
        ..calendars[0].clone()
    };
    let text = serde_json::to_string(&new).unwrap();
    assert!(text.contains(r#""read_only":true"#), "{text}");
    let read: Old = serde_json::from_str(&text).unwrap();
    assert_eq!((read.id, read.name.as_str()), (1, "Main"));
    assert_eq!(read.color, [1, 2, 3]);
}

#[test]
fn a_store_saves_each_change_and_keeps_one_writer() {
    let dir = std::env::temp_dir().join(format!("katlendar-store-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (data_file, config_file) = (dir.join("data.json"), dir.join("config.json"));
    assert_eq!(
        Store::open_at(data_file.clone(), config_file.clone()).err(),
        Some(OpenError::NoData)
    );

    Data::sample(day()).save_to(&data_file, &config_file);
    let mut store = Store::open_at(data_file.clone(), config_file.clone()).unwrap();
    assert_eq!(
        Store::open_at(data_file.clone(), config_file.clone()).err(),
        Some(OpenError::AlreadyOpen)
    );
    let id = open_task(&store.data);
    store.run(Command::DeleteTask { id }, at(9, 0)).unwrap();
    drop(store);

    let again = Store::open_at(data_file.clone(), config_file.clone()).unwrap();
    assert!(again.data.task(id).is_none(), "the change was saved");
    assert!(
        !dir.join("data.json.tmp").exists(),
        "a save leaves no half file behind"
    );
    drop(again);

    // one that can't be read is not taken for none, and stays as it is
    std::fs::write(&data_file, "{").unwrap();
    assert_eq!(
        Store::open_at(data_file.clone(), config_file).err(),
        Some(OpenError::Unreadable(data_file.clone()))
    );
    assert_eq!(std::fs::read_to_string(&data_file).unwrap(), "{");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The window sets such a file aside and says so. A command that did it
/// first would leave the person without a word.
#[test]
fn a_store_leaves_settings_it_cannot_read_to_the_window() {
    let dir = std::env::temp_dir().join(format!("katlendar-settings-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (data_file, config_file) = (dir.join("data.json"), dir.join("config.json"));
    Data::sample(day()).save_to(&data_file, &config_file);
    let bad = r#"{"hour12": true, "theme": "HighContrast"}"#;
    std::fs::write(&config_file, bad).unwrap();
    let mut store = Store::open_at(data_file.clone(), config_file.clone()).unwrap();
    assert!(store.data.prefs.hour12);
    let id = open_task(&store.data);
    store.run(Command::DeleteTask { id }, at(9, 0)).unwrap();
    // a setting can't be saved without writing over the file
    let calendar = store.data.calendars[1].id;
    let set = store.run(Command::SetDefaultCalendar { id: calendar }, at(9, 0));
    assert!(set.is_err() && store.data.prefs.default_calendar.is_none());
    drop(store);
    assert_eq!(std::fs::read_to_string(&config_file).unwrap(), bad);
    assert_eq!(
        std::fs::read_dir(&dir)
            .unwrap()
            .filter(|e| e
                .as_ref()
                .unwrap()
                .path()
                .to_string_lossy()
                .contains("unreadable"))
            .count(),
        0
    );
    let (again, _) = Data::open(&data_file, &config_file).unwrap();
    assert!(again.task(id).is_none(), "the calendar and tasks are saved");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_store_refuses_to_write_without_a_lock() {
    let dir =
        std::env::temp_dir().join(format!("katlendar-lock-unavailable-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let blocker = dir.join("not-a-directory");
    std::fs::write(&blocker, b"blocker").unwrap();
    let result = Store::open_at(blocker.join("data.json"), blocker.join("config.json"));
    assert_eq!(result.err(), Some(OpenError::LockUnavailable));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn json_replacement_leaves_no_temporary_files_and_keeps_private_urls_private() {
    let dir = std::env::temp_dir().join(format!("katlendar-atomic-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let data_file = dir.join("data.json");
    let config_file = dir.join("config.json");
    let mut data = Data::sample(day());
    let calendar = data.calendars.first_mut().unwrap();
    calendar.url_secret = true;
    calendar.url = Some("https://user:password@example.test/private".into());
    data.save_to_result(&data_file, &config_file).unwrap();
    let text = std::fs::read_to_string(&data_file).unwrap();
    assert!(!text.contains("password"));
    assert!(std::fs::read_dir(&dir).unwrap().all(|entry| {
        !entry
            .unwrap()
            .file_name()
            .to_string_lossy()
            .contains(".tmp-")
    }));
    let _ = std::fs::remove_dir_all(&dir);
}

fn plain_event(d: &Data) -> Event {
    d.events
        .iter()
        .find(|e| e.task_id.is_none() && e.series.is_none() && d.locked(e).is_none() && !e.all_day)
        .unwrap()
        .clone()
}

#[test]
fn a_new_repeating_event_is_laid_out_as_one_series() {
    let mut d = Data::sample(day());
    let event = Event {
        id: d.new_id(),
        title: "Standup".into(),
        start: at(9, 0),
        end: at(9, 0),
        calendar: d.first_own_calendar(),
        ..Default::default()
    };
    let id = event.id;
    let r = d.run(
        Command::AddEvent {
            event,
            repeat: Repeat::Daily,
            ends: Ends::After(3),
        },
        at(8, 0),
    );
    assert_eq!(
        r,
        Ok(Outcome::EventsAdded {
            event: id,
            count: 3
        })
    );
    assert_eq!(r.unwrap().message().as_deref(), Some("Added 3 events"));
    let added = d.event(id).unwrap().clone();
    assert_eq!(
        added.end - added.start,
        chrono::Duration::minutes(d.prefs.snap_min),
        "an empty block gets the snap length"
    );
    let series: Vec<_> = d
        .events
        .iter()
        .filter(|e| e.series.is_some() && e.series == added.series)
        .collect();
    assert_eq!(series.len(), 3);
}

#[test]
fn a_drawn_task_block_makes_its_task() {
    let mut d = Data::sample(day());
    let event = Event {
        id: d.new_id(),
        start: at(14, 0),
        end: at(15, 0),
        ..Default::default()
    };
    let id = event.id;
    let Ok(Outcome::TaskScheduled {
        event,
        ask_due: None,
    }) = d.run(
        Command::AddTaskBlock {
            event,
            task: Task::default(),
            due: None,
            repeat: Repeat::None,
            ends: Ends::Never,
        },
        at(8, 0),
    )
    else {
        panic!()
    };
    assert_eq!(event, id);
    let block = d.event(id).unwrap();
    let task = d.task(block.task_id.unwrap()).unwrap();
    assert_eq!(
        (task.title.as_str(), task.duration_min),
        ("New task", Some(60))
    );
    assert_eq!(block.calendar, d.task_calendar());
}

#[test]
fn the_event_editor_saves_through_a_command() {
    let mut d = Data::sample(day());
    let mut ev = plain_event(&d);
    let base = ev.clone();
    ev.title = "Renamed".into();
    let save = |ev: Event, repeat| Command::SaveEvent {
        event: ev,
        task: None,
        repeat,
        ends: Ends::After(2),
        scope: None,
        base: Some(base.clone()),
    };
    assert_eq!(
        d.run(save(ev.clone(), Repeat::None), at(8, 0)),
        Ok(Outcome::EventSaved {
            event: ev.id,
            copies: 0,
            ask_due: None
        })
    );
    assert_eq!(d.event(ev.id).unwrap().title, "Renamed");
    // a repeat set in the editor lays out copies beside it
    let Ok(o @ Outcome::EventSaved { copies: 1, .. }) =
        d.run(save(ev.clone(), Repeat::Weekly), at(8, 0))
    else {
        panic!()
    };
    assert_eq!(o.message().as_deref(), Some("Added 1 event"));
    assert_eq!(d.series_others(ev.id), 1);
}

#[test]
fn a_locked_event_keeps_all_but_its_side_notes() {
    let mut d = Data::sample(day());
    let mut ev = plain_event(&d);
    let cal = ev.calendar;
    d.calendars.iter_mut().find(|c| c.id == cal).unwrap().url =
        Some("https://example.com/feed.ics".into());
    let save = |ev: &Event| Command::SaveEvent {
        event: ev.clone(),
        task: None,
        repeat: Repeat::None,
        ends: Ends::Never,
        scope: None,
        base: None,
    };
    assert_eq!(d.run(save(&ev), at(8, 0)), Ok(Outcome::Unchanged));
    assert!(
        !Outcome::Unchanged.changed(),
        "the window takes no undo step for it"
    );
    ev.title = "Not mine to rename".into();
    ev.side_notes = "bring the slides".into();
    assert_eq!(d.run(save(&ev), at(8, 0)), Ok(Outcome::SideNotesSaved));
    let kept = d.event(ev.id).unwrap();
    assert_ne!(kept.title, ev.title);
    assert_eq!(kept.side_notes, "bring the slides");
}

#[test]
fn a_task_saved_after_it_was_deleted_comes_back() {
    let mut d = Data::sample(day());
    let mut task = d.task(open_task(&d)).unwrap().clone();
    d.run(Command::DeleteTask { id: task.id }, at(8, 0))
        .unwrap();
    task.title = "Still wanted".into();
    assert_eq!(
        d.run(Command::SaveTask { task: task.clone() }, at(8, 0)),
        Ok(Outcome::TaskSaved)
    );
    assert_eq!(d.task(task.id).unwrap().title, "Still wanted");
    assert_eq!(
        d.run(
            Command::SetDue {
                task: task.id,
                due: Some(day())
            },
            at(8, 0)
        ),
        Ok(Outcome::DueSet)
    );
    assert_eq!(d.task(task.id).unwrap().due, Some(day()));
}

#[test]
fn a_frame_needs_a_day_and_one_of_ones_own_calendars() {
    let mut d = Data::sample(day());
    let id = d.new_id();
    let frame = Frame {
        id,
        days: 0,
        calendar: 999_999,
        ..Default::default()
    };
    assert_eq!(
        d.run(
            Command::SaveFrame {
                frame: frame.clone()
            },
            at(8, 0)
        ),
        Err(Refusal::NoDays)
    );
    assert_eq!(
        Refusal::NoDays.message().as_deref(),
        Some("Pick at least one day")
    );
    assert_eq!(
        d.run(
            Command::SaveFrame {
                frame: Frame { days: 1, ..frame }
            },
            at(8, 0)
        ),
        Ok(Outcome::FrameSaved { frame: id })
    );
    let saved = d.frame(id).unwrap();
    assert_eq!(
        (saved.name.as_str(), saved.calendar),
        ("Frame", d.first_own_calendar())
    );
    let Ok(o) = d.run(Command::DeleteFrame { id }, at(8, 0)) else {
        panic!()
    };
    assert_eq!(o.message().as_deref(), Some("Frame deleted"));
    assert_eq!(
        d.run(Command::DeleteFrame { id }, at(8, 0)),
        Err(Refusal::NotFound)
    );
}

#[test]
fn calendars_and_lists_come_and_go_alike() {
    let mut d = Data::sample(day());
    let Ok(Outcome::CalendarAdded { id: cal }) = d.run(
        Command::AddCalendar {
            name: "Garden".into(),
        },
        at(8, 0),
    ) else {
        panic!()
    };
    let Ok(Outcome::ListAdded { id: list }) = d.run(
        Command::AddList {
            name: "Errands".into(),
        },
        at(8, 0),
    ) else {
        panic!()
    };
    assert!(d.calendar(cal).is_some_and(|c| c.visible && c.is_local()));
    assert_eq!(d.list_title(list), "Errands");

    d.run(Command::SetDefaultCalendar { id: cal }, at(8, 0))
        .unwrap();
    d.run(Command::SetDefaultList { id: list }, at(8, 0))
        .unwrap();
    assert_eq!((d.default_calendar(), d.default_list()), (cal, list));

    let task = open_task(&d);
    d.task_mut(task).unwrap().list = list;
    assert_eq!(
        d.run(Command::RemoveList { id: list }, at(8, 0)),
        Ok(Outcome::ListRemoved {
            name: "Errands".into(),
            to: "Inbox".into(),
            tasks: 1
        })
    );
    assert_eq!(
        d.task(task).unwrap().list,
        0,
        "its tasks go to the Inbox when it was the default"
    );
    assert_eq!(
        d.run(Command::RemoveList { id: list }, at(8, 0)),
        Err(Refusal::NotFound)
    );

    let r = d.run(Command::RemoveCalendar { id: cal }, at(8, 0));
    assert_eq!(
        r,
        Ok(Outcome::CalendarRemoved {
            name: "Garden".into(),
            forget_link: false
        })
    );
    assert_eq!(
        r.unwrap().message().as_deref(),
        Some("Calendar “Garden” removed")
    );
    assert!(d.calendar(cal).is_none());
}

#[test]
fn tags_are_renamed_merged_and_removed_on_every_task() {
    let mut d = Data::sample(day());
    let (a, b) = (d.tasks[0].id, d.tasks[1].id);
    d.task_mut(a).unwrap().tags = vec!["home".into()];
    d.task_mut(b).unwrap().tags = vec!["house".into(), "home".into()];
    let tag = |d: &Data, id| d.task(id).unwrap().tags.clone();

    let Ok(o) = d.run(
        Command::RenameTags {
            from: vec!["home".into(), "house".into()],
            to: "chores".into(),
        },
        at(8, 0),
    ) else {
        panic!()
    };
    assert_eq!(
        o.message().as_deref(),
        Some("Merged 2 tags into #chores · 2 tasks changed")
    );
    assert_eq!(
        (tag(&d, a), tag(&d, b)),
        (vec!["chores".to_string()], vec!["chores".to_string()])
    );

    let Ok(o) = d.run(
        Command::RemoveTags {
            from: vec!["chores".into()],
        },
        at(8, 0),
    ) else {
        panic!()
    };
    assert_eq!(
        o.message().as_deref(),
        Some("Removed #chores · 2 tasks changed")
    );
    assert!(tag(&d, a).is_empty() && tag(&d, b).is_empty());
}

/// A task's subtasks are the `- [ ]` lines of its notes: ticking one
/// changes that line, its blocks take the notes along, and the next time
/// of a repeating task starts with its checklist unticked.
#[test]
fn subtasks_are_ticked_in_the_notes() {
    let mut d = Data::sample(day());
    let task = open_task(&d);
    let t = d.task_mut(task).unwrap();
    t.notes = "Steps:\n- [ ] Draft\n- [x] Sources\n```\n- [ ] code\n```".into();
    t.due = Some(day());
    t.repeat = Repeat::Daily;
    let Ok(Outcome::TaskScheduled { event, .. }) = d.run(
        Command::ScheduleTask {
            task,
            start: at(15, 0),
        },
        at(9, 0),
    ) else {
        panic!()
    };
    let tick = |of, index, done| Command::TickSubtask { of, index, done };
    assert_eq!(
        d.run(tick(NoteOf::Task(task), 0, true), at(9, 0)),
        Ok(Outcome::SubtaskTicked { done: 2, total: 2 })
    );
    assert!(d.task(task).unwrap().notes.contains("- [x] Draft"));
    assert_eq!(d.event(event).unwrap().notes, d.task(task).unwrap().notes);
    // from the session, as its card does
    assert_eq!(
        d.run(tick(NoteOf::Event(event), 1, false), at(9, 0)),
        Ok(Outcome::SubtaskTicked { done: 1, total: 2 })
    );
    assert!(d.task(task).unwrap().notes.contains("- [ ] Sources"));
    // already so; no such item
    assert_eq!(
        d.run(tick(NoteOf::Task(task), 0, true), at(9, 0)),
        Ok(Outcome::Unchanged)
    );
    assert_eq!(
        d.run(tick(NoteOf::Task(task), 2, true), at(9, 0)),
        Err(Refusal::NotFound)
    );
    // the next time of the repeat starts over
    let Ok(Outcome::TaskToggled {
        next: Some(next), ..
    }) = d.run(Command::ToggleTask { id: task }, at(9, 0))
    else {
        panic!()
    };
    assert!(d.task(task).unwrap().notes.contains("- [x] Draft"));
    assert_eq!(
        katlendar_core::notes::progress(&d.task(next).unwrap().notes),
        Some((0, 2))
    );

    // an event's own checklist
    let ev = d.events.iter().find(|e| e.task_id.is_none()).unwrap().id;
    d.event_mut(ev).unwrap().notes = "[ ] Bring slides".into();
    assert_eq!(
        d.run(tick(NoteOf::Event(ev), 0, true), at(9, 0)),
        Ok(Outcome::SubtaskTicked { done: 1, total: 1 })
    );
    assert_eq!(d.event(ev).unwrap().notes, "[x] Bring slides");
}

/// Tasks keep the order they are dragged into, and dropping one among
/// another list's tasks moves it to that list; subtasks are moved as
/// lines of the notes.
#[test]
fn tasks_and_subtasks_take_the_order_they_are_dragged_into() {
    let mut d = Data::sample(day());
    let order = |d: &Data| d.tasks.iter().map(|t| t.id).collect::<Vec<_>>();
    let ids = order(&d);
    let (a, b, c) = (ids[0], ids[1], ids[2]);
    let mv = |id, next_to, after, list| Command::MoveTask {
        id,
        next_to,
        after,
        list,
    };
    assert_eq!(
        d.run(mv(c, a, false, None), at(9, 0)),
        Ok(Outcome::TaskSaved)
    );
    assert_eq!(order(&d)[..3], [c, a, b]);
    assert_eq!(
        d.run(mv(c, b, true, None), at(9, 0)),
        Ok(Outcome::TaskSaved)
    );
    assert_eq!(order(&d)[..3], [a, b, c]);
    // where it is already
    assert_eq!(
        d.run(mv(b, c, false, None), at(9, 0)),
        Ok(Outcome::Unchanged)
    );
    assert_eq!(
        d.run(mv(b, b, true, None), at(9, 0)),
        Ok(Outcome::Unchanged)
    );
    // into another list, beside one of its tasks
    let other = d
        .tasks
        .iter()
        .find(|t| t.list != d.task(a).unwrap().list)
        .unwrap();
    let (o, list) = (other.id, other.list);
    assert_eq!(
        d.run(mv(a, o, true, Some(list)), at(9, 0)),
        Ok(Outcome::TaskSaved)
    );
    assert_eq!(d.task(a).unwrap().list, list);
    let pos = |d: &Data, id| d.tasks.iter().position(|t| t.id == id).unwrap();
    assert_eq!(pos(&d, a), pos(&d, o) + 1);
    assert_eq!(
        d.run(mv(a, o, true, Some(999_999)), at(9, 0)),
        Err(Refusal::InvalidList)
    );
    assert_eq!(
        d.run(mv(a, 999_999, true, None), at(9, 0)),
        Err(Refusal::NotFound)
    );

    d.task_mut(b).unwrap().notes = "- [ ] one\n- [ ] two\n- [ ] three".into();
    let sub = |from, to| Command::MoveSubtask {
        of: NoteOf::Task(b),
        from,
        to,
    };
    assert_eq!(d.run(sub(2, 0), at(9, 0)), Ok(Outcome::TaskSaved));
    assert_eq!(
        d.task(b).unwrap().notes,
        "- [ ] three\n- [ ] one\n- [ ] two"
    );
    assert_eq!(d.run(sub(0, 1), at(9, 0)), Ok(Outcome::Unchanged));
    assert_eq!(d.run(sub(3, 0), at(9, 0)), Err(Refusal::NotFound));
}

/// Subtasks of subtasks: added, moved and taken away at any level, and
/// read as a tree.
#[test]
fn subtasks_nest() {
    let mut d = Data::sample(day());
    let task = open_task(&d);
    d.task_mut(task).unwrap().notes = "Steps:\n- [ ] a\n- [ ] b".into();
    let of = NoteOf::Task(task);
    let add = |spot, text: &str| Command::AddSubtask {
        of,
        spot,
        text: text.into(),
    };
    let mut run = |cmd| d.run(cmd, at(9, 0));
    assert_eq!(
        run(add(Some(Spot::Under(0)), "a1")),
        Ok(Outcome::SubtaskAdded { index: 1 })
    );
    assert_eq!(
        run(add(Some(Spot::Under(1)), "a2")),
        Ok(Outcome::SubtaskAdded { index: 2 })
    );
    assert_eq!(run(add(None, "c")), Ok(Outcome::SubtaskAdded { index: 4 }));
    assert_eq!(run(add(None, "  ")), Ok(Outcome::Unchanged));
    assert_eq!(run(add(Some(Spot::After(9)), "x")), Err(Refusal::NotFound));
    let place = |index, spot| Command::PlaceSubtask { of, index, spot };
    assert_eq!(run(place(3, Spot::Under(2))), Ok(Outcome::TaskSaved));
    // into itself, and beside one that isn't there
    assert_eq!(run(place(0, Spot::Under(2))), Ok(Outcome::Unchanged));
    assert_eq!(run(place(0, Spot::Under(5))), Err(Refusal::NotFound));
    // ticking one leaves those over and under it alone
    let tick = Command::TickSubtask {
        of,
        index: 2,
        done: true,
    };
    assert_eq!(run(tick), Ok(Outcome::SubtaskTicked { done: 1, total: 5 }));
    assert_eq!(
        d.task(task).unwrap().notes,
        "Steps:\n- [ ] a\n  - [ ] a1\n    - [x] a2\n      - [ ] b\n- [ ] c"
    );
    let Answer::Subtasks { subtasks: Some(s) } = d.ask(Query::Subtasks { task }) else {
        panic!()
    };
    let got: Vec<_> = s
        .iter()
        .map(|s| (s.index, s.parent, s.depth, s.done_under, s.under))
        .collect();
    assert_eq!(
        got,
        [
            (0, None, 0, 1, 3),
            (1, Some(0), 1, 1, 2),
            (2, Some(1), 2, 0, 1),
            (3, Some(2), 3, 0, 0),
            (4, None, 0, 0, 0)
        ]
    );
    assert_eq!(
        d.run(Command::RemoveSubtask { of, index: 1 }, at(9, 0)),
        Ok(Outcome::TaskSaved)
    );
    assert_eq!(d.task(task).unwrap().notes, "Steps:\n- [ ] a\n- [ ] c");
    assert!(matches!(
        d.ask(Query::Subtasks { task: 999_999 }),
        Answer::Subtasks { subtasks: None }
    ));
}

/// A task is renamed in place, its blocks with it; a subtask's words are
/// changed in its line of the notes.
#[test]
fn tasks_and_subtasks_are_renamed() {
    let mut d = Data::sample(day());
    let task = open_task(&d);
    let Ok(Outcome::TaskScheduled { event, .. }) = d.run(
        Command::ScheduleTask {
            task,
            start: at(15, 0),
        },
        at(9, 0),
    ) else {
        panic!()
    };
    let rename = |title: &str| Command::RenameTask {
        id: task,
        title: title.into(),
    };
    assert_eq!(
        d.run(rename("  Call Anna "), at(9, 0)),
        Ok(Outcome::TaskSaved)
    );
    assert_eq!(d.task(task).unwrap().title, "Call Anna");
    assert_eq!(d.event(event).unwrap().title, "Call Anna");
    assert_eq!(d.run(rename("Call Anna"), at(9, 0)), Ok(Outcome::Unchanged));
    assert_eq!(d.run(rename(" "), at(9, 0)), Ok(Outcome::Unchanged));
    assert_eq!(
        d.run(
            Command::RenameTask {
                id: 999_999,
                title: "x".into()
            },
            at(9, 0)
        ),
        Err(Refusal::NotFound)
    );

    d.task_mut(task).unwrap().notes = "- [x] one\n- [ ] two".into();
    let sub = |index, text: &str| Command::RenameSubtask {
        of: NoteOf::Task(task),
        index,
        text: text.into(),
    };
    assert_eq!(d.run(sub(1, "2nd"), at(9, 0)), Ok(Outcome::TaskSaved));
    assert_eq!(d.task(task).unwrap().notes, "- [x] one\n- [ ] 2nd");
    assert_eq!(d.event(event).unwrap().notes, "- [x] one\n- [ ] 2nd");
    assert_eq!(d.run(sub(0, ""), at(9, 0)), Ok(Outcome::Unchanged));
    assert_eq!(d.run(sub(2, "x"), at(9, 0)), Err(Refusal::NotFound));
}

/// The id of a task, event, list or calendar that isn't there must not be
/// answered as if something was done.
#[test]
fn an_id_that_matches_nothing_is_refused() {
    let mut d = Data::sample(day());
    let before = serde_json::to_string(&d).unwrap();
    let event = d.events.iter().find(|e| e.task_id.is_none()).unwrap().id;
    for id in [999_999, event] {
        assert_eq!(
            d.run(Command::DeleteTask { id }, at(9, 0)),
            Err(Refusal::NotFound)
        );
        assert_eq!(
            d.run(Command::Plan { list: Some(id) }, at(9, 0)),
            Err(Refusal::InvalidList)
        );
        assert_eq!(
            d.run(Command::SetDefaultCalendar { id }, at(9, 0)),
            Err(Refusal::NotFound)
        );
        assert_eq!(
            d.run(Command::SetDefaultList { id }, at(9, 0)),
            Err(Refusal::NotFound)
        );
    }
    assert_eq!(serde_json::to_string(&d).unwrap(), before);
    // the Inbox is no list of its own, but it can be planned and be the default
    assert!(matches!(
        d.run(Command::Plan { list: Some(0) }, at(9, 0)),
        Ok(Outcome::Planned { .. })
    ));
    assert_eq!(
        d.run(Command::SetDefaultList { id: 0 }, at(9, 0)),
        Ok(Outcome::DefaultSet)
    );
}

/// A block left behind by a task that is gone still goes with "Delete task".
#[test]
fn deleting_a_task_that_is_gone_clears_the_blocks_it_left() {
    let mut d = Data::sample(day());
    let task = d.events.iter().find_map(|e| e.task_id).unwrap();
    d.tasks.retain(|t| t.id != task);
    assert_eq!(
        d.run(Command::DeleteTask { id: task }, at(9, 0)),
        Ok(Outcome::TaskDeleted)
    );
    assert!(d.events.iter().all(|e| e.task_id != Some(task)));
    assert_eq!(
        d.run(Command::DeleteTask { id: task }, at(9, 0)),
        Err(Refusal::NotFound),
        "nothing is left of it"
    );
}

#[test]
fn a_store_does_not_save_when_there_was_no_task_to_delete() {
    let dir = std::env::temp_dir().join(format!("katlendar-no-task-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (data_file, config_file) = (dir.join("data.json"), dir.join("config.json"));
    Data::sample(day()).save_to(&data_file, &config_file);
    let mut store = Store::open_at(data_file.clone(), config_file).unwrap();
    // a save would write the file again
    std::fs::remove_file(&data_file).unwrap();
    let refused = store.run(Command::DeleteTask { id: 999_999 }, at(9, 0));
    assert!(refused.is_err(), "{refused:?}");
    assert!(!data_file.exists());
    drop(store);
    let _ = std::fs::remove_dir_all(&dir);
}

/// An editor left open while its task's list went saves a task that shows.
#[test]
fn a_task_saved_in_a_list_that_is_gone_goes_to_the_inbox() {
    let mut d = Data::sample(day());
    let event = d.events.iter().find(|e| e.task_id.is_some()).unwrap();
    let (event, id) = (event.clone(), event.task_id.unwrap());
    let mut task = d.task(id).unwrap().clone();
    task.list = 999_999;
    let of_task = Command::SaveTask { task: task.clone() };
    // the task as edited beside its block
    let of_block = Command::SaveEvent {
        event,
        task: Some(task),
        repeat: Repeat::None,
        ends: Ends::Never,
        scope: None,
        base: None,
    };
    for save in [of_task, of_block] {
        d.task_mut(id).unwrap().list = 1;
        d.run(save, at(9, 0)).unwrap();
        assert_eq!(d.task(id).unwrap().list, 0);
    }
}
