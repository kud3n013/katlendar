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
    io::{self, BufRead, BufReader, Write},
    path::PathBuf,
    time::Duration,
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
        })
    }
    pub fn poll<F>(&self, mut handler: F) -> Result<bool, Error>
    where
        F: FnMut(Request) -> Response,
    {
        let mut stream = match self.listener.accept() {
            Ok(s) => s,
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => return Ok(false),
            Err(e) => return Err(e.into()),
        };
        stream.set_recv_timeout(Some(self.timeout))?;
        stream.set_send_timeout(Some(self.timeout))?;
        let mut line = String::new();
        // Once a client has been accepted, failures belong to that client,
        // not to the listener. In particular, a stalled or disconnected CLI
        // must not permanently disable IPC in the GUI.
        if BufReader::new(&mut stream).read_line(&mut line).is_err() {
            return Ok(true);
        }
        if line.len() > MAX_MESSAGE {
            return Ok(true);
        }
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
            let _ = stream.write_all(&out);
        }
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
    stream.set_recv_timeout(Some(timeout))?;
    stream.set_send_timeout(Some(timeout))?;
    let mut out = serde_json::to_vec(request)?;
    out.push(b'\n');
    stream.write_all(&out)?;
    let mut line = String::new();
    BufReader::new(&mut stream).read_line(&mut line)?;
    if line.len() > MAX_MESSAGE {
        return Err(Error::MessageTooLarge);
    }
    Ok(serde_json::from_str(&line)?)
}

#[cfg(test)]
mod tests {
    use super::*;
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
    fn unix_round_trip() {
        let server = Server::bind_with_timeout(Duration::from_secs(1)).unwrap();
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
