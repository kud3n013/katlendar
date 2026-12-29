//! The local HTTP API: a read-only door to the calendars and tasks for
//! scripts and desktop widgets that can't speak MCP.
//!
//! It listens on 127.0.0.1 only, and every request but `/v1/health` needs
//! the token kept in the `api-token` file beside the data, sent as
//! `Authorization: Bearer <token>`. A web page can't read that file, so it
//! can't read the calendar either, even though it can reach the port. It
//! answers through whatever `ask` it is given: the window uses the same
//! GUI-first client as the CLI, so it sees what the window shows.
//!
//! Endpoints, all `GET`, all answering JSON:
//!
//! - `/v1/health`: `{"ok": true, "version": "…"}`, no token needed
//! - `/v1/agenda?from=YYYY-MM-DD&days=N`: events, today and 1 day by default
//! - `/v1/tasks?list=ID&open=false`: tasks, open ones of every list by default
//! - `/v1/collections`: calendars and task lists with their ids
//! - `/v1/free-time?from=YYYY-MM-DDTHH:MM&minutes=N&task=ID`: the first free slot
//! - `/v1/focus`: the focus timer. With `?rev=N&wait=SECONDS` the answer
//!   comes as soon as the timer's `rev` is another one than `N`, or after
//!   that many seconds

use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use chrono::{NaiveDate, NaiveDateTime};
use serde_json::{json, Value};

use crate::api::{Answer, Query};
use crate::focus::wait::{wait, Look};

/// The port the API listens on unless another is chosen.
pub const DEFAULT_PORT: u16 = 7841;

/// The longest agenda one request may ask for.
const MAX_DAYS: u32 = 366;

/// The longest a request may wait for the focus timer to change, in seconds.
const MAX_WAIT: u64 = 300;

/// How many requests may wait at once; one more is refused. Each has a
/// thread of its own, so the others are answered meanwhile.
const MAX_WAITING: usize = 16;

/// How a request is answered: a query in, the answer or a message out.
pub type Ask = dyn Fn(Query) -> Result<Answer, String> + Send + Sync;

/// Answers through the GUI-first client the CLI and MCP server use: the
/// open window when there is one, else the saved data, read-only.
pub fn agent_ask() -> Box<Ask> {
    use crate::agent::{Client, Error};
    use crate::store::OpenError;
    Box::new(|query| {
        Client::new().ask(query).map_err(|error| {
            match error {
                Error::Open(OpenError::AlreadyOpen) => {
                    "Katlendar is open, but its window did not answer"
                }
                Error::Open(OpenError::NoData) => "no Katlendar data exists yet",
                Error::Open(OpenError::Unreadable(_)) => "the Katlendar data can't be read",
                Error::Open(OpenError::LockUnavailable) => "the Katlendar data is busy",
                Error::Ipc(_) => "the Katlendar window did not answer in time",
                _ => "Katlendar could not answer",
            }
            .to_string()
        })
    })
}

/// The file the token is kept in, beside the data.
pub fn token_path() -> PathBuf {
    crate::model::data_path()
        .parent()
        .map(|dir| dir.join("api-token"))
        .unwrap_or_else(|| PathBuf::from("api-token"))
}

/// The token in [`token_path`], made the first time it is needed. Only the
/// person who owns the file can read it on Linux and macOS.
pub fn token() -> io::Result<String> {
    let path = token_path();
    if let Ok(text) = std::fs::read_to_string(&path) {
        let text = text.trim();
        if text.len() >= 32 {
            return Ok(text.to_string());
        }
    }
    let bytes: [u8; 32] = rand::random();
    let token: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    write_private(&path, &token)?;
    Ok(token)
}

#[cfg(unix)]
fn write_private(path: &std::path::Path, text: &str) -> io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)?;
    // a file made before with wider rights is narrowed too
    file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
    file.write_all(text.as_bytes())
}

#[cfg(not(unix))]
fn write_private(path: &std::path::Path, text: &str) -> io::Result<()> {
    // %APPDATA% is the user's own folder
    std::fs::write(path, text)
}

/// A running server; dropping it stops it.
pub struct Running {
    server: Arc<tiny_http::Server>,
    /// tells the requests that wait to answer now
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    port: u16,
}

impl Running {
    /// The port it listens on (the one asked for, or the one given for 0).
    pub fn port(&self) -> u16 {
        self.port
    }
}

impl Drop for Running {
    /// Stops taking requests and frees the port, so the API can start
    /// again on it at once. The thread is waited for only briefly: the
    /// window drops this on its own thread, and a request being answered
    /// may be waiting on that very thread to answer it.
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.server.unblock();
        let Some(thread) = self.thread.take() else {
            return;
        };
        let until = std::time::Instant::now() + std::time::Duration::from_millis(500);
        while !thread.is_finished() && std::time::Instant::now() < until {
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        if thread.is_finished() {
            let _ = thread.join();
        }
    }
}

/// Starts answering on 127.0.0.1:`port` on a thread of its own.
pub fn start(port: u16, token: String, ask: Box<Ask>) -> io::Result<Running> {
    // A server just stopped lets go of its port a moment later, on its
    // own thread, so a port in use is tried again for a short while.
    let mut tries = 0;
    let server = loop {
        match tiny_http::Server::http(("127.0.0.1", port)) {
            Ok(server) => break server,
            Err(error) => {
                let in_use = error
                    .downcast_ref::<io::Error>()
                    .is_some_and(|e| e.kind() == io::ErrorKind::AddrInUse);
                tries += 1;
                if !in_use || tries >= 20 {
                    let kind = if in_use {
                        io::ErrorKind::AddrInUse
                    } else {
                        io::ErrorKind::Other
                    };
                    return Err(io::Error::new(kind, error.to_string()));
                }
                std::thread::sleep(std::time::Duration::from_millis(25));
            }
        }
    };
    let port = server
        .server_addr()
        .to_ip()
        .map(|addr| addr.port())
        .unwrap_or(port);
    let server = Arc::new(server);
    let stop = Arc::new(AtomicBool::new(false));
    let thread = {
        let (server, stop) = (Arc::clone(&server), Arc::clone(&stop));
        let (token, ask): (Arc<str>, Arc<Ask>) = (token.into(), ask.into());
        let waiting = Arc::new(AtomicUsize::new(0));
        std::thread::Builder::new()
            .name("katlendar-http".into())
            .spawn(move || {
                for request in server.incoming_requests() {
                    let Some((rev, seconds)) = waits(request.url()) else {
                        answer(request, &token, &*ask);
                        continue;
                    };
                    if waiting.fetch_add(1, Ordering::Relaxed) >= MAX_WAITING {
                        waiting.fetch_sub(1, Ordering::Relaxed);
                        respond(request, error(503, "too many requests wait already"));
                        continue;
                    }
                    let (token, ask) = (Arc::clone(&token), Arc::clone(&ask));
                    let (stop, waiting) = (Arc::clone(&stop), Arc::clone(&waiting));
                    crate::worker::spawn("http-wait", move || {
                        let until = Instant::now() + Duration::from_secs(seconds);
                        answer_changed(request, &token, &*ask, rev, until, &stop);
                        waiting.fetch_sub(1, Ordering::Relaxed);
                    });
                }
            })?
    };
    Ok(Running {
        stop,
        server,
        thread: Some(thread),
        port,
    })
}

/// Whether a request is to wait for the focus timer to change: from which
/// `rev`, and for how many seconds. What is wrong with it, [`route`] says.
fn waits(url: &str) -> Option<(Option<u64>, u64)> {
    let (path, query) = url.split_once('?')?;
    if path != "/v1/focus" {
        return None;
    }
    let params = params(query);
    let number = |name: &str| {
        let (_, value) = params.iter().find(|(key, _)| key == name)?;
        value.parse::<u64>().ok()
    };
    let seconds = number("wait").filter(|s| (1..=MAX_WAIT).contains(s))?;
    Some((number("rev"), seconds))
}

/// Answers once the focus timer's `rev` is another one than `rev` (without
/// one, than it is now), at `until` at the latest.
fn answer_changed(
    request: tiny_http::Request,
    token: &str,
    ask: &Ask,
    rev: Option<u64>,
    until: Instant,
    stop: &AtomicBool,
) {
    let req = read(&request);
    let mut known = rev;
    let answer = wait(
        &crate::model::data_path(),
        Some(until),
        || stop.load(Ordering::Relaxed),
        || {
            let (status, body) = route(&req, token, now(), ask);
            let rev = body["rev"].as_u64();
            let known = *known.get_or_insert(rev.unwrap_or(0));
            Look {
                // a refusal is no reason to wait either
                enough: status != 200 || rev != Some(known),
                next: ["until", "ends"]
                    .into_iter()
                    .find_map(|k| serde_json::from_value(body[k].clone()).ok()),
                seen: (status, body),
            }
        },
    );
    respond(request, answer);
}

fn now() -> NaiveDateTime {
    chrono::Local::now().naive_local()
}

fn answer(request: tiny_http::Request, token: &str, ask: &Ask) {
    let answer = route(&read(&request), token, now(), ask);
    respond(request, answer);
}

/// The parts of a request that [`route`] needs.
fn read(request: &tiny_http::Request) -> Request {
    let header = |name: &'static str| {
        request
            .headers()
            .iter()
            .find(|h| h.field.equiv(name))
            .map(|h| h.value.as_str().to_string())
    };
    Request {
        method: request.method().as_str().to_string(),
        url: request.url().to_string(),
        authorization: header("Authorization"),
        host: header("Host"),
        origin: header("Origin"),
    }
}

fn respond(request: tiny_http::Request, (status, body): (u16, Value)) {
    let mut response = tiny_http::Response::from_string(body.to_string())
        .with_status_code(status)
        .with_header(header_of("Content-Type", "application/json; charset=utf-8"))
        .with_header(header_of("Cache-Control", "no-store"));
    if status == 401 {
        response = response.with_header(header_of("WWW-Authenticate", "Bearer"));
    }
    let _ = request.respond(response);
}

fn header_of(name: &str, value: &str) -> tiny_http::Header {
    tiny_http::Header::from_bytes(name.as_bytes(), value.as_bytes()).expect("a valid header")
}

/// What [`route`] needs of a request.
#[derive(Clone, Debug, Default)]
pub struct Request {
    pub method: String,
    pub url: String,
    pub authorization: Option<String>,
    pub host: Option<String>,
    pub origin: Option<String>,
}

fn error(status: u16, message: &str) -> (u16, Value) {
    (status, json!({ "error": message }))
}

/// Answers one request: its status and JSON body.
pub fn route(req: &Request, token: &str, now: NaiveDateTime, ask: &Ask) -> (u16, Value) {
    // a page that points its own name at 127.0.0.1 still sends that name
    if !req.host.as_deref().is_none_or(local_host) {
        return error(403, "only local requests are answered");
    }
    // pages are kept out altogether; scripts and widgets send no Origin
    if req.origin.is_some() {
        return error(403, "requests from web pages are not answered");
    }
    if req.method != "GET" {
        return error(405, "the API only reads; use GET");
    }
    let (path, query) = req.url.split_once('?').unwrap_or((&req.url, ""));
    let params = params(query);
    let param = |name: &str| {
        params
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    };
    if path == "/v1/health" {
        return (
            200,
            json!({ "ok": true, "version": env!("CARGO_PKG_VERSION") }),
        );
    }
    if !authorized(req.authorization.as_deref(), token) {
        return error(
            401,
            "send the token from the api-token file as a Bearer token",
        );
    }
    let query = match path {
        "/v1/agenda" | "/v1/events" => {
            let from = match param("from") {
                Some(v) => match NaiveDate::parse_from_str(v, "%Y-%m-%d") {
                    Ok(d) => d,
                    Err(_) => return error(400, "from is a date like 2026-12-24"),
                },
                None => now.date(),
            };
            let days = match param("days").map(str::parse::<u32>) {
                None => 1,
                Some(Ok(d)) if (1..=MAX_DAYS).contains(&d) => d,
                Some(_) => return error(400, "days is a number from 1 to 366"),
            };
            Query::Agenda { from, days }
        }
        "/v1/tasks" => {
            let list = match param("list").map(str::parse::<u64>) {
                None => None,
                Some(Ok(id)) => Some(id),
                Some(Err(_)) => return error(400, "list is a task list's id"),
            };
            let open = match param("open") {
                None | Some("true") | Some("1") => true,
                Some("false") | Some("0") => false,
                Some(_) => return error(400, "open is true or false"),
            };
            Query::Tasks { list, open }
        }
        "/v1/collections" => Query::Collections,
        "/v1/free-time" => {
            let Some(from) = param("from").and_then(parse_datetime) else {
                return error(400, "from is a date and time like 2026-12-24T09:00");
            };
            let minutes = match param("minutes").map(str::parse::<i64>) {
                Some(Ok(m)) if (1..=24 * 60).contains(&m) => m,
                _ => return error(400, "minutes is a number from 1 to 1440"),
            };
            let task = match param("task").map(str::parse::<u64>) {
                None => None,
                Some(Ok(id)) => Some(id),
                Some(Err(_)) => return error(400, "task is a task's id"),
            };
            Query::FreeTime {
                from,
                minutes,
                task,
            }
        }
        "/v1/focus" => {
            let bad = |name: &str, most: u64| {
                param(name).is_some_and(|v| v.parse::<u64>().map_or(true, |n| n > most))
            };
            if bad("wait", MAX_WAIT) {
                return error(400, "wait is a number of seconds up to 300");
            }
            if bad("rev", u64::MAX) {
                return error(400, "rev is the number the last answer had");
            }
            Query::FocusTimer { now }
        }
        _ => return error(404, "no such endpoint; see /v1/health"),
    };
    match ask(query) {
        Ok(answer) => match serde_json::to_value(answer) {
            Ok(value) => (200, value),
            Err(_) => error(500, "the answer could not be written"),
        },
        Err(message) => error(503, &message),
    }
}

fn local_host(host: &str) -> bool {
    let name = match host.strip_prefix('[') {
        Some(rest) => rest.split(']').next().unwrap_or(""),
        None => host.rsplit_once(':').map_or(host, |(name, _)| name),
    };
    matches!(name, "127.0.0.1" | "localhost" | "::1")
}

fn authorized(header: Option<&str>, token: &str) -> bool {
    let Some(given) = header.and_then(|h| h.strip_prefix("Bearer ")) else {
        return false;
    };
    let (a, b) = (given.trim().as_bytes(), token.as_bytes());
    // compared in full every time, so the time taken tells nothing
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn parse_datetime(value: &str) -> Option<NaiveDateTime> {
    ["%Y-%m-%dT%H:%M:%S", "%Y-%m-%dT%H:%M", "%Y-%m-%d %H:%M"]
        .iter()
        .find_map(|f| NaiveDateTime::parse_from_str(value, f).ok())
}

fn params(query: &str) -> Vec<(String, String)> {
    query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            (decode(key), decode(value))
        })
        .collect()
}

fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => out.push(b' '),
            b'%' => match bytes
                .get(i + 1..i + 3)
                .and_then(|hex| std::str::from_utf8(hex).ok())
                .and_then(|hex| u8::from_str_radix(hex, 16).ok())
            {
                Some(b) => {
                    out.push(b);
                    i += 2;
                }
                None => out.push(b'%'),
            },
            b => out.push(b),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::Collection;

    const TOKEN: &str = "0123456789abcdef0123456789abcdef";

    fn get(url: &str, auth: bool) -> Request {
        Request {
            method: "GET".into(),
            url: url.into(),
            authorization: auth.then(|| format!("Bearer {TOKEN}")),
            host: Some("127.0.0.1:7841".into()),
            origin: None,
        }
    }

    fn day() -> NaiveDateTime {
        let day = NaiveDate::from_ymd_opt(2026, 12, 24).unwrap();
        day.and_hms_opt(9, 0, 0).unwrap()
    }

    /// Answers every query with its own Debug text, so a test sees what
    /// the request was turned into.
    fn echo(query: Query) -> Result<Answer, String> {
        match query {
            Query::Collections => Ok(Answer::Collections {
                calendars: vec![Collection {
                    id: 1,
                    name: "Main".into(),
                    color: [1, 2, 3],
                    read_only: Some(true),
                }],
                lists: vec![],
            }),
            other => Err(format!("{other:?}")),
        }
    }

    #[test]
    fn health_needs_no_token_and_the_rest_do() {
        let (status, body) = route(&get("/v1/health", false), TOKEN, day(), &echo);
        assert_eq!(status, 200);
        assert_eq!(body["ok"], true);
        let (status, _) = route(&get("/v1/collections", false), TOKEN, day(), &echo);
        assert_eq!(status, 401);
        let mut wrong = get("/v1/collections", false);
        wrong.authorization = Some(format!("Bearer {}", TOKEN.replace('0', "1")));
        assert_eq!(route(&wrong, TOKEN, day(), &echo).0, 401);
        let mut short = get("/v1/collections", false);
        short.authorization = Some("Bearer 0123".into());
        assert_eq!(route(&short, TOKEN, day(), &echo).0, 401);
        let (status, body) = route(&get("/v1/collections", true), TOKEN, day(), &echo);
        assert_eq!(status, 200);
        assert_eq!(body["calendars"][0]["name"], "Main");
        assert_eq!(body["calendars"][0]["read_only"], true);
    }

    #[test]
    fn pages_and_other_hosts_are_refused() {
        let mut page = get("/v1/collections", true);
        page.origin = Some("https://example.com".into());
        assert_eq!(route(&page, TOKEN, day(), &echo).0, 403);
        let mut rebound = get("/v1/collections", true);
        rebound.host = Some("evil.example:7841".into());
        assert_eq!(route(&rebound, TOKEN, day(), &echo).0, 403);
        for host in ["localhost:7841", "[::1]:7841", "127.0.0.1"] {
            let mut ok = get("/v1/collections", true);
            ok.host = Some(host.into());
            assert_eq!(route(&ok, TOKEN, day(), &echo).0, 200, "{host}");
        }
        let mut post = get("/v1/collections", true);
        post.method = "POST".into();
        assert_eq!(route(&post, TOKEN, day(), &echo).0, 405);
    }

    #[test]
    fn requests_become_the_queries_they_name() {
        let asked = |url: &str| route(&get(url, true), TOKEN, day(), &echo).1["error"].clone();
        assert_eq!(asked("/v1/agenda"), "Agenda { from: 2026-12-24, days: 1 }");
        assert_eq!(
            asked("/v1/agenda?from=2027-01-02&days=7"),
            "Agenda { from: 2027-01-02, days: 7 }"
        );
        assert_eq!(asked("/v1/tasks"), "Tasks { list: None, open: true }");
        assert_eq!(
            asked("/v1/tasks?list=3&open=false"),
            "Tasks { list: Some(3), open: false }"
        );
        assert_eq!(
            asked("/v1/free-time?from=2026-12-24T09%3A30&minutes=45"),
            "FreeTime { from: 2026-12-24T09:30:00, minutes: 45, task: None }"
        );
    }

    #[test]
    fn bad_values_are_told_apart() {
        let status = |url: &str| route(&get(url, true), TOKEN, day(), &echo).0;
        assert_eq!(status("/v1/agenda?from=tomorrow"), 400);
        assert_eq!(status("/v1/agenda?days=0"), 400);
        assert_eq!(status("/v1/agenda?days=9999"), 400);
        assert_eq!(status("/v1/tasks?open=maybe"), 400);
        assert_eq!(status("/v1/free-time?minutes=30"), 400);
        assert_eq!(status("/v1/focus?wait=soon"), 400);
        assert_eq!(status("/v1/focus?wait=301"), 400);
        assert_eq!(status("/v1/focus?rev=x&wait=5"), 400);
        assert_eq!(status("/v1/nothing"), 404);
        // what the data could not answer is told as unavailable
        assert_eq!(status("/v1/tasks"), 503);
    }

    #[test]
    fn decodes_percent_escapes() {
        assert_eq!(decode("09%3A30"), "09:30");
        assert_eq!(decode("a+b"), "a b");
        assert_eq!(decode("50%"), "50%");
        assert_eq!(decode("%zz"), "%zz");
    }

    #[test]
    fn stopping_frees_the_port_at_once() {
        let ask: Box<Ask> = Box::new(|_| Err("unused".into()));
        let first = start(0, "t".repeat(64), ask).unwrap();
        let port = first.port();
        drop(first);
        let ask: Box<Ask> = Box::new(|_| Err("unused".into()));
        let again = start(port, "t".repeat(64), ask);
        assert!(again.is_ok(), "{:?}", again.err());
    }

    #[test]
    fn serves_over_a_real_socket() {
        use std::io::{Read, Write};
        let running = start(0, TOKEN.into(), Box::new(echo)).unwrap();
        let fetch = |auth: &str| {
            let mut stream = std::net::TcpStream::connect(("127.0.0.1", running.port())).unwrap();
            write!(
                stream,
                "GET /v1/collections HTTP/1.1\r\nHost: 127.0.0.1\r\n{auth}Connection: close\r\n\r\n"
            )
            .unwrap();
            let mut text = String::new();
            stream.read_to_string(&mut text).unwrap();
            text
        };
        let refused = fetch("");
        assert!(refused.starts_with("HTTP/1.1 401"), "{refused}");
        assert!(refused.contains("WWW-Authenticate: Bearer"));
        let answered = fetch(&format!("Authorization: Bearer {TOKEN}\r\n"));
        assert!(answered.starts_with("HTTP/1.1 200"), "{answered}");
        assert!(answered.contains("\"Main\""));
        drop(running);
    }

    /// The timer's `rev` as the tests set it.
    fn timer(rev: u64) -> Result<Answer, String> {
        let timer = crate::focus::FocusState {
            rev,
            ..Default::default()
        };
        Ok(Answer::FocusTimer {
            timer: Box::new(timer),
        })
    }

    fn fetch(port: u16, path: &str) -> String {
        use std::io::{Read, Write};
        let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(
            stream,
            "GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {TOKEN}\r\nConnection: close\r\n\r\n"
        )
        .unwrap();
        let mut text = String::new();
        stream.read_to_string(&mut text).unwrap();
        text
    }

    /// Requests that wait hold up no other one, however many there are, and
    /// one too many is refused at once. Stopping the server ends the wait.
    #[test]
    fn a_request_that_waits_blocks_no_other() {
        let ask = |query: Query| match query {
            Query::FocusTimer { .. } => timer(7),
            other => echo(other),
        };
        let running = start(0, TOKEN.into(), Box::new(ask)).unwrap();
        let port = running.port();
        // another rev than the one it has: answered at once
        let begun = Instant::now();
        assert!(fetch(port, "/v1/focus?rev=3&wait=60").contains("\"rev\":7"));
        assert!(fetch(port, "/v1/focus").contains("\"state\":\"off\""));
        let waiting: Vec<_> = (0..MAX_WAITING)
            .map(|_| {
                std::thread::spawn(move || loop {
                    // the look below may have taken the last place
                    let text = fetch(port, "/v1/focus?rev=7&wait=60");
                    if !text.starts_with("HTTP/1.1 503") {
                        return text;
                    }
                })
            })
            .collect();
        // the last of them is taken in when one more is refused
        while !fetch(port, "/v1/focus?rev=7&wait=1").starts_with("HTTP/1.1 503") {
            assert!(begun.elapsed() < Duration::from_secs(20));
        }
        let asked = Instant::now();
        for _ in 0..20 {
            assert!(fetch(port, "/v1/collections").contains("\"Main\""));
        }
        assert!(asked.elapsed() < Duration::from_secs(2));
        assert!(waiting.iter().all(|w| !w.is_finished()));
        drop(running);
        for w in waiting {
            assert!(w.join().unwrap().contains("\"rev\":7"));
        }
        assert!(begun.elapsed() < Duration::from_secs(30));
    }
}
