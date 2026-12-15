//! Task lists in the side panel: making one, its menu and its editor.

use super::*;

impl App {
    /// Adds a list; the caller takes the undo step and saves.
    pub fn new_list(&mut self, name: &str) -> u64 {
        let Ok(Outcome::ListAdded { id }) = self.data.run(
            Command::AddList {
                name: name.to_string(),
            },
            Self::now(),
        ) else {
            unreachable!("adding a list is never refused")
        };
        id
    }

    /// What a list's menu offers: plan its tasks, change how it looks, or
    /// remove it.
    pub(super) fn list_menu(&mut self, ui: &mut egui::Ui, lid: u64, at: egui::Pos2) {
        let mut m = Menu::start(ui);
        let open = self.data.tasks.iter().any(|t| t.list == lid && !t.done);
        let b = m.item_if(ui, open, icons::SHUFFLE, tr("Plan this list"), false);
        if b.on_hover_text(tr("Plan the open tasks of this list only"))
            .on_disabled_hover_text(tr("No open tasks in this list"))
            .clicked()
        {
            let ctx = ui.ctx().clone();
            self.plan(&ctx, Some(lid));
            ui.close();
        }
        m.line(ui);
        if m.item(ui, icons::PEN, tr("Edit"), false).clicked() {
            self.list_edit = Some(crate::ListEdit {
                id: lid,
                at,
                fresh: true,
                snapped: false,
            });
            ui.close();
        }
        if lid != 0 {
            let synced = self
                .data
                .lists
                .iter()
                .any(|l| l.id == lid && l.account.is_some());
            m.line(ui);
            let b = m.item_if(ui, !synced, icons::TRASH, tr("Remove"), true);
            let b = b.on_hover_text(self.data.removed_tasks_go(lid)).on_disabled_hover_text(tr("This list comes from an account. It goes when it is switched off under Settings, Calendars."));
            if b.clicked() {
                let _ = self.act(Command::RemoveList { id: lid });
                ui.close();
            }
        }
        m.end(ui);
    }

    /// The little window where a list's name, colour and icon are changed.
    pub(super) fn ui_list_edit(&mut self, ctx: &egui::Context) {
        let Some(mut ed) = self.list_edit.take() else {
            return;
        };
        if ed.id != 0 && !self.data.lists.iter().any(|l| l.id == ed.id) {
            return;
        }
        let out = egui::Area::new(ids::list_edit())
            .order(egui::Order::Foreground)
            .pivot(Align2::RIGHT_TOP)
            .fixed_pos(ed.at)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style())
                    .show(ui, |ui| {
                        ui.set_width(236.0);
                        self.list_fields(ui, ed.id, true, ed.fresh, &mut ed.snapped)
                    })
                    .inner
            });
        if out.inner {
            self.commit();
        }
        let done =
            ctx.input(|i| i.key_pressed(egui::Key::Escape) || i.key_pressed(egui::Key::Enter));
        if !done && (ed.fresh || !out.response.clicked_elsewhere()) {
            ed.fresh = false;
            self.list_edit = Some(ed);
        }
    }

    /// The fields that change how a list looks. True when one changed;
    /// the first change is kept for undo unless `snapped` says it was.
    pub fn list_fields(
        &mut self,
        ui: &mut egui::Ui,
        lid: u64,
        with_name: bool,
        focus: bool,
        snapped: &mut bool,
    ) -> bool {
        let before = self.data.list_look(lid);
        let mut look = before.clone();
        let hint = if lid == 0 {
            tr("Inbox")
        } else {
            tr("List name")
        };
        self.look_fields(
            ui,
            &mut look,
            self.data.list_icon(lid),
            with_name.then_some(hint),
            focus,
        );
        if look == before {
            return false;
        }
        if !*snapped {
            self.snapshot();
            *snapped = true;
        }
        self.data.set_list_look(lid, look);
        true
    }

    /// Start making a new list in a little window hung from `at`.
    pub(super) fn start_new_list(&mut self, at: egui::Pos2, pivot: Align2) {
        let color = EVENT_COLORS[self.data.lists.len() % EVENT_COLORS.len()].0;
        self.new_list_draft = Some(crate::NewList {
            look: (String::new(), color, String::new()),
            at,
            pivot,
            fresh: true,
        });
    }

    /// The little window where a new list gets its name, colour and icon.
    /// Enter or Add makes it; Escape or a click elsewhere drops it.
    pub(super) fn ui_new_list(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.new_list_draft.take() else {
            return;
        };
        let muted = self.pal.muted;
        let out = egui::Area::new(ids::new_list())
            .order(egui::Order::Foreground)
            .pivot(d.pivot)
            .fixed_pos(d.at)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style())
                    .show(ui, |ui| {
                        ui.set_width(236.0);
                        self.look_fields(ui, &mut d.look, "", Some(tr("List name")), d.fresh);
                        ui.add_space(theme::space::ITEM);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(tr("Enter to add"))
                                    .size(theme::size::SMALL)
                                    .color(muted),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let named = !d.look.0.trim().is_empty();
                                ui.add_enabled(
                                    named,
                                    crate::controls::button(
                                        ui,
                                        crate::controls::Btn::Primary,
                                        tr("Add list"),
                                    ),
                                )
                                .clicked()
                            })
                            .inner
                        })
                        .inner
                    })
                    .inner
            });
        let named = !d.look.0.trim().is_empty();
        let (enter, escape) = ctx.input(|i| {
            (
                i.key_pressed(egui::Key::Enter),
                i.key_pressed(egui::Key::Escape),
            )
        });
        if named && (out.inner || enter) {
            self.snapshot();
            let id = self.new_list(d.look.0.trim());
            let look = (d.look.0.trim().to_string(), d.look.1, d.look.2);
            self.data.set_list_look(id, look);
            self.commit();
            return;
        }
        if !escape && (d.fresh || !out.response.clicked_elsewhere()) {
            d.fresh = false;
            self.new_list_draft = Some(d);
        }
    }

    /// A list's name (when `name_hint` is given), colour and icon, changed
    /// in place. The icons start with `default`, the list's own: its
    /// service's logo, or the ring.
    fn look_fields(
        &self,
        ui: &mut egui::Ui,
        look: &mut (String, [u8; 3], String),
        default: &str,
        name_hint: Option<&str>,
        focus: bool,
    ) {
        let (side, text, muted) = (self.pal.side, self.pal.text, self.pal.muted);
        if let Some(hint) = name_hint {
            let r = ui.add(
                egui::TextEdit::singleline(&mut look.0)
                    .hint_text(hint)
                    .desired_width(f32::INFINITY),
            );
            if focus {
                r.request_focus();
            }
            ui.add_space(theme::space::SNUG);
        }
        // the palette, then one's own colour, which unfolds a picker
        let own_key = ui.scope_id().with("own-colour");
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(2.0, 2.0);
            for (col, cname) in EVENT_COLORS.iter() {
                let (cr, cresp) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::click());
                ui.painter().circle_filled(cr.center(), 7.5, rgb(*col));
                if look.1 == *col {
                    ui.painter()
                        .circle_stroke(cr.center(), 10.0, Stroke::new(1.5, text));
                }
                if cresp.on_hover_text(*cname).clicked() {
                    look.1 = *col;
                    crate::dialogs::close_own(ui.ctx(), own_key);
                }
            }
            let own = Some(look.1).filter(|c| crate::dialogs::off_palette(*c));
            crate::dialogs::own_dot(ui, own_key, own, 22.0, 7.5, 10.0);
        });
        if let Some(c) = crate::dialogs::own_picker(ui, own_key, look.1) {
            look.1 = c;
        }
        ui.add_space(theme::space::SNUG);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(2.0, 2.0);
            for glyph in std::iter::once(default).chain(icons::LIST_ICONS) {
                let (gr, gresp) = ui.allocate_exact_size(vec2(27.0, 27.0), Sense::click());
                let on = look.2 == glyph;
                if on || gresp.hovered() {
                    fill_squircle(
                        ui.painter(),
                        gr,
                        theme::radius::BLOCK,
                        mix(side, text, if on { 0.16 } else { 0.08 }),
                    );
                }
                let c = if on { rgb(look.1) } else { muted };
                if glyph.is_empty() {
                    ui.painter().circle_stroke(
                        gr.center(),
                        5.5,
                        Stroke::new(theme::stroke::FOCUS, c),
                    );
                } else {
                    ui.painter().text(
                        gr.center(),
                        Align2::CENTER_CENTER,
                        glyph,
                        FontId::proportional(theme::size::UI),
                        c,
                    );
                }
                if gresp.clicked() {
                    look.2 = glyph.to_string();
                }
            }
        });
    }
}
