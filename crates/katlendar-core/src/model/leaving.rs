//! What goes when the person signs out of an account or unsubscribes from a
//! calendar, for the question asked before it.

use super::*;
use crate::strings::{tr, trf, trn};
use std::collections::HashSet;

/// How many of each go from here.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Leaving {
    /// an account's things, rather than one subscribed calendar
    pub account: bool,
    /// that account is a folder of notes
    pub vault: bool,
    pub calendars: usize,
    /// events in those calendars
    pub events: usize,
    pub lists: usize,
    pub tasks: usize,
    /// the service only names its tasks, so what was set on them is just here
    pub planned_here: bool,
    /// blocks in other calendars, planned for those tasks
    pub blocks: usize,
    pub frames: usize,
    /// changes made here that the server was not told of yet
    pub unsent: usize,
}

impl Leaving {
    /// What goes, and what stays where it came from.
    pub fn text(&self) -> String {
        let events = trn(self.events, "1 event", "{} events", &[&self.events]);
        let mut said = vec![];
        if !self.account {
            if self.events > 0 {
                said.push(trf("This removes its {} from Katlendar.", &[&events]));
            }
            said.push(tr("The calendar itself stays where it is.").into());
        } else {
            let with = |what: String, n: usize, held: String| {
                if n > 0 {
                    trf("{} with {}", &[&what, &held])
                } else {
                    what
                }
            };
            let mut parts = vec![];
            if self.calendars > 0 {
                let n = self.calendars;
                let what = trn(n, "1 calendar", "{} calendars", &[&n]);
                parts.push(with(what, self.events, events));
            }
            if self.lists > 0 {
                let (n, t) = (self.lists, self.tasks);
                let what = trn(n, "1 task list", "{} task lists", &[&n]);
                parts.push(with(what, t, trn(t, "1 task", "{} tasks", &[&t])));
            }
            if let Some(all) = both(parts) {
                said.push(if self.vault {
                    trf(
                        "This removes {} from Katlendar. Your notes stay as they are.",
                        &[&all],
                    )
                } else {
                    trf(
                        "This removes {} from Katlendar. They stay in your account.",
                        &[&all],
                    )
                });
            }
        }
        let mut parts = vec![];
        if self.blocks > 0 {
            let n = self.blocks;
            parts.push(trn(
                n,
                "1 block planned for its tasks",
                "{} blocks planned for its tasks",
                &[&n],
            ));
        }
        if self.frames > 0 {
            let n = self.frames;
            parts.push(trn(n, "1 frame", "{} frames", &[&n]));
        }
        if let Some(all) = both(parts) {
            said.push(trf("It also deletes {}.", &[&all]));
        }
        if self.planned_here {
            said.push(tr("Due dates and notes you gave these tasks go too.").into());
        }
        if self.vault {
            said.push(tr("You can’t undo this, but you can connect the folder again.").into());
        } else if self.account {
            said.push(tr("You can’t undo this, but you can sign in again.").into());
        }
        said.join(" ")
    }

    /// What is lost for good because the server never heard of it.
    pub fn warning(&self) -> Option<String> {
        let n = self.unsent;
        (n > 0).then(|| {
            if self.vault {
                return trn(
                    n,
                    "1 change was not written to your notes yet and will be lost.",
                    "{} changes were not written to your notes yet and will be lost.",
                    &[&n],
                );
            }
            trn(
                n,
                "1 change was not sent yet and will be lost.",
                "{} changes were not sent yet and will be lost.",
                &[&n],
            )
        })
    }
}

/// One thing, or two with "and" between.
fn both(parts: Vec<String>) -> Option<String> {
    match &parts[..] {
        [] => None,
        [a] => Some(a.clone()),
        [a, b, ..] => Some(trf("{} and {}", &[a, b])),
    }
}

impl Data {
    /// What signing out of this account would take away.
    pub fn leaves_with_account(&self, id: u64) -> Leaving {
        let going = self.leaves(|d| d.remove_account(id));
        Leaving {
            account: true,
            vault: self.account(id).is_some_and(|a| a.vault.is_some()),
            planned_here: going.tasks > 0 && self.account(id).is_some_and(|a| a.github),
            ..going
        }
    }

    /// What unsubscribing from this calendar would take away.
    pub fn leaves_with_calendar(&self, id: u64) -> Leaving {
        self.leaves(|d| d.remove_calendar(id))
    }

    /// Tries it on a copy, so the numbers are those of the removal itself.
    fn leaves(&self, remove: impl FnOnce(&mut Data)) -> Leaving {
        let mut after = self.clone();
        remove(&mut after);
        let cals: HashSet<u64> = after.calendars.iter().map(|c| c.id).collect();
        let events: HashSet<u64> = after.events.iter().map(|e| e.id).collect();
        let tasks: HashSet<u64> = after.tasks.iter().map(|t| t.id).collect();
        let (blocks, own): (Vec<&Event>, Vec<&Event>) = self
            .events
            .iter()
            .filter(|e| !events.contains(&e.id))
            .partition(|e| cals.contains(&e.calendar));
        let gone: Vec<&Task> = self
            .tasks
            .iter()
            .filter(|t| !tasks.contains(&t.id))
            .collect();
        Leaving {
            account: false,
            vault: false,
            calendars: self.calendars.len() - after.calendars.len(),
            events: own.len(),
            lists: self.lists.len() - after.lists.len(),
            tasks: gone.len(),
            planned_here: false,
            blocks: blocks.len(),
            frames: self.frames.len() - after.frames.len(),
            unsent: own.iter().filter(|e| e.dirty).count()
                + gone.iter().filter(|t| t.dirty).count()
                + (self.outbox.len() - after.outbox.len()),
        }
    }
}
