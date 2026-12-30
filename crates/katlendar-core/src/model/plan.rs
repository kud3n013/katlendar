//! The simple task planner: finding free time and fitting tasks into it.

use super::*;
use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime, Timelike, Weekday};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

impl Data {
    /// Free gaps inside working hours of one day, from `from` on.
    pub(super) fn free_gaps(
        &self,
        day: NaiveDate,
        from: NaiveDateTime,
    ) -> Vec<(NaiveDateTime, NaiveDateTime)> {
        if matches!(day.weekday(), Weekday::Sat | Weekday::Sun) {
            return vec![];
        }
        let midnight = day.and_hms_opt(0, 0, 0).unwrap();
        let ws = (midnight + Duration::minutes(WORK_START_MIN)).max(from);
        let we = midnight + Duration::minutes(WORK_END_MIN);
        self.free_gaps_in(ws, we)
    }

    /// Stretches of [a, b) not covered by any timed event, on any calendar.
    /// Frames are not events and never count as busy, nor do skipped events.
    pub(super) fn free_gaps_in(
        &self,
        a: NaiveDateTime,
        b: NaiveDateTime,
    ) -> Vec<(NaiveDateTime, NaiveDateTime)> {
        if a >= b {
            return vec![];
        }
        let mut busy: Vec<(NaiveDateTime, NaiveDateTime)> = self
            .events
            .iter()
            .filter(|e| !e.all_day && !e.skipped && e.start < b && e.end > a)
            .map(|e| (e.start, e.end))
            .collect();
        busy.sort();
        let mut gaps = vec![];
        let mut cur = a;
        for (s, e) in busy {
            if s > cur {
                gaps.push((cur, s));
            }
            cur = cur.max(e);
        }
        if cur < b {
            gaps.push((cur, b));
        }
        gaps
    }

    /// Frames are in use: switched on and at least one of them enabled.
    pub(super) fn frames_active(&self) -> bool {
        self.prefs.use_frames && self.frames.iter().any(|f| f.enabled)
    }

    /// Where a task may go over `days` days from `day0`, at or after `from`:
    /// free time inside matching frames, and free working time outside the
    /// exclusive frames it does not match (empty when that is not allowed).
    /// Without a task, plain free working time.
    pub(super) fn task_windows(
        &self,
        t: Option<&Task>,
        day0: NaiveDate,
        from: NaiveDateTime,
        days: i64,
        own_days: i64,
    ) -> (Vec<Window>, Vec<Window>, Vec<Window>) {
        let task_cal = self.task_calendar();
        let frames = self.frames_active() && t.is_some();
        let (mut own, mut open, mut outside) = (vec![], vec![], vec![]);
        // `days` for frames open to anything and for free time; a task's
        // own frames are looked for further ahead, over `own_days`
        for d in 0..days.max(own_days) {
            let day = day0 + Duration::days(d);
            if t.and_then(|t| t.earliest).is_some_and(|e| day < e) {
                continue;
            }
            // first what is closed to this task: frames that keep others out
            // buffers around events are closed to every task
            let mut cuts = self.buffer_cuts(day);
            let mut takes = vec![];
            if let Some(t) = t.filter(|_| frames) {
                for o in self.frames_on(day) {
                    let Some(f) = self.frame(o.frame) else {
                        continue;
                    };
                    if f.matches(t, self.prefs.default_task_min) {
                        takes.push((o, f));
                    } else if f.exclusive {
                        cuts.push((o.start, o.end));
                    }
                }
            }
            // then the frames that take it, less any closed time they share
            for (o, f) in takes {
                let asks = f.filter.asks();
                for (s, e) in subtract(self.free_gaps_in(o.start.max(from), o.end), &cuts) {
                    let w = Window {
                        start: s,
                        end: e,
                        calendar: f.calendar,
                        spec: f.filter.specificity(),
                    };
                    if asks {
                        own.push(w);
                    } else if d < days {
                        open.push(w);
                    }
                }
            }
            if d < days && (!frames || self.prefs.plan_outside_frames) {
                for (s, e) in subtract(self.free_gaps(day, from), &cuts) {
                    outside.push(Window {
                        start: s,
                        end: e,
                        calendar: task_cal,
                        spec: 0,
                    });
                }
            }
        }
        // earliest first; where two frames start together the more specific wins
        own.sort_by_key(|w| (w.start, std::cmp::Reverse(w.spec), w.end));
        open.sort_by_key(|w| (w.start, w.end));
        (own, open, outside)
    }

    /// The frame that keeps this task out of a stretch of time, if one does:
    /// it runs then, takes only its own kind, and this task is not that.
    pub fn frame_keeping_out(
        &self,
        t: &Task,
        start: NaiveDateTime,
        end: NaiveDateTime,
    ) -> Option<&Frame> {
        let mut day = start.date();
        while day <= end.date() {
            for o in self.frames_on(day) {
                if o.start < end && o.end > start {
                    if let Some(f) = self
                        .frame(o.frame)
                        .filter(|f| f.exclusive && !f.matches(t, self.prefs.default_task_min))
                    {
                        return Some(f);
                    }
                }
            }
            day += Duration::days(1);
        }
        None
    }

    /// The windows to try for a task, in order. Its own frames, then
    /// frames open to anything, then free time; or, when it should be
    /// worked on now once today's frames are full, its frames today and
    /// then whatever comes first. The last list is free time (or all of it).
    fn window_order(
        &self,
        own: Vec<Window>,
        open: Vec<Window>,
        outside: Vec<Window>,
        today: NaiveDate,
    ) -> Vec<Vec<Window>> {
        match self.prefs.frame_full {
            FrameFull::NextFrame => vec![own, open, outside],
            FrameFull::Now => {
                let first: Vec<Window> = own
                    .iter()
                    .chain(&open)
                    .filter(|w| w.start.date() == today)
                    .copied()
                    .collect();
                let mut all: Vec<Window> = own.into_iter().chain(open).chain(outside).collect();
                all.sort_by_key(|w| (w.start, std::cmp::Reverse(w.spec), w.end));
                vec![first, all]
            }
        }
    }

    /// Where a task stands in the queue for frame time; lower goes first.
    fn frame_rank(&self, t: &Task) -> u8 {
        match self.prefs.frame_first {
            FrameFirst::Priority => {
                if t.priority == 0 {
                    10
                } else {
                    t.priority
                }
            }
            FrameFirst::Tags => {
                let chosen = |x: &String| {
                    self.prefs
                        .frame_first_tags
                        .iter()
                        .any(|g| g.eq_ignore_ascii_case(x))
                };
                u8::from(!t.tags.iter().any(chosen))
            }
            FrameFirst::Due => 0,
        }
    }

    /// First place `mins` minutes long at or after `from`, looking up to
    /// PLAN_MAX_SPAN_DAYS days ahead. With a task, its frames come first.
    pub fn next_free_slot(
        &self,
        from: NaiveDateTime,
        mins: i64,
        task: Option<&Task>,
    ) -> Option<NaiveDateTime> {
        let m = from.hour() as i64 * 60 + from.minute() as i64;
        let from =
            from.date().and_hms_opt(0, 0, 0).unwrap() + Duration::minutes((m + 14) / 15 * 15);
        let (own, open, outside) = self.task_windows(
            task,
            from.date(),
            from,
            PLAN_MAX_SPAN_DAYS,
            PLAN_OWN_FRAME_DAYS,
        );
        self.window_order(own, open, outside, from.date())
            .iter()
            .find_map(|ws| {
                ws.iter()
                    .find(|w| (w.end - w.start).num_minutes() >= mins)
                    .map(|w| w.start)
            })
    }

    /// Fits open, unscheduled tasks into matching frames, else into free
    /// working time, over the next days. Returns (sessions made, tasks left
    /// behind); [`Self::plan_tasks_in`] says more.
    pub fn plan_tasks(&mut self, now: NaiveDateTime) -> (usize, usize) {
        let p = self.plan_tasks_in(now, None);
        (p.made, p.left)
    }

    /// Plans open tasks, those of one list only when `list` is given; other
    /// tasks and their sessions stay as they are.
    ///
    /// Sessions of flexible tasks that have not started are placed again
    /// among the rest. Each stays the same event, on the same server, and
    /// keeps its length. It moves only when it gets an earlier time, or
    /// when its own is no longer good; without any other it stays put.
    pub fn plan_tasks_in(&mut self, now: NaiveDateTime, list: Option<u64>) -> Planned {
        let snap = 15;
        let mins = now.hour() as i64 * 60 + now.minute() as i64;
        let from = now.date().and_hms_opt(0, 0, 0).unwrap()
            + Duration::minutes((mins + snap - 1) / snap * snap);
        let order: HashMap<u64, usize> = (0..).zip(&self.events).map(|(i, e)| (e.id, i)).collect();
        let mut todo = vec![];
        for t in self.tasks.clone() {
            if t.done || !list.is_none_or(|l| t.list == l) {
                continue;
            }
            let again = self.take_movable(&t, now);
            if !again.is_empty() {
                todo.extend(again);
            } else if !self.task_is_scheduled(t.id)
                && (t.due.is_some() || self.prefs.plan_without_due)
            {
                todo.push(Wanted {
                    need: t.duration_min.unwrap_or(self.prefs.default_task_min),
                    old: None,
                    task: t,
                });
            }
        }
        // soonest due first, then priority; among equals the sessions
        // already planned come first, in the order they have
        todo.sort_by_key(|w| {
            (
                w.task.due.unwrap_or(NaiveDate::MAX),
                w.task.rank(),
                w.old.as_ref().map_or(NaiveDateTime::MAX, |e| e.start),
            )
        });
        let mut done = Planned::default();
        // first frame time, handed out in the order the settings ask for;
        // then what is left goes to free time, soonest due first
        let mut later: Vec<(usize, Wanted)> = vec![];
        if self.frames_active() {
            let mut ranked: Vec<(usize, Wanted)> = todo.into_iter().enumerate().collect();
            ranked.sort_by_key(|(_, w)| self.frame_rank(&w.task));
            for (i, w) in ranked {
                match self.find_time(&w, now, from, false) {
                    Some(spans) => self.settle(w, spans, now, &mut done),
                    None => later.push((i, w)),
                }
            }
            later.sort_by_key(|(i, _)| *i);
        } else {
            later = todo.into_iter().enumerate().collect();
        }
        let mut left = vec![];
        for (_, w) in later {
            match self.find_time(&w, now, from, true) {
                Some(spans) => self.settle(w, spans, now, &mut done),
                None => {
                    if let Some(id) = self.keep_or_look_further(w, from, now, &mut done) {
                        left.push(id);
                    }
                }
            }
        }
        left.sort();
        left.dedup();
        done.left = left.len();
        let rank = |l: &LateTask| (l.due, self.task(l.task).map(Task::rank));
        done.late_tasks.sort_by_key(rank);
        // what stayed keeps its place in the list too
        self.events
            .sort_by_key(|e| order.get(&e.id).copied().unwrap_or(usize::MAX));
        done
    }

    /// Takes the sessions the planner may move off the calendar: those of a
    /// flexible task that have not started. Repeats, sessions set aside and
    /// those that can't be changed here stay.
    fn take_movable(&mut self, t: &Task, now: NaiveDateTime) -> Vec<Wanted> {
        if !t.flexible {
            return vec![];
        }
        let planned: i64 = self
            .events
            .iter()
            .filter(|e| e.task_id == Some(t.id) && !e.all_day)
            .map(Event::minutes)
            .sum();
        let movable: Vec<u64> = self
            .events
            .iter()
            .filter(|e| e.task_id == Some(t.id) && e.start > now && e.end > e.start)
            .filter(|e| !e.all_day && !e.skipped && e.series.is_none())
            .filter(|e| self.locked(e).is_none())
            .map(|e| e.id)
            .collect();
        let (taken, rest) = std::mem::take(&mut self.events)
            .into_iter()
            .partition(|e| movable.contains(&e.id));
        self.events = rest;
        let mut taken: Vec<Event> = taken;
        taken.sort_by_key(|e| e.start);
        let mut out: Vec<Wanted> = taken
            .into_iter()
            .map(|e| Wanted {
                task: t.clone(),
                need: e.minutes(),
                old: Some(e),
            })
            .collect();
        // a task made longer since gets the time that is missing
        if let (Some(last), Some(whole)) = (out.last_mut(), t.duration_min) {
            last.need += (whole - planned).max(0);
        }
        out
    }

    /// Where a session may go: in frame time when `last` is false, else in
    /// the last, widest choice.
    fn find_time(
        &self,
        w: &Wanted,
        now: NaiveDateTime,
        from: NaiveDateTime,
        last: bool,
    ) -> Option<Vec<Placed>> {
        let can_split = self.prefs.split_long_tasks && w.need >= PLAN_CHUNK_FROM;
        // its own frames as far as two weeks ahead; open frames and free
        // working time over the next days
        let (own, open, outside) = self.task_windows(
            Some(&w.task),
            now.date(),
            from,
            PLAN_SPAN_DAYS,
            PLAN_OWN_FRAME_DAYS,
        );
        let mut order = self.window_order(own, open, outside, now.date());
        let tries = if last {
            order.split_off(order.len() - 1)
        } else {
            order[..order.len() - 1].to_vec()
        };
        tries.iter().find_map(|ws| fit(ws, w.need, can_split))
    }

    /// Books the time found for a session. One that is on the calendar
    /// already stays where it is unless that time is better.
    fn settle(
        &mut self,
        w: Wanted,
        mut spans: Vec<Placed>,
        now: NaiveDateTime,
        done: &mut Planned,
    ) {
        if let Some(e) = &w.old {
            let end = e.start + Duration::minutes(w.need);
            let (start, stop, _) = spans[0];
            let sooner = spans.len() == 1 && start < e.start;
            let into_frame = self.in_own_frame(&w.task, start, stop)
                && !self.in_own_frame(&w.task, e.start, end);
            if !sooner && !into_frame && self.good_time(&w.task, e.start, end) {
                spans = vec![(e.start, end, e.calendar)];
            }
        }
        self.book(w, spans, now, done);
    }

    /// No time in the next days for a session. One already on the calendar
    /// stays if its time is still good, else it goes further ahead than new
    /// ones would. When even that fails it stays all the same, so that no
    /// planned time is lost. Returns the task when it has no good time.
    fn keep_or_look_further(
        &mut self,
        mut w: Wanted,
        from: NaiveDateTime,
        now: NaiveDateTime,
        done: &mut Planned,
    ) -> Option<u64> {
        let id = w.task.id;
        let Some(e) = w.old.clone() else {
            return Some(id);
        };
        // with the time missing from a task made longer, then without it
        for need in [w.need, e.minutes()] {
            let len = Duration::minutes(need);
            let start = if self.good_time(&w.task, e.start, e.start + len) {
                Some(e.start)
            } else {
                self.next_free_slot(from, need, Some(&w.task))
            };
            if let Some(start) = start {
                w.need = need;
                self.book(w, vec![(start, start + len, e.calendar)], now, done);
                return None;
            }
        }
        self.events.push(e);
        Some(id)
    }

    /// Puts a session on the calendar, in one piece or more. One that was
    /// there is changed, not made anew.
    fn book(&mut self, w: Wanted, spans: Vec<Placed>, now: NaiveDateTime, done: &mut Planned) {
        let t = &w.task;
        // what others see of it on a server stays there
        let shared = w
            .old
            .as_ref()
            .map(|e| e.calendar)
            .filter(|c| self.calendar(*c).is_some_and(|c| !c.is_local()));
        let mut old = w.old;
        for (start, end, cal) in spans {
            let calendar = shared.unwrap_or(cal);
            let event = if let Some(e) = old.take() {
                if (e.start, e.end) == (start, end) {
                    self.events.push(e);
                    continue;
                }
                done.moved += 1;
                let id = e.id;
                self.events.push(Event {
                    start,
                    end,
                    calendar,
                    ..e
                });
                id
            } else {
                done.made += 1;
                let id = self.new_id();
                self.events.push(Event {
                    id,
                    title: t.title.clone(),
                    notes: t.notes.clone(),
                    place: t.place.clone(),
                    start,
                    end,
                    calendar,
                    task_id: Some(t.id),
                    ..Default::default()
                });
                id
            };
            // a date that has passed can't be met any more, which is no news
            let ahead = t.due.filter(|due| *due >= now.date());
            if let Some(due) = ahead.filter(|due| start.date() > *due) {
                done.late += 1;
                done.late_tasks.retain(|l| l.task != t.id);
                done.late_tasks.push(LateTask {
                    task: t.id,
                    event,
                    title: t.title.clone(),
                    due,
                    start,
                    today: now.date(),
                });
            }
            if self.prefs.auto_due {
                if let Some(tt) = self.task_mut(t.id) {
                    if tt.due.is_none() {
                        tt.due_from_scheduling(start.date());
                    }
                }
            }
        }
    }

    /// Whether a task may be at this time: nothing else is then, no buffer
    /// or frame keeps it out, and it is not before its earliest day.
    fn good_time(&self, t: &Task, start: NaiveDateTime, end: NaiveDateTime) -> bool {
        self.free_gaps_in(start, end) == [(start, end)]
            && self.buffer_keeping_out(start, end).is_none()
            && !(self.frames_active() && self.frame_keeping_out(t, start, end).is_some())
            && t.earliest.is_none_or(|e| start.date() >= e)
    }

    /// Whether this time lies in a frame that asks for tasks like this one.
    fn in_own_frame(&self, t: &Task, start: NaiveDateTime, end: NaiveDateTime) -> bool {
        self.frames_active()
            && self.frames_on(start.date()).iter().any(|o| {
                o.start <= start
                    && o.end >= end
                    && self.frame(o.frame).is_some_and(|f| {
                        f.filter.asks() && f.matches(t, self.prefs.default_task_min)
                    })
            })
    }
}

/// A task whose time comes after its due date, which was still ahead.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LateTask {
    pub task: u64,
    /// its session, or the last of them
    pub event: u64,
    pub title: String,
    pub due: NaiveDate,
    pub start: NaiveDateTime,
    /// the day it was planned on
    pub today: NaiveDate,
}

/// What planning did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Planned {
    /// sessions put on the calendar
    pub made: usize,
    /// sessions of flexible tasks that got another time or length
    pub moved: usize,
    /// of those two, how many come after a due date that is still ahead
    pub late: usize,
    /// the tasks those belong to, the most pressing first
    pub late_tasks: Vec<LateTask>,
    /// tasks no good time was found for
    pub left: usize,
}

/// A session the planner looks for a time for.
struct Wanted {
    task: Task,
    /// minutes
    need: i64,
    /// the session as it was, when it is on the calendar already
    old: Option<Event>,
}

/// From, until, and the calendar it goes to.
type Placed = (NaiveDateTime, NaiveDateTime, u64);

/// A stretch of time a task may be placed in, and the calendar it goes to.
#[derive(Clone, Copy, Debug)]
pub(super) struct Window {
    start: NaiveDateTime,
    end: NaiveDateTime,
    calendar: u64,
    /// how specific the frame's filter is; 0 outside frames
    spec: usize,
}

type Span = (NaiveDateTime, NaiveDateTime);

/// `gaps` with the `cuts` taken out.
pub(super) fn subtract(gaps: Vec<Span>, cuts: &[Span]) -> Vec<Span> {
    let mut out = gaps;
    for &(cs, ce) in cuts {
        out = out
            .into_iter()
            .flat_map(|(s, e)| {
                if ce <= s || cs >= e {
                    return vec![(s, e)];
                }
                let mut v = vec![];
                if cs > s {
                    v.push((s, cs));
                }
                if ce < e {
                    v.push((ce, e));
                }
                v
            })
            .collect();
    }
    out
}

/// Places `need` minutes in the windows: the first one with room for all of
/// it, else (when splitting is allowed) chunks of at least PLAN_MIN_CHUNK
/// across the windows in order, never leaving a smaller remainder.
pub(super) fn fit(windows: &[Window], need: i64, can_split: bool) -> Option<Vec<Placed>> {
    if let Some(w) = windows
        .iter()
        .find(|w| (w.end - w.start).num_minutes() >= need)
    {
        return Some(vec![(
            w.start,
            w.start + Duration::minutes(need),
            w.calendar,
        )]);
    }
    if !can_split {
        return None;
    }
    let mut left = need;
    let mut placed: Vec<Placed> = vec![];
    for w in windows {
        // windows of overlapping frames may share time already taken
        let taken: Vec<Span> = placed.iter().map(|p| (p.0, p.1)).collect();
        for (s, e) in subtract(vec![(w.start, w.end)], &taken) {
            let take = (e - s).num_minutes().min(left);
            if take < PLAN_MIN_CHUNK || (left - take != 0 && left - take < PLAN_MIN_CHUNK) {
                continue;
            }
            placed.push((s, s + Duration::minutes(take), w.calendar));
            left -= take;
            if left == 0 {
                return Some(placed);
            }
        }
    }
    None
}
