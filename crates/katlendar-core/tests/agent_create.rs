use chrono::{NaiveDate, NaiveDateTime};
use katlendar_core::{api::*, model::Data};

fn now() -> NaiveDateTime {
    NaiveDate::from_ymd_opt(2026, 12, 14)
        .unwrap()
        .and_hms_opt(9, 0, 0)
        .unwrap()
}

#[test]
fn creates_unscheduled_task_with_default_list_and_generated_id() {
    let mut data = Data::sample(now().date());
    let before = data.next_id;
    let outcome = data
        .run(
            Command::CreateTask {
                request: TaskRequest {
                    title: "Agent task".into(),
                    ..Default::default()
                },
            },
            now(),
        )
        .unwrap();
    let Outcome::TaskAdded { task, event: None } = outcome else {
        panic!()
    };
    assert!(task > before);
    let task = data.task(task).unwrap();
    assert_eq!(task.list, data.default_list());
    assert_eq!(task.title, "Agent task");
}

#[test]
fn creates_task_with_planner_values_and_round_trips_them() {
    let mut data = Data::sample(now().date());
    let earliest = now().date() + chrono::Duration::days(3);
    let outcome = data
        .run(
            Command::CreateTask {
                request: TaskRequest {
                    title: "Planner task".into(),
                    earliest: Some(earliest),
                    priority: 3,
                    tags: vec!["focus".into(), "deep-work".into()],
                    ..Default::default()
                },
            },
            now(),
        )
        .unwrap();
    let Outcome::TaskAdded { task, event: None } = outcome else {
        panic!()
    };
    let task = data.task(task).unwrap();
    assert_eq!(task.earliest, Some(earliest));
    assert_eq!(task.priority, 3);
    assert_eq!(task.tags, ["focus", "deep-work"]);
    let encoded = serde_json::to_string(task).unwrap();
    let decoded: katlendar_core::model::Task = serde_json::from_str(&encoded).unwrap();
    assert_eq!(decoded, *task);
}

#[test]
fn rejects_invalid_planner_values_without_mutating() {
    for request in [
        TaskRequest {
            title: "x".into(),
            priority: 10,
            ..Default::default()
        },
        TaskRequest {
            title: "x".into(),
            tags: vec!["not valid".into()],
            ..Default::default()
        },
    ] {
        let mut data = Data::sample(now().date());
        let before = serde_json::to_string(&data).unwrap();
        let refusal = data
            .run(Command::CreateTask { request }, now())
            .unwrap_err();
        assert!(matches!(
            refusal,
            Refusal::InvalidPriority | Refusal::InvalidTag
        ));
        assert_eq!(serde_json::to_string(&data).unwrap(), before);
    }
}

#[test]
fn rejects_unknown_references_and_backwards_times_without_mutating() {
    let mut data = Data::sample(now().date());
    let before = serde_json::to_string(&data).unwrap();
    assert_eq!(
        data.run(
            Command::CreateTask {
                request: TaskRequest {
                    title: "x".into(),
                    list: Some(999_999),
                    ..Default::default()
                },
            },
            now(),
        ),
        Err(Refusal::InvalidList)
    );
    assert_eq!(
        data.run(
            Command::CreateEvent {
                request: EventRequest {
                    title: "x".into(),
                    start: now(),
                    end: now() - chrono::Duration::minutes(1),
                    ..Default::default()
                },
            },
            now(),
        ),
        Err(Refusal::InvalidTime)
    );
    assert_eq!(serde_json::to_string(&data).unwrap(), before);
}

#[test]
fn creates_event_and_scheduled_task_using_defaults() {
    let mut data = Data::sample(now().date());
    let calendar = data.default_calendar();
    let event = data
        .run(
            Command::CreateEvent {
                request: EventRequest {
                    title: "Agent event".into(),
                    start: now(),
                    end: now() + chrono::Duration::hours(1),
                    ..Default::default()
                },
            },
            now(),
        )
        .unwrap();
    let Outcome::EventsAdded { event, count: 1 } = event else {
        panic!()
    };
    assert_eq!(data.event(event).unwrap().calendar, calendar);

    let outcome = data
        .run(
            Command::CreateTask {
                request: TaskRequest {
                    title: "Scheduled".into(),
                    start: Some(now()),
                    end: Some(now() + chrono::Duration::minutes(30)),
                    ..Default::default()
                },
            },
            now(),
        )
        .unwrap();
    let Outcome::TaskAdded {
        task,
        event: Some(block),
    } = outcome
    else {
        panic!()
    };
    assert_eq!(data.event(block).unwrap().task_id, Some(task));
}

#[test]
fn creation_wire_payload_does_not_contain_sync_or_secret_fields() {
    let command = Command::CreateEvent {
        request: EventRequest {
            title: "Public".into(),
            start: now(),
            end: now(),
            ..Default::default()
        },
    };
    let json = serde_json::to_string(&command).unwrap();
    for private in ["password", "etag", "href", "raw", "uid", "keyring"] {
        assert!(!json.contains(private), "leaked {private}: {json}");
    }
}
