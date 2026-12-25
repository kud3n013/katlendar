//! The settings for system notifications. What they mean for a given
//! moment is worked out in `crate::reminders`.

use serde::{Deserialize, Serialize};

/// The lead times offered, in minutes.
pub const LEAD_CHOICES: [i64; 11] = [0, 5, 10, 15, 20, 30, 45, 60, 120, 1440, 2880];

/// The lengths offered for a snooze, in minutes.
pub const SNOOZE_CHOICES: [i64; 6] = [5, 10, 15, 20, 30, 60];

/// When a calendar or a list reminds, over what is set for all of them.
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "snake_case")]
pub enum Lead {
    /// as set for all of them
    #[default]
    Usual,
    /// not before the start
    Never,
    /// this many minutes before
    Min(i64),
}

/// The notifications of one calendar or one task list.
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Debug)]
#[serde(default)]
pub struct NotifyFor {
    /// the calendar's or the list's id
    pub id: u64,
    pub on: bool,
    pub before: Lead,
}

impl Default for NotifyFor {
    fn default() -> Self {
        NotifyFor {
            id: 0,
            on: true,
            before: Lead::Usual,
        }
    }
}

/// On which day a whole-day event reminds.
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum AllDayOn {
    Never,
    SameDay,
    DayBefore,
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
#[serde(default)]
pub struct NotifyPrefs {
    /// any notification at all
    pub on: bool,
    /// events' and tasks' names are shown; off keeps them from a lock
    /// screen or a shared one
    pub titles: bool,
    pub snooze_min: i64,
    /// when whole-day events, due and overdue tasks come, in minutes from
    /// midnight
    pub day_at_min: i64,
    /// minutes before an event starts; None is not at all
    pub event_before: Option<i64>,
    /// reminders set on an event where it comes from take the place of
    /// `event_before`
    pub event_alarms: bool,
    pub all_day: AllDayOn,
    /// minutes before a task's planned time; None is not at all
    pub task_before: Option<i64>,
    pub due: bool,
    pub overdue: bool,
    /// calendars and lists with settings of their own
    pub calendars: Vec<NotifyFor>,
    pub lists: Vec<NotifyFor>,
}

impl Default for NotifyPrefs {
    fn default() -> Self {
        NotifyPrefs {
            on: true,
            titles: true,
            snooze_min: 10,
            day_at_min: 8 * 60,
            event_before: Some(10),
            event_alarms: true,
            all_day: AllDayOn::SameDay,
            task_before: Some(10),
            due: true,
            overdue: true,
            calendars: vec![],
            lists: vec![],
        }
    }
}

/// The settings of `id` among `of`, else the usual ones.
pub fn notify_for(of: &[NotifyFor], id: u64) -> NotifyFor {
    of.iter()
        .find(|n| n.id == id)
        .copied()
        .unwrap_or(NotifyFor {
            id,
            ..Default::default()
        })
}

/// Sets those of `n.id`; usual ones are not kept.
pub fn set_notify_for(of: &mut Vec<NotifyFor>, n: NotifyFor) {
    of.retain(|o| o.id != n.id);
    let usual = NotifyFor {
        id: n.id,
        ..Default::default()
    };
    if n != usual {
        of.push(n);
    }
}

impl Lead {
    /// Minutes before the start, with `usual` where nothing else is set.
    pub fn or(self, usual: Option<i64>) -> Option<i64> {
        match self {
            Lead::Usual => usual,
            Lead::Never => None,
            Lead::Min(m) => Some(m),
        }
    }
}
