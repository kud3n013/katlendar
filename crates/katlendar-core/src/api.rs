//! The front door: every change a person can make to the data, as a
//! [`Command`], and the reads a command line needs, as a [`Query`].
//!
//! [`Data::run`] carries out a command and says what came of it, or why it
//! was refused; a refused command leaves the data as it was. It shows
//! nothing, takes no undo step and does not save: the window does that
//! around the call, a command line saves through [`crate::store::Store`].
//! The enums are serde, so another process can send them as JSON.

use crate::checklist::{Checklist, Spot};
use crate::focus::{FocusAction, FocusState};
use crate::model::*;
use crate::strings::{tr, trf, trn};
use chrono::{Duration, NaiveDate, NaiveDateTime, Timelike};
use serde::{Deserialize, Serialize};

/// The safe input surface for creating a task. Internal sync fields are not
/// part of this type; ids and defaults are assigned by [`Data::run`].
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TaskRequest {
    pub title: String,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub due: Option<NaiveDate>,
    #[serde(default)]
    pub earliest: Option<NaiveDate>,
    #[serde(default)]
    pub priority: u8,
    #[serde(default)]
    pub tags: Vec<String>,
    /// The list, or the configured default list when omitted. Zero is Inbox.
    #[serde(default)]
    pub list: Option<u64>,
    #[serde(default)]
    pub duration_min: Option<i64>,
    /// When present, the task is created with its first calendar block.
    #[serde(default)]
    pub start: Option<NaiveDateTime>,
    #[serde(default)]
    pub end: Option<NaiveDateTime>,
}

/// The safe input surface for creating an event. Internal sync fields are not
/// part of this type; ids, repeat metadata and defaults are assigned by
/// [`Data::run`].
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct EventRequest {
    pub title: String,
    pub start: NaiveDateTime,
    pub end: NaiveDateTime,
    #[serde(default)]
    pub calendar: Option<u64>,
    #[serde(default)]
    pub all_day: bool,
    #[serde(default)]
    pub notes: String,
}

/// Whose notes a checklist item is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoteOf {
    Task(u64),
    /// an event's own notes; a task's session stands for its task's
    Event(u64),
}

/// A change to the data.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "command", rename_all = "snake_case")]
pub enum Command {
    /// Creates a task from the small, user-facing request used by agents.
    CreateTask {
        request: TaskRequest,
    },
    /// Creates an event from the small, user-facing request used by agents.
    CreateEvent {
        request: EventRequest,
    },
    /// Ticks or unticks a task; a repeating one leaves its next copy behind.
    ToggleTask {
        id: u64,
    },
    /// Ticks or unticks the `index`th checklist item (a `- [ ] …` line) of
    /// the notes: a task's subtask, counted from 0.
    TickSubtask {
        of: NoteOf,
        index: usize,
        done: bool,
    },
    /// Moves the `from`th checklist item of the notes (with all that is
    /// under it) to stand before the item that is `to`th now, on its level;
    /// `to` past the last puts it at the end of the checklist.
    MoveSubtask {
        of: NoteOf,
        from: usize,
        to: usize,
    },
    /// Moves the `index`th checklist item of the notes, with all that is
    /// under it, beside or under another. Into itself changes nothing.
    PlaceSubtask {
        of: NoteOf,
        index: usize,
        spot: Spot,
    },
    /// Adds an unticked checklist item to the notes, beside or under
    /// another, or at their end without a `spot`. Blank words add nothing.
    AddSubtask {
        of: NoteOf,
        spot: Option<Spot>,
        text: String,
    },
    /// Takes the `index`th checklist item out of the notes, with all that
    /// is under it.
    RemoveSubtask {
        of: NoteOf,
        index: usize,
    },
    /// Gives a task a new name; its blocks take it too. A blank name, or
    /// the same one, changes nothing.
    RenameTask {
        id: u64,
        title: String,
    },
    /// Changes the words of the `index`th checklist item of the notes, its
    /// box and indent kept. Blank words change nothing.
    RenameSubtask {
        of: NoteOf,
        index: usize,
        text: String,
    },
    /// Puts a task in the panel's own order ("My order") just before the
    /// task `next_to`, or just after it with `after`. A `list` moves it to
    /// that list too, as dropping it among another list's tasks does.
    MoveTask {
        id: u64,
        next_to: u64,
        after: bool,
        #[serde(default)]
        list: Option<u64>,
    },
    /// Deletes a task and its blocks on the calendar.
    DeleteTask {
        id: u64,
    },
    /// Deletes one event, or unschedules one session of a task.
    DeleteEvent {
        id: u64,
    },
    /// Deletes the events of a repeat that `scope` names.
    DeleteFromSeries {
        id: u64,
        scope: SeriesScope,
    },
    /// Adds a block for a task at `start`, beside any it has already, and
    /// applies the due-date rules.
    ScheduleTask {
        task: u64,
        start: NaiveDateTime,
    },
    /// Moves a task's session to `start`, as long as it was, and applies the
    /// due-date rules.
    MoveSession {
        id: u64,
        start: NaiveDateTime,
    },
    /// Moves a task's session to the next free working time.
    RescheduleSession {
        id: u64,
    },
    /// Books another session of the same length after this one.
    FollowUp {
        id: u64,
    },
    /// Ends a running session now and books the rest of its time later.
    SplitSession {
        id: u64,
    },
    /// Plans open tasks into free time, or only those of one list.
    Plan {
        list: Option<u64>,
    },
    /// Adds a new event; a `repeat` lays out a copy for each time until it
    /// `ends`, all of one series.
    AddEvent {
        event: Event,
        repeat: Repeat,
        ends: Ends,
    },
    /// Makes a new task with `event` as its first block. `due` is the task's
    /// due date; a repeat without one counts from the block's day.
    AddTaskBlock {
        event: Event,
        task: Task,
        due: Option<NaiveDate>,
        repeat: Repeat,
        ends: Ends,
    },
    /// Saves an event as the event editor left it, adding it when new.
    /// `task`: the task of a block, as edited beside it (made when it is
    /// new). `repeat` lays out copies, as in `AddEvent`. `scope` takes the
    /// edit to other events of its series; `base` is the event as it was
    /// when the editing began (by default, as it is now). On a calendar
    /// that can't be changed here only the side notes and buffer are saved.
    SaveEvent {
        event: Event,
        task: Option<Task>,
        repeat: Repeat,
        ends: Ends,
        scope: Option<SeriesScope>,
        base: Option<Event>,
    },
    /// Saves a task as the task editor left it; one deleted meanwhile comes
    /// back. Its blocks take its name and notes.
    SaveTask {
        task: Task,
    },
    /// Saves a frame, adding it when new.
    SaveFrame {
        frame: Frame,
    },
    DeleteFrame {
        id: u64,
    },
    /// Sets or clears a task's due date.
    SetDue {
        task: u64,
        due: Option<NaiveDate>,
    },
    /// Adds a calendar of one's own, in the next colour of the palette.
    AddCalendar {
        name: String,
    },
    /// Removes a calendar with its events and frames.
    RemoveCalendar {
        id: u64,
    },
    /// Where a drawn block and a new event start.
    SetDefaultCalendar {
        id: u64,
    },
    /// Adds a task list of one's own, in the next colour of the palette.
    AddList {
        name: String,
    },
    /// Removes one of one's own lists; its tasks go to the default list,
    /// or the Inbox when it was the default.
    RemoveList {
        id: u64,
    },
    /// Where a task goes when no list is picked for it; 0 is the Inbox.
    SetDefaultList {
        id: u64,
    },
    /// Renames the tags in `from` to `to` on every task, merging them when
    /// there are several.
    RenameTags {
        from: Vec<String>,
        to: String,
    },
    /// Takes the tags in `from` off every task.
    RemoveTags {
        from: Vec<String>,
    },
    /// Controls the focus timer.
    Focus {
        focus: FocusAction,
    },
}

/// What a command did.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum Outcome {
    TaskAdded {
        task: u64,
        event: Option<u64>,
    },
    /// `next` is the copy a repeating task left behind.
    TaskToggled {
        done: bool,
        next: Option<u64>,
    },
    /// `done` of the note's `total` checklist items are ticked now.
    SubtaskTicked {
        done: usize,
        total: usize,
    },
    /// It is the note's `index`th checklist item now.
    SubtaskAdded {
        index: usize,
    },
    TaskDeleted,
    /// `session`: the event was a task's block, so the task lost a session.
    /// `due`: what that did to the task's due date, if anything.
    EventDeleted {
        session: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        due: Option<DueLeft>,
    },
    /// `due` as in `EventDeleted`, for a repeat of a task's blocks.
    SeriesDeleted {
        count: usize,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        due: Option<DueLeft>,
    },
    /// The block `event` was made. `ask_due`: it lies after the task's due
    /// date and the settings say to ask whether the due date moves to it.
    TaskScheduled {
        event: u64,
        ask_due: Option<NaiveDate>,
    },
    /// `ask_due` as in `TaskScheduled`, for a time the person chose.
    SessionMoved {
        start: NaiveDateTime,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ask_due: Option<NaiveDate>,
    },
    FollowUpBooked {
        event: u64,
        start: NaiveDateTime,
    },
    /// `minutes` were cut off the session; `moved_to` is where they went,
    /// None when no free time was found for them.
    SessionSplit {
        minutes: i64,
        moved_to: Option<NaiveDateTime>,
    },
    /// `made` sessions are new, `moved` ones of flexible tasks have another
    /// time, and `late` of both come after their due date. `left` tasks have
    /// no good time.
    Planned {
        made: usize,
        left: usize,
        #[serde(default)]
        moved: usize,
        #[serde(default)]
        late: usize,
        /// the most pressing of the late tasks, and how many more there are
        #[serde(default, skip_serializing_if = "Option::is_none")]
        first_late: Option<LateTask>,
        #[serde(default, skip_serializing_if = "is_zero")]
        more_late: usize,
    },
    /// `count` events were added, the first `event` and its copies.
    EventsAdded {
        event: u64,
        count: usize,
    },
    /// `copies` of the event were laid out for a repeat set on it.
    /// `ask_due` as in `TaskScheduled`, for a task's block.
    EventSaved {
        event: u64,
        copies: usize,
        ask_due: Option<NaiveDate>,
    },
    /// Only the side notes or buffer of a locked event were saved.
    SideNotesSaved,
    TaskSaved,
    FrameSaved {
        frame: u64,
    },
    FrameDeleted,
    DueSet,
    CalendarAdded {
        id: u64,
    },
    /// `forget_link`: the calendar's private link is kept in the system's
    /// keyring, which the caller clears.
    CalendarRemoved {
        name: String,
        forget_link: bool,
    },
    ListAdded {
        id: u64,
    },
    /// Its `tasks` tasks went to the list called `to`.
    ListRemoved {
        name: String,
        to: String,
        tasks: usize,
    },
    DefaultSet,
    /// `to` is None when the tags were removed.
    TagsChanged {
        from: Vec<String>,
        to: Option<String>,
        tasks: usize,
    },
    /// The focus timer as it is now, whether or not it had to change.
    Focus {
        timer: Box<FocusState>,
    },
    /// The command found nothing to change.
    Unchanged,
}

/// Why a command changed nothing.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "refusal", rename_all = "snake_case")]
pub enum Refusal {
    /// Nothing of that kind has that id, or the event is not a task's
    /// session.
    NotFound,
    /// The event is on a calendar that can't be changed here; says why.
    Locked {
        why: String,
    },
    NoFreeTime,
    /// Only a session that is running now, with time on both sides of now,
    /// can be split.
    NotRunning,
    InvalidCalendar,
    InvalidList,
    InvalidTime,
    InvalidPriority,
    InvalidTag,
    /// A frame needs at least one weekday.
    NoDays,
    /// The focus timer is switched off in the settings.
    FocusOff,
    /// No task is planned now, so there is none to start the timer for.
    NothingPlannedNow,
    /// The focus timer doesn't run for a task that is done.
    TaskDone,
    /// The focus timer is not on.
    NoTimer,
    /// Only a break can be skipped, and work is on.
    NoBreak,
}

/// A read.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "query", rename_all = "snake_case")]
pub enum Query {
    /// The events shown on `days` days from `from`, in order.
    Agenda { from: NaiveDate, days: u32 },
    /// Tasks, of one list or all; `open` leaves out done and archived ones.
    Tasks { list: Option<u64>, open: bool },
    /// A task's subtasks, in the order of its notes.
    Subtasks { task: u64 },
    /// Calendars and task lists, with their ids.
    Collections,
    /// Finds the first free planner slot at or after `from`.
    FreeTime {
        from: NaiveDateTime,
        minutes: i64,
        task: Option<u64>,
    },
    /// The focus timer at the local time `now`.
    FocusTimer { now: NaiveDateTime },
}

/// A calendar or task list as a query shows it: what a command needs to
/// name it, and nothing private (a calendar's link can be secret).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Collection {
    pub id: u64,
    pub name: String,
    pub color: [u8; 3],
    /// Commands that put something in it are refused, and in a calendar
    /// those that change its events too. None when the window that answered
    /// is older than this field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_only: Option<bool>,
}

/// A subtask as a query shows it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SubtaskInfo {
    /// what commands name it by, counted from 0
    pub index: usize,
    /// the index of the subtask it is under
    pub parent: Option<usize>,
    /// how many subtasks it is under, one inside the other
    pub depth: usize,
    pub done: bool,
    pub text: String,
    /// how many of the `under` subtasks under it, at any depth, are done
    pub done_under: usize,
    pub under: usize,
}

/// What a query found.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "answer", rename_all = "snake_case")]
pub enum Answer {
    Events {
        events: Vec<Event>,
    },
    Tasks {
        tasks: Vec<Task>,
    },
    /// None when there is no such task.
    Subtasks {
        subtasks: Option<Vec<SubtaskInfo>>,
    },
    Collections {
        calendars: Vec<Collection>,
        lists: Vec<Collection>,
    },
    FreeTime {
        from: NaiveDateTime,
        minutes: i64,
        start: Option<NaiveDateTime>,
    },
    FocusTimer {
        #[serde(flatten)]
        timer: Box<FocusState>,
    },
}

/// How a time is written in the messages below.
const WHEN: &str = "%a, %b %-d, %H:%M";

fn is_zero(n: &usize) -> bool {
    *n == 0
}

/// Which task comes after its due date, and when; `more` others do too.
fn late_words(l: &LateTask, more: usize) -> String {
    let day = |d: NaiveDate| match (d - l.today).num_days() {
        0 => tr("today").to_string(),
        1 => tr("tomorrow").to_string(),
        _ => fmt_date(d, l.today),
    };
    let at = l.start.format("%H:%M");
    let first = trf(
        "“{}” is due {} but only fits {}, {}.",
        &[&l.title, &day(l.due), &day(l.start.date()), &at],
    );
    if more == 0 {
        return first;
    }
    let rest = trn(
        more,
        "1 more task comes after its due date.",
        "{} more tasks come after their due dates.",
        &[&more],
    );
    format!("{first} {rest}")
}

/// What was deleted, and that the task's due date went with it.
fn and_due(what: String, due: &Option<DueLeft>) -> String {
    match due {
        Some(DueLeft { removed: true, .. }) => trf("{}; due date removed", &[&what]),
        _ => what,
    }
}

impl Outcome {
    /// What the window says about it, if anything.
    pub fn message(&self) -> Option<String> {
        Some(match self {
            Outcome::TaskAdded { .. }
            | Outcome::TaskToggled { .. }
            | Outcome::SubtaskTicked { .. }
            | Outcome::SubtaskAdded { .. }
            | Outcome::TaskScheduled { .. }
            | Outcome::SideNotesSaved
            | Outcome::TaskSaved
            | Outcome::FrameSaved { .. }
            | Outcome::DueSet
            | Outcome::CalendarAdded { .. }
            | Outcome::ListAdded { .. }
            | Outcome::DefaultSet
            | Outcome::Focus { .. }
            | Outcome::Unchanged
            | Outcome::EventsAdded { count: 0..=1, .. }
            | Outcome::EventSaved { copies: 0, .. } => return None,
            Outcome::EventsAdded { count: n, .. } | Outcome::EventSaved { copies: n, .. } => {
                trn(*n, "Added 1 event", "Added {} events", &[n])
            }
            Outcome::FrameDeleted => tr("Frame deleted").into(),
            Outcome::CalendarRemoved { name, .. } => trf("Calendar “{}” removed", &[name]),
            Outcome::ListRemoved { name, to, tasks } => {
                let what = trf("List “{}” removed", &[name]);
                if *tasks == 0 {
                    return Some(what);
                }
                let went = trn(
                    *tasks,
                    "1 task went to “{1}”",
                    "{} tasks went to “{}”",
                    &[tasks, to],
                );
                format!("{what} · {went}")
            }
            Outcome::TagsChanged { from, to, tasks } => {
                let what = match (to, from.len()) {
                    (Some(to), 1) => trf("Renamed #{} to #{}", &[&from[0], to]),
                    (Some(to), k) => trf("Merged {} tags into #{}", &[&k, to]),
                    (None, 1) => trf("Removed #{}", &[&from[0]]),
                    (None, k) => trf("Removed {} tags", &[&k]),
                };
                format!(
                    "{what} · {}",
                    trn(*tasks, "1 task changed", "{} tasks changed", &[tasks])
                )
            }
            Outcome::TaskDeleted => tr("Task deleted").into(),
            Outcome::EventDeleted { session, due } => {
                let what = if *session {
                    tr("Session unscheduled")
                } else {
                    tr("Event deleted")
                };
                and_due(what.into(), due)
            }
            Outcome::SeriesDeleted { count, due } => and_due(
                trn(*count, "Event deleted", "Deleted {} events", &[count]),
                due,
            ),
            Outcome::SessionMoved { start, .. } => trf("Moved to {}", &[&start.format(WHEN)]),
            Outcome::FollowUpBooked { start, .. } => trf("Follow-up on {}", &[&start.format(WHEN)]),
            Outcome::SessionSplit {
                minutes,
                moved_to: Some(at),
            } => trf(
                "Remaining {} moved to {}",
                &[&fmt_duration(*minutes), &at.format(WHEN)],
            ),
            Outcome::SessionSplit { moved_to: None, .. } => {
                tr("Session shortened; no free time found for the rest").into()
            }
            Outcome::Planned {
                made,
                left,
                moved,
                late,
                first_late,
                more_late,
            } => {
                let mut planned = if *made == 0 && *moved > 0 {
                    trn(*moved, "Moved 1 session", "Moved {} sessions", &[moved])
                } else {
                    trn(*made, "Planned 1 session", "Planned {} sessions", &[made])
                };
                if *made > 0 && *moved > 0 {
                    planned = trn(
                        *moved,
                        "{}; 1 session moved",
                        "{}; {} sessions moved",
                        &[&planned, moved],
                    );
                }
                // an older app sends only how many
                if *late > 0 && first_late.is_none() {
                    planned = trf("{}; {} after the due date", &[&planned, late]);
                }
                if *made == 0 && *moved == 0 && *left == 0 {
                    return Some(tr("Nothing to plan").into());
                }
                if *left > 0 {
                    planned = trf(
                        "{}; {} did not fit in the next {} days",
                        &[
                            &planned,
                            &trn(*left, "1 task", "{} tasks", &[left]),
                            &PLAN_SPAN_DAYS,
                        ],
                    );
                }
                match first_late {
                    Some(l) => trf("{}. {}", &[&planned, &late_words(l, *more_late)]),
                    None => planned,
                }
            }
        })
    }

    /// Whether the data changed, so an undo is worth offering. The focus
    /// timer is not undone.
    pub fn changed(&self) -> bool {
        !matches!(
            self,
            Outcome::Planned {
                made: 0,
                moved: 0,
                ..
            } | Outcome::Focus { .. }
                | Outcome::Unchanged
        )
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
            Refusal::NotRunning => {
                Some(tr("Only a session that is running now can be split").into())
            }
            Refusal::InvalidCalendar => Some(tr("Invalid calendar").into()),
            Refusal::InvalidList => Some(tr("Invalid task list").into()),
            Refusal::InvalidTime => Some(tr("End time must not be before start time").into()),
            Refusal::InvalidPriority => Some(tr("Priority must be between 0 and 9").into()),
            Refusal::InvalidTag => Some(tr("Tags must be non-empty words without spaces").into()),
            Refusal::NoDays => Some(tr("Pick at least one day").into()),
            Refusal::FocusOff => {
                Some(tr("The focus timer is off. Turn it on in Settings › Focus timer").into())
            }
            Refusal::NothingPlannedNow => Some(tr("No task is planned now").into()),
            Refusal::TaskDone => Some(tr("The task is already done").into()),
            Refusal::NoTimer => Some(tr("The focus timer is not running").into()),
            Refusal::NoBreak => Some(tr("There is no break to skip").into()),
        }
    }
}

impl Data {
    /// Carries out a command at the time `now`. A refusal leaves the data
    /// as it was.
    pub fn run(&mut self, cmd: Command, now: NaiveDateTime) -> Result<Outcome, Refusal> {
        match cmd {
            Command::CreateEvent { request } => self.create_event(request),
            Command::CreateTask { request } => self.create_task(request, now),
            Command::ToggleTask { id } => self.toggle_task(id),
            Command::TickSubtask { of, index, done } => self.tick_subtask(of, index, done),
            Command::MoveSubtask { of, from, to } => {
                let moved =
                    self.change_notes(of, Some(from), |n| crate::notes::move_subtask(n, from, to))?;
                Ok(moved.map_or(Outcome::Unchanged, |_| Outcome::TaskSaved))
            }
            Command::PlaceSubtask { of, index, spot } => {
                let last = index.max(spot.item());
                let moved =
                    self.change_notes(of, Some(last), |n| Checklist::read(n).place(index, spot))?;
                Ok(moved.map_or(Outcome::Unchanged, |_| Outcome::TaskSaved))
            }
            Command::AddSubtask { of, spot, text } => {
                let mut index = 0;
                let added = self.change_notes(of, spot.map(Spot::item), |n| {
                    let (notes, at) = crate::notes::add_subtask_at(n, spot, &text)?;
                    index = at;
                    Some(notes)
                })?;
                Ok(added.map_or(Outcome::Unchanged, |_| Outcome::SubtaskAdded { index }))
            }
            Command::RemoveSubtask { of, index } => {
                self.change_notes(of, Some(index), |n| Checklist::read(n).remove(index))?;
                Ok(Outcome::TaskSaved)
            }
            Command::MoveTask {
                id,
                next_to,
                after,
                list,
            } => self.move_task(id, next_to, after, list),
            Command::RenameTask { id, title } => {
                let t = self.task_mut(id).ok_or(Refusal::NotFound)?;
                let title = title.trim();
                if title.is_empty() || t.title == title {
                    return Ok(Outcome::Unchanged);
                }
                t.title = title.to_string();
                self.sync_blocks(id);
                Ok(Outcome::TaskSaved)
            }
            Command::RenameSubtask { of, index, text } => {
                let renamed = self.change_notes(of, Some(index), |n| {
                    crate::notes::rename_subtask(n, index, &text)
                })?;
                Ok(renamed.map_or(Outcome::Unchanged, |_| Outcome::TaskSaved))
            }
            Command::DeleteTask { id } => {
                // blocks left by a task that is gone can still be cleared
                if self.task(id).is_none() && !self.task_is_scheduled(id) {
                    return Err(Refusal::NotFound);
                }
                if let Some(why) = self.task(id).and_then(|t| self.undeletable(t)) {
                    return Err(Refusal::Locked { why: why.into() });
                }
                self.tasks.retain(|t| t.id != id);
                self.events.retain(|e| e.task_id != Some(id));
                Ok(Outcome::TaskDeleted)
            }
            Command::DeleteEvent { id } => {
                let e = self.event(id).ok_or(Refusal::NotFound)?;
                self.refuse_locked(e)?;
                let gone = e.clone();
                self.events.retain(|e| e.id != id);
                Ok(Outcome::EventDeleted {
                    session: gone.task_id.is_some(),
                    due: self.after_unscheduled(&[gone]),
                })
            }
            Command::DeleteFromSeries { id, scope } => {
                self.refuse_locked(self.event(id).ok_or(Refusal::NotFound)?)?;
                let gone = self.delete_from_series(id, scope);
                Ok(Outcome::SeriesDeleted {
                    count: gone.len(),
                    due: self.after_unscheduled(&gone),
                })
            }
            Command::ScheduleTask { task, start } => {
                let (event, ask_due) = self.place_task(task, start).ok_or(Refusal::NotFound)?;
                Ok(Outcome::TaskScheduled { event, ask_due })
            }
            Command::MoveSession { id, start } => self.move_session(id, start),
            Command::RescheduleSession { id } => self.reschedule_session(id, now),
            Command::FollowUp { id } => self.follow_up(id, now),
            Command::SplitSession { id } => self.split_session(id, now),
            Command::Plan { list } => {
                if list.is_some_and(|l| !self.has_list(l)) {
                    return Err(Refusal::InvalidList);
                }
                let p = self.plan_tasks_in(now, list);
                Ok(Outcome::Planned {
                    made: p.made,
                    left: p.left,
                    moved: p.moved,
                    late: p.late,
                    more_late: p.late_tasks.len().saturating_sub(1),
                    first_late: p.late_tasks.into_iter().next(),
                })
            }
            Command::AddEvent {
                event,
                repeat,
                ends,
            } => Ok(self.add_event(event, repeat, ends)),
            Command::AddTaskBlock {
                event,
                task,
                due,
                repeat,
                ends,
            } => Ok(self.add_task_block(event, task, due, repeat, ends)),
            Command::SaveEvent {
                event,
                task,
                repeat,
                ends,
                scope,
                base,
            } => {
                let task = task.map(|t| self.in_a_list(t));
                Ok(self.save_event(event, task, repeat, ends, scope, base))
            }
            Command::SaveTask { task } => {
                let id = task.id;
                let task = self.in_a_list(task);
                match self.task_mut(id) {
                    Some(t) => t.take_edits(task),
                    // gone while the window was open: the edit brings it back
                    None => {
                        let mut n = task;
                        n.detach();
                        n.own_new_due();
                        self.tasks.insert(0, n);
                    }
                }
                self.sync_blocks(id);
                Ok(Outcome::TaskSaved)
            }
            Command::SaveFrame { frame } => self.save_frame(frame),
            Command::DeleteFrame { id } => {
                self.frame(id).ok_or(Refusal::NotFound)?;
                self.frames.retain(|f| f.id != id);
                Ok(Outcome::FrameDeleted)
            }
            Command::SetDue { task, due } => {
                self.task_mut(task)
                    .ok_or(Refusal::NotFound)?
                    .choose_due(due);
                Ok(Outcome::DueSet)
            }
            Command::AddCalendar { name } => {
                let id = self.new_id();
                let color = EVENT_COLORS[(self.calendars.len() * 3 + 1) % EVENT_COLORS.len()].0;
                self.calendars.push(Calendar {
                    id,
                    name,
                    color,
                    visible: true,
                    ..Default::default()
                });
                Ok(Outcome::CalendarAdded { id })
            }
            Command::RemoveCalendar { id } => {
                let c = self.calendar(id).ok_or(Refusal::NotFound)?;
                let (name, forget_link) = (c.name.clone(), c.url_secret);
                self.remove_calendar(id);
                Ok(Outcome::CalendarRemoved { name, forget_link })
            }
            Command::SetDefaultCalendar { id } => {
                self.calendar(id).ok_or(Refusal::NotFound)?;
                self.prefs.default_calendar = Some(id);
                Ok(Outcome::DefaultSet)
            }
            Command::AddList { name } => {
                let id = self.new_id();
                let color = EVENT_COLORS[self.lists.len() % EVENT_COLORS.len()].0;
                self.lists.push(TaskList {
                    id,
                    name,
                    color,
                    ..Default::default()
                });
                Ok(Outcome::ListAdded { id })
            }
            Command::RemoveList { id } => {
                self.lists
                    .iter()
                    .find(|l| l.id == id)
                    .ok_or(Refusal::NotFound)?;
                let name = self.list_title(id);
                let tasks = self.tasks.iter().filter(|t| t.list == id).count();
                self.remove_own_list(id);
                let to = self.list_title(self.default_list());
                Ok(Outcome::ListRemoved { name, to, tasks })
            }
            Command::SetDefaultList { id } => {
                if !self.has_list(id) {
                    return Err(Refusal::NotFound);
                }
                self.prefs.default_list = Some(id).filter(|id| *id != 0);
                Ok(Outcome::DefaultSet)
            }
            Command::RenameTags { from, to } => {
                let tasks = self.rename_tags(&from, &to);
                Ok(Outcome::TagsChanged {
                    from,
                    to: Some(to),
                    tasks,
                })
            }
            Command::Focus { focus } => {
                let timer = Box::new(self.focus_act(focus, crate::focus::instant(now))?);
                Ok(Outcome::Focus { timer })
            }
            Command::RemoveTags { from } => {
                let tasks = self.remove_tags(&from);
                Ok(Outcome::TagsChanged {
                    from,
                    to: None,
                    tasks,
                })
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
                tasks: self
                    .tasks
                    .iter()
                    .filter(|t| {
                        list.is_none_or(|l| t.list == l) && !(open && (t.done || t.archived))
                    })
                    .cloned()
                    .collect(),
            },
            Query::Subtasks { task } => Answer::Subtasks {
                subtasks: self.task(task).map(|t| {
                    let all = Checklist::read(&t.notes).items;
                    let shown = all.into_iter().enumerate().map(|(index, i)| SubtaskInfo {
                        index,
                        parent: i.parent,
                        depth: i.depth,
                        done: i.done,
                        done_under: i.done_under,
                        under: i.total_under(index),
                        text: i.text,
                    });
                    shown.collect()
                }),
            },
            Query::Collections => Answer::Collections {
                calendars: self
                    .calendars
                    .iter()
                    .map(|c| Collection {
                        id: c.id,
                        name: c.name.clone(),
                        color: c.color,
                        read_only: Some(!c.writable()),
                    })
                    .collect(),
                lists: self
                    .lists
                    .iter()
                    .map(|l| Collection {
                        id: l.id,
                        name: l.name.clone(),
                        color: l.color,
                        read_only: Some(l.read_only),
                    })
                    .collect(),
            },
            Query::FreeTime {
                from,
                minutes,
                task,
            } => Answer::FreeTime {
                from,
                minutes,
                start: self.next_free_slot(from, minutes, task.and_then(|id| self.task(id))),
            },
            Query::FocusTimer { now } => Answer::FocusTimer {
                timer: Box::new(self.focus_state(crate::focus::instant(now))),
            },
        }
    }

    /// Whether there is such a task list; 0 is the Inbox, always there.
    fn has_list(&self, id: u64) -> bool {
        id == 0 || self.lists.iter().any(|l| l.id == id)
    }

    /// A task as an editor left it; in the Inbox when its list went while
    /// the editor was open. One that mirrors a service stays in its list.
    fn in_a_list(&self, mut t: Task) -> Task {
        if !self.has_list(t.list) {
            t.list = 0;
        }
        if let Some(here) = self.task(t.id).filter(|h| self.is_mirrored(h)) {
            t.list = here.list;
        }
        t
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
                    (n.due, n.due_by) = (Some(new_due), None);
                    n.earliest = t.earliest.map(|e| e + (new_due - due));
                    n.repeat_end = left;
                    next = Some(n);
                }
                t.repeat = Repeat::None;
                t.repeat_end = Ends::Never;
            }
        }
        let done_id = id;
        let next = next.map(|mut n| {
            // the next time starts with its checklist unticked
            n.notes = crate::notes::untick_all(&n.notes);
            // and is a task of its own, not a second copy of the server's
            n.detach();
            n.id = self.new_id();
            let id = n.id;
            if self.focus.off.contains(&done_id) {
                self.focus.off.insert(id);
            }
            self.tasks.insert(0, n);
            id
        });
        Ok(Outcome::TaskToggled { done, next })
    }

    /// Puts the task `id` beside `next_to` in the order of `tasks`, which is
    /// the panel's own order, and in `list` when one is given.
    fn move_task(
        &mut self,
        id: u64,
        next_to: u64,
        after: bool,
        list: Option<u64>,
    ) -> Result<Outcome, Refusal> {
        if let Some(l) = list {
            if l != 0 && !self.lists.iter().any(|x| x.id == l && !x.read_only) {
                return Err(Refusal::InvalidList);
            }
        }
        let from = self
            .tasks
            .iter()
            .position(|t| t.id == id)
            .ok_or(Refusal::NotFound)?;
        if !self.tasks.iter().any(|t| t.id == next_to) {
            return Err(Refusal::NotFound);
        }
        let moves_list = list.is_some_and(|l| self.tasks[from].list != l);
        if moves_list && self.is_mirrored(&self.tasks[from]) {
            return Err(Refusal::Locked {
                why: tr("This task comes from GitHub and stays in its list").into(),
            });
        }
        if id == next_to && !moves_list {
            return Ok(Outcome::Unchanged);
        }
        let task = self.tasks.remove(from);
        let at = self
            .tasks
            .iter()
            .position(|t| t.id == next_to)
            .map_or(from, |i| i + after as usize);
        let same_place = at == from;
        self.tasks.insert(at, task);
        if let Some(l) = list {
            self.tasks[at].list = l;
        }
        if same_place && !moves_list {
            return Ok(Outcome::Unchanged);
        }
        Ok(Outcome::TaskSaved)
    }

    /// Changes the notes `of` names with `change`, which gives None when it
    /// leaves them as they are. A session's notes are its task's, and a
    /// task's blocks take its notes along; an event on a calendar that can't
    /// be changed here is refused. An `index` must name one of their checklist
    /// items, or nothing is found. Gives how many items are done of how
    /// many, or None when nothing changed.
    fn change_notes(
        &mut self,
        of: NoteOf,
        index: Option<usize>,
        change: impl FnOnce(&str) -> Option<String>,
    ) -> Result<Option<(usize, usize)>, Refusal> {
        let task = match of {
            NoteOf::Task(id) => Some(id),
            NoteOf::Event(id) => {
                let e = self.event(id).ok_or(Refusal::NotFound)?;
                match e.task_id {
                    Some(t) => Some(t),
                    None => {
                        self.refuse_locked(e)?;
                        None
                    }
                }
            }
        };
        let notes = match (task, of) {
            (Some(t), _) => &mut self.task_mut(t).ok_or(Refusal::NotFound)?.notes,
            (None, NoteOf::Event(id)) => &mut self.event_mut(id).ok_or(Refusal::NotFound)?.notes,
            (None, NoteOf::Task(_)) => return Err(Refusal::NotFound),
        };
        if index.is_some_and(|i| i >= Checklist::read(notes).items.len()) {
            return Err(Refusal::NotFound);
        }
        let Some(changed) = change(notes) else {
            return Ok(None);
        };
        *notes = changed;
        let progress = crate::notes::progress(notes).unwrap_or_default();
        if let Some(t) = task {
            self.sync_blocks(t);
        }
        Ok(Some(progress))
    }

    /// Ticks a checklist item of a task's or an event's notes.
    fn tick_subtask(&mut self, of: NoteOf, index: usize, done: bool) -> Result<Outcome, Refusal> {
        Ok(
            match self.change_notes(of, Some(index), |n| crate::notes::tick(n, index, done))? {
                None => Outcome::Unchanged,
                Some((done, total)) => Outcome::SubtaskTicked { done, total },
            },
        )
    }

    /// Adds the calendar block for a task and applies the due-date rules.
    /// Returns the block's id and, when the settings say to ask, the day the
    /// due date could move to. None when there is no such task.
    pub fn place_task(
        &mut self,
        task_id: u64,
        start: NaiveDateTime,
    ) -> Option<(u64, Option<NaiveDate>)> {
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
            None if auto_due => t.due_from_scheduling(day),
            Some(due) if day > due => match due_move {
                DueMove::Always => t.due_along(day),
                DueMove::Never => {}
                DueMove::Ask => return Some(day),
            },
            _ => {}
        }
        None
    }

    /// An event's end, set right: an all-day event runs whole days, and a
    /// timed one that ends before it starts gets the snap length.
    fn tidy_times(&self, ev: &mut Event) {
        if ev.all_day {
            ev.start = ev.start.date().and_time(chrono::NaiveTime::MIN);
            ev.end = ev
                .end
                .date()
                .and_time(chrono::NaiveTime::MIN)
                .max(ev.start + Duration::days(1));
        } else if ev.end <= ev.start {
            ev.end = ev.start + Duration::minutes(self.prefs.snap_min);
        }
    }

    /// Copies of `ev` on each day of `days`, each with its own id.
    fn copies_of(&mut self, ev: &Event, days: &[NaiveDate]) -> Vec<Event> {
        let day = ev.start.date();
        days.iter()
            .map(|d| {
                let mut copy = ev.clone();
                copy.id = self.new_id();
                (copy.start, copy.end) = (ev.start + (*d - day), ev.end + (*d - day));
                copy
            })
            .collect()
    }

    fn create_event(&mut self, request: EventRequest) -> Result<Outcome, Refusal> {
        if request.end < request.start {
            return Err(Refusal::InvalidTime);
        }
        let calendar = request.calendar.unwrap_or_else(|| self.default_calendar());
        if !self.calendar(calendar).is_some_and(|c| c.writable()) {
            return Err(Refusal::InvalidCalendar);
        }
        let event = Event {
            id: self.new_id(),
            title: request.title,
            start: request.start,
            end: request.end,
            all_day: request.all_day,
            calendar,
            notes: request.notes,
            ..Default::default()
        };
        self.run(
            Command::AddEvent {
                event,
                repeat: Repeat::None,
                ends: Ends::Never,
            },
            request.start,
        )
    }

    fn create_task(
        &mut self,
        request: TaskRequest,
        now: NaiveDateTime,
    ) -> Result<Outcome, Refusal> {
        if request.duration_min.is_some_and(|minutes| minutes <= 0)
            || (request.start.is_none() && request.end.is_some())
        {
            return Err(Refusal::InvalidTime);
        }
        if request.priority > 9 {
            return Err(Refusal::InvalidPriority);
        }
        if request
            .tags
            .iter()
            .any(|tag| tag.trim().is_empty() || tag.contains(char::is_whitespace))
        {
            return Err(Refusal::InvalidTag);
        }
        let list = request.list.unwrap_or_else(|| self.default_list());
        if list != 0 && !self.lists.iter().any(|l| l.id == list && !l.read_only) {
            return Err(Refusal::InvalidList);
        }
        let Some(start) = request.start else {
            let id = self.new_id();
            let task = Task {
                id,
                title: request.title,
                notes: request.notes,
                due: request.due,
                earliest: request.earliest,
                priority: request.priority,
                tags: request.tags,
                list,
                duration_min: request.duration_min,
                ..Default::default()
            };
            self.run(Command::SaveTask { task }, now)?;
            return Ok(Outcome::TaskAdded {
                task: id,
                event: None,
            });
        };
        let end = request.end.unwrap_or_else(|| {
            start + Duration::minutes(request.duration_min.unwrap_or(self.prefs.snap_min))
        });
        if end < start {
            return Err(Refusal::InvalidTime);
        }
        let event = Event {
            id: self.new_id(),
            title: request.title,
            start,
            end,
            notes: request.notes,
            ..Default::default()
        };
        let result = self.run(
            Command::AddTaskBlock {
                event,
                task: Task {
                    list,
                    due: request.due,
                    earliest: request.earliest,
                    priority: request.priority,
                    tags: request.tags,
                    duration_min: request.duration_min,
                    ..Default::default()
                },
                due: request.due,
                repeat: Repeat::None,
                ends: Ends::Never,
            },
            start,
        )?;
        let event = match result {
            Outcome::TaskScheduled { event, .. } => event,
            _ => unreachable!("AddTaskBlock always schedules one task"),
        };
        let task = self.event(event).and_then(|e| e.task_id).unwrap();
        Ok(Outcome::TaskAdded {
            task,
            event: Some(event),
        })
    }

    fn add_event(&mut self, mut ev: Event, repeat: Repeat, ends: Ends) -> Outcome {
        if ev.end <= ev.start {
            ev.end = ev.start + Duration::minutes(self.prefs.snap_min);
        }
        // a repeating event is laid out as one event per time, so each
        // can be moved or removed alone and all of them sync like any other
        let times = repeat.times_after(ev.start.date(), ends);
        if !times.is_empty() {
            ev.series = Some(self.new_id());
        }
        let copies = self.copies_of(&ev, &times);
        self.events.extend(copies);
        let event = ev.id;
        self.events.push(ev);
        Outcome::EventsAdded {
            event,
            count: times.len() + 1,
        }
    }

    fn add_task_block(
        &mut self,
        mut ev: Event,
        task: Task,
        due: Option<NaiveDate>,
        repeat: Repeat,
        ends: Ends,
    ) -> Outcome {
        if ev.end <= ev.start {
            ev.end = ev.start + Duration::minutes(self.prefs.snap_min);
        }
        let day = ev.start.date();
        // a task always has a name to show in the lists
        if ev.title.trim().is_empty() {
            ev.title = tr("New task").into();
        }
        let task_id = self.new_id();
        // the block goes where task sessions go, and the colour picked is
        // the task's, so its other blocks share it
        ev.calendar = self.task_calendar();
        let color = ev.color.take().or(task.color);
        let mut task = Task {
            id: task_id,
            color,
            title: ev.title.clone(),
            notes: ev.notes.clone(),
            place: ev.place.clone(),
            duration_min: Some(ev.minutes()),
            repeat,
            repeat_end: if repeat == Repeat::None {
                Ends::Never
            } else {
                ends
            },
            ..task
        };
        task.choose_due(due);
        // a repeat counts from the due date: without one, the block's day
        if due.is_none() && repeat != Repeat::None {
            task.due_from_scheduling(day);
        }
        self.tasks.insert(0, task);
        ev.task_id = Some(task_id);
        let event = ev.id;
        self.events.push(ev);
        let ask_due = self.after_task_scheduled(task_id, day);
        Outcome::TaskScheduled { event, ask_due }
    }

    fn save_event(
        &mut self,
        mut ev: Event,
        edited: Option<Task>,
        repeat: Repeat,
        ends: Ends,
        scope: Option<SeriesScope>,
        base: Option<Event>,
    ) -> Outcome {
        let id = ev.id;
        if self.locked(&ev).is_some() {
            // only the side notes and the buffer are its own here
            let Some(e) = self
                .event_mut(id)
                .filter(|e| e.side_notes != ev.side_notes || e.buffer != ev.buffer)
            else {
                return Outcome::Unchanged;
            };
            e.side_notes = ev.side_notes;
            e.buffer = ev.buffer;
            return Outcome::SideNotesSaved;
        }
        // an edit of one of a repeat's events can go to the others; a new
        // repeat set on it makes a repeat of its own
        let series =
            repeat == Repeat::None && self.event(id).is_some() && self.series_others(id) > 0;
        let base = base.or_else(|| self.event(id).cloned());
        // a repeat is laid out as copies of the event, until it ends
        let times = if repeat != Repeat::None && ev.task_id.is_none() {
            repeat.times_after(ev.start.date(), ends)
        } else {
            vec![]
        };
        self.tidy_times(&mut ev);
        // a new task made from the calendar is kept now
        if let (Some(tid), Some(new)) = (ev.task_id, edited.as_ref()) {
            if self.task(tid).is_none() {
                if ev.title.trim().is_empty() {
                    ev.title = tr("New task").into();
                }
                let duration_min = new.duration_min.or(Some(ev.minutes()));
                let mut new = Task {
                    title: ev.title.clone(),
                    notes: ev.notes.clone(),
                    duration_min,
                    ..new.clone()
                };
                new.own_new_due();
                self.tasks.insert(0, new);
            }
        }
        // a block's name and note are its task's, and so its other blocks'
        if let Some(t) = ev.task_id.and_then(|t| self.task_mut(t)) {
            if let Some(mut n) = edited {
                (n.title, n.notes) = (t.title.clone(), t.notes.clone());
                t.take_edits(n);
            }
            if !ev.title.trim().is_empty() {
                t.title = ev.title.clone();
            }
            t.notes = ev.notes.clone();
        }
        if let (Some(scope), Some(base)) = (scope.filter(|_| series), base.as_ref()) {
            self.save_to_series(base, &ev, scope);
        }
        // the copies and the event share a repeat of their own
        if !times.is_empty() {
            ev.series = Some(self.new_id());
        }
        let mut copies = self.copies_of(&ev, &times);
        for c in &mut copies {
            c.detach();
            c.skipped = false;
        }
        self.events.extend(copies);
        let sched = ev.task_id.map(|t| (t, ev.start.date()));
        match self.event_mut(id) {
            Some(slot) => {
                if !times.is_empty() {
                    slot.series = ev.series;
                }
                slot.take_edits(ev);
            }
            None => self.events.push(ev),
        }
        let ask_due = sched.and_then(|(t, day)| {
            self.sync_blocks(t);
            self.after_task_scheduled(t, day)
        });
        Outcome::EventSaved {
            event: id,
            copies: times.len(),
            ask_due,
        }
    }

    fn save_frame(&mut self, mut f: Frame) -> Result<Outcome, Refusal> {
        if f.days == 0 {
            return Err(Refusal::NoDays);
        }
        if f.name.trim().is_empty() {
            f.name = tr("Frame").into();
        }
        // never a subscribed calendar
        if self.calendar(f.calendar).is_none_or(|c| !c.is_local()) {
            f.calendar = self.first_own_calendar();
        }
        let frame = f.id;
        match self.frame_mut(frame) {
            Some(old) => *old = f,
            None => self.frames.push(f),
        }
        Ok(Outcome::FrameSaved { frame })
    }

    /// A task's session that is on the calendar.
    fn session(&self, id: u64) -> Result<Event, Refusal> {
        self.event(id)
            .filter(|e| e.task_id.is_some())
            .cloned()
            .ok_or(Refusal::NotFound)
    }

    fn free_slot_for(&self, e: &Event, from: NaiveDateTime, mins: i64) -> Option<NaiveDateTime> {
        self.next_free_slot(from, mins, e.task_id.and_then(|t| self.task(t)))
    }

    fn move_session(&mut self, id: u64, start: NaiveDateTime) -> Result<Outcome, Refusal> {
        let e = self.session(id)?;
        self.refuse_locked(&e)?;
        if e.start == start {
            return Ok(Outcome::Unchanged);
        }
        if let Some(x) = self.event_mut(id) {
            (x.start, x.end) = (start, start + (e.end - e.start));
        }
        let ask_due = e
            .task_id
            .and_then(|t| self.after_task_scheduled(t, start.date()));
        Ok(Outcome::SessionMoved { start, ask_due })
    }

    fn reschedule_session(&mut self, id: u64, now: NaiveDateTime) -> Result<Outcome, Refusal> {
        let e = self.session(id)?;
        // the session's own time counts as free while looking
        let at = self
            .events
            .iter()
            .position(|x| x.id == id)
            .ok_or(Refusal::NotFound)?;
        self.events.remove(at);
        match self.free_slot_for(&e, now.max(e.end), e.minutes()) {
            Some(start) => {
                let mut moved = e.clone();
                moved.start = start;
                moved.end = start + Duration::minutes(e.minutes());
                self.events.push(moved);
                Ok(Outcome::SessionMoved {
                    start,
                    ask_due: None,
                })
            }
            None => {
                self.events.insert(at, e);
                Err(Refusal::NoFreeTime)
            }
        }
    }

    fn follow_up(&mut self, id: u64, now: NaiveDateTime) -> Result<Outcome, Refusal> {
        let e = self.session(id)?;
        let start = self
            .free_slot_for(&e, now.max(e.end), e.minutes())
            .ok_or(Refusal::NoFreeTime)?;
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
