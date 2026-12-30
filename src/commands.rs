//! Everything the user can ask for by key, menu or the command bar, and
//! the shortcuts bound to it.

use crate::model::*;
use crate::*;
use chrono::{Duration, Local, Timelike};
use eframe::egui::{self, Key};

#[derive(Clone, Copy, PartialEq)]
pub enum Cmd {
    Today,
    Next,
    Prev,
    DayFwd,
    DayBack,
    ViewDay,
    ViewWeek,
    ViewMonth,
    ViewAgenda,
    ViewTwoWeeks,
    NewEvent,
    NewTask,
    NewFrame,
    Edit,
    Delete,
    Copy,
    Paste,
    Undo,
    Plan,
    Reschedule,
    FollowUp,
    Split,
    Focus,
    FocusStop,
    ToggleTasks,
    ToggleTheme,
    FinerGrid,
    CoarserGrid,
    Search,
    CommandBar,
    Prefs,
    Shortcuts,
    Refresh,
    Resync,
    Quit,
}

/// (command, label, keys, section), as shown in the shortcut list.
pub const COMMANDS: &[(Cmd, &str, &str, &str)] = &[
    (
        Cmd::Today,
        later("Move to the current day"),
        "T",
        later("Calendar view"),
    ),
    (
        Cmd::Next,
        later("Move to the next period"),
        "Right",
        later("Calendar view"),
    ),
    (
        Cmd::Prev,
        later("Move to the previous period"),
        "Left",
        later("Calendar view"),
    ),
    (
        Cmd::DayFwd,
        later("Move one day forward"),
        "Shift+Right",
        later("Calendar view"),
    ),
    (
        Cmd::DayBack,
        later("Move one day back"),
        "Shift+Left",
        later("Calendar view"),
    ),
    (Cmd::ViewDay, later("Day"), "D", later("Calendar view")),
    (Cmd::ViewWeek, later("Week"), "W", later("Calendar view")),
    (Cmd::ViewMonth, later("Month"), "M", later("Calendar view")),
    (
        Cmd::ViewAgenda,
        later("Agenda"),
        "A",
        later("Calendar view"),
    ),
    (
        Cmd::ViewTwoWeeks,
        later("2 weeks"),
        "X",
        later("Calendar view"),
    ),
    (
        Cmd::Refresh,
        later("Refresh your calendars"),
        "R",
        later("Calendar view"),
    ),
    (
        Cmd::Resync,
        later("Re-sync your calendars from scratch"),
        "",
        later("Calendar view"),
    ),
    (
        Cmd::NewEvent,
        later("Create a new event"),
        "C",
        later("Events and tasks"),
    ),
    (
        Cmd::NewTask,
        later("Create a new task"),
        "Ctrl+T",
        later("Events and tasks"),
    ),
    (
        Cmd::NewFrame,
        later("Create a new frame"),
        "B",
        later("Events and tasks"),
    ),
    (
        Cmd::Edit,
        later("Edit an event"),
        "E",
        later("Events and tasks"),
    ),
    (
        Cmd::Delete,
        later("Delete selected event or task"),
        "Del / Backspace",
        later("Events and tasks"),
    ),
    (
        Cmd::Copy,
        later("Copy"),
        "Ctrl+C",
        later("Events and tasks"),
    ),
    (
        Cmd::Paste,
        later("Paste here"),
        "Right-click",
        later("Events and tasks"),
    ),
    (
        Cmd::Plan,
        later("Plan my tasks"),
        "",
        later("Events and tasks"),
    ),
    (
        Cmd::Reschedule,
        later("Reschedule session"),
        "Shift+R",
        later("Events and tasks"),
    ),
    (
        Cmd::FollowUp,
        later("Schedule follow-up"),
        "Shift+F",
        later("Events and tasks"),
    ),
    (
        Cmd::Split,
        later("Split and reschedule"),
        "Shift+S",
        later("Events and tasks"),
    ),
    (
        Cmd::Focus,
        later("Start, pause or continue the focus timer"),
        "",
        later("Events and tasks"),
    ),
    (
        Cmd::FocusStop,
        later("Stop the focus timer"),
        "",
        later("Events and tasks"),
    ),
    (Cmd::Undo, later("Undo"), "Ctrl+Z", later("General")),
    (
        Cmd::CommandBar,
        later("Toggle command bar"),
        "Ctrl+K",
        later("General"),
    ),
    (
        Cmd::Search,
        later("Open search"),
        "Ctrl+F",
        later("General"),
    ),
    (
        Cmd::ToggleTasks,
        later("Collapse or expand the task panel"),
        "Ctrl+S",
        later("General"),
    ),
    (
        Cmd::ToggleTheme,
        later("Toggle dark/light themes"),
        "\\",
        later("General"),
    ),
    (
        Cmd::FinerGrid,
        later("Increase calendar time resolution"),
        "]",
        later("General"),
    ),
    (
        Cmd::CoarserGrid,
        later("Reduce calendar time resolution"),
        "[",
        later("General"),
    ),
    (
        Cmd::Prefs,
        later("Open settings"),
        "Ctrl+,",
        later("General"),
    ),
    (
        Cmd::Shortcuts,
        later("List available shortcuts"),
        ".",
        later("General"),
    ),
    (Cmd::Quit, later("Quit"), "Ctrl+Q", later("General")),
];

impl Cmd {
    /// A stable name each command's shortcut override is stored under.
    pub fn id(&self) -> &'static str {
        match self {
            Cmd::Today => "today",
            Cmd::Next => "next",
            Cmd::Prev => "prev",
            Cmd::DayFwd => "day-forward",
            Cmd::DayBack => "day-back",
            Cmd::ViewDay => "view-day",
            Cmd::ViewWeek => "view-week",
            Cmd::ViewMonth => "view-month",
            Cmd::ViewAgenda => "view-agenda",
            Cmd::ViewTwoWeeks => "view-two-weeks",
            Cmd::NewEvent => "new-event",
            Cmd::NewTask => "new-task",
            Cmd::NewFrame => "new-frame",
            Cmd::Edit => "edit",
            Cmd::Delete => "delete",
            Cmd::Copy => "copy",
            Cmd::Paste => "paste",
            Cmd::Undo => "undo",
            Cmd::Plan => "plan",
            Cmd::Reschedule => "reschedule",
            Cmd::FollowUp => "follow-up",
            Cmd::Split => "split",
            Cmd::Focus => "focus-timer",
            Cmd::FocusStop => "focus-timer-stop",
            Cmd::ToggleTasks => "toggle-tasks",
            Cmd::ToggleTheme => "toggle-theme",
            Cmd::FinerGrid => "finer-grid",
            Cmd::CoarserGrid => "coarser-grid",
            Cmd::Search => "search",
            Cmd::CommandBar => "command-bar",
            Cmd::Prefs => "settings",
            Cmd::Shortcuts => "shortcuts",
            Cmd::Refresh => "refresh",
            Cmd::Resync => "resync",
            Cmd::Quit => "quit",
        }
    }
}

/// One key with its modifiers.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct KeyBind {
    pub ctrl: bool,
    pub shift: bool,
    pub key: Key,
}

pub fn key_from_name(s: &str) -> Option<Key> {
    Some(match s {
        "Left" => Key::ArrowLeft,
        "Right" => Key::ArrowRight,
        "Up" => Key::ArrowUp,
        "Down" => Key::ArrowDown,
        "Del" => Key::Delete,
        "," => Key::Comma,
        "." => Key::Period,
        "\\" => Key::Backslash,
        "[" => Key::OpenBracket,
        "]" => Key::CloseBracket,
        other => Key::from_name(other)?,
    })
}

/// The short name a key is written as in shortcut texts.
pub fn key_label(k: Key) -> &'static str {
    match k {
        Key::ArrowLeft => "Left",
        Key::ArrowRight => "Right",
        Key::ArrowUp => "Up",
        Key::ArrowDown => "Down",
        Key::Delete => "Del",
        Key::Comma => ",",
        Key::Period => ".",
        Key::Backslash => "\\",
        Key::OpenBracket => "[",
        Key::CloseBracket => "]",
        other => other.name(),
    }
}

/// Writes a key combination the way `parse_bind` reads it.
pub fn bind_label(b: &KeyBind) -> String {
    let mut s = String::new();
    if b.ctrl {
        s += "Ctrl+";
    }
    if b.shift {
        s += "Shift+";
    }
    s + key_label(b.key)
}

/// Reads a shortcut text such as "Ctrl+Shift+K" or "Del / Backspace".
pub fn parse_bind(s: &str) -> Vec<KeyBind> {
    s.split(" / ")
        .filter_map(|alt| {
            let (mut ctrl, mut shift, mut key) = (false, false, None);
            for part in alt.trim().split('+') {
                match part {
                    "Ctrl" | "Cmd" => ctrl = true,
                    "Shift" => shift = true,
                    p => key = key_from_name(p),
                }
            }
            key.map(|key| KeyBind { ctrl, shift, key })
        })
        .collect()
}

impl App {
    /// The keys bound to a command: the user's own if set, else the default.
    pub fn binds(&self, cmd: Cmd) -> Vec<KeyBind> {
        parse_bind(&self.bind_text(cmd))
    }

    /// A tooltip naming a command and, when it has one, its shortcut.
    pub fn tip(&self, name: &str, cmd: Cmd) -> String {
        match self.bind_text(cmd) {
            k if k.is_empty() => name.to_string(),
            k => trf("{} ({})", &[&name, &k]),
        }
    }

    /// The shortcut text for a command, as shown to the user.
    pub fn bind_text(&self, cmd: Cmd) -> String {
        if let Some(s) = self.data.prefs.keybinds.get(cmd.id()) {
            return s.clone();
        }
        COMMANDS
            .iter()
            .find(|c| c.0 == cmd)
            .map(|c| c.2.to_string())
            .unwrap_or_default()
    }

    /// The keys a menu row shows for a command: the first of the person's
    /// own, as "Del" for "Del / Backspace", or none.
    pub fn menu_keys(&self, cmd: Cmd) -> String {
        self.binds(cmd).first().map(bind_label).unwrap_or_default()
    }

    pub fn run(&mut self, ctx: &egui::Context, cmd: Cmd) {
        let today = Local::now().date_naive();
        match cmd {
            Cmd::Today => {
                self.anchor = today;
                self.look_at(Self::now());
            }
            Cmd::Next => self.step(1),
            Cmd::Prev => self.step(-1),
            Cmd::DayFwd => self.anchor += Duration::days(1),
            Cmd::DayBack => self.anchor -= Duration::days(1),
            Cmd::ViewDay => self.view = View::Days(1),
            Cmd::ViewWeek => self.view = View::Week,
            Cmd::ViewMonth => self.view = View::Month,
            Cmd::ViewAgenda => self.view = View::Agenda,
            Cmd::ViewTwoWeeks => self.view = View::TwoWeeks,
            Cmd::NewEvent => {
                // viewed day not after now: the next full hour; a later day: 12:00
                let now = Self::now();
                let viewed = self.anchor.and_hms_opt(0, 0, 0).unwrap();
                let start = if viewed < now {
                    (now + Duration::hours(1))
                        .date()
                        .and_hms_opt((now + Duration::hours(1)).hour(), 0, 0)
                        .unwrap()
                } else {
                    viewed + Duration::hours(NEW_EVENT_NOON_H)
                };
                self.anchor = start.date();
                self.open_new_event(start, NEW_EVENT_MIN, false);
            }
            Cmd::NewTask => self.open_new_task(self.data.default_list()),
            Cmd::NewFrame => {
                // the viewed day, at the next full hour when that is today
                let now = Self::now();
                let start_h = if self.anchor == now.date() {
                    (now.hour() as i64 + 1).min(22)
                } else {
                    9
                };
                let day = self.anchor;
                self.open_new_frame(
                    day,
                    start_h * 60,
                    (start_h + 2).min(24) * 60,
                    self.data.default_calendar(),
                    String::new(),
                    None,
                );
            }
            Cmd::Edit => {
                if let Some(id) = self.selected {
                    self.edit_event(id);
                }
            }
            Cmd::Delete => {
                if let Some(id) = self.selected {
                    // one of a repeat's events: its editor asks which of them to delete
                    let ask = self
                        .data
                        .event(id)
                        .is_some_and(|e| e.task_id.is_none() && self.data.locked(e).is_none())
                        && self.data.series_others(id) > 0;
                    if ask {
                        self.edit_event(id);
                        if let Some(ed) = self.editor.as_mut() {
                            ed.scope_ask = Some(ScopeFor::Delete);
                        }
                    } else {
                        self.delete_event(ctx, id);
                    }
                }
            }
            Cmd::Copy => {
                if let Some(e) = self.selected.and_then(|id| self.data.event(id)) {
                    self.clipboard = Some(e.clone());
                    self.selected = None;
                    self.say(
                        ctx,
                        tr("Copied. Right-click the calendar and choose Paste here."),
                        false,
                    );
                }
            }
            Cmd::Paste => {
                if let Some(at) = self.clipboard.as_ref().map(|e| e.start) {
                    self.paste_at(at, None);
                }
            }
            Cmd::Undo => self.do_undo(ctx),
            Cmd::Reschedule => {
                if let Some(id) = self.selected {
                    self.reschedule_session(ctx, id);
                }
            }
            Cmd::FollowUp => {
                if let Some(id) = self.selected {
                    self.follow_up(ctx, id);
                }
            }
            Cmd::Split => {
                if let Some(id) = self.selected {
                    self.split_session(ctx, id);
                }
            }
            Cmd::Plan => self.plan(ctx, None),
            Cmd::Focus => self.focus_key(ctx),
            Cmd::FocusStop => self.focus_do(ctx, katlendar_core::focus::FocusAction::Stop),
            Cmd::ToggleTasks => {
                self.data.prefs.sidebar_open = !self.data.prefs.sidebar_open;
                self.panel_folded = false;
                // kept for next time, unless a narrow window is what hid it
                if self.compact.is_none() {
                    self.save();
                }
            }
            Cmd::ToggleTheme => {
                let dark_now = self.pal.dark;
                self.data.prefs.theme = match self.data.prefs.theme {
                    Theme::Light => Theme::Dark,
                    Theme::Dark => Theme::Light,
                    Theme::System => {
                        if dark_now {
                            Theme::Light
                        } else {
                            Theme::Dark
                        }
                    }
                };
                self.commit();
            }
            Cmd::FinerGrid | Cmd::CoarserGrid => {
                let i = SLOT_CHOICES
                    .iter()
                    .position(|&s| s == self.data.prefs.slot_min)
                    .unwrap_or(1);
                let j = if cmd == Cmd::FinerGrid {
                    i.saturating_sub(1)
                } else {
                    (i + 1).min(SLOT_CHOICES.len() - 1)
                };
                self.data.prefs.slot_min = SLOT_CHOICES[j];
                self.data.prefs.hour_height_px = None;
                self.commit();
            }
            Cmd::Search | Cmd::CommandBar => {
                if self.command_bar.is_some() && cmd == Cmd::CommandBar {
                    self.command_bar = None;
                } else {
                    self.command_bar = Some(String::new());
                    self.command_focus = true;
                }
            }
            Cmd::Prefs => self.open_settings(settings::Page::General),
            Cmd::Shortcuts => self.open_settings(settings::Page::Shortcuts),
            Cmd::Refresh => {
                if self.sync_all(ctx) == 0 {
                    self.warn(ctx, tr("No subscribed calendars or accounts to refresh"));
                } else {
                    self.say(ctx, tr("Refreshing calendars…"), false);
                }
            }
            Cmd::Resync => {
                if self.sync_again(ctx) == 0 {
                    self.warn(ctx, tr("No subscribed calendars or accounts to refresh"));
                } else {
                    self.say(ctx, tr("Reading all your calendars again…"), false);
                }
            }
            Cmd::Quit => self.quit(ctx),
        }
    }

    /// The mouse's back and forward buttons (4 and 5) move the view: a week
    /// or a month at a time, and a single day in the day views.
    pub fn mouse_nav(&mut self, ctx: &egui::Context) {
        let inline = !self.own_windows;
        let open = self.show_prefs
            || (inline && (self.editor.is_some() || self.task_editor.is_some()))
            || self.command_bar.is_some()
            || self.create.is_some()
            || self.frame_editor.is_some();
        if open {
            return;
        }
        let (back, fwd) = ctx.input(|i| {
            (
                i.pointer.button_pressed(egui::PointerButton::Extra1),
                i.pointer.button_pressed(egui::PointerButton::Extra2),
            )
        });
        let dir = match (back, fwd) {
            (true, false) => -1,
            (false, true) => 1,
            _ => return,
        };
        match self.view {
            View::Days(_) => self.anchor += Duration::days(dir),
            _ => self.step(dir),
        }
    }

    pub fn keys(&mut self, ctx: &egui::Context) {
        // editors in windows of their own take their own keys
        let inline = !self.own_windows;
        let dialogs = (inline && (self.editor.is_some() || self.task_editor.is_some()))
            || self.command_bar.is_some()
            || self.create.is_some()
            || self.frame_editor.is_some()
            || self.new_task_open;
        if self.recording.is_some() {
            return;
        }
        let (cmd_mod, shift) = ctx.input(|i| (i.modifiers.command, i.modifiers.shift));
        let pressed = |k: Key| ctx.input(|i| i.key_pressed(k));
        // Escape first puts back what is held, and does nothing else
        if pressed(Key::Escape) && self.is_dragging() {
            return self.put_back();
        }
        if pressed(Key::Escape) && crate::controls::Reorder::is_held(ctx) {
            return;
        }
        if !dialogs && self.calendar_key(ctx) {
            return;
        }
        let hit = |b: &KeyBind| b.ctrl == cmd_mod && b.shift == shift && pressed(b.key);
        let bound: Vec<(Cmd, Vec<KeyBind>)> =
            COMMANDS.iter().map(|c| (c.0, self.binds(c.0))).collect();
        let fired = |global: bool| {
            bound.iter().find_map(|(c, bs)| {
                // Ctrl combos keep working while a window or text field is open
                bs.iter().any(|b| b.ctrl == global && hit(b)).then_some(*c)
            })
        };
        // the calendar's own commands go on working while it has the keyboard
        let busy = dialogs || (ctx.egui_wants_keyboard_input() && !Self::calendar_has_keys(ctx));
        if let Some(c) = fired(true) {
            // a few commands work from anywhere; the rest would fight with
            // text fields (undo, copy) and wait until nothing is open
            let anywhere = matches!(
                c,
                Cmd::CommandBar | Cmd::Search | Cmd::NewTask | Cmd::Prefs | Cmd::Quit
            );
            if anywhere || !busy {
                return self.run(ctx, c);
            }
        }
        // a place picker over the window closes first, and so does an open
        // list of calendars or task lists, after its search is emptied
        let first = crate::maps::picker::is_open(ctx) || crate::choices::is_open(ctx);
        if pressed(Key::Escape) && !first {
            if self.command_bar.take().is_some() {
            } else if self.new_task_open {
                self.new_task_open = false;
            } else if self.block_window_open() {
                // Escape at the question goes on editing, as in the editors
                let asked = self.create.as_mut().map(|c| std::mem::take(&mut c.asking));
                if !(asked == Some(true) || self.asking.remove(&crate::Editor::Frame)) {
                    self.leave_block_window();
                }
            } else if let Some(f) = self.frame_editor.as_ref() {
                // a kept frame changed in its window asks before it goes
                if !f.is_new && f.changed(self.data.frame(f.frame.id)) {
                    self.asking.insert(crate::Editor::Frame);
                } else {
                    self.frame_editor = None;
                }
            } else if inline && self.editor.as_ref().is_some_and(|e| e.changed()) {
                self.asking.insert(crate::Editor::Event);
            } else if inline && self.task_editor.as_ref().is_some_and(|e| e.changed()) {
                self.asking.insert(crate::Editor::Task);
            } else if inline && (self.editor.take().is_some() || self.task_editor.take().is_some())
            {
            } else if self.peek.is_some() && crate::subtasks::is_typing(ctx) {
                // words typed on the card are dropped first
            } else if self.peek.take().is_some() {
                self.selected = None;
            } else if self.show_prefs {
                self.show_prefs = false;
            } else if let Some(f) = &self.flyer {
                if !egui::Popup::is_any_open(ctx)
                    && self.renaming.is_none()
                    && self.list_edit.is_none()
                    && self.new_list_draft.is_none()
                    && !crate::subtasks::is_typing(ctx)
                {
                    let id = crate::ids::rail_icon(f.shelf);
                    ctx.memory_mut(|m| m.request_focus(id));
                    ctx.data_mut(|d| d.insert_temp(id.with("dismissed"), true));
                    self.flyer = None;
                }
            } else {
                self.selected = None;
            }
            return;
        }
        if busy {
            return;
        }
        // egui turns Ctrl+C into a Copy event rather than a key press
        let copy_event = ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Copy)));
        if copy_event
            && self
                .binds(Cmd::Copy)
                .iter()
                .any(|b| b.ctrl && b.key == Key::C)
        {
            return self.run(ctx, Cmd::Copy);
        }
        if let Some(c) = fired(false) {
            self.run(ctx, c);
        }
    }
}

impl App {
    /// Plans open tasks, or only those of one list; says what came of it.
    pub fn plan(&mut self, ctx: &egui::Context, list: Option<u64>) {
        let r = self.act(crate::api::Command::Plan { list });
        self.tell(ctx, &r);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_default_shortcut_reads_back() {
        for (cmd, _, keys, _) in COMMANDS {
            if keys.is_empty() || *cmd == Cmd::Paste {
                continue;
            }
            let binds = parse_bind(keys);
            assert_eq!(binds.len(), keys.split(" / ").count(), "{keys}");
            let again: Vec<String> = binds.iter().map(bind_label).collect();
            assert_eq!(parse_bind(&again.join(" / ")), binds, "{keys}");
        }
    }

    #[test]
    fn settings_shortcut_is_ctrl_comma() {
        assert_eq!(
            parse_bind("Ctrl+,"),
            vec![KeyBind {
                ctrl: true,
                shift: false,
                key: Key::Comma
            }]
        );
        assert_eq!(parse_bind("Shift+Left")[0].key, Key::ArrowLeft);
    }

    #[test]
    fn command_ids_are_unique() {
        let mut ids: Vec<&str> = COMMANDS.iter().map(|c| c.0.id()).collect();
        ids.sort();
        let n = ids.len();
        ids.dedup();
        assert_eq!(ids.len(), n);
    }
}
