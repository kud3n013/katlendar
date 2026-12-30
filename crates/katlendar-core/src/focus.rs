//! The focus timer: work and breaks in turns, for as long as the time
//! planned for a task lasts.
//!
//! Nothing here ticks. What is kept ([`Focus`], in data.json) says when the
//! part that runs began and how long it is; [`Data::focus_settle`] walks
//! from there to `now` and says what happened on the way. So the timer is
//! right after sleep, a restart or a slow frame, and a reader without a
//! window works out the same state as the window.
//!
//! Its moments are in UTC, and the blocks' local times are turned into UTC
//! with the time zone, so 25 minutes stay 25 minutes over the change to
//! summer time. The functions ending in `_in` take the zone; the others use
//! this computer's.

use crate::api::Refusal;
use crate::model::*;
use crate::strings::{tr, trf};
use chrono::{DateTime, Duration, Local, LocalResult, NaiveDateTime, TimeZone, Utc};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub mod wait;

/// A timer that starts at most this late starts from its block's beginning;
/// later (Katlendar was opened in the middle of the block), from now.
const ON_TIME: Duration = Duration::minutes(2);
/// A timer started by hand outside any block ends after this long, so one
/// that was forgotten doesn't go on for days.
const LONGEST: Duration = Duration::hours(8);
/// Around a moment, how far a local time may be from it: more than any
/// change of the clocks. Only sorts out what is worth a closer look.
const NEAR: Duration = Duration::hours(4);

/// What is kept of the timer. An undo leaves it as it is, but for one that
/// takes back the tick that ended it ([`Data::focus_go_on`]).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Focus {
    /// goes up with every change, so a reader can wait for the next one
    pub rev: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub run: Option<Run>,
    /// blocks whose timer was stopped by hand, and when: it doesn't start
    /// by itself again, unless the block is moved to begin after that
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub stopped: BTreeMap<u64, DateTime<Utc>>,
    /// tasks whose timer never starts by itself
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub off: BTreeSet<u64>,
    /// seconds worked on each task, without the part that runs
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub worked: BTreeMap<u64, i64>,
    /// when the last timer ended: the next one begins no earlier, so no
    /// moment is counted twice
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ended: Option<DateTime<Utc>>,
    /// the timer that ended last, as it was, if ticking its task off ended
    /// it. Like the undo steps it is for, it is not saved.
    #[serde(skip)]
    ticked: Option<Run>,
}

/// A timer that is on, running or paused.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Run {
    pub task: u64,
    /// the block of the task it lasts as long as; None when it was started
    /// by hand at another time
    pub block: Option<u64>,
    pub part: Part,
    /// counts the work parts, from 1; a break belongs to the one before it
    pub round: u32,
    /// when this part began, later by as long as it was paused
    pub since: DateTime<Utc>,
    /// how long this part is, as the settings were when it began
    pub len_s: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paused: Option<DateTime<Utc>>,
    /// when the whole timer began
    pub started: DateTime<Utc>,
    /// it began in its block, and follows when the block's start moves;
    /// None for one that was started by hand before any block
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub with: Option<WithBlock>,
}

/// What it takes to begin a timer again at its block's new start.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct WithBlock {
    /// the block's start, as the timer knows it
    pub start: DateTime<Utc>,
    /// it begins no earlier: when it was started by hand or late, or when
    /// the timer before it ended
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub earliest: Option<DateTime<Utc>>,
    /// seconds it stood still since, less those of breaks that were skipped
    pub held_s: i64,
    /// seconds worked on the task before
    pub before_s: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Part {
    Work,
    Break,
}

/// What can be asked of the timer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum FocusAction {
    /// Starts it for a task, or for the one planned now. It takes over from
    /// another task's, and continues a paused one.
    Start {
        #[serde(default)]
        task: Option<u64>,
    },
    Pause,
    Continue,
    /// Ends the break and starts work.
    SkipBreak,
    Stop,
    /// Whether the timer starts by itself for this task.
    SetTask {
        task: u64,
        on: bool,
    },
}

/// Something the timer did, and when.
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    pub at: DateTime<Utc>,
    pub task: u64,
    pub title: String,
    pub what: What,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    /// Work began: the first round, or the next after a break.
    Work { round: u32, minutes: i64 },
    /// Work ended and a break began.
    Break { minutes: i64 },
    /// The timer ended.
    Ended(End),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    /// the planned time is over and the task is still open; `block` is the
    /// one that ended
    Over { block: Option<u64>, paused: bool },
    /// the task was ticked off
    Done,
    /// stopped by hand, or switched off
    Stopped,
    /// its block or task is gone from now
    Gone,
}

impl Change {
    /// The notification for it: a title and a line under it, which is empty
    /// where only the task's name would stand and `names` leaves names out.
    /// None for what the person did themself, or needs no word.
    pub fn notice(&self, names: bool) -> Option<(String, String)> {
        let title = if names {
            self.title.clone()
        } else {
            String::new()
        };
        Some(match self.what {
            What::Work { round: 1, minutes } if !names => (
                tr("Time for a planned task").into(),
                trf("Work for {}", &[&fmt_duration(minutes)]),
            ),
            What::Work { minutes, .. } if !names => (
                tr("Break is over").into(),
                trf("Work for {}", &[&fmt_duration(minutes)]),
            ),
            What::Work { round: 1, minutes } => (
                trf("Time for “{}”", &[&title]),
                trf("Work for {}", &[&fmt_duration(minutes)]),
            ),
            What::Work { minutes, .. } => (
                tr("Break is over").into(),
                trf("“{}” for {}", &[&title, &fmt_duration(minutes)]),
            ),
            What::Break { minutes } => {
                (trf("Take a break for {}", &[&fmt_duration(minutes)]), title)
            }
            What::Ended(End::Over { paused: false, .. }) => {
                (tr("The planned time is over").into(), title)
            }
            What::Ended(_) => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    #[default]
    Off,
    Work,
    Break,
}

/// The timer as a reader sees it at one moment.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FocusState {
    /// goes up with every change of the timer
    pub rev: u64,
    /// whether the timer is on in the settings
    pub enabled: bool,
    pub state: Phase,
    pub paused: bool,
    /// the task it runs for, with its name
    pub task: Option<u64>,
    pub title: Option<String>,
    /// the block on the calendar it lasts as long as
    pub block: Option<u64>,
    /// counts the work parts, from 1
    pub round: u32,
    /// when this part ends; none while it is paused
    pub until: Option<DateTime<Utc>>,
    /// seconds until this part ends, and how long all of it is
    pub left_s: i64,
    pub length_s: i64,
    /// when the block ends, and the timer with it
    pub ends: Option<DateTime<Utc>>,
    /// seconds worked on the task in all, and the minutes planned for it
    pub worked_s: i64,
    pub planned_min: Option<i64>,
}

impl FocusState {
    /// When it changes by itself next: this part ends, or a paused timer's
    /// block does.
    pub fn next(&self) -> Option<DateTime<Utc>> {
        self.until.or(self.ends)
    }

    /// The time left in this part: "18m", and seconds in the last minute.
    pub fn left(&self) -> String {
        if self.left_s < 60 {
            trf("{}s", &[&self.left_s])
        } else {
            fmt_duration((self.left_s + 59) / 60)
        }
    }

    /// One line on it, as the command line and the tray's icon say it.
    pub fn line(&self) -> String {
        let title = self.title.clone().unwrap_or_default();
        let left = self.left();
        match (self.state, self.paused) {
            (Phase::Off, _) => tr("The focus timer is not running").into(),
            (Phase::Work, false) => trf("Work · {} left · {}", &[&left, &title]),
            (Phase::Break, false) => trf("Break · {} left · {}", &[&left, &title]),
            (_, true) => trf("Paused · {} left · {}", &[&left, &title]),
        }
    }
}

/// A local time as a moment. One that comes twice, when the clocks go back,
/// is the first; one that is left out, when they go forward, is the moment
/// they do.
fn moment<Z: TimeZone>(zone: &Z, t: NaiveDateTime) -> DateTime<Utc> {
    let read = |t: NaiveDateTime| match zone.from_local_datetime(&t) {
        LocalResult::Single(m) | LocalResult::Ambiguous(m, _) => Some(m.with_timezone(&Utc)),
        LocalResult::None => None,
    };
    (0..=180)
        .find_map(|m| read(t + Duration::minutes(m)))
        .unwrap_or_else(|| t.and_utc())
}

/// The moment a caller means by the local time `now`. In the hour that comes
/// twice only the clock can tell which one it is.
pub fn instant(now: NaiveDateTime) -> DateTime<Utc> {
    match Local.from_local_datetime(&now) {
        LocalResult::Ambiguous(a, b) => {
            let clock = Utc::now();
            let (a, b) = (a.with_timezone(&Utc), b.with_timezone(&Utc));
            if (a - clock).abs() <= (b - clock).abs() {
                a
            } else {
                b
            }
        }
        _ => moment(&Local, now),
    }
}

/// A task's block, with its times as moments.
#[derive(Clone, Copy, Debug)]
struct Block {
    id: u64,
    task: u64,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
}

impl Focus {
    /// Nothing was ever timed, so there is nothing to save.
    pub fn is_new(&self) -> bool {
        *self == Focus::default()
    }

    /// Gives what is kept of one task to another that takes its place. Both
    /// may have been worked on: only one timer runs at a time, so no moment
    /// is in both sums. One that runs goes on.
    pub(crate) fn hand(&mut self, from: u64, to: u64) {
        let worked = self.worked.remove(&from);
        if let Some(s) = worked {
            *self.worked.entry(to).or_default() += s;
        }
        let off = self.off.remove(&from);
        if off {
            self.off.insert(to);
        }
        if let Some(r) = self.ticked.as_mut().filter(|r| r.task == from) {
            r.task = to;
        }
        let run = self.run.as_mut().filter(|r| r.task == from);
        let runs = run.is_some();
        if let Some(r) = run {
            r.task = to;
            let sum = self.worked.get(&to).copied().unwrap_or(0) - worked.unwrap_or(0);
            r.add_before(sum);
        } else if let Some(r) = self.run.as_mut().filter(|r| r.task == to) {
            r.add_before(worked.unwrap_or(0));
        }
        if worked.is_some() || off || runs {
            self.rev += 1;
        }
    }

    /// Whether anything is kept of a task: time worked, a timer that is on,
    /// or that none starts by itself.
    pub(crate) fn holds(&self, task: u64) -> bool {
        self.worked.contains_key(&task)
            || self.off.contains(&task)
            || self.run.as_ref().is_some_and(|r| r.task == task)
    }

    /// Forgets the tasks and blocks that are gone, but not a task that may
    /// turn up in another list.
    pub fn prune(&mut self, tasks: &[Task], events: &[Event], dropped: &[DroppedTask]) {
        if self.off.is_empty() && self.worked.is_empty() && self.stopped.is_empty() {
            return;
        }
        let waiting = dropped.iter().map(|d| d.id);
        let tasks: BTreeSet<u64> = tasks.iter().map(|t| t.id).chain(waiting).collect();
        let events: BTreeSet<u64> = events.iter().map(|e| e.id).collect();
        self.off.retain(|id| tasks.contains(id));
        self.worked.retain(|id, _| tasks.contains(id));
        self.stopped.retain(|id, _| events.contains(id));
    }

    /// Whether the block's timer was stopped by hand.
    fn was_stopped(&self, b: &Block) -> bool {
        self.stopped.get(&b.id).is_some_and(|at| b.start <= *at)
    }
}

impl Run {
    fn part_end(&self) -> DateTime<Utc> {
        self.since + Duration::seconds(self.len_s)
    }

    /// It stood still for that long, or skipped it if it is negative.
    fn hold(&mut self, time: Duration) {
        if let Some(w) = &mut self.with {
            w.held_s += time.num_seconds();
        }
    }

    /// Another task's time worked came to this one's.
    fn add_before(&mut self, seconds: i64) {
        if let Some(w) = &mut self.with {
            w.before_s += seconds;
        }
    }

    /// Seconds worked in this part, up to `now`.
    fn worked_s(&self, now: DateTime<Utc>) -> i64 {
        if self.part != Part::Work {
            return 0;
        }
        let end = self.paused.unwrap_or(now).min(self.part_end());
        (end - self.since).num_seconds().max(0)
    }
}

impl Data {
    /// Brings the timer to `now`: parts that ended give way to the next, a
    /// timer whose time is over ends, and with `start` one begins for a
    /// block that is on. Says what happened, in order. Only a caller that
    /// stays and saves passes `start`.
    pub fn focus_settle(&mut self, now: DateTime<Utc>, start: bool) -> Vec<Change> {
        self.focus_settle_in(now, &Local, start)
    }

    pub fn focus_settle_in<Z: TimeZone>(
        &mut self,
        now: DateTime<Utc>,
        zone: &Z,
        start: bool,
    ) -> Vec<Change> {
        let mut out = vec![];
        self.focus_adopt(now, zone);
        self.focus_follow(now, zone, &mut out);
        self.focus_walk(now, zone, &mut out);
        self.focus_check(now, zone, &mut out);
        if start {
            // the blocks that came after the one that ended, up to now
            while self.focus.run.is_none() {
                if !self.focus_begin(now, zone, &mut out) {
                    break;
                }
                self.focus_walk(now, zone, &mut out);
            }
        }
        out
    }

    /// The timer as it is at `now`. Changes nothing.
    pub fn focus_state(&self, now: DateTime<Utc>) -> FocusState {
        self.focus_state_in(now, &Local)
    }

    pub fn focus_state_in<Z: TimeZone>(&self, now: DateTime<Utc>, zone: &Z) -> FocusState {
        // a saved part may have ended since; only that needs a copy
        if self.focus_is_behind(now, zone) {
            let mut d = self.clone();
            d.focus_settle_in(now, zone, false);
            return d.focus_view(now, zone);
        }
        self.focus_view(now, zone)
    }

    /// When the timer changes by itself next: a part or block ends, or a
    /// block begins. None when nothing is coming.
    pub fn focus_next(&self, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
        self.focus_next_in(now, &Local)
    }

    pub fn focus_next_in<Z: TimeZone>(
        &self,
        now: DateTime<Utc>,
        zone: &Z,
    ) -> Option<DateTime<Utc>> {
        if let Some(r) = &self.focus.run {
            let end = self.focus_limit(r, zone);
            let mut next = if r.paused.is_some() {
                end
            } else {
                r.part_end().min(end)
            };
            if r.block.is_none() {
                let own = self.focus_coming(now, zone).filter(|b| b.task == r.task);
                next = own.map(|b| b.start).chain([next]).min()?;
            }
            return Some(next);
        }
        if !self.focus_auto() {
            return None;
        }
        self.focus_coming(now, zone)
            .filter(|b| !self.focus.off.contains(&b.task) && !self.focus.was_stopped(b))
            .map(|b| b.start)
            .min()
    }

    /// Whether the timer will start (or go on) by itself when this block
    /// begins, and so says that it does.
    pub fn focus_starts(&self, event: u64) -> bool {
        let Some(b) = self.event(event).and_then(|e| self.focus_block(e, &Local)) else {
            return false;
        };
        self.focus_auto()
            && !self.focus.off.contains(&b.task)
            && !self.focus.was_stopped(&b)
            && self
                .focus
                .run
                .as_ref()
                .is_none_or(|r| r.block == Some(b.id) || self.focus_limit(r, &Local) <= b.start)
    }

    /// Seconds worked on a task, with the part that runs.
    pub fn focus_worked_s(&self, task: u64, now: DateTime<Utc>) -> i64 {
        let kept = self.focus.worked.get(&task).copied().unwrap_or(0);
        let running = self
            .focus
            .run
            .as_ref()
            .filter(|r| r.task == task)
            .map_or(0, |r| r.worked_s(now));
        kept + running
    }

    /// Carries out what was asked of the timer. Asking for what already is
    /// changes nothing and is no refusal, so two callers can't trip over
    /// each other.
    pub fn focus_act(
        &mut self,
        action: FocusAction,
        now: DateTime<Utc>,
    ) -> Result<FocusState, Refusal> {
        self.focus_act_in(action, now, &Local)
    }

    pub fn focus_act_in<Z: TimeZone>(
        &mut self,
        action: FocusAction,
        now: DateTime<Utc>,
        zone: &Z,
    ) -> Result<FocusState, Refusal> {
        let before = self.focus.clone();
        self.focus_settle_in(now, zone, false);
        let done = match action {
            FocusAction::Start { task } => self.focus_start(task, now, zone),
            FocusAction::Pause => self.focus_pause(now),
            FocusAction::Continue => self.focus_continue(now),
            FocusAction::SkipBreak => self.focus_skip(now, zone),
            FocusAction::Stop => {
                self.focus_stop(now, zone);
                Ok(())
            }
            FocusAction::SetTask { task, on } => self.focus_set_task(task, on, now, zone),
        };
        if let Err(why) = done {
            // a refused command leaves the data as it was
            self.focus = before;
            return Err(why);
        }
        Ok(self.focus_view(now, zone))
    }

    /// Whether the last timer ended because its task was ticked off, and it
    /// still is.
    pub fn focus_ticked(&self) -> bool {
        let r = self.focus.ticked.as_ref();
        r.is_some_and(|r| self.task(r.task).is_some_and(|t| t.done))
    }

    /// The tick that ended the timer was undone: it goes on in the same
    /// round, with as much left as it had. The time in between is no work.
    /// Once its block is over there is nothing to go on with.
    pub fn focus_go_on(&mut self, now: DateTime<Utc>) {
        self.focus_go_on_in(now, &Local);
    }

    pub fn focus_go_on_in<Z: TimeZone>(&mut self, now: DateTime<Utc>, zone: &Z) {
        let (Some(mut r), Some(at)) = (self.focus.ticked.take(), self.focus.ended) else {
            return;
        };
        let open = self.task(r.task).is_some_and(|t| !t.done);
        if !open || !self.prefs.focus_timer || self.focus.run.is_some() {
            return;
        }
        // the part that ran was added to the time worked, and runs again
        let ran = r.worked_s(at);
        let gap = (now - at).max(Duration::zero());
        r.since += gap;
        r.hold(gap);
        r.paused = r.paused.map(|p| p + gap);
        if self.focus_limit(&r, zone) <= now {
            return;
        }
        if let Some(s) = self.focus.worked.get_mut(&r.task) {
            *s = (*s - ran).max(0);
        }
        self.focus.run = Some(r);
        self.focus.rev += 1;
    }

    fn focus_auto(&self) -> bool {
        self.prefs.focus_timer && self.prefs.focus_auto
    }

    /// The event as a block the timer can run for: an open task's, with a
    /// time of day and not skipped.
    fn focus_block<Z: TimeZone>(&self, e: &Event, zone: &Z) -> Option<Block> {
        let task = e.task_id.filter(|_| !e.all_day && !e.skipped)?;
        self.task(task).filter(|t| !t.done)?;
        Some(Block {
            id: e.id,
            task,
            start: moment(zone, e.start),
            end: moment(zone, e.end),
        })
    }

    /// The blocks that begin after `now`, or are on.
    fn focus_open_blocks<'a, Z: TimeZone>(
        &'a self,
        now: DateTime<Utc>,
        zone: &'a Z,
    ) -> impl Iterator<Item = Block> + 'a {
        let local = now.with_timezone(zone).naive_local();
        self.events
            .iter()
            .filter(move |e| e.task_id.is_some() && e.end + NEAR > local)
            .filter_map(move |e| self.focus_block(e, zone))
            .filter(move |b| b.end > now)
    }

    fn focus_coming<'a, Z: TimeZone>(
        &'a self,
        now: DateTime<Utc>,
        zone: &'a Z,
    ) -> impl Iterator<Item = Block> + 'a {
        self.focus_open_blocks(now, zone)
            .filter(move |b| b.start > now)
    }

    /// The blocks that are on at `now`, the one whose turn it is first.
    fn focus_blocks_on<Z: TimeZone>(&self, now: DateTime<Utc>, zone: &Z) -> Vec<Block> {
        let mut on: Vec<Block> = self
            .focus_open_blocks(now, zone)
            .filter(|b| b.start <= now)
            .collect();
        let rank = |b: &Block| self.task(b.task).map_or(10, |t| t.rank());
        on.sort_by_key(|b| (b.start, rank(b), b.id));
        on
    }

    /// When a timer ends at the latest: with its block, or after
    /// [`LONGEST`]. A block cut to end before this part began ends it there.
    fn focus_limit<Z: TimeZone>(&self, r: &Run, zone: &Z) -> DateTime<Utc> {
        match r.block.and_then(|id| self.event(id)) {
            Some(e) => moment(zone, e.end).max(r.since.min(r.paused.unwrap_or(r.since))),
            None => r.started + LONGEST,
        }
    }

    /// Whether what is kept is not yet what it is at `now`.
    fn focus_is_behind<Z: TimeZone>(&self, now: DateTime<Utc>, zone: &Z) -> bool {
        self.focus.run.as_ref().is_some_and(|r| {
            let end = self.focus_limit(r, zone);
            now >= end
                || (r.paused.is_none() && now >= r.part_end())
                || (r.block.is_none()
                    && self
                        .focus_blocks_on(now, zone)
                        .iter()
                        .any(|b| b.task == r.task))
                || self.focus_lost(r, now, zone).is_some()
                || self.focus_moved(r, now, zone).is_some()
        })
    }

    /// The name of the timer's task, also while a sync looks for it in the
    /// account's other lists.
    fn focus_title(&self, task: u64) -> Option<String> {
        let here = self.task(task).map(|t| &t.title);
        here.or_else(|| self.looked_for(task).map(|d| &d.title))
            .cloned()
    }

    /// Why a timer can't go on, if it can't. While its task is looked for it
    /// can.
    fn focus_lost<Z: TimeZone>(&self, r: &Run, now: DateTime<Utc>, zone: &Z) -> Option<End> {
        if !self.prefs.focus_timer {
            return Some(End::Stopped);
        }
        match self.task(r.task) {
            None if self.looked_for(r.task).is_none() => return Some(End::Gone),
            Some(t) if t.done => return Some(End::Done),
            _ => {}
        }
        let block = self.event(r.block?).filter(|e| {
            e.task_id == Some(r.task) && !e.all_day && !e.skipped && moment(zone, e.start) <= now
        });
        block.is_none().then_some(End::Gone)
    }

    /// A timer started by hand joins its task's block once that is on.
    fn focus_adopt<Z: TimeZone>(&mut self, now: DateTime<Utc>, zone: &Z) {
        let Some(task) = self
            .focus
            .run
            .as_ref()
            .filter(|r| r.block.is_none())
            .map(|r| r.task)
        else {
            return;
        };
        let on = self.focus_blocks_on(now, zone);
        if let Some(b) = on.iter().find(|b| b.task == task) {
            self.focus.stopped.remove(&b.id);
            if let Some(r) = &mut self.focus.run {
                r.block = Some(b.id);
            }
            self.focus.rev += 1;
        }
    }

    /// The new start of the block a timer began with, if it was moved and
    /// the block is still on.
    fn focus_moved<Z: TimeZone>(
        &self,
        r: &Run,
        now: DateTime<Utc>,
        zone: &Z,
    ) -> Option<DateTime<Utc>> {
        let known = r.with?.start;
        let e = self.event(r.block?)?;
        let b = self.focus_block(e, zone).filter(|b| b.task == r.task)?;
        (b.start != known && b.start <= now && now < b.end).then_some(b.start)
    }

    /// A timer that began in its block begins with it again when the
    /// block's start was moved: the rounds and the time worked are what they
    /// would be, had the block been there from the first. Pauses and skipped
    /// breaks still count.
    fn focus_follow<Z: TimeZone>(&mut self, now: DateTime<Utc>, zone: &Z, out: &mut Vec<Change>) {
        let Some(old) = self.focus.run.clone() else {
            return;
        };
        let (Some(start), Some(with)) = (self.focus_moved(&old, now, zone), old.with) else {
            return;
        };
        // a paused timer stands where it was paused
        let upto = old.paused.unwrap_or(now);
        let first = with.earliest.map_or(start, |e| e.max(start));
        let since = (first + Duration::seconds(with.held_s)).min(upto);
        if with.before_s > 0 {
            self.focus.worked.insert(old.task, with.before_s);
        } else {
            self.focus.worked.remove(&old.task);
        }
        self.focus.run = Some(Run {
            part: Part::Work,
            round: 1,
            since,
            len_s: self.prefs.focus_minutes(Part::Work) * 60,
            paused: None,
            started: first,
            with: Some(WithBlock {
                start,
                held_s: (since - first).num_seconds(),
                ..with
            }),
            ..old
        });
        self.focus.rev += 1;
        self.focus_walk(upto, zone, out);
        if let Some(r) = &mut self.focus.run {
            r.paused = old.paused;
        }
    }

    /// Goes from part to part up to `now`, each beginning when the one
    /// before it ended.
    fn focus_walk<Z: TimeZone>(&mut self, now: DateTime<Utc>, zone: &Z, out: &mut Vec<Change>) {
        while let Some(r) = self.focus.run.clone() {
            let limit = self.focus_limit(&r, zone);
            let paused = r.paused.is_some();
            let at = if paused {
                limit
            } else {
                r.part_end().min(limit)
            };
            if now < at {
                return;
            }
            if at == limit {
                let done = self.task(r.task).is_some_and(|t| t.done);
                let end = if done {
                    End::Done
                } else {
                    End::Over {
                        block: r.block,
                        paused,
                    }
                };
                self.focus_end(at, end, out);
                return;
            }
            self.focus_next_part(&r, at, zone, out);
        }
    }

    fn focus_next_part<Z: TimeZone>(
        &mut self,
        r: &Run,
        at: DateTime<Utc>,
        zone: &Z,
        out: &mut Vec<Change>,
    ) {
        self.focus_note_work(at);
        let (part, round) = match r.part {
            Part::Work => (Part::Break, r.round),
            Part::Break => (Part::Work, r.round + 1),
        };
        let next = Run {
            part,
            round,
            since: at,
            len_s: self.prefs.focus_minutes(part) * 60,
            paused: None,
            ..r.clone()
        };
        let minutes = self.focus_part_minutes(&next, zone);
        self.focus.run = Some(next);
        let what = match part {
            Part::Work => What::Work { round, minutes },
            Part::Break => What::Break { minutes },
        };
        self.focus_changed(at, r.task, what, out);
    }

    /// Ends a timer that can't go on.
    fn focus_check<Z: TimeZone>(&mut self, now: DateTime<Utc>, zone: &Z, out: &mut Vec<Change>) {
        let lost = self
            .focus
            .run
            .as_ref()
            .and_then(|r| self.focus_lost(r, now, zone));
        if let Some(end) = lost {
            self.focus_end(now, end, out);
        }
    }

    /// Starts the timer of the block whose turn it is.
    fn focus_begin<Z: TimeZone>(
        &mut self,
        now: DateTime<Utc>,
        zone: &Z,
        out: &mut Vec<Change>,
    ) -> bool {
        if !self.focus_auto() {
            return false;
        }
        let on = self.focus_blocks_on(now, zone);
        let Some(b) = on
            .iter()
            .find(|b| !self.focus.off.contains(&b.task) && !self.focus.was_stopped(b))
        else {
            return false;
        };
        // a clock that was set back leaves an end that is still to come
        let ended = self.focus.ended.filter(|e| *e <= now);
        let due = ended.map_or(b.start, |e| e.max(b.start));
        let at = if now - due <= ON_TIME { due } else { now };
        let earliest = if at == b.start { ended } else { Some(at) };
        self.focus_run(b.task, Some((*b, earliest)), at, zone, out);
        true
    }

    /// How many minutes a part gets: its length, or what is left of the
    /// block.
    fn focus_part_minutes<Z: TimeZone>(&self, r: &Run, zone: &Z) -> i64 {
        let end = r.part_end().min(self.focus_limit(r, zone));
        ((end - r.since).num_seconds() + 59) / 60
    }

    /// Starts a timer, in a block or without one; in a block it may be moved
    /// to begin earlier, but not before the moment given with it.
    fn focus_run<Z: TimeZone>(
        &mut self,
        task: u64,
        block: Option<(Block, Option<DateTime<Utc>>)>,
        at: DateTime<Utc>,
        zone: &Z,
        out: &mut Vec<Change>,
    ) {
        let run = Run {
            task,
            block: block.map(|(b, _)| b.id),
            part: Part::Work,
            round: 1,
            since: at,
            len_s: self.prefs.focus_minutes(Part::Work) * 60,
            paused: None,
            started: at,
            with: block.map(|(b, earliest)| WithBlock {
                start: b.start,
                earliest,
                held_s: 0,
                before_s: self.focus.worked.get(&task).copied().unwrap_or(0),
            }),
        };
        let minutes = self.focus_part_minutes(&run, zone);
        self.focus.run = Some(run);
        self.focus.ticked = None;
        self.focus_changed(at, task, What::Work { round: 1, minutes }, out);
    }

    fn focus_end(&mut self, at: DateTime<Utc>, end: End, out: &mut Vec<Change>) {
        self.focus_note_work(at);
        if let Some(r) = self.focus.run.take() {
            let task = r.task;
            self.focus.ended = Some(at);
            self.focus.ticked = Some(r).filter(|_| end == End::Done);
            self.focus_changed(at, task, What::Ended(end), out);
        }
    }

    fn focus_changed(&mut self, at: DateTime<Utc>, task: u64, what: What, out: &mut Vec<Change>) {
        self.focus.rev += 1;
        let title = self.focus_title(task).unwrap_or_default();
        out.push(Change {
            at,
            task,
            title,
            what,
        });
    }

    /// Adds the part that runs to the time worked, up to `at`.
    fn focus_note_work(&mut self, at: DateTime<Utc>) {
        let Some(task) = self.focus.run.as_ref().map(|r| r.task) else {
            return;
        };
        let worked = self.focus_worked_s(task, at);
        if worked > 0 {
            self.focus.worked.insert(task, worked);
        }
    }

    fn focus_start<Z: TimeZone>(
        &mut self,
        task: Option<u64>,
        now: DateTime<Utc>,
        zone: &Z,
    ) -> Result<(), Refusal> {
        if !self.prefs.focus_timer {
            return Err(Refusal::FocusOff);
        }
        let on = self.focus_blocks_on(now, zone);
        let running = self.focus.run.as_ref().map(|r| r.task);
        let task = task
            .or(running)
            .or(on.first().map(|b| b.task))
            .ok_or(Refusal::NothingPlannedNow)?;
        if running == Some(task) {
            return self.focus_continue(now);
        }
        let t = self.task(task).ok_or(Refusal::NotFound)?;
        if t.done {
            return Err(Refusal::TaskDone);
        }
        let mut out = vec![];
        if let Some(block) = self.focus.run.as_ref().and_then(|r| r.block) {
            self.focus.stopped.insert(block, now);
        }
        self.focus_end(now, End::Stopped, &mut out);
        let block = on.iter().find(|b| b.task == task).map(|b| (*b, Some(now)));
        if let Some((b, _)) = &block {
            self.focus.stopped.remove(&b.id);
        }
        self.focus_run(task, block, now, zone, &mut out);
        Ok(())
    }

    fn focus_pause(&mut self, now: DateTime<Utc>) -> Result<(), Refusal> {
        let r = self.focus.run.as_mut().ok_or(Refusal::NoTimer)?;
        if r.paused.is_none() {
            r.paused = Some(now);
            self.focus.rev += 1;
        }
        Ok(())
    }

    fn focus_continue(&mut self, now: DateTime<Utc>) -> Result<(), Refusal> {
        let r = self.focus.run.as_mut().ok_or(Refusal::NoTimer)?;
        if let Some(at) = r.paused.take() {
            let stood = (now - at).max(Duration::zero());
            r.since += stood;
            r.hold(stood);
            self.focus.rev += 1;
        }
        Ok(())
    }

    /// Only a break: a click just as the break ends by itself, or a second
    /// caller, would otherwise cut the work that began short.
    fn focus_skip<Z: TimeZone>(&mut self, now: DateTime<Utc>, zone: &Z) -> Result<(), Refusal> {
        let mut r = self.focus.run.clone().ok_or(Refusal::NoTimer)?;
        if r.part != Part::Break {
            return Err(Refusal::NoBreak);
        }
        // what was left of it is skipped; paused, it also stood still
        r.hold(now - r.part_end());
        self.focus_next_part(&r, now, zone, &mut vec![]);
        Ok(())
    }

    fn focus_stop<Z: TimeZone>(&mut self, now: DateTime<Utc>, zone: &Z) {
        let Some(run) = &self.focus.run else {
            return;
        };
        // its own, also while its task is looked for, and every block that is
        // on, so that no other one starts in its place
        if let Some(b) = run.block {
            self.focus.stopped.insert(b, now);
        }
        for b in self.focus_blocks_on(now, zone) {
            self.focus.stopped.insert(b.id, now);
        }
        self.focus_end(now, End::Stopped, &mut vec![]);
    }

    fn focus_set_task<Z: TimeZone>(
        &mut self,
        task: u64,
        on: bool,
        now: DateTime<Utc>,
        zone: &Z,
    ) -> Result<(), Refusal> {
        if self.task(task).is_none() && self.looked_for(task).is_none() {
            return Err(Refusal::NotFound);
        }
        let changed = if on {
            self.focus.off.remove(&task)
        } else {
            self.focus.off.insert(task)
        };
        if !changed {
            return Ok(());
        }
        self.focus.rev += 1;
        if on {
            // a block that is on gets its timer again
            for b in self.focus_blocks_on(now, zone) {
                if b.task == task {
                    self.focus.stopped.remove(&b.id);
                }
            }
        } else if self.focus.run.as_ref().is_some_and(|r| r.task == task) {
            self.focus_end(now, End::Stopped, &mut vec![]);
        }
        Ok(())
    }

    fn focus_view<Z: TimeZone>(&self, now: DateTime<Utc>, zone: &Z) -> FocusState {
        let state = FocusState {
            rev: self.focus.rev,
            enabled: self.prefs.focus_timer,
            ..Default::default()
        };
        let Some(r) = &self.focus.run else {
            return state;
        };
        let limit = self.focus_limit(r, zone);
        let end = r.part_end().min(limit);
        // a paused part has as much left as when it was paused, but no more
        // than the block has
        let left = match r.paused {
            Some(at) => (r.part_end() - at).min(limit - now),
            None => end - now,
        };
        let task = self.task(r.task);
        let block = r.block.and_then(|b| self.event(b));
        FocusState {
            state: match r.part {
                Part::Work => Phase::Work,
                Part::Break => Phase::Break,
            },
            paused: r.paused.is_some(),
            task: Some(r.task),
            title: self.focus_title(r.task),
            block: r.block,
            round: r.round,
            until: r.paused.is_none().then_some(end),
            // a part with half a second left has not ended yet
            left_s: (left.num_milliseconds().max(0) + 999) / 1000,
            length_s: (end - r.since).num_seconds().clamp(0, r.len_s),
            ends: block.map(|_| limit),
            worked_s: self.focus_worked_s(r.task, now),
            planned_min: task
                .and_then(|t| t.duration_min)
                .or(block.map(|e| e.minutes())),
            ..state
        }
    }
}

#[cfg(test)]
mod tests;
