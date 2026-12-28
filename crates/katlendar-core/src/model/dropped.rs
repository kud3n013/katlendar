//! The blocks of a task that a sync dropped, alone or with its whole list,
//! and what the focus timer keeps of it. The task may have been deleted on
//! its server, or only moved to another list, which another pull tells of.
//! So they wait until the account's lists are read, and then follow the task
//! or are let go of.
//!
//! What was not sent yet is never dropped with a list or calendar: it is
//! kept as one's own, and a kept task has the blocks unless the task turns
//! up elsewhere.

use super::*;
use chrono::NaiveDateTime;
use serde::{Deserialize, Serialize};

/// A task its server no longer has in its list, with blocks or time worked
/// here that wait to hear what became of it. One kept in the Inbox for its unsent edit is
/// still here under `id`; its blocks stay with it if nothing is heard.
#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
pub struct DroppedTask {
    /// what its blocks still hold as `task_id`
    pub id: u64,
    pub account: u64,
    pub list: u64,
    /// its name on the server
    pub uid: Option<String>,
    /// what it was called, for a timer that runs meanwhile
    #[serde(default)]
    pub title: String,
    /// the account's other lists were asked to be read whole, to find it
    #[serde(default)]
    pub asked: bool,
}

impl Data {
    /// The dropped task `id` that is still looked for.
    pub fn looked_for(&self, id: u64) -> Option<&DroppedTask> {
        self.dropped.iter().find(|d| d.id == id)
    }

    /// Whether anything here would be lost with the task: a block, or what
    /// the focus timer keeps.
    fn has_to_hand_over(&self, id: u64) -> bool {
        self.task_is_scheduled(id) || self.focus.holds(id)
    }

    /// Gives the blocks of one task to another.
    pub(super) fn hand_blocks(&mut self, from: u64, to: u64) {
        for e in self.events.iter_mut().filter(|e| e.task_id == Some(from)) {
            e.task_id = Some(to);
        }
        // and the time worked on it, with a timer that runs
        self.focus.hand(from, to);
        self.sync_blocks(to);
    }

    /// Removes a synced task list that its server no longer has. Its tasks
    /// go with it, but their blocks wait to hear what became of them. A task
    /// that was changed or made here and not sent yet stays, in the Inbox;
    /// returns how many did.
    pub fn drop_synced_list(&mut self, account: u64, list: u64) -> usize {
        let mut kept = 0;
        let mut gone = vec![];
        for mut t in std::mem::take(&mut self.tasks) {
            if t.list == list && (t.dirty || t.href.is_none()) {
                kept += 1;
                if t.uid.is_some() && self.has_to_hand_over(t.id) {
                    self.await_moved(account, t.id, &t);
                }
                t.detach();
                t.list = 0;
            }
            if t.list == list {
                gone.push(t);
            } else {
                self.tasks.push(t);
            }
        }
        self.remove_synced_list(list);
        self.note_dropped(account, gone);
        self.follow_moved(account);
        kept
    }

    /// Removes a synced calendar that its server no longer has, with its
    /// events. One that was changed or made here and not sent yet stays, in
    /// a calendar of one's own; returns how many did.
    pub fn drop_synced_calendar(&mut self, cal: u64) -> usize {
        let (kept, stay): (Vec<Event>, Vec<Event>) = std::mem::take(&mut self.events)
            .into_iter()
            .partition(|e| e.calendar == cal && (e.dirty || !e.remote && e.href.is_none()));
        self.events = stay;
        self.remove_calendar(cal);
        let own = self.first_own_calendar();
        let count = kept.len();
        for mut e in kept {
            e.detach();
            e.calendar = own;
            self.events.push(e);
        }
        count
    }

    /// Waits to hear what became of `gone`, whose blocks `id` has now.
    fn await_moved(&mut self, account: u64, id: u64, gone: &Task) {
        self.dropped.push(DroppedTask {
            id,
            account,
            list: gone.list,
            uid: gone.uid.clone(),
            title: gone.title.clone(),
            asked: false,
        });
    }

    /// Notes the tasks that went from the account's lists, where they have
    /// something to hand over.
    pub(super) fn note_dropped(&mut self, account: u64, gone: Vec<Task>) {
        for t in gone {
            if !self.has_to_hand_over(t.id) {
                continue;
            }
            // edited here while it was deleted there: the edit was kept as
            // a copy in the Inbox, which has the blocks unless the task was
            // only moved
            let copy = self
                .tasks
                .iter()
                .find(|c| c.list == 0 && c.href.is_none() && c.id > t.id && c.same_content(&t))
                .map(|c| c.id);
            if let Some(copy) = copy {
                self.hand_blocks(t.id, copy);
            }
            self.await_moved(account, copy.unwrap_or(t.id), &t);
        }
    }

    /// A dropped task that is in one of the account's lists after all was
    /// moved there: its blocks follow it.
    pub(super) fn follow_moved(&mut self, account: u64) {
        let lists: Vec<u64> = self
            .lists
            .iter()
            .filter(|l| l.account == Some(account))
            .map(|l| l.id)
            .collect();
        for d in std::mem::take(&mut self.dropped) {
            let now_at = self
                .tasks
                .iter()
                .find(|t| {
                    d.account == account
                        && lists.contains(&t.list)
                        && d.uid.is_some()
                        && t.uid == d.uid
                })
                .map(|t| t.id);
            match now_at {
                Some(id) => self.hand_blocks(d.id, id),
                None => self.dropped.push(d),
            }
        }
    }

    /// Lets go of the blocks of the account's dropped tasks that turned up
    /// in none of its lists. Called once all of them are read, or when it
    /// has none left. A block still ahead is removed, on its server too; one
    /// that has begun stays, as an ordinary event, for the record. A timer
    /// ends when it is next looked at, and the time worked goes as with any
    /// task that is gone, with the next start.
    pub fn settle_dropped(&mut self, account: u64, now: NaiveDateTime) {
        let clickup = self.account(account).is_some_and(|a| a.clickup);
        let (mine, rest) = std::mem::take(&mut self.dropped)
            .into_iter()
            .partition(|d| d.account == account);
        self.dropped = rest;
        let mine: Vec<DroppedTask> = mine;
        for mut d in mine {
            // ClickUp tells a list only of what changed lately, and whether
            // a move counts as a change is not known: the other lists are
            // read whole once before the task is taken for deleted
            if clickup && !d.asked {
                let mut asked = false;
                for l in &mut self.lists {
                    if l.account == Some(account) && l.id != d.list {
                        l.sync_state = None;
                        asked = true;
                    }
                }
                if asked {
                    d.asked = true;
                    self.dropped.push(d);
                    continue;
                }
            }
            // one kept in the Inbox has them for good
            if self.task(d.id).is_none() {
                self.let_go_of_blocks(d.id, now);
            }
        }
    }

    fn let_go_of_blocks(&mut self, task: u64, now: NaiveDateTime) {
        let ahead: Vec<Event> = self
            .events
            .iter()
            .filter(|e| e.task_id == Some(task) && e.start > now && self.locked(e).is_none())
            .cloned()
            .collect();
        for e in &ahead {
            if let Some(href) = &e.href {
                self.forget_on_server(e.calendar, href.clone(), e.etag.clone());
            }
        }
        self.events.retain(|e| !ahead.iter().any(|a| a.id == e.id));
        for e in self.events.iter_mut().filter(|e| e.task_id == Some(task)) {
            e.task_id = None;
        }
    }
}
