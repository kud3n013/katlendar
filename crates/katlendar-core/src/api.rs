//! The front door: every change a person can make to the data, as a
//! [`Command`], and the reads a command line needs, as a [`Query`].
//!
//! [`Data::run`] carries out a command and says what came of it, or why it
//! was refused; a refused command leaves the data as it was. It shows
//! nothing, takes no undo step and does not save: the window does that
//! around the call, a command line saves through [`crate::store::Store`].
//! The enums are serde, so another process can send them as JSON.

use crate::model::*;
use crate::strings::{tr, trf, trn};
use chrono::{Duration, NaiveDate, NaiveDateTime, Timelike};
use serde::{Deserialize, Serialize};

/// A change to the data.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "command", rename_all = "snake_case")]
pub enum Command {
    /// Ticks or unticks a task; a repeating one leaves its next copy behind.
    ToggleTask { id: u64 },
    /// Deletes a task and its blocks on the calendar.
    DeleteTask { id: u64 },
    /// Deletes one event, or unschedules one session of a task.
    DeleteEvent { id: u64 },
    /// Deletes the events of a repeat that `scope` names.
    DeleteFromSeries { id: u64, scope: SeriesScope },
    /// Puts a task on the calendar at `start` and applies the due-date rules.
    ScheduleTask { task: u64, start: NaiveDateTime },
    /// Moves a task's session to the next free working time.
    RescheduleSession { id: u64 },
    /// Books another session of the same length after this one.
    FollowUp { id: u64 },
    /// Ends a running session now and books the rest of its time later.
    SplitSession { id: u64 },
    /// Plans open tasks into free time, or only those of one list.
    Plan { list: Option<u64> },
}

/// What a command did.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum Outcome {
    /// `next` is the copy a repeating task left behind.
    TaskToggled { done: bool, next: Option<u64> },
    TaskDeleted,
    /// `session`: the event was a task's block, so the task lost a session.
    EventDeleted { session: bool },
    SeriesDeleted { count: usize },
    /// The block `event` was made. `ask_due`: it lies after the task's due
    /// date and the settings say to ask whether the due date moves to it.
    TaskScheduled { event: u64, ask_due: Option<NaiveDate> },
    SessionMoved { start: NaiveDateTime },
    FollowUpBooked { event: u64, start: NaiveDateTime },
    /// `minutes` were cut off the session; `moved_to` is where they went,
    /// None when no free time was found for them.
    SessionSplit { minutes: i64, moved_to: Option<NaiveDateTime> },
    Planned { made: usize, left: usize },
}

/// Why a command changed nothing.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "refusal", rename_all = "snake_case")]
pub enum Refusal {
    /// No event or task has that id, or the event is not a task's session.
    NotFound,
    /// The event is on a calendar that can't be changed here; says why.
    Locked { why: String },
    NoFreeTime,
    /// Only a session that is running now, with time on both sides of now,
    /// can be split.
    NotRunning,
}

/// A read.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "query", rename_all = "snake_case")]
pub enum Query {
    /// The events shown on `days` days from `from`, in order.
    Agenda { from: NaiveDate, days: u32 },
    /// Tasks, of one list or all; `open` leaves out done and archived ones.
    Tasks { list: Option<u64>, open: bool },
    /// Calendars and task lists, with their ids.
    Collections,
}

/// A calendar or task list as a query shows it: what a command needs to
/// name it, and nothing private (a calendar's link can be secret).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Collection {
    pub id: u64,
    pub name: String,
    pub color: [u8; 3],
}

/// What a query found.
#[derive(Clone, Serialize)]
#[serde(tag = "answer", rename_all = "snake_case")]
pub enum Answer {
    Events { events: Vec<Event> },
    Tasks { tasks: Vec<Task> },
    Collections { calendars: Vec<Collection>, lists: Vec<Collection> },
}

/// How a time is written in the messages below.
const WHEN: &str = "%a %b %-d, %H:%M";

impl Outcome {
    /// What the window says about it, if anything.
    pub fn message(&self) -> Option<String> {
        Some(match self {
            Outcome::TaskToggled { .. } | Outcome::TaskScheduled { .. } => return None,
            Outcome::TaskDeleted => tr("Task deleted").into(),
            Outcome::EventDeleted { session: true } => tr("Session unscheduled").into(),
            Outcome::EventDeleted { session: false } => tr("Event deleted").into(),
            Outcome::SeriesDeleted { count } => trn(*count, "Event deleted", "Deleted {} events", &[count]),
            Outcome::SessionMoved { start } => trf("Moved to {}", &[&start.format(WHEN)]),
            Outcome::FollowUpBooked { start, .. } => trf("Follow-up on {}", &[&start.format(WHEN)]),
            Outcome::SessionSplit { minutes, moved_to: Some(at) } => {
                trf("Remaining {} min moved to {}", &[minutes, &at.format(WHEN)])
            }
            Outcome::SessionSplit { moved_to: None, .. } => tr("Session shortened; no free time found for the rest").into(),
            Outcome::Planned { made, left } => {
                let planned = trn(*made, "Planned 1 session", "Planned {} sessions", &[made]);
                if *made == 0 && *left == 0 {
                    tr("Nothing to plan").into()
                } else if *left > 0 {
                    trf("{}; {} did not fit in the next {} days", &[&planned, &trn(*left, "1 task", "{} tasks", &[left]), &PLAN_SPAN_DAYS])
                } else {
                    planned
                }
            }
        })
    }

    /// Whether the data changed, so an undo is worth offering.
    pub fn changed(&self) -> bool {
        !matches!(self, Outcome::Planned { made: 0, .. })
    }
}

impl Refusal {
    /// What the window warns, if anything; a command aimed at something
    /// that is gone is dropped without a word.
    pub fn message(&self) -> Option<String> {
        match self {
            Refusal::NotFound => None,
            Refusal::Locked { why } => Some(why.clone()),
            Refusal::NoFreeTime => Some(tr("No free working time found in the next days").into()),
            Refusal::NotRunning => Some(tr("Only a session that is running now can be split").into()),
        }
    }
}

impl Data {
    /// Carries out a command at the time `now`. A refusal leaves the data
    /// as it was.
    pub fn run(&mut self, cmd: Command, now: NaiveDateTime) -> Result<Outcome, Refusal> {
        match cmd {
            Command::ToggleTask { id } => self.toggle_task(id),
            Command::DeleteTask { id } => {
                self.tasks.retain(|t| t.id != id);
                self.events.retain(|e| e.task_id != Some(id));
                Ok(Outcome::TaskDeleted)
            }
            Command::DeleteEvent { id } => {
                let e = self.event(id).ok_or(Refusal::NotFound)?;
                self.refuse_locked(e)?;
                let session = e.task_id.is_some();
                self.events.retain(|e| e.id != id);
                Ok(Outcome::EventDeleted { session })
            }
            Command::DeleteFromSeries { id, scope } => {
                self.refuse_locked(self.event(id).ok_or(Refusal::NotFound)?)?;
                Ok(Outcome::SeriesDeleted { count: self.delete_from_series(id, scope) })
            }
            Command::ScheduleTask { task, start } => {
                let (event, ask_due) = self.place_task(task, start).ok_or(Refusal::NotFound)?;
                Ok(Outcome::TaskScheduled { event, ask_due })
            }
            Command::RescheduleSession { id } => self.reschedule_session(id, now),
            Command::FollowUp { id } => self.follow_up(id, now),
            Command::SplitSession { id } => self.split_session(id, now),
            Command::Plan { list } => {
                let (made, left) = self.plan_tasks_in(now, list);
                Ok(Outcome::Planned { made, left })
            }
        }
    }

    /// Answers a query.
    pub fn ask(&self, q: Query) -> Answer {
        match q {
            Query::Agenda { from, days } => {
                let mut events: Vec<Event> = vec![];
                for d in 0..days as i64 {
                    let day = from + Duration::days(d);
                    // an event over several days is listed on its first
                    for e in self.all_day_on(day).into_iter().chain(self.timed_on(day)) {
                        if !events.iter().any(|x| x.id == e.id) {
                            events.push(e.clone());
                        }
                    }
                }
                Answer::Events { events }
            }
            Query::Tasks { list, open } => Answer::Tasks {
                tasks: self.tasks.iter().filter(|t| list.is_none_or(|l| t.list == l) && !(open && (t.done || t.archived))).cloned().collect(),
            },
            Query::Collections => Answer::Collections {
                calendars: self.calendars.iter().map(|c| Collection { id: c.id, name: c.name.clone(), color: c.color }).collect(),
                lists: self.lists.iter().map(|l| Collection { id: l.id, name: l.name.clone(), color: l.color }).collect(),
            },
        }
    }

    fn refuse_locked(&self, e: &Event) -> Result<(), Refusal> {
        match self.locked(e) {
            Some(why) => Err(Refusal::Locked { why: why.into() }),
            None => Ok(()),
        }
    }

    fn toggle_task(&mut self, id: u64) -> Result<Outcome, Refusal> {
        let t = self.task_mut(id).ok_or(Refusal::NotFound)?;
        let mut next: Option<Task> = None;
        t.done = !t.done;
        t.archived = false;
        let done = t.done;
        if t.done && t.repeat != Repeat::None {
            if let Some(due) = t.due {
                let new_due = t.repeat.next(due);
                // a repeat that has run its times or passed its last day stops
                if let Some(left) = t.repeat_end.after_one(new_due).filter(|_| new_due > due) {
                    let mut n = t.clone();
                    n.done = false;
                    n.due = Some(new_due);
                    n.earliest = t.earliest.map(|e| e + (new_due - due));
                    n.repeat_end = left;
                    next = Some(n);
                }
                t.repeat = Repeat::None;
                t.repeat_end = Ends::Never;
            }
        }
        let next = next.map(|mut n| {
            n.id = self.new_id();
            let id = n.id;
            self.tasks.insert(0, n);
            id
        });
        Ok(Outcome::TaskToggled { done, next })
    }

    /// Adds the calendar block for a task and applies the due-date rules.
    /// Returns the block's id and, when the settings say to ask, the day the
    /// due date could move to. None when there is no such task.
    pub fn place_task(&mut self, task_id: u64, start: NaiveDateTime) -> Option<(u64, Option<NaiveDate>)> {
        let t = self.task(task_id)?.clone();
        let mins = t.duration_min.unwrap_or(self.prefs.default_task_min);
        let id = self.new_id();
        let calendar = self.task_calendar();
        self.events.push(Event {
            id,
            title: t.title,
            start,
            end: start + Duration::minutes(mins),
            all_day: false,
            calendar,
            notes: t.notes,
            place: t.place,
            task_id: Some(task_id),
            color: None,
            ..Default::default()
        });
        Some((id, self.after_task_scheduled(task_id, start.date())))
    }

    /// The due-date rules for a task just put on `day`: a task with no due
    /// date may take that day, and one due earlier may move to it. Returns
    /// the day when the settings say to ask first.
    pub fn after_task_scheduled(&mut self, task_id: u64, day: NaiveDate) -> Option<NaiveDate> {
        let (auto_due, due_move) = (self.prefs.auto_due, self.prefs.due_move);
        let t = self.task_mut(task_id)?;
        match t.due {
            None if auto_due => t.due = Some(day),
            Some(due) if day > due => match due_move {
                DueMove::Always => t.due = Some(day),
                DueMove::Never => {}
                DueMove::Ask => return Some(day),
            },
            _ => {}
        }
        None
    }

    /// A task's session that is on the calendar.
    fn session(&self, id: u64) -> Result<Event, Refusal> {
        self.event(id).filter(|e| e.task_id.is_some()).cloned().ok_or(Refusal::NotFound)
    }

    fn free_slot_for(&self, e: &Event, from: NaiveDateTime, mins: i64) -> Option<NaiveDateTime> {
        self.next_free_slot(from, mins, e.task_id.and_then(|t| self.task(t)))
    }

    fn reschedule_session(&mut self, id: u64, now: NaiveDateTime) -> Result<Outcome, Refusal> {
        let e = self.session(id)?;
        // the session's own time counts as free while looking
        let at = self.events.iter().position(|x| x.id == id).ok_or(Refusal::NotFound)?;
        self.events.remove(at);
        match self.free_slot_for(&e, now.max(e.end), e.minutes()) {
            Some(start) => {
                let mut moved = e.clone();
                moved.start = start;
                moved.end = start + Duration::minutes(e.minutes());
                self.events.push(moved);
                Ok(Outcome::SessionMoved { start })
            }
            None => {
                self.events.insert(at, e);
                Err(Refusal::NoFreeTime)
            }
        }
    }

    fn follow_up(&mut self, id: u64, now: NaiveDateTime) -> Result<Outcome, Refusal> {
        let e = self.session(id)?;
        let start = self.free_slot_for(&e, now.max(e.end), e.minutes()).ok_or(Refusal::NoFreeTime)?;
        let mut next = e.clone();
        next.id = self.new_id();
        next.start = start;
        next.end = start + Duration::minutes(e.minutes());
        let event = next.id;
        self.events.push(next);
        Ok(Outcome::FollowUpBooked { event, start })
    }

    /// The moment a running session can be split at: `now`, rounded to the
    /// dragging step, when that leaves time on both sides.
    pub fn split_time(&self, id: u64, now: NaiveDateTime) -> Option<NaiveDateTime> {
        let e = self.event(id)?;
        e.task_id?;
        let snap = self.prefs.snap_min;
        let m = (now.hour() as i64 * 60 + now.minute() as i64 + snap / 2) / snap * snap;
        let at = now.date().and_hms_opt(0, 0, 0).unwrap() + Duration::minutes(m);
        (at > e.start && at < e.end).then_some(at)
    }

    fn split_session(&mut self, id: u64, now: NaiveDateTime) -> Result<Outcome, Refusal> {
        let at = self.split_time(id, now).ok_or(Refusal::NotRunning)?;
        let e = self.session(id)?;
        let minutes = (e.end - at).num_minutes();
        if let Some(x) = self.event_mut(id) {
            x.end = at;
        }
        let moved_to = self.free_slot_for(&e, e.end.max(at), minutes);
        if let Some(start) = moved_to {
            let mut next = e.clone();
            next.id = self.new_id();
            next.start = start;
            next.end = start + Duration::minutes(minutes);
            self.events.push(next);
        }
        Ok(Outcome::SessionSplit { minutes, moved_to })
    }
}
