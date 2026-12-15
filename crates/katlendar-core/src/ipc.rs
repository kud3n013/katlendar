//! Local GUI/CLI IPC using newline-delimited JSON over a per-user local socket.
use crate::api::{Answer, Command, Outcome, Query, Refusal};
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
    time::{Duration, Instant},
};

pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(3);
const MAX_MESSAGE: usize = 1024 * 1024;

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
    Error {
        message: String,
    },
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
        return std::env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| std::env::temp_dir().join("katlendar-runtime"))
            .join("katlendar.sock");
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
fn name() -> Result<Name<'static>, Error> {
    endpoint_path()
        .to_fs_name::<GenericFilePath>()
        .map_err(|_| Error::InvalidEndpoint)
        .map(Name::into_owned)
}

pub struct Server {
    listener: Listener,
    endpoint: PathBuf,
    timeout: Duration,
    pending: Option<LocalSocketStream>,
    pending_since: Option<Instant>,
    input: Vec<u8>,
}
impl Server {
    pub fn bind() -> Result<Self, Error> {
        Self::bind_with_timeout(DEFAULT_TIMEOUT)
    }
    pub fn bind_with_timeout(timeout: Duration) -> Result<Self, Error> {
        let endpoint = endpoint_path();
        #[cfg(unix)]
        if let Some(parent) = endpoint.parent() {
            std::fs::create_dir_all(parent)?;
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700))?;
        }
        let mut opts = ListenerOptions::new()
            .name(name()?)
            // Accept must be nonblocking so the UI can poll this listener once
            // per frame. Accepted streams are made nonblocking below as well;
            // a client may connect before its first write reaches the socket.
            .nonblocking(ListenerNonblockingMode::Both)
            .reclaim_name(true)
            .try_overwrite(true)
            .max_spin_time(timeout);
        #[cfg(unix)]
        {
            use interprocess::os::unix::local_socket::ListenerOptionsExt;
            opts = opts.mode(0o600);
        }
        Ok(Self {
            listener: opts.create_sync()?,
            endpoint,
            timeout,
            pending: None,
            pending_since: None,
            input: Vec::new(),
        })
    }
    pub fn poll<F>(&mut self, mut handler: F) -> Result<bool, Error>
    where
        F: FnMut(Request) -> Response,
    {
        if self.pending.is_none() {
            let stream = match self.listener.accept() {
                Ok(s) => s,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => return Ok(false),
                Err(e) => return Err(e.into()),
            };
            // Both listener and stream are nonblocking. Timeout setters are
            // intentionally unused: interprocess 2.4.11 reports Unsupported
            // for named-pipe timeouts on Windows.
            stream.set_nonblocking(true)?;
            self.pending = Some(stream);
            self.pending_since = Some(Instant::now());
            self.input.clear();
        }

        let expired = self
            .pending_since
            .is_some_and(|since| since.elapsed() >= self.timeout);
        if expired {
            self.pending = None;
            self.pending_since = None;
            self.input.clear();
            return Ok(true);
        }

        let mut buf = [0u8; 8192];
        let read = match self
            .pending
            .as_mut()
            .expect("pending stream")
            .read(&mut buf)
        {
            Ok(0) => {
                self.pending = None;
                self.pending_since = None;
                self.input.clear();
                return Ok(true);
            }
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => return Ok(false),
            Err(_) => {
                self.pending = None;
                self.pending_since = None;
                self.input.clear();
                return Ok(true);
            }
        };
        self.input.extend_from_slice(&buf[..read]);
        if self.input.len() > MAX_MESSAGE {
            self.pending = None;
            self.pending_since = None;
            self.input.clear();
            return Ok(true);
        }
        let Some(end) = self.input.iter().position(|&b| b == b'\n') else {
            return Ok(false);
        };
        let line = String::from_utf8_lossy(&self.input[..=end]);
        if !line.trim().is_empty() {
            let response = match serde_json::from_str::<Request>(&line) {
                Ok(r) => handler(r),
                Err(e) => Response::Error {
                    message: e.to_string(),
                },
            };
            let mut out = serde_json::to_vec(&response)?;
            out.push(b'\n');
            // The peer may have timed out after sending its request. Do not
            // tear down the shared listener just because this write failed.
            let _ = self
                .pending
                .as_mut()
                .expect("pending stream")
                .write_all(&out);
        }
        self.pending = None;
        self.pending_since = None;
        self.input.clear();
        Ok(true)
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        #[cfg(unix)]
        {
            let _ = std::fs::remove_file(&self.endpoint);
        }
    }
}

pub fn request(request: &Request) -> Result<Response, Error> {
    request_with_timeout(request, DEFAULT_TIMEOUT)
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
    let mut out = serde_json::to_vec(request)?;
    out.push(b'\n');
    let deadline = Instant::now() + timeout;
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
            Err(e) => return Err(e.into()),
        }
    }
    let mut input = Vec::new();
    let mut buf = [0u8; 8192];
    let line_end = loop {
        match stream.read(&mut buf) {
            Ok(0) => {
                return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "IPC peer closed").into())
            }
            Ok(n) => {
                input.extend_from_slice(&buf[..n]);
                if input.len() > MAX_MESSAGE {
                    return Err(Error::MessageTooLarge);
                }
                if let Some(end) = input.iter().position(|&b| b == b'\n') {
                    break end;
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
            Err(e) => return Err(e.into()),
        }
    };
    let line = String::from_utf8_lossy(&input[..=line_end]);
    if line.len() > MAX_MESSAGE {
        return Err(Error::MessageTooLarge);
    }
    Ok(serde_json::from_str(&line)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::sync::Mutex;

    static TEST_LOCK: Mutex<()> = Mutex::new(());
    #[test]
    fn request_json_is_tagged() {
        let s = serde_json::to_string(&Request::Ask {
            query: Query::Collections,
        })
        .unwrap();
        assert!(s.contains("ask") && s.contains("collections"));
    }
    #[cfg(unix)]
    #[test]
    fn delayed_request_after_accept_is_not_dropped() {
        let _lock = TEST_LOCK.lock().unwrap();
        let mut server = Server::bind_with_timeout(Duration::from_millis(300)).unwrap();
        let client = std::thread::spawn(|| {
            let mut stream = ConnectOptions::new()
                .name(name().unwrap())
                .wait_mode(ConnectWaitMode::Timeout(Duration::from_millis(300)))
                .connect_sync()
                .unwrap();
            std::thread::sleep(Duration::from_millis(50));
            stream
                .write_all(
                    &(serde_json::to_string(&Request::Ask {
                        query: Query::Collections,
                    })
                    .unwrap()
                        + "\n")
                        .into_bytes(),
                )
                .unwrap();
            let mut line = String::new();
            BufReader::new(&mut stream).read_line(&mut line).unwrap();
            line
        });
        let mut handled = false;
        for _ in 0..100 {
            server
                .poll(|request| {
                    handled = true;
                    assert!(matches!(request, Request::Ask { .. }));
                    Response::Error {
                        message: "ok".into(),
                    }
                })
                .unwrap();
            if handled {
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(handled);
        assert_eq!(
            client.join().unwrap(),
            r#"{"response":"error","message":"ok"}
"#
        );
    }

    #[cfg(unix)]
    #[test]
    fn stalled_client_expires_and_listener_accepts_next_client() {
        let _lock = TEST_LOCK.lock().unwrap();
        let timeout = Duration::from_millis(20);
        let mut server = Server::bind_with_timeout(timeout).unwrap();
        let stalled = ConnectOptions::new()
            .name(name().unwrap())
            .wait_mode(ConnectWaitMode::Timeout(timeout))
            .connect_sync()
            .unwrap();

        assert!(!server.poll(|_| unreachable!()).unwrap());
        std::thread::sleep(timeout + Duration::from_millis(5));
        assert!(server.poll(|_| unreachable!()).unwrap());
        drop(stalled);

        let client = std::thread::spawn(|| {
            request(&Request::Ask {
                query: Query::Collections,
            })
        });
        let mut handled = false;
        for _ in 0..100 {
            if server
                .poll(|request| {
                    handled = true;
                    assert!(matches!(request, Request::Ask { .. }));
                    Response::Error {
                        message: "ok".into(),
                    }
                })
                .unwrap()
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(handled);
        assert!(
            matches!(client.join().unwrap().unwrap(), Response::Error { message } if message == "ok")
        );
    }

    #[cfg(unix)]
    #[test]
    fn unix_round_trip() {
        let _lock = TEST_LOCK.lock().unwrap();
        let mut server = Server::bind_with_timeout(Duration::from_secs(1)).unwrap();
        let t = std::thread::spawn(|| {
            request(&Request::Ask {
                query: Query::Collections,
            })
        });
        let mut handled = false;
        for _ in 0..100 {
            if server
                .poll(|r| {
                    handled = true;
                    assert!(matches!(r, Request::Ask { .. }));
                    Response::Error {
                        message: "ok".into(),
                    }
                })
                .unwrap()
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(handled);
        assert!(
            matches!(t.join().unwrap().unwrap(), Response::Error { message } if message == "ok")
        );
    }
}
