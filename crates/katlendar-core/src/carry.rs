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
    fn id(&self) -> u64;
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
items!(Event, Task, Calendar, TaskList, Frame, Account);

/// Puts what changed from `before` to `after` into each of `steps`. What a
/// step has otherwise than `before`, because it was changed here since,
/// stays; only where both changed the same thing does `after` win.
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
        if prefs.0 != prefs.1 {
            if let Some(p) = merged(&step.prefs, &prefs.0, &prefs.1) {
                step.prefs = p;
            }
        }
        // an id given out since is never given out again
        step.next_id = step.next_id.max(after.next_id);
    }
}

/// The items that are new, changed or gone.
struct Changes<'a, T> {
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
                    merged(x, &json(old), &json(new))
                };
                if let Some(next) = next.filter(&fits) {
                    *x = next;
                }
            }
        }
        if !self.new.is_empty() {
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
