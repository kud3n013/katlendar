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
    pub title: String,
    /// its labels, each written as a tag
    pub labels: Vec<String>,
    /// it is over there: closed or merged, or the review asked for was sent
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
    /// Whether this is GitHub's list of reviews to give.
    pub fn is_review_list(&self, list: u64) -> bool {
        self.mirrors(list)
            && self.lists.iter().any(|l| {
                l.id == list && l.remote_id.as_deref() == Some(crate::sync::github::REVIEWS)
            })
    }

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
            use crate::strings::tr;
            if self.is_review_list(t.list) {
                tr("This task comes from GitHub and leaves the list when your review is no longer wanted. Tick it off to put it away.")
            } else {
                tr("This task comes from GitHub and would come back while there is something to do for it. Tick it off to put it away.")
            }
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
            self.fetch_mirrored(list, &f.uid);
            let now = Seen::of(f.raw.as_deref());
            let known = |t: &Task| t.list == list && t.uid.as_deref() == Some(f.uid.as_str());
            let id = match self.tasks.iter_mut().find(|t| known(t)) {
                Some(t) => {
                    take_changes(t, &Seen::of(t.raw.as_deref()), &now);
                    (t.href, t.etag, t.raw) = (f.href, f.etag, f.raw);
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

    /// Brings a task here that another of the account's lists has: a pull
    /// request to review that was assigned as well, or the other way round.
    /// It is the same task, so its due date, notes, blocks and timer stay.
    fn fetch_mirrored(&mut self, list: u64, uid: &str) {
        let of = |l: u64| self.lists.iter().find(|x| x.id == l)?.account;
        let account = of(list);
        let is = |t: &&Task| t.uid.as_deref() == Some(uid);
        let there = (self.tasks.iter().filter(is))
            .find(|t| t.list != list && account.is_some() && of(t.list) == account)
            .map(|t| t.id);
        let Some(there) = there else {
            return;
        };
        let here = self.tasks.iter().filter(is).find(|t| t.list == list);
        let keep = match here.map(|t| t.id) {
            // in both, after an undo: the older one stays
            Some(here) => {
                self.join_mirrored(here.min(there), here.max(there));
                here.min(there)
            }
            None => there,
        };
        if let Some(t) = self.task_mut(keep) {
            t.list = list;
        }
    }

    /// Makes two tasks for the same thing one: `keep` stays and takes over
    /// what only `other` had.
    fn join_mirrored(&mut self, keep: u64, other: u64) {
        let Some(j) = self.tasks.iter().position(|t| t.id == other) else {
            return;
        };
        let other = self.tasks.remove(j);
        if let Some(t) = self.task_mut(keep) {
            t.due = t.due.or(other.due);
            t.duration_min = t.duration_min.or(other.duration_min);
            t.earliest = t.earliest.or(other.earliest);
            if t.priority == 0 {
                t.priority = other.priority;
            }
        }
        self.hand_blocks(other.id, keep);
    }

    /// A thing goes by another name now. Should it be here under both, the
    /// older task stays, as the one the person planned.
    fn rename_mirrored(&mut self, list: u64, old: &str, new: &str) {
        let at = |d: &Data, uid: &str| {
            let is = |t: &&Task| t.list == list && t.uid.as_deref() == Some(uid);
            d.tasks.iter().find(is).map(|t| t.id)
        };
        let Some(id) = at(self, old).filter(|_| old != new) else {
            return;
        };
        if let Some(other) = at(self, new) {
            self.join_mirrored(id, other);
        }
        if let Some(t) = self.task_mut(id) {
            t.uid = Some(new.to_string());
        }
    }
}

/// Brings a task what changed on the service between `was` and `now`.
fn take_changes(t: &mut Task, was: &Seen, now: &Seen) {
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
}
