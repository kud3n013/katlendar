//! The focus timer in the window: the small bar in the header with its menu,
//! and what keeps the timer going, with a window or without one. What the
//! timer does is decided in the core (`katlendar_core::focus`).

use crate::api::Command;
use crate::controls::{self, Btn};
use crate::model::*;
use crate::notify::{Button, Note};
use crate::panel::icon_btn;
use crate::strings::{tr, trf};
use crate::views::Menu;
use crate::{icons, mix, theme, App};
use eframe::egui::{self, vec2, Align, Layout, Margin, RichText, Sense, Stroke};
use katlendar_core::focus::{instant, Change, End, FocusAction, FocusState, Phase, What};
use std::time::Duration;

/// The room the bar asks for in the header; with less it gets a row of its
/// own under it.
const RUN_W: f32 = 300.0;
const OVER_W: f32 = 360.0;
/// With this much it also says when the planned time ends.
const ENDS_W: f32 = 420.0;
/// The widest a task's name gets in it.
const NAME_W: f32 = 200.0;
/// A change older than this (Katlendar was closed, or the computer slept)
/// is no news any more.
const NEWS_S: i64 = 90;

/// The key of the timer's notification: there is one, which the next takes
/// the place of.
pub const KEY: &str = "focus";
// its buttons
const STOP: &str = "stop";
const SKIP: &str = "skip";
const DONE: &str = "done";
const MORE: &str = "more";

/// What the window keeps of the timer beside the data.
#[derive(Default)]
pub struct Shown {
    /// the planned time that ended with its task still open
    over: Option<Over>,
    /// the header has no room for the bar, so it is under it
    below: bool,
    /// the timer's count of changes, as last seen
    rev: u64,
    /// what the notification that shows is about
    noted: Option<Over>,
}

/// Planned time that is over: its task, and the block that ended.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Over {
    task: u64,
    block: Option<u64>,
}

/// One of the bar's icon buttons, which says its name to a screen reader.
fn bar_btn(
    ui: &mut egui::Ui,
    glyph: &str,
    tip: &str,
    c: (egui::Color32, egui::Color32, egui::Color32),
) -> egui::Response {
    let r = icon_btn(ui, glyph, 14.0, tip, c);
    let on = ui.is_enabled();
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, on, tip));
    r
}

impl App {
    /// Brings the timer to this moment: starts it for a block that begins,
    /// goes from work to break, ends it. Called from `logic`, which also runs
    /// while the window is hidden, and by the wait on the tray while there is
    /// no window.
    pub fn focus_tick(&mut self, ctx: &egui::Context) {
        let now = instant(Self::now());
        let rev = self.data.focus.rev;
        let changes = self.data.focus_settle(now, true);
        if self.data.focus.rev != rev {
            self.save();
            ctx.request_repaint();
        }
        for c in &changes {
            if let What::Ended(End::Over { block, .. }) = c.what {
                self.focus.over = Some(Over {
                    task: c.task,
                    block,
                });
            }
        }
        let open = |id: u64| self.data.task(id).is_some_and(|t| !t.done);
        if self.data.focus.run.is_some()
            || !self.data.prefs.focus_timer
            || self.focus.over.is_some_and(|o| !open(o.task))
        {
            self.focus.over = None;
        }
        self.focus_tray();
        // what a notification says holds only while the timer does that; the
        // next one takes its place
        let moved = self.data.focus.rev != self.focus.rev;
        self.focus.rev = self.data.focus.rev;
        if !self.focus_notify(&changes) && moved {
            self.focus_withdraw();
        }
    }

    /// Takes the timer's notification back.
    fn focus_withdraw(&mut self) {
        if let Some(r) = self.remind.as_ref().filter(|_| self.focus.noted.is_some()) {
            r.notifier.withdraw(KEY);
        }
        self.focus.noted = None;
    }

    /// Shows a notification for what the timer just did, if it needs one.
    fn focus_notify(&mut self, changes: &[Change]) -> bool {
        let p = &self.data.prefs;
        if !p.notify.on || !p.focus_notify {
            return false;
        }
        let Some((title, body)) = Self::focus_news(changes, p.notify.titles) else {
            return false;
        };
        let Some(c) = changes.last() else {
            return false;
        };
        let block = match c.what {
            What::Ended(End::Over { block, .. }) => block,
            _ => self.data.focus.run.as_ref().and_then(|r| r.block),
        };
        self.focus.noted = Some(Over {
            task: c.task,
            block,
        });
        let button = |id, label: &str| Button {
            id,
            label: label.into(),
        };
        let buttons = match c.what {
            What::Work { .. } => vec![
                button(STOP, tr("Stop the timer")),
                button(DONE, tr("Complete")),
            ],
            What::Break { .. } => vec![
                button(SKIP, tr("Skip the break")),
                button(STOP, tr("Stop the timer")),
            ],
            What::Ended(_) => vec![
                button(DONE, tr("Complete")),
                button(MORE, tr("Book more time")),
            ],
        };
        if let Some(r) = &self.remind {
            r.notifier.show(Note {
                key: KEY.into(),
                title,
                body,
                buttons,
                quiet: true,
            });
        }
        true
    }

    /// Does what was pressed on the timer's notification.
    pub fn focus_pressed(&mut self, ctx: &egui::Context, button: &str) {
        let Some(of) = self.focus.noted.take() else {
            return;
        };
        match button {
            STOP => self.focus_do(ctx, FocusAction::Stop),
            SKIP => self.focus_do(ctx, FocusAction::SkipBreak),
            // ticked off already meanwhile: it must not be opened again
            DONE if self.data.task(of.task).is_some_and(|t| !t.done) => {
                self.toggle_task(of.task);
                self.focus_tick(ctx);
            }
            MORE => {
                self.focus.over = None;
                if let Some(block) = of.block.filter(|b| self.data.event(*b).is_some()) {
                    self.follow_up(ctx, block);
                }
            }
            _ => {}
        }
    }

    /// The one change worth a notification out of those that came at once:
    /// the last, if it just happened.
    pub fn focus_news(changes: &[Change], names: bool) -> Option<(String, String)> {
        let now = instant(Self::now());
        changes
            .last()
            .filter(|c| (now - c.at).num_seconds() < NEWS_S)
            .and_then(|c| c.notice(names))
    }

    /// Keeps the tray's menu and tooltip in step with the timer.
    fn focus_tray(&self) {
        let Some(tray) = &self.tray else { return };
        let s = self.focus_now();
        tray.show_focus((s.state != Phase::Off).then(|| crate::tray::TrayFocus {
            line: self.focus_line(&s),
            paused: s.paused,
            on_break: s.state == Phase::Break,
        }));
    }

    /// The timer as it is now.
    pub fn focus_now(&self) -> FocusState {
        self.data.focus_state(instant(Self::now()))
    }

    /// Asks something of the timer, as the command line and MCP do.
    pub fn focus_do(&mut self, ctx: &egui::Context, focus: FocusAction) {
        let r = self.act(Command::Focus { focus });
        self.tell(ctx, &r);
        self.focus_tick(ctx);
    }

    /// Starts the timer for the task planned now; pauses or continues one
    /// that is on.
    pub fn focus_key(&mut self, ctx: &egui::Context) {
        let s = self.focus_now();
        self.focus_do(
            ctx,
            match (s.state, s.paused) {
                (Phase::Off, _) => FocusAction::Start { task: None },
                (_, true) => FocusAction::Continue,
                (_, false) => FocusAction::Pause,
            },
        );
    }

    /// "Work until 10:50 · Write report", as the tray says it: with the end
    /// rather than the time left, so it stays right without being redrawn.
    fn focus_line(&self, s: &FocusState) -> String {
        let title = s.title.clone().unwrap_or_default();
        let Some(until) = s.until.filter(|_| !s.paused) else {
            return trf("Paused · {}", &[&title]);
        };
        let at = self.focus_clock(until);
        match s.state {
            Phase::Break => trf("Break until {} · {}", &[&at, &title]),
            _ => trf("Work until {} · {}", &[&at, &title]),
        }
    }

    fn focus_clock(&self, at: chrono::DateTime<chrono::Utc>) -> String {
        let local = at.with_timezone(&chrono::Local).naive_local();
        self.data.prefs.fmt_time(local.time())
    }

    /// The bar in the header, laid out from the right, when it has the room.
    pub fn focus_in_header(&mut self, ui: &mut egui::Ui) {
        let s = self.focus_now();
        let need = match (s.state, self.focus.over) {
            (Phase::Off, None) => {
                self.focus.below = false;
                return;
            }
            (Phase::Off, Some(_)) => OVER_W,
            _ => RUN_W,
        };
        self.focus.below = ui.available_width() < need;
        if !self.focus.below {
            ui.add_space(theme::space::ITEM);
            self.focus_bar(ui, &s);
        }
    }

    /// The bar in a row of its own, for a narrow window.
    pub fn ui_focus_row(&mut self, ui: &mut egui::Ui) {
        if !self.focus.below {
            return;
        }
        let s = self.focus_now();
        egui::Panel::top("focus")
            .show_separator_line(false)
            .frame(egui::Frame::new().fill(self.pal.bg).inner_margin(Margin {
                left: 16,
                right: 16,
                top: 0,
                bottom: 6,
            }))
            .show(ui, |ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    self.focus_bar(ui, &s)
                });
            });
    }

    /// The bar: the task's tick box and name, the time left, and what can be
    /// done. It is laid out from the right.
    fn focus_bar(&mut self, ui: &mut egui::Ui, s: &FocusState) {
        let ctx = ui.ctx().clone();
        let (fill, text) = (self.pal.fill, self.pal.text);
        let c = (fill, self.pal.muted, text);
        egui::Frame::new()
            .fill(fill)
            .corner_radius(theme::radius::BLOCK)
            .inner_margin(Margin::symmetric(theme::space::TIGHT as i8, 0))
            .show(ui, |ui| {
                ui.set_height(controls::HEIGHT);
                ui.spacing_mut().item_spacing.x = theme::space::TIGHT;
                // a button is lower than the bar it is in
                ui.spacing_mut().button_padding.y = 0.0;
                if s.state == Phase::Off {
                    self.focus_over_row(ui, &ctx, c);
                } else {
                    self.focus_run_row(ui, &ctx, s, c);
                }
            });
    }

    fn focus_run_row(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        s: &FocusState,
        c: (egui::Color32, egui::Color32, egui::Color32),
    ) {
        let Some(task) = s.task else { return };
        let (_, muted, _) = c;
        let wide = ui.available_width() >= ENDS_W;
        let more = bar_btn(ui, icons::ELLIPSIS, tr("Focus timer"), c);
        egui::Popup::menu(&more).show(|ui| self.focus_menu(ui, s));
        if s.state == Phase::Break
            && bar_btn(ui, icons::SKIP_FORWARD, tr("Skip the break"), c).clicked()
        {
            self.focus_do(ctx, FocusAction::SkipBreak);
        }
        let (glyph, tip, action) = if s.paused {
            (icons::PLAY, tr("Continue"), FocusAction::Continue)
        } else {
            (icons::PAUSE, tr("Pause"), FocusAction::Pause)
        };
        if bar_btn(ui, glyph, tip, c).clicked() {
            self.focus_do(ctx, action);
        }
        let left = s.left();
        let left = match (s.state, s.paused) {
            (_, true) => trf("Paused · {}", &[&left]),
            (Phase::Break, _) => trf("Break · {}", &[&left]),
            _ => left,
        };
        // the time left is the round's, so this is where a block that was
        // made longer or shorter shows
        let left = match s.ends.filter(|_| wide) {
            Some(at) => trf("{} · ends {}", &[&left, &self.focus_clock(at)]),
            None => left,
        };
        let tip = self.focus_tip(s);
        ui.label(RichText::new(left).size(theme::size::BODY).color(muted))
            .on_hover_text(&tip);
        self.focus_ring(ui, s);
        ui.add_space(theme::space::TIGHT);
        self.focus_name(ui, ctx, task, s.block, &tip);
        // the minutes shown change on the minute, the last one by the second
        if !s.paused {
            let wait = if s.left_s <= 60 {
                1
            } else {
                (s.left_s - 1) % 60 + 1
            };
            ctx.request_repaint_after(Duration::from_secs(wait as u64));
        }
    }

    /// The planned time is over and the task still open: tick it off, or
    /// book more time for it.
    fn focus_over_row(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        c: (egui::Color32, egui::Color32, egui::Color32),
    ) {
        let Some(over) = self.focus.over else { return };
        if bar_btn(ui, icons::X, tr("Close"), c).clicked() {
            self.focus.over = None;
        }
        // a block that is gone since can't be followed by another
        if let Some(block) = over.block.filter(|b| self.data.event(*b).is_some()) {
            // on the bar's own fill a button stands out in the page's colour
            let b = controls::compact(ui, Btn::Secondary, tr("Book more time")).fill(self.pal.bg);
            if ui
                .add(b)
                .on_hover_text(tr("Plans another session of this task in free time"))
                .clicked()
            {
                self.focus.over = None;
                self.follow_up(ctx, block);
            }
        }
        ui.label(
            RichText::new(tr("Time’s up"))
                .size(theme::size::BODY)
                .color(c.1),
        );
        ui.add_space(theme::space::TIGHT);
        let tip = tr("The planned time is over. Tick the task off, or book more time for it.");
        self.focus_name(ui, ctx, over.task, over.block, tip);
    }

    /// The task's name, which shows its block when clicked, and before it
    /// the box that ticks it off, as in the task panel.
    fn focus_name(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        task: u64,
        block: Option<u64>,
        tip: &str,
    ) {
        let here = self.data.task(task).map(|t| t.title.clone());
        // gone from its list, and looked for in the others: only its name
        let away = here.is_none();
        let waits = || self.data.looked_for(task).map(|d| d.title.clone());
        let Some(title) = here.or_else(waits) else {
            return;
        };
        let room = ui.available_width() - controls::HEIGHT - theme::space::TIGHT;
        let mut job = egui::text::LayoutJob::simple_singleline(
            title.clone(),
            egui::FontId::proportional(theme::size::BODY),
            self.pal.text,
        );
        job.wrap = egui::text::TextWrapping::truncate_at_width(room.clamp(24.0, NAME_W));
        let galley = ui.fonts_mut(|f| f.layout_job(job));
        if away {
            ui.label(galley).on_hover_text(format!("{title}\n{tip}"));
            return;
        }
        let name = ui
            .add(egui::Label::new(galley).sense(Sense::click()))
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(format!("{title}\n{tip}"));
        if name.clicked() {
            match block.and_then(|b| self.data.event(b)) {
                Some(e) => {
                    let (id, day) = (e.id, e.start.date());
                    self.anchor_to(day);
                    self.selected = Some(id);
                }
                None => self.edit_task(task),
            }
        }
        let mut done = false;
        if controls::task_check(ui, &mut done, &title).changed() {
            self.toggle_task(task);
            // the bar goes with it, so the way back is in the message, as in
            // the task panel
            self.say(ctx, tr("Task completed"), true);
            self.focus_tick(ctx);
        }
    }

    /// What hovering the bar says: the round, when it ends, and the time
    /// worked so far.
    fn focus_tip(&self, s: &FocusState) -> String {
        let mut lines = vec![match (s.until.filter(|_| !s.paused), s.state) {
            (Some(at), Phase::Break) => trf("Break until {}", &[&self.focus_clock(at)]),
            (Some(at), _) => trf("Round {}, until {}", &[&s.round, &self.focus_clock(at)]),
            (None, _) => tr("Paused").to_string(),
        }];
        if let Some(at) = s.ends {
            lines.push(trf("The planned time ends at {}", &[&self.focus_clock(at)]));
        }
        if let Some(worked) = s.task.and_then(|t| self.worked_text(t)) {
            lines.push(worked);
        }
        lines.join("\n")
    }

    /// "50m worked of 2h planned", once there is a minute to speak of.
    pub fn worked_text(&self, task: u64) -> Option<String> {
        let worked = self.data.focus_worked_s(task, instant(Self::now())) / 60;
        if worked < 1 {
            return None;
        }
        let worked = fmt_duration(worked);
        Some(match self.data.task(task).and_then(|t| t.duration_min) {
            Some(m) => trf("{} worked of {} planned", &[&worked, &fmt_duration(m)]),
            None => trf("{} worked", &[&worked]),
        })
    }

    /// The part that is left, as a ring that empties: the accent for work,
    /// grey for a break or while it is paused.
    fn focus_ring(&self, ui: &mut egui::Ui, s: &FocusState) {
        let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
        let share = (s.left_s as f32 / s.length_s.max(1) as f32).clamp(0.0, 1.0);
        let color = if s.state == Phase::Work && !s.paused {
            self.pal.accent_text
        } else {
            self.pal.muted
        };
        let (center, radius) = (r.center(), 6.0);
        let track = mix(self.pal.fill, self.pal.text, 0.18);
        let p = ui.painter();
        p.circle_stroke(center, radius, Stroke::new(theme::stroke::FOCUS, track));
        let steps = (share * 48.0).ceil() as usize;
        let points = (0..=steps)
            .map(|i| {
                let turn = share * i as f32 / steps.max(1) as f32 * std::f32::consts::TAU;
                center + radius * vec2(-turn.sin(), -turn.cos())
            })
            .collect();
        p.add(egui::Shape::line(
            points,
            Stroke::new(theme::stroke::FOCUS, color),
        ));
    }

    /// The bar's menu.
    pub fn focus_menu(&mut self, ui: &mut egui::Ui, s: &FocusState) {
        let Some(task) = s.task else { return };
        let mut m = Menu::start(ui);
        self.focus_items(ui, &m, task);
        m.line(ui);
        if m.item(ui, icons::SETTINGS, tr("Focus timer settings…"), false)
            .clicked()
        {
            self.open_settings(crate::settings::Page::Focus);
            ui.close();
        }
        if m.item(ui, icons::TIMER_OFF, tr("Turn off the focus timer"), false)
            .clicked()
        {
            self.data.prefs.focus_timer = false;
            self.commit();
            let ctx = ui.ctx().clone();
            self.focus_tick(&ctx);
            let text = tr("The focus timer is off. Settings › Focus timer turns it on again.");
            self.say(&ctx, text, false);
            ui.close();
        }
        m.end(ui);
    }

    /// The rows every menu of a task shares: start or stop its timer, and
    /// whether it starts by itself.
    fn focus_items(&mut self, ui: &mut egui::Ui, m: &Menu, task: u64) {
        let ctx = ui.ctx().clone();
        let runs = self.data.focus.run.as_ref().is_some_and(|r| r.task == task);
        let done = self.data.task(task).is_none_or(|t| t.done);
        if runs {
            if m.item(ui, icons::SQUARE, tr("Stop the timer"), false)
                .clicked()
            {
                self.focus_do(&ctx, FocusAction::Stop);
                ui.close();
            }
        } else if m
            .item_if(ui, !done, icons::PLAY, tr("Start the timer"), false)
            .clicked()
        {
            self.focus_do(&ctx, FocusAction::Start { task: Some(task) });
            ui.close();
        }
        if self.data.prefs.focus_auto {
            let mut on = !self.data.focus.off.contains(&task);
            let row = m.toggle(
                ui,
                &mut on,
                (icons::TIMER, None),
                tr("Start by itself for this task"),
            );
            if row.changed() {
                self.focus_do(&ctx, FocusAction::SetTask { task, on });
                ui.close();
            }
        }
    }

    /// "Focus timer" in the menu of a task or of its block; nothing while
    /// the timer is turned off.
    pub fn focus_sub(&mut self, ui: &mut egui::Ui, m: &Menu, task: u64) {
        if !self.data.prefs.focus_timer {
            return;
        }
        m.sub(ui, icons::TIMER, tr("Focus timer"), |ui| {
            let s = Menu::start(ui);
            self.focus_items(ui, &s, task);
            s.end(ui);
        });
    }

    /// Test aid (`KATLENDAR_FOCUS`): the first planned task has its block
    /// now, with the timer `what`: work, break, paused or over.
    pub fn focus_demo(&mut self, what: &str) {
        use katlendar_core::focus::{Part, Run};
        let now = Self::now();
        let first = self.data.events.iter().find(|e| {
            let open = e.task_id.and_then(|t| self.data.task(t));
            open.is_some_and(|t| !t.done) && !e.all_day
        });
        let Some((block, task)) = first.and_then(|e| Some((e.id, e.task_id?))) else {
            return;
        };
        if what == "over" {
            self.focus.over = Some(Over {
                task,
                block: Some(block),
            });
            return;
        }
        if let Some(e) = self.data.event_mut(block) {
            e.start = now - chrono::Duration::minutes(37);
            e.end = now + chrono::Duration::minutes(83);
        }
        let on_break = what == "break";
        let (part, len, gone, round) = if on_break {
            (Part::Break, 5, 1, 1)
        } else {
            (Part::Work, 25, 7, 2)
        };
        let at = instant(now);
        self.data.focus.worked.insert(task, 25 * 60);
        self.data.focus.run = Some(Run {
            task,
            block: Some(block),
            part,
            round,
            since: at - chrono::Duration::minutes(gone),
            len_s: len * 60,
            paused: (what == "paused").then_some(at),
            started: at - chrono::Duration::minutes(37),
            with: None,
        });
    }
}

#[cfg(test)]
mod tests;
