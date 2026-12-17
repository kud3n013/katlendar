//! Access to Katlendar for agent processes.
//!
//! The running window is the source of truth when it is available. If no GUI
//! endpoint can be reached, requests fall back to a directly opened [`Store`].
use crate::{
    api::{Answer, Command, EventRequest, Outcome, Query, Refusal, TaskRequest},
    ipc::{self, Request, Response},
    store::{OpenError, Store, StoreError},
};
use chrono::NaiveDateTime;
use std::time::Duration;

/// Errors returned by the agent access client.
#[derive(Debug)]
pub enum Error {
    /// The GUI returned a domain-level refusal. It is never converted into a
    /// fallback store operation.
    Refused(Refusal),
    /// The direct store could not be opened.
    Open(OpenError),
    /// A direct store operation could not be saved.
    Storage(crate::model::StorageError),
    /// The GUI endpoint was reached, but the request could not be completed.
    Ipc(ipc::Error),
    /// The GUI answered with an incompatible response kind.
    Protocol(&'static str),
    /// The GUI sent an explicit error response.
    Remote(String),
}

impl From<OpenError> for Error {
    fn from(value: OpenError) -> Self {
        Self::Open(value)
    }
}

impl From<ipc::Error> for Error {
    fn from(value: ipc::Error) -> Self {
        Self::Ipc(value)
    }
}

/// Whether an IPC failure happened while looking up an absent GUI endpoint.
///
/// Only connect-time absence is safe to fall back from. A timeout, broken pipe,
/// or other I/O error can mean that the GUI owns the lock but is busy or was
/// interrupted after accepting the request; writing the files then could lose
/// its in-memory changes.
fn can_fallback(error: &ipc::Error) -> bool {
    matches!(error, ipc::Error::EndpointUnavailable(_))
}

/// A reusable GUI-first client for CLI and MCP-style callers.
#[derive(Clone, Copy, Debug)]
pub struct Client {
    timeout: Duration,
}

/// Backwards-friendly name for callers that prefer the role over the transport.
pub type Agent = Client;
/// The error type returned by [`Client`].
pub type AgentError = Error;

impl Default for Client {
    fn default() -> Self {
        Self::new()
    }
}

impl Client {
    pub fn new() -> Self {
        Self {
            timeout: ipc::DEFAULT_TIMEOUT,
        }
    }

    pub fn with_timeout(timeout: Duration) -> Self {
        Self { timeout }
    }

    /// Ask the GUI first, falling back to a read-only direct store.
    pub fn ask(&self, query: Query) -> Result<Answer, Error> {
        match ipc::request_with_timeout(
            &Request::Ask {
                query: query.clone(),
            },
            self.timeout,
        ) {
            Ok(Response::Ask { answer }) => Ok(answer),
            Ok(Response::Error { message }) => Err(Error::Remote(message)),
            Ok(Response::Run { .. } | Response::Preview { .. } | Response::Handover { .. }) => {
                Err(Error::Protocol("non-ask response to ask"))
            }
            Err(error) if can_fallback(&error) => {
                let store = Store::open()?;
                Ok(store.ask(query))
            }
            Err(error) => Err(Error::Ipc(error)),
        }
    }

    /// Create a task without exposing internal sync fields.
    pub fn create_task(&self, request: TaskRequest, now: NaiveDateTime) -> Result<Outcome, Error> {
        self.run(Command::CreateTask { request }, now)
    }

    /// Create an event without exposing internal sync fields.
    pub fn create_event(
        &self,
        request: EventRequest,
        now: NaiveDateTime,
    ) -> Result<Outcome, Error> {
        self.run(Command::CreateEvent { request }, now)
    }

    /// Run the command in the GUI first, falling back to a directly opened
    /// store only when the GUI endpoint is unavailable.
    pub fn run(&self, command: Command, now: NaiveDateTime) -> Result<Outcome, Error> {
        match ipc::request_with_timeout(
            &Request::Run {
                command: command.clone(),
                now,
            },
            self.timeout,
        ) {
            Ok(Response::Run { result }) => result.map_err(Error::Refused),
            Ok(Response::Error { message }) => Err(Error::Remote(message)),
            Ok(Response::Ask { .. } | Response::Preview { .. } | Response::Handover { .. }) => {
                Err(Error::Protocol("non-run response to run"))
            }
            Err(error) if can_fallback(&error) => {
                let mut store = Store::open()?;
                store.run(command, now).map_err(|error| match error {
                    StoreError::Refused(refusal) => Error::Refused(refusal),
                    StoreError::Storage(storage) => Error::Storage(storage),
                })
            }
            Err(error) => Err(Error::Ipc(error)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io;

    #[test]
    fn only_unavailable_endpoint_errors_fall_back() {
        for kind in [io::ErrorKind::NotFound, io::ErrorKind::ConnectionRefused] {
            assert!(can_fallback(&ipc::Error::EndpointUnavailable(
                io::Error::from(kind),
            )));
        }
        for kind in [
            io::ErrorKind::TimedOut,
            io::ErrorKind::WouldBlock,
            io::ErrorKind::BrokenPipe,
        ] {
            assert!(!can_fallback(&ipc::Error::Io(io::Error::from(kind))));
        }
        assert!(!can_fallback(&ipc::Error::Json(
            serde_json::from_str::<Response>("not json").unwrap_err(),
        )));
    }

    #[cfg(unix)]
    #[test]
    fn gui_response_is_used_without_opening_store() {
        // a socket of its own, never that of a Katlendar that is open
        let _runtime = crate::ipc::tests::runtime("agent-gui-response");
        let mut server = ipc::Server::bind_with_timeout(Duration::from_secs(1)).unwrap();
        let client = Client::with_timeout(Duration::from_secs(1));
        let thread = std::thread::spawn(move || client.ask(Query::Collections));
        let mut handled = false;
        for _ in 0..100 {
            if server
                .poll(|request| {
                    handled = true;
                    assert!(matches!(request, Request::Ask { .. }));
                    Response::Ask {
                        answer: Answer::Collections {
                            calendars: vec![],
                            lists: vec![],
                        },
                    }
                })
                .unwrap()
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(handled);
        assert!(matches!(
            thread.join().unwrap(),
            Ok(Answer::Collections { .. })
        ));
    }
}
