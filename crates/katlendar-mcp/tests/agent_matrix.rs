use katlendar_core::model::Data;
use serde_json::json;
use std::{
    io::{BufRead, BufReader, Write},
    process::{Command, Stdio},
    time::{SystemTime, UNIX_EPOCH},
};

#[test]
fn stdio_tool_response_is_json_and_does_not_leak_private_url() {
    let root = std::env::temp_dir().join(format!(
        "katlendar-mcp-secrets-{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let data_home = root.join("data");
    let config_home = root.join("config");
    let data_file = data_home.join("katlendar/data.json");
    let config_file = config_home.join("katlendar/config.json");
    std::fs::create_dir_all(data_file.parent().unwrap()).unwrap();
    std::fs::create_dir_all(config_file.parent().unwrap()).unwrap();
    let mut data = Data::sample(chrono::NaiveDate::from_ymd_opt(2026, 12, 14).unwrap());
    let calendar = data.calendars.first_mut().unwrap();
    calendar.url = Some("https://agent:mcp-secret@example.test/private.ics".into());
    calendar.url_secret = true;
    data.save_to(&data_file, &config_file);

    let mut child = Command::new(env!("CARGO_BIN_EXE_katlendar-mcp"))
        .env("XDG_DATA_HOME", &data_home)
        .env("XDG_CONFIG_HOME", &config_home)
        .env("XDG_RUNTIME_DIR", root.join("runtime"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let input = child.stdin.as_mut().unwrap();
    for message in [
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26","capabilities":{},"clientInfo":{"name":"test","version":"0"}}}"#,
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"collections","arguments":{}}}"#,
    ] {
        writeln!(input, "{message}").unwrap();
    }
    drop(child.stdin.take());
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success(), "stderr: {:?}", output.stderr);
    let text = String::from_utf8(output.stdout).unwrap();
    for line in text.lines() {
        let _: serde_json::Value = serde_json::from_str(line).unwrap();
    }
    assert!(!text.contains("mcp-secret"));
    assert!(!text.contains("private.ics"));
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn an_id_that_matches_nothing_is_refused_over_mcp() {
    let root = std::env::temp_dir().join(format!(
        "katlendar-mcp-not-found-{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let (data_home, config_home) = (root.join("data"), root.join("config"));
    let data_file = data_home.join("katlendar/data.json");
    let config_file = config_home.join("katlendar/config.json");
    std::fs::create_dir_all(data_file.parent().unwrap()).unwrap();
    std::fs::create_dir_all(config_file.parent().unwrap()).unwrap();
    let mut data = Data::sample(chrono::NaiveDate::from_ymd_opt(2026, 12, 14).unwrap());
    let (task, given, unknown) = (data.tasks[0].id, data.tasks[1].id, data.tasks[2].id);
    let noon = chrono::NaiveDate::from_ymd_opt(2026, 12, 16)
        .unwrap()
        .and_hms_opt(12, 0, 0)
        .unwrap();
    data.events.retain(|e| e.task_id.is_none());
    for id in [given, unknown] {
        let t = data.task_mut(id).unwrap();
        (t.due, t.done, t.repeat) = (None, false, Default::default());
        data.place_task(id, noon).unwrap();
    }
    // as in data from before it was kept who set a date
    data.task_mut(unknown).unwrap().due_by = None;
    data.save_to(&data_file, &config_file);
    let event = data.events.iter().find(|e| e.task_id.is_none()).unwrap().id;

    let mut child = Command::new(env!("CARGO_BIN_EXE_katlendar-mcp"))
        .env("XDG_DATA_HOME", &data_home)
        .env("XDG_CONFIG_HOME", &config_home)
        .env("XDG_RUNTIME_DIR", root.join("runtime"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    let mut ask = |lines: String| -> serde_json::Value {
        writeln!(input, "{lines}").unwrap();
        let mut line = String::new();
        output.read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap()
    };
    ask(r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26","capabilities":{},"clientInfo":{"name":"test","version":"0"}}}
{"jsonrpc":"2.0","method":"notifications/initialized"}"#.into());
    // one call after the other: each waits for its answer
    let mut call = |tool: &str, arguments: serde_json::Value| -> serde_json::Value {
        let reply = ask(json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call",
            "params": {"name": tool, "arguments": arguments}})
        .to_string());
        let text = reply["result"]["content"][0]["text"].as_str();
        serde_json::from_str(text.unwrap_or_else(|| panic!("{reply}"))).unwrap()
    };
    for id in [99_999, event] {
        let said = call("delete_task", json!({ "id": id }));
        assert_eq!(said["ok"], false, "{said}");
        assert_eq!(said["refusal"]["refusal"], "not_found", "{said}");
        assert!(said["result"].is_null(), "{said}");
    }
    for tool in ["plan_preview", "plan_apply"] {
        let said = call(tool, json!({"list": 99_999}));
        assert_eq!(said["refusal"]["refusal"], "invalid_list", "{said}");
    }
    // unscheduling says what became of the task's due date
    for (id, removed) in [(given, true), (unknown, false)] {
        let session = data.events.iter().find(|e| e.task_id == Some(id)).unwrap();
        let said = call("delete_event", json!({ "id": session.id }));
        assert_eq!(said["ok"], true, "{said}");
        assert_eq!(
            said["result"]["due"],
            json!({"task": id, "day": session.start.date(), "removed": removed}),
            "{said}"
        );
    }
    let said = call("tasks", json!({ "open": false }));
    let due = |id: u64| {
        let all = said["tasks"].as_array().unwrap_or_else(|| panic!("{said}"));
        all.iter().find(|t| t["id"] == id).unwrap()["due"].clone()
    };
    assert!(due(given).is_null());
    assert!(due(unknown).is_string(), "only a question");

    let said = call("delete_task", json!({ "id": task }));
    assert_eq!(said["ok"], true, "{said}");
    assert_eq!(said["result"]["outcome"], "task_deleted");
    let said = call("delete_task", json!({ "id": task }));
    assert_eq!(said["refusal"]["refusal"], "not_found", "deleted before");

    drop(input);
    assert!(child.wait().unwrap().success());
    let _ = std::fs::remove_dir_all(root);
}

/// The tools reach the timer and give it back; with no window, the saved
/// data keeps it from one call to the next.
#[test]
fn the_focus_timer_is_read_and_controlled_over_mcp() {
    let root = std::env::temp_dir().join(format!(
        "katlendar-mcp-focus-{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let (data_home, config_home) = (root.join("data"), root.join("config"));
    let data_file = data_home.join("katlendar/data.json");
    let config_file = config_home.join("katlendar/config.json");
    std::fs::create_dir_all(data_file.parent().unwrap()).unwrap();
    std::fs::create_dir_all(config_file.parent().unwrap()).unwrap();
    let mut data = Data::sample(chrono::NaiveDate::from_ymd_opt(2026, 12, 14).unwrap());
    // nothing is planned now
    data.events.clear();
    data.save_to(&data_file, &config_file);
    let task = data.tasks.iter().find(|t| !t.done).unwrap().id;

    let mut child = Command::new(env!("CARGO_BIN_EXE_katlendar-mcp"))
        .env("XDG_DATA_HOME", &data_home)
        .env("XDG_CONFIG_HOME", &config_home)
        .env("XDG_RUNTIME_DIR", root.join("runtime"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    let mut ask = |lines: String| -> serde_json::Value {
        writeln!(input, "{lines}").unwrap();
        let mut line = String::new();
        output.read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap()
    };
    ask(r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26","capabilities":{},"clientInfo":{"name":"test","version":"0"}}}
{"jsonrpc":"2.0","method":"notifications/initialized"}"#.into());
    // one call after the other: each waits for its answer
    let mut reply_to = |tool: &str, arguments: serde_json::Value| -> serde_json::Value {
        ask(json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call",
            "params": {"name": tool, "arguments": arguments}})
        .to_string())
    };
    // a misspelt argument is refused, not passed over
    let reply = reply_to("start_focus_timer", json!({ "task_id": task }));
    assert_eq!(reply["result"]["isError"], true, "{reply}");
    let mut call = |tool: &str, arguments: serde_json::Value| -> serde_json::Value {
        let reply = reply_to(tool, arguments);
        let text = reply["result"]["content"][0]["text"].as_str();
        serde_json::from_str(text.unwrap_or_else(|| panic!("{reply}"))).unwrap()
    };
    assert_eq!(call("focus_timer", json!({}))["state"], "off");
    let said = call("pause_focus_timer", json!({}));
    assert_eq!(said["refusal"]["refusal"], "no_timer", "{said}");
    let said = call("start_focus_timer", json!({ "task": null }));
    assert_eq!(said["refusal"]["refusal"], "nothing_planned_now", "{said}");
    let said = call("start_focus_timer", json!({ "task": 99_999 }));
    assert_eq!(said["refusal"]["refusal"], "not_found", "{said}");
    let said = call("start_focus_timer", json!({ "task": task }));
    assert_eq!(said["result"]["timer"]["state"], "work", "{said}");
    assert_eq!(said["result"]["timer"]["task"], task);
    let said = call("skip_break", json!({}));
    assert_eq!(said["refusal"]["refusal"], "no_break", "{said}");
    let said = call("pause_focus_timer", json!({}));
    assert_eq!(said["result"]["timer"]["paused"], true, "{said}");
    let timer = call("focus_timer", json!({}));
    assert_eq!(
        (&timer["paused"], &timer["task"]),
        (&json!(true), &json!(task))
    );
    assert!(timer["left_s"].as_i64().unwrap() > 24 * 60, "{timer}");
    let said = call("continue_focus_timer", json!({}));
    assert_eq!(said["result"]["timer"]["paused"], false, "{said}");
    // off for this task ends it
    let off = json!({ "task": task, "on": false });
    let said = call("set_task_focus_timer", off);
    assert_eq!(said["result"]["timer"]["state"], "off", "{said}");
    call("start_focus_timer", json!({ "task": task }));
    let said = call("stop_focus_timer", json!({}));
    assert_eq!(said["result"]["timer"]["state"], "off", "{said}");
    call("start_focus_timer", json!({ "task": task }));
    call("toggle_task", json!({ "id": task }));
    assert_eq!(call("focus_timer", json!({}))["state"], "off", "ticked off");

    drop(input);
    assert!(child.wait().unwrap().success());
    let _ = std::fs::remove_dir_all(root);
}

/// Every object a schema describes that names its fields takes no others.
fn assert_closed(tool: &str, schema: &serde_json::Value) {
    if schema.get("properties").is_some_and(|p| p.is_object()) {
        assert_eq!(schema["additionalProperties"], false, "{tool}: {schema}");
    }
    match schema {
        serde_json::Value::Object(o) => o.values().for_each(|v| assert_closed(tool, v)),
        serde_json::Value::Array(a) => a.iter().for_each(|v| assert_closed(tool, v)),
        _ => {}
    }
}

/// Goes over the tools the server lists, so one added later without
/// `deny_unknown_fields` fails here.
#[test]
fn every_tool_refuses_an_argument_it_does_not_know() {
    let root = std::env::temp_dir().join(format!(
        "katlendar-mcp-unknown-{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let data_file = root.join("data/katlendar/data.json");
    let config_file = root.join("config/katlendar/config.json");
    let mut data = Data::sample(chrono::NaiveDate::from_ymd_opt(2026, 12, 14).unwrap());
    data.events.clear();
    data.lists[0].read_only = true;
    data.save_to(&data_file, &config_file);

    let mut child = Command::new(env!("CARGO_BIN_EXE_katlendar-mcp"))
        .env("XDG_DATA_HOME", root.join("data"))
        .env("XDG_CONFIG_HOME", root.join("config"))
        .env("XDG_RUNTIME_DIR", root.join("runtime"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    let mut ask = |lines: String| -> serde_json::Value {
        writeln!(input, "{lines}").unwrap();
        let mut line = String::new();
        output.read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap()
    };
    ask(r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26","capabilities":{},"clientInfo":{"name":"test","version":"0"}}}
{"jsonrpc":"2.0","method":"notifications/initialized"}"#.into());
    let listed = ask(r#"{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}"#.into());
    let mut call = |params: serde_json::Value| -> serde_json::Value {
        ask(
            json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": params})
                .to_string(),
        )
    };
    let before = std::fs::read(&data_file).unwrap();
    let tools = listed["result"]["tools"].as_array().unwrap();
    assert!(tools.len() > 30, "{}", tools.len());
    for tool in tools {
        let name = tool["name"].as_str().unwrap();
        let schema = &tool["inputSchema"];
        let known = schema["properties"].as_object();
        let known = known.unwrap_or_else(|| panic!("{name} lists no properties"));
        assert_closed(name, schema);
        let reply = call(json!({"name": name, "arguments": {"no_such_argument": 1}}));
        assert_eq!(reply["result"]["isError"], true, "{name}: {reply}");
        let text = reply["result"]["content"][0]["text"].as_str().unwrap();
        for said in known.keys().map(String::as_str).chain(["no_such_argument"]) {
            assert!(text.contains(&format!("`{said}`")), "{name}: {text}");
        }
    }
    // beside right ones too
    let misspelt = json!({"title": "Misspelt", "minutes": 30});
    let reply = call(json!({"name": "create_task", "arguments": misspelt}));
    let text = reply["result"]["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("`minutes`") && text.contains("`duration`"));
    assert_eq!(
        std::fs::read(&data_file).unwrap(),
        before,
        "nothing changed"
    );

    // no arguments at all, and null for those that may be left out
    let mut answer = |params: serde_json::Value| -> serde_json::Value {
        let reply = call(params);
        let text = reply["result"]["content"][0]["text"].as_str();
        serde_json::from_str(text.unwrap_or_else(|| panic!("{reply}"))).unwrap()
    };
    let said = answer(json!({"name": "collections"}));
    assert_eq!(said["lists"][0]["read_only"], true, "{said}");
    assert_eq!(said["lists"][1]["read_only"], false, "{said}");
    let said = answer(json!({"name": "focus_timer", "arguments": {}}));
    assert_eq!(said["state"], "off", "{said}");
    let said = answer(json!({"name": "start_focus_timer"}));
    assert_eq!(said["refusal"]["refusal"], "nothing_planned_now", "{said}");
    let nulls = json!({"title": "Nulls", "notes": null, "due": null, "earliest": null,
        "duration": null, "priority": null, "list": null, "tags": null, "start": null});
    let said = answer(json!({"name": "create_task", "arguments": nulls}));
    assert_eq!(said["ok"], true, "{said}");

    drop(input);
    assert!(child.wait().unwrap().success());
    let _ = std::fs::remove_dir_all(root);
}

#[test]
#[ignore = "pending MCP client wiring through shared GUI-first agent client"]
fn mcp_reads_and_writes_through_live_gui_ipc_before_store_fallback() {
    // Keep this acceptance slot next to the protocol tests: it must exercise
    // tools/list plus one read and one write against a live ipc::Server, then
    // assert that the server observed both requests.
}
