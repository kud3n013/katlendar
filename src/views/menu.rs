//! Right-click menus: the menu of a block, and the menu look the app's
//! other menus share.

use super::*;

impl App {
    /// The right-click menu of a calendar block: colours, copy, the planner
    /// actions of a task session, and the red actions at the bottom.
    pub fn block_menu(&mut self, ui: &mut egui::Ui, id: u64) {
        let ctx = ui.ctx().clone();
        let Some(ev) = self.data.event(id).cloned() else {
            ui.close();
            return;
        };
        let muted = self.pal.muted;
        let mut m = Menu::start(ui);
        if self.data.locked(&ev).is_some() {
            // a subscribed event can only be copied
            let cal = self
                .data
                .calendar(ev.calendar)
                .map(|c| c.name.clone())
                .unwrap_or_default();
            m.heading(ui, &trf("From {} (read-only)", &[&cal]));
            if m.item_keys(
                ui,
                icons::COPY,
                tr("Copy event"),
                &self.menu_keys(Cmd::Copy),
                false,
            )
            .clicked()
            {
                self.selected = Some(id);
                self.run(&ctx, Cmd::Copy);
                ui.close();
            }
            if m.item_keys(
                ui,
                icons::PEN,
                tr("Side notes"),
                &self.menu_keys(Cmd::Edit),
                false,
            )
            .clicked()
            {
                self.edit_event_at(id, None);
                ui.close();
            }
            m.line(ui);
            self.skip_item(&ctx, ui, &mut m, &ev);
            m.end(ui);
            return;
        }
        // colour dots: "no colour" first, then the palette and one's own,
        // in two rows, each only as wide as its dots, so the menu is as
        // wide as its longest line and no wider; one's own unfolds a
        // picker under them
        let mut pick: Option<Option<[u8; 3]>> = None;
        let own_key = ui.scope_id().with(("own-colour", id));
        let own = ev.color.filter(|c| crate::dialogs::off_palette(*c));
        for row in 0..2 {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing = vec2(theme::space::ITEM, theme::space::ITEM);
                ui.add_space(theme::space::ITEM);
                if row == 0 {
                    let (r, resp) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::click());
                    let c = if resp.hovered() { self.pal.text } else { muted };
                    ui.painter().circle_stroke(
                        r.center(),
                        8.5,
                        Stroke::new(theme::stroke::FOCUS, c),
                    );
                    ui.painter().line_segment(
                        [r.center() + vec2(-6.0, -6.0), r.center() + vec2(6.0, 6.0)],
                        Stroke::new(theme::stroke::FOCUS, c),
                    );
                    if resp
                        .on_hover_text(self.data.event_base_color(&ev).1)
                        .clicked()
                    {
                        pick = Some(None);
                    }
                }
                let (from, to) = if row == 0 {
                    (0, 6)
                } else {
                    (6, EVENT_COLORS.len())
                };
                for (i, (col, name)) in EVENT_COLORS.iter().enumerate().take(to).skip(from) {
                    let (r, resp) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::click());
                    let grow = ctx.animate_bool_with_time(
                        ids::colour_dot(i),
                        resp.hovered(),
                        motion::HOVER.secs(),
                    );
                    ui.painter()
                        .circle_filled(r.center(), 9.0 + 2.0 * grow, rgb(*col));
                    if ev.color == Some(*col) {
                        ui.painter().circle_stroke(
                            r.center(),
                            12.0,
                            Stroke::new(1.5, self.pal.text),
                        );
                    }
                    if resp.on_hover_text(*name).clicked() {
                        pick = Some(Some(*col));
                    }
                }
                if row == 1 {
                    crate::dialogs::own_dot(ui, own_key, own, 24.0, 9.0, 12.0);
                }
            });
        }
        if let Some(c) = pick {
            self.snapshot();
            if let Some(e) = self.data.event_mut(id) {
                e.color = c;
            }
            self.commit();
            ui.close();
        }
        let start = ev.color.unwrap_or_else(|| self.data.event_color(&ev));
        let picked = ui
            .horizontal(|ui| {
                ui.add_space(theme::space::ITEM);
                ui.vertical(|ui| crate::dialogs::own_picker(ui, own_key, start))
                    .inner
            })
            .inner;
        // a drag in the picker is one undo step, saved once let go
        let busy = own_key.with("busy");
        if let Some(c) = picked {
            if !ui.data(|d| d.get_temp::<bool>(busy)).unwrap_or(false) {
                self.snapshot();
                ui.data_mut(|d| d.insert_temp(busy, true));
            }
            if let Some(e) = self.data.event_mut(id) {
                e.color = Some(c);
            }
        }
        if ui.data(|d| d.get_temp::<bool>(busy)).unwrap_or(false)
            && !ui.input(|i| i.pointer.any_down())
        {
            ui.data_mut(|d| d.remove::<bool>(busy));
            self.commit();
        }
        m.line(ui);
        if m.item_keys(
            ui,
            icons::PEN,
            tr("Edit"),
            &self.menu_keys(Cmd::Edit),
            false,
        )
        .clicked()
        {
            self.edit_event_at(id, None);
            ui.close();
        }
        if let Some(tid) = ev.task_id {
            if m.item_keys(
                ui,
                icons::COPY,
                tr("Copy task session"),
                &self.menu_keys(Cmd::Copy),
                false,
            )
            .clicked()
            {
                self.selected = Some(id);
                self.run(&ctx, Cmd::Copy);
                ui.close();
            }
            m.line(ui);
            m.heading(ui, tr("Planner"));
            m.sub(ui, icons::REFRESH, tr("Replan session"), |ui| {
                let mut s = Menu::start(ui);
                if s.item_keys(
                    ui,
                    icons::CALENDAR_DAYS,
                    tr("Reschedule this session"),
                    &self.menu_keys(Cmd::Reschedule),
                    false,
                )
                .clicked()
                {
                    self.reschedule_session(&ctx, id);
                    ui.close();
                }
                if s.item_keys(
                    ui,
                    icons::CHECK,
                    tr("Complete & schedule more time"),
                    &self.menu_keys(Cmd::FollowUp),
                    false,
                )
                .clicked()
                {
                    self.follow_up(&ctx, id);
                    ui.close();
                }
                if s.row(
                    ui,
                    self.split_time(id).is_some(),
                    icons::SHUFFLE,
                    tr("Split & reschedule remaining time"),
                    &self.menu_keys(Cmd::Split),
                    false,
                )
                .clicked()
                {
                    self.split_session(&ctx, id);
                    ui.close();
                }
                s.line(ui);
                if s.item_keys(
                    ui,
                    icons::X,
                    tr("Unschedule session"),
                    &self.menu_keys(Cmd::Delete),
                    true,
                )
                .clicked()
                {
                    self.delete_event(&ctx, id);
                    ui.close();
                }
                s.end(ui);
            });
            let mut flexible = self.data.task(tid).map(|t| t.flexible).unwrap_or(false);
            // the tick sits right after the words: a right-aligned one would
            // stretch the menu to its widest
            ui.horizontal(|ui| {
                ui.add_space(theme::space::INSET);
                ui.label(
                    RichText::new(format!("{}   {}", icons::SHUFFLE, tr("Flexible task")))
                        .size(theme::size::UI),
                );
                crate::guide::info_sized(
                    ui,
                    tr("The planner may move flexible tasks to make room for more important ones."),
                    crate::guide::page::PLANNER,
                    "Flexible tasks",
                    theme::size::SMALL,
                );
                ui.add_space(theme::space::SNUG);
                if ui.checkbox(&mut flexible, "").changed() {
                    self.snapshot();
                    if let Some(t) = self.data.task_mut(tid) {
                        t.flexible = flexible;
                    }
                    self.commit();
                }
            });
            m.line(ui);
            if m.item_keys(
                ui,
                icons::X,
                tr("Unschedule session"),
                &self.menu_keys(Cmd::Delete),
                true,
            )
            .clicked()
            {
                self.delete_event(&ctx, id);
                ui.close();
            }
            if m.item(ui, icons::TRASH, tr("Unschedule and delete task"), true)
                .clicked()
            {
                self.delete_task(&ctx, tid);
                ui.close();
            }
        } else {
            if m.item_keys(
                ui,
                icons::COPY,
                tr("Copy event"),
                &self.menu_keys(Cmd::Copy),
                false,
            )
            .clicked()
            {
                self.selected = Some(id);
                self.run(&ctx, Cmd::Copy);
                ui.close();
            }
            m.line(ui);
            self.skip_item(&ctx, ui, &mut m, &ev);
            // of a repeat, the key asks which events to delete, so it is
            // not this row's
            let series = self.data.series_others(id) > 0;
            let del = if series {
                String::new()
            } else {
                self.menu_keys(Cmd::Delete)
            };
            if m.item_keys(ui, icons::TRASH, tr("Delete event"), &del, true)
                .clicked()
            {
                self.delete_event(&ctx, id);
                ui.close();
            }
            // one of a repeat's events: the rest of them may go too
            if series {
                if m.item(ui, icons::TRASH, tr("Delete this and following"), true)
                    .clicked()
                {
                    self.delete_from_series(&ctx, id, SeriesScope::Following);
                    ui.close();
                }
                if m.item(ui, icons::TRASH, tr("Delete all events"), true)
                    .clicked()
                {
                    self.delete_from_series(&ctx, id, SeriesScope::All);
                    ui.close();
                }
            }
        }
        m.end(ui);
    }

    /// Skip or Unskip in a block's menu.
    fn skip_item(&mut self, ctx: &egui::Context, ui: &mut egui::Ui, m: &mut Menu, ev: &Event) {
        let (icon, text) = if ev.skipped {
            (icons::UNDO, tr("Unskip event"))
        } else {
            (icons::BAN, tr("Skip event"))
        };
        if m.item(ui, icon, text, false).clicked() {
            self.toggle_skip(ctx, ev.id);
            ui.close();
        }
    }

    // ---------------------------------------------------------------- month
}

/// A right-click menu on `resp`. Unlike egui's own, a second right-click on
/// the same widget while its menu is open moves the menu there instead of
/// just closing it: egui closes it this frame, and we open it again next.
pub fn context_menu(resp: &egui::Response, add: impl FnOnce(&mut egui::Ui)) {
    menu_on(resp, egui::PopupCloseBehavior::CloseOnClick, add);
}

/// A block's right-click menu: as [`context_menu`], but a click inside it
/// leaves it open, for the colour picker it can unfold; each of its rows
/// closes it itself.
pub fn block_context_menu(resp: &egui::Response, add: impl FnOnce(&mut egui::Ui)) {
    menu_on(resp, egui::PopupCloseBehavior::CloseOnClickOutside, add);
}

/// A right-click menu that closes as `close` says.
pub fn menu_on(
    resp: &egui::Response,
    close: egui::PopupCloseBehavior,
    add: impl FnOnce(&mut egui::Ui),
) {
    let ctx = &resp.ctx;
    let id = egui::Popup::default_response_id(resp);
    let again = id.with("again");
    let reopen = ctx
        .data_mut(|d| d.remove_temp::<bool>(again))
        .unwrap_or(false);
    if resp.secondary_clicked() && egui::Popup::is_id_open(ctx, id) {
        ctx.data_mut(|d| d.insert_temp(again, true));
        ctx.request_repaint();
    }
    let mut popup = egui::Popup::context_menu(resp).close_behavior(close);
    if reopen {
        popup = popup.open_memory(egui::SetOpenCommand::Bool(true));
    }
    popup.show(add);
}

/// Every right-click menu is drawn the same way: this sets it up, adds its
/// rows and draws the lines between its parts.
pub struct Menu {
    /// heights of the lines between parts, drawn once the width is known:
    /// a separator would take all the room it is offered
    seps: Vec<f32>,
    /// how wide the menu's content was last frame; every row is made this
    /// wide so its hover reaches both edges without widening the menu
    width: f32,
}

fn width_id(ui: &egui::Ui) -> egui::Id {
    ui.scope_id().with("menu-width")
}

impl Menu {
    /// Sets the spacing and padding the menu's rows use.
    pub fn start(ui: &mut egui::Ui) -> Self {
        ui.spacing_mut().item_spacing = vec2(theme::space::ITEM, theme::space::ITEM);
        ui.spacing_mut().button_padding = vec2(10.0, 7.0);
        // rows are ghost buttons: no fill until hovered
        ui.visuals_mut().widgets.inactive.weak_bg_fill = egui::Color32::TRANSPARENT;
        ui.add_space(theme::space::HAIR);
        let width = ui.ctx().data(|d| d.get_temp(width_id(ui))).unwrap_or(0.0);
        Menu {
            seps: vec![],
            width,
        }
    }

    /// A row: an icon, then its words. A red one removes something.
    pub fn item(&self, ui: &mut egui::Ui, icon: &str, label: &str, red: bool) -> egui::Response {
        self.row(ui, true, icon, label, "", red)
    }

    /// A row with the keys that do the same at its far end, in grey (see
    /// `App::menu_keys`); no keys, no text.
    pub fn item_keys(
        &self,
        ui: &mut egui::Ui,
        icon: &str,
        label: &str,
        keys: &str,
        red: bool,
    ) -> egui::Response {
        self.row(ui, true, icon, label, keys, red)
    }

    /// A row that can be greyed out.
    pub fn item_if(
        &self,
        ui: &mut egui::Ui,
        enabled: bool,
        icon: &str,
        label: &str,
        red: bool,
    ) -> egui::Response {
        self.row(ui, enabled, icon, label, "", red)
    }

    /// Every row is made here: the icon and words at the left and, when
    /// given, the keys right-aligned in `muted`, at least a gap apart.
    pub fn row(
        &self,
        ui: &mut egui::Ui,
        enabled: bool,
        icon: &str,
        label: &str,
        keys: &str,
        red: bool,
    ) -> egui::Response {
        let w = words(icon, label, red, ui.visuals().dark_mode);
        let mut b = egui::Button::new(w);
        if !keys.is_empty() {
            use egui::AtomExt as _;
            let muted = ui.visuals().weak_text_color();
            b = b.right_text((
                egui::Atom::grow().atom_size(vec2(theme::space::GROUP, 0.0)),
                RichText::new(keys).size(theme::size::LABEL).color(muted),
            ));
        }
        ui.add_enabled(enabled, b.min_size(vec2(self.width, 0.0)))
    }

    /// A row that opens a smaller menu beside it.
    pub fn sub(&self, ui: &mut egui::Ui, icon: &str, label: &str, add: impl FnOnce(&mut egui::Ui)) {
        ui.menu_button(words(icon, label, false, ui.visuals().dark_mode), add);
    }

    /// A small grey heading over the next part.
    pub fn heading(&self, ui: &mut egui::Ui, text: &str) {
        ui.horizontal(|ui| {
            ui.add_space(theme::space::INSET);
            let c = ui.visuals().weak_text_color();
            ui.label(RichText::new(text).size(theme::size::BODY).color(c));
        });
    }

    /// Leaves a gap where a line goes between two parts.
    pub fn line(&mut self, ui: &mut egui::Ui) {
        let (r, _) = ui.allocate_exact_size(vec2(0.0, 7.0), Sense::hover());
        self.seps.push(r.center().y);
    }

    /// Draws the lines across the width the menu took.
    pub fn end(self, ui: &mut egui::Ui) {
        ui.add_space(theme::space::HAIR);
        let x = ui.min_rect().x_range();
        ui.ctx().data_mut(|d| d.insert_temp(width_id(ui), x.span()));
        let stroke = ui.visuals().widgets.noninteractive.bg_stroke;
        for y in self.seps {
            ui.painter().hline(x, y, stroke);
        }
    }
}

fn words(icon: &str, label: &str, red: bool, dark: bool) -> RichText {
    let t = RichText::new(format!("{icon}   {label}")).size(theme::size::UI);
    if red {
        t.color(theme::danger(dark))
    } else {
        t
    }
}
