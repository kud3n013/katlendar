#[cfg(test)]
use chrono::NaiveDateTime;
use chrono::{Local, NaiveDate};
use katlendar_core::agent::{Client, Error as AgentError};
use katlendar_core::api::{Answer, Collection, Command, NoteOf, Outcome, Query, Refusal};
use katlendar_core::checklist::Spot;
use katlendar_core::focus::{wait, FocusAction, FocusState};
use katlendar_core::ipc::{self, ShowError, Shown};
use katlendar_core::reminders::About;
use katlendar_core::store::OpenError;
use katlendar_core::strings::tr;
use serde_json::json;
use std::env;

const OK: i32 = 0;
const USAGE: i32 = 2;
const DATA_ERROR: i32 = 3;
const REFUSED: i32 = 4;
/// `show` needs the window, and no Katlendar is open
const NOT_OPEN: i32 = 5;

#[derive(Debug, PartialEq)]
enum Request {
    Agenda {
        from: NaiveDate,
        days: u32,
    },
    Tasks {
        list: Option<u64>,
        open: bool,
    },
    Complete {
        id: u64,
    },
    Subtasks {
        task: u64,
    },
    /// a change to a task's subtasks
    Subtask(Box<Command>),
    Events {
        from: NaiveDate,
        days: u32,
    },
    Collections,
    Plan {
        list: Option<u64>,
    },
    Doctor,
    Serve {
        port: u16,
    },
    /// the focus timer as it is
    Focus,
    FocusDo(FocusAction),
    /// a line at every change of it, and every so many seconds as well
    FocusWatch {
        every: Option<u64>,
    },
    /// bring the window forward with this open in it
    Show(About),
}

fn subtask(command: Command) -> Request {
    Request::Subtask(Box::new(command))
}

fn usage() -> &'static str {
    "Usage: katlendar [--json] <agenda|task|event|show|collections|plan|focus|doctor|serve>\n\nCommands:\n  agenda [DATE] [--days N]\n  task list [--all] [--list ID]\n  task complete ID\n  task subtasks ID    each with its number N, those under it further in\n  task tick ID N\n  task untick ID N\n  task add ID TEXT [--before N | --after N | --under N]\n  task move ID N <--before M | --after M | --under M>\n  event list [DATE] [--days N]\n  show <event|task> ID    open it in Katlendar's window, which must be running\n  collections\n  plan [--list ID]\n  focus               the focus timer: its task, work or break, the time left\n  focus start [TASK]  for the task planned now, or for this one\n  focus <pause|continue|skip|stop>    skip ends a break early\n  focus <on|off> TASK    whether it starts by itself for a task\n  focus watch [--every SECONDS]    a line at every change, until stopped\n  doctor\n  serve [--port N]    the read-only local HTTP API, until stopped"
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

/// `--before N`, `--after N` or `--under N`: a place beside or under a
/// task's Nth subtask. None without one.
fn parse_spot(args: &[String]) -> Result<Option<Spot>, String> {
    match args {
        [] => Ok(None),
        [flag, n] => {
            let n = parse_number(n)?;
            match flag.as_str() {
                "--before" => Ok(Some(Spot::Before(n))),
                "--after" => Ok(Some(Spot::After(n))),
                "--under" => Ok(Some(Spot::Under(n))),
                _ => Err(format!("unknown place: {flag}")),
            }
        }
        _ => Err("a place is one of --before N, --after N and --under N".into()),
    }
}
fn parse_number(value: &str) -> Result<usize, String> {
    value
        .parse()
        .map_err(|_| format!("invalid subtask number: {value}"))
}

/// The `task` commands that read or change its subtasks.
fn parse_subtasks(action: &str, args: &[String]) -> Result<Request, String> {
    let need = |i: usize, what: &str| {
        args.get(i)
            .ok_or_else(|| format!("task {action} needs {what}"))
    };
    let task = parse_id(need(0, "a task id")?)?;
    let of = NoteOf::Task(task);
    let only = |n: usize| match args.get(n) {
        Some(more) => Err(format!("unknown task {action} argument: {more}")),
        None => Ok(()),
    };
    Ok(match action {
        "subtasks" => {
            only(1)?;
            Request::Subtasks { task }
        }
        "add" => subtask(Command::AddSubtask {
            of,
            text: need(1, "the subtask's text")?.clone(),
            spot: parse_spot(&args[2..])?,
        }),
        _ => {
            let index = parse_number(need(1, "a subtask's number")?)?;
            subtask(if action == "move" {
                let spot = parse_spot(&args[2..])?
                    .ok_or("task move needs --before N, --after N or --under N")?;
                Command::PlaceSubtask { of, index, spot }
            } else {
                only(2)?;
                Command::TickSubtask {
                    of,
                    index,
                    done: action == "tick",
                }
            })
        }
    })
}

fn parse_focus(args: &[String]) -> Result<Request, String> {
    let action = args.first().map_or("state", String::as_str);
    let most = match action {
        "start" | "on" | "off" => 2,
        "watch" => 3,
        _ => 1,
    };
    if let Some(more) = args.get(most) {
        return Err(format!("unknown focus {action} argument: {more}"));
    }
    let task = || args.get(1).map(|id| parse_id(id)).transpose();
    Ok(Request::FocusDo(match action {
        "state" => return Ok(Request::Focus),
        "watch" => {
            let every = match (args.get(1).map(String::as_str), args.get(2)) {
                (None, _) => None,
                (Some("--every"), Some(n)) => Some(
                    n.parse()
                        .ok()
                        .filter(|n| *n > 0)
                        .ok_or("--every is a number of seconds")?,
                ),
                (Some("--every"), None) => return Err("--every needs a value".into()),
                (Some(more), _) => return Err(format!("unknown focus watch argument: {more}")),
            };
            return Ok(Request::FocusWatch { every });
        }
        "start" => FocusAction::Start { task: task()? },
        "pause" => FocusAction::Pause,
        "continue" => FocusAction::Continue,
        "skip" => FocusAction::SkipBreak,
        "stop" => FocusAction::Stop,
        "on" | "off" => FocusAction::SetTask {
            task: task()?.ok_or_else(|| format!("focus {action} needs a task id"))?,
            on: action == "on",
        },
        _ => return Err(format!("unknown focus command: {action}")),
    }))
}

fn parse_show(args: &[String]) -> Result<Request, String> {
    let (kind, id) = match args {
        [kind, id] => (kind.as_str(), id),
        [_, _, more, ..] => return Err(format!("unknown show argument: {more}")),
        _ => return Err("show needs event or task, and an id".into()),
    };
    Ok(Request::Show(match kind {
        "event" => About::Event(parse_id(id)?),
        "task" => About::Task(parse_id(id)?),
        _ => return Err(format!("show takes event or task, not {kind}")),
    }))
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
                "subtasks" | "tick" | "untick" | "add" | "move" => {
                    parse_subtasks(action, &args[2..])
                }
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
        "show" => parse_show(&args[1..]),
        "focus" => parse_focus(&args[1..]),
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
fn collection_line(c: &Collection) -> String {
    let read_only = if c.read_only == Some(true) {
        "  read-only"
    } else {
        ""
    };
    format!("  {}  {}  [#{}]{read_only}", c.name, color(c.color), c.id)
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
        Answer::Subtasks { subtasks } => {
            let subtasks = subtasks.unwrap_or_default();
            if subtasks.is_empty() {
                println!("No subtasks.");
            }
            for s in subtasks {
                let count = if s.under > 0 {
                    format!("  {}/{}", s.done_under, s.under)
                } else {
                    String::new()
                };
                println!(
                    "{:>3} {}{} {}{count}",
                    s.index,
                    "  ".repeat(s.depth),
                    if s.done { "✓" } else { "·" },
                    s.text
                );
            }
        }
        Answer::Collections { calendars, lists } => {
            println!("Calendars:");
            for c in calendars {
                println!("{}", collection_line(&c));
            }
            println!("Task lists:");
            println!("  Inbox  [#0]");
            for l in lists {
                println!("{}", collection_line(&l));
            }
        }
        Answer::FocusTimer { timer } => println!("{}", timer.line()),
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
    } else if let Outcome::Focus { timer } = &outcome {
        println!("{}", timer.line());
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
                OpenError::Unreadable(file) => (
                    DATA_ERROR,
                    format!("{} can't be read; it was left as it is", file.display()),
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
        Request::Subtasks { task } => match client.ask(Query::Subtasks { task }) {
            Ok(Answer::Subtasks { subtasks: None }) => {
                return print_refusal(Refusal::NotFound, json_output)
            }
            Ok(answer) => print_answer(answer, json_output),
            Err(error) => return print_agent_error(error, json_output),
        },
        Request::Subtask(command) => match client.run(*command, now) {
            Ok(outcome) => print_outcome(outcome, json_output),
            Err(error) => return print_agent_error(error, json_output),
        },
        Request::Plan { list } => match client.run(Command::Plan { list }, now) {
            Ok(outcome) => print_outcome(outcome, json_output),
            Err(error) => return print_agent_error(error, json_output),
        },
        Request::Doctor => match client.ask(Query::Collections) {
            Ok(_) => print_doctor(json_output),
            Err(error) => return print_agent_error(error, json_output),
        },
        Request::Serve { port } => return serve(port, json_output),
        Request::Focus => match client.ask(Query::FocusTimer { now }) {
            Ok(answer) => print_answer(answer, json_output),
            Err(error) => return print_agent_error(error, json_output),
        },
        Request::FocusDo(focus) => match client.run(Command::Focus { focus }, now) {
            Ok(outcome) => print_outcome(outcome, json_output),
            Err(error) => return print_agent_error(error, json_output),
        },
        Request::FocusWatch { every } => return watch_focus(every, json_output),
        Request::Show(item) => return show(item, json_output),
    }
    OK
}

/// Has the open window come forward with an event or a task open in it.
/// It is not started when it is not running: how a desktop starts its apps
/// is the caller's to know, who learns from the exit code that it has to.
fn show(item: About, json_output: bool) -> i32 {
    // the leave to bring a window forward, from a launcher or a bar
    let token = std::env::var("XDG_ACTIVATION_TOKEN").ok();
    let (code, message) = match ipc::show(item, token) {
        Ok(Shown::NotFound) => return print_refusal(Refusal::NotFound, json_output),
        Ok(shown @ (Shown::Opened | Shown::Asking)) => {
            if json_output {
                print_json(json!({"ok": true, "shown": shown}));
            } else if shown == Shown::Asking {
                println!(
                    "{}",
                    tr("Katlendar asks about unsaved changes first, then opens it.")
                );
            } else {
                println!("{}", tr("Opened in Katlendar."));
            }
            return OK;
        }
        Ok(Shown::Busy) => (
            REFUSED,
            tr("A new block is being filled in in Katlendar. Finish or close it first.").into(),
        ),
        Err(ShowError::NotOpen) => (NOT_OPEN, tr("Katlendar is not open.").into()),
        Err(ShowError::TooOld) => (
            DATA_ERROR,
            tr("The Katlendar that is open is an older version, which can’t do this. Close it and open it again after an update.").into(),
        ),
        Err(ShowError::Remote(message)) => return print_agent_error(AgentError::Remote(message), json_output),
        Err(ShowError::Ipc(error)) => return print_agent_error(AgentError::Ipc(error), json_output),
    };
    print_error(message, json_output);
    code
}

fn print_error(message: String, json_output: bool) {
    if json_output {
        print_json(json!({"ok": false, "error": message}));
    } else {
        eprintln!("{message}");
    }
}

fn focus_now(client: &Client) -> Result<FocusState, AgentError> {
    let now = Local::now().naive_local();
    match client.ask(Query::FocusTimer { now })? {
        Answer::FocusTimer { timer } => Ok(*timer),
        _ => Err(AgentError::Protocol("another answer than asked for")),
    }
}

/// Prints the focus timer now and at every change, for scripts and status
/// bars. It ends when nobody reads any more, or when there is no answer the
/// first time; later it waits for Katlendar to answer again.
fn watch_focus(every: Option<u64>, json_output: bool) -> i32 {
    use std::io::Write;
    use std::time::{Duration, Instant};
    let client = Client::new();
    let mut timer = match focus_now(&client) {
        Ok(timer) => timer,
        Err(error) => return print_agent_error(error, json_output),
    };
    loop {
        let line = if json_output {
            serde_json::to_string(&timer).unwrap()
        } else {
            timer.line()
        };
        // a status bar that closed the pipe is done with it
        if writeln!(std::io::stdout(), "{line}").is_err() {
            return OK;
        }
        let rev = timer.rev;
        let until = every.map(|s| Instant::now() + Duration::from_secs(s));
        timer = loop {
            let seen = wait::wait(
                &katlendar_core::model::data_path(),
                until,
                || false,
                || {
                    let seen = focus_now(&client);
                    wait::Look {
                        enough: seen.as_ref().map_or(true, |t| t.rev != rev),
                        next: seen.as_ref().ok().and_then(|t| t.next()),
                        seen,
                    }
                },
            );
            match seen {
                Ok(timer) => break timer,
                Err(_) => std::thread::sleep(Duration::from_secs(2)),
            }
        };
    }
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
    fn parses_focus_commands() {
        let parse =
            |line: &str| parse_request(&line.split(' ').map(str::to_string).collect::<Vec<_>>());
        assert_eq!(parse("focus"), Ok(Request::Focus));
        for (line, action) in [
            ("focus start", FocusAction::Start { task: None }),
            ("focus start 7", FocusAction::Start { task: Some(7) }),
            ("focus pause", FocusAction::Pause),
            ("focus continue", FocusAction::Continue),
            ("focus skip", FocusAction::SkipBreak),
            ("focus stop", FocusAction::Stop),
            ("focus off 7", FocusAction::SetTask { task: 7, on: false }),
            ("focus on 7", FocusAction::SetTask { task: 7, on: true }),
        ] {
            assert_eq!(parse(line), Ok(Request::FocusDo(action)), "{line}");
        }
        assert_eq!(
            parse("focus watch"),
            Ok(Request::FocusWatch { every: None })
        );
        assert_eq!(
            parse("focus watch --every 30"),
            Ok(Request::FocusWatch { every: Some(30) })
        );
        for bad in [
            "focus now",
            "focus start x",
            "focus pause 7",
            "focus off",
            "focus watch --every",
            "focus watch --every 0",
            "focus watch 5",
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn parses_show() {
        let parse =
            |line: &str| parse_request(&line.split(' ').map(str::to_string).collect::<Vec<_>>());
        assert_eq!(parse("show event 7"), Ok(Request::Show(About::Event(7))));
        assert_eq!(parse("show task 7"), Ok(Request::Show(About::Task(7))));
        for bad in [
            "show",
            "show event",
            "show list 7",
            "show task x",
            "show task 7 8",
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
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
    fn parses_subtask_commands() {
        let parse =
            |line: &str| parse_request(&line.split(' ').map(str::to_string).collect::<Vec<_>>());
        let of = NoteOf::Task(7);
        assert_eq!(parse("task subtasks 7"), Ok(Request::Subtasks { task: 7 }));
        assert_eq!(
            parse("task untick 7 2"),
            Ok(subtask(Command::TickSubtask {
                of,
                index: 2,
                done: false
            }))
        );
        assert_eq!(
            parse("task add 7 Call --under 1"),
            Ok(subtask(Command::AddSubtask {
                of,
                spot: Some(Spot::Under(1)),
                text: "Call".into()
            }))
        );
        assert_eq!(
            parse("task move 7 3 --before 0"),
            Ok(subtask(Command::PlaceSubtask {
                of,
                index: 3,
                spot: Spot::Before(0)
            }))
        );
        for bad in [
            "task subtasks",
            "task tick 7",
            "task tick 7 1 2",
            "task move 7 3",
            "task add 7 a b",
            "task add 7 a --under x",
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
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
