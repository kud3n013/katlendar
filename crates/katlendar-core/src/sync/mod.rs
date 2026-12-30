//! Calendars kept in step with a server.

pub mod caldav;
pub mod clickup;
pub mod engine;
pub mod github;
pub mod google;
pub mod graph;
pub mod nextcloud;
pub mod oauth;
pub mod proton;
pub mod proton_keys;
pub mod proton_srp;
pub mod sign_ins;
pub mod todoist;
pub mod vault;

pub use engine::{
    account_error, open_account, Connect, Job, Report, SyncEngine, Taken, TokenCache,
};
pub use sign_ins::SignIns;

use crate::ics::{FeedEvent, FeedTask};
use crate::model::{Event, RemoteKey, Task};
use crate::strings::tr;
use chrono::NaiveDateTime;

/// Words for a server that gave no answer. The technical reason is on a line
/// of its own: see [`plain`].
pub fn unreachable(why: &str) -> String {
    let plain = tr("Could not reach the server. Is this computer online?");
    format!("{plain}\n{why}")
}

/// An error without its technical part: the first line of it. The rest is
/// for a tooltip.
pub fn plain(error: &str) -> &str {
    error.lines().next().unwrap_or(error)
}

/// Why a sync did not go through.
#[derive(Clone, Debug, PartialEq)]
pub enum SyncError {
    /// the server refused the user name or password
    Auth,
    /// the event changed on the server since it was read
    Conflict,
    /// the server no longer knows the sync state; everything is read again
    TokenExpired,
    RateLimited,
    /// what was asked for is not on the server
    Gone,
    Network(String),
    Other(String),
}

impl SyncError {
    /// Words for the person.
    pub fn text(&self) -> String {
        match self {
            SyncError::Auth => tr("The server refused the user name or password.").into(),
            SyncError::Conflict => {
                tr("The event was changed on the server in the meantime.").into()
            }
            SyncError::TokenExpired => tr("The server asked to read everything again.").into(),
            SyncError::Gone => tr("Nothing was found at this address.").into(),
            SyncError::RateLimited => {
                tr("The server is busy; it will be tried again later.").into()
            }
            SyncError::Network(e) => unreachable(e),
            SyncError::Other(e) => e.clone(),
        }
    }
}

/// A calendar as the server lists it.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct RemoteCalendar {
    /// its address or id on the server
    pub id: String,
    pub name: String,
    pub color: Option<[u8; 3]>,
    /// changes whenever anything in the calendar does
    pub ctag: Option<String>,
    pub read_only: bool,
    /// it can hold events
    pub events: bool,
    /// it can hold tasks
    pub tasks: bool,
    /// the sync token of its labels, where the service has them
    pub labels_state: Option<String>,
}

/// What a pull brought back.
#[derive(Clone, Debug, Default)]
pub struct Delta {
    /// new and changed events
    pub upserts: Vec<FeedEvent>,
    /// new and changed tasks
    pub tasks: Vec<FeedTask>,
    /// addresses that changed: their events not among `upserts` are gone
    pub changed: Vec<String>,
    pub deletes: Vec<RemoteKey>,
    /// `upserts` is everything the calendar holds inside `window`, or at all
    /// when `window` is unset
    pub full: bool,
    /// `upserts` only covers events that overlap this range. Events entirely
    /// outside it are left as they are: the pull never looked there.
    pub window: Option<(NaiveDateTime, NaiveDateTime)>,
    /// to hand back on the next pull
    pub state: Option<String>,
    pub ctag: Option<String>,
    /// the calendar's own name, when the server tells it
    pub name: Option<String>,
    /// The tasks stand for things the service is only read for: what the
    /// person set on them stays (`model::Seen`), and only `deletes`, by
    /// uid, takes any away.
    pub mirror: bool,
    /// what could not be read, although the rest of this is good
    pub trouble: Option<SyncError>,
    /// tasks that go by another uid now, as (old, new)
    pub renamed: Vec<(String, String)>,
    /// its event labels, where the service has them and could tell them
    pub labels: Option<LabelDelta>,
}

/// A calendar's event labels as a pull found them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LabelDelta {
    /// every label the calendar has
    pub labels: Vec<crate::model::EventLabel>,
    /// events whose label changed, by `model::label_key`: the label's id,
    /// or None for none
    pub events: Vec<(String, Option<String>)>,
    /// `events` is every event that carries one
    pub full: bool,
    /// to hand back on the next pull
    pub state: Option<String>,
}

/// One way of reaching calendars on a server. All calls block; they run on
/// a background thread.
pub trait Provider: Send {
    fn list_calendars(&mut self) -> Result<Vec<RemoteCalendar>, SyncError>;
    /// What changed since `state`, or everything without one. Repeating
    /// events are written out around `now`.
    fn pull(
        &mut self,
        cal: &RemoteCalendar,
        state: Option<&str>,
        now: NaiveDateTime,
    ) -> Result<Delta, SyncError>;
    /// The same for the tasks of a list. Not every service has them.
    fn pull_tasks(
        &mut self,
        _cal: &RemoteCalendar,
        _state: Option<&str>,
        _now: NaiveDateTime,
    ) -> Result<Delta, SyncError> {
        Err(SyncError::Other(
            tr("Tasks are not synced with this kind of account.").into(),
        ))
    }
    /// Where the account's calendars were found, to skip the search next time.
    fn home(&self) -> Option<String> {
        None
    }
    /// Forgets where the calendars were found, so they are looked for again.
    fn forget_home(&mut self) {}
    /// Writes an event in the service's own way. None where events travel
    /// as iCalendar text, through `get` and `put`.
    fn save_native(&mut self, _cal: &RemoteCalendar, _e: &Event) -> Option<PushResult> {
        None
    }
    /// The same for a task. None where tasks travel as iCalendar text.
    fn save_task_native(&mut self, _cal: &RemoteCalendar, _t: &Task) -> Option<PushResult> {
        None
    }
    /// An event as the server holds it, with its version.
    fn get(&mut self, _href: &str) -> Result<(String, Option<String>), SyncError> {
        Err(SyncError::Other(tr("This calendar is read-only.").into()))
    }
    /// Writes an event, unless `guard` says the server moved on. Returns
    /// the new version when the server tells it.
    fn put(
        &mut self,
        _cal: &RemoteCalendar,
        _href: &str,
        _ics: &str,
        _guard: &Guard,
    ) -> Result<Option<String>, SyncError> {
        Err(SyncError::Other(tr("This calendar is read-only.").into()))
    }
    /// Removes an event, unless it changed since `etag`.
    fn delete(
        &mut self,
        _cal: &RemoteCalendar,
        _href: &str,
        _etag: Option<&str>,
    ) -> Result<(), SyncError> {
        Err(SyncError::Other(tr("This calendar is read-only.").into()))
    }
}

/// A calendar feed behind a link. It can only be read, and always whole.
pub struct IcsFeed {
    pub url: String,
}

impl Provider for IcsFeed {
    fn list_calendars(&mut self) -> Result<Vec<RemoteCalendar>, SyncError> {
        Ok(vec![RemoteCalendar {
            id: self.url.clone(),
            name: crate::ics::default_name(&self.url),
            read_only: true,
            events: true,
            ..Default::default()
        }])
    }
    fn pull(
        &mut self,
        _cal: &RemoteCalendar,
        _state: Option<&str>,
        now: NaiveDateTime,
    ) -> Result<Delta, SyncError> {
        let feed = crate::ics::fetch(&self.url, now).map_err(SyncError::Other)?;
        Ok(Delta {
            upserts: feed.events,
            full: true,
            name: feed.name,
            window: Some(crate::ics::sync_window(now)),
            ..Default::default()
        })
    }
}

/// What must hold on the server for a write to go through.
#[derive(Clone, Debug, PartialEq)]
pub enum Guard {
    /// nothing is at the address yet
    New,
    /// the event is still at this version
    Match(String),
    /// the server gives no versions; the write goes through
    Any,
}

/// A change made here that the server has not seen.
#[derive(Clone, Debug)]
pub enum PushJob {
    /// a new or changed event
    Save(Event),
    /// a new or changed task
    SaveTask(Task),
    /// an event deleted here
    Delete { href: String, etag: Option<String> },
}

/// How one change fared.
#[derive(Clone, Debug)]
pub enum PushResult {
    /// `sent` is the event as it was written
    Saved {
        sent: Event,
        uid: String,
        href: String,
        etag: Option<String>,
    },
    /// the server's copy changed or went in the meantime; it wins
    Conflict {
        event: u64,
    },
    TaskSaved {
        sent: Task,
        uid: String,
        href: String,
        etag: Option<String>,
    },
    TaskConflict {
        task: u64,
    },
    /// this change can't be made there at all: the task here goes back to
    /// what the server says
    TaskRefused {
        task: u64,
        why: String,
    },
    Deleted {
        href: String,
    },
    /// the event changed on the server before it could be deleted; it stays
    DeleteConflict {
        href: String,
    },
    /// not written; it is tried again on the next sync
    Failed {
        error: SyncError,
    },
}

/// A name for a new event that no other event has.
pub fn new_uid() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    // only letters, digits and dashes: it is also the event's address, and
    // servers hand addresses back with other signs rewritten
    format!(
        "{:x}-{:x}-{:x}-katlendar",
        nanos,
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    )
}

fn save(p: &mut dyn Provider, cal: &RemoteCalendar, e: &Event, stamp: NaiveDateTime) -> PushResult {
    use crate::ics::{read_event, write_event, EventFields};
    let fill = |f: &mut EventFields| {
        f.summary = e.title.clone();
        f.start = e.start;
        f.end = e.end;
        f.all_day = e.all_day;
        f.description = e.notes.clone();
        f.location = crate::model::place_text(&e.place).trim().to_string();
        f.geo = e.place.as_ref().and_then(|p| p.shared_geo());
    };
    let done = |res: Result<Option<String>, SyncError>, uid: String, href: String| match res {
        Ok(etag) => PushResult::Saved {
            sent: e.clone(),
            uid,
            href,
            etag,
        },
        Err(SyncError::Conflict | SyncError::Gone) => PushResult::Conflict { event: e.id },
        Err(error) => PushResult::Failed { error },
    };
    match &e.href {
        // a change: only the parts that can be edited here are rewritten
        Some(href) => {
            let (raw, server_etag) = match p.get(href) {
                Ok(x) => x,
                Err(SyncError::Gone) => return PushResult::Conflict { event: e.id },
                Err(error) => return PushResult::Failed { error },
            };
            let Some((uid, mut f)) = read_event(&raw) else {
                return PushResult::Failed {
                    error: SyncError::Other(
                        tr("The event on the server could not be read.").into(),
                    ),
                };
            };
            if f.rrule.is_some() {
                return PushResult::Failed {
                    error: SyncError::Other(
                        tr("Repeating events can’t be changed here yet.").into(),
                    ),
                };
            }
            fill(&mut f);
            let guard = match e.etag.clone().or(server_etag) {
                Some(t) => Guard::Match(t),
                None => Guard::Any,
            };
            let text = write_event(Some(&raw), &uid, &f, stamp);
            done(p.put(cal, href, &text, &guard), uid, href.clone())
        }
        None => {
            let uid = new_uid();
            let mut f = EventFields::default();
            fill(&mut f);
            let href = format!("{}/{}.ics", cal.id.trim_end_matches('/'), uid);
            let text = write_event(None, &uid, &f, stamp);
            done(p.put(cal, &href, &text, &Guard::New), uid, href)
        }
    }
}

fn save_task(
    p: &mut dyn Provider,
    cal: &RemoteCalendar,
    t: &Task,
    stamp: NaiveDateTime,
) -> PushResult {
    use crate::ics::{write_todo, TaskFields};
    let (location, geo) = (
        crate::model::place_text(&t.place).trim().to_string(),
        t.place.as_ref().and_then(|p| p.shared_geo()),
    );
    let f = TaskFields {
        title: t.title.clone(),
        notes: t.notes.clone(),
        location,
        geo,
        due: t.due,
        priority: t.priority,
        done: t.done,
    };
    let done = |res: Result<Option<String>, SyncError>, uid: String, href: String| match res {
        Ok(etag) => PushResult::TaskSaved {
            sent: t.clone(),
            uid,
            href,
            etag,
        },
        Err(SyncError::Conflict | SyncError::Gone) => PushResult::TaskConflict { task: t.id },
        Err(error) => PushResult::Failed { error },
    };
    match &t.href {
        Some(href) => {
            let (raw, server_etag) = match p.get(href) {
                Ok(x) => x,
                Err(SyncError::Gone) => return PushResult::TaskConflict { task: t.id },
                Err(error) => return PushResult::Failed { error },
            };
            let uid = t
                .uid
                .clone()
                .or_else(|| {
                    crate::ics::parse_todos(&raw)
                        .into_iter()
                        .next()
                        .map(|x| x.uid)
                })
                .unwrap_or_default();
            let guard = match t.etag.clone().or(server_etag) {
                Some(e) => Guard::Match(e),
                None => Guard::Any,
            };
            done(
                p.put(cal, href, &write_todo(Some(&raw), &uid, &f, stamp), &guard),
                uid,
                href.clone(),
            )
        }
        None => {
            let uid = new_uid();
            let href = format!("{}/{}.ics", cal.id.trim_end_matches('/'), uid);
            done(
                p.put(cal, &href, &write_todo(None, &uid, &f, stamp), &Guard::New),
                uid,
                href,
            )
        }
    }
}

/// Sends the changes made here to the server, one by one. `stamp` is the
/// time now, in UTC.
pub fn push(
    p: &mut dyn Provider,
    cal: &RemoteCalendar,
    jobs: &[PushJob],
    stamp: NaiveDateTime,
) -> Vec<PushResult> {
    jobs.iter()
        .map(|job| match job {
            PushJob::Save(e) => match p.save_native(cal, e) {
                Some(r) => r,
                None => save(p, cal, e, stamp),
            },
            PushJob::SaveTask(t) => match p.save_task_native(cal, t) {
                Some(r) => r,
                None => save_task(p, cal, t, stamp),
            },
            PushJob::Delete { href, etag } => match p.delete(cal, href, etag.as_deref()) {
                // already gone is as good as deleted
                Ok(()) | Err(SyncError::Gone) => PushResult::Deleted { href: href.clone() },
                Err(SyncError::Conflict) => PushResult::DeleteConflict { href: href.clone() },
                Err(error) => PushResult::Failed { error },
            },
        })
        .collect()
}

/// For the tests' stand-in servers: reads one HTTP request and returns its
/// head and body, the body read as far as `Content-Length` says.
#[cfg(test)]
pub fn read_request(s: &mut impl std::io::Read) -> (String, String) {
    let mut all = vec![];
    let mut buf = [0u8; 8192];
    loop {
        let n = s.read(&mut buf).unwrap_or(0);
        all.extend_from_slice(&buf[..n]);
        let text = String::from_utf8_lossy(&all).to_string();
        let Some((head, body)) = text.split_once("\r\n\r\n") else {
            if n == 0 {
                return (text, String::new());
            }
            continue;
        };
        let len: usize = head
            .lines()
            .find_map(|l| {
                l.to_lowercase()
                    .strip_prefix("content-length:")
                    .map(|v| v.trim().parse().unwrap_or(0))
            })
            .unwrap_or(0);
        if body.len() >= len || n == 0 {
            return (head.to_string(), body.to_string());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_uids_differ() {
        assert_ne!(new_uid(), new_uid());
    }
}
