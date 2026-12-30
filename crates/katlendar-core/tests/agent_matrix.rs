use chrono::{NaiveDate, NaiveDateTime};
use katlendar_core::{
    agent::{Client, Error as AgentError},
    api::{Answer, Command, EventRequest, Outcome, Query, Refusal, TaskRequest},
    ipc::{self, Request, Response},
    model::Data,
};
use std::{
    io::{BufRead, BufReader, Write},
    path::PathBuf,
    time::Duration,
};

fn day() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 12, 14).unwrap()
}
fn now() -> NaiveDateTime {
    day().and_hms_opt(9, 0, 0).unwrap()
}
fn temp_dir(label: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("katlendar-agent-{label}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).unwrap();
    path
}

static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn env_guard() -> std::sync::MutexGuard<'static, ()> {
    // one failed test must not fail every test after it
    ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(unix)]
#[test]
fn gui_first_client_uses_live_ipc_for_read_and_write() {
    let _env = env_guard();
    let runtime = temp_dir("gui-first");
    std::env::set_var("XDG_RUNTIME_DIR", &runtime);
    let mut server = ipc::Server::bind_with_timeout(Duration::from_secs(1)).unwrap();
    let client = Client::with_timeout(Duration::from_secs(1));

    let read = std::thread::spawn(move || client.ask(Query::Collections));
    let mut handled = vec![];
    for _ in 0..100 {
        if server
            .poll(|request| {
                handled.push(request.clone());
                Response::Ask {
                    answer: Answer::Collections {
                        calendars: vec![],
                        lists: vec![],
                    },
                }
            })
            .unwrap()
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(matches!(
        read.join().unwrap(),
        Ok(Answer::Collections { .. })
    ));
    assert!(matches!(
        handled.as_slice(),
        [Request::Ask {
            query: Query::Collections
        }]
    ));

    let write_client = Client::with_timeout(Duration::from_secs(1));
    let write = std::thread::spawn(move || write_client.run(Command::Plan { list: None }, now()));
    for _ in 0..100 {
        if server
            .poll(|request| {
                handled.push(request.clone());
                Response::Run {
                    result: Ok(Outcome::Planned {
                        made: 0,
                        left: 0,
                        moved: 0,
                        late: 0,
                        first_late: None,
                        more_late: 0,
                    }),
                }
            })
            .unwrap()
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(
        write.join().unwrap().unwrap(),
        Outcome::Planned {
            made: 0,
            left: 0,
            moved: 0,
            late: 0,
            first_late: None,
            more_late: 0,
        }
    );
    assert!(matches!(
        handled.last(),
        Some(Request::Run {
            command: Command::Plan { list: None },
            ..
        })
    ));
    drop(server);
    let _ = std::fs::remove_dir_all(runtime);
}

#[cfg(unix)]
#[test]
fn gui_first_routes_create_event_over_ipc_without_store_fallback() {
    let _env = env_guard();
    let runtime = temp_dir("create-gui-first");
    std::env::set_var("XDG_RUNTIME_DIR", &runtime);
    let mut server = ipc::Server::bind_with_timeout(Duration::from_secs(1)).unwrap();
    let request = EventRequest {
        title: "IPC event".into(),
        start: now(),
        end: now() + chrono::Duration::minutes(30),
        ..EventRequest::default()
    };
    let client = Client::with_timeout(Duration::from_secs(1));
    let thread = std::thread::spawn(move || client.run(Command::CreateEvent { request }, now()));
    let mut handled = false;
    for _ in 0..100 {
        if server
            .poll(|request| {
                handled = true;
                assert!(matches!(
                    request,
                    Request::Run {
                        command: Command::CreateEvent { .. },
                        ..
                    }
                ));
                Response::Run {
                    result: Ok(Outcome::EventsAdded {
                        event: 42,
                        count: 1,
                    }),
                }
            })
            .unwrap()
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(handled);
    assert_eq!(
        thread.join().unwrap().unwrap(),
        Outcome::EventsAdded {
            event: 42,
            count: 1
        }
    );
    drop(server);
    let _ = std::fs::remove_dir_all(runtime);
}

#[test]
fn absent_gui_falls_back_to_direct_store_for_read_and_write() {
    let _env = env_guard();
    let root = temp_dir("fallback");
    let runtime = root.join("runtime");
    let data_home = root.join("data");
    let config_home = root.join("config");
    std::fs::create_dir_all(&runtime).unwrap();
    std::env::set_var("XDG_RUNTIME_DIR", &runtime);
    std::env::set_var("XDG_DATA_HOME", &data_home);
    std::env::set_var("XDG_CONFIG_HOME", &config_home);
    let data_file = data_home.join("katlendar/data.json");
    let config_file = config_home.join("katlendar/config.json");
    std::fs::create_dir_all(data_file.parent().unwrap()).unwrap();
    std::fs::create_dir_all(config_file.parent().unwrap()).unwrap();
    Data::sample(day()).save_to(&data_file, &config_file);

    let client = Client::with_timeout(Duration::from_millis(30));
    let before = match client
        .ask(Query::Tasks {
            list: None,
            open: true,
        })
        .unwrap()
    {
        Answer::Tasks { tasks } => tasks.len(),
        other => panic!("unexpected answer: {other:?}"),
    };
    let task = Data::load_from(&data_file, &config_file).unwrap().tasks[0].id;
    assert!(matches!(
        client.run(Command::ToggleTask { id: task }, now()),
        Ok(Outcome::TaskToggled { .. })
    ));
    let after = match Data::load_from(&data_file, &config_file)
        .unwrap()
        .ask(Query::Tasks {
            list: None,
            open: true,
        }) {
        Answer::Tasks { tasks } => tasks.len(),
        _ => unreachable!(),
    };
    assert!(after < before);
    let _ = std::fs::remove_dir_all(root);
}

#[cfg(unix)]
#[test]
fn malformed_ipc_request_returns_error_without_invoking_handler() {
    let _env = env_guard();
    let runtime = temp_dir("malformed");
    std::env::set_var("XDG_RUNTIME_DIR", &runtime);
    let mut server = ipc::Server::bind_with_timeout(Duration::from_secs(1)).unwrap();
    let endpoint = ipc::endpoint_path();
    let thread = std::thread::spawn(move || {
        let mut stream = std::os::unix::net::UnixStream::connect(endpoint).unwrap();
        stream
            .write_all(b"{\"request\":\"unsupported\"}\n")
            .unwrap();
        let mut line = String::new();
        BufReader::new(stream).read_line(&mut line).unwrap();
        line
    });
    let mut called = false;
    for _ in 0..100 {
        if server
            .poll(|_| {
                called = true;
                Response::Error {
                    message: "handler called".into(),
                }
            })
            .unwrap()
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    let response: Response = serde_json::from_str(&thread.join().unwrap()).unwrap();
    assert!(!called);
    assert!(matches!(response, Response::Error { .. }));
    drop(server);
    let _ = std::fs::remove_dir_all(runtime);
}

#[test]
fn collections_answer_does_not_expose_private_calendar_urls() {
    let mut data = Data::sample(day());
    let calendar = data.calendars.first_mut().unwrap();
    calendar.url = Some("https://agent:super-secret@example.test/private.ics".into());
    calendar.url_secret = true;
    let encoded = serde_json::to_string(&data.ask(Query::Collections)).unwrap();
    assert!(!encoded.contains("super-secret"));
    assert!(!encoded.contains("private.ics"));
}

#[test]
fn planning_preview_on_a_clone_does_not_mutate_and_apply_returns_outcome() {
    let mut data = Data::sample(day());
    data.prefs.plan_without_due = true;
    let before = serde_json::to_string(&data).unwrap();
    let mut preview = data.clone();
    let preview_outcome = preview.run(Command::Plan { list: None }, now()).unwrap();
    assert!(matches!(preview_outcome, Outcome::Planned { .. }));
    assert_eq!(serde_json::to_string(&data).unwrap(), before);

    let apply_outcome = data.run(Command::Plan { list: None }, now()).unwrap();
    assert!(matches!(apply_outcome, Outcome::Planned { .. }));
    assert!(apply_outcome.changed());
}

#[test]
fn preview_wire_request_is_distinct_from_apply() {
    let request = Request::Preview {
        command: Command::Plan { list: None },
        now: now(),
    };
    let json = serde_json::to_value(&request).unwrap();
    assert_eq!(json["request"], "preview");
    assert_eq!(json["command"]["command"], "plan");
}

#[test]
fn create_event_assigns_an_id_and_the_record_is_readable_afterward() {
    let mut data = Data::sample(day());
    let calendar = data.calendars[0].id;
    let request = EventRequest {
        title: "Agent event".into(),
        start: now(),
        end: now() + chrono::Duration::minutes(30),
        calendar: Some(calendar),
        ..EventRequest::default()
    };
    let outcome = data.run(Command::CreateEvent { request }, now()).unwrap();
    let event_id = match outcome {
        Outcome::EventsAdded { event, count } => {
            assert_eq!(count, 1);
            assert_ne!(event, 0);
            event
        }
        other => panic!("unexpected outcome: {other:?}"),
    };
    match data.ask(Query::Agenda {
        from: day(),
        days: 1,
    }) {
        Answer::Events { events } => assert!(events.iter().any(|e| e.id == event_id)),
        other => panic!("unexpected answer: {other:?}"),
    }
}

#[test]
fn create_task_assigns_ids_and_the_created_records_are_readable() {
    let mut data = Data::sample(day());
    let outcome = data
        .run(
            Command::CreateTask {
                request: TaskRequest {
                    title: "Agent task".into(),
                    start: Some(now()),
                    duration_min: Some(30),
                    ..TaskRequest::default()
                },
            },
            now(),
        )
        .unwrap();
    let (task_id, event_id) = match outcome {
        Outcome::TaskAdded {
            task,
            event: Some(event),
        } => {
            assert_ne!(task, 0);
            assert_ne!(event, 0);
            (task, event)
        }
        other => panic!("unexpected outcome: {other:?}"),
    };
    assert_eq!(
        data.event(event_id).and_then(|event| event.task_id),
        Some(task_id)
    );
    match data.ask(Query::Tasks {
        list: None,
        open: true,
    }) {
        Answer::Tasks { tasks } => assert!(tasks.iter().any(|task| task.id == task_id)),
        other => panic!("unexpected answer: {other:?}"),
    }
    match data.ask(Query::Agenda {
        from: day(),
        days: 1,
    }) {
        Answer::Events { events } => assert!(events.iter().any(|event| event.id == event_id)),
        other => panic!("unexpected answer: {other:?}"),
    }
}

#[test]
fn create_wire_payload_is_minimal_and_cannot_carry_sync_secrets() {
    let command = Command::CreateTask {
        request: TaskRequest {
            title: "Safe task".into(),
            ..TaskRequest::default()
        },
    };
    let wire = serde_json::to_value(Request::Run {
        command,
        now: now(),
    })
    .unwrap();
    assert_eq!(wire["command"]["request"]["title"], "Safe task");
    assert!(wire["command"]["request"].get("id").is_none());
    assert!(wire["command"]["request"].get("uid").is_none());
    assert!(wire["command"]["request"].get("password").is_none());
    assert!(!wire.to_string().contains("refresh_token"));
}

#[test]
fn invalid_create_inputs_return_structured_validation_errors() {
    let mut data = Data::sample(day());
    let error = data
        .run(
            Command::CreateEvent {
                request: EventRequest {
                    title: "Bad event".into(),
                    start: now(),
                    end: now() - chrono::Duration::minutes(1),
                    ..EventRequest::default()
                },
            },
            now(),
        )
        .unwrap_err();
    assert_eq!(error, Refusal::InvalidTime);
    let wire = serde_json::to_value(Response::Run { result: Err(error) }).unwrap();
    assert_eq!(wire["response"], "run");
    assert_eq!(wire["result"]["refusal"], "invalid_time");
}

#[test]
fn create_task_metadata_survives_direct_store_round_trip_and_bad_metadata_is_atomic() {
    let _env = env_guard();
    let root = temp_dir("metadata-fallback");
    let runtime = root.join("runtime");
    let data_home = root.join("data");
    let config_home = root.join("config");
    std::fs::create_dir_all(&runtime).unwrap();
    std::env::set_var("XDG_RUNTIME_DIR", &runtime);
    std::env::set_var("XDG_DATA_HOME", &data_home);
    std::env::set_var("XDG_CONFIG_HOME", &config_home);
    let data_file = data_home.join("katlendar/data.json");
    let config_file = config_home.join("katlendar/config.json");
    std::fs::create_dir_all(data_file.parent().unwrap()).unwrap();
    std::fs::create_dir_all(config_file.parent().unwrap()).unwrap();
    Data::sample(day()).save_to(&data_file, &config_file);
    let list = Data::load_from(&data_file, &config_file).unwrap().lists[0].id;
    let request = katlendar_core::api::TaskRequest {
        title: "metadata fallback".into(),
        earliest: Some(day() + chrono::Duration::days(2)),
        priority: 3,
        tags: vec!["agent".into(), "safe".into()],
        duration_min: Some(45),
        due: Some(day() + chrono::Duration::days(5)),
        list: Some(list),
        ..Default::default()
    };
    let client = Client::with_timeout(Duration::from_millis(30));
    let id = match client.run(Command::CreateTask { request }, now()).unwrap() {
        Outcome::TaskAdded { task, event: None } => task,
        other => panic!("unexpected outcome: {other:?}"),
    };
    let read = Data::load_from(&data_file, &config_file).unwrap();
    let task = read.task(id).unwrap();
    assert_eq!(task.earliest, Some(day() + chrono::Duration::days(2)));
    assert_eq!(task.priority, 3);
    assert_eq!(task.tags, ["agent", "safe"]);
    assert_eq!(task.duration_min, Some(45));
    assert_eq!(task.due, Some(day() + chrono::Duration::days(5)));
    assert_eq!(task.list, list);

    let before = std::fs::read(&data_file).unwrap();
    let bad = TaskRequest {
        title: "bad".into(),
        priority: 10,
        ..Default::default()
    };
    assert!(matches!(
        client.run(Command::CreateTask { request: bad }, now()),
        Err(AgentError::Refused(
            katlendar_core::api::Refusal::InvalidPriority
        ))
    ));
    let bad_tag = TaskRequest {
        title: "bad tag".into(),
        tags: vec!["not valid".into()],
        ..Default::default()
    };
    assert!(matches!(
        client.run(Command::CreateTask { request: bad_tag }, now()),
        Err(AgentError::Refused(
            katlendar_core::api::Refusal::InvalidTag
        ))
    ));
    assert_eq!(std::fs::read(&data_file).unwrap(), before);
    let _ = std::fs::remove_dir_all(root);
}

#[cfg(unix)]
#[test]
fn create_task_metadata_survives_gui_ipc_create_then_read_without_secrets() {
    let _env = env_guard();
    let runtime = temp_dir("metadata-gui");
    std::env::set_var("XDG_RUNTIME_DIR", &runtime);
    let mut server = ipc::Server::bind_with_timeout(Duration::from_secs(1)).unwrap();
    let mut data = Data::sample(day());
    let list = data.lists[0].id;
    let request = katlendar_core::api::TaskRequest {
        title: "metadata ipc".into(),
        earliest: Some(day() + chrono::Duration::days(1)),
        priority: 2,
        tags: vec!["ipc".into()],
        duration_min: Some(30),
        due: Some(day() + chrono::Duration::days(3)),
        list: Some(list),
        ..Default::default()
    };
    let client = Client::with_timeout(Duration::from_secs(1));
    let create = std::thread::spawn(move || client.run(Command::CreateTask { request }, now()));

    for _ in 0..100 {
        if server
            .poll(|request| match request {
                Request::Run { command, .. } => {
                    let result = data.run(command, now());
                    Response::Run { result }
                }
                other => panic!("unexpected request: {other:?}"),
            })
            .unwrap()
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    let id = match create.join().unwrap().unwrap() {
        Outcome::TaskAdded { task, .. } => task,
        other => panic!("{other:?}"),
    };
    let read_client = Client::with_timeout(Duration::from_secs(1));
    let read = std::thread::spawn(move || {
        read_client.ask(Query::Tasks {
            list: None,
            open: true,
        })
    });
    for _ in 0..100 {
        if server
            .poll(|request| match request {
                Request::Ask { query } => match data.ask(query) {
                    Answer::Tasks { tasks } => Response::Ask {
                        answer: Answer::Tasks { tasks },
                    },
                    answer => Response::Ask { answer },
                },
                other => panic!("unexpected request: {other:?}"),
            })
            .unwrap()
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    match read.join().unwrap().unwrap() {
        Answer::Tasks { tasks } => {
            let task = tasks.into_iter().find(|task| task.id == id).unwrap();
            assert_eq!(task.earliest, Some(day() + chrono::Duration::days(1)));
            assert_eq!(task.priority, 2);
            assert_eq!(task.tags, ["ipc"]);
            assert_eq!(task.duration_min, Some(30));
            assert_eq!(task.due, Some(day() + chrono::Duration::days(3)));
            assert_eq!(task.list, list);
            let encoded = serde_json::to_string(&task).unwrap();
            assert!(!encoded.contains("password") && !encoded.contains("refresh_token"));
        }
        other => panic!("{other:?}"),
    }
    drop(server);
    let _ = std::fs::remove_dir_all(runtime);
}
