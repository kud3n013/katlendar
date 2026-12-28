//! The settings and the views they choose between.

use super::*;
use crate::strings::{tr, trn};
use chrono::{Datelike, Duration, NaiveDate, NaiveTime, Timelike, Weekday};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize, Debug)]
pub enum View {
    Agenda,
    Days(u8),
    Week,
    TwoWeeks,
    Month,
}

impl View {
    pub fn label(&self) -> String {
        match self {
            View::Agenda => tr("Agenda").into(),
            View::Days(n) => trn(*n, "1 day", "{} days", &[n]),
            View::Week => tr("Week").into(),
            View::TwoWeeks => tr("2 weeks").into(),
            View::Month => tr("Month").into(),
        }
    }
    pub fn all() -> Vec<View> {
        let mut v = vec![View::Agenda];
        for n in 1..=9 {
            v.push(View::Days(n));
        }
        v.extend([View::Week, View::TwoWeeks, View::Month]);
        v
    }
}

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize, Debug)]
pub enum Theme {
    System,
    Light,
    Dark,
}

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize, Debug)]
pub enum DueMove {
    Always,
    Ask,
    Never,
}

/// Where a task goes when its frames have no room left today.
#[derive(Clone, Copy, PartialEq, Serialize, Deserialize, Debug, Default)]
pub enum FrameFull {
    /// the next of its frames, on a later day
    #[default]
    NextFrame,
    /// the first free time, from now on
    Now,
}

/// Which tasks get frame time first.
#[derive(Clone, Copy, PartialEq, Serialize, Deserialize, Debug, Default)]
pub enum FrameFirst {
    /// high priority first
    #[default]
    Priority,
    /// tasks with one of the chosen tags first
    Tags,
    /// earliest due date first
    Due,
}

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize, Debug, Default)]
pub enum PanelSide {
    #[default]
    Left,
    Right,
}

/// The longest a part of the focus timer can be set to, in minutes.
pub const FOCUS_MAX_MIN: i64 = 240;

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    /// the calendar a block drawn on the calendar and a new event start
    /// in; None, or one that can't take events, is the first of one's own
    pub default_calendar: Option<u64>,
    /// the task list a task goes to when none is picked for it; None, or
    /// one that can't take tasks, is the Inbox
    pub default_list: Option<u64>,
    /// the main colour of buttons, switches and marks, and of a block
    /// whose calendar has gone; None is the app's own
    pub main_color: Option<[u8; 3]>,
    /// where a block's colour comes from, first first, and which are used
    pub color_order: Vec<SourcePref>,
    /// one colour for a block, or a gradient of its sources'
    pub block_scheme: BlockScheme,
    /// colours picked for tags, by lower-cased name; the rest are automatic
    pub tag_colors: std::collections::BTreeMap<String, [u8; 3]>,
    pub first_day: u8, // 0 = Sunday
    pub hour12: bool,
    pub initial_view: View,
    /// open on the view last used instead of `initial_view`
    pub start_last_view: bool,
    /// the view in use and how far down the hours were scrolled, in
    /// hours, when the app last saved
    pub last_view: Option<View>,
    pub last_scroll_h: Option<f32>,
    pub weekends_visible: bool,
    pub dim_past: bool,
    pub show_completed_tasks: bool,
    pub slot_min: i64,
    pub snap_min: i64,
    pub day_max_events: usize,
    pub theme: Theme,
    pub grid_start_h: i64,
    pub grid_end_h: i64,
    pub sidebar_open: bool,
    /// the task panel's lists and groups left folded, by their keys
    pub folded: Vec<String>,
    pub sidebar_w: f32,
    pub sidebar_side: PanelSide,
    /// font family for all text; empty follows the system
    pub font: String,
    /// size of everything on screen, 1.0 being the usual
    pub ui_scale: f32,
    /// slides, glides and fades; off, everything is just there
    pub animations: bool,
    /// how the Inbox looks: its name (empty for "Inbox"), colour and icon
    pub inbox_name: String,
    pub inbox_color: Option<[u8; 3]>,
    pub inbox_icon: String,
    /// a task stays in its list once it is on the calendar. Kept under a
    /// new name: the old one was off by default, and staying became the
    /// default for everyone.
    #[serde(rename = "keep_scheduled_tasks")]
    pub show_scheduled_tasks: bool,
    /// the old switch, read so it is not kept among the unknown settings
    #[serde(rename = "show_scheduled_tasks", default, skip_serializing)]
    pub old_show_scheduled: Option<bool>,
    pub undo_grace_s: u32,
    pub auto_due: bool,
    pub due_move: DueMove,
    pub default_task_min: i64,
    pub split_long_tasks: bool,
    pub plan_without_due: bool,
    /// the planner puts tasks into matching frames first
    pub use_frames: bool,
    /// tasks no frame fits go into free working time; else they are left
    pub plan_outside_frames: bool,
    /// a task whose frames are full today waits for the next one, or goes now
    pub frame_full: FrameFull,
    /// which tasks get frame time first
    pub frame_first: FrameFirst,
    /// the tags that go first when `frame_first` is `Tags`
    pub frame_first_tags: Vec<String>,
    /// buffer time before and after events, by calendar
    pub buffers: Vec<CalBuffer>,
    /// the planner puts no tasks into buffer time
    pub buffers_keep_out: bool,
    /// which reminders come as system notifications, and when
    pub notify: NotifyPrefs,
    pub show_due_today: bool,
    pub show_due_tomorrow: bool,
    pub show_due_soon: bool,
    pub due_on_calendar: bool,
    /// pixels per hour chosen by zooming; None follows the time resolution
    pub hour_height_px: Option<f32>,
    /// passwords may go into a file when no keyring is running
    pub plaintext_secrets: bool,
    /// shortcut overrides: command id -> keys, e.g. "plan" -> "Ctrl+Shift+P"
    pub keybinds: std::collections::HashMap<String, String>,
    /// how the quick task field reads what is typed
    pub quick: QuickSyntax,
    /// ask GitHub now and then whether a newer version is out
    pub check_updates: bool,
    /// closing the window hides it to the tray icon, where there is a tray
    pub close_to_tray: bool,
    /// the map a place's "Open in" button shows it on
    pub open_places_in: OpenIn,
    /// where places are found and maps come from
    pub map_provider: MapProvider,
    /// calendars whose places use other maps than the app's
    pub calendar_maps: Vec<CalMap>,
    /// the Photon server places are looked up on; empty for komoot's
    pub photon_server: String,
    /// answer scripts and widgets on the local HTTP API (`crate::http`)
    pub local_api: bool,
    /// the port the local HTTP API listens on, on 127.0.0.1
    pub local_api_port: u16,
    /// the focus timer runs while a task's block is on (`crate::focus`)
    pub focus_timer: bool,
    /// it starts by itself when the block begins; else only by hand
    pub focus_auto: bool,
    /// notifications when work and breaks begin and the time is over
    pub focus_notify: bool,
    /// minutes of work and of break, in turns
    pub focus_work_min: i64,
    pub focus_break_min: i64,
    /// settings a newer version wrote that this one doesn't know, written
    /// back as they were, so running an older copy doesn't wipe them
    #[serde(flatten)]
    pub unknown: serde_json::Map<String, serde_json::Value>,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs {
            default_calendar: None,
            default_list: None,
            main_color: None,
            color_order: ColorSource::ALL
                .iter()
                .map(|&source| SourcePref { source, on: true })
                .collect(),
            block_scheme: BlockScheme::Primary,
            tag_colors: Default::default(),
            first_day: 0,
            hour12: false,
            initial_view: View::Week,
            start_last_view: true,
            last_view: None,
            last_scroll_h: None,
            weekends_visible: true,
            dim_past: false,
            show_completed_tasks: true,
            slot_min: 15,
            snap_min: 15,
            day_max_events: 4,
            theme: Theme::System,
            grid_start_h: 0,
            grid_end_h: 24,
            sidebar_open: true,
            folded: vec!["done".into()],
            sidebar_w: 410.0,
            sidebar_side: PanelSide::Left,
            font: String::new(),
            ui_scale: 1.0,
            animations: true,
            inbox_name: String::new(),
            inbox_color: None,
            // the inbox tray
            inbox_icon: crate::icons::LIST_ICONS[0].to_string(),
            show_scheduled_tasks: true,
            old_show_scheduled: None,
            undo_grace_s: 10,
            auto_due: true,
            due_move: DueMove::Ask,
            default_task_min: 30,
            split_long_tasks: true,
            plan_without_due: true,
            use_frames: true,
            plan_outside_frames: true,
            frame_full: FrameFull::NextFrame,
            frame_first: FrameFirst::Priority,
            frame_first_tags: vec![],
            buffers: vec![],
            buffers_keep_out: true,
            notify: NotifyPrefs::default(),
            show_due_today: true,
            show_due_tomorrow: true,
            show_due_soon: true,
            due_on_calendar: true,
            hour_height_px: None,
            plaintext_secrets: false,
            keybinds: Default::default(),
            quick: QuickSyntax::default(),
            check_updates: true,
            close_to_tray: true,
            open_places_in: OpenIn::default(),
            map_provider: MapProvider::default(),
            calendar_maps: vec![],
            photon_server: String::new(),
            local_api: false,
            local_api_port: crate::http::DEFAULT_PORT,
            focus_timer: true,
            focus_auto: true,
            focus_notify: true,
            focus_work_min: 25,
            focus_break_min: 5,
            unknown: Default::default(),
        }
    }
}

impl Prefs {
    /// How long a part of the focus timer is.
    pub fn focus_minutes(&self, part: crate::focus::Part) -> i64 {
        match part {
            crate::focus::Part::Work => self.focus_work_min,
            crate::focus::Part::Break => self.focus_break_min,
        }
        .clamp(1, FOCUS_MAX_MIN)
    }
    pub fn inbox_name(&self) -> String {
        let n = self.inbox_name.trim();
        if n.is_empty() {
            tr("Inbox").to_string()
        } else {
            n.to_string()
        }
    }
    pub fn hour_height(&self) -> f32 {
        if let Some(h) = self.hour_height_px {
            // not rounded: a zoom passes through the heights in between
            return h.clamp(HOUR_H_MIN, HOUR_H_MAX);
        }
        if self.slot_min == 15 {
            return HOUR_H_DEFAULT;
        }
        (60.0 / self.slot_min as f32 * PX_PER_SLOT)
            .round()
            .clamp(HOUR_H_MIN, HOUR_H_MAX)
    }
    pub fn week_start(&self, d: NaiveDate) -> NaiveDate {
        let dow = d.weekday().num_days_from_sunday() as i64;
        let back = (dow - self.first_day as i64).rem_euclid(7);
        d - Duration::days(back)
    }
    /// The number of the week `d` is in, whichever day weeks start on: the
    /// ISO week most of its days are in, which is its Thursday's. The one
    /// rule for every view, so a day has the same number in all of them.
    pub fn week_number(&self, d: NaiveDate) -> u32 {
        let start = self.week_start(d);
        let to_thursday = Weekday::Thu.days_since(start.weekday());
        (start + Duration::days(to_thursday as i64))
            .iso_week()
            .week()
    }
    /// Hour label of the time gutter.
    pub fn fmt_hour(&self, t: NaiveTime) -> String {
        if self.hour12 {
            self.fmt_time(t)
        } else {
            format!("{:02}", t.hour())
        }
    }
    pub fn fmt_time(&self, t: NaiveTime) -> String {
        if self.hour12 {
            let (pm, h) = t.hour12();
            let ap = if pm { "PM" } else { "AM" };
            if t.minute() == 0 {
                format!("{h} {ap}")
            } else {
                format!("{h}:{:02} {ap}", t.minute())
            }
        } else {
            format!("{:02}:{:02}", t.hour(), t.minute())
        }
    }
}
