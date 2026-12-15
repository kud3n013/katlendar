use katlendar_core::model::Data;
use std::{
    io::Write,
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
#[ignore = "pending MCP client wiring through shared GUI-first agent client"]
fn mcp_reads_and_writes_through_live_gui_ipc_before_store_fallback() {
    // Keep this acceptance slot next to the protocol tests: it must exercise
    // tools/list plus one read and one write against a live ipc::Server, then
    // assert that the server observed both requests.
}
