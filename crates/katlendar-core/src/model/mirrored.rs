//! Tasks that stand for something kept elsewhere, such as an issue on
//! GitHub. The service is only read: it says what the thing is called,
//! which labels it has and whether it is over. The rest of the task is the
//! person's.
//!
//! What the service said last is kept in `Task.raw`, as a [`Seen`]. A sync
//! takes over only what changed there since, so what was set here (a due
//! date, a length, a tag, a tick, a better title) outlives every sync.

use super::*;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// A thing as its service showed it last.
#[derive(Clone, Serialize, Deserialize, Default, Debug, PartialEq)]
#[serde(default)]
pub struct Seen {
    /// the day it is due there: the date of its milestone
    #[serde(skip_serializing_if = "Option::is_none")]
    pub due: Option<chrono::NaiveDate>,
    /// the person set, changed or removed the task's due date, so it no
    /// longer follows `due`
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub own_due: bool,
    pub title: String,
    /// its labels, each written as a tag
    pub labels: Vec<String>,
    /// it is over there: closed or merged
    pub closed: bool,
    /// the link to it, as the task's notes were given it
    pub link: String,
}

impl Seen {
    fn of(raw: Option<&str>) -> Seen {
        raw.and_then(|r| serde_json::from_str(r).ok())
            .unwrap_or_default()
    }
}

impl Data {
    /// Whether this list only mirrors a service.
    fn mirrors(&self, list: u64) -> bool {
        self.lists
            .iter()
            .find(|l| l.id == list)
            .and_then(|l| l.account)
            .and_then(|a| self.account(a))
            .is_some_and(|a| a.github)
    }

    /// Whether a task stands for something on a service, so it stays in its
    /// list: taken to another, the next sync would bring it a second time.
    pub fn is_mirrored(&self, t: &Task) -> bool {
        t.href.is_some() && self.mirrors(t.list)
    }

    /// Why a task can't be deleted here, if it can't: while the thing it
    /// stands for is open, the next sync would bring it back, without its
    /// due date and blocks.
    pub fn undeletable(&self, t: &Task) -> Option<&'static str> {
        (self.is_mirrored(t) && !Seen::of(t.raw.as_deref()).closed).then(|| {
            crate::strings::tr("This task comes from GitHub and leaves the list when it is no longer assigned to you. Tick it off to put it away.")
        })
    }

    /// The list's tasks whose thing was not over when it was last seen, as
    /// (uid, address). The service is asked what became of those it no
    /// longer lists. It is read off the tasks and kept nowhere else, so an
    /// undo, an old backup or a crash can't put it out of step with them.
    pub fn mirrored_open(&self, list: u64) -> Vec<(String, String)> {
        self.tasks
            .iter()
            .filter(|t| t.list == list && !Seen::of(t.raw.as_deref()).closed)
            .filter_map(|t| Some((t.uid.clone()?, t.href.clone()?)))
            .collect()
    }

    /// Takes in what a mirrored service told of one of its lists. Returns
    /// the tasks that went.
    pub(super) fn apply_mirrored(&mut self, list: u64, d: crate::sync::Delta) -> Vec<Task> {
        for (old, new) in &d.renamed {
            self.rename_mirrored(list, old, new);
        }
        let named: HashSet<&str> = d.tasks.iter().map(|t| t.uid.as_str()).collect();
        let goes = |t: &Task| {
            t.list == list
                && t.uid.as_ref().is_some_and(|u| {
                    !named.contains(u.as_str())
                        && d.deletes.contains(&RemoteKey::Uid(u.clone(), None))
                })
        };
        let (gone, stay) = std::mem::take(&mut self.tasks).into_iter().partition(goes);
        self.tasks = stay;
        for f in d.tasks {
            let now = Seen::of(f.raw.as_deref());
            let known = |t: &Task| t.list == list && t.uid.as_deref() == Some(f.uid.as_str());
            let id = match self.tasks.iter_mut().find(|t| known(t)) {
                Some(t) => {
                    let seen = take_changes(t, &Seen::of(t.raw.as_deref()), &now);
                    (t.href, t.etag, t.raw) = (f.href, f.etag, seen);
                    t.id
                }
                None => {
                    let id = self.new_id();
                    self.tasks.push(Task {
                        id,
                        list,
                        title: now.title,
                        notes: now.link,
                        tags: now.labels,
                        due: now.due,
                        done: now.closed,
                        uid: Some(f.uid),
                        href: f.href,
                        etag: f.etag,
                        raw: f.raw,
                        ..Default::default()
                    });
                    id
                }
            };
            self.sync_blocks(id);
        }
        gone
    }

    /// A thing goes by another name now. Should it be here under both, the
    /// older task stays, as the one the person planned.
    fn rename_mirrored(&mut self, list: u64, old: &str, new: &str) {
        let at = |d: &Data, uid: &str| {
            d.tasks
                .iter()
                .position(|t| t.list == list && t.uid.as_deref() == Some(uid))
        };
        let Some(i) = at(self, old).filter(|_| old != new) else {
            return;
        };
        let id = self.tasks[i].id;
        if let Some(j) = at(self, new) {
            let other = self.tasks.remove(j);
            if let Some(t) = self.task_mut(id) {
                if t.due.is_none() {
                    (t.due, t.due_by) = (other.due, other.due_by);
                }
                t.duration_min = t.duration_min.or(other.duration_min);
                t.earliest = t.earliest.or(other.earliest);
                if t.priority == 0 {
                    t.priority = other.priority;
                }
            }
            self.hand_blocks(other.id, id);
        }
        if let Some(t) = self.task_mut(id) {
            t.uid = Some(new.to_string());
        }
    }
}

/// Brings a task what changed on the service between `was` and `now`, and
/// gives what is to be kept of it in `Task.raw`.
fn take_changes(t: &mut Task, was: &Seen, now: &Seen) -> Option<String> {
    // A due date is not taken over like a title, where the service's change
    // wins: once it is the person's it stays theirs, also when it is the
    // same day as the milestone's. With no date on either side there is
    // nothing to keep, and a later milestone's is taken.
    //
    // A date that only scheduling gave is no date of the person's and makes
    // way. Scheduling gives one only where there is none, so if there was a
    // milestone's before, the person had removed that.
    let by = t.due_by();
    let scheduling = by == Some(DueBy::Scheduling);
    let changed = match by {
        Some(DueBy::Person) => true,
        Some(DueBy::Scheduling) => was.due.is_some(),
        None => t.due != was.due,
    };
    let own_due =
        (was.own_due || changed) && (now.due.is_some() || (t.due.is_some() && !scheduling));
    if !own_due && (now.due.is_some() || !scheduling) {
        if scheduling {
            // also when it is the same day: from now on it is the service's
            t.due_by = None;
        }
        t.due_from_service(now.due);
    }
    if was.title != now.title {
        t.title = now.title.clone();
    }
    if was.labels != now.labels {
        t.tags
            .retain(|x| now.labels.contains(x) || !was.labels.contains(x));
        for l in &now.labels {
            if !was.labels.contains(l) && !t.tags.contains(l) {
                t.tags.push(l.clone());
            }
        }
    }
    if was.closed != now.closed {
        t.done = now.closed;
        t.archived &= now.closed;
    }
    if was.link != now.link && !was.link.is_empty() {
        t.notes = t.notes.replace(&was.link, &now.link);
    }
    let now = now.clone();
    serde_json::to_string(&Seen { own_due, ..now }).ok()
}
