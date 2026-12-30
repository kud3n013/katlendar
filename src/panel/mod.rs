//! The task panel (left or right) and the bar above the calendar.

use crate::api::{Command, NoteOf, Outcome};
use crate::checklist::Checklist;
use crate::icons;
use crate::ids;
use crate::model::*;
use crate::motion;
use crate::strings::{tr, trf, trn};
use crate::subtasks::{self, NoteAct, Typed};
use crate::theme;
use crate::views::{context_menu, Menu};
use crate::{fill_squircle, mix, rgb, App, Cmd, Shelf};
use chrono::{Datelike, Duration, Local, NaiveDate};
use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, FontId, Layout, Margin, Rect, RichText, Sense, Stroke,
};

mod lists;
mod rail;
#[cfg(test)]
mod tests;
mod toolbar;

/// The side of a task's tick box: its whole hit target, which is the
/// smallest a pointer target may be (24).
const TASK_CHECK: f32 = 24.0;
/// A task row's side padding, inside its hover wash.
const ROW_PAD: f32 = 2.0;
/// How far a row's hover wash (and a list's drop card) reaches past the
/// row on each side.
const ROW_WASH: f32 = 4.0;

/// A name being typed in place in the task panel: a task's, after a double
/// click, or the words of one of its subtasks.
#[derive(Clone, Debug, PartialEq)]
pub struct Renaming {
    pub task: u64,
    /// the subtask, or a new one; None for the task's own name
    pub sub: Option<Typed>,
    /// the section of the panel it was started in, as a task can show in
    /// two (a pinned group and its list)
    pub section: String,
    pub text: String,
    /// not focused yet: the next frame puts the cursor in, all selected
    pub fresh: bool,
}

impl Renaming {
    pub fn new(task: u64, sub: Option<Typed>, section: &str, text: &str) -> Self {
        Renaming {
            task,
            sub,
            section: section.to_string(),
            text: text.to_string(),
            fresh: true,
        }
    }
}

/// The field a task's name is changed in, in place of it. Enter or a click
/// elsewhere keeps the change (Some(true)), Escape drops it (Some(false)).
fn rename_field(ui: &mut egui::Ui, r: &mut Renaming, size: f32) -> Option<bool> {
    let id = ui.make_persistent_id(("rename", r.task));
    let ended = subtasks::field(ui, id, (&mut r.text, &mut r.fresh), size, false)?;
    Some(ended != subtasks::Field::Dropped)
}

/// A task's subtasks unfolded under its row, from where its name starts,
/// with one's words changed in place in `typing`. Gives back what was done.
fn subtask_rows(
    ui: &mut egui::Ui,
    pal: &theme::Palette,
    list: &Checklist,
    typing: &mut Option<subtasks::Typing>,
) -> Option<NoteAct> {
    ui.horizontal_top(|ui| {
        ui.add_space(TASK_CHECK + ui.spacing().item_spacing.x);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.style_mut().interaction.selectable_labels = false;
            let set = subtasks::Set {
                size: theme::size::LABEL,
                pad: 2.0,
                live: true,
            };
            let mut rows = subtasks::Rows::new(ui, pal, list, typing, set);
            let mut from = 0;
            for (i, s) in list.items.iter().enumerate() {
                if s.line < from {
                    continue;
                }
                rows.row(ui, i, s.depth, &crate::notes::inline(&s.text));
                from = rows.hidden_to(i).unwrap_or(0);
            }
            rows.finish(ui)
        })
        .inner
    })
    .inner
}

/// Where a task carried over the panel would land.
#[derive(Clone, Debug, PartialEq)]
pub struct DropAt {
    /// the section, by its key
    key: String,
    /// the list it would go to, when that is what the section is
    list: Option<u64>,
    /// the row it would go to; None in a list that is folded or sorted
    slot: Option<Slot>,
}

/// A place among a section's rows.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Slot {
    Before(u64),
    End,
    /// in another list
    Away,
}

/// A task carried over a section, and its rows making room.
type Carried = (u64, motion::Room<Slot>);

/// Which of `rows` (tasks, and how many each is under) a task `held` goes
/// beside when it is let go at `near`: `near`, or the one over it on the
/// level of `held`, as a task on a server stays under its parent.
fn beside(rows: &[(u64, usize)], held: u64, near: u64) -> u64 {
    let depth_of = |id| rows.iter().find(|r| r.0 == id).map_or(0, |r| r.1);
    let level = depth_of(held);
    let Some(at) = rows.iter().position(|r| r.0 == near) else {
        return near;
    };
    rows[..=at]
        .iter()
        .rev()
        .find(|r| r.1 <= level)
        .map_or(near, |r| r.0)
}

/// The rail's shelf a panel section stands for, from the section's key.
fn shelf_of(key: &str) -> Option<Shelf> {
    match key {
        "done" => Some(Shelf::Done),
        _ => match ["overdue", "today", "tomorrow", "soon"]
            .into_iter()
            .find(|k| *k == key)
        {
            Some(k) => Some(Shelf::Due(k)),
            None => key.strip_prefix("list")?.parse().ok().map(Shelf::List),
        },
    }
}

/// A flat icon button: a Lucide glyph on a squircle that glows on hover.
/// `c` is (side, muted, text) from the palette.
pub fn icon_btn(
    ui: &mut egui::Ui,
    glyph: &str,
    size: f32,
    tip: &str,
    c: (Color32, Color32, Color32),
) -> egui::Response {
    let (side, muted, text) = c;
    let (r, resp) = ui.allocate_exact_size(vec2(size + 12.0, size + 12.0), Sense::click());
    // lit while hovered, and while the menu it opens is open
    let lit = resp.hovered()
        || egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&resp));
    let glow = ui
        .ctx()
        .animate_bool_with_time(resp.id, lit, motion::HOVER.secs());
    if glow > 0.0 {
        fill_squircle(
            ui.painter(),
            r,
            theme::radius::BLOCK,
            mix(side, text, 0.08 * glow),
        );
    }
    ui.painter().text(
        r.center(),
        Align2::CENTER_CENTER,
        glyph,
        FontId::proportional(size),
        mix(muted, text, 0.6 * glow),
    );
    focus_button(ui, &resp, tip);
    if tip.is_empty() {
        resp
    } else {
        resp.on_hover_text(tip)
    }
}

fn focus_button(ui: &egui::Ui, resp: &egui::Response, label: &str) {
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, resp.enabled(), label));
    if resp.has_focus() {
        theme::stroke_squircle(
            ui.painter(),
            resp.rect,
            theme::radius::BLOCK,
            Stroke::new(theme::stroke::FOCUS, ui.visuals().text_color()),
        );
    }
}

/// Paints one of the small buttons that show on a hovered row: a list's
/// "+" and three dots, a task's three dots and bin. `glow` is how far the
/// row is lit; the button gets its own squircle while it is hovered or
/// `held` (its menu is open). The squircle lets the row's colour through.
#[allow(clippy::too_many_arguments)]
fn row_btn(
    ui: &egui::Ui,
    r: Rect,
    resp: &egui::Response,
    glyph: &str,
    size: f32,
    glow: f32,
    held: bool,
    hot: Color32,
    (muted, text): (Color32, Color32),
) {
    let on = resp.hovered() || resp.has_focus() || held;
    if glow <= 0.0 && !on {
        return;
    }
    if on {
        fill_squircle(
            ui.painter(),
            r,
            theme::radius::BLOCK,
            text.gamma_multiply(0.09),
        );
    }
    let c = if on {
        hot
    } else {
        muted.gamma_multiply(glow.max(0.0))
    };
    ui.painter().text(
        r.center(),
        Align2::CENTER_CENTER,
        glyph,
        FontId::proportional(size),
        c,
    );
}

/// The empty space of `ui`, which takes a right click for the panel's
/// menu. Made before anything else in `ui`, so every row and button drawn
/// after it is on top and keeps its own clicks. It takes no focus, as
/// there is nothing to see.
fn panel_space(ui: &egui::Ui, key: &str) -> egui::Response {
    ui.interact(ui.max_rect(), ids::panel_space(key), Sense::CLICK)
}

/// [`panel_space`] behind the content of a scroll area. On a touch screen
/// the area drags to scroll, and its drag sits on top of the space made
/// outside it, which would then get no click. This one is the part on
/// screen: the content's `max_rect` starts at its top and is only as tall
/// as the view, so it leaves the screen as the list scrolls.
fn scroll_space(ui: &egui::Ui, key: &str) -> egui::Response {
    ui.interact(ui.clip_rect(), ids::panel_space(key), Sense::CLICK)
}

/// How wide the folded task panel is, and its list buttons.
/// A group pinned above the task lists: key, name, icon, colour, tasks.
type DueGroup = (&'static str, &'static str, &'static str, Color32, Vec<u64>);

const RAIL_W: f32 = 52.0;
/// How narrow and how wide the open panel can be dragged.
const PANEL_W: std::ops::RangeInclusive<f32> = 280.0..=560.0;
/// How far an arrow key moves its edge.
const PANEL_STEP: f32 = 20.0;
const RAIL_ICON: f32 = 34.0;
/// The panel's tools and their sizes, from the outer corner of its bottom
/// row inward; the rail stacks them the other way, settings at the bottom.
/// Help holds the guide and the keyboard shortcuts, and search is the command
/// bar too, so no two read alike.
const TOOLS: [(&str, f32); 4] = [
    (icons::SETTINGS, 16.0),
    (icons::HELP, 16.0),
    (icons::SEARCH, 15.0),
    (icons::SHUFFLE, 15.0),
];
/// How wide a list hanging beside the rail is.
const FLYER_W: f32 = 300.0;
/// How long a flyer stays after the pointer leaves it.
const FLYER_LINGER_S: f64 = 0.3;

pub fn due_label(d: NaiveDate, today: NaiveDate) -> String {
    match (d - today).num_days() {
        -1 => tr("Yesterday").into(),
        0 => tr("Today").into(),
        1 => tr("Tomorrow").into(),
        _ => fmt_date(d, today),
    }
}

impl App {
    /// Opens the new-task bar (Ctrl+T), adding to `list` (0 = Inbox).
    pub fn open_new_task(&mut self, list: u64) {
        if list != self.new_task_list {
            self.new_task_text.clear();
        }
        self.new_task_list = list;
        self.new_task_open = true;
        self.new_task_focus = true;
    }

    /// Adds a task typed into a quick field.
    /// A typed time puts it straight onto the calendar.
    pub fn add_task(&mut self, ctx: &egui::Context, text: &str, list: u64) {
        let now = Local::now().naive_local();
        let q = parse_quick(text, now.date(), &self.data.prefs.quick);
        if q.title.trim().is_empty() {
            return;
        }
        self.snapshot();
        let mut list = list;
        if let Some(name) = &q.list_name {
            let found = self
                .data
                .lists
                .iter()
                .find(|l| l.name.to_lowercase() == name.to_lowercase())
                .map(|l| l.id);
            list = match found {
                Some(id) => id,
                None => self.new_list(name),
            };
        }
        let id = self.data.new_id();
        let start = q.start(now);
        let mut task = Task {
            id,
            title: q.title,
            repeat: q.repeat,
            priority: q.priority,
            duration_min: q.duration_min,
            tags: q.tags,
            list,
            ..Default::default()
        };
        // of "fri 15:00" it can't be told whether friday is a deadline too
        match start {
            Some(_) => task.due = q.due,
            None => task.choose_due(q.due),
        }
        self.data.tasks.insert(0, task);
        if let Some(start) = start {
            self.place_task(ctx, id, start);
        }
        self.commit();
    }

    pub fn ui_sidebar(&mut self, ui: &mut egui::Ui) {
        self.sidebar(ui);
        // a list's editor opens from the panel, the strip's flyer or the
        // compact window's, so it is drawn whichever of them is showing
        let ctx = ui.ctx().clone();
        self.ui_list_edit(&ctx);
    }

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        let ctx = &ui.ctx().clone();
        let today = Local::now().date_naive();
        let side = self.pal.side;
        let c = (self.pal.side, self.pal.muted, self.pal.text);
        let open = self.data.prefs.sidebar_open;
        let right = self.data.prefs.sidebar_side == PanelSide::Right;
        self.ui_new_list(ctx);
        // one place for the whole panel, so the list left closes just as
        // the other opens
        if self.drag_task.is_none() {
            (self.drag_to, self.drag_next) = (None, None);
        } else if let Some(next) = self.drag_next.take() {
            self.drag_to = next;
        }
        // closed, it folds to a strip of list icons; in between, the panel
        // grows out of the strip or shrinks back into it
        let mut t = motion::ease_in_out(ctx.animate_bool_with_time(
            ids::morph(),
            open,
            motion::LONG.secs(),
        ));
        if let Some(m) = self.shot.as_ref().and(crate::testaid::get().morph) {
            t = m;
        }
        if t <= 0.0 {
            self.ui_rail(ui, ctx, right, c);
            return;
        }
        self.flyer = None;
        if t < 1.0 {
            self.ui_morph(ui, ctx, right, today, t, c);
            return;
        }
        let panel = if right {
            egui::Panel::right("tasks")
        } else {
            egui::Panel::left("tasks")
        };
        let mut still_open = open;
        // the edge that is dragged, as egui names it
        let edge = ui
            .scope_id()
            .with_salt(egui::IdSalt::new("tasks"))
            .with("__resize");
        // a width set by a key holds for this frame, and egui keeps it
        let size = self.edge_keys(ctx, edge, right).map_or(PANEL_W, |w| w..=w);
        let shown = panel
            .resizable(true)
            .default_size(self.data.prefs.sidebar_w)
            .size_range(size)
            .show_separator_line(false)
            .drag_to_open(false)
            .frame(egui::Frame::new().fill(side))
            .show_collapsible(ui, &mut still_open, |ui| {
                self.panel_body(ui, ctx, right, today, c)
            });
        match shown {
            Some(s) => {
                let w = s.response.rect.width();
                self.morph.width = w;
                self.measure(s.response.rect, right, false);
                // it takes the keyboard, so it shows that it has it
                if ctx.memory(|m| m.has_focus(edge)) {
                    let r = s.response.rect;
                    let half = theme::stroke::FOCUS / 2.0;
                    let x = if right {
                        r.left() + half
                    } else {
                        r.right() - half
                    };
                    let line = Stroke::new(theme::stroke::FOCUS, self.pal.text);
                    ui.painter().vline(x, r.y_range(), line);
                }
                // a width the person dragged to is kept for next time, once
                // they let go of the edge
                let held = ctx.input(|i| i.pointer.any_down());
                if !held && (w - self.data.prefs.sidebar_w).abs() >= 1.0 {
                    self.data.prefs.sidebar_w = w.round();
                    self.save();
                }
            }
            None => self.morph.seen.clear(),
        }
        // dragging the edge past the minimum closes the panel, like the button
        if still_open != open {
            self.run(ctx, Cmd::ToggleTasks);
        }
    }

    /// The arrow keys move the panel's edge while it has the keyboard; gives
    /// back the new width.
    fn edge_keys(&mut self, ctx: &egui::Context, edge: egui::Id, right: bool) -> Option<f32> {
        if !ctx.memory(|m| m.has_focus(edge)) {
            return None;
        }
        let filter = egui::EventFilter {
            horizontal_arrows: true,
            ..Default::default()
        };
        ctx.memory_mut(|m| m.set_focus_lock_filter(edge, filter));
        let none = egui::Modifiers::NONE;
        let by = ctx.input_mut(|i| {
            i.count_and_consume_key(none, egui::Key::ArrowRight) as f32
                - i.count_and_consume_key(none, egui::Key::ArrowLeft) as f32
        });
        let by = if right { -by } else { by } * PANEL_STEP;
        let w = self.data.prefs.sidebar_w + by;
        (by != 0.0).then(|| w.clamp(*PANEL_W.start(), *PANEL_W.end()))
    }

    /// The panel's insides: the bottom row under the lists.
    fn panel_body(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        right: bool,
        today: NaiveDate,
        c: (Color32, Color32, Color32),
    ) {
        let side = self.pal.side;
        // the moving copy of the morph takes no clicks
        let space = (!self.morph.moving).then(|| panel_space(ui, "panel"));
        egui::Panel::bottom(ids::panel_bottom())
            .show_separator_line(false)
            .frame(egui::Frame::new().fill(side).inner_margin(Margin {
                left: 10,
                right: 10,
                top: 4,
                bottom: 8,
            }))
            .show(ui, |ui| self.panel_bottom(ui, ctx, right, c));
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(side).inner_margin(Margin {
                left: 14,
                right: 12,
                top: 10,
                bottom: 0,
            }))
            .show(ui, |ui| self.panel_main(ui, ctx, right, today, c));
        if let Some(s) = space {
            context_menu(&s, |ui| self.panel_menu(ui, false));
        }
    }

    /// Keeps where the icons seen this frame sit, from the outer edge and
    /// top of `outer`, as the rail's places or the panel's.
    fn measure(&mut self, outer: Rect, right: bool, rail: bool) {
        let rel = |p: egui::Pos2| {
            vec2(
                if right {
                    outer.right() - p.x
                } else {
                    p.x - outer.left()
                },
                p.y - outer.top(),
            )
        };
        let seen = std::mem::take(&mut self.morph.seen);
        let map = if rail {
            &mut self.morph.rail
        } else {
            &mut self.morph.panel
        };
        map.clear();
        for (shelf, p) in seen {
            map.insert(shelf, rel(p));
        }
        if !rail {
            // the task list noted its visible part on the screen
            if let Some(v) = self.morph.view {
                self.morph.view = Some(egui::Rangef::new(v.min - outer.top(), v.max - outer.top()));
            }
        }
    }

    /// The panel part way open, `t` from 0 (the rail) to 1. It widens from
    /// the rail's width, uncovering the full panel as it fades in while the
    /// rail's tools fade out. The menu button stays where it is in both,
    /// and each list's icon glides from its button to its heading.
    fn ui_morph(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        right: bool,
        today: NaiveDate,
        t: f32,
        c: (Color32, Color32, Color32),
    ) {
        let (side, text) = (self.pal.side, self.pal.text);
        let full_w = if self.morph.width > 0.0 {
            self.morph.width
        } else {
            self.data.prefs.sidebar_w
        };
        let w = egui::lerp(RAIL_W..=full_w, t);
        let panel = if right {
            egui::Panel::right(ids::morph_panel())
        } else {
            egui::Panel::left(ids::morph_panel())
        };
        panel
            .resizable(false)
            .exact_size(w)
            .show_separator_line(false)
            .frame(egui::Frame::new().fill(side))
            .show(ui, |ui| {
                let outer = ui.max_rect();
                let clip = outer.intersect(ui.clip_rect());
                // a strip of `width` along the outer edge, from `top` down
                let strip = |width: f32, top: f32| {
                    let x = if right {
                        outer.right() - width
                    } else {
                        outer.left()
                    };
                    Rect::from_min_max(pos2(x, outer.top() + top), pos2(x + width, outer.bottom()))
                };
                // the panel at its full width, uncovered as this one widens
                self.morph.moving = true;
                let mut full = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(strip(full_w, 0.0))
                        .id_salt("morph_full"),
                );
                full.set_clip_rect(clip);
                full.set_opacity(t);
                self.panel_body(&mut full, ctx, right, today, c);
                self.morph.moving = false;
                self.measure(outer, right, false);
                // the rail's tools and an unseen copy of its buttons, to learn
                // where they sit
                let mut col = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(strip(RAIL_W, 10.0))
                        .id_salt("morph_rail"),
                );
                col.set_clip_rect(clip);
                self.morph.moving = true;
                self.rail_tools_panel(&mut col, ctx, c, None);
                self.morph.moving = false;
                let shelves = self.shelves(today);
                col.scope_builder(egui::UiBuilder::new().invisible(), |ui| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::new())
                        .show(ui, |ui| {
                            self.rail_icons(ui, ctx, c, &shelves);
                        });
                });
                self.measure(outer, right, true);
                // the menu button, in the same place on the rail and the panel
                let at = strip(RAIL_W, 10.0).center_top() + vec2(0.0, 14.5);
                let mut b = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(Rect::from_center_size(at, vec2(29.0, 29.0)))
                        .id_salt("morph_menu"),
                );
                if icon_btn(
                    &mut b,
                    icons::MENU,
                    17.0,
                    &self.tip(tr("Show the task panel"), Cmd::ToggleTasks),
                    c,
                )
                .clicked()
                {
                    self.run(ctx, Cmd::ToggleTasks);
                }
                // the gliding icons
                let p = ui.painter().with_clip_rect(clip);
                let abs = |v: egui::Vec2| {
                    pos2(
                        if right {
                            outer.right() - v.x
                        } else {
                            outer.left() + v.x
                        },
                        outer.top() + v.y,
                    )
                };
                let view = self.morph.view;
                for (shelf, glyph, color, _) in &shelves {
                    let from = self.morph.rail.get(shelf).copied();
                    let to = self.morph.panel.get(shelf).copied();
                    // an icon with no place on one side fades there instead
                    let (at, alpha) = match (from, to) {
                        (Some(a), Some(b)) => (
                            a + (b - a) * t,
                            if view.is_none_or(|v| v.contains(b.y)) {
                                1.0
                            } else {
                                1.0 - t
                            },
                        ),
                        (Some(a), None) => (a, 1.0 - t),
                        (None, Some(b)) => (b, t),
                        (None, None) => continue,
                    };
                    let at = abs(at);
                    let soft = mix(*color, text, 0.25);
                    let tile = Rect::from_center_size(at, vec2(RAIL_ICON, RAIL_ICON));
                    fill_squircle(
                        &p,
                        tile,
                        theme::radius::BLOCK,
                        mix(side, soft, 0.04).gamma_multiply(alpha * (1.0 - t)),
                    );
                    let color = color.gamma_multiply(alpha);
                    if glyph.is_empty() {
                        p.circle_stroke(at, 5.5, Stroke::new(theme::stroke::FOCUS, color));
                    } else {
                        let size = egui::lerp(theme::size::UI..=theme::size::UI, t);
                        p.text(
                            at,
                            Align2::CENTER_CENTER,
                            glyph,
                            FontId::proportional(size),
                            color,
                        );
                    }
                }
                // the tools glide between the rail's column and the panel's row
                let muted = self.pal.muted;
                let undo = motion::ease_in_out(ctx.animate_bool_with_time(
                    ids::undo_button(),
                    !self.undo.is_empty(),
                    motion::NORMAL.secs(),
                ));
                for (g, size) in std::iter::once((icons::UNDO, 16.0)).chain(TOOLS) {
                    let key = Shelf::Tool(g);
                    let (Some(a), Some(b)) = (
                        self.morph.rail.get(&key).copied(),
                        self.morph.panel.get(&key).copied(),
                    ) else {
                        continue;
                    };
                    let alpha = if g == icons::UNDO { undo } else { 1.0 };
                    p.text(
                        abs(a + (b - a) * t),
                        Align2::CENTER_CENTER,
                        g,
                        FontId::proportional(size),
                        muted.gamma_multiply(alpha),
                    );
                }
            });
        ctx.request_repaint();
    }

    /// The row of buttons at the bottom of the panel: the new-list button in
    /// the inner corner, preferences in the outer one.
    fn panel_bottom(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        right: bool,
        c: (Color32, Color32, Color32),
    ) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            // from the outer corner inward, undo last
            let tools = |ui: &mut egui::Ui, app: &mut App| {
                for (g, size) in TOOLS {
                    app.tool(ui, ctx, g, size, c);
                }
                app.undo_tool(ui, ctx, c, true);
            };
            let new_list = |ui: &mut egui::Ui, app: &mut App| {
                let b = icon_btn(ui, icons::PLUS, 17.0, tr("New task list"), c);
                if b.clicked() || std::mem::take(&mut app.click_new_list) {
                    // opens upward, from the button's outer corner
                    let (at, pivot) = if right {
                        (b.rect.right_top(), Align2::RIGHT_BOTTOM)
                    } else {
                        (b.rect.left_top(), Align2::LEFT_BOTTOM)
                    };
                    app.start_new_list(at - vec2(0.0, 4.0), pivot);
                }
            };
            if right {
                tools(ui, self);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    new_list(ui, self)
                });
            } else {
                new_list(ui, self);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| tools(ui, self));
            }
        });
    }

    /// The task panel's options menu (the sliders button): which pinned
    /// lists show, and the order tasks are sorted in.
    pub(crate) fn list_options(&mut self, ui: &mut egui::Ui) {
        let mut m = Menu::start(ui);
        let p = &mut self.data.prefs;
        m.heading(ui, tr("Pinned lists"));
        let mut ch = false;
        for (on, icon, label) in [
            (&mut p.show_due_today, icons::SUN, tr("Due today")),
            (
                &mut p.show_due_tomorrow,
                icons::ARROW_RIGHT,
                tr("Due tomorrow"),
            ),
            (&mut p.show_due_soon, icons::CHEVRONS_RIGHT, tr("Due soon")),
        ] {
            ch |= m.toggle(ui, on, (icon, None), label).changed();
        }
        m.line(ui);
        for (on, icon, label) in [
            (
                &mut p.show_scheduled_tasks,
                icons::CALENDAR_CHECK,
                tr("Show scheduled tasks"),
            ),
            (
                &mut p.due_on_calendar,
                icons::FLAG,
                tr("Due dates on the calendar"),
            ),
        ] {
            ch |= m.toggle(ui, on, (icon, None), label).changed();
        }
        m.line(ui);
        m.heading(ui, tr("Sort by"));
        for (i, (icon, label)) in [
            (icons::GRIP, tr("My order")),
            (icons::FLAG, tr("Due date")),
            (icons::GAUGE, tr("Importance")),
        ]
        .into_iter()
        .enumerate()
        {
            if m.pick(ui, self.sort_by == i, (icon, None), label, "")
                .clicked()
            {
                self.sort_by = i;
            }
        }
        m.end(ui);
        if ch {
            self.commit();
        }
    }

    /// Folds every list the panel shows (`shut`), or opens them all.
    pub(crate) fn fold_all(&mut self, today: NaiveDate, shut: bool) {
        let keys = self.section_keys(today);
        if shut {
            self.collapsed.extend(keys);
        } else {
            for k in &keys {
                self.collapsed.remove(k);
            }
        }
        self.save();
    }

    /// The task panel's right-click menu, on its empty space, its title and
    /// the headings that have no menu of their own; `rail` when the panel
    /// is folded to its strip, where there are no lists to fold.
    pub(crate) fn panel_menu(&mut self, ui: &mut egui::Ui, rail: bool) {
        let ctx = ui.ctx().clone();
        let today = Local::now().date_naive();
        let mut m = Menu::start(ui);
        if m.item_keys(
            ui,
            icons::SQUARE_CHECK,
            tr("New task…"),
            &self.menu_keys(Cmd::NewTask),
            false,
        )
        .clicked()
        {
            self.run(&ctx, Cmd::NewTask);
            ui.close();
        }
        if m.item(ui, icons::LIST_PLUS, tr("New task list…"), false)
            .clicked()
        {
            // opens from the + button, where it always does
            self.click_new_list = true;
            ui.close();
        }
        let open = self.data.tasks.iter().any(|t| !t.done && !t.archived);
        if m.row(
            ui,
            open,
            icons::SHUFFLE,
            tr("Plan my tasks"),
            &self.menu_keys(Cmd::Plan),
            false,
        )
        .on_disabled_hover_text(tr("No open tasks"))
        .clicked()
        {
            self.run(&ctx, Cmd::Plan);
            ui.close();
        }
        m.line(ui);
        if !rail {
            let keys = self.section_keys(today);
            let any_open = keys.iter().any(|k| !self.collapsed.contains(k));
            let any_shut = keys.iter().any(|k| self.collapsed.contains(k));
            if m.item_if(
                ui,
                any_shut,
                icons::CHEVRONS_UP_DOWN,
                tr("Expand all lists"),
                false,
            )
            .clicked()
            {
                self.fold_all(today, false);
                ui.close();
            }
            if m.item_if(
                ui,
                any_open,
                icons::CHEVRONS_DOWN_UP,
                tr("Collapse all lists"),
                false,
            )
            .clicked()
            {
                self.fold_all(today, true);
                ui.close();
            }
        }
        m.sub(ui, icons::SLIDERS, tr("List options"), |ui| {
            self.list_options(ui)
        });
        if !rail {
            if let Some(tag) = self.filter_tag.clone() {
                if m.item(
                    ui,
                    icons::FILTER_X,
                    &trf("Stop filtering by #{}", &[&tag]),
                    false,
                )
                .clicked()
                {
                    self.filter_tag = None;
                    ui.close();
                }
            }
        }
        let done = self.done_ids().len();
        if m.item_if(
            ui,
            done > 0,
            icons::ARCHIVE,
            tr("Archive completed tasks"),
            false,
        )
        .on_disabled_hover_text(tr("No completed tasks"))
        .clicked()
        {
            let n = self.archive_done();
            self.say(
                &ctx,
                trn(n, "Archived 1 task", "Archived {} tasks", &[&n]),
                true,
            );
            ui.close();
        }
        m.line(ui);
        let right = self.data.prefs.sidebar_side == PanelSide::Right;
        let (icon, label) = if right {
            (icons::PANEL_LEFT, tr("Move the panel to the left"))
        } else {
            (icons::PANEL_RIGHT, tr("Move the panel to the right"))
        };
        if m.item(ui, icon, label, false).clicked() {
            self.data.prefs.sidebar_side = if right {
                PanelSide::Left
            } else {
                PanelSide::Right
            };
            self.save();
            ui.close();
        }
        let (icon, label) = match (rail, right) {
            (false, false) => (icons::PANEL_LEFT_CLOSE, tr("Hide the task panel")),
            (false, true) => (icons::PANEL_RIGHT_CLOSE, tr("Hide the task panel")),
            (true, false) => (icons::PANEL_LEFT_OPEN, tr("Show the task panel")),
            (true, true) => (icons::PANEL_RIGHT_OPEN, tr("Show the task panel")),
        };
        if m.item_keys(ui, icon, label, &self.menu_keys(Cmd::ToggleTasks), false)
            .clicked()
        {
            self.run(&ctx, Cmd::ToggleTasks);
            ui.close();
        }
        m.end(ui);
    }

    /// Everything above the bottom row: the title with the panel's toggle
    /// and list options, the tag filter and the task lists.
    fn panel_main(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        right: bool,
        today: NaiveDate,
        c: (Color32, Color32, Color32),
    ) {
        let (muted, border) = (self.pal.muted, self.pal.border);
        // the collapse toggle in the outer corner, then the title; the
        // list options in the inner one
        let toggle = |ui: &mut egui::Ui, app: &mut App| {
            if icon_btn(
                ui,
                icons::MENU,
                17.0,
                &app.tip(tr("Hide the task panel"), Cmd::ToggleTasks),
                c,
            )
            .clicked()
            {
                app.run(ctx, Cmd::ToggleTasks);
            }
        };
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = theme::space::HAIR;
            if !right {
                // centred over the rail's own, so it stays put as the panel
                // folds; drawn in a child, as sticking out past the panel's
                // margin would make the panel widen itself every frame
                let (slot, _) = ui.allocate_exact_size(vec2(29.0, 29.0), Sense::hover());
                let mut b = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(slot.translate(vec2(-2.5, 0.0)))
                        .id_salt("panel_menu"),
                );
                toggle(&mut b, self);
                ui.add_space(theme::space::SNUG);
            }
            // not selectable, so a right click on it opens the panel's menu
            ui.add(
                egui::Label::new(RichText::new(tr("Tasks")).font(theme::bold(theme::size::TITLE)))
                    .selectable(false),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if right {
                    toggle(ui, self);
                    ui.add_space(theme::space::TIGHT);
                }
                ui.spacing_mut().item_spacing.x = theme::space::TIGHT;
                let b = icon_btn(ui, icons::SLIDERS, 16.0, tr("List options"), c);
                egui::Popup::menu(&b).show(|ui| self.list_options(ui));
                // fold every list, or open them all once all are folded
                let keys = self.section_keys(today);
                let all_shut = keys.iter().all(|k| self.collapsed.contains(k));
                let (glyph, tip) = if all_shut {
                    (icons::CHEVRONS_UP_DOWN, tr("Expand all lists"))
                } else {
                    (icons::CHEVRONS_DOWN_UP, tr("Collapse all lists"))
                };
                if icon_btn(ui, glyph, 16.0, tip, c).clicked() {
                    self.fold_all(today, !all_shut);
                }
            });
        });
        // tags as a quick filter
        let mut tags: Vec<String> = self
            .data
            .tasks
            .iter()
            .filter(|t| !t.done)
            .flat_map(|t| t.tags.clone())
            .collect();
        tags.sort();
        tags.dedup();
        if !tags.is_empty() {
            ui.add_space(theme::space::HAIR);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                for t in &tags {
                    let on = self.filter_tag.as_deref() == Some(t.as_str());
                    if crate::controls::pick(
                        ui,
                        on,
                        RichText::new(format!("#{t}"))
                            .size(theme::size::SMALL)
                            .color(muted),
                    )
                    .clicked()
                    {
                        self.filter_tag = if on { None } else { Some(t.clone()) };
                    }
                }
            });
        }
        ui.add_space(theme::space::ITEM);

        // which tasks go where
        let p = self.data.prefs.clone();
        let tag = self.filter_tag.clone();
        let groups = self.due_groups(today, tag.as_deref());
        let open_tasks = self.open_tasks(tag.as_deref());
        let ids = |f: &dyn Fn(&Task) -> bool| -> Vec<u64> {
            open_tasks.iter().filter(|t| f(t)).map(|t| t.id).collect()
        };
        let visible_in_list =
            |t: &Task| p.show_scheduled_tasks || !self.data.task_is_scheduled(t.id);
        let mut lists: Vec<(u64, String, String, Color32, Vec<u64>)> = Vec::new();
        for id in std::iter::once(0).chain(self.data.lists.iter().map(|l| l.id)) {
            let (_, color, icon) = self.data.list_look(id);
            let name = self.data.list_title(id);
            lists.push((
                id,
                name,
                icon,
                rgb(color),
                ids(&|t| t.list == id && visible_in_list(t)),
            ));
        }
        let done_ids = self.done_ids();

        // the bar gets its own lane beside the lists instead of
        // floating over them, with room for their washes, which
        // reach 6 points past the content
        ui.spacing_mut().scroll = egui::style::ScrollStyle {
            bar_inner_margin: 9.0,
            ..egui::style::ScrollStyle::solid()
        };
        let mut area = egui::ScrollArea::vertical()
            .id_salt("tasklist")
            .auto_shrink([false, false]);
        if self.morph.moving {
            // the moving copy shows the list as far down as the panel had it
            area = area.vertical_scroll_offset(self.morph.scroll);
        }
        let out = area.show(ui, |ui| {
            let space = (!self.morph.moving).then(|| scroll_space(ui, "lists"));
            // every section is drawn alike: a header row (icon, name,
            // count, then its actions) and its tasks, flat on the
            // panel. A thin line parts the pinned groups, the lists
            // and Completed.
            let divider = |ui: &mut egui::Ui| {
                ui.add_space(theme::space::TIGHT);
                let (r, _) = ui.allocate_exact_size(
                    vec2(ui.available_width(), theme::stroke::HAIR),
                    Sense::hover(),
                );
                ui.painter().rect_filled(r, 0.0, border);
                ui.add_space(theme::space::TIGHT);
            };
            // room for a list's drop wash, which reaches above its heading
            ui.add_space(theme::space::SNUG);
            for (key, name, icon, color, items) in &groups {
                self.section(
                    ui,
                    ctx,
                    key,
                    name,
                    Some((icon, *color)),
                    *color,
                    items,
                    None,
                );
            }
            if !groups.is_empty() {
                divider(ui);
            }
            for (id, name, icon, color, items) in &lists {
                let glyph = Some((icon.as_str(), *color)).filter(|g| !g.0.is_empty());
                self.section(
                    ui,
                    ctx,
                    &format!("list{id}"),
                    name,
                    glyph,
                    *color,
                    items,
                    Some(*id),
                );
            }
            if self.data.is_bare() {
                self.first_steps(ui);
            }
            if !done_ids.is_empty() {
                divider(ui);
                self.section(
                    ui,
                    ctx,
                    "done",
                    tr("Completed"),
                    Some((icons::CHECK, muted)),
                    muted,
                    &done_ids,
                    None,
                );
            }
            ui.add_space(theme::space::INSET);
            ui.add_space(theme::space::SECTION);
            if let Some(s) = space {
                context_menu(&s, |ui| self.panel_menu(ui, false));
            }
            if !self.morph.moving {
                crate::controls::follow_focus(ui);
            }
        });
        if !self.morph.moving {
            self.morph.scroll = out.state.clamped_offset().y;
        }
        self.morph.view = Some(out.inner_rect.y_range());
        // carried out of the panel
        let inside = ui.rect_contains_pointer(out.inner_rect);
        if self.drag_task.is_some() && !inside && self.drag_next.is_none() {
            self.drag_next = Some(None);
        }
    }

    /// One collapsible group of tasks with its heading.
    #[allow(clippy::too_many_arguments)]
    fn section(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        key: &str,
        name: &str,
        icon: Option<(&str, Color32)>,
        color: Color32,
        items: &[u64],
        list: Option<u64>,
    ) {
        let (muted, text, side) = (self.pal.muted, self.pal.text, self.pal.side);
        let collapsed = self.collapsed.contains(key);
        // a task dragged from another list can be dropped anywhere on this
        // one: its heading or its tasks. The mark goes under both.
        let drop_task = self.drag_task.filter(|_| {
            list.is_some_and(|l| {
                l == 0 || self.data.lists.iter().any(|x| x.id == l && !x.read_only)
            })
        });
        let drop_task = drop_task.filter(|t| {
            self.data
                .task(*t)
                .is_some_and(|t| Some(t.list) != list && !t.done && !self.data.is_mirrored(t))
        });
        let drop_mark = ui.painter().add(egui::Shape::Noop);
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click());
        // the menu button sits on the row, so the row itself is not "hovered" there
        let editing = list.is_some() && self.list_edit.as_ref().map(|e| e.id) == list;
        let glow = ctx.animate_bool_with_time(
            ids::section(key),
            resp.hovered() || ui.rect_contains_pointer(r) || editing,
            motion::HOVER.secs(),
        );
        // hover is a see-through wash of the list's own colour, so it sits
        // on the list's background instead of covering it with grey
        let tint = if list.is_some() {
            mix(color, text, 0.25)
        } else {
            text
        };
        if glow > 0.0 {
            fill_squircle(
                ui.painter(),
                r.expand2(vec2(ROW_WASH, 0.0)),
                theme::radius::BLOCK,
                tint.gamma_multiply(0.07 * glow),
            );
        }
        let p = ui.painter();
        // the icon stands over the tasks' tick boxes and the name lines up
        // with their titles
        let ic = pos2(r.left() + ROW_PAD + TASK_CHECK * 0.5, r.center().y);
        let shelf = shelf_of(key);
        if let Some(s) = shelf {
            self.morph.seen.push((s, ic));
        }
        // while the panel moves, the icon is drawn gliding instead
        let hide = self.morph.moving && shelf.is_some();
        match icon {
            _ if hide => {}
            Some((g, c)) => {
                p.text(
                    ic,
                    Align2::CENTER_CENTER,
                    g,
                    FontId::proportional(theme::size::UI),
                    c,
                );
            }
            None => {
                p.circle_stroke(ic, 5.5, Stroke::new(theme::stroke::FOCUS, color));
            }
        }
        let name_x = r.left() + ROW_PAD + TASK_CHECK + ui.spacing().item_spacing.x;
        let count = items.len().to_string();
        let pill_w = 10.0 + 8.0 * count.len() as f32;
        // a long name ends in "…" before its count and the row's buttons,
        // which start at the add button of a list, the archive button of
        // Completed, or the chevron
        let buttons = if list.is_some() {
            76.0
        } else if key == "done" || key == "flydone" {
            50.0
        } else {
            20.0
        };
        let room = (r.right() - buttons - 6.0 - 18.0 - pill_w * 0.5 - name_x).max(24.0);
        let mut job = egui::text::LayoutJob::simple_singleline(
            name.to_string(),
            theme::bold(theme::size::UI),
            text,
        );
        job.wrap = egui::text::TextWrapping::truncate_at_width(room);
        let galley = ui.fonts_mut(|f| f.layout_job(job));
        let cut = galley.elided;
        let g = Rect::from_min_size(
            pos2(name_x, r.center().y - galley.size().y * 0.5),
            galley.size(),
        );
        p.galley(g.min, galley, text);
        let resp = if cut { resp.on_hover_text(name) } else { resp };
        focus_button(ui, &resp, name);
        let p = ui.painter();
        let pill = Rect::from_center_size(pos2(g.right() + 18.0, r.center().y), vec2(pill_w, 18.0));
        let pill_fill = mix(side, text, 0.10);
        fill_squircle(p, pill, pill.height() * 0.5, pill_fill);
        p.text(
            pill.center(),
            Align2::CENTER_CENTER,
            count,
            FontId::proportional(theme::size::SMALL),
            theme::readable(muted, text, pill_fill),
        );
        // chevron turns as the group opens
        let turn = ctx.animate_bool_with_time(
            ids::section_chevron(key),
            !collapsed,
            motion::NORMAL.secs(),
        );
        let c = pos2(r.right() - 10.0, r.center().y);
        let ang = std::f32::consts::PI * (1.0 - 0.5 * turn); // left when closed, down when open
        let dir = vec2(ang.cos(), ang.sin());
        let perp = vec2(-dir.y, dir.x);
        let tip = c + dir * 3.0;
        p.line_segment([tip, tip - dir * 5.0 + perp * 5.0], Stroke::new(1.6, muted));
        p.line_segment([tip, tip - dir * 5.0 - perp * 5.0], Stroke::new(1.6, muted));
        let mut add_clicked = false;
        if let Some(lid) = list {
            let pr = Rect::from_center_size(pos2(r.right() - 64.0, r.center().y), vec2(24.0, 24.0));
            let add = ui
                .interact(pr, ids::list_add(lid), Sense::click())
                .on_hover_text(tr("New task"));
            focus_button(
                ui,
                &add,
                &trf("New task in {}", &[&self.data.list_title(lid)]),
            );
            row_btn(
                ui,
                pr,
                &add,
                icons::PLUS,
                theme::size::UI,
                glow,
                false,
                text,
                (muted, text),
            );
            add_clicked = add.clicked();
        }
        // the Completed list puts its tasks away in one go
        if key == "done" || key == "flydone" {
            let pr = Rect::from_center_size(pos2(r.right() - 38.0, r.center().y), vec2(24.0, 24.0));
            let b = ui
                .interact(pr, ids::section(&format!("{key}_archive")), Sense::click())
                .on_hover_text(tr("Archive completed tasks"));
            focus_button(ui, &b, tr("Archive completed tasks"));
            row_btn(
                ui,
                pr,
                &b,
                icons::ARCHIVE,
                theme::size::UI,
                glow,
                false,
                text,
                (muted, text),
            );
            if b.clicked() {
                let n = self.archive_done();
                self.say(
                    ctx,
                    trn(n, "Archived 1 task", "Archived {} tasks", &[&n]),
                    true,
                );
                return;
            }
        }
        if add_clicked {
            if let Some(l) = list {
                self.open_new_task(l);
            }
            self.collapsed.remove(key);
        } else if resp.clicked() {
            if collapsed {
                self.collapsed.remove(key);
            } else {
                self.collapsed.insert(key.to_string());
            }
            if !key.starts_with("fly") {
                self.save();
            }
        }
        // a list is renamed, recoloured or removed from its menu: the
        // three dots at the end of the row, or a right click
        if let Some(lid) = list {
            let at = r.right_bottom() + vec2(0.0, 2.0);
            let dr = Rect::from_center_size(pos2(r.right() - 38.0, r.center().y), vec2(24.0, 24.0));
            let dots = ui
                .interact(dr, ids::list_dots(lid), Sense::click())
                .on_hover_text(tr("Edit or remove"));
            focus_button(
                ui,
                &dots,
                &trf("Edit or remove {}", &[&self.data.list_title(lid)]),
            );
            let menu = egui::Popup::menu(&dots);
            let open = menu.is_open();
            row_btn(
                ui,
                dr,
                &dots,
                icons::ELLIPSIS,
                theme::size::UI,
                glow,
                open,
                text,
                (muted, text),
            );
            menu.show(|ui| self.list_menu(ui, lid, at));
            context_menu(&resp, |ui| self.list_menu(ui, lid, at));
        } else if !key.starts_with("fly") {
            // a pinned group or Completed has no menu of its own
            context_menu(&resp, |ui| self.panel_menu(ui, false));
        }
        let a =
            ctx.animate_bool_with_time(ids::section_open(key), !collapsed, motion::NORMAL.secs());
        // A task held over the rows goes where it is let go, in the panel's
        // own order: one of this section's, or one from another list, which
        // moves to this one there. The row held folds out of its place and a
        // landing slot opens where it would go, the rows under it sliding
        // down to make room.
        let place = self.drag_task.filter(|t| {
            self.sort_by == 0
                && !collapsed
                && !key.ends_with("done")
                && (items.contains(t) || drop_task == Some(*t))
        });
        let slot_id = ids::drop_gap((key, "slot"));
        let gen_id = ids::drop_gap((key, "gen"));
        // a drop starts the rows' motion afresh, so nothing slides back
        let gen: u32 = ctx.data(|d| d.get_temp(gen_id)).unwrap_or(0);
        // the task carried here, or let go elsewhere a moment ago, and the
        // rows making room for it
        let time = ctx.input(|i| i.time);
        let mut carried: Option<Carried> = ctx.data(|d| d.get_temp(slot_id));
        if let Some(t) = place.filter(|t| carried.as_ref().is_none_or(|c| c.0 != *t)) {
            carried = Some((t, Default::default()));
        }
        let here = self.drag_to.clone().filter(|to| to.key == key);
        let own = place.is_some_and(|t| items.contains(&t));
        if let Some(c) = &mut carried {
            // it leaves its list for another one; a day's group keeps it
            let leaves = |to: &DropAt| own && list.is_some() && to.list.is_some();
            let to = match &self.drag_to {
                _ if place.is_none() => None,
                Some(to) if to.key == key => to.slot,
                Some(to) if leaves(to) => Some(Slot::Away),
                _ => None,
            };
            c.1.aim(time, to);
            if c.1.moving(time) {
                ctx.request_repaint();
            }
            ctx.data_mut(|d| {
                if c.1.moving(time) || place.is_some() {
                    d.insert_temp(slot_id, c.clone());
                } else {
                    d.remove_temp::<Carried>(slot_id);
                }
            });
        }
        let mover = carried.as_ref().map(|c| c.0);
        let open = |at: Slot| carried.as_ref().map_or(0.0, |c| c.1.open(time, at));
        let out = carried.as_ref().map_or(0.0, |c| c.1.out(time));
        let row_h: f32 = ctx.data(|d| d.get_temp(ids::drag_row_h())).unwrap_or(40.0);
        // in a list, tasks that are subtasks on their server come under
        // their parent; a day's group shows each where it is due
        let rows = match list {
            Some(_) => self.data.nested(items),
            None => items.iter().map(|id| (*id, 0)).collect(),
        };
        // those under the one held on its server go along with it, but not
        // to another list
        let nested = rows.iter().any(|r| r.1 > 0);
        let under = |id: Option<u64>| -> Vec<u64> {
            match rows.iter().position(|r| Some(r.0) == id) {
                Some(at) => rows[at + 1..]
                    .iter()
                    .take_while(|r| r.1 > rows[at].1)
                    .map(|r| r.0)
                    .collect(),
                None => vec![],
            }
        };
        let along = under(mover);
        let stays = own && here.is_some();
        let tall = |id: u64| ids::drop_gap(("tall", id));
        let tall_of = |id: u64| ctx.data(|d| d.get_temp::<f32>(tall(id))).unwrap_or(row_h);
        let space = ui.spacing().item_spacing.y;
        // and unfold again under the one let go a moment ago
        let just = ctx.data(|d| d.get_temp::<(u64, f64)>(ids::just_moved()));
        let (back, unfolds) = match just {
            Some((t, at)) => (under(Some(t)), motion::unfolding(time - at)),
            None => (vec![], 0.0),
        };
        // the rows other than those carried, where they are drawn
        let mut others: Vec<(u64, Rect)> = vec![];
        if a > 0.0 {
            ui.scope(|ui| {
                ui.set_opacity(a);
                for &(id, depth) in &rows {
                    self.landing(ui, open(Slot::Before(id)), row_h);
                    let held = place == Some(id);
                    let goes = along.contains(&id);
                    let goes_id = ids::drop_gap((key, gen, "along", id));
                    let gone = match depth {
                        0 => 0.0,
                        _ => motion::eased(ctx, goes_id, goes && stays),
                    };
                    let h = if mover == Some(id) {
                        row_h
                    } else {
                        tall_of(id)
                    };
                    // out of the list while it is carried over the lists; a
                    // faint placeholder while it is carried elsewhere
                    let lift = if mover == Some(id) {
                        out
                    } else if back.contains(&id) {
                        unfolds.max(gone)
                    } else {
                        gone
                    };
                    let dim = motion::eased(ctx, ids::drop_gap((key, gen, "dim", id)), held);
                    // a subtask on its server is further in than its parent
                    let x = crate::subtasks::inset(depth, ui.available_width());
                    let room = Rect::from_min_max(
                        ui.cursor().min + vec2(x, 0.0),
                        ui.available_rect_before_wrap().max,
                    );
                    let r = ui
                        .scope_builder(egui::UiBuilder::new().max_rect(room), |ui| {
                            self.carried_row(ui, ctx, id, key, tint, (lift, dim, h))
                        })
                        .inner;
                    // what is folded away takes its space along
                    ui.add_space(-space * lift);
                    if nested && lift <= 0.0 {
                        ctx.data_mut(|d| d.insert_temp(tall(id), r.height()));
                    }
                    if mover != Some(id) && !(goes && stays) {
                        others.push((id, r));
                    }
                }
                // a list always says something under its heading
                // while it has none: not once one is carried in, and already
                // when its only one is carried off
                let bare = match items {
                    [] => 1.0 - open(Slot::End),
                    [one] if mover == Some(*one) => open(Slot::Away),
                    _ => 0.0,
                };
                if bare > 0.0 && list.is_some() {
                    let top = ui.cursor().min;
                    let mut line = ui.new_child(
                        egui::UiBuilder::new().max_rect(ui.max_rect().with_min_y(top.y)),
                    );
                    line.multiply_opacity(bare);
                    line.horizontal(|ui| {
                        // under the heading's icon
                        ui.add_space(ROW_PAD);
                        ui.label(
                            RichText::new(tr("No open tasks"))
                                .size(theme::size::SMALL)
                                .color(muted),
                        );
                    });
                    let tall = line.min_rect().bottom() - top.y + space;
                    ui.add_space((tall + theme::space::TIGHT) * bare);
                }
                self.landing(ui, open(Slot::End), row_h);
            });
            ui.add_space(theme::space::SNUG * a);
        }
        // Under the pointer, this section says where the slot goes next: before
        // the first row whose middle is under the pointer, as the rows are
        // drawn now. Over one where the task can't go there is none.
        let area = Rect::from_min_max(r.min, pos2(r.max.x, ui.cursor().min.y.max(r.max.y)))
            .expand2(vec2(ROW_WASH, theme::space::HAIR));
        let pos = ctx.input(|i| i.pointer.latest_pos());
        if let Some(pos) =
            pos.filter(|_| self.drag_task.is_some() && ui.rect_contains_pointer(area))
        {
            let slot = place.map(|_| {
                let rects: Vec<Rect> = others.iter().map(|o| o.1).collect();
                let next = others.get(crate::controls::drop_slot(&rects, pos.y));
                next.map_or(Slot::End, |o| Slot::Before(o.0))
            });
            let at = (slot.is_some() || drop_task.is_some()).then(|| DropAt {
                key: key.into(),
                list,
                slot,
            });
            if at != self.drag_to {
                ctx.request_repaint();
            }
            self.drag_next = Some(at);
        }
        if here.is_some() {
            // the card under the pointer shows it has found a place
            ctx.data_mut(|d| d.insert_temp(ids::drag_over_slot(), true));
        }
        // a list is flat on the panel like every section; while a task from
        // another list is held, it shows as a card to drop it on, lit up
        // while the task is over it
        if list.is_some() {
            let over = drop_task.is_some() && here.is_some();
            let held = ctx.animate_bool_with_time(
                ids::section_drop((key, "held")),
                drop_task.is_some(),
                motion::HOVER.secs(),
            );
            let lit =
                ctx.animate_bool_with_time(ids::section_drop(key), over, motion::HOVER.secs());
            if held > 0.0 {
                let soft = mix(color, text, 0.25);
                let fill = soft.gamma_multiply((0.05 + 0.09 * lit) * held);
                let line = Stroke::new(
                    theme::stroke::HAIR + 0.5 * lit,
                    mix(soft, color, lit).gamma_multiply((0.30 + 0.70 * lit) * held),
                );
                ui.painter().set(
                    drop_mark,
                    egui::Shape::convex_polygon(
                        crate::squircle_points(area, theme::radius::BLOCK),
                        fill,
                        line,
                    ),
                );
            }
        }
        // let go in the panel, it goes where the slot is
        let released = ctx.input(|i| i.pointer.any_released());
        let inside = pos.is_some_and(|p| ui.clip_rect().contains(p));
        let (Some(tid), Some(to)) = (place.or(drop_task), here.filter(|_| released && inside))
        else {
            return;
        };
        let beside = match to.slot {
            Some(Slot::Before(next)) => Some((next, false)),
            Some(_) => others.last().map(|o| (o.0, true)),
            None => None,
        };
        let into = list.filter(|_| drop_task.is_some());
        if let Some((near, after)) = beside {
            // under a parent it goes after the whole of what it is not under
            let next_to = self::beside(&rows, tid, near);
            let _ = self.act(Command::MoveTask {
                id: tid,
                next_to,
                after: after || next_to != near,
                list: into,
            });
        } else if let Some(lid) = into {
            self.move_to_list(tid, lid);
        }
        self.landed(ctx, key, tid);
        if into.is_some() {
            self.say(ctx, trf("Moved to {}", &[&name]), true);
        }
    }

    /// The gap a carried task would land in, `t` (0..1) of the way to its
    /// height `h`: a squircle washed in the accent.
    fn landing(&self, ui: &mut egui::Ui, t: f32, h: f32) {
        if t <= 0.0 {
            return;
        }
        let w = ui.available_width();
        let (r, _) = ui.allocate_exact_size(vec2(w, h * t), Sense::hover());
        // the space after it opens along with it
        ui.add_space(-ui.spacing().item_spacing.y * (1.0 - t));
        let slot = r.shrink2(vec2(0.0, 1.0)).expand2(vec2(ROW_WASH, 0.0));
        crate::controls::paint_slot(ui.painter(), slot, self.pal.accent, t);
    }

    /// A task's row while it may be carried: as usual at rest, faded to a
    /// placeholder by `dim`, and folded away by `lift` (both 0..1), its
    /// height `h` closing from the bottom. Gives where it is drawn.
    fn carried_row(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        id: u64,
        key: &str,
        tint: Color32,
        (lift, dim, h): (f32, f32, f32),
    ) -> Rect {
        if lift <= 0.0 {
            return ui
                .scope(|ui| {
                    ui.multiply_opacity(1.0 - 0.65 * dim);
                    self.task_row(ui, ctx, id, key, tint)
                })
                .inner;
        }
        let shown = (h * (1.0 - lift)).max(0.0);
        let top = ui.cursor().min;
        let w = ui.available_width();
        let full = Rect::from_min_size(top, vec2(w, h));
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(full)
                .layout(Layout::top_down(Align::Min)),
        );
        let clip = Rect::from_min_size(top - vec2(ROW_WASH, 0.0), vec2(w + 2.0 * ROW_WASH, shown));
        child.set_clip_rect(clip.intersect(ui.clip_rect()));
        child.multiply_opacity((1.0 - lift) * (1.0 - 0.65 * dim));
        self.task_row(&mut child, ctx, id, key, tint);
        ui.add_space(shown);
        Rect::from_min_size(top, vec2(w, shown))
    }

    /// A carried task was let go at its new place: the rows start their
    /// motion afresh there, so none slides back, and the row glows a moment.
    fn landed(&mut self, ctx: &egui::Context, key: &str, task: u64) {
        let gen_id = ids::drop_gap((key, "gen"));
        let now = ctx.input(|i| i.time);
        ctx.data_mut(|d| {
            let gen = d.get_temp_mut_or_default::<u32>(gen_id);
            *gen = gen.wrapping_add(1);
            d.remove_temp::<Carried>(ids::drop_gap((key, "slot")));
            d.insert_temp(ids::just_moved(), (task, now));
        });
        self.drag_task = None;
    }

    /// The completed tasks not yet archived.
    fn done_ids(&self) -> Vec<u64> {
        self.data
            .tasks
            .iter()
            .filter(|t| t.done && !t.archived)
            .map(|t| t.id)
            .collect()
    }

    /// The keys of every list the panel shows, to fold or unfold them all.
    pub(crate) fn section_keys(&self, today: NaiveDate) -> Vec<String> {
        let mut keys: Vec<String> = self
            .due_groups(today, self.filter_tag.as_deref())
            .iter()
            .map(|g| g.0.to_string())
            .collect();
        keys.extend(
            std::iter::once(0)
                .chain(self.data.lists.iter().map(|l| l.id))
                .map(|id| format!("list{id}")),
        );
        if !self.done_ids().is_empty() {
            keys.push("done".into());
        }
        keys
    }

    /// Everything the rail has a button for, in order, with its icon and
    /// colour: the pinned groups, the lists, then Completed.
    fn shelves(&self, today: NaiveDate) -> Vec<(Shelf, String, Color32, String)> {
        let mut out: Vec<(Shelf, String, Color32, String)> = self
            .due_groups(today, None)
            .into_iter()
            .map(|(key, name, icon, color, _)| {
                (Shelf::Due(key), icon.to_string(), color, name.to_string())
            })
            .collect();
        for lid in std::iter::once(0).chain(self.data.lists.iter().map(|l| l.id)) {
            let (_, color, glyph) = self.data.list_look(lid);
            out.push((
                Shelf::List(lid),
                glyph,
                rgb(color),
                self.data.list_title(lid),
            ));
        }
        if !self.done_ids().is_empty() {
            out.push((
                Shelf::Done,
                icons::CHECK.to_string(),
                self.pal.muted,
                tr("Completed").into(),
            ));
        }
        out
    }

    /// The open tasks, only those tagged `tag` when given, in the chosen order.
    fn open_tasks(&self, tag: Option<&str>) -> Vec<&Task> {
        let mut open: Vec<&Task> = self
            .data
            .tasks
            .iter()
            .filter(|t| !t.done && tag.is_none_or(|g| t.tags.iter().any(|x| x == g)))
            .collect();
        match self.sort_by {
            1 => open.sort_by_key(|t| t.due.unwrap_or(NaiveDate::MAX)),
            2 => open.sort_by_key(|t| if t.priority == 0 { 10 } else { t.priority }),
            _ => {}
        }
        open
    }

    /// The groups pinned above the lists that have tasks: key, name, icon,
    /// colour and tasks. Overdue always shows; the others as set.
    fn due_groups(&self, today: NaiveDate, tag: Option<&str>) -> Vec<DueGroup> {
        let p = &self.data.prefs;
        let tomorrow = today + Duration::days(1);
        let soon_from = if p.show_due_tomorrow {
            2
        } else if p.show_due_today {
            1
        } else {
            0
        };
        let open = self.open_tasks(tag);
        let groups: [(
            &'static str,
            &'static str,
            &'static str,
            Color32,
            bool,
            &dyn Fn(NaiveDate) -> bool,
        ); 4] = [
            (
                "overdue",
                tr("Overdue"),
                icons::ALARM,
                self.pal.danger,
                true,
                &|d| d < today,
            ),
            (
                "today",
                tr("Due today"),
                icons::SUN,
                theme::warning(self.pal.dark),
                p.show_due_today,
                &|d| d == today,
            ),
            (
                "tomorrow",
                tr("Due tomorrow"),
                icons::ARROW_RIGHT,
                theme::warning(self.pal.dark),
                p.show_due_tomorrow,
                &|d| d == tomorrow,
            ),
            (
                "soon",
                tr("Due soon"),
                icons::CHEVRONS_RIGHT,
                theme::warning(self.pal.dark),
                p.show_due_soon,
                &|d| (soon_from..=DUE_SOON_DAYS).contains(&(d - today).num_days()),
            ),
        ];
        groups
            .into_iter()
            .filter(|g| g.4)
            .map(|(key, name, icon, color, _, f)| {
                (
                    key,
                    name,
                    icon,
                    color,
                    open.iter()
                        .filter(|t| t.due.is_some_and(f))
                        .map(|t| t.id)
                        .collect::<Vec<u64>>(),
                )
            })
            .filter(|g| !g.4.is_empty())
            .collect()
    }

    /// Archives every completed task, as one step that can be undone.
    pub fn archive_done(&mut self) -> usize {
        self.snapshot();
        let n = self.data.archive_done();
        self.commit();
        n
    }

    /// Puts a task in another list, as one step that can be undone.
    pub fn move_to_list(&mut self, id: u64, list: u64) {
        if self.data.task(id).is_some_and(|t| self.data.is_mirrored(t)) {
            return;
        }
        self.snapshot();
        if let Some(x) = self.data.task_mut(id) {
            x.list = list;
        }
        self.commit();
    }

    /// The right-click menu of a task's row. `salt` names its section.
    fn task_menu(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, t: &Task, salt: &str) {
        let id = t.id;
        let mut m = Menu::start(ui);
        if m.item(ui, icons::PEN, tr("Edit…"), false).clicked() {
            self.edit_task(id);
            ui.close();
        }
        self.note_item(ui, &mut m, id);
        if m.item(ui, icons::LIST_PLUS, tr("Add subtask"), false)
            .clicked()
        {
            let end = Some(Typed::New(None));
            self.renaming = Some(Renaming::new(id, end, salt, ""));
            ui.close();
        }
        // one that comes from GitHub stays in its list
        if !self.data.is_mirrored(t) {
            m.sub(ui, icons::ARROW_RIGHT, tr("Move to list"), |ui| {
                let s = Menu::start(ui);
                for (lid, name, col) in self.list_items(true) {
                    let (icon, name) = name.split_once(' ').unwrap_or_default();
                    let icon = (icon, Some(col));
                    let on = t.list == lid;
                    if s.pick(ui, on, icon, name, "").clicked() {
                        self.move_to_list(id, lid);
                        ui.close();
                    }
                }
                s.end(ui);
            });
        }
        self.focus_sub(ui, &m, id);
        m.line(ui);
        if m.item(ui, icons::TRASH, tr("Delete task"), true).clicked() {
            self.delete_task(ctx, id);
            ui.close();
        }
        m.end(ui);
    }

    /// One task in a list. `tint` is the colour its hover is washed in.
    /// Gives back where the row is.
    fn task_row(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        id: u64,
        salt: &str,
        tint: Color32,
    ) -> Rect {
        let Some(t) = self.data.task(id).cloned() else {
            return Rect::NOTHING;
        };
        let today = Local::now().date_naive();
        let (muted, text, border) = (self.pal.muted, self.pal.text, self.pal.border);
        let scheduled = self.data.task_is_scheduled(id);
        ui.push_id((salt, id), |ui| {
            // the row from its top to its chips, as tall as it was last drawn:
            // under its buttons, so each of them keeps its own click
            let head_id = ui.scope_id().with("head");
            let last = ui.data(|d| d.get_temp::<egui::Vec2>(head_id));
            let head = last.map(|size| {
                let r = Rect::from_min_size(ui.cursor().min, size);
                ui.interact(r, head_id.with("row"), Sense::CLICK | Sense::DRAG)
            });
            let mut head_bottom = ui.cursor().top();
            // the title, unless its name is being changed
            let mut name: Option<egui::Response> = None;
            let mut renamed: Option<bool> = None;
            // the hover goes under the row, painted once its size is known,
            // and the glow of a task just let go here under that
            let settle = ui.painter().add(egui::Shape::Noop);
            let under = ui.painter().add(egui::Shape::Noop);
            let inner = egui::Frame::new()
                .inner_margin(Margin {
                    left: ROW_PAD as i8,
                    right: ROW_PAD as i8,
                    top: theme::space::HAIR as i8,
                    bottom: theme::space::HAIR as i8,
                })
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let btns = ui
                        .horizontal(|ui| {
                            let mut d = t.done;
                            if crate::controls::task_check(ui, &mut d, &t.title).changed() {
                                self.toggle_task(id);
                                self.say(
                                    ctx,
                                    if d {
                                        tr("Task completed")
                                    } else {
                                        tr("Task reopened")
                                    },
                                    true,
                                );
                            }
                            // the bin and the three dots keep their place at the end,
                            // so a long title stops short of them
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.spacing_mut().item_spacing.x = 0.0;
                                let (br, bin) =
                                    ui.allocate_exact_size(vec2(24.0, 22.0), Sense::click());
                                let (dr, dots) =
                                    ui.allocate_exact_size(vec2(24.0, 22.0), Sense::click());
                                let bin = bin.on_hover_text(tr("Delete task"));
                                let dots = dots.on_hover_text(tr("Edit…"));
                                focus_button(ui, &dots, &trf("Edit task {}", &[&t.title]));
                                focus_button(ui, &bin, &trf("Delete task {}", &[&t.title]));
                                ui.add_space(theme::space::TIGHT);
                                let title_width = ui.available_width();
                                ui.allocate_ui_with_layout(
                                    vec2(title_width, 22.0),
                                    Layout::left_to_right(Align::Center),
                                    |ui| {
                                        // its name, double-clicked, is changed here
                                        if let Some(r) = self.renaming.as_mut().filter(|r| {
                                            r.task == id && r.sub.is_none() && r.section == salt
                                        }) {
                                            renamed = rename_field(ui, r, theme::size::BODY);
                                            return;
                                        }
                                        // tasks left without a name by an older version still show one
                                        let mut title =
                                            RichText::new(if t.title.trim().is_empty() {
                                                tr("New task")
                                            } else {
                                                &t.title
                                            })
                                            .size(theme::size::BODY);
                                        if t.done {
                                            title = title.color(muted).strikethrough();
                                        }
                                        let r = ui
                                            .add(
                                                egui::Label::new(title)
                                                    .truncate()
                                                    .selectable(false)
                                                    .sense(Sense::click_and_drag()),
                                            )
                                            .on_hover_cursor(egui::CursorIcon::Grab);
                                        name = Some(r);
                                    },
                                );
                                [
                                    (dr, dots, icons::ELLIPSIS, theme::size::UI, text),
                                    (
                                        br,
                                        bin,
                                        icons::TRASH,
                                        theme::size::SMALL,
                                        theme::danger(ui.visuals().dark_mode),
                                    ),
                                ]
                            })
                            .inner
                        })
                        .inner;
                    // small labels under the title; the subtasks' one unfolds them
                    let mut chips: Vec<(String, Color32)> = vec![];
                    let list = Checklist::read(&t.notes);
                    let subs = &list.items;
                    let unfold = ids::subtasks(id);
                    let mut typing = self
                        .renaming
                        .take_if(|r| r.task == id && r.sub.is_some() && r.section == salt);
                    let unfolded = typing.is_some()
                        || !subs.is_empty()
                            && (ui.data(|d| d.get_temp::<bool>(unfold)).unwrap_or(false)
                                || crate::testaid::get().subtasks.as_deref()
                                    == Some(t.title.as_str()));
                    // where its block is, so a task already on the calendar
                    // is told apart at a glance
                    let mut block_tip = None;
                    if scheduled {
                        if let Some((e, n)) = self.data.shown_block(id, App::now()) {
                            let day = due_label(e.start.date(), today);
                            let mut label = if e.all_day {
                                format!("{} {day}", icons::CALENDAR_CHECK)
                            } else {
                                format!(
                                    "{} {day}, {}",
                                    icons::CALENDAR_CHECK,
                                    self.data.prefs.fmt_time(e.start.time())
                                )
                            };
                            if n > 1 {
                                label.push_str(&format!(" +{}", n - 1));
                            }
                            block_tip = Some(trn(
                                n,
                                "On the calendar",
                                "On the calendar in {} blocks",
                                &[&n],
                            ));
                            chips.push((label, self.pal.accent_text));
                        }
                    }
                    // a finished task has no deadline left to meet
                    if let Some(d) = t.due.filter(|_| !t.done) {
                        let c = if d < today {
                            theme::danger(ui.visuals().dark_mode)
                        } else {
                            muted
                        };
                        let rep = if t.repeat != Repeat::None {
                            format!("  {}", icons::REPEAT)
                        } else {
                            String::new()
                        };
                        chips.push((format!("{} {}{rep}", icons::FLAG, due_label(d, today)), c));
                    }
                    if let Some(m) = t.duration_min {
                        chips.push((fmt_duration(m), muted));
                    }
                    if t.priority != 0 {
                        chips.push((
                            format!("! {}", priority_name(t.priority)),
                            if t.priority <= 3 {
                                theme::danger(ui.visuals().dark_mode)
                            } else {
                                muted
                            },
                        ));
                    }
                    for g in &t.tags {
                        chips.push((format!("#{g}"), muted));
                    }
                    // the subtasks' chip leads, as it is the one to click
                    let sub_chip = !subs.is_empty();
                    if sub_chip {
                        let done = subs.iter().filter(|s| s.done).count();
                        chips.insert(
                            0,
                            (
                                format!("{} {done}/{}", icons::LIST_CHECKS, subs.len()),
                                muted,
                            ),
                        );
                    }
                    if !chips.is_empty() {
                        // each pill is measured first, so one that does not fit
                        // starts the next line, under the title
                        ui.horizontal_top(|ui| {
                            // the chips start where the title does: past the tick
                            // box and the gap after it
                            ui.add_space(TASK_CHECK + ui.spacing().item_spacing.x);
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = vec2(5.0, 3.0);
                                let font = FontId::proportional(theme::size::SMALL);
                                for (i, (label, c)) in chips.into_iter().enumerate() {
                                    let label_is_block = label.starts_with(icons::CALENDAR_CHECK);
                                    let g = ui.painter().layout_no_wrap(label, font.clone(), c);
                                    let size = g.size() + vec2(10.0, 2.0);
                                    let toggle = sub_chip && i == 0;
                                    let sense = if toggle {
                                        Sense::click()
                                    } else {
                                        Sense::hover()
                                    };
                                    let (r, resp) = ui.allocate_exact_size(size, sense);
                                    let edge = if toggle && (resp.hovered() || unfolded) {
                                        mix(border, text, 0.4)
                                    } else if label_is_block {
                                        mix(border, c, 0.6)
                                    } else {
                                        border
                                    };
                                    ui.painter().rect_stroke(
                                        r,
                                        theme::radius::CHIP,
                                        Stroke::new(theme::stroke::HAIR, edge),
                                        egui::StrokeKind::Inside,
                                    );
                                    let is_block = label_is_block;
                                    ui.painter().galley(r.center() - g.size() / 2.0, g, c);
                                    if is_block && !toggle {
                                        if let Some(tip) = &block_tip {
                                            resp.on_hover_text(tip.as_str());
                                        }
                                        continue;
                                    }
                                    if toggle {
                                        let tip = if unfolded {
                                            tr("Hide subtasks")
                                        } else {
                                            tr("Show subtasks")
                                        };
                                        let resp = resp
                                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                                            .on_hover_text(tip);
                                        if resp.clicked() {
                                            ui.data_mut(|d| d.insert_temp(unfold, !unfolded));
                                        }
                                    }
                                }
                            });
                        });
                    }
                    head_bottom = ui.min_rect().bottom();
                    if unfolded {
                        let was = typing.is_some();
                        let mut words = typing.take().and_then(|r| {
                            Some(subtasks::Typing {
                                of: r.sub?,
                                text: r.text,
                                fresh: r.fresh,
                            })
                        });
                        let act = subtask_rows(ui, &self.pal, &list, &mut words);
                        if let Some(w) = words {
                            if !was {
                                // the card a first click opened gives way
                                self.peek = None;
                            }
                            self.renaming = Some(Renaming {
                                fresh: w.fresh,
                                ..Renaming::new(id, Some(w.of), salt, &w.text)
                            });
                        } else if was {
                            // a first subtask left blank unfolds nothing
                            ui.data_mut(|d| d.insert_temp(unfold, !subs.is_empty()));
                        }
                        if let Some(cmd) = act.and_then(|a| a.command(NoteOf::Task(id))) {
                            ui.data_mut(|d| d.insert_temp(unfold, true));
                            let _ = self.act(cmd);
                        }
                    }
                    btns
                });
            let row = inner.response.rect;
            ui.data_mut(|d| d.insert_temp(head_id, vec2(row.width(), head_bottom - row.top())));
            // one click opens the card of its details beside the row; two
            // change its name in place
            let (mut peeked, mut lifted) = (false, false);
            if let Some(r) = name {
                let r = match head {
                    Some(head) => r | head.on_hover_cursor(egui::CursorIcon::Grab),
                    None => r,
                };
                if r.drag_started() {
                    self.drag_task = Some(id);
                    lifted = true;
                }
                if r.double_clicked() {
                    // the card the first click opened gives way
                    self.peek = None;
                    self.renaming = Some(Renaming::new(id, None, salt, &t.title));
                } else if r.clicked() {
                    peeked = true;
                }
                context_menu(&r, |ui| self.task_menu(ui, ctx, &t, salt));
            }
            // test aid: the first task's card open (KATLENDAR_SHOW_PEEK=task),
            // or that of the task with the given name
            let aid = self.shot.is_some()
                && self.frames == 30
                && self.peek.is_none()
                && (crate::testaid::get().show_peek.as_deref()).is_some_and(|p| {
                    p == "task" || self.data.task(id).is_some_and(|t| t.title == p)
                });
            if peeked || aid {
                self.peek_task(id, inner.response.rect);
            }
            match renamed {
                Some(true) => {
                    if let Some(r) = self.renaming.take() {
                        let _ = self.act(Command::RenameTask { id, title: r.text });
                    }
                }
                Some(false) => self.renaming = None,
                None => {}
            }
            if lifted {
                // the landing slot it opens is as tall as the row
                let h = inner.response.rect.height();
                ctx.data_mut(|d| d.insert_temp(ids::drag_row_h(), h));
            }
            let just = ctx.data(|d| d.get_temp::<(u64, f64)>(ids::just_moved()));
            let age = just.map(|(j, at)| (j == id, ctx.input(|i| i.time) - at));
            if let Some(k) = age.filter(|a| a.0).and_then(|a| motion::settling(a.1)) {
                let r = inner.response.rect.expand2(vec2(ROW_WASH, 0.0));
                let glow = crate::controls::settle_glow(r, self.pal.accent, k);
                ui.painter().set(settle, glow);
                ctx.request_repaint();
            }
            let hovered = ui.rect_contains_pointer(inner.response.rect);
            let glow = ctx.animate_bool_with_time(
                ids::task_row((salt, id)),
                hovered,
                motion::HOVER.secs(),
            );
            if glow > 0.0 {
                let r = inner.response.rect.expand2(vec2(ROW_WASH, 0.0));
                ui.painter().set(
                    under,
                    egui::Shape::convex_polygon(
                        crate::squircle_points(r, theme::radius::BLOCK),
                        tint.gamma_multiply(0.07 * glow),
                        Stroke::NONE,
                    ),
                );
            }
            let [(dr, dots, dg, ds, dh), (br, bin, bg, bs, bh)] = inner.inner;
            row_btn(ui, dr, &dots, dg, ds, glow, false, dh, (muted, text));
            row_btn(ui, br, &bin, bg, bs, glow, false, bh, (muted, text));
            if dots.clicked() {
                self.edit_task(id);
            }
            if bin.clicked() {
                self.delete_task(ctx, id);
            }
            inner.response.rect
        })
        .inner
    }
}
