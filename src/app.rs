//! The app's state: what is open, being edited or dragged, and the
//! actions on the calendar that the views and commands share.

use crate::api::{Command, Outcome, Refusal};
use crate::ipc::Shown;
use crate::model::*;
use crate::*;
use chrono::{Datelike, Duration, Local, Months, NaiveDate, NaiveDateTime};
use eframe::egui;
use katlendar_core::reminders::About;
use std::path::PathBuf;

/// How long after a task was let go on the calendar, in minutes, letting it
/// go again puts that drop right rather than starting anew.
const PUT_RIGHT_MIN: i64 = 2;

pub enum Drag {
    Create { anchor: NaiveDateTime, draft: Event },
    Move { id: u64, grab_min: i64 },
    Resize { id: u64 },
}

pub struct EventEdit {
    pub ev: Event,
    pub is_new: bool,
    pub focus: bool,
    /// the block the editor was opened from, in screen points; the window
    /// sits beside it, and without one it keeps its usual corner
    pub anchor_rect: Option<egui::Rect>,
    /// the event as stored when the editor last looked; a change made
    /// elsewhere (a drag, undo) is told apart from the person's own edits
    /// and taken into the editor
    pub base: Option<Event>,
    /// for a task's block, its task, edited in the same window
    pub task: Option<TaskEdit>,
    /// saving lays the event out again on these days, until `ends`
    pub repeat: Repeat,
    pub ends: Ends,
    /// Save or Delete was pressed on one of a repeat's events: the buttons
    /// ask which of them it is for
    pub scope_ask: Option<ScopeFor>,
}

/// What the event editor asks which of a repeat's events it is for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ScopeFor {
    Save,
    Delete,
}

/// What a card of details shows: an event (a task session too) or a task.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PeekOf {
    Event(u64),
    Task(u64),
}

/// The small card of details one click on a block or a task opens beside
/// it; a double click opens the editor instead.
pub struct Peek {
    pub of: PeekOf,
    /// the block or row it came from, in screen points; the card sits beside it
    pub anchor: egui::Rect,
    /// the view and day it was opened on: turning the page closes it
    pub shown: (View, NaiveDate),
    /// opened in this frame: the click that opened it is not a click elsewhere
    pub fresh: bool,
}

/// What a block drawn on the calendar becomes.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum CreateKind {
    Task,
    Event,
    Frame,
}

/// The small window that follows a block drawn on the calendar: it makes
/// the block a task session (the default), a plain event, or a frame.
pub struct CreateEdit {
    pub ev: Event,
    pub kind: CreateKind,
    /// where the block is, in screen points; the window sits beside it
    pub anchor_rect: egui::Rect,
    pub focus: bool,
    /// what a new task gets besides its name: list, importance, notes
    pub task: Task,
    pub due_text: String,
    /// how the block repeats, and when that ends
    pub repeat: Repeat,
    pub ends: Ends,
    /// whether it asks to drop what was typed
    pub asking: bool,
}

impl CreateEdit {
    /// Whether closing it would lose something typed.
    pub fn typed(&self) -> bool {
        let words = [&self.ev.title, &self.ev.notes, &self.due_text];
        words.iter().any(|t| !t.trim().is_empty())
            || self.ev.place.is_some()
            || !self.task.tags.is_empty()
    }

    /// A new task made here goes to `list` unless another is picked.
    pub fn new(ev: Event, kind: CreateKind, anchor_rect: egui::Rect, list: u64) -> Self {
        CreateEdit {
            ev,
            kind,
            anchor_rect,
            focus: true,
            task: Task {
                list,
                ..Default::default()
            },
            due_text: String::new(),
            repeat: Repeat::None,
            ends: Ends::Never,
            asking: false,
        }
    }
}

/// A task list whose look is being changed from the task panel.
pub struct ListEdit {
    pub id: u64,
    /// the corner the little window hangs from
    pub at: egui::Pos2,
    pub fresh: bool,
    /// whether the state before the first change was kept for undo
    pub snapped: bool,
}

/// A task list being made: its look so far and where its little window
/// hangs from.
pub struct NewList {
    pub look: (String, [u8; 3], String),
    pub at: egui::Pos2,
    pub pivot: egui::Align2,
    pub fresh: bool,
}

/// What a button on the compact task rail stands for.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Shelf {
    /// a task list, 0 being the Inbox
    List(u64),
    /// a group pinned above the lists, by its key: "overdue", "today"…
    Due(&'static str),
    /// the Completed list
    Done,
    /// one of the panel's tools, by its icon; never opens a flyer
    Tool(&'static str),
}

/// Where each list's icon sits on the rail and in the panel, kept so the
/// one can turn into the other: the icons glide between the two places
/// while the panel grows out of the rail or shrinks back into it.
/// Places are measured from the panel's outer edge and its top.
#[derive(Default)]
pub struct Morph {
    pub rail: std::collections::HashMap<Shelf, egui::Vec2>,
    pub panel: std::collections::HashMap<Shelf, egui::Vec2>,
    /// icons seen this frame, on the screen, until they are measured
    pub seen: Vec<(Shelf, egui::Pos2)>,
    /// the panel's width when last fully open
    pub width: f32,
    /// how far the task list was scrolled, so the moving panel matches
    pub scroll: f32,
    /// the task list's visible part, measured like the places
    /// the task list's visible part, as y from the panel's top
    pub view: Option<egui::Rangef>,
    /// while the panel moves its headings leave out their icons, which
    /// are drawn gliding instead
    pub moving: bool,
}

/// A list shown beside the compact task rail while its icon is hovered.
pub struct Flyer {
    pub shelf: Shelf,
    /// Opened explicitly, so leaving the icon alone does not close it.
    pub pinned: bool,
    /// how far down the rail the list's icon sits
    pub top: f32,
    /// when the pointer left both the icon and the flyer
    pub away: Option<f64>,
    /// where it was drawn this frame, so the calendar under it takes no drop
    pub rect: egui::Rect,
}

/// The frame editor: a frame being made or changed.
pub struct FrameEdit {
    pub frame: Frame,
    /// when the frame began as a block drawn on the calendar: that block and
    /// where it is on screen, so the window stays beside it
    pub from_block: Option<(Event, egui::Rect)>,
    pub is_new: bool,
    pub until_text: String,
    pub focus: bool,
}

pub struct TaskEdit {
    pub task: Task,
    pub due_text: String,
    pub tags_text: String,
    pub earliest_text: String,
    pub focus: bool,
    /// the task as stored when the editor last looked, as for [`EventEdit::base`]
    pub base: Task,
}

/// The editors; there is only ever one of each open.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Editor {
    Event,
    Task,
    Frame,
}

/// An editor ready to open.
pub enum Opening {
    Event(Box<EventEdit>),
    Task(Box<TaskEdit>),
    Frame(Box<FrameEdit>),
}

/// Whether that file could be neither read nor copied, so that nothing may
/// be saved over it.
fn no_copy(aside: &[SetAside], what: Kept) -> bool {
    aside.iter().any(|a| a.what == what && a.copy.is_none())
}

/// Whether two things that serialize alike are the same, for the parts
/// of a task or an event that the editors change.
fn same_json<T: serde::Serialize>(a: &T, b: &T) -> bool {
    serde_json::to_string(a).ok() == serde_json::to_string(b).ok()
}

impl EventEdit {
    /// Whether the person changed anything here since it was opened (or
    /// since the stored event last changed elsewhere); a new event counts
    /// as changed once it has a name or notes.
    pub fn changed(&self) -> bool {
        let e = &self.ev;
        let mine = match &self.base {
            Some(b) => !same_json(
                &(
                    &e.title,
                    &e.notes,
                    &e.place,
                    &e.side_notes,
                    e.start,
                    e.end,
                    e.all_day,
                    e.calendar,
                    e.color,
                    e.buffer,
                ),
                &(
                    &b.title,
                    &b.notes,
                    &b.place,
                    &b.side_notes,
                    b.start,
                    b.end,
                    b.all_day,
                    b.calendar,
                    b.color,
                    b.buffer,
                ),
            ),
            None => !e.title.trim().is_empty() || !e.notes.trim().is_empty() || e.place.is_some(),
        };
        mine || self.repeat != Repeat::None || self.task.as_ref().is_some_and(|t| t.changed())
    }
}

impl FrameEdit {
    /// Whether the frame differs from `stored`, the one kept; a new frame
    /// (none kept) counts as changed once it has a name.
    pub fn changed(&self, stored: Option<&Frame>) -> bool {
        match stored {
            Some(f) => {
                self.frame != *f
                    || self.until_text.trim() != f.until.map(|d| d.to_string()).unwrap_or_default()
            }
            None => !self.frame.name.trim().is_empty(),
        }
    }
}

impl Editor {
    /// What its window is known by.
    pub fn name(self) -> &'static str {
        match self {
            Editor::Event => "event_editor",
            Editor::Task => "task_editor",
            Editor::Frame => "frame_editor",
        }
    }
    /// The window of its own it has where the system can open one.
    pub fn window_id(self) -> egui::ViewportId {
        egui::ViewportId::from_hash_of(self.name())
    }
}

impl Opening {
    fn editor(&self) -> Editor {
        match self {
            Opening::Event(_) => Editor::Event,
            Opening::Task(_) => Editor::Task,
            Opening::Frame(_) => Editor::Frame,
        }
    }
}

impl TaskEdit {
    /// Whether the person changed anything here since the stored task
    /// was last looked at.
    pub fn changed(&self) -> bool {
        let (t, b) = (&self.task, &self.base);
        let date = |d: Option<NaiveDate>| d.map(|d| d.to_string()).unwrap_or_default();
        !same_json(
            &(
                &t.title,
                &t.notes,
                &t.place,
                t.done,
                t.priority,
                t.duration_min,
                t.list,
                &t.repeat,
                &t.repeat_end,
                t.flexible,
                t.color,
            ),
            &(
                &b.title,
                &b.notes,
                &b.place,
                b.done,
                b.priority,
                b.duration_min,
                b.list,
                &b.repeat,
                &b.repeat_end,
                b.flexible,
                b.color,
            ),
        ) || self.due_text.trim() != date(b.due)
            || self.earliest_text.trim() != date(b.earliest)
            || self
                .tags_text
                .split_whitespace()
                .ne(b.tags.iter().map(String::as_str))
    }

    /// An editor for a task as it is stored.
    pub fn of(t: &Task) -> Self {
        TaskEdit {
            task: t.clone(),
            due_text: t.due.map(|d| d.to_string()).unwrap_or_default(),
            tags_text: t.tags.join(" "),
            earliest_text: t.earliest.map(|d| d.to_string()).unwrap_or_default(),
            focus: true,
            base: t.clone(),
        }
    }

    /// Reads the typed dates and tags into the task; a due date that
    /// can't be read is refused.
    pub fn read_text(&mut self) -> Result<(), ()> {
        let text = self.due_text.trim();
        if text.is_empty() {
            self.task.due = None;
        } else {
            self.task.due = Some(NaiveDate::parse_from_str(text, "%Y-%m-%d").map_err(|_| ())?);
        }
        self.task.tags = self
            .tags_text
            .split_whitespace()
            .map(|t| t.trim_start_matches('#').to_string())
            .filter(|t| !t.is_empty())
            .collect();
        self.task.earliest = NaiveDate::parse_from_str(self.earliest_text.trim(), "%Y-%m-%d").ok();
        Ok(())
    }
}

/// A question about a task's due date, asked in the message at the bottom.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AskDue {
    /// it was put on a later day: does its due date move there?
    Move { task: u64, day: NaiveDate },
    /// it was unscheduled: does its due date go too?
    Remove { task: u64 },
}

pub struct Toast {
    pub text: String,
    /// how long it shows, in seconds from its first draw
    pub life: f64,
    /// when it goes; set on first draw
    pub until: f64,
    pub paused_at: Option<f64>,
    pub undo: bool,
    pub ask_due: Option<AskDue>,
    /// the event it is about, which Show selects
    pub show: Option<u64>,
    /// something went wrong or was refused: drawn with a warning sign
    pub warn: bool,
    /// when it appeared (set on first draw), for the fade
    pub born: f64,
    /// the window it shows in: the one the person acted in. While that one
    /// is not there, the main window shows it.
    pub at: egui::ViewportId,
    /// whether that window has drawn it in this pass
    pub drawn: bool,
}

pub struct App {
    pub data: Data,
    pub view: View,
    pub anchor: NaiveDate,
    pub selected: Option<u64>,
    pub editor: Option<EventEdit>,
    pub task_editor: Option<TaskEdit>,
    /// whether this system shows the editors in windows of their own, as
    /// last seen; without that they sit inside the main window
    pub own_windows: bool,
    /// the editors asking whether to drop their unsaved changes
    pub asking: std::collections::HashSet<Editor>,
    /// what opens once the editor in its way has had its question answered
    pub waiting: std::collections::HashMap<Editor, Opening>,
    pub create: Option<CreateEdit>,
    pub frame_editor: Option<FrameEdit>,
    /// the card of details of a clicked block or task
    pub peek: Option<Peek>,
    pub drag: Option<Drag>,
    pub drag_task: Option<u64>,
    /// where in the task panel it would land, as every section draws it
    pub drag_to: Option<crate::panel::DropAt>,
    /// what the section under the pointer says of that, for the next frame;
    /// None while it is between two of them, where it stays as it was
    pub drag_next: Option<Option<crate::panel::DropAt>>,
    /// a task's name, or one of its subtasks, being changed in place in
    /// the task panel
    pub renaming: Option<crate::panel::Renaming>,
    /// the block a task let go on the calendar has there, and when that was,
    /// while nothing else was changed since
    pub dropped: Option<(u64, NaiveDateTime)>,
    /// the deadline lifted off the calendar's all-day rows, when that is
    /// what `drag_task` carries
    pub drag_due: Option<u64>,
    /// a deadline let go in the hours, waiting for a yes before its session
    /// is planned there
    pub due_plan: Option<crate::views::DuePlan>,
    /// where the deadlines were last drawn, for their motion
    pub due_chips: crate::views::DueChips,
    /// the day whose all-day rows are all shown, however many
    pub all_day_open: Option<NaiveDate>,
    /// where the calendar was drawn last
    pub calendar_at: Option<egui::Rect>,
    /// the events the calendar drew last, for its arrow keys
    pub blocks: Vec<crate::views::Block>,
    /// the time the arrow keys were at last
    pub keys_at: Option<NaiveDateTime>,
    /// where the arrow keys are
    pub keys_on: Option<crate::views::Stop>,
    /// the first day of the page the agenda last showed, and a day it is to
    /// scroll to
    pub agenda_page: Option<NaiveDate>,
    pub agenda_to: Option<NaiveDate>,
    pub ctx_target: Option<u64>,
    /// the frame (and its day) under the last right-click, if no event was
    pub ctx_frame: Option<(u64, NaiveDate)>,
    /// the page sliding (or fading) when the view or its days change
    pub slide: motion::Slide,
    /// the calendar page as last painted, at rest
    pub page_shot: Vec<egui::epaint::ClippedShape>,
    pub last_shown: Option<(View, NaiveDate)>,
    /// test aid: show a right-click menu in a window ("event" or "task")
    pub demo_menu: Option<String>,
    pub ctx_time: Option<NaiveDateTime>,
    pub undo: Vec<Data>,
    /// an undo step has begun and is not committed yet
    in_step: bool,
    /// the data as of the last snapshot or commit
    settled: Data,
    /// files that could not be read at the start and were set aside; told
    /// in a notice until it is closed
    pub set_aside: Vec<crate::model::SetAside>,
    /// the data, or the settings, could not be set aside, so nothing is
    /// written over that file
    keep_data: bool,
    keep_settings: bool,
    pub toast: Option<Toast>,
    pub feedback: Option<crate::feedback::State>,
    pub show_prefs: bool,
    pub settings_page: settings::Page,
    pub settings_query: String,
    pub shortcut_query: String,
    pub sub_kind: u8,
    pub new_cal_name: String,
    pub confirm_remove: Option<u64>,
    /// whether the settings, in a window of their own, are what the person
    /// is using
    pub prefs_focused: bool,
    pub command_bar: Option<String>,
    pub command_focus: bool,
    /// the row of the command bar that Enter takes
    pub command_mark: usize,
    pub new_task_text: String,
    pub new_task_open: bool,
    pub new_task_focus: bool,
    /// the list the new-task bar adds to (0 = Inbox)
    pub new_task_list: u64,
    pub quick_nav: bool,
    pub sub_url: String,
    pub sub_name: String,
    /// what is being synced, what waits after a failure, access tokens
    pub sync: crate::sync::SyncEngine,
    pub sync_tx: std::sync::mpsc::Sender<SyncDone>,
    pub sync_rx: std::sync::mpsc::Receiver<SyncDone>,
    pub synced_on_start: bool,
    pub last_auto_sync: f64,
    /// when the vaults were last looked through, on the same clock
    pub last_vault_look: f64,
    /// the last check for a newer version, and when it was started
    pub update: crate::update::Check,
    pub update_at: Option<f64>,
    /// the notice of a newer version was closed for this session
    pub update_hidden: bool,
    pub was_focused: bool,
    /// the "connect an account" form
    pub acct_server: String,
    pub acct_user: String,
    pub acct_pass: String,
    pub acct_error: Option<String>,
    /// the form for a folder of Obsidian notes
    pub vault_form: VaultOptions,
    /// synced events and tasks as the server last knew them, to tell what
    /// was changed here since
    pub shadow: crate::edits::Shadow,
    /// something was changed here that a server should hear of, and when
    pub outbox_changed: Option<f64>,
    /// a Nextcloud sign-in is waiting for the browser: its page, and the
    /// switch that calls it off
    pub nextcloud_wait: Option<(String, std::sync::Arc<std::sync::atomic::AtomicBool>)>,
    /// what a waiting GitHub sign-in asks for
    pub github_step: Option<crate::syncing::GitHubStep>,
    /// the Google sign-in form
    pub g_email: String,
    pub g_client_id: String,
    pub g_secret: String,
    /// the Microsoft sign-in form
    pub ms_email: String,
    pub ms_client_id: String,
    /// the Proton sign-in form; the passwords are cleared once signed in
    pub pr_user: String,
    pub pr_pass: String,
    pub pr_code: String,
    pub pr_second: String,
    /// the token of a check Proton asked for, for the next try
    pub pr_human: Option<String>,
    pub pr_busy: bool,
    pub side_scroll: f32,
    /// how far the hours are scrolled, and where their top edge is on screen
    pub grid_scroll: (f32, f32),
    /// while a zoom is under way: the hour height it heads for, how far
    /// below the grid's top the mouse was, and the exact height reached so far
    pub zoom_goal: Option<(f32, f32, f32)>,
    /// set while the window is too narrow for the panel and several days:
    /// whether the panel was open, and the view, to put back afterwards
    pub compact: Option<(bool, View)>,
    /// the panel was folded only because the days had no room beside it
    pub panel_folded: bool,
    /// the window width and the number of days that was last decided for
    pub room_for: Option<(i32, usize)>,
    /// the font family and text size now in use; None until first set
    pub font_applied: Option<(String, f32)>,
    /// installed font families, listed once the settings ask for them
    pub font_names: Option<Vec<String>>,
    pub sort_by: usize,
    pub filter_tag: Option<String>,
    /// the name of a list being added, and whether its field just appeared
    pub new_list_draft: Option<NewList>,
    /// the + button acts as if clicked once, for a picture
    pub click_new_list: bool,
    pub list_edit: Option<ListEdit>,
    pub flyer: Option<Flyer>,
    pub morph: Morph,
    /// the name typed for a new list in the settings
    pub new_list_name: String,
    /// tags ticked in the settings, in lower case, and the name to give them
    pub tag_sel: std::collections::HashSet<String>,
    pub tag_to: String,
    pub collapsed: std::collections::HashSet<String>,
    pub scroll_to: Option<f32>,
    pub clipboard: Option<Event>,
    /// the command whose new shortcut is being typed in settings
    pub recording: Option<Cmd>,
    pub shot: Option<PathBuf>,
    pub frames: u32,
    pub pal: Palette,
    /// the icon in the system tray, when there is a tray
    pub tray: Option<crate::tray::Tray>,
    /// the tray has been asked for (Windows and macOS start it in the first frame)
    pub tray_tried: bool,
    /// the window is hidden to the tray (on Linux: closed, the app still running)
    pub hidden: bool,
    /// started at login: the window is to go to the tray at once (Windows
    /// and macOS; on Linux none is opened)
    pub start_hidden: bool,
    /// the window closes to quit, not to hide
    pub quitting: bool,
    /// the window has just opened, the first time or again from the tray
    pub fresh_window: bool,
    /// a command to run once the window opens again from the tray
    pub after_open: Option<Cmd>,
    /// This window is to come to the front: Katlendar was opened again
    /// while something here was being edited, or another program asked to
    /// see an event or a task; with that program's leave to come forward
    /// (Wayland's activation token)
    pub come_forward: Option<Option<String>>,
    /// the window's size, so it opens again from the tray as it was
    pub window_size: Option<egui::Vec2>,
    /// The local IPC endpoint, owned by the GUI process while it is running.
    pub ipc: Option<crate::ipc::Server>,
    /// The local HTTP API, while Settings › MCP has it on.
    pub local_api: LocalApi,
    /// wakes the app, whether it has a window or waits in the tray
    pub waker: crate::notify::Waker,
    /// reminders as notifications; None for a picture
    pub remind: Option<crate::reminding::Reminding>,
    /// when the app started, for `sync_time`
    pub started: std::time::Instant,
    /// what the window shows of the focus timer beside its data
    pub focus: crate::focus::Shown,
}

/// The local HTTP API as the window runs it.
#[derive(Default)]
pub struct LocalApi {
    pub running: Option<crate::http::Running>,
    /// the port it was last started on, or failed to start on; None while off
    pub applied: Option<u16>,
    /// why it could not start, shown on the settings page
    pub error: Option<String>,
}

impl App {
    pub fn new(shot: Option<PathBuf>) -> Self {
        let (sync_tx, sync_rx) = std::sync::mpsc::channel();
        let today = Local::now().date_naive();
        let (mut data, mut set_aside) = if shot.is_some() {
            (Data::sample(today), vec![])
        } else {
            let (data, mut aside) = Data::load_or_sample(today);
            aside.extend(crate::secrets::unreadable());
            (data, aside)
        };
        if let Some(what) = shot.as_ref().and(testaid::get().unreadable.as_deref()) {
            use crate::model::Why;
            for one in what.split(',') {
                let (file, why) = one.split_once('-').unwrap_or((one, ""));
                let why = match why {
                    "shut" => Why::Shut,
                    "unknown" => Why::Unknown,
                    _ => Why::Damaged,
                };
                let what = match file {
                    "settings" => Kept::Settings,
                    "passwords" => Kept::Passwords,
                    _ => Kept::Data,
                };
                set_aside.push(SetAside::example(what, why));
            }
        }
        // for screenshots of a map: the sample places at a spot
        if let Some(geo) = testaid::get().geo.filter(|_| shot.is_some()) {
            for p in data.events.iter_mut().filter_map(|e| e.place.as_mut()) {
                p.geo = Some(geo);
            }
        }
        if let Some(n) = testaid::get().calendars.filter(|_| shot.is_some()) {
            testaid::many_calendars(&mut data, n);
        }
        // for screenshots of the settings: a signed-in account to look at
        if shot.is_some() && testaid::get().demo_account {
            data.accounts.push(Account {
                id: 900,
                server: "https://cloud.example.org".into(),
                username: "sam".into(),
                home: Some("https://cloud.example.org/dav/calendars/sam/".into()),
                last_sync: Some(tr("Wed, Nov 11, 10:28").into()),
                error: None,
                ..Default::default()
            });
            for (i, (name, color, visible)) in [
                (tr("Home"), EVENT_COLORS[6].0, true),
                (tr("Team"), EVENT_COLORS[2].0, true),
                (tr("Holidays"), EVENT_COLORS[12].0, false),
            ]
            .into_iter()
            .enumerate()
            {
                data.calendars.push(Calendar {
                    id: 901 + i as u64,
                    name: name.into(),
                    color,
                    visible,
                    account: Some(900),
                    remote_id: Some(format!("https://cloud.example.org/dav/calendars/sam/{i}/")),
                    read_only: i == 2,
                    holds_tasks: i < 2,
                    ..Default::default()
                });
            }
        }
        if shot.is_some() && testaid::get().demo_account {
            data.lists.push(TaskList {
                id: 910,
                name: tr("Shopping").into(),
                color: EVENT_COLORS[4].0,
                account: Some(900),
                remote_id: Some("https://cloud.example.org/dav/calendars/sam/shopping/".into()),
                ..Default::default()
            });
            data.lists.push(TaskList {
                id: 911,
                name: tr("Home").into(),
                color: EVENT_COLORS[6].0,
                account: Some(900),
                remote_id: Some("https://cloud.example.org/dav/calendars/sam/0/".into()),
                ..Default::default()
            });
            // and a Todoist one, whose project shows Todoist's logo
            data.accounts.push(Account {
                id: 920,
                server: crate::sync::todoist::API.into(),
                username: "Todoist".into(),
                home: Some(crate::sync::todoist::API.into()),
                todoist: true,
                ..Default::default()
            });
            data.lists.push(TaskList {
                id: 921,
                name: tr("Errands").into(),
                color: [0xdb, 0x40, 0x35],
                account: Some(920),
                remote_id: Some("6Jf8VQXxpwv56VQ7".into()),
                ..Default::default()
            });
            // and a ClickUp one, whose List shows ClickUp's logo
            data.accounts.push(Account {
                id: 930,
                server: crate::sync::clickup::API.into(),
                username: "ClickUp".into(),
                home: Some(crate::sync::clickup::API.into()),
                clickup: true,
                ..Default::default()
            });
            data.lists.push(TaskList {
                id: 931,
                name: tr("Launch").into(),
                color: [0x7b, 0x68, 0xee],
                account: Some(930),
                remote_id: Some("901234567890".into()),
                ..Default::default()
            });
            // and a GitHub one, with an issue, two pull requests and one to
            // review in its list
            data.accounts.push(Account {
                id: 950,
                server: crate::sync::github::API.into(),
                username: "GitHub".into(),
                home: Some(crate::sync::github::API.into()),
                github: true,
                ..Default::default()
            });
            data.lists.push(TaskList {
                id: 951,
                name: "GitHub".into(),
                color: EVENT_COLORS[2].0,
                account: Some(950),
                remote_id: Some(crate::sync::github::ASSIGNED.into()),
                read_only: true,
                ..Default::default()
            });
            for (id, title, tag, kind) in [
                (952, tr("Crash when the window closes"), "bug", "issues"),
                (953, tr("Faster start"), "speed", "pull"),
                (956, tr("Clearer error messages"), "ui", "pull"),
                (955, tr("Smaller download"), "review", "pull"),
            ] {
                let link = format!("[sam/demo#{id}](https://github.com/sam/demo/{kind}/{id})");
                data.tasks.push(Task {
                    id,
                    title: title.into(),
                    notes: link,
                    tags: vec![tag.into()],
                    list: 951,
                    uid: Some(id.to_string()),
                    href: Some(format!("https://api.github.com/repos/sam/demo/issues/{id}")),
                    // the date of its milestone
                    due: today.succ_opt().filter(|_| id == 952),
                    ..Default::default()
                });
            }
            // and a folder of Obsidian notes
            data.accounts.push(Account {
                id: 940,
                server: crate::sync::vault::ADDRESS.into(),
                username: "Notes".into(),
                home: Some(crate::sync::vault::ADDRESS.into()),
                vault: Some(VaultOptions {
                    folder: "/home/sam/Notes".into(),
                    ..Default::default()
                }),
                ..Default::default()
            });
            data.lists.push(TaskList {
                id: 941,
                name: "Notes".into(),
                color: [0x7c, 0x3a, 0xed],
                account: Some(940),
                remote_id: Some("vault".into()),
                ..Default::default()
            });
            data.tasks.push(Task {
                id: 942,
                title: tr("Plan the trip").into(),
                list: 941,
                due: today.succ_opt(),
                notes: format!(
                    "- [x] {}\n- [ ] {}\n    - [ ] {}",
                    tr("Pick the dates"),
                    tr("Book the train"),
                    tr("Ask about the bikes")
                ),
                etag: Some(r#"{"path":"Trips/Coast.md","note":true,"sum":""}"#.into()),
                ..Default::default()
            });
        }
        // for a picture of the question before signing out or unsubscribing
        if let Some(what) = testaid::get()
            .ask_remove
            .as_ref()
            .filter(|_| shot.is_some())
        {
            let to = if what == "feed" { 940 } else { 901 };
            if to == 940 {
                data.calendars.push(Calendar {
                    id: to,
                    name: tr("Football").into(),
                    color: EVENT_COLORS[3].0,
                    visible: true,
                    read_only: true,
                    url: Some("https://example.org/football.ics".into()),
                    last_sync: Some(tr("Wed, Nov 11, 10:28").into()),
                    ..Default::default()
                });
            } else {
                let planned = data.events.iter().find_map(|e| e.task_id);
                if let Some(t) = planned.and_then(|t| data.task_mut(t)) {
                    (t.list, t.dirty) = (910, true);
                }
            }
            let free = data.events.iter_mut().filter(|e| e.task_id.is_none());
            for (i, e) in free.take(5).enumerate() {
                e.calendar = to;
                e.dirty = to == 901 && i == 0;
            }
        }
        if let (Some(_), Some((color, name))) = (&shot, &testaid::get().label) {
            if let Some(e) = data
                .events
                .iter_mut()
                .find(|e| e.task_id.is_none() && !e.all_day)
            {
                let uid = e.uid.get_or_insert_with(|| "demo-label".into()).clone();
                let cal = e.calendar;
                if let Some(c) = data.calendar_mut(cal) {
                    c.labels.push(crate::model::EventLabel {
                        id: "demo".into(),
                        name: name.clone(),
                        color: *color,
                    });
                    c.event_labels.insert(uid, "demo".into());
                }
            }
        }
        if shot.is_some() && testaid::get().blocks_dynamic {
            data.prefs.block_scheme = crate::model::BlockScheme::Dynamic;
        }
        if shot.is_some() && testaid::get().maps_google {
            data.prefs.map_provider = crate::model::MapProvider::Google;
        }
        if shot.is_none() {
            crate::maps::tidy();
            crate::maps::google::load_key(data.prefs.plaintext_secrets);
        }
        crate::maps::osm::set_server(&data.prefs.photon_server);
        // where the person left off, or the views they picked to start on
        let p = &data.prefs;
        let resume = p.start_last_view && shot.is_none();
        let view = p.last_view.filter(|_| resume).unwrap_or(p.initial_view);
        let collapsed = data.prefs.folded.iter().cloned().collect();
        let scroll = match p.last_scroll_h.filter(|_| resume) {
            Some(h) => h * p.hour_height(),
            None => {
                (opening_scroll_min(Self::now()) - p.grid_start_h * 60) as f32 / 60.0
                    * p.hour_height()
            }
        };
        let ipc = if shot.is_none() {
            match crate::ipc::Server::bind() {
                Ok(server) => Some(server),
                Err(error) => {
                    eprintln!("could not start Katlendar IPC server: {error:?}");
                    None
                }
            }
        } else {
            None
        };
        let settled = data.clone();
        let mut app = App {
            data,
            view,
            anchor: today,
            selected: None,
            editor: None,
            task_editor: None,
            own_windows: true,
            asking: Default::default(),
            waiting: Default::default(),
            create: None,
            frame_editor: None,
            peek: None,
            drag: None,
            drag_task: None,
            dropped: None,
            drag_to: None,
            drag_next: None,
            renaming: None,
            drag_due: None,
            due_plan: None,
            due_chips: Default::default(),
            all_day_open: None,
            calendar_at: None,
            blocks: vec![],
            keys_at: None,
            keys_on: None,
            agenda_page: None,
            agenda_to: None,
            ctx_target: None,
            ctx_frame: None,
            slide: motion::Slide::default(),
            page_shot: vec![],
            last_shown: None,
            demo_menu: testaid::get().show_menu.clone(),
            ctx_time: None,
            undo: vec![],
            in_step: false,
            settled,
            keep_data: no_copy(&set_aside, Kept::Data),
            keep_settings: no_copy(&set_aside, Kept::Settings),
            set_aside,
            toast: None,
            feedback: None,
            show_prefs: false,
            settings_page: settings::Page::General,
            settings_query: String::new(),
            shortcut_query: String::new(),
            sub_kind: 0,
            new_cal_name: String::new(),
            confirm_remove: None,
            prefs_focused: false,
            command_bar: None,
            command_focus: false,
            command_mark: 0,
            new_task_text: String::new(),
            new_task_open: false,
            new_task_focus: false,
            new_task_list: 0,
            quick_nav: false,
            sub_url: String::new(),
            sub_name: String::new(),
            sync: Default::default(),
            sync_tx,
            sync_rx,
            synced_on_start: false,
            update: Default::default(),
            update_at: None,
            update_hidden: false,
            last_auto_sync: 0.0,
            last_vault_look: 0.0,
            was_focused: true,
            acct_server: String::new(),
            acct_user: String::new(),
            acct_pass: String::new(),
            acct_error: None,
            vault_form: VaultOptions::default(),
            shadow: Default::default(),
            outbox_changed: None,
            nextcloud_wait: None,
            github_step: None,
            g_email: String::new(),
            g_client_id: String::new(),
            g_secret: String::new(),
            ms_email: String::new(),
            ms_client_id: String::new(),
            pr_user: String::new(),
            pr_pass: String::new(),
            pr_code: String::new(),
            pr_second: String::new(),
            pr_human: None,
            pr_busy: false,
            side_scroll: 0.0,
            grid_scroll: (scroll.max(0.0), 0.0),
            zoom_goal: None,
            compact: None,
            panel_folded: false,
            room_for: None,
            font_applied: None,
            font_names: None,
            sort_by: 0,
            filter_tag: None,
            new_list_draft: None,
            click_new_list: false,
            list_edit: None,
            flyer: None,
            morph: Morph::default(),
            new_list_name: String::new(),
            tag_sel: Default::default(),
            tag_to: String::new(),
            collapsed,
            scroll_to: Some(scroll.max(0.0)),
            clipboard: None,
            recording: None,
            shot,
            frames: 0,
            pal: Palette::new(true),
            tray: None,
            tray_tried: false,
            hidden: false,
            start_hidden: false,
            quitting: false,
            fresh_window: true,
            after_open: None,
            come_forward: None,
            window_size: None,
            ipc,
            local_api: LocalApi::default(),
            remind: None,
            waker: Default::default(),
            started: std::time::Instant::now(),
            focus: Default::default(),
        };
        if app.shot.is_none() {
            app.remind = Some(crate::reminding::Reminding::start(app.waker.clone()));
        }
        // test aids for pictures of the new windows and layouts
        let aid = testaid::get();
        if aid.panel_right {
            app.data.prefs.sidebar_side = PanelSide::Right;
        }
        if app.shot.is_some() {
            match aid.theme.as_deref() {
                Some("light") => app.data.prefs.theme = Theme::Light,
                Some("dark") => app.data.prefs.theme = Theme::Dark,
                _ => {}
            }
            if let Some(d) = aid.first_day {
                app.data.prefs.first_day = d;
            }
            if let Some(m) = aid.slot {
                app.data.prefs.slot_min = m;
            }
        }
        if let Some(f) = &aid.font {
            app.data.prefs.font = f.clone();
        }
        if let Some(v) = &aid.show_newtask {
            let list = app
                .data
                .lists
                .iter()
                .find(|l| l.name.eq_ignore_ascii_case(v))
                .map_or(0, |l| l.id);
            app.open_new_task(list);
        }
        if let Some(t) = &aid.quick {
            app.open_new_task(0);
            app.new_task_text = t.clone();
        }
        if let Some((title, file)) = aid.notes.as_deref().and_then(|v| v.rsplit_once('=')) {
            let text = std::fs::read_to_string(file).unwrap_or_default();
            if let Some(t) = app.data.tasks.iter_mut().find(|t| t.title == title) {
                t.notes = text;
            }
        }
        if let Some((title, parent)) = aid.under.as_deref().and_then(|v| v.split_once('=')) {
            app.data.tasks.iter_mut().for_each(|t| t.due = None);
            let list = app.data.tasks.iter_mut().find(|t| t.title == parent);
            let list = list.map(|t| {
                t.href = Some("parent".into());
                t.list
            });
            let child = app.data.tasks.iter_mut().find(|t| t.title == title);
            if let (Some(list), Some(t)) = (list, child) {
                (t.parent_href, t.list) = (Some("parent".into()), list);
            }
        }
        if let Some(v) = &aid.rename {
            let (title, sub) = match v.rsplit_once('#') {
                Some((t, n)) => (t, n.parse::<usize>().ok()),
                None => (v.as_str(), None),
            };
            if let Some(t) = app.data.tasks.iter().find(|t| t.title == title) {
                let words = match sub {
                    Some(i) => crate::checklist::Checklist::read(&t.notes)
                        .items
                        .get(i)
                        .map(|s| s.text.clone())
                        .unwrap_or_default(),
                    None => t.title.clone(),
                };
                let section = match t.due {
                    Some(d) if d < Self::now().date() => "overdue".into(),
                    _ => format!("list{}", t.list),
                };
                app.renaming = Some(crate::panel::Renaming::new(
                    t.id,
                    sub.map(crate::subtasks::Typed::Item),
                    &section,
                    &words,
                ));
            }
        }
        if let Some(title) = &aid.show_task {
            if let Some(id) = app
                .data
                .tasks
                .iter()
                .find(|t| &t.title == title)
                .map(|t| t.id)
            {
                app.edit_task(id);
            }
        }
        if aid.grey {
            // scheduled tasks are done and every frame skips the day after today
            let ids: Vec<u64> = app.data.events.iter().filter_map(|e| e.task_id).collect();
            for t in app.data.tasks.iter_mut().filter(|t| ids.contains(&t.id)) {
                t.done = true;
            }
            for f in app.data.frames.iter_mut() {
                f.skip.push(today + Duration::days(1));
            }
        }
        if aid.buffers {
            if let Some(c) = app
                .data
                .calendars
                .iter()
                .find(|c| c.name == "Work")
                .map(|c| c.id)
            {
                *app.data.prefs.buffer_mut(c) = CalBuffer {
                    calendar: c,
                    enabled: true,
                    before_min: 30,
                    after_min: 15,
                };
            }
            // and the first lunch has its own: half an hour after
            if let Some(e) = app
                .data
                .events
                .iter_mut()
                .filter(|e| e.title == "Lunch")
                .min_by_key(|e| e.start)
            {
                e.buffer = Some(EventBuffer {
                    before_min: 0,
                    after_min: 30,
                });
            }
        }
        if let Some(what) = aid.focus.as_ref().filter(|_| app.shot.is_some()) {
            app.focus_demo(what);
        }
        if app.shot.is_some() && aid.plan {
            let now = App::now();
            let ahead = |e: &&Event| e.task_id.is_some() && e.start > now;
            if let Some(e) = app.data.events.iter().filter(ahead).min_by_key(|e| e.start) {
                let (start, end) = (e.start, e.end);
                let id = app.data.new_id();
                app.data.events.push(Event {
                    id,
                    title: "Team call".into(),
                    start,
                    end,
                    ..Default::default()
                });
            }
            for t in app.data.tasks.iter_mut() {
                t.flexible = true;
            }
            app.plan(&egui::Context::default(), None);
        }
        app.click_new_list = app.shot.is_some() && aid.new_list;
        app.quick_nav = app.shot.is_some() && aid.go_to;
        if let Some((v, name)) = aid.flyer.as_ref().filter(|_| app.shot.is_some()) {
            if let Some(l) = app
                .data
                .lists
                .iter_mut()
                .find(|l| l.name.eq_ignore_ascii_case(v))
            {
                if let Some(n) = name {
                    l.name = n.clone();
                }
                app.flyer = Some(Flyer {
                    pinned: false,
                    shelf: Shelf::List(l.id),
                    top: 120.0,
                    away: None,
                    rect: egui::Rect::NOTHING,
                });
            }
        }
        if let Some(v) = &aid.list_edit {
            let id = app
                .data
                .lists
                .iter()
                .find(|l| l.name.eq_ignore_ascii_case(v))
                .map_or(0, |l| l.id);
            if let Some(l) = app.data.lists.iter_mut().find(|l| l.id == id) {
                l.icon = icons::LIST_ICONS[1].to_string();
            }
            app.list_edit = Some(ListEdit {
                id,
                at: egui::pos2(400.0, 330.0),
                fresh: true,
                snapped: true,
            });
        }
        if let Some(kind) = aid.show_create {
            let hour = aid.create_at;
            let start = today.and_hms_opt(hour, 0, 0).unwrap();
            app.open_create(
                start,
                60,
                egui::Rect::from_min_size(egui::pos2(700.0, 300.0), egui::vec2(150.0, 100.0)),
            );
            if kind == testaid::Create::Frame {
                if let Some(c) = app.create.take() {
                    app.open_new_frame(
                        today,
                        hour as i64 * 60,
                        hour as i64 * 60 + 60,
                        c.ev.calendar,
                        String::new(),
                        Some((c.ev.clone(), c.anchor_rect)),
                    );
                }
            }
        }
        if let Some((title, _)) = app.shot.as_ref().and(aid.drag.as_ref()) {
            app.drag_task = app
                .data
                .tasks
                .iter()
                .find(|t| t.title.contains(title.as_str()))
                .map(|t| t.id);
        }
        if let Some(what) = app.shot.as_ref().and(aid.due.as_deref()) {
            app.demo_due(what);
        }
        if let Some(v) = app.shot.as_ref().and(aid.update.as_ref()) {
            app.update = crate::update::Check::Found(crate::update::Release {
                version: v.clone(),
                url: crate::update::RELEASES_PAGE.into(),
            });
        }
        if app.shot.is_some() && aid.show_feedback {
            app.open_feedback();
        }
        if app.shot.is_some() && aid.show_frame {
            if let Some(id) = app.data.frames.first().map(|f| f.id) {
                app.edit_frame(id);
            }
        }
        app
    }

    /// The current time; KATLENDAR_NOW=2026-11-11T10:30 overrides it for testing.
    pub fn now() -> NaiveDateTime {
        if let Some(t) = testaid::get().now {
            return t;
        }
        Local::now().naive_local()
    }

    /// Begins an undo step: what is changed from here to the next `commit`
    /// is what undo takes back. A change without a snapshot before it, such
    /// as a setting, is no step, and undo leaves it alone.
    pub fn snapshot(&mut self) {
        self.dropped = None;
        self.settle();
        self.undo.push(self.data.clone());
        if self.undo.len() > 50 {
            self.undo.remove(0);
        }
        self.in_step = true;
    }

    /// Goes on with the last undo step, for a change that belongs to it but
    /// comes after its `commit`. Called before the change.
    pub fn same_step(&mut self) {
        self.settle();
        self.in_step = true;
    }

    /// Ends an undo step that came to nothing and drops it. Gives back the
    /// data from before it.
    pub fn drop_step(&mut self) -> Option<Data> {
        self.in_step = false;
        self.undo.pop()
    }

    /// Ends the undo step that is open. With none open, what changed since
    /// the last time was no step, and goes into the steps kept, so undoing
    /// one of them doesn't take it back.
    fn settle(&mut self) {
        if !std::mem::take(&mut self.in_step) {
            crate::carry::carry(&self.settled, &self.data, &mut self.undo);
        }
        self.settled = self.data.clone();
    }

    pub fn commit(&mut self) {
        self.note_edits();
        self.settle();
        self.save();
    }

    /// Saves what the background work changed since `before`. It is no undo
    /// step, also when it arrives in the middle of one, such as a drag.
    pub fn commit_synced(&mut self, before: &Data) {
        self.reshadow();
        if !self.in_step {
            return self.commit();
        }
        self.note_edits();
        crate::carry::carry(before, &self.data, &mut self.undo);
        self.save();
    }

    /// Writes the data and settings, with the task panel as the person
    /// left it: open or folded to the rail (not as a narrow window forced
    /// it), and which of its lists are folded.
    pub fn save(&mut self) {
        if self.shot.is_some() || self.keep_data {
            return;
        }
        let mut folded: Vec<String> = self
            .collapsed
            .iter()
            .filter(|k| !k.starts_with("fly"))
            .cloned()
            .collect();
        folded.sort();
        self.data.prefs.folded = folded;
        let now = self.data.prefs.sidebar_open;
        // the view as the person left it, not as a narrow window forced it
        self.data.prefs.last_view = Some(self.compact.map_or(self.view, |c| c.1));
        self.data.prefs.last_scroll_h = Some(self.grid_scroll.0 / self.data.prefs.hour_height());
        if let Some((open, _)) = self.compact {
            self.data.prefs.sidebar_open = open;
        }
        self.data.prefs.sidebar_open |= self.panel_folded;
        if self.keep_settings {
            let _ = self.data.save_data(&crate::model::data_path());
        } else {
            self.data.save();
        }
        self.data.prefs.sidebar_open = now;
        if let Some(r) = &mut self.remind {
            r.changed();
        }
    }

    pub fn say(&mut self, ctx: &egui::Context, text: impl Into<String>, undo: bool) {
        let grace = self.data.prefs.undo_grace_s as f64;
        let undo = undo && grace > 0.0;
        self.toast = Some(Toast {
            paused_at: None,
            text: text.into(),
            life: if undo { grace } else { 4.0 },
            until: f64::INFINITY,
            undo,
            ask_due: None,
            show: None,
            warn: false,
            born: -1.0,
            at: ctx.viewport_id(),
            drawn: false,
        });
    }

    /// Says what came of something that ran in the background: in the
    /// settings while the person is using those, else in the main window.
    pub fn say_later(&mut self, ctx: &egui::Context, text: impl Into<String>) {
        self.say(ctx, text, false);
        if self.prefs_focused {
            self.show_message_in(crate::settings::window_id());
        }
    }

    /// The message just made shows in that window instead.
    pub fn show_message_in(&mut self, window: egui::ViewportId) {
        if let Some(t) = self.toast.as_mut().filter(|t| t.born < 0.0) {
            t.at = window;
        }
    }

    /// A toast for something refused or wrong, that should catch the eye.
    pub fn warn(&mut self, ctx: &egui::Context, text: impl Into<String>) {
        self.toast = Some(Toast {
            paused_at: None,
            text: text.into(),
            life: 5.0,
            until: f64::INFINITY,
            undo: false,
            ask_due: None,
            show: None,
            warn: true,
            born: -1.0,
            at: ctx.viewport_id(),
            drawn: false,
        });
    }

    pub fn do_undo(&mut self, ctx: &egui::Context) {
        // a setting changed a moment ago may not be saved yet
        if !self.in_step {
            self.settle();
        }
        if let Some(d) = self.drop_step() {
            // undo puts back the calendar and tasks, not the panel
            let open = self.data.prefs.sidebar_open;
            let now = std::mem::replace(&mut self.data, d);
            let ticked = now.focus_ticked();
            self.data.prefs.sidebar_open = open;
            // what still has to be deleted on a server is not the step's,
            // but for what the step brings back
            self.data.outbox = now.outbox;
            if self.shadow.take_back(&mut self.data, &self.sync.syncing) {
                self.outbox_changed = Some(f64::NAN);
            }
            self.data.dropped = now.dropped;
            // the focus timer goes on: time that passed can't be undone, but
            // a tick that ended it can
            self.data.focus = now.focus;
            if ticked {
                self.data
                    .focus_go_on(katlendar_core::focus::instant(Self::now()));
            }
            self.data.next_id = self.data.next_id.max(now.next_id);
            // the steps before this one know nothing of it
            self.settled = self.data.clone();
            self.selected = None;
            self.commit();
            // the private link of a calendar that is back was forgotten
            let back: Vec<u64> = self
                .data
                .calendars
                .iter()
                .filter(|c| c.url_secret && !now.calendars.iter().any(|n| n.id == c.id))
                .map(|c| c.id)
                .collect();
            self.keep_links_of(ctx, &back);
            self.say(ctx, tr("Undone"), false);
        }
    }

    /// The days shown by the current view.
    pub fn visible_days(&self) -> Vec<NaiveDate> {
        let p = &self.data.prefs;
        let weekend_ok =
            |d: &NaiveDate| p.weekends_visible || d.weekday().num_days_from_monday() < 5;
        match self.view {
            View::Days(n) => (0..n as i64)
                .map(|i| self.anchor + Duration::days(i))
                .collect(),
            View::Week | View::Agenda => {
                let s = p.week_start(self.anchor);
                (0..7)
                    .map(|i| s + Duration::days(i))
                    .filter(weekend_ok)
                    .collect()
            }
            View::TwoWeeks => {
                let s = p.week_start(self.anchor);
                (0..14)
                    .map(|i| s + Duration::days(i))
                    .filter(weekend_ok)
                    .collect()
            }
            View::Month => {
                let first = self.anchor.with_day(1).unwrap();
                let s = p.week_start(first);
                (0..42)
                    .map(|i| s + Duration::days(i))
                    .filter(weekend_ok)
                    .collect()
            }
        }
    }

    pub fn step(&mut self, dir: i64) {
        self.anchor = match self.view {
            View::Days(n) => self.anchor + Duration::days(dir * n as i64),
            View::Week | View::Agenda => self.anchor + Duration::days(7 * dir),
            View::TwoWeeks => self.anchor + Duration::days(14 * dir),
            View::Month => {
                let first = self.anchor.with_day(1).unwrap();
                if dir > 0 {
                    first.checked_add_months(Months::new(1)).unwrap_or(first)
                } else {
                    first.checked_sub_months(Months::new(1)).unwrap_or(first)
                }
            }
        };
    }

    /// Opens the small create window beside a block drawn on the calendar.
    /// Whether the window beside a drawn block is up, as a task, an event
    /// or a frame: there is only ever one.
    pub fn block_window_open(&self) -> bool {
        self.create.is_some()
            || self
                .frame_editor
                .as_ref()
                .is_some_and(|f| f.from_block.is_some())
    }

    /// Closes the window beside a drawn block, whichever kind it shows. With
    /// something typed in it, it asks instead, and this gives false.
    pub fn leave_block_window(&mut self) -> bool {
        if let Some(c) = self.create.as_mut().filter(|c| c.typed()) {
            c.asking = true;
            return false;
        }
        let new_frame = |f: &&FrameEdit| f.from_block.is_some();
        if let Some(f) = self.frame_editor.as_ref().filter(new_frame) {
            if !f.frame.name.trim().is_empty() {
                self.asking.insert(Editor::Frame);
                return false;
            }
            self.asking.remove(&Editor::Frame);
            self.frame_editor = None;
        }
        self.create = None;
        true
    }

    pub fn open_create(&mut self, start: NaiveDateTime, mins: i64, anchor_rect: egui::Rect) {
        if !self.leave_block_window() {
            return;
        }
        let id = self.data.new_id();
        self.create = Some(CreateEdit::new(
            Event {
                id,
                title: String::new(),
                start,
                end: start + Duration::minutes(mins),
                all_day: false,
                calendar: self.data.default_calendar(),
                notes: String::new(),
                task_id: None,
                color: None,
                ..Default::default()
            },
            CreateKind::Task,
            anchor_rect,
            self.data.default_list(),
        ));
        self.close_inline_editor();
        self.selected = None;
        self.peek = None;
    }

    /// Opens the frame editor on a new frame for `start_min..end_min` of a
    /// day: on weekdays it repeats Monday to Friday, on a weekend day just
    /// on that weekday. Subscribed calendars never get frames.
    pub fn open_new_frame(
        &mut self,
        day: NaiveDate,
        start_min: i64,
        end_min: i64,
        calendar: u64,
        name: String,
        from_block: Option<(Event, egui::Rect)>,
    ) {
        let calendar = if self.data.calendar(calendar).is_some_and(|c| c.is_local()) {
            calendar
        } else {
            self.data.first_own_calendar()
        };
        let days = if day.weekday().num_days_from_monday() < 5 {
            FRAME_WEEKDAYS
        } else {
            day_bit(day)
        };
        let id = self.data.new_id();
        self.open_editor(Opening::Frame(Box::new(FrameEdit {
            frame: Frame {
                id,
                name,
                calendar,
                start_min,
                end_min: end_min.max(start_min + 15),
                days,
                from: day,
                ..Default::default()
            },
            from_block,
            is_new: true,
            until_text: String::new(),
            focus: true,
        })));
        self.selected = None;
    }

    pub fn edit_frame(&mut self, id: u64) {
        if let Some(f) = self.data.frame(id).cloned() {
            self.open_editor(Opening::Frame(Box::new(FrameEdit {
                until_text: f.until.map(|d| d.to_string()).unwrap_or_default(),
                frame: f,
                from_block: None,
                is_new: false,
                focus: true,
            })));
        }
    }

    /// Takes one day out of a frame.
    pub fn skip_frame_day(&mut self, ctx: &egui::Context, id: u64, day: NaiveDate) {
        self.snapshot();
        if let Some(f) = self.data.frame_mut(id) {
            if !f.skip.contains(&day) {
                f.skip.push(day);
                f.skip.sort();
            }
        }
        self.commit();
        self.say(
            ctx,
            trf("Frame skipped on {}", &[&fmt_date(day, App::now().date())]),
            true,
        );
    }

    /// Puts a skipped day back into a frame.
    pub fn restore_frame_day(&mut self, id: u64, day: NaiveDate) {
        self.snapshot();
        if let Some(f) = self.data.frame_mut(id) {
            f.skip.retain(|d| *d != day);
        }
        self.commit();
    }

    /// Sets an event aside, or takes it back. A skipped event stays on the
    /// calendar, greyed, and other blocks may be put over it; for an event
    /// that can't be deleted here it is the way to leave it out.
    pub fn toggle_skip(&mut self, ctx: &egui::Context, id: u64) {
        self.snapshot();
        let Some(e) = self.data.event_mut(id) else {
            self.drop_step();
            return;
        };
        e.skipped = !e.skipped;
        let now = e.skipped;
        self.commit();
        self.say(
            ctx,
            if now {
                tr("Event skipped")
            } else {
                tr("Event no longer skipped")
            },
            true,
        );
    }

    pub fn delete_frame(&mut self, ctx: &egui::Context, id: u64) {
        let r = self.act(Command::DeleteFrame { id });
        self.tell(ctx, &r);
    }

    pub fn open_new_event(&mut self, start: NaiveDateTime, mins: i64, all_day: bool) {
        let id = self.data.new_id();
        self.open_editor(Opening::Event(Box::new(EventEdit {
            ev: Event {
                id,
                title: String::new(),
                start,
                end: start + Duration::minutes(mins),
                all_day,
                calendar: self.data.default_calendar(),
                notes: String::new(),
                task_id: None,
                color: None,
                ..Default::default()
            },
            is_new: true,
            focus: true,
            anchor_rect: None,
            base: None,
            task: None,
            repeat: Repeat::None,
            ends: Ends::Never,
            scope_ask: None,
        })));
        self.selected = None;
        self.peek = None;
    }

    /// Opens the editor on a new task with a block at `start`; the task is
    /// kept only once saved.
    pub fn open_new_task_at(&mut self, start: NaiveDateTime, mins: i64) {
        if !self.leave_block_window() {
            return;
        }
        let task = Task {
            id: self.data.new_id(),
            duration_min: Some(mins),
            list: self.data.default_list(),
            ..Default::default()
        };
        let id = self.data.new_id();
        self.open_editor(Opening::Event(Box::new(EventEdit {
            ev: Event {
                id,
                start,
                end: start + Duration::minutes(mins),
                calendar: self.data.task_calendar(),
                task_id: Some(task.id),
                ..Default::default()
            },
            is_new: true,
            focus: true,
            anchor_rect: None,
            base: None,
            task: Some(TaskEdit::of(&task)),
            repeat: Repeat::None,
            ends: Ends::Never,
            scope_ask: None,
        })));
        self.selected = None;
        self.peek = None;
    }

    pub fn edit_event(&mut self, id: u64) {
        self.edit_event_at(id, None);
    }

    /// Opens the editor for an event; with a block rect it sits beside it.
    /// Subscribed events open to be read; saving them is refused.
    pub fn edit_event_at(&mut self, id: u64, anchor_rect: Option<egui::Rect>) {
        if !self.leave_block_window() {
            return;
        }
        if let Some(ev) = self.shown_event(id) {
            let task = ev.task_id.and_then(|t| self.data.task(t)).map(TaskEdit::of);
            self.open_editor(Opening::Event(Box::new(EventEdit {
                base: Some(ev.clone()),
                ev,
                is_new: false,
                focus: true,
                anchor_rect,
                task,
                repeat: Repeat::None,
                ends: Ends::Never,
                scope_ask: None,
            })));
            self.peek = None;
        }
    }

    /// Opens the card of an event's details beside its block, and selects it.
    pub fn peek_event(&mut self, id: u64, anchor: egui::Rect) {
        self.selected = Some(id);
        self.open_peek(PeekOf::Event(id), anchor);
    }

    /// Opens the card of a task's details beside its row or deadline.
    pub fn peek_task(&mut self, id: u64, anchor: egui::Rect) {
        self.open_peek(PeekOf::Task(id), anchor);
    }

    fn open_peek(&mut self, of: PeekOf, anchor: egui::Rect) {
        // a block window being filled in keeps the place beside its block
        if !self.leave_block_window() {
            return;
        }
        self.peek = Some(Peek {
            of,
            anchor,
            shown: (self.view, self.anchor),
            fresh: true,
        });
    }

    /// Opens the editor on a new event that copies `id`: its own calendar
    /// if it came from one that can't be written, and no repeat.
    pub fn duplicate_event(&mut self, id: u64, anchor_rect: Option<egui::Rect>) {
        if !self.leave_block_window() {
            return;
        }
        let Some(src) = self.data.event(id).filter(|e| e.task_id.is_none()) else {
            return;
        };
        let mut ev = src.clone();
        ev.id = self.data.new_id();
        // a copy of a synced or subscribed event is a new event of one's own
        ev.detach();
        ev.skipped = false;
        ev.series = None;
        ev.calendar = self.data.writable_or_own(ev.calendar);
        self.open_editor(Opening::Event(Box::new(EventEdit {
            ev,
            is_new: true,
            focus: true,
            anchor_rect,
            base: None,
            task: None,
            repeat: Repeat::None,
            ends: Ends::Never,
            scope_ask: None,
        })));
        self.peek = None;
    }

    /// An event as its editor shows it: a block carries its task's name,
    /// note and place.
    pub fn shown_event(&self, id: u64) -> Option<Event> {
        let mut ev = self.data.event(id)?.clone();
        if let Some(t) = ev.task_id.and_then(|t| self.data.task(t)) {
            (ev.title, ev.notes, ev.place) = (t.title.clone(), t.notes.clone(), t.place.clone());
        }
        Some(ev)
    }

    /// Closes the event editor only when it sits inside the main window;
    /// in a window of its own it stays open while the person does other things.
    /// With unsaved changes it asks instead.
    pub fn close_inline_editor(&mut self) {
        if self.own_windows {
        } else if self.unsaved(Editor::Event) {
            self.asking.insert(Editor::Event);
        } else {
            self.editor = None;
        }
    }

    /// Whether that editor is open with changes that closing it would lose.
    /// The window beside a drawn block doesn't count: a click away drops it.
    fn unsaved(&self, which: Editor) -> bool {
        match which {
            Editor::Event => self.editor.as_ref().is_some_and(|e| e.changed()),
            Editor::Task => self.task_editor.as_ref().is_some_and(|e| e.changed()),
            Editor::Frame => self
                .frame_editor
                .as_ref()
                .is_some_and(|f| f.from_block.is_none() && f.changed(self.data.frame(f.frame.id))),
        }
    }

    /// Opens an editor. One already open on the same thing comes to the
    /// front as it is; one with unsaved changes that would have to go asks
    /// about them first, and `next` opens after a Discard or a Save.
    pub fn open_editor(&mut self, next: Opening) {
        let which = next.editor();
        let same = match &next {
            Opening::Event(n) => self.editor.as_ref().is_some_and(|e| e.ev.id == n.ev.id),
            Opening::Task(n) => {
                let open = self.task_editor.as_ref();
                open.is_some_and(|e| e.task.id == n.task.id)
            }
            Opening::Frame(n) => {
                let open = self.frame_editor.as_ref();
                open.is_some_and(|e| e.frame.id == n.frame.id)
            }
        };
        if same {
            if let Opening::Event(e) = &next {
                self.selected = Some(e.ev.id);
            }
            self.asking.remove(&which);
            self.waiting.remove(&which);
            return self.focus_editor(which);
        }
        // inside the main window a frame takes the event editor's place too
        let both = which == Editor::Frame && !self.own_windows;
        let in_the_way = if both && self.unsaved(Editor::Event) {
            Some(Editor::Event)
        } else {
            self.unsaved(which).then_some(which)
        };
        if let Some(open) = in_the_way {
            self.asking.insert(open);
            self.waiting.insert(open, next);
            return self.focus_editor(open);
        }
        self.asking.remove(&which);
        self.waiting.remove(&which);
        match next {
            Opening::Event(e) => {
                if !e.is_new {
                    self.selected = Some(e.ev.id);
                }
                self.editor = Some(*e);
            }
            Opening::Task(t) => self.task_editor = Some(*t),
            Opening::Frame(f) => {
                self.frame_editor = Some(*f);
                self.create = None;
                self.close_inline_editor();
            }
        }
    }

    /// Has the system bring that editor's window forward.
    fn focus_editor(&mut self, which: Editor) {
        let focus = match which {
            Editor::Event => self.editor.as_mut().map(|e| &mut e.focus),
            Editor::Task => self.task_editor.as_mut().map(|e| &mut e.focus),
            Editor::Frame => self.frame_editor.as_mut().map(|e| &mut e.focus),
        };
        if let Some(f) = focus {
            *f = true;
        }
    }

    /// Opens what waited for an editor that has now closed, or forgets it
    /// when the person went back to editing.
    pub fn open_waiting(&mut self) {
        for which in [Editor::Event, Editor::Task, Editor::Frame] {
            let open = match which {
                Editor::Event => self.editor.is_some(),
                Editor::Task => self.task_editor.is_some(),
                Editor::Frame => self.frame_editor.is_some(),
            };
            // saving one of a repeat's events still asks which ones
            let scope = which == Editor::Event
                && self.editor.as_ref().is_some_and(|e| e.scope_ask.is_some());
            if open && (scope || self.asking.contains(&which)) {
                continue;
            }
            if let (Some(next), false) = (self.waiting.remove(&which), open) {
                self.open_editor(next);
            }
        }
    }

    pub fn edit_task(&mut self, id: u64) {
        if let Some(t) = self.data.task(id) {
            self.open_editor(Opening::Task(Box::new(TaskEdit::of(t))));
            self.peek = None;
        }
    }

    /// Whether something is held that Escape puts back: a block, a new one
    /// being drawn, or a task.
    pub fn is_dragging(&self) -> bool {
        self.drag.is_some() || self.drag_task.is_some()
    }

    /// Ends a drag as if it had not begun. A block goes back to its time, on
    /// a page that shows it, and what else changed in the meantime stays.
    pub fn put_back(&mut self) {
        self.drag_task = None;
        self.drag_due = None;
        let Some(Drag::Move { id, .. } | Drag::Resize { id }) = self.drag.take() else {
            return;
        };
        self.block_home(id);
        self.drop_step();
        self.commit();
        let day = self.data.event(id).map(|e| e.start.date());
        if let Some(day) = day.filter(|d| !self.visible_days().contains(d)) {
            self.anchor = day;
        }
    }

    /// Shows a block being dragged where it was when the drag began.
    pub fn block_home(&mut self, id: u64) {
        // the drag began with a snapshot
        let was = self.undo.last().and_then(|d| d.event(id));
        let Some((start, end)) = was.map(|e| (e.start, e.end)) else {
            return;
        };
        if let Some(e) = self.data.event_mut(id) {
            (e.start, e.end) = (start, end);
        }
    }

    /// True (with a message) when the event belongs to a subscribed calendar.
    pub fn refuse_remote(&mut self, ctx: &egui::Context, id: u64) -> bool {
        if let Some(why) = self.data.event(id).and_then(|e| self.data.locked(e)) {
            self.warn(ctx, why);
            return true;
        }
        false
    }

    /// Runs a command as one undo step: saved when it went through, taken
    /// back when it was refused or changed nothing.
    pub fn act(&mut self, cmd: Command) -> Result<Outcome, Refusal> {
        self.act_at(cmd, Self::now())
    }

    /// Runs a command through the same undo and save path as a GUI action,
    /// using the caller's time (the IPC request carries one).
    pub fn act_at(&mut self, cmd: Command, now: NaiveDateTime) -> Result<Outcome, Refusal> {
        if matches!(cmd, Command::Focus { .. }) {
            // the focus timer is no part of what an undo puts back
            let r = self.data.run(cmd, now);
            self.save();
            return r;
        }
        self.snapshot();
        let r = self.data.run(cmd, now);
        match r {
            Ok(Outcome::Unchanged) | Err(_) => {
                self.drop_step();
            }
            Ok(_) => self.commit(),
        }
        r
    }

    /// Starts or stops the local HTTP API to match the settings. It answers
    /// through the window's own IPC endpoint, so it only runs where that
    /// does: never for a picture, nor beside another open copy.
    pub fn sync_local_api(&mut self) {
        let p = &self.data.prefs;
        let want = (p.local_api && self.ipc.is_some()).then_some(p.local_api_port);
        if want == self.local_api.applied {
            return;
        }
        self.local_api.running = None;
        self.local_api.error = None;
        self.local_api.applied = want;
        let Some(port) = want else {
            return;
        };
        let started = crate::http::token()
            .and_then(|token| crate::http::start(port, token, crate::http::agent_ask()));
        match started {
            Ok(running) => self.local_api.running = Some(running),
            Err(error) => {
                eprintln!("could not start the local HTTP API: {error}");
                self.local_api.error = Some(error.to_string());
            }
        }
    }

    /// Wakes the window's logic when a CLI or MCP request comes in, so it is
    /// answered even while the window is not drawn. A window opened again
    /// from the tray has a new context, so this is called for each.
    pub fn wake_ipc_on(&self, ctx: &egui::Context) {
        let ctx = ctx.clone();
        self.wake_ipc_with(move || ctx.request_repaint());
    }

    /// Calls `wake` when a CLI or MCP request comes in, a reminder is due
    /// or a notification was answered: the tray's channel while the window
    /// is closed to the tray and main waits on it.
    pub fn wake_ipc_with(&self, wake: impl Fn() + Send + Sync + 'static) {
        self.waker.set(wake);
        if let Some(server) = &self.ipc {
            let waker = self.waker.clone();
            server.set_wake(move || waker.wake());
        }
    }

    /// Whether something is being edited that quitting would lose: an
    /// editor or the new block window, a name being typed, a feedback
    /// report, a sign-in under way. Katlendar opened again makes way for
    /// the new copy only when nothing is.
    pub fn editing(&self) -> bool {
        self.editor.is_some()
            || self.task_editor.is_some()
            || self.create.is_some()
            || self.frame_editor.is_some()
            || self.list_edit.is_some()
            || self.new_list_draft.is_some()
            || self.feedback.is_some()
            || self.recording.is_some()
            || self.due_plan.is_some()
            || self.nextcloud_wait.is_some()
            || self.pr_busy
            || !self.new_task_text.trim().is_empty()
            || self
                .command_bar
                .as_ref()
                .is_some_and(|t| !t.trim().is_empty())
    }

    /// Answers the CLI and MCP requests that are waiting. Called from
    /// `logic`, which also runs while the window is hidden; the listener
    /// thread wakes it, so nothing polls on a timer. The listener is taken
    /// meanwhile so a request may change the app.
    pub fn poll_ipc(&mut self, ctx: &egui::Context) {
        let Some(mut server) = self.ipc.take() else {
            return;
        };
        let mut changed = false;
        let mut handover = None;
        let mut forward = None;
        let result = loop {
            let handled = server.poll(|request| match request {
                crate::ipc::Request::Handover { token } => {
                    let granted = !self.editing();
                    handover = Some((granted, token));
                    crate::ipc::Response::Handover { granted }
                }
                crate::ipc::Request::Show { item, token } => {
                    let shown = self.show_item(item);
                    if shown != Shown::NotFound {
                        forward = Some(token);
                    }
                    crate::ipc::Response::Show { shown }
                }
                crate::ipc::Request::Run { command, now } => {
                    let result = self.act_at(command, now);
                    self.tell(ctx, &result);
                    changed = true;
                    crate::ipc::Response::Run { result }
                }
                crate::ipc::Request::Ask { query } => crate::ipc::Response::Ask {
                    answer: self.data.ask(query),
                },
                crate::ipc::Request::Preview { command, now } => {
                    let mut preview = self.data.clone();
                    crate::ipc::Response::Preview {
                        result: preview.run(command, now),
                    }
                }
            });
            match handled {
                Ok(true) => continue,
                other => break other,
            }
        };
        match result {
            Ok(_) => self.ipc = Some(server),
            Err(error) => eprintln!("Katlendar IPC server stopped: {error:?}"),
        }
        match handover {
            // Katlendar was opened again: this copy saves and makes way
            Some((true, _)) => {
                self.save();
                self.quit(ctx);
            }
            Some((false, token)) => forward = Some(token),
            None => {}
        }
        if forward.is_some() {
            self.come_forward = forward;
            ctx.request_repaint();
        }
        // the change and its toast are drawn as soon as the window is
        if changed {
            ctx.request_repaint();
        }
    }

    /// Opens the editor of an event or a task that another program asked to
    /// see, with an event's day and hour on the calendar behind it. The
    /// caller brings the window forward. Nothing being typed is lost: an
    /// editor with changes asks about them first, as for a click, and a new
    /// block being filled in stays.
    pub fn show_item(&mut self, item: About) -> Shown {
        let found = match item {
            About::Event(id) => self.data.event(id).is_some(),
            About::Task(id) => self.data.task(id).is_some(),
        };
        if !found {
            return Shown::NotFound;
        }
        if self.block_window_open() {
            return Shown::Busy;
        }
        let which = match item {
            About::Event(id) => {
                self.bring_in_view(id);
                self.edit_event(id);
                Editor::Event
            }
            About::Task(id) => {
                self.edit_task(id);
                Editor::Task
            }
        };
        if self.waiting.contains_key(&which) {
            Shown::Asking
        } else {
            Shown::Opened
        }
    }

    /// Shows what came of a command.
    pub fn tell(&mut self, ctx: &egui::Context, r: &Result<Outcome, Refusal>) {
        match r {
            Ok(o) => {
                if let Some(text) = o.message() {
                    self.say(ctx, text, o.changed());
                }
                // the late task it names is one click away, and there is
                // time to read about it
                if let (
                    Outcome::Planned {
                        first_late: Some(l),
                        ..
                    },
                    Some(t),
                ) = (o, &mut self.toast)
                {
                    t.show = Some(l.event);
                    t.life = t.life.max(12.0);
                }
            }
            Err(why) => {
                if let Some(text) = why.message() {
                    self.warn(ctx, text);
                }
            }
        }
    }

    /// Deletes the events of the event `id`'s repeat that `scope` names.
    pub fn delete_from_series(&mut self, ctx: &egui::Context, id: u64, scope: SeriesScope) {
        let r = self.act(Command::DeleteFromSeries { id, scope });
        if self.selected.is_some_and(|s| self.data.event(s).is_none()) {
            self.selected = None;
        }
        self.tell(ctx, &r);
        self.ask_due_left(ctx, &r);
    }

    pub fn delete_event(&mut self, ctx: &egui::Context, id: u64) {
        let r = self.act(Command::DeleteEvent { id });
        if r.is_ok() && self.selected == Some(id) {
            self.selected = None;
        }
        self.tell(ctx, &r);
        self.ask_due_left(ctx, &r);
    }

    /// Ticks or unticks a task. A task whose due date repeats leaves a
    /// fresh copy behind with its dates moved on.
    pub fn toggle_task(&mut self, id: u64) {
        let _ = self.act(Command::ToggleTask { id });
    }

    /// Puts a task on the calendar where it was let go and applies the
    /// due-date rules. Its block goes there; without one that can move, it
    /// gets a new one.
    pub fn schedule_task(&mut self, ctx: &egui::Context, task_id: u64, start: NaiveDateTime) {
        let block = self.block_to_move(task_id);
        let r = self.act(match block {
            Some(id) => Command::MoveSession { id, start },
            None => Command::ScheduleTask {
                task: task_id,
                start,
            },
        });
        self.tell(ctx, &r);
        let (event, ask_due) = match (&r, block) {
            (Ok(Outcome::TaskScheduled { event, ask_due }), _) => (*event, *ask_due),
            (Ok(Outcome::SessionMoved { ask_due, .. }), Some(id)) => (id, *ask_due),
            // let go where it was
            (Ok(_), Some(id)) => (id, None),
            _ => return,
        };
        self.selected = Some(event);
        self.dropped = Some((event, Self::now()));
        self.ask_due(ctx, task_id, ask_due);
    }

    /// The block that goes along when the task is let go on the calendar:
    /// the one it was let go with a moment ago, which is being put right,
    /// also when that was in the past; else `Data::block_to_move`.
    pub fn block_to_move(&self, task: u64) -> Option<u64> {
        let now = Self::now();
        self.dropped
            .filter(|(_, at)| now - *at < Duration::minutes(PUT_RIGHT_MIN))
            .map(|(id, _)| id)
            .filter(|id| {
                let e = self.data.event(*id);
                e.is_some_and(|e| e.task_id == Some(task))
            })
            .or_else(|| self.data.block_to_move(task, now))
    }

    /// Adds the calendar block for a task, without its own undo step.
    pub fn place_task(&mut self, ctx: &egui::Context, task_id: u64, start: NaiveDateTime) {
        if let Some((event, ask_due)) = self.data.place_task(task_id, start) {
            self.selected = Some(event);
            self.ask_due(ctx, task_id, ask_due);
        }
    }

    pub fn after_task_scheduled(&mut self, ctx: &egui::Context, task_id: u64, day: NaiveDate) {
        let ask = self.data.after_task_scheduled(task_id, day);
        self.ask_due(ctx, task_id, ask);
    }

    /// After a task's block was saved on a day past the task's due date:
    /// asks whether the due date moves to it.
    pub fn ask_due_of_block(&mut self, ctx: &egui::Context, r: &Result<Outcome, Refusal>) {
        let (Ok(Outcome::TaskScheduled { event, ask_due })
        | Ok(Outcome::EventSaved { event, ask_due, .. })) = r
        else {
            return;
        };
        if let Some(task) = self.data.event(*event).and_then(|e| e.task_id) {
            self.ask_due(ctx, task, *ask_due);
        }
    }

    /// The messages about a due date, for a picture: `KATLENDAR_DUE`.
    fn demo_due(&mut self, what: &str) {
        let ctx = egui::Context::default();
        let day = Self::now().date();
        let open = |t: &&Task| !t.done && t.repeat == Repeat::None;
        let free = |t: &&Task| open(t) && !self.data.task_is_scheduled(t.id);
        let Some(id) = self.data.tasks.iter().find(free).map(|t| t.id) else {
            return;
        };
        let due = match what {
            "move" => day.pred_opt(),
            "remove" => Some(day),
            _ => None,
        };
        if let Some(t) = self.data.task_mut(id) {
            (t.due, t.due_by) = (due, None);
        }
        self.schedule_task(&ctx, id, day.and_hms_opt(12, 0, 0).unwrap());
        if let Some(event) = self.selected.filter(|_| what != "move") {
            self.delete_event(&ctx, event);
        }
    }

    /// Asks whether a task's due date moves to the later day it was put on.
    fn ask_due(&mut self, ctx: &egui::Context, task_id: u64, day: Option<NaiveDate>) {
        let Some(day) = day else { return };
        let ask = AskDue::Move { task: task_id, day };
        let Some(due) = self.data.task(task_id).and_then(|t| t.due) else {
            return;
        };
        let today = Self::now().date();
        let text = trf(
            "Scheduled for {}. Due {}.",
            &[&fmt_date(day, today), &fmt_date(due, today)],
        );
        self.ask_about_due(ctx, text, ask);
    }

    /// After a task was unscheduled and kept a due date that may have come
    /// from scheduling it: asks whether that goes too.
    fn ask_due_left(&mut self, ctx: &egui::Context, r: &Result<Outcome, Refusal>) {
        let (Ok(Outcome::EventDeleted { due, .. }) | Ok(Outcome::SeriesDeleted { due, .. })) = r
        else {
            return;
        };
        if let Some(d) = due.filter(|d| !d.removed) {
            let day = fmt_date(d.day, Self::now().date());
            let text = trf("Unscheduled, but still due {}.", &[&day]);
            self.ask_about_due(ctx, text, AskDue::Remove { task: d.task });
        }
    }

    fn ask_about_due(&mut self, ctx: &egui::Context, text: String, ask: AskDue) {
        // unscheduling could be undone from its message before it asked
        let undo = matches!(ask, AskDue::Remove { .. }) && self.data.prefs.undo_grace_s > 0;
        self.toast = Some(Toast {
            paused_at: None,
            text,
            life: 10.0,
            until: f64::INFINITY,
            undo,
            ask_due: Some(ask),
            show: None,
            warn: true,
            born: -1.0,
            at: ctx.viewport_id(),
            drawn: false,
        });
    }

    /// Clones the copied event onto a clicked spot. Onto a timed spot it
    /// keeps its length; onto an all-day spot it keeps its clock time and
    /// only changes day.
    pub fn paste_at(&mut self, at: NaiveDateTime, onto_all_day: Option<bool>) {
        let Some(src) = self.clipboard.clone() else {
            return;
        };
        self.snapshot();
        let mut e = src.clone();
        e.id = self.data.new_id();
        // a copy of a synced or subscribed event is a new event of one's own
        e.detach();
        e.skipped = false;
        e.series = None;
        e.calendar = self.data.writable_or_own(e.calendar);
        let len = src.end - src.start;
        let day_shift = Duration::days((at.date() - src.start.date()).num_days());
        let keep_clock = src.all_day || onto_all_day == Some(true);
        e.start = if keep_clock {
            src.start + day_shift
        } else {
            at
        };
        e.end = e.start + len;
        self.close_inline_editor();
        self.selected = Some(e.id);
        self.data.events.push(e);
        self.commit();
    }

    /// The moment a running session can be split at, if it can now.
    pub fn split_time(&self, id: u64) -> Option<NaiveDateTime> {
        self.data.split_time(id, Self::now())
    }

    /// Moves a task session to the next free working time.
    pub fn reschedule_session(&mut self, ctx: &egui::Context, id: u64) {
        let r = self.act(Command::RescheduleSession { id });
        if let Ok(Outcome::SessionMoved { start, .. }) = r {
            self.anchor_to(start.date());
        }
        self.tell(ctx, &r);
    }

    /// Completes this session's time and books another one of the same length.
    pub fn follow_up(&mut self, ctx: &egui::Context, id: u64) {
        let r = self.act(Command::FollowUp { id });
        if let Ok(Outcome::FollowUpBooked { event, start }) = r {
            self.selected = Some(event);
            self.anchor_to(start.date());
        }
        self.tell(ctx, &r);
    }

    /// Ends a running session now and books the rest of its time later.
    pub fn split_session(&mut self, ctx: &egui::Context, id: u64) {
        let r = self.act(Command::SplitSession { id });
        self.tell(ctx, &r);
    }

    pub fn delete_task(&mut self, ctx: &egui::Context, task_id: u64) {
        let r = self.act(Command::DeleteTask { id: task_id });
        self.selected = None;
        self.tell(ctx, &r);
    }

    /// Turns to the page of an event, and scrolls to its hour. One that lasts
    /// all day shows the hour it is now.
    pub fn bring_in_view(&mut self, event: u64) {
        let Some(e) = self.data.event(event) else {
            return;
        };
        self.look_at(match e.all_day {
            true => e.start.date().and_time(Self::now().time()),
            false => e.start,
        });
    }

    /// Turns to the page of a moment, and scrolls to a little before it.
    pub fn look_at(&mut self, at: NaiveDateTime) {
        self.anchor_to(at.date());
        self.agenda_to = Some(at.date());
        let p = &self.data.prefs;
        let min = opening_scroll_min(at) - p.grid_start_h * 60;
        self.scroll_to = Some((min as f32 / 60.0 * p.hour_height()).max(0.0));
    }

    /// Shows a day if the current view does not already.
    pub fn anchor_to(&mut self, day: NaiveDate) {
        if !self.visible_days().contains(&day) {
            self.anchor = day;
        }
    }
}
