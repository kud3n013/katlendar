//! Changes that are not undo steps, carried into the steps kept.
//!
//! An undo step is a copy of all the data from before the step. What
//! changes outside a step (what a sync brought, a setting, an account that
//! was connected) is put into those copies as well, so that undoing an
//! older step takes back that step and nothing else. Without this, undo
//! would drop an event a sync brought in, and [`crate::edits::Shadow`]
//! would take that for a deletion to send to the server.

use crate::model::*;
use serde::{de::DeserializeOwned, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

/// Something kept under an id.
trait Item: Clone + PartialEq + Serialize + DeserializeOwned {
    /// fields that only make sense together: when one of them changed, all
    /// are taken over
    const TOGETHER: &'static [&'static str] = &[];
    fn id(&self) -> u64;
    /// The calendar or list it is in.
    fn home(&self) -> u64 {
        0
    }
    /// What the server knows it by.
    fn remote(&self) -> Option<(u64, &str, Option<&str>)> {
        None
    }
}

macro_rules! items {
    ($($t:ty),*) => {$(
        impl Item for $t {
            fn id(&self) -> u64 {
                self.id
            }
        }
    )*};
}
items!(Calendar, TaskList, Account);

impl Item for Frame {
    fn id(&self) -> u64 {
        self.id
    }
    fn home(&self) -> u64 {
        self.calendar
    }
}

impl Item for Event {
    // a new end beside an old start could be hours away from it
    const TOGETHER: &'static [&'static str] = &["start", "end", "all_day"];
    fn id(&self) -> u64 {
        self.id
    }
    fn home(&self) -> u64 {
        self.calendar
    }
    fn remote(&self) -> Option<(u64, &str, Option<&str>)> {
        let href = self.href.as_deref()?;
        Some((self.calendar, href, self.recurrence_id.as_deref()))
    }
}

impl Item for Task {
    fn id(&self) -> u64 {
        self.id
    }
    fn home(&self) -> u64 {
        self.list
    }
    fn remote(&self) -> Option<(u64, &str, Option<&str>)> {
        Some((self.list, self.href.as_deref()?, None))
    }
}

/// Puts what changed from `before` to `after` into each of `steps`. What a
/// step has otherwise than `before`, because it was changed here since,
/// stays; only where both changed the same thing does `after` win. So what
/// a server sent stands: undo then sends nothing that writes over it.
pub fn carry(before: &Data, after: &Data, steps: &mut [Data]) {
    if steps.is_empty() {
        return;
    }
    let accounts = Changes::between(&before.accounts, &after.accounts);
    let calendars = Changes::between(&before.calendars, &after.calendars);
    let lists = Changes::between(&before.lists, &after.lists);
    let frames = Changes::between(&before.frames, &after.frames);
    let events = Changes::between(&before.events, &after.events);
    let tasks = Changes::between(&before.tasks, &after.tasks);
    let prefs = (
        serde_json::to_value(&before.prefs).unwrap_or_default(),
        serde_json::to_value(&after.prefs).unwrap_or_default(),
    );
    for step in steps {
        accounts.apply(&mut step.accounts, |_| true);
        calendars.apply(&mut step.calendars, |_| true);
        lists.apply(&mut step.lists, |_| true);
        // nothing goes into a calendar or list the step doesn't have
        let has: HashSet<u64> = step.calendars.iter().map(|c| c.id).collect();
        frames.apply(&mut step.frames, |f| has.contains(&f.calendar));
        events.apply(&mut step.events, |e| has.contains(&e.calendar));
        let has: HashSet<u64> = step.lists.iter().map(|l| l.id).collect();
        tasks.apply(&mut step.tasks, |t| t.list == 0 || has.contains(&t.list));
        // what a step still has in a calendar or list that is gone is where
        // it is now, or gone as well, with the blocks of such a task
        rehome(&mut step.frames, &after.frames, &calendars.gone);
        rehome(&mut step.events, &after.events, &calendars.gone);
        let lost = rehome(&mut step.tasks, &after.tasks, &lists.gone);
        if !lost.is_empty() {
            let kept: HashSet<u64> = after.events.iter().map(|e| e.id).collect();
            step.events
                .retain(|e| e.task_id.is_none_or(|t| !lost.contains(&t)) || kept.contains(&e.id));
        }
        if prefs.0 != prefs.1 {
            if let Some(p) = merged(&step.prefs, &prefs.0, &prefs.1) {
                step.prefs = p;
            }
        }
        // an id given out since is never given out again
        step.next_id = step.next_id.max(after.next_id);
    }
}

/// Deals with what is in a home that is `gone`; gives the ids of what went.
fn rehome<T: Item>(step: &mut Vec<T>, after: &[T], gone: &HashSet<u64>) -> HashSet<u64> {
    let mut lost = HashSet::new();
    if gone.is_empty() {
        return lost;
    }
    step.retain_mut(|x| {
        if !gone.contains(&x.home()) {
            return true;
        }
        match after.iter().find(|a| a.id() == x.id()) {
            Some(now) => *x = now.clone(),
            None => {
                lost.insert(x.id());
                return false;
            }
        }
        true
    });
    lost
}

/// The items that are new, changed or gone.
struct Changes<'a, T> {
    after: &'a [T],
    new: Vec<&'a T>,
    changed: HashMap<u64, (&'a T, &'a T)>,
    gone: HashSet<u64>,
}

impl<'a, T: Item> Changes<'a, T> {
    fn between(before: &'a [T], after: &'a [T]) -> Self {
        let mut old: HashMap<u64, &T> = before.iter().map(|x| (x.id(), x)).collect();
        let (mut new, mut changed) = (vec![], HashMap::new());
        for x in after {
            match old.remove(&x.id()) {
                None => new.push(x),
                Some(o) if o != x => {
                    changed.insert(x.id(), (o, x));
                }
                Some(_) => {}
            }
        }
        Changes {
            after,
            new,
            changed,
            gone: old.into_keys().collect(),
        }
    }

    fn apply(&self, step: &mut Vec<T>, fits: impl Fn(&T) -> bool) {
        if !self.gone.is_empty() {
            step.retain(|x| !self.gone.contains(&x.id()));
        }
        if !self.changed.is_empty() {
            for x in step.iter_mut() {
                let Some((old, new)) = self.changed.get(&x.id()) else {
                    continue;
                };
                let next = if x == *old {
                    Some((*new).clone())
                } else {
                    let json = |x: &T| serde_json::to_value(x).unwrap_or_default();
                    let (old, new) = (json(old), json(new));
                    let mut mine = json(x);
                    merge(&mut mine, &old, &new);
                    if T::TOGETHER.iter().any(|k| old.get(k) != new.get(k)) {
                        for k in T::TOGETHER {
                            mine[*k] = new[*k].clone();
                        }
                    }
                    serde_json::from_value(mine).ok()
                };
                if let Some(next) = next.filter(&fits) {
                    *x = next;
                }
            }
        }
        if !self.new.is_empty() {
            // deleted here in this step, and back from the server under a
            // new id: the server's takes its place, or it would be there twice
            let here: HashSet<u64> = self.after.iter().map(Item::id).collect();
            let back: HashSet<_> = self.new.iter().filter_map(|x| x.remote()).collect();
            step.retain(|x| {
                here.contains(&x.id()) || x.remote().is_none_or(|r| !back.contains(&r))
            });
            let have: HashSet<u64> = step.iter().map(Item::id).collect();
            step.extend(
                self.new
                    .iter()
                    .filter(|x| !have.contains(&x.id()) && fits(x))
                    .map(|x| (*x).clone()),
            );
        }
    }
}

/// `mine` with what changed from `old` to `new`, field by field.
fn merged<T: Serialize + DeserializeOwned>(mine: &T, old: &Value, new: &Value) -> Option<T> {
    let mut v = serde_json::to_value(mine).ok()?;
    merge(&mut v, old, new);
    serde_json::from_value(v).ok()
}

fn merge(mine: &mut Value, old: &Value, new: &Value) {
    if old == new {
        return;
    }
    let (Value::Object(m), Value::Object(o), Value::Object(n)) = (&mut *mine, old, new) else {
        *mine = new.clone();
        return;
    };
    for (k, now) in n {
        let was = o.get(k);
        if was == Some(now) {
            continue;
        }
        match (m.get_mut(k), was) {
            (Some(x), Some(was)) => merge(x, was, now),
            _ => {
                m.insert(k.clone(), now.clone());
            }
        }
    }
    for k in o.keys().filter(|k| !n.contains_key(*k)) {
        m.remove(k);
    }
}
