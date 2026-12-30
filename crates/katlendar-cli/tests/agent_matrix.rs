use katlendar_core::{
    api::{Answer, Collection, Query},
    ipc::{Request, Response, Server},
    model::Data,
};
use std::{
    process::{Command, Stdio},
    time::{SystemTime, UNIX_EPOCH},
};

/// Keeps the tests that point XDG_RUNTIME_DIR at a socket of their own
/// apart: `cargo test` runs them side by side in one process.
static RUNTIME_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn root(label: &str) -> std::path::PathBuf {
    let n = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let p = std::env::temp_dir().join(format!("katlendar-cli-{label}-{n}"));
    std::fs::create_dir_all(&p).unwrap();
    p
}

#[test]
fn malformed_json_mode_request_keeps_stdout_machine_readable() {
    let output = Command::new(env!("CARGO_BIN_EXE_katlendar-cli"))
        .args(["--json", "not-a-command"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stderr.is_empty());
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["ok"], false);
    assert!(value["error"].as_str().unwrap().contains("unknown command"));
}

#[test]
fn json_collections_response_does_not_contain_private_url_or_secret() {
    let root = root("secrets");
    let data_home = root.join("data");
    let config_home = root.join("config");
    let data_file = data_home.join("katlendar/data.json");
    let config_file = config_home.join("katlendar/config.json");
    std::fs::create_dir_all(data_file.parent().unwrap()).unwrap();
    std::fs::create_dir_all(config_file.parent().unwrap()).unwrap();
    let mut data = Data::sample(chrono::NaiveDate::from_ymd_opt(2026, 12, 14).unwrap());
    let calendar = data.calendars.first_mut().unwrap();
    calendar.url = Some("https://agent:cli-secret@example.test/private.ics".into());
    calendar.url_secret = true;
    data.save_to(&data_file, &config_file);
    let output = Command::new(env!("CARGO_BIN_EXE_katlendar-cli"))
        .args(["--json", "collections"])
        .env("XDG_DATA_HOME", &data_home)
        .env("XDG_CONFIG_HOME", &config_home)
        .env("XDG_RUNTIME_DIR", root.join("runtime"))
        .output()
        .unwrap();
    assert!(output.status.success(), "stderr: {:?}", output.stderr);
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(!text.contains("cli-secret"));
    assert!(!text.contains("private.ics"));
    let _: serde_json::Value = serde_json::from_str(text.trim()).unwrap();
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn collections_mark_the_read_only_ones() {
    let root = root("read-only");
    let mut data = Data::sample(chrono::NaiveDate::from_ymd_opt(2026, 12, 14).unwrap());
    data.lists[0].read_only = true;
    let data_file = root.join("data/katlendar/data.json");
    let config_file = root.join("config/katlendar/config.json");
    data.save_to(&data_file, &config_file);
    let output = Command::new(env!("CARGO_BIN_EXE_katlendar-cli"))
        .arg("collections")
        .env("XDG_DATA_HOME", root.join("data"))
        .env("XDG_CONFIG_HOME", root.join("config"))
        .env("XDG_RUNTIME_DIR", root.join("runtime"))
        .output()
        .unwrap();
    assert!(output.status.success(), "stderr: {:?}", output.stderr);
    let text = String::from_utf8(output.stdout).unwrap();
    // a calendar and a list can have the same id
    let (calendars, lists) = text.split_once("Task lists:").unwrap();
    let line = |id: u64| {
        let id = format!("[#{id}]");
        lists.lines().find(|l| l.contains(&id)).unwrap()
    };
    assert!(!calendars.contains("read-only"), "{text}");
    assert!(line(data.lists[0].id).ends_with("  read-only"), "{text}");
    assert!(line(data.lists[1].id).ends_with(']'), "{text}");
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn cli_uses_live_gui_ipc_when_endpoint_is_present() {
    let _lock = RUNTIME_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let root = root("ipc");
    let runtime = root.join("runtime");
    std::fs::create_dir_all(&runtime).unwrap();
    std::env::set_var("XDG_RUNTIME_DIR", &runtime);
    let mut server = Server::bind_with_timeout(std::time::Duration::from_secs(1)).unwrap();
    let child = Command::new(env!("CARGO_BIN_EXE_katlendar-cli"))
        .args(["--json", "collections"])
        .env("XDG_RUNTIME_DIR", &runtime)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut handled = false;
    for _ in 0..500 {
        if server
            .poll(|request| {
                assert!(matches!(
                    request,
                    Request::Ask {
                        query: Query::Collections
                    }
                ));
                Response::Ask {
                    answer: Answer::Collections {
                        calendars: vec![Collection {
                            id: 77,
                            name: "From GUI".into(),
                            color: [1, 2, 3],
                            read_only: Some(true),
                        }],
                        lists: vec![],
                    },
                }
            })
            .unwrap()
        {
            handled = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    let output = child.wait_with_output().unwrap();
    assert!(handled, "the CLI did not contact the GUI IPC server");
    assert!(output.status.success(), "stderr: {:?}", output.stderr);
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["answer"], "collections");
    assert_eq!(value["calendars"][0]["name"], "From GUI");
    assert_eq!(value["calendars"][0]["read_only"], true);
    let _ = std::fs::remove_dir_all(root);
}

/// `focus` starts, pauses and stops the timer with no window, and
/// `focus watch` prints a line for each change another program made.
#[test]
fn focus_is_controlled_and_watched() {
    use std::io::{BufRead, BufReader};
    let root = root("focus");
    let data_file = root.join("data/katlendar/data.json");
    let config_file = root.join("config/katlendar/config.json");
    let mut data = Data::sample(chrono::NaiveDate::from_ymd_opt(2026, 12, 14).unwrap());
    data.events.clear();
    data.save_to(&data_file, &config_file);
    let task = data.tasks.iter().find(|t| !t.done).unwrap().id.to_string();
    let cli = |args: &[&str]| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_katlendar-cli"));
        command
            .args(["--json", "focus"])
            .args(args)
            .env("XDG_DATA_HOME", root.join("data"))
            .env("XDG_CONFIG_HOME", root.join("config"))
            .env("XDG_RUNTIME_DIR", root.join("runtime"));
        command
    };
    let run = |args: &[&str], code: i32| -> serde_json::Value {
        let output = cli(args).output().unwrap();
        assert_eq!(output.status.code(), Some(code), "{args:?}: {output:?}");
        serde_json::from_slice(&output.stdout).unwrap()
    };
    let mut watch = cli(&["watch"]).stdout(Stdio::piped()).spawn().unwrap();
    let mut lines = BufReader::new(watch.stdout.take().unwrap()).lines();
    let mut next =
        || -> serde_json::Value { serde_json::from_str(&lines.next().unwrap().unwrap()).unwrap() };
    assert_eq!(next()["state"], "off");

    assert_eq!(run(&[], 0)["state"], "off");
    assert_eq!(
        run(&["start"], 4)["error"]["refusal"],
        "nothing_planned_now"
    );
    let started = run(&["start", &task], 0);
    assert_eq!(started["outcome"]["timer"]["state"], "work", "{started}");
    let seen = next();
    assert_eq!(
        (&seen["state"], &seen["paused"]),
        (&"work".into(), &false.into())
    );
    run(&["pause"], 0);
    assert_eq!(next()["paused"], true);
    assert_eq!(run(&[], 0)["paused"], true);
    run(&["stop"], 0);
    assert_eq!(next()["state"], "off");

    watch.kill().unwrap();
    let _ = watch.wait();
    let _ = std::fs::remove_dir_all(root);
}

/// `show` says by its exit code whether the item is open, and whether a
/// Katlendar has to be started for it.
#[test]
fn show_reports_what_came_of_it() {
    let _lock = RUNTIME_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    use katlendar_core::{ipc::Shown, reminders::About};
    let root = root("show");
    let runtime = root.join("runtime");
    std::fs::create_dir_all(&runtime).unwrap();
    let cli = |args: &[&str]| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_katlendar-cli"));
        command
            .args(["--json", "show"])
            .args(args)
            .env("XDG_RUNTIME_DIR", &runtime)
            .env("XDG_ACTIVATION_TOKEN", "leave")
            .stdout(Stdio::piped());
        command
    };
    let read = |output: std::process::Output| -> (Option<i32>, serde_json::Value) {
        let value = serde_json::from_slice(&output.stdout).unwrap();
        (output.status.code(), value)
    };
    let (code, said) = read(cli(&["event", "5"]).output().unwrap());
    assert_eq!((code, &said["ok"]), (Some(5), &false.into()));

    std::env::set_var("XDG_RUNTIME_DIR", &runtime);
    let mut server = Server::bind_with_timeout(std::time::Duration::from_secs(2)).unwrap();
    for (shown, code, ok) in [
        (Some(Shown::Opened), 0, true),
        (Some(Shown::Asking), 0, true),
        (Some(Shown::Busy), 4, false),
        (Some(Shown::NotFound), 4, false),
        // an older window
        (None, 3, false),
    ] {
        let child = cli(&["task", "5"]).spawn().unwrap();
        let until = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while std::time::Instant::now() < until
            && !server
                .poll(|request| {
                    assert!(matches!(
                        request,
                        Request::Show { item: About::Task(5), token: Some(t) } if t == "leave"
                    ));
                    match shown {
                        Some(shown) => Response::Show { shown },
                        None => Response::Error {
                            message: "unknown variant `show`, expected one of `run`, `ask`".into(),
                        },
                    }
                })
                .unwrap()
        {
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let (got, said) = read(child.wait_with_output().unwrap());
        assert_eq!(got, Some(code), "{shown:?}: {said}");
        assert_eq!(said["ok"], ok, "{shown:?}: {said}");
    }
    let _ = std::fs::remove_dir_all(root);
}
