//! Right-click menus: the menu of a block, and the look every menu shares.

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
                tr("Side notes…"),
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
        // the same colour dots as in the editor; one's own unfolds a picker
        // under them
        let (base, tip) = self.data.event_base_color(&ev);
        let mut color = ev.color;
        let clicked = ui
            .horizontal(|ui| {
                ui.add_space(theme::space::ITEM);
                // seven to a row, so the menu is no wider than its lines
                let w = 7.0 * 24.0;
                ui.allocate_ui(vec2(w, 0.0), |ui| {
                    ui.set_max_width(w);
                    crate::dialogs::swatches(ui, base, &tip, &mut color)
                })
                .inner
            })
            .inner;
        if clicked {
            self.snapshot();
            if let Some(e) = self.data.event_mut(id) {
                e.color = color;
            }
            self.commit();
            ui.close();
        }
        // a drag in the picker is one undo step, saved once let go
        let busy = ui.scope_id().with(("own-colour-busy", id));
        if let Some(c) = color.filter(|c| !clicked && Some(*c) != ev.color) {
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
            tr("Edit…"),
            &self.menu_keys(Cmd::Edit),
            false,
        )
        .clicked()
        {
            self.edit_event_at(id, None);
            ui.close();
        }
        if let Some(tid) = ev.task_id {
            self.note_item(ui, &mut m, tid);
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
            self.focus_sub(ui, &m, tid);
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
                    icons::CALENDAR_X,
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
                if crate::controls::checkbox(ui, &mut flexible, "").changed() {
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
                icons::CALENDAR_X,
                tr("Unschedule session"),
                &self.menu_keys(Cmd::Delete),
                true,
            )
            .clicked()
            {
                self.delete_event(&ctx, id);
                ui.close();
            }
            if m.item(ui, icons::TRASH, tr("Delete task"), true).clicked() {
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

    /// The row that opens a task's note in Obsidian, for a task that has one.
    pub(crate) fn note_item(&mut self, ui: &mut egui::Ui, m: &mut Menu, task: u64) {
        let has = (self.data.task(task))
            .is_some_and(|t| crate::sync::vault::note_link(&self.data, t).is_some());
        if has
            && m.item(ui, icons::OBSIDIAN, tr("Open in Obsidian"), false)
                .clicked()
        {
            self.open_note(task);
            ui.close();
        }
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

/// Every menu is drawn the same way: this sets it up, adds its
/// rows and draws the lines between its parts.
pub struct Menu {
    /// heights of the lines between parts, drawn once the width is known:
    /// a separator would take all the room it is offered
    seps: Vec<f32>,
    /// how wide the menu's content was last frame; every row is made this
    /// wide so its hover reaches both edges without widening the menu
    width: f32,
    /// rows are cut to `width` and end in "…"
    cut: bool,
}

fn width_id(ui: &egui::Ui) -> egui::Id {
    ui.scope_id().with("menu-width")
}

/// The tick box at the end of a row.
const BOX: f32 = 16.0;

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
            cut: false,
        }
    }

    /// For rows in a box `width` wide inside a menu: a longer name is cut.
    pub fn cut_to(width: f32) -> Self {
        Menu {
            seps: vec![],
            width,
            cut: true,
        }
    }

    /// How wide the menu was last frame.
    pub fn width(&self) -> f32 {
        self.width
    }

    fn fit<'a>(&self, b: egui::Button<'a>) -> egui::Button<'a> {
        let b = b.min_size(vec2(self.width, 0.0));
        if self.cut {
            b.truncate()
        } else {
            b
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
        let mut b = egui::Button::new(words(icon, label, red, ui.visuals().dark_mode));
        if !keys.is_empty() {
            b = b.right_text(at_end(keys_text(keys, ui.visuals().weak_text_color())));
        }
        ui.add_enabled(enabled, b.min_size(vec2(self.width, 0.0)))
    }

    /// A choice, filled with the accent across the whole row while it is
    /// `on`, with all that is on it in the colour that reads there. At rest
    /// its icon has the colour given with it, if any.
    pub fn pick(
        &self,
        ui: &mut egui::Ui,
        on: bool,
        (icon, color): (&str, Option<egui::Color32>),
        label: &str,
        keys: &str,
    ) -> egui::Response {
        let picked = theme::on(crate::controls::accent(ui.ctx()));
        let (color, ink, keys_ink) = if on {
            (picked, picked, picked)
        } else {
            let text = ui.visuals().text_color();
            (color.unwrap_or(text), text, ui.visuals().weak_text_color())
        };
        let mut b = egui::Button::selectable(on, two_tone(ui, icon, color, label, ink));
        if !keys.is_empty() {
            b = b.right_text(at_end(keys_text(keys, keys_ink)));
        }
        ui.add(self.fit(b))
    }

    /// A row that switches `on`, with a tick box at its far end. Its icon
    /// has the colour given with it, if any. Changed when clicked.
    pub fn toggle(
        &self,
        ui: &mut egui::Ui,
        on: &mut bool,
        (icon, color): (&str, Option<egui::Color32>),
        label: &str,
    ) -> egui::Response {
        let text = ui.visuals().text_color();
        let words = two_tone(ui, icon, color.unwrap_or(text), label, text);
        let id = egui::IdSalt::new("menu-tick");
        let b = egui::Button::new(words)
            .right_text(at_end(egui::Atom::custom(id, egui::Vec2::splat(BOX))));
        let row = self.fit(b).atom_ui(ui);
        let tick = row.rect(id);
        let mut resp = row.response;
        if resp.clicked() {
            *on = !*on;
            resp.mark_changed();
        }
        resp.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::Role::CheckBox,
                ui.is_enabled(),
                *on,
                format!("{icon}   {label}"),
            )
        });
        if let Some(r) = tick {
            let v = ui.visuals();
            crate::controls::paint_tick_box(
                ui.painter(),
                Rect::from_center_size(r.center(), egui::Vec2::splat(BOX)),
                *on,
                crate::controls::TickLook {
                    fill: crate::controls::accent(ui.ctx()),
                    edge: crate::controls::edge(v.dark_mode).color,
                    side: v.window_fill,
                    hot: 0.0,
                },
            );
        }
        resp
    }

    /// How wide a [`Menu::toggle`] is with its label whole.
    pub fn toggle_width(ui: &egui::Ui, icon: &str, label: &str) -> f32 {
        let c = ui.visuals().text_color();
        let words = two_tone(ui, icon, c, label, c);
        let words = ui.painter().layout_job(words).size().x;
        let s = ui.spacing();
        let gaps = theme::space::GROUP + 2.0 * s.icon_spacing;
        (words + gaps + BOX + 2.0 * s.button_padding.x).ceil() + 1.0
    }

    /// A [`Menu::sub`] that a click inside leaves open, for one with a
    /// search; each of its rows closes it itself.
    pub fn sub_open(
        &self,
        ui: &mut egui::Ui,
        icon: &str,
        label: &str,
        add: impl FnOnce(&mut egui::Ui),
    ) {
        let close = egui::PopupCloseBehavior::CloseOnClickOutside;
        let config = egui::containers::menu::MenuConfig::new().close_behavior(close);
        let words = words(icon, label, false, ui.visuals().dark_mode);
        egui::containers::menu::SubMenuButton::new(words)
            .config(config)
            .ui(ui, add);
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
            ui.label(RichText::new(text).size(theme::size::LABEL).color(c));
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
        crate::choices::menu_ends(ui);
        let x = ui.min_rect().x_range();
        ui.ctx().data_mut(|d| d.insert_temp(width_id(ui), x.span()));
        let stroke = ui.visuals().widgets.noninteractive.bg_stroke;
        for y in self.seps {
            ui.painter().hline(x, y, stroke);
        }
    }
}

/// What stands at the far end of a row, at least a gap from its words.
fn at_end<'a>(what: impl Into<egui::Atom<'a>>) -> (egui::Atom<'a>, egui::Atom<'a>) {
    use egui::AtomExt as _;
    (
        egui::Atom::grow().atom_size(vec2(theme::space::GROUP, 0.0)),
        what.into(),
    )
}

fn keys_text(keys: &str, color: egui::Color32) -> RichText {
    RichText::new(keys).size(theme::size::LABEL).color(color)
}

/// A row's icon and words in two colours, set as [`words`] sets them.
fn two_tone(
    ui: &egui::Ui,
    icon: &str,
    color: egui::Color32,
    label: &str,
    ink: egui::Color32,
) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    for (part, c) in [(icon.to_string(), color), (format!("   {label}"), ink)] {
        RichText::new(part)
            .size(theme::size::UI)
            .color(c)
            .append_to(
                &mut job,
                ui.style(),
                egui::TextStyle::Button.into(),
                Align::Center,
            );
    }
    job
}

fn words(icon: &str, label: &str, red: bool, dark: bool) -> RichText {
    let t = RichText::new(format!("{icon}   {label}")).size(theme::size::UI);
    if red {
        t.color(theme::danger(dark))
    } else {
        t
    }
}
