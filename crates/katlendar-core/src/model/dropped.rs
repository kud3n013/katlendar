//! The blocks of a task that a sync dropped, alone or with its whole list.
//! The task may have been deleted on its server, or only moved to another
//! list, which another pull tells of. So its blocks wait until the account's
//! lists are read, and then follow the task or are let go of.

use super::*;
use chrono::NaiveDateTime;
use serde::{Deserialize, Serialize};

/// A task its server no longer has in its list, with blocks here that wait
/// to hear what became of it.
#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
pub struct DroppedTask {
    /// what its blocks still hold as `task_id`
    pub id: u64,
    pub account: u64,
    pub list: u64,
    /// none for a task that was never sent
    pub uid: Option<String>,
    /// the account's other lists were asked to be read whole, to find it
    #[serde(default)]
    pub asked: bool,
}

impl Data {
    /// Gives the blocks of one task to another.
    fn hand_blocks(&mut self, from: u64, to: u64) {
        for e in self.events.iter_mut().filter(|e| e.task_id == Some(from)) {
            e.task_id = Some(to);
        }
        self.sync_blocks(to);
    }

    /// Removes a synced task list that its server no longer has. Its tasks
    /// go with it, but their blocks wait to hear what became of them.
    pub fn drop_synced_list(&mut self, account: u64, list: u64) {
        let (gone, stay) = std::mem::take(&mut self.tasks)
            .into_iter()
            .partition(|t| t.list == list);
        self.tasks = stay;
        self.remove_synced_list(list);
        self.note_dropped(account, gone);
        self.follow_moved(account);
    }

    /// Notes the tasks that went from the account's lists, where they have
    /// blocks.
    pub(super) fn note_dropped(&mut self, account: u64, gone: Vec<Task>) {
        for t in gone {
            if !self.task_is_scheduled(t.id) {
                continue;
            }
            // edited here while it was deleted there: the edit was kept as
            // a copy in the Inbox, which is the task from now on
            let copy = self
                .tasks
                .iter()
                .find(|c| c.list == 0 && c.href.is_none() && c.id > t.id && c.same_content(&t))
                .map(|c| c.id);
            if let Some(copy) = copy {
                self.hand_blocks(t.id, copy);
            } else {
                self.dropped.push(DroppedTask {
                    id: t.id,
                    account,
                    list: t.list,
                    uid: t.uid,
                    asked: false,
                });
            }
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
    /// that has begun stays, as an ordinary event, for the record.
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
            self.let_go_of_blocks(d.id, now);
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
