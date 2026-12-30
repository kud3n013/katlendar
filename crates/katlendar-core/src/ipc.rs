//! Local GUI/CLI IPC using newline-delimited JSON over a per-user local socket.
//!
//! The window's [`Server`] takes requests in on a thread of its own, so a CLI
//! or MCP client is answered even while the window is not drawn (hidden on
//! another workspace, minimised, covered). Each request waits in a queue
//! until the app handles it through [`Server::poll`]; the thread that took
//! it in writes the answer back.
use crate::api::{Answer, Command, Outcome, Query, Refusal};
use crate::reminders::About;
use crate::strings::tr;
use chrono::NaiveDateTime;
use interprocess::{
    local_socket::{
        prelude::*, ConnectOptions, GenericFilePath, Listener, ListenerNonblockingMode,
        ListenerOptions, Name,
    },
    ConnectWaitMode,
};
use serde::{Deserialize, Serialize};
use std::{
    io::{self, Read, Write},
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering},
        mpsc, Arc, Mutex,
    },
    time::{Duration, Instant},
};

pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(3);
const MAX_MESSAGE: usize = 1024 * 1024;
/// At most this many clients are served at once; one more is let go unread.
const MAX_CLIENTS: usize = 16;

/// Where a request taken in by the listener stands: waiting in the queue,
/// taken up by the app (its answer will come), or given up by its client's
/// thread (it must never run).
const QUEUED: u8 = 0;
const CLAIMED: u8 = 1;
const ABANDONED: u8 = 2;

fn serialize_result<S, T, E>(result: &Result<T, E>, serializer: S) -> Result<S::Ok, S::Error>
where
    S: serde::Serializer,
    T: Serialize,
    E: Serialize,
{
    match result {
        Ok(value) => value.serialize(serializer),
        Err(error) => error.serialize(serializer),
    }
}

fn deserialize_result<'de, D, T, E>(deserializer: D) -> Result<Result<T, E>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::de::DeserializeOwned,
    E: serde::de::DeserializeOwned,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    if value.get("refusal").is_some() {
        serde_json::from_value(value)
            .map(Err)
            .map_err(serde::de::Error::custom)
    } else {
        serde_json::from_value(value)
            .map(Ok)
            .map_err(serde::de::Error::custom)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "request", rename_all = "snake_case")]
pub enum Request {
    Run {
        command: Command,
        now: NaiveDateTime,
    },
    Ask {
        query: Query,
    },
    Preview {
        command: Command,
        now: NaiveDateTime,
    },
    /// Katlendar was opened again while this copy runs: make way for the
    /// new one (save and quit), unless something is being edited, in which
    /// case the window comes to the front instead. `token` is the new
    /// copy's leave to bring a window to the front (Wayland's activation
    /// token), for when it is this one's window that comes.
    Handover {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        token: Option<String>,
    },
    /// Bring the window to the front with the editor of one event or task
    /// open in it, as a script or a desktop widget asks when it is clicked.
    /// `token` is the caller's leave to do so, as in `Handover`.
    Show {
        item: About,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        token: Option<String>,
    },
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "response", rename_all = "snake_case")]
pub enum Response {
    Run {
        #[serde(
            serialize_with = "serialize_result",
            deserialize_with = "deserialize_result"
        )]
        result: Result<Outcome, Refusal>,
    },
    Ask {
        answer: Answer,
    },
    Preview {
        result: Result<Outcome, Refusal>,
    },
    /// whether the copy that runs quits for the new one
    Handover {
        granted: bool,
    },
    Show {
        shown: Shown,
    },
    Error {
        message: String,
    },
}
/// What came of a [`Request::Show`]. The window comes to the front for all
/// but `NotFound`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Shown {
    /// its editor is open
    Opened,
    /// an open editor has unsaved changes: the window asks about those, and
    /// the item opens after a Save or a Discard
    Asking,
    /// a new block is being filled in, which opening an item would drop, so
    /// nothing opened
    Busy,
    /// no event or task has that id, and nothing happened
    NotFound,
}
#[derive(Debug)]
pub enum Error {
    /// The endpoint lookup found no GUI listener. This is the only transport
    /// failure that permits a direct-store fallback.
    EndpointUnavailable(io::Error),
    Io(io::Error),
    Json(serde_json::Error),
    MessageTooLarge,
    InvalidEndpoint,
}
impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}
impl From<serde_json::Error> for Error {
    fn from(e: serde_json::Error) -> Self {
        Self::Json(e)
    }
}

pub fn endpoint_path() -> PathBuf {
    #[cfg(unix)]
    {
        return runtime_dir(std::env::var_os("XDG_RUNTIME_DIR")).join("katlendar.sock");
    }
    #[cfg(windows)]
    {
        return PathBuf::from(format!(
            r"\\.\pipe\katlendar-{}",
            std::env::var("USERNAME").unwrap_or_else(|_| "user".into())
        ));
    }
    #[allow(unreachable_code)]
    PathBuf::from("katlendar.sock")
}
/// The folder that holds the socket. Both ends must find the same one, but
/// an agent host may start the MCP server with a bare environment (Claude
/// Desktop passes only HOME, LOGNAME, PATH, SHELL and USER), while the window
/// starts in the desktop session with `XDG_RUNTIME_DIR` set. Without it, the
/// session's folder is still `/run/user/<uid>` on Linux, so look there before
/// falling back to the temp folder.
#[cfg(unix)]
fn runtime_dir(xdg: Option<std::ffi::OsString>) -> PathBuf {
    if let Some(dir) = xdg.filter(|dir| !dir.is_empty()) {
        return dir.into();
    }
    #[cfg(target_os = "linux")]
    if let Some(dir) = user_run_dir() {
        return dir;
    }
    std::env::temp_dir().join("katlendar-runtime")
}
/// `/run/user/<uid>` when it exists and is this user's.
#[cfg(target_os = "linux")]
fn user_run_dir() -> Option<PathBuf> {
    use std::os::unix::fs::MetadataExt;
    // /proc/self belongs to the process's user; std has no getuid
    let uid = std::fs::metadata("/proc/self").ok()?.uid();
    let dir = PathBuf::from(format!("/run/user/{uid}"));
    let meta = std::fs::metadata(&dir).ok()?;
    (meta.is_dir() && meta.uid() == uid).then_some(dir)
}
fn name() -> Result<Name<'static>, Error> {
    endpoint_path()
        .to_fs_name::<GenericFilePath>()
        .map_err(|_| Error::InvalidEndpoint)
        .map(Name::into_owned)
}

type Wake = Arc<dyn Fn() + Send + Sync>;

/// What the listener thread and the [`Server`] share.
struct Shared {
    stop: AtomicBool,
    /// called once a request waits in the queue, to wake the app
    wake: Mutex<Option<Wake>>,
    clients: AtomicUsize,
}
impl Shared {
    fn wake(&self) {
        let wake = self.wake.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if let Some(wake) = wake {
            wake();
        }
    }
}

/// A request waiting for the app, with the way back to its client.
struct Pending {
    request: Request,
    state: Arc<AtomicU8>,
    reply: mpsc::SyncSender<Response>,
}

/// The GUI's end of the socket. A thread waits for clients and reads each
/// one's request; the app answers them with [`Server::poll`] whenever it
/// runs, which it is woken to do by the function given to
/// [`Server::set_wake`].
pub struct Server {
    endpoint: PathBuf,
    /// the socket file this server made, so Drop removes no other's
    #[cfg(unix)]
    file: Option<(u64, u64)>,
    queue: mpsc::Receiver<Pending>,
    shared: Arc<Shared>,
    thread: Option<std::thread::JoinHandle<()>>,
}
impl Server {
    pub fn bind() -> Result<Self, Error> {
        Self::bind_with_timeout(DEFAULT_TIMEOUT)
    }
    /// `timeout` bounds each client: how long its request may take to
    /// arrive, and how long it may wait for the app to take it up. A
    /// request the app has not taken up by then is answered with an error
    /// and never runs.
    pub fn bind_with_timeout(timeout: Duration) -> Result<Self, Error> {
        let endpoint = endpoint_path();
        #[cfg(unix)]
        if let Some(parent) = endpoint.parent() {
            std::fs::create_dir_all(parent)?;
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700))?;
        }
        #[cfg_attr(not(unix), allow(unused_mut))]
        let mut opts = ListenerOptions::new()
            .name(name()?)
            // the listener thread waits in accept; each client's stream is
            // then made nonblocking (see `serve`)
            .nonblocking(ListenerNonblockingMode::Neither)
            // Drop removes the file, and only while it is still this one's
            .reclaim_name(false)
            .try_overwrite(true)
            .max_spin_time(Duration::from_millis(250));
        #[cfg(unix)]
        {
            use interprocess::os::unix::local_socket::ListenerOptionsExt;
            opts = opts.mode(0o600);
        }
        let listener = opts.create_sync()?;
        #[cfg(unix)]
        let file = file_id(&endpoint);
        let shared = Arc::new(Shared {
            stop: AtomicBool::new(false),
            wake: Mutex::new(None),
            clients: AtomicUsize::new(0),
        });
        let (sender, queue) = mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("katlendar-ipc".into())
            .spawn({
                let shared = shared.clone();
                move || listen(listener, sender, shared, timeout)
            })?;
        Ok(Self {
            endpoint,
            #[cfg(unix)]
            file,
            queue,
            shared,
            thread: Some(thread),
        })
    }
    /// Sets what is called, on the listener's thread, when a request is
    /// waiting: the window passes a function that asks it to run.
    pub fn set_wake(&self, wake: impl Fn() + Send + Sync + 'static) {
        *self.shared.wake.lock().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(wake));
    }
    /// Answers the oldest waiting request with `handler`, without waiting
    /// for one. True when a request was handled and its answer handed back
    /// to its client; false when none was waiting. A client that went quiet,
    /// sent too much or sent no request is dealt with on the listener's side
    /// and never reaches `handler`. An error means the listener has stopped
    /// and no request will come any more.
    pub fn poll<F>(&mut self, handler: F) -> Result<bool, Error>
    where
        F: FnOnce(Request) -> Response,
    {
        loop {
            let pending = match self.queue.try_recv() {
                Ok(pending) => pending,
                Err(mpsc::TryRecvError::Empty) => return Ok(false),
                Err(mpsc::TryRecvError::Disconnected) => {
                    return Err(io::Error::other("IPC listener stopped").into())
                }
            };
            // its client's thread gave up on it: it was never run, and is not
            if pending
                .state
                .compare_exchange(QUEUED, CLAIMED, Ordering::AcqRel, Ordering::Acquire)
                .is_err()
            {
                continue;
            }
            let _ = pending.reply.send(handler(pending.request));
            return Ok(true);
        }
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::SeqCst);
        // the listener thread waits in accept: a connection of our own lets
        // it see `stop`
        if let Ok(name) = self.endpoint.as_path().to_fs_name::<GenericFilePath>() {
            let _ = ConnectOptions::new()
                .name(name)
                .wait_mode(ConnectWaitMode::Timeout(Duration::from_millis(100)))
                .connect_sync();
        }
        if let Some(thread) = self.thread.take() {
            let until = Instant::now() + Duration::from_millis(500);
            while !thread.is_finished() && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(1));
            }
            // one that did not see the connection is left to itself
            if thread.is_finished() {
                let _ = thread.join();
            }
        }
        // an answer given just before the app quits (a handover) is still
        // on its way to the client: let it go out before the process ends
        let until = Instant::now() + Duration::from_millis(500);
        while self.shared.clients.load(Ordering::SeqCst) > 0 && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(1));
        }
        #[cfg(unix)]
        if self.file.is_some() && file_id(&self.endpoint) == self.file {
            let _ = std::fs::remove_file(&self.endpoint);
        }
    }
}

/// The device and inode of the file at `path`, to tell a socket file this
/// server made from one another made there since.
#[cfg(unix)]
fn file_id(path: &std::path::Path) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    std::fs::symlink_metadata(path)
        .ok()
        .map(|m| (m.dev(), m.ino()))
}

/// The listener thread: takes each client in and serves it on a thread of
/// its own, so a client that is slow to write holds up no other.
fn listen(
    listener: Listener,
    queue: mpsc::Sender<Pending>,
    shared: Arc<Shared>,
    timeout: Duration,
) {
    let mut failures = 0u32;
    loop {
        let accepted = listener.accept();
        if shared.stop.load(Ordering::SeqCst) {
            return;
        }
        let stream = match accepted {
            Ok(stream) => {
                failures = 0;
                stream
            }
            // e.g. out of file handles for a moment
            Err(_) => {
                failures += 1;
                if failures > 100 {
                    return;
                }
                std::thread::sleep(Duration::from_millis(20));
                continue;
            }
        };
        if shared.clients.fetch_add(1, Ordering::SeqCst) >= MAX_CLIENTS {
            shared.clients.fetch_sub(1, Ordering::SeqCst);
            continue;
        }
        let (queue, client_shared) = (queue.clone(), shared.clone());
        let spawned = std::thread::Builder::new()
            .name("katlendar-ipc-client".into())
            .spawn(move || {
                serve(stream, &queue, &client_shared, timeout);
                client_shared.clients.fetch_sub(1, Ordering::SeqCst);
            });
        if spawned.is_err() {
            shared.clients.fetch_sub(1, Ordering::SeqCst);
        }
    }
}

/// Reads one client's request, queues it for the app and writes back the
/// answer. Malformed and oversized requests are answered here.
fn serve(
    mut stream: LocalSocketStream,
    queue: &mpsc::Sender<Pending>,
    shared: &Shared,
    timeout: Duration,
) {
    // Timeout setters are unused: interprocess 2.4.11 reports Unsupported
    // for named-pipe timeouts on Windows. Nonblocking I/O with a deadline
    // works on both transports.
    if stream.set_nonblocking(true).is_err() {
        return;
    }
    let deadline = Instant::now() + timeout;
    let line = match read_line(&mut stream, deadline) {
        Ok(line) => line,
        Err(Error::MessageTooLarge) => {
            let error = Response::Error {
                message: tr("The request is too large.").into(),
            };
            let _ = write_message(&mut stream, &error, Instant::now() + timeout);
            return;
        }
        // went quiet, or closed before a whole line arrived
        Err(_) => return,
    };
    if line.trim().is_empty() {
        return;
    }
    let request = match serde_json::from_str::<Request>(&line) {
        Ok(request) => request,
        Err(e) => {
            let error = Response::Error {
                message: e.to_string(),
            };
            let _ = write_message(&mut stream, &error, Instant::now() + timeout);
            return;
        }
    };
    let state = Arc::new(AtomicU8::new(QUEUED));
    let (reply, answer) = mpsc::sync_channel(1);
    let queued = queue.send(Pending {
        request,
        state: state.clone(),
        reply,
    });
    if queued.is_ok() {
        shared.wake();
    }
    // The app must take it up a third of the time before the client gives
    // up (both count `timeout` from the connection), so a change it makes
    // has time to be answered and is not mistaken by the client for one
    // that timed out.
    let claim_by = deadline - timeout / 3;
    let response = match answer.recv_timeout(claim_by.saturating_duration_since(Instant::now())) {
        Ok(response) => Some(response),
        // not taken up in time (or the server is gone): it never runs
        Err(_)
            if state
                .compare_exchange(QUEUED, ABANDONED, Ordering::AcqRel, Ordering::Acquire)
                .is_ok() =>
        {
            Some(Response::Error {
                message: tr("Katlendar’s window did not answer in time. Nothing was changed.")
                    .into(),
            })
        }
        // the app took it up: its answer comes, however long that takes
        Err(_) => answer.recv().ok(),
    };
    if let Some(response) = response {
        // the client may have given up meanwhile; nothing else depends on this
        let _ = write_message(&mut stream, &response, Instant::now() + timeout);
    }
}

/// Writes `message` as one JSON line, waiting at most until `deadline`.
fn write_message<S: Write, T: Serialize>(
    stream: &mut S,
    message: &T,
    deadline: Instant,
) -> Result<(), Error> {
    let mut out = serde_json::to_vec(message)?;
    out.push(b'\n');
    let mut written = 0;
    while written < out.len() {
        match stream.write(&out[written..]) {
            Ok(0) => {
                return Err(io::Error::new(io::ErrorKind::WriteZero, "IPC write closed").into())
            }
            Ok(n) => written += n,
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                if Instant::now() >= deadline {
                    return Err(
                        io::Error::new(io::ErrorKind::TimedOut, "IPC write timed out").into(),
                    );
                }
                std::thread::sleep(Duration::from_millis(1));
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e.into()),
        }
    }
    Ok(())
}

/// Reads up to the first newline, waiting at most until `deadline`.
fn read_line<S: Read>(stream: &mut S, deadline: Instant) -> Result<String, Error> {
    let mut input = Vec::new();
    let mut buf = [0u8; 8192];
    let line_end = loop {
        match stream.read(&mut buf) {
            Ok(0) => {
                return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "IPC peer closed").into())
            }
            Ok(n) => {
                input.extend_from_slice(&buf[..n]);
                if let Some(end) = input.iter().position(|&b| b == b'\n') {
                    break end;
                }
                if input.len() > MAX_MESSAGE {
                    return Err(Error::MessageTooLarge);
                }
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                if Instant::now() >= deadline {
                    return Err(
                        io::Error::new(io::ErrorKind::TimedOut, "IPC read timed out").into(),
                    );
                }
                std::thread::sleep(Duration::from_millis(1));
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e.into()),
        }
    };
    if line_end + 1 > MAX_MESSAGE {
        return Err(Error::MessageTooLarge);
    }
    Ok(String::from_utf8_lossy(&input[..=line_end]).into_owned())
}

pub fn request(request: &Request) -> Result<Response, Error> {
    request_with_timeout(request, DEFAULT_TIMEOUT)
}

/// What the copy that runs said when a new one asked it to make way.
#[derive(Debug, PartialEq, Eq)]
pub enum Handover {
    /// it saves and quits; the new copy opens once it is gone
    Granted,
    /// something is being edited there: its window comes to the front
    Refused,
    /// the answer was lost, perhaps because it quit as it gave it
    Unclear,
    /// none listens, or one that does not know the request (an older
    /// version): it stays
    NoAnswer,
}

/// Asks the copy of the app that runs to make way for this one; see
/// [`Request::Handover`].
pub fn handover(token: Option<String>) -> Handover {
    match request(&Request::Handover { token }) {
        Ok(Response::Handover { granted: true }) => Handover::Granted,
        Ok(Response::Handover { granted: false }) => Handover::Refused,
        Err(Error::Io(_) | Error::Json(_)) => Handover::Unclear,
        Ok(_) | Err(_) => Handover::NoAnswer,
    }
}

/// Why an item could not be shown at all; see [`show`].
#[derive(Debug)]
pub enum ShowError {
    /// no Katlendar is open
    NotOpen,
    /// the one that is open is a version that does not know the request
    TooOld,
    /// it answered with an error
    Remote(String),
    Ipc(Error),
}

/// Asks the open window to show an event or a task; see [`Request::Show`].
/// There is no way round a window that is not open: it is not started here.
pub fn show(item: About, token: Option<String>) -> Result<Shown, ShowError> {
    match request(&Request::Show { item, token }) {
        Ok(Response::Show { shown }) => Ok(shown),
        // how serde words a request it has no variant for
        Ok(Response::Error { message }) if message.starts_with("unknown variant `show`") => {
            Err(ShowError::TooOld)
        }
        Ok(Response::Error { message }) => Err(ShowError::Remote(message)),
        Ok(_) => Err(ShowError::Ipc(
            io::Error::new(io::ErrorKind::InvalidData, "another answer than asked for").into(),
        )),
        Err(Error::EndpointUnavailable(_)) => Err(ShowError::NotOpen),
        Err(error) => Err(ShowError::Ipc(error)),
    }
}

pub fn request_with_timeout(request: &Request, timeout: Duration) -> Result<Response, Error> {
    let mut stream = ConnectOptions::new()
        .name(name()?)
        .wait_mode(ConnectWaitMode::Timeout(timeout))
        .connect_sync()
        .map_err(|error| {
            if matches!(
                error.kind(),
                io::ErrorKind::NotFound
                    | io::ErrorKind::ConnectionRefused
                    | io::ErrorKind::WouldBlock
            ) {
                Error::EndpointUnavailable(error)
            } else {
                Error::Io(error)
            }
        })?;
    // Windows named pipes in interprocess 2.4.11 do not support the timeout
    // setters. Nonblocking I/O with one explicit deadline works on both
    // transports and prevents a dead peer from blocking forever.
    stream.set_nonblocking(true)?;
    let deadline = Instant::now() + timeout;
    write_message(&mut stream, request, deadline)?;
    let line = read_line(&mut stream, deadline)?;
    Ok(serde_json::from_str(&line)?)
}

#[cfg(test)]
// the socket tests are Unix only; their helpers go unused elsewhere
#[cfg_attr(not(unix), allow(dead_code, unused_imports))]
pub(crate) mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::sync::{Mutex, MutexGuard};

    static TEST_LOCK: Mutex<()> = Mutex::new(());

    /// A runtime directory of the test's own, so a test never takes over
    /// the socket of a Katlendar that is open. Holds the lock that keeps
    /// tests that set XDG_RUNTIME_DIR apart, and puts the old value back.
    pub(crate) struct Runtime {
        _lock: MutexGuard<'static, ()>,
        pub dir: PathBuf,
        old: Option<std::ffi::OsString>,
    }
    pub(crate) fn runtime(name: &str) -> Runtime {
        let lock = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("katlendar-ipc-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let old = std::env::var_os("XDG_RUNTIME_DIR");
        std::env::set_var("XDG_RUNTIME_DIR", &dir);
        Runtime {
            _lock: lock,
            dir,
            old,
        }
    }
    impl Drop for Runtime {
        fn drop(&mut self) {
            match &self.old {
                Some(old) => std::env::set_var("XDG_RUNTIME_DIR", old),
                None => std::env::remove_var("XDG_RUNTIME_DIR"),
            }
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    fn ask() -> Request {
        Request::Ask {
            query: Query::Collections,
        }
    }
    fn ok() -> Response {
        Response::Error {
            message: "ok".into(),
        }
    }
    fn is_ok(response: &Response) -> bool {
        matches!(response, Response::Error { message } if message == "ok")
    }
    fn connect() -> LocalSocketStream {
        ConnectOptions::new()
            .name(name().unwrap())
            .wait_mode(ConnectWaitMode::Timeout(Duration::from_secs(1)))
            .connect_sync()
            .unwrap()
    }
    /// Polls until a request was handled, as the app does when woken.
    fn answer_one(server: &mut Server, mut handler: impl FnMut(Request) -> Response) -> bool {
        let until = Instant::now() + Duration::from_secs(2);
        while Instant::now() < until {
            if server.poll(&mut handler).unwrap() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        false
    }

    #[test]
    fn request_json_is_tagged() {
        let s = serde_json::to_string(&ask()).unwrap();
        assert!(s.contains("ask") && s.contains("collections"));
    }

    #[cfg(unix)]
    #[test]
    fn round_trip_wakes_the_app_and_answers_through_poll() {
        let _rt = runtime("round-trip");
        let mut server = Server::bind_with_timeout(Duration::from_secs(1)).unwrap();
        let (woke, woken) = mpsc::channel();
        server.set_wake(move || {
            let _ = woke.send(());
        });
        // nothing waits yet
        assert!(!server.poll(|_| unreachable!()).unwrap());
        let client = std::thread::spawn(|| request(&ask()));
        // the listener wakes the app; it does not have to poll on a timer
        woken.recv_timeout(Duration::from_secs(2)).unwrap();
        let mut seen = None;
        assert!(server
            .poll(|r| {
                seen = Some(r);
                ok()
            })
            .unwrap());
        assert!(matches!(seen, Some(Request::Ask { .. })));
        assert!(is_ok(&client.join().unwrap().unwrap()));
        assert!(!server.poll(|_| unreachable!()).unwrap());
    }

    #[cfg(unix)]
    #[test]
    fn delayed_request_after_accept_is_not_dropped() {
        let _rt = runtime("delayed");
        let mut server = Server::bind_with_timeout(Duration::from_millis(500)).unwrap();
        let client = std::thread::spawn(|| {
            let mut stream = connect();
            std::thread::sleep(Duration::from_millis(50));
            stream
                .write_all((serde_json::to_string(&ask()).unwrap() + "\n").as_bytes())
                .unwrap();
            let mut line = String::new();
            BufReader::new(&mut stream).read_line(&mut line).unwrap();
            line
        });
        assert!(answer_one(&mut server, |request| {
            assert!(matches!(request, Request::Ask { .. }));
            ok()
        }));
        assert_eq!(
            client.join().unwrap(),
            "{\"response\":\"error\",\"message\":\"ok\"}\n"
        );
    }

    #[cfg(unix)]
    #[test]
    fn stalled_client_does_not_hold_up_the_next_one() {
        let _rt = runtime("stalled");
        let timeout = Duration::from_millis(300);
        let mut server = Server::bind_with_timeout(timeout).unwrap();
        // connects and never writes
        let mut stalled = connect();
        let client = std::thread::spawn(|| request(&ask()));
        let started = Instant::now();
        assert!(answer_one(&mut server, |_| ok()));
        assert!(is_ok(&client.join().unwrap().unwrap()));
        assert!(
            started.elapsed() < timeout,
            "the second client waited for the stalled one"
        );
        // the stalled one is let go once its time is up, with no answer
        stalled.set_nonblocking(false).unwrap();
        let mut rest = Vec::new();
        let _ = stalled.read_to_end(&mut rest);
        assert!(rest.is_empty());
        assert!(!server.poll(|_| unreachable!()).unwrap());
    }

    #[cfg(unix)]
    #[test]
    fn oversized_request_is_refused_and_the_listener_carries_on() {
        let _rt = runtime("oversized");
        let mut server = Server::bind_with_timeout(Duration::from_secs(1)).unwrap();
        let big = std::thread::spawn(|| {
            let mut stream = connect();
            // no newline: the line never ends within the limit
            let _ = stream.write_all(&vec![b'x'; MAX_MESSAGE + 2]);
            let mut line = String::new();
            let _ = BufReader::new(&mut stream).read_line(&mut line);
            line
        });
        let line = big.join().unwrap();
        if !line.is_empty() {
            let response: Response = serde_json::from_str(&line).unwrap();
            assert!(matches!(response, Response::Error { .. }));
        }
        assert!(!server.poll(|_| unreachable!()).unwrap());
        let client = std::thread::spawn(|| request(&ask()));
        assert!(answer_one(&mut server, |_| ok()));
        assert!(is_ok(&client.join().unwrap().unwrap()));
    }

    #[cfg(unix)]
    #[test]
    fn malformed_request_is_answered_without_the_app() {
        let _rt = runtime("malformed");
        let mut server = Server::bind_with_timeout(Duration::from_secs(1)).unwrap();
        let mut stream = connect();
        stream.write_all(b"{\"request\":\"nope\"}\n").unwrap();
        let mut line = String::new();
        BufReader::new(&mut stream).read_line(&mut line).unwrap();
        assert!(matches!(
            serde_json::from_str::<Response>(&line).unwrap(),
            Response::Error { .. }
        ));
        assert!(!server.poll(|_| unreachable!()).unwrap());
    }

    #[cfg(unix)]
    #[test]
    fn a_request_not_taken_up_in_time_is_refused_and_never_runs() {
        let _rt = runtime("abandoned");
        let mut server = Server::bind_with_timeout(Duration::from_millis(100)).unwrap();
        let client = std::thread::spawn(|| {
            request_with_timeout(
                &Request::Run {
                    command: Command::DeleteEvent { id: 1 },
                    now: chrono::NaiveDate::from_ymd_opt(2026, 1, 1)
                        .unwrap()
                        .and_hms_opt(9, 0, 0)
                        .unwrap(),
                },
                Duration::from_secs(1),
            )
        });
        // the app is busy (or not running) past the timeout
        let response = client.join().unwrap().unwrap();
        assert!(matches!(response, Response::Error { .. }));
        // what was given up is gone from the queue without running
        assert!(!server.poll(|_| unreachable!()).unwrap());
    }

    #[cfg(unix)]
    #[test]
    fn socket_is_private_and_drop_removes_only_its_own() {
        use std::os::unix::fs::PermissionsExt;
        let rt = runtime("private");
        let mode = |p: &std::path::Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        let first = Server::bind().unwrap();
        let endpoint = endpoint_path();
        assert_eq!(mode(&rt.dir), 0o700);
        assert_eq!(mode(&endpoint), 0o600);
        // another server takes the name over; the first one's Drop leaves it
        let mut second = Server::bind().unwrap();
        drop(first);
        assert!(endpoint.exists());
        let client = std::thread::spawn(|| request(&ask()));
        assert!(answer_one(&mut second, |_| ok()));
        assert!(is_ok(&client.join().unwrap().unwrap()));
        drop(second);
        assert!(!endpoint.exists());
        assert!(matches!(
            request(&ask()),
            Err(Error::EndpointUnavailable(_))
        ));
    }

    /// Katlendar opened again asks the copy that runs to make way, and
    /// hears its answer even when that copy quits right after giving it.
    #[cfg(unix)]
    #[test]
    fn a_new_copy_hears_whether_the_open_one_makes_way() {
        let _rt = runtime("handover");
        assert_eq!(handover(None), Handover::NoAnswer);
        let mut server = Server::bind_with_timeout(Duration::from_secs(1)).unwrap();
        for granted in [false, true] {
            let client = std::thread::spawn(|| handover(Some("token".into())));
            assert!(answer_one(&mut server, |request| {
                assert!(
                    matches!(request, Request::Handover { token: Some(ref t) } if t == "token")
                );
                Response::Handover { granted }
            }));
            let want = if granted {
                Handover::Granted
            } else {
                Handover::Refused
            };
            assert_eq!(client.join().unwrap(), want);
        }
        // an older copy, which knows no handover, stays
        let client = std::thread::spawn(|| handover(None));
        assert!(answer_one(&mut server, |_| ok()));
        assert_eq!(client.join().unwrap(), Handover::NoAnswer);
        // one that quits as soon as it said yes still gets its answer out
        let client = std::thread::spawn(|| handover(None));
        assert!(answer_one(&mut server, |_| Response::Handover {
            granted: true
        }));
        drop(server);
        assert_eq!(client.join().unwrap(), Handover::Granted);
    }

    #[test]
    fn a_show_request_reads_plainly() {
        let of = |item| serde_json::to_value(Request::Show { item, token: None }).unwrap();
        assert_eq!(
            of(About::Event(5)),
            serde_json::json!({"request": "show", "item": {"event": 5}})
        );
        assert_eq!(
            of(About::Task(5)),
            serde_json::json!({"request": "show", "item": {"task": 5}})
        );
    }

    #[cfg(unix)]
    #[test]
    fn show_tells_a_closed_an_old_and_an_answering_window_apart() {
        let _rt = runtime("show");
        let ask = || show(About::Event(5), Some("token".into()));
        assert!(matches!(ask(), Err(ShowError::NotOpen)));
        let mut server = Server::bind_with_timeout(Duration::from_secs(1)).unwrap();
        let client = std::thread::spawn(ask);
        assert!(answer_one(&mut server, |request| {
            assert!(
                matches!(request, Request::Show { item: About::Event(5), token: Some(ref t) } if t == "token")
            );
            Response::Show {
                shown: Shown::Asking,
            }
        }));
        assert_eq!(client.join().unwrap().unwrap(), Shown::Asking);
        // a version without the request answers what serde says of it
        #[derive(Debug, Deserialize)]
        #[serde(tag = "request", rename_all = "snake_case")]
        enum Old {
            Handover {},
        }
        let sent = r#"{"request":"show","item":{"event":5}}"#;
        let message = serde_json::from_str::<Old>(sent).unwrap_err().to_string();
        let client = std::thread::spawn(ask);
        assert!(answer_one(&mut server, |_| Response::Error {
            message: message.clone()
        }));
        assert!(matches!(client.join().unwrap(), Err(ShowError::TooOld)));
    }

    /// An MCP server started with a bare environment (no XDG_RUNTIME_DIR)
    /// must still find the socket of a window started in the session.
    #[cfg(unix)]
    #[test]
    fn a_bare_environment_finds_the_session_folder() {
        let set = PathBuf::from("/some/runtime");
        assert_eq!(runtime_dir(Some(set.clone().into())), set);
        let bare = runtime_dir(None);
        assert_eq!(runtime_dir(Some("".into())), bare);
        #[cfg(target_os = "linux")]
        if let Some(run) = user_run_dir() {
            assert_eq!(bare, run);
            assert!(run.starts_with("/run/user"));
            return;
        }
        assert_eq!(bare, std::env::temp_dir().join("katlendar-runtime"));
    }
}
