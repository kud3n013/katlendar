//! Who gave a task its due date, and what becomes of that date when the
//! task is unscheduled.

use super::*;
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

/// Who gave a task the due date it has. A date from a service, or from
/// before this was kept, is nobody's: then it is not known.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DueBy {
    /// the app, because the task was put on the calendar
    Scheduling,
    /// a person, or an agent for them
    Person,
}

/// What became of the due date of a task that lost its last session.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DueLeft {
    pub task: u64,
    /// the due date
    pub day: NaiveDate,
    /// It went with the session, as scheduling had set it. When false it is
    /// still there: it is not known who set it, and it is the session's day,
    /// so whether it should go is a question for the person.
    pub removed: bool,
}

impl Task {
    /// Who gave it its due date, when that is known.
    pub fn due_by(&self) -> Option<DueBy> {
        self.due_by
            .filter(|(day, _)| self.due == Some(*day))
            .map(|(_, by)| by)
    }
    fn give_due(&mut self, due: Option<NaiveDate>, by: Option<DueBy>) {
        self.due = due;
        self.due_by = due.zip(by);
    }
    /// A person sets its due date, or says that the one it has is right.
    pub fn choose_due(&mut self, due: Option<NaiveDate>) {
        self.give_due(due, Some(DueBy::Person));
    }
    /// The due date a new task comes with is the person's who made it.
    pub(crate) fn own_new_due(&mut self) {
        if self.due_by().is_none() {
            self.choose_due(self.due);
        }
    }
    /// It takes the day it was put on the calendar as its due date.
    pub(crate) fn due_from_scheduling(&mut self, day: NaiveDate) {
        self.give_due(Some(day), Some(DueBy::Scheduling));
    }
    /// Its due date as a service has it.
    pub(super) fn due_from_service(&mut self, due: Option<NaiveDate>) {
        if self.due != due {
            self.give_due(due, None);
        }
    }
    /// Its due date moves along with a session, and stays whose it was.
    pub(crate) fn due_along(&mut self, day: NaiveDate) {
        let by = self.due_by();
        self.give_due(Some(day), by);
    }
}

impl Data {
    /// Moves a task's due date to the later day it was put on, as the
    /// settings or the person asked say.
    pub fn move_due_along(&mut self, task: u64, day: NaiveDate) {
        if let Some(t) = self.task_mut(task) {
            t.due_along(day);
        }
    }

    /// The due-date rules for the task that `gone`, blocks just deleted by a
    /// person or an agent, belonged to. With its last session goes a due
    /// date that only scheduling had given it. One a person set stays, and
    /// one of nobody's stays too, but is asked about when it is the day of a
    /// block that went. A repeating task counts from its due date and a
    /// finished one needs none, so theirs stay.
    pub(crate) fn after_unscheduled(&mut self, gone: &[Event]) -> Option<DueLeft> {
        // blocks deleted together are of one repeat, and so of one task
        let task = gone.iter().find_map(|e| e.task_id)?;
        if self.task_is_scheduled(task) {
            return None;
        }
        let t = self.task_mut(task)?;
        let day = t.due.filter(|_| !t.done && t.repeat == Repeat::None)?;
        let removed = match t.due_by() {
            Some(DueBy::Scheduling) => true,
            Some(DueBy::Person) => return None,
            None if gone.iter().any(|e| e.start.date() == day) => false,
            None => return None,
        };
        if removed {
            t.give_due(None, None);
        }
        Some(DueLeft { task, day, removed })
    }
}
