//! Noting what changed here, so it can be sent to the server.
//!
//! A [`Shadow`] is a copy of the synced events and tasks as they were after
//! the last sync or save; whatever differs from it later was changed here.
//! The window keeps one for its lifetime; a second process makes one when
//! it loads the data, so its changes reach the server too.

use crate::model::*;
use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug, Default)]
pub struct Shadow {
    events: HashMap<u64, Event>,
    tasks: HashMap<u64, Task>,
}

fn writable_calendars(data: &Data) -> HashSet<u64> {
    data.calendars
        .iter()
        .filter(|c| c.is_synced_writable())
        .map(|c| c.id)
        .collect()
}

fn writable_lists(data: &Data) -> HashSet<u64> {
    data.lists
        .iter()
        .filter(|l| l.is_synced_writable())
        .map(|l| l.id)
        .collect()
}

impl Shadow {
    /// The synced events and tasks as they are now.
    pub fn of(data: &Data) -> Self {
        let writable = writable_calendars(data);
        let lists = writable_lists(data);
        Shadow {
            events: data
                .events
                .iter()
                .filter(|e| writable.contains(&e.calendar))
                .map(|e| (e.id, e.clone()))
                .collect(),
            tasks: data
                .tasks
                .iter()
                .filter(|t| lists.contains(&t.list))
                .map(|t| (t.id, t.clone()))
                .collect(),
        }
    }

    /// After an undo, before `note`: what came back and was still waiting to
    /// be deleted on its server is not deleted, and is no new one there
    /// either. Not in the calendars and lists that are `busy` with a sync,
    /// where the deletion may be on its way; `note` then makes it a new one.
    /// True when something is waiting to be sent.
    pub fn take_back(&mut self, data: &mut Data, busy: &HashSet<u64>) -> bool {
        let waiting: HashMap<(u64, String), Option<String>> = data
            .outbox
            .iter()
            .filter(|d| !busy.contains(&d.calendar))
            .map(|d| ((d.calendar, d.href.clone()), d.etag.clone()))
            .collect();
        let mut back = HashSet::new();
        // where it was moved to meanwhile, if the server has it there
        let mut moved = vec![];
        for e in &mut data.events {
            let Some(key) = e.href.clone().map(|h| (e.calendar, h)) else {
                continue;
            };
            let Some(etag) = waiting.get(&key) else {
                continue;
            };
            e.etag = etag.clone();
            back.insert(key);
            let old = self.events.insert(e.id, e.clone());
            moved.extend(old.filter(|o| o.calendar != e.calendar).and_then(|o| {
                Some(PendingDelete {
                    calendar: o.calendar,
                    href: o.href?,
                    etag: o.etag,
                })
            }));
        }
        for t in &mut data.tasks {
            let Some(key) = t.href.clone().map(|h| (t.list, h)) else {
                continue;
            };
            let Some(etag) = waiting.get(&key) else {
                continue;
            };
            t.etag = etag.clone();
            back.insert(key);
            let old = self.tasks.insert(t.id, t.clone());
            moved.extend(old.filter(|o| o.list != t.list).and_then(|o| {
                Some(PendingDelete {
                    calendar: o.list,
                    href: o.href?,
                    etag: o.etag,
                })
            }));
        }
        data.outbox
            .retain(|d| !back.contains(&(d.calendar, d.href.clone())));
        let more = !moved.is_empty();
        data.outbox.extend(moved);
        more
    }

    /// Finds what was changed here in calendars and lists that sync both
    /// ways, and marks it to be sent: changed and new items are flagged,
    /// deleted ones go into the outbox. Then remembers the data as it is
    /// now. Runs on every save; true when something is waiting to be sent.
    pub fn note(&mut self, data: &mut Data) -> bool {
        let writable = writable_calendars(data);
        let mut touched = self.note_tasks(data);
        if writable.is_empty() && self.events.is_empty() {
            *self = Shadow::of(data);
            return touched;
        }
        let mut here = HashSet::new();
        for e in &mut data.events {
            here.insert(e.id);
            let old = self.events.get(&e.id);
            if let Some(o) = old.filter(|o| o.calendar != e.calendar) {
                // moved to another calendar: gone from the old one, new in this
                if let Some(href) = &o.href {
                    data.outbox.push(PendingDelete {
                        calendar: o.calendar,
                        href: href.clone(),
                        etag: o.etag.clone(),
                    });
                    touched = true;
                }
                e.detach();
            } else if old.is_none()
                && (e.remote || e.href.is_some())
                && writable.contains(&e.calendar)
            {
                // a copy of a synced event, or one brought back by undo
                e.detach();
            }
            if !writable.contains(&e.calendar) {
                continue;
            }
            let same = old.is_some_and(|o| o.calendar == e.calendar && o.same_content(e));
            if !same && !e.dirty {
                e.dirty = true;
            }
            touched |= !same;
        }
        for (id, o) in &self.events {
            if here.contains(id) {
                continue;
            }
            if let Some(href) = o
                .href
                .clone()
                .filter(|h| !data.outbox.iter().any(|d| &d.href == h))
            {
                // a calendar that went away takes its events without a word to the server
                if writable.contains(&o.calendar) {
                    data.outbox.push(PendingDelete {
                        calendar: o.calendar,
                        href,
                        etag: o.etag.clone(),
                    });
                    touched = true;
                }
            }
        }
        *self = Shadow::of(data);
        touched
    }

    /// The same as `note`, for tasks in lists that sync both ways. Leaves
    /// the shadow as it was.
    fn note_tasks(&self, data: &mut Data) -> bool {
        let lists = writable_lists(data);
        if lists.is_empty() && self.tasks.is_empty() {
            return false;
        }
        // only a vault keeps the day a task is not to be planned before
        let vaults: HashSet<u64> = lists
            .iter()
            .copied()
            .filter(|l| data.is_vault_list(*l))
            .collect();
        let mut touched = false;
        let mut here = HashSet::new();
        for t in &mut data.tasks {
            here.insert(t.id);
            let old = self.tasks.get(&t.id);
            if let Some(o) = old.filter(|o| o.list != t.list) {
                // moved to another list: gone from the old one, new in this.
                // A list that was removed here keeps its tasks on the server.
                if let Some(href) = o.href.as_ref().filter(|_| lists.contains(&o.list)) {
                    data.outbox.push(PendingDelete {
                        calendar: o.list,
                        href: href.clone(),
                        etag: o.etag.clone(),
                    });
                    touched = true;
                }
                t.detach();
            } else if old.is_none() && t.href.is_some() && lists.contains(&t.list) {
                // a copy of a synced task, or one brought back by undo
                t.detach();
            }
            if !lists.contains(&t.list) {
                continue;
            }
            let same = old.is_some_and(|o| {
                o.list == t.list
                    && o.same_content(t)
                    && (o.earliest == t.earliest || !vaults.contains(&t.list))
            });
            if !same {
                t.dirty = true;
                touched = true;
            }
        }
        for (id, o) in &self.tasks {
            if here.contains(id) || !lists.contains(&o.list) {
                continue;
            }
            if let Some(href) = o
                .href
                .clone()
                .filter(|h| !data.outbox.iter().any(|d| &d.href == h))
            {
                data.outbox.push(PendingDelete {
                    calendar: o.list,
                    href,
                    etag: o.etag.clone(),
                });
                touched = true;
            }
        }
        touched
    }
}
