use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

#[test]
fn stdio_protocol_lists_explicit_tools_and_exits_on_eof() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_katlendar-mcp"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn MCP server");
    let input = child.stdin.as_mut().unwrap();
    for message in [
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26","capabilities":{},"clientInfo":{"name":"test","version":"0"}}}"#,
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}"#,
    ] {
        writeln!(input, "{message}").unwrap();
    }
    drop(child.stdin.take());

    let output = child.wait_with_output().expect("wait for EOF shutdown");
    assert!(
        output.status.success(),
        "server failed: {:?}",
        output.status
    );
    assert!(
        output.stderr.is_empty(),
        "protocol server wrote to stderr: {:?}",
        output.stderr
    );

    let lines: Vec<_> = BufReader::new(output.stdout.as_slice())
        .lines()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(lines.len(), 2, "unexpected protocol output: {lines:?}");
    let initialize: serde_json::Value = serde_json::from_str(&lines[0]).unwrap();
    assert_eq!(initialize["id"], 1);
    let tools: serde_json::Value = serde_json::from_str(&lines[1]).unwrap();
    let names: Vec<_> = tools["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["name"].as_str().unwrap())
        .collect();
    assert!(names.contains(&"agenda"));
    assert!(names.contains(&"toggle_task"));
    for expected in [
        "find_free_time",
        "plan_preview",
        "plan_apply",
        "schedule_task",
    ] {
        assert!(
            names.contains(&expected),
            "missing tool {expected}: {names:?}"
        );
    }
    assert!(!names.contains(&"execute_command"));

    let tools = tools["result"]["tools"].as_array().unwrap();
    let preview = tools
        .iter()
        .find(|tool| tool["name"] == "plan_preview")
        .unwrap();
    let description = preview["description"].as_str().unwrap();
    assert!(description.contains("without saving"));
    assert!(description.contains("structured"));

    for (name, required, optional) in [
        (
            "create_task",
            "title",
            &[
                "notes", "due", "earliest", "duration", "priority", "list", "tags", "start",
            ][..],
        ),
        (
            "create_event",
            "start",
            &["notes", "end", "all_day", "calendar"][..],
        ),
    ] {
        let tool = tools.iter().find(|tool| tool["name"] == name).unwrap();
        let schema = &tool["inputSchema"];
        assert!(schema["required"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v == required));
        for field in optional {
            assert!(
                schema["properties"].get(field).is_some(),
                "{name} missing {field}"
            );
        }
        assert!(tool["description"].as_str().unwrap().contains("GUI-first"));
        assert!(tool["description"]
            .as_str()
            .unwrap()
            .contains("direct store"));
    }

    let create_task = tools
        .iter()
        .find(|tool| tool["name"] == "create_task")
        .unwrap();
    let schema = &create_task["inputSchema"];
    assert!(schema["properties"]["earliest"]["type"]
        .as_array()
        .unwrap()
        .iter()
        .any(|value| value == "string"));
    assert!(schema["properties"]["priority"]["type"]
        .as_array()
        .unwrap()
        .iter()
        .any(|value| value == "integer"));
    assert!(schema["properties"]["tags"]["type"]
        .as_array()
        .unwrap()
        .iter()
        .any(|value| value == "array"));
    assert_eq!(schema["properties"]["tags"]["items"]["type"], "string");
    let description = create_task["description"].as_str().unwrap();
    assert!(description.contains("earliest"));
    assert!(description.contains("priority"));
    assert!(description.contains("tags"));
}
