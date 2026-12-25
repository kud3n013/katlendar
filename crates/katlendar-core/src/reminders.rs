//! Which reminders are due: of events before they start, of tasks before
//! their planned time, and of tasks that are due or overdue.
//!
//! Nothing here shows anything or reads a clock. [`Reminders::check`] is
//! given the data and a `now` and says what to show; the window shows it
//! and hands the answers back ([`Reminders::snooze`]). What was shown is
//! remembered in a file of its own beside the data, so neither a restart
//! nor a sync brings a reminder twice.
//!
//! Times are reckoned in UTC, so ten minutes before stays ten minutes on
//! the night the clocks change. Whole days in a lead time keep the clock
//! time: a day before 14:00 is 14:00.

use crate::model::*;
use crate::strings::{tr, trf, trn};
use chrono::{DateTime, Duration, NaiveDate, NaiveDateTime, TimeZone, Utc};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// More reminders of events and planned tasks than this at once come as one.
const AT_ONCE: usize = 3;
/// An event that came in from a server after its reminder's time still
/// reminds when it starts within this many minutes.
const LATE_MIN: i64 = 30;
/// A snoozed reminder is shown this many minutes after its time at most,
/// once what it is about is over.
const SNOOZE_LATE_MIN: i64 = 60;
/// How far ahead events are looked at, in days: the longest lead time and
/// then some.
const AHEAD_DAYS: i64 = 30;
/// Names listed in a notification that stands for several.
const NAMES: usize = 5;

/// What a reminder is about.
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum About {
    /// an event, or a task's planned time
    Event(u64),
    /// a task's due date
    Task(u64),
}

#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// an event with a time starts
    Starts,
    /// a task's planned time starts
    Planned,
    AllDay,
    Due,
    Overdue,
}

impl Kind {
    /// About a day rather than a time.
    fn of_day(self) -> bool {
        matches!(self, Kind::AllDay | Kind::Due | Kind::Overdue)
    }
}

/// One thing a notification is about.
#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
pub struct Item {
    pub about: About,
    pub kind: Kind,
    /// what it is known by besides `about`: the start in UTC, or for whole
    /// days the day. Something moved is a new item.
    pub moment: NaiveDateTime,
}

/// A notification to show now.
#[derive(Clone, PartialEq, Debug)]
pub struct Reminder {
    /// one with the same key takes its place
    pub key: String,
    pub title: String,
    pub body: String,
    pub items: Vec<Item>,
    /// the task it is about, when it is about one alone
    pub task: Option<u64>,
}

/// What is remembered of an item that reminded.
#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
struct Entry {
    #[serde(flatten)]
    item: Item,
    /// with the times, tells the same event in another calendar
    title: String,
    ends: NaiveDateTime,
    /// its reminders up to this time (UTC) were dealt with
    upto: NaiveDateTime,
    /// when it was last dealt with (UTC)
    seen: NaiveDateTime,
    /// shown again at this time (UTC)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    snoozed: Option<NaiveDateTime>,
}

/// The reminders shown so far. Saved by [`Reminders::save`].
#[derive(Clone, Serialize, Deserialize, Default, Debug)]
#[serde(default)]
pub struct Reminders {
    /// when it was last looked (UTC); None on the very first run
    checked: Option<NaiveDateTime>,
    entries: Vec<Entry>,
    #[serde(skip)]
    path: Option<PathBuf>,
}

/// Something that can remind, with all its reminder times.
struct Candidate {
    item: Item,
    title: String,
    /// its start as shown on this computer
    start: NaiveDateTime,
    place: String,
    task: Option<u64>,
    /// UTC, the earliest first
    times: Vec<NaiveDateTime>,
    ends: NaiveDateTime,
    /// after this (UTC) a missed reminder is no longer shown
    until: Option<NaiveDateTime>,
    /// it came from a server and was not touched here
    from_server: bool,
}

/// A local time in UTC. The hour that comes twice is taken the first time;
/// one the clocks skip is taken as far after the jump as it is into it.
fn to_utc<Tz: TimeZone>(tz: &Tz, local: NaiveDateTime) -> NaiveDateTime {
    let find = |t: NaiveDateTime| tz.from_local_datetime(&t).earliest().map(|t| t.naive_utc());
    find(local)
        .or_else(|| find(local + Duration::hours(1)))
        .unwrap_or(local)
}

/// `min` minutes before a local time, in UTC: whole days keep the
/// clock time, the rest are real minutes.
fn before<Tz: TimeZone>(tz: &Tz, start: NaiveDateTime, min: i64) -> NaiveDateTime {
    let (days, rest) = (min / 1440, min % 1440);
    to_utc(tz, start - Duration::days(days)) - Duration::minutes(rest)
}

fn midnight(d: NaiveDate) -> NaiveDateTime {
    d.and_time(Default::default())
}

/// Everything in the data that can remind around `now`.
fn candidates<Tz: TimeZone>(data: &Data, now: &DateTime<Tz>) -> Vec<Candidate> {
    let p = &data.prefs.notify;
    if !p.on {
        return vec![];
    }
    let tz = now.timezone();
    let (local, today) = (now.naive_local(), now.naive_local().date());
    let day_at = Duration::minutes(p.day_at_min.clamp(0, 1439));
    let mut out = vec![];
    for e in &data.events {
        if e.skipped
            || e.end < local - Duration::days(2)
            || e.start > local + Duration::days(AHEAD_DAYS)
            || !data.calendar(e.calendar).is_some_and(|c| c.visible)
        {
            continue;
        }
        let cal = notify_for(&p.calendars, e.calendar);
        let task = e.task_id.and_then(|t| data.task(t));
        if !cal.on || task.is_some_and(|t| t.done) {
            continue;
        }
        let lead = match task {
            Some(t) => {
                let list = notify_for(&p.lists, t.list);
                if !list.on {
                    continue;
                }
                list.before.or(p.task_before)
            }
            None => cal.before.or(p.event_before),
        };
        // the focus timer says itself that a task's time has come
        let lead = lead.filter(|m| {
            *m > 0 || task.is_none() || !data.prefs.focus_notify || !data.focus_starts(e.id)
        });
        // a planned task is one's own: only its list says when it reminds
        let set: &[i64] = if p.event_alarms && task.is_none() {
            &e.alarms
        } else {
            &[]
        };
        let start = if e.all_day {
            midnight(e.start.date())
        } else {
            e.start
        };
        let mut times: Vec<NaiveDateTime> = if !set.is_empty() {
            set.iter().map(|m| before(&tz, start, *m)).collect()
        } else if e.all_day {
            match p.all_day {
                AllDayOn::Never => vec![],
                AllDayOn::SameDay => vec![to_utc(&tz, start + day_at)],
                AllDayOn::DayBefore => vec![to_utc(&tz, start - Duration::days(1) + day_at)],
            }
        } else {
            lead.map(|m| before(&tz, start, m)).into_iter().collect()
        };
        if times.is_empty() {
            continue;
        }
        times.sort_unstable();
        let (moment, ends, until) = if e.all_day {
            let next = to_utc(&tz, start + Duration::days(1));
            (start, midnight(e.end.date()), next)
        } else {
            let (s, end) = (to_utc(&tz, e.start), to_utc(&tz, e.end));
            (s, end, end.max(s + Duration::minutes(1)))
        };
        out.push(Candidate {
            item: Item {
                about: About::Event(e.id),
                kind: match task {
                    _ if e.all_day => Kind::AllDay,
                    Some(_) => Kind::Planned,
                    None => Kind::Starts,
                },
                moment,
            },
            title: task.map_or(&e.title, |t| &t.title).trim().to_string(),
            start,
            place: place_text(&e.place).trim().to_string(),
            task: task.map(|t| t.id),
            times,
            ends,
            until: Some(until),
            from_server: e.remote && !e.dirty && !e.all_day,
        });
    }
    for t in data.tasks.iter().filter(|t| !t.done && !t.archived) {
        let Some(due) = t.due else { continue };
        if !notify_for(&p.lists, t.list).on {
            continue;
        }
        let day = midnight(due);
        let next = day + Duration::days(1);
        for (kind, on, from, until) in [
            (Kind::Due, p.due, day, Some(to_utc(&tz, next))),
            // it stays overdue until something is done about it
            (Kind::Overdue, p.overdue, next, None),
        ] {
            if !on || (kind == Kind::Due && due < today) {
                continue;
            }
            out.push(Candidate {
                item: Item {
                    about: About::Task(t.id),
                    kind,
                    moment: day,
                },
                title: t.title.trim().to_string(),
                start: day,
                place: String::new(),
                task: Some(t.id),
                times: vec![to_utc(&tz, from + day_at)],
                ends: day,
                until,
                from_server: false,
            });
        }
    }
    out
}

impl Reminders {
    /// Where they are kept: beside the calendar and task data.
    pub fn path() -> PathBuf {
        data_path().with_file_name("reminders.json")
    }

    /// Reads what was shown before. A file that can't be read counts as a
    /// first run, which shows nothing from before it.
    pub fn load(path: &Path) -> Reminders {
        let mut r: Reminders = std::fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        r.path = Some(path.to_path_buf());
        r
    }

    /// Writes them where they were read from; ones that were not read from
    /// a file are not kept.
    pub fn save(&self) {
        let Some(path) = &self.path else { return };
        let Ok(text) = serde_json::to_string(self) else {
            return;
        };
        if let Err(e) = crate::model::write_json_result(path, text) {
            eprintln!("could not save the reminders: {e:?}");
        }
    }

    /// The entry of a candidate: its own, or one of the same event in
    /// another calendar.
    fn entry(&mut self, c: &Candidate) -> Option<&mut Entry> {
        let same = |e: &Entry| e.item.kind == c.item.kind && e.item.moment == c.item.moment;
        let at = self
            .entries
            .iter()
            .position(|e| e.item == c.item)
            .or_else(|| {
                matches!(c.item.kind, Kind::Starts | Kind::AllDay)
                    .then(|| {
                        self.entries
                            .iter()
                            .position(|e| same(e) && e.title == c.title && e.ends == c.ends)
                    })
                    .flatten()
            })?;
        self.entries.get_mut(at)
    }

    /// What is to be shown now. Each reminder is given out once: the
    /// caller shows it, and saves this before it does.
    pub fn check<Tz: TimeZone>(&mut self, data: &Data, now: &DateTime<Tz>) -> Vec<Reminder> {
        let utc = now.naive_utc();
        // the very first look shows nothing that was due before it; nor
        // does a clock that was set back
        let first = self.checked.is_none();
        let last = self.checked.unwrap_or(utc).min(utc);
        self.checked = Some(utc);
        let all = candidates(data, now);
        let mut fire: Vec<(&Candidate, Item)> = vec![];
        for c in &all {
            let passed = c.times.iter().rev().find(|t| **t <= utc).copied();
            let over = c.until.is_some_and(|u| u <= utc);
            if let Some(e) = self.entry(c) {
                let mut show = false;
                let before = e.clone();
                if let Some(s) = e.snoozed.filter(|s| *s <= utc) {
                    e.snoozed = None;
                    show = !over || utc < s + Duration::minutes(SNOOZE_LATE_MIN);
                }
                if let Some(t) = passed.filter(|t| *t > e.upto) {
                    e.upto = t;
                    // while snoozed, the snooze says when it comes back
                    show |= !over && e.snoozed.is_none();
                }
                if *e != before {
                    e.seen = utc;
                }
                if show {
                    // the same event in two calendars, each with reminders
                    // of its own, is one notification
                    let item = e.item.clone();
                    fire.retain(|(_, i)| *i != item);
                    fire.push((c, item));
                }
                continue;
            }
            let Some(t) = passed.filter(|_| !over) else {
                continue;
            };
            // Its time came since the last look; or it wasn't here yet at
            // its time, having just come from a server. One made or moved
            // here after its time stays quiet: the person has just seen it.
            let late = c.from_server
                && utc < c.item.moment
                && c.item.moment <= utc + Duration::minutes(LATE_MIN);
            let show = !first && (t > last || late);
            // one with a time is remembered even when it stays quiet: it may
            // come back from a server in a moment
            if show || !c.item.kind.of_day() {
                self.entries.push(Entry {
                    item: c.item.clone(),
                    title: c.title.clone(),
                    ends: c.ends,
                    upto: t,
                    seen: utc,
                    snoozed: None,
                });
            }
            if show {
                fire.push((c, c.item.clone()));
            }
        }
        // what is snoozed waits, unless it has gone; the rest is kept as
        // long as it could come up again
        let old = utc - Duration::days(3);
        self.entries.retain(|e| {
            if e.snoozed.is_some() {
                return all.iter().any(|c| c.item == e.item);
            }
            e.item.moment.max(e.seen) > old
        });
        compose(data, now, fire)
    }

    /// When [`Reminders::check`] has something to show next, if nothing
    /// changes before; None when that is more than a month away.
    pub fn next<Tz: TimeZone>(&self, data: &Data, now: &DateTime<Tz>) -> Option<DateTime<Utc>> {
        let utc = now.naive_utc();
        candidates(data, now)
            .iter()
            .flat_map(|c| c.times.iter().copied())
            .chain(self.entries.iter().filter_map(|e| e.snoozed))
            .filter(|t| *t > utc)
            .min()
            .map(|t| t.and_utc())
    }

    /// Shows the items again after `min` minutes.
    pub fn snooze<Tz: TimeZone>(&mut self, items: &[Item], min: i64, now: &DateTime<Tz>) {
        let at = now.naive_utc() + Duration::minutes(min.max(1));
        for e in &mut self.entries {
            if items.contains(&e.item) {
                e.snoozed = Some(at);
            }
        }
    }

    /// Whether a notification that is showing still holds for something:
    /// not all its items were moved, deleted, done, hidden or switched off.
    pub fn holds<Tz: TimeZone>(data: &Data, now: &DateTime<Tz>, items: &[Item]) -> bool {
        let all = candidates(data, now);
        items.iter().any(|i| all.iter().any(|c| c.item == *i))
    }
}

/// The notifications for what is due: one each for a few events and
/// planned tasks, one for many; and one a day for each kind of whole-day
/// thing.
fn compose<Tz: TimeZone>(
    data: &Data,
    now: &DateTime<Tz>,
    fire: Vec<(&Candidate, Item)>,
) -> Vec<Reminder> {
    let mut out = vec![];
    let (mut timed, days): (Vec<_>, Vec<_>) =
        fire.into_iter().partition(|(c, _)| !c.item.kind.of_day());
    timed.sort_by_key(|(c, _)| c.start);
    if timed.len() > AT_ONCE {
        out.push(several(data, now, None, &timed));
    } else {
        out.extend(timed.iter().map(|c| one(data, now, c)));
    }
    for kind in [Kind::AllDay, Kind::Due, Kind::Overdue] {
        let of: Vec<_> = days
            .iter()
            .filter(|(c, _)| c.item.kind == kind)
            .cloned()
            .collect();
        match &of[..] {
            [] => {}
            [c] => out.push(one(data, now, c)),
            _ => out.push(several(data, now, Some(kind), &of)),
        }
    }
    out
}

fn key(kind: Kind, about: About) -> String {
    let kind = match kind {
        // the times of one block follow each other in one notification
        Kind::Starts | Kind::Planned | Kind::AllDay => "event",
        Kind::Due | Kind::Overdue => "due",
    };
    match about {
        About::Event(id) | About::Task(id) => format!("{kind}-{id}"),
    }
}

/// `day` where it is not today: "tomorrow", "Thu, Dec 24".
fn day_word(day: NaiveDate, today: NaiveDate) -> Option<String> {
    match (day - today).num_days() {
        0 => None,
        1 => Some(tr("tomorrow").into()),
        _ => Some(fmt_date(day, today)),
    }
}

/// The notification for one thing.
fn one<Tz: TimeZone>(data: &Data, now: &DateTime<Tz>, (c, item): &(&Candidate, Item)) -> Reminder {
    let p = &data.prefs;
    let local = now.naive_local();
    let time = p.fmt_time(c.start.time());
    let (at, planned_for) = match day_word(c.start.date(), local.date()) {
        Some(day) => {
            let when = trf("{} at {}", &[&day, &time]);
            (when.clone(), when)
        }
        None => (trf("at {}", &[&time]), time),
    };
    let past = c.start <= local;
    let (hidden, body) = match c.item.kind {
        Kind::Starts if past => (
            trf("An event started {}", &[&at]),
            trf("Started {}", &[&at]),
        ),
        Kind::Starts => (trf("An event starts {}", &[&at]), trf("Starts {}", &[&at])),
        Kind::Planned => (
            trf("A task is planned for {}", &[&planned_for]),
            trf("Planned for {}", &[&planned_for]),
        ),
        Kind::AllDay => {
            let day = fmt_date(c.start.date(), local.date());
            (
                trf("An all-day event on {}", &[&day]),
                trf("All day, {}", &[&day]),
            )
        }
        Kind::Due => (
            trn(1, "1 task is due today", "{} tasks are due today", &[&1]),
            tr("Due today").into(),
        ),
        Kind::Overdue => (
            trn(1, "1 task is overdue", "{} tasks are overdue", &[&1]),
            trf("Was due {}", &[&fmt_date(c.start.date(), local.date())]),
        ),
    };
    let named = p.notify.titles;
    let title = match c.title.is_empty() {
        true => tr("(No title)").to_string(),
        false => c.title.clone(),
    };
    Reminder {
        key: key(item.kind, item.about),
        title: if named { title } else { hidden },
        body: match (named, c.place.is_empty()) {
            (false, _) => String::new(),
            (true, true) => body,
            // the first line of an address says enough
            (true, false) => format!("{body}\n{}", c.place.lines().next().unwrap_or("")),
        },
        items: vec![item.clone()],
        task: c.task,
    }
}

/// One notification for several things of one kind, or of any with times.
fn several<Tz: TimeZone>(
    data: &Data,
    now: &DateTime<Tz>,
    kind: Option<Kind>,
    of: &[(&Candidate, Item)],
) -> Reminder {
    let n = of.len();
    let title = match kind {
        Some(Kind::Due) => trn(n, "1 task is due today", "{} tasks are due today", &[&n]),
        Some(Kind::Overdue) => trn(n, "1 task is overdue", "{} tasks are overdue", &[&n]),
        Some(_) => trn(n, "1 all-day event", "{} all-day events", &[&n]),
        None => trn(n, "1 reminder", "{} reminders", &[&n]),
    };
    let today = now.naive_local().date();
    let mut lines: Vec<String> = vec![];
    if data.prefs.notify.titles {
        for (c, _) in of.iter().take(NAMES) {
            let name = match c.title.is_empty() {
                true => tr("(No title)"),
                false => &c.title,
            };
            lines.push(match (kind, day_word(c.start.date(), today)) {
                (Some(_), _) => name.to_string(),
                (None, None) => format!("{} {name}", data.prefs.fmt_time(c.start.time())),
                (None, Some(day)) => {
                    format!("{day} {} {name}", data.prefs.fmt_time(c.start.time()))
                }
            });
        }
        if n > NAMES {
            let more = n - NAMES;
            lines.push(trn(more, "and 1 more", "and {} more", &[&more]));
        }
    }
    Reminder {
        key: match kind {
            Some(_) => key(of[0].1.kind, of[0].1.about),
            None => "several".into(),
        },
        title,
        body: lines.join("\n"),
        items: of.iter().map(|(_, i)| i.clone()).collect(),
        task: None,
    }
}

#[cfg(test)]
mod tests;
