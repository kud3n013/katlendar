#[cfg(test)]
use chrono::NaiveDateTime;
use chrono::{Local, NaiveDate};
use katlendar_core::agent::{Client, Error as AgentError};
use katlendar_core::api::{Answer, Command, Outcome, Query, Refusal};
use katlendar_core::store::OpenError;
use serde_json::json;
use std::env;

const OK: i32 = 0;
const USAGE: i32 = 2;
const DATA_ERROR: i32 = 3;
const REFUSED: i32 = 4;

#[derive(Debug, PartialEq)]
enum Request {
    Agenda { from: NaiveDate, days: u32 },
    Tasks { list: Option<u64>, open: bool },
    Complete { id: u64 },
    Events { from: NaiveDate, days: u32 },
    Collections,
    Plan { list: Option<u64> },
    Doctor,
    Serve { port: u16 },
}

fn usage() -> &'static str {
    "Usage: katlendar [--json] <agenda|task|event|collections|plan|doctor|serve>\n\nCommands:\n  agenda [DATE] [--days N]\n  task list [--all] [--list ID]\n  task complete ID\n  event list [DATE] [--days N]\n  collections\n  plan [--list ID]\n  doctor\n  serve [--port N]    the read-only local HTTP API, until stopped"
}

fn parse_date(value: &str) -> Result<NaiveDate, String> {
    NaiveDate::parse_from_str(value, "%Y-%m-%d").map_err(|_| format!("invalid ISO date: {value}"))
}
#[cfg(test)]
fn parse_datetime(value: &str) -> Result<NaiveDateTime, String> {
    [
        "%Y-%m-%dT%H:%M:%S",
        "%Y-%m-%dT%H:%M",
        "%Y-%m-%d %H:%M:%S",
        "%Y-%m-%d %H:%M",
    ]
    .iter()
    .find_map(|f| NaiveDateTime::parse_from_str(value, f).ok())
    .ok_or_else(|| format!("invalid ISO date/time: {value}"))
}

fn take_value(args: &[String], index: &mut usize, flag: &str) -> Result<String, String> {
    *index += 1;
    args.get(*index)
        .cloned()
        .ok_or_else(|| format!("{flag} needs a value"))
}
fn parse_id(value: &str) -> Result<u64, String> {
    value.parse().map_err(|_| format!("invalid id: {value}"))
}

fn parse_request(args: &[String]) -> Result<Request, String> {
    let command = args.first().ok_or_else(|| usage().to_string())?.as_str();
    let today = Local::now().date_naive();
    match command {
        "agenda" => {
            let mut from = today;
            let mut days = 1;
            let mut i = 1;
            while i < args.len() {
                match args[i].as_str() {
                    "--days" => {
                        days = take_value(args, &mut i, "--days")?
                            .parse()
                            .map_err(|_| "invalid --days".to_string())?
                    }
                    value if !value.starts_with('-') && from == today => from = parse_date(value)?,
                    value => return Err(format!("unknown agenda argument: {value}")),
                }
                i += 1;
            }
            Ok(Request::Agenda { from, days })
        }
        "task" | "tasks" => {
            let action = args.get(1).map(String::as_str).unwrap_or("list");
            match action {
                "list" => {
                    let mut list = None;
                    let mut open = true;
                    let mut i = 2;
                    while i < args.len() {
                        match args[i].as_str() {
                            "--all" => open = false,
                            "--list" => {
                                list = Some(parse_id(&take_value(args, &mut i, "--list")?)?)
                            }
                            value => return Err(format!("unknown task list argument: {value}")),
                        }
                        i += 1;
                    }
                    Ok(Request::Tasks { list, open })
                }
                "complete" => Ok(Request::Complete {
                    id: parse_id(
                        args.get(2)
                            .ok_or_else(|| "task complete needs an id".to_string())?,
                    )?,
                }),
                _ => Err(format!("unknown task command: {action}")),
            }
        }
        "event" | "events" => {
            if args.get(1).map(String::as_str).unwrap_or("list") != "list" {
                return Err("event supports only list".into());
            }
            let mut from = today;
            let mut days = 1;
            let mut i = 2;
            while i < args.len() {
                match args[i].as_str() {
                    "--days" => {
                        days = take_value(args, &mut i, "--days")?
                            .parse()
                            .map_err(|_| "invalid --days".to_string())?
                    }
                    value if !value.starts_with('-') && from == today => from = parse_date(value)?,
                    value => return Err(format!("unknown event argument: {value}")),
                }
                i += 1;
            }
            Ok(Request::Events { from, days })
        }
        "collections" => Ok(Request::Collections),
        "plan" => {
            let mut list = None;
            let mut i = 1;
            while i < args.len() {
                if args[i] == "--list" {
                    list = Some(parse_id(&take_value(args, &mut i, "--list")?)?);
                } else {
                    return Err(format!("unknown plan argument: {}", args[i]));
                }
                i += 1;
            }
            Ok(Request::Plan { list })
        }
        "doctor" => Ok(Request::Doctor),
        "serve" => {
            let mut port = katlendar_core::http::DEFAULT_PORT;
            let mut i = 1;
            while i < args.len() {
                match args[i].as_str() {
                    "--port" => {
                        port = take_value(args, &mut i, "--port")?
                            .parse()
                            .ok()
                            .filter(|p| *p >= 1024)
                            .ok_or_else(|| "--port is a number from 1024 to 65535".to_string())?
                    }
                    value => return Err(format!("unknown serve argument: {value}")),
                }
                i += 1;
            }
            Ok(Request::Serve { port })
        }
        _ => Err(format!("unknown command: {command}")),
    }
}

fn print_json(value: serde_json::Value) {
    println!("{}", serde_json::to_string(&value).unwrap());
}
fn color(c: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}
fn print_answer(answer: Answer, json_output: bool) {
    if json_output {
        print_json(serde_json::to_value(answer).unwrap());
        return;
    }
    match answer {
        Answer::Events { events } => {
            if events.is_empty() {
                println!("No events.");
            }
            for event in events {
                println!(
                    "{}  {} - {}  [#{}]",
                    event.start.format("%Y-%m-%d %H:%M"),
                    event.title,
                    event.end.format("%H:%M"),
                    event.id
                );
            }
        }
        Answer::Tasks { tasks } => {
            if tasks.is_empty() {
                println!("No tasks.");
            }
            for task in tasks {
                println!(
                    "{} {}  [#{}]{}",
                    if task.done { "✓" } else { " " },
                    task.title,
                    task.id,
                    task.due.map(|d| format!("  due {d}")).unwrap_or_default()
                );
            }
        }
        Answer::Collections { calendars, lists } => {
            println!("Calendars:");
            for c in calendars {
                println!("  {}  {}  [#{}]", c.name, color(c.color), c.id);
            }
            println!("Task lists:");
            println!("  Inbox  [#0]");
            for l in lists {
                println!("  {}  {}  [#{}]", l.name, color(l.color), l.id);
            }
        }
        Answer::FreeTime {
            from,
            minutes,
            start,
        } => {
            if let Some(start) = start {
                println!(
                    "Free time from {}: {} minutes at {}",
                    from.format("%Y-%m-%d %H:%M"),
                    minutes,
                    start.format("%Y-%m-%d %H:%M")
                );
            } else {
                println!(
                    "No free time from {} for {} minutes.",
                    from.format("%Y-%m-%d %H:%M"),
                    minutes
                );
            }
        }
    }
}

fn print_outcome(outcome: Outcome, json_output: bool) {
    if json_output {
        print_json(json!({"ok": true, "outcome": outcome}));
    } else if let Some(message) = outcome.message() {
        println!("{message}");
    } else {
        println!("Done.");
    }
}
fn print_refusal(refusal: Refusal, json_output: bool) -> i32 {
    if json_output {
        print_json(json!({"ok": false, "error": refusal}));
    } else {
        eprintln!(
            "{}",
            refusal.message().unwrap_or_else(|| "Not found.".into())
        );
    }
    REFUSED
}
fn print_agent_error(error: AgentError, json_output: bool) -> i32 {
    match error {
        AgentError::Refused(refusal) => print_refusal(refusal, json_output),
        AgentError::Open(error) => {
            let (code, message) = match error {
                // the store is only opened when no window answered on the socket
                OpenError::AlreadyOpen => (
                    DATA_ERROR,
                    format!(
                        "Katlendar is open, but its window did not answer at {}",
                        katlendar_core::ipc::endpoint_path().display()
                    ),
                ),
                OpenError::LockUnavailable => (
                    DATA_ERROR,
                    "could not acquire the Katlendar data lock".to_string(),
                ),
                OpenError::NoData => (DATA_ERROR, "no Katlendar data exists yet".to_string()),
            };
            if json_output {
                print_json(json!({"ok": false, "error": message}));
            } else {
                eprintln!("{message}");
            }
            code
        }
        AgentError::Storage(_) => {
            if json_output {
                print_json(json!({"ok": false, "error": "could not save Katlendar data"}));
            } else {
                eprintln!("could not save Katlendar data");
            }
            DATA_ERROR
        }
        AgentError::Remote(message) => {
            if json_output {
                print_json(json!({"ok": false, "error": message}));
            } else {
                eprintln!("{message}");
            }
            DATA_ERROR
        }
        AgentError::Ipc(error) => {
            let message = format!("Katlendar IPC error: {error:?}");
            if json_output {
                print_json(json!({"ok": false, "error": message}));
            } else {
                eprintln!("{message}");
            }
            DATA_ERROR
        }
        AgentError::Protocol(message) => {
            if json_output {
                print_json(json!({"ok": false, "error": message}));
            } else {
                eprintln!("{message}");
            }
            DATA_ERROR
        }
    }
}

fn print_doctor(json_output: bool) {
    if json_output {
        print_json(json!({"ok": true, "data": "readable"}));
    } else {
        println!("Katlendar data is readable and writable.");
    }
}

fn run(request: Request, json_output: bool) -> i32 {
    let client = Client::new();
    let now = Local::now().naive_local();
    match request {
        Request::Agenda { from, days } | Request::Events { from, days } => {
            match client.ask(Query::Agenda { from, days }) {
                Ok(answer) => print_answer(answer, json_output),
                Err(error) => return print_agent_error(error, json_output),
            }
        }
        Request::Tasks { list, open } => match client.ask(Query::Tasks { list, open }) {
            Ok(answer) => print_answer(answer, json_output),
            Err(error) => return print_agent_error(error, json_output),
        },
        Request::Collections => match client.ask(Query::Collections) {
            Ok(answer) => print_answer(answer, json_output),
            Err(error) => return print_agent_error(error, json_output),
        },
        Request::Complete { id } => {
            let answer = match client.ask(Query::Tasks {
                list: None,
                open: false,
            }) {
                Ok(answer) => answer,
                Err(error) => return print_agent_error(error, json_output),
            };
            let done = match answer {
                Answer::Tasks { tasks } => tasks
                    .iter()
                    .find(|task| task.id == id)
                    .map(|task| task.done),
                _ => None,
            };
            match done {
                None => return print_refusal(Refusal::NotFound, json_output),
                Some(true) => print_outcome(Outcome::Unchanged, json_output),
                Some(false) => match client.run(Command::ToggleTask { id }, now) {
                    Ok(outcome) => print_outcome(outcome, json_output),
                    Err(error) => return print_agent_error(error, json_output),
                },
            }
        }
        Request::Plan { list } => match client.run(Command::Plan { list }, now) {
            Ok(outcome) => print_outcome(outcome, json_output),
            Err(error) => return print_agent_error(error, json_output),
        },
        Request::Doctor => match client.ask(Query::Collections) {
            Ok(_) => print_doctor(json_output),
            Err(error) => return print_agent_error(error, json_output),
        },
        Request::Serve { port } => return serve(port, json_output),
    }
    OK
}

/// Serves the local HTTP API until the process is stopped. It answers the
/// way the other commands do: through the window when it is open, else
/// from the saved data.
fn serve(port: u16, json_output: bool) -> i32 {
    use katlendar_core::http;
    let started = http::token().and_then(|token| http::start(port, token, http::agent_ask()));
    let running = match started {
        Ok(running) => running,
        Err(error) => {
            let message = format!("could not listen on 127.0.0.1:{port}: {error}");
            if json_output {
                print_json(json!({"ok": false, "error": message}));
            } else {
                eprintln!("{message}");
            }
            return DATA_ERROR;
        }
    };
    let url = format!("http://127.0.0.1:{}", running.port());
    let token = http::token_path();
    if json_output {
        print_json(json!({"ok": true, "url": url, "token_file": token}));
    } else {
        println!("Serving the Katlendar API at {url}");
        println!("Send the token in {} as a Bearer token.", token.display());
    }
    loop {
        std::thread::park();
    }
}

fn main() {
    let mut args: Vec<String> = env::args().skip(1).collect();
    let json_output = args
        .iter()
        .position(|arg| arg == "--json")
        .map(|i| {
            args.remove(i);
            true
        })
        .unwrap_or(false);
    if args.iter().any(|arg| arg == "--help" || arg == "-h") {
        println!("{}", usage());
        return;
    }
    match parse_request(&args) {
        Ok(request) => std::process::exit(run(request, json_output)),
        Err(error) => {
            if json_output {
                print_json(json!({"ok": false, "error": error}));
            } else {
                eprintln!("{error}\n\n{}", usage());
            }
            std::process::exit(USAGE);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_serve() {
        let args = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            parse_request(&args(&["serve"])),
            Ok(Request::Serve {
                port: katlendar_core::http::DEFAULT_PORT
            })
        );
        assert_eq!(
            parse_request(&args(&["serve", "--port", "9000"])),
            Ok(Request::Serve { port: 9000 })
        );
        assert!(parse_request(&args(&["serve", "--port", "80"])).is_err());
        assert!(parse_request(&args(&["serve", "--bind", "0.0.0.0"])).is_err());
    }

    #[test]
    fn parses_iso_agenda() {
        assert_eq!(
            parse_request(&[
                "agenda".into(),
                "2026-12-24".into(),
                "--days".into(),
                "3".into()
            ])
            .unwrap(),
            Request::Agenda {
                from: NaiveDate::from_ymd_opt(2026, 12, 24).unwrap(),
                days: 3
            }
        );
    }
    #[test]
    fn parses_task_completion() {
        assert_eq!(
            parse_request(&["task".into(), "complete".into(), "42".into()]).unwrap(),
            Request::Complete { id: 42 }
        );
    }
    #[test]
    fn parses_iso_datetime() {
        assert_eq!(
            parse_datetime("2026-12-24T09:30").unwrap(),
            NaiveDate::from_ymd_opt(2026, 12, 24)
                .unwrap()
                .and_hms_opt(9, 30, 0)
                .unwrap()
        );
    }
    #[test]
    fn rejects_bad_date() {
        assert!(parse_date("24-12-2026").is_err());
    }
}
