//! The rail the side panel folds into, its tools, and the list that flies
//! out of it.

use super::*;

impl App {
    /// The task panel folded to a strip: a button for each list with the
    /// panel's tools stacked under them. Hovering a list's button shows
    /// the list beside the strip.
    pub(super) fn ui_rail(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        right: bool,
        c: (Color32, Color32, Color32),
    ) {
        let side = self.pal.side;
        let today = Local::now().date_naive();
        let panel = if right {
            egui::Panel::right(ids::rail())
        } else {
            egui::Panel::left(ids::rail())
        };
        let mut hot: Option<(Shelf, Rect, bool)> = None;
        let groups = self.due_groups(today, None);
        let shelves = self.shelves(today);
        let out = panel
            .resizable(false)
            .exact_size(RAIL_W)
            .show_separator_line(false)
            .frame(egui::Frame::new().fill(side).inner_margin(Margin {
                left: 0,
                right: 0,
                top: 10,
                bottom: 0,
            }))
            .show(ui, |ui| {
                let space = panel_space(ui, "rail");
                self.rail_tools_panel(ui, ctx, c, Some(side));
                egui::CentralPanel::default()
                    .frame(egui::Frame::new().fill(side))
                    .show(ui, |ui| {
                        hot = self.rail_icons(ui, ctx, c, &shelves);
                    });
                context_menu(&space, |ui| self.panel_menu(ui, true));
            });
        self.measure(out.response.rect, right, true);
        self.ui_flyer(ctx, out.response.rect, right, hot, &groups);
        // over none of its rows, a task carried lands nowhere here
        if self.drag_task.is_some() && self.drag_next.is_none() {
            self.drag_next = Some(None);
        }
    }

    /// The rail's tools along its bottom, on `fill` when given.
    pub(super) fn rail_tools_panel(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        c: (Color32, Color32, Color32),
        fill: Option<Color32>,
    ) {
        let frame = egui::Frame::new()
            .fill(fill.unwrap_or(Color32::TRANSPARENT))
            .inner_margin(Margin {
                left: 0,
                right: 0,
                top: 4,
                bottom: 8,
            });
        egui::Panel::bottom(ids::rail_bottom())
            .show_separator_line(false)
            .frame(frame)
            .show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    self.rail_tools(ui, ctx, c);
                });
            });
    }

    /// The menu button and a button for each of `shelves`, the pinned
    /// groups set apart from the lists. Returns the one under the pointer.
    pub(super) fn rail_icons(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        c: (Color32, Color32, Color32),
        shelves: &[(Shelf, String, Color32, String)],
    ) -> Option<(Shelf, Rect, bool)> {
        let border = self.pal.border;
        let mut hot = None;
        ui.vertical_centered(|ui| {
            let menu = icon_btn(
                ui,
                icons::MENU,
                17.0,
                &self.tip(tr("Show the task panel"), Cmd::ToggleTasks),
                c,
            );
            if menu.clicked() {
                self.run(ctx, Cmd::ToggleTasks);
            }
            ui.add_space(theme::space::SNUG);
            let (r, _) = ui.allocate_exact_size(vec2(20.0, 1.0), Sense::hover());
            ui.painter().rect_filled(r, 0.0, border);
            ui.add_space(theme::space::SNUG);
            egui::ScrollArea::vertical()
                .id_salt("rail")
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .show(ui, |ui| {
                    let space = scroll_space(ui, "railicons");
                    ui.vertical_centered(|ui| {
                        ui.spacing_mut().item_spacing.y = 4.0;
                        let mut pinned = false;
                        for (shelf, glyph, color, label) in shelves {
                            let due = matches!(shelf, Shelf::Due(_));
                            if pinned && !due {
                                ui.add_space(theme::space::HAIR);
                                let (r, _) =
                                    ui.allocate_exact_size(vec2(20.0, 1.0), Sense::hover());
                                ui.painter().rect_filled(r, 0.0, border);
                                ui.add_space(theme::space::HAIR);
                            }
                            pinned = due;
                            if let Some((r, clicked)) =
                                self.rail_icon(ui, ctx, *shelf, glyph, *color, label)
                            {
                                if clicked || hot.is_none() {
                                    hot = Some((*shelf, r, clicked));
                                }
                            }
                        }
                        // a new list is made in a little window beside the rail
                        let b = icon_btn(ui, icons::PLUS, 17.0, tr("New task list"), c);
                        if b.clicked() || std::mem::take(&mut self.click_new_list) {
                            let right = self.data.prefs.sidebar_side == PanelSide::Right;
                            let (x, pivot) = if right {
                                (b.rect.left() - 16.0, Align2::RIGHT_TOP)
                            } else {
                                (b.rect.right() + 16.0, Align2::LEFT_TOP)
                            };
                            self.start_new_list(pos2(x, b.rect.top() - 6.0), pivot);
                        }
                    });
                    context_menu(&space, |ui| self.panel_menu(ui, true));
                    crate::controls::follow_focus(ui);
                });
        });
        hot
    }

    /// The panel's tools, one above the other, settings at the bottom.
    fn rail_tools(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        c: (Color32, Color32, Color32),
    ) {
        self.undo_tool(ui, ctx, c, false);
        for (g, size) in TOOLS.into_iter().rev() {
            self.tool(ui, ctx, g, size, c);
        }
    }

    /// One of the panel's tools. Its place is noted for the morph, which
    /// draws it gliding instead while the panel moves.
    pub(super) fn tool(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        glyph: &'static str,
        size: f32,
        c: (Color32, Color32, Color32),
    ) {
        let r = if self.morph.moving {
            ui.allocate_exact_size(vec2(size + 12.0, size + 12.0), Sense::hover())
                .0
        } else {
            let tip = match glyph {
                icons::SETTINGS => self.tip(tr("Settings"), Cmd::Prefs),
                icons::HELP => tr("Help: the guide and keyboard shortcuts").to_string(),
                icons::TERMINAL => self.tip(tr("Command bar"), Cmd::CommandBar),
                icons::SEARCH => self.tip(tr("Search"), Cmd::Search),
                _ => tr("Plan my tasks: fit open tasks into free working time").to_string(),
            };
            let b = icon_btn(ui, glyph, size, &tip, c);
            if glyph == icons::HELP {
                egui::Popup::menu(&b).show(|ui| self.help_menu(ui));
            } else if b.clicked() {
                match glyph {
                    icons::SETTINGS => self.open_settings(crate::settings::Page::General),
                    icons::TERMINAL => self.run(ctx, Cmd::CommandBar),
                    icons::SEARCH => self.run(ctx, Cmd::Search),
                    _ => self.run(ctx, Cmd::Plan),
                }
            }
            b.rect
        };
        self.morph.seen.push((Shelf::Tool(glyph), r.center()));
    }

    /// The help button's menu: the guide on the web, and the keyboard
    /// shortcuts in the settings.
    pub fn help_menu(&mut self, ui: &mut egui::Ui) {
        let m = Menu::start(ui);
        if m.item(ui, icons::BOOK_OPEN, tr("Guide"), false)
            .on_hover_text(tr("How everything in Katlendar works, on katlendar.date"))
            .clicked()
        {
            crate::platform::open_url(crate::guide::HOME);
            ui.close();
        }
        if m.item_keys(
            ui,
            icons::KEYBOARD,
            tr("Keyboard shortcuts…"),
            &self.menu_keys(Cmd::Shortcuts),
            false,
        )
        .clicked()
        {
            self.open_settings(crate::settings::Page::Shortcuts);
            ui.close();
        }
        if m.item(ui, icons::INFO, tr("Send feedback…"), false)
            .on_hover_text(tr("Report a problem or suggest an improvement"))
            .clicked()
        {
            self.open_feedback();
            ui.close();
        }
        m.end(ui);
    }

    /// The undo button, there while something can be taken back. It grows
    /// into its place, along the row or up the column, as it fades in.
    pub(super) fn undo_tool(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        c: (Color32, Color32, Color32),
        row: bool,
    ) {
        let a = motion::ease_in_out(ctx.animate_bool_with_time(
            ids::undo_button(),
            !self.undo.is_empty(),
            motion::NORMAL.secs(),
        ));
        if a <= 0.0 {
            return;
        }
        let full = vec2(28.0, 28.0);
        let (slot, _) = ui.allocate_exact_size(
            if row {
                vec2(full.x * a, full.y)
            } else {
                vec2(full.x, full.y * a)
            },
            Sense::hover(),
        );
        self.morph
            .seen
            .push((Shelf::Tool(icons::UNDO), slot.center()));
        if self.morph.moving {
            return;
        }
        let mut b = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(Rect::from_center_size(slot.center(), full))
                .id_salt("undo_tool"),
        );
        b.set_clip_rect(slot.intersect(ui.clip_rect()));
        b.set_opacity(a);
        if icon_btn(
            &mut b,
            icons::UNDO,
            16.0,
            &self.tip(tr("Undo"), Cmd::Undo),
            c,
        )
        .clicked()
        {
            self.do_undo(ctx);
        }
    }

    /// One button on the rail, for a list or a pinned group. A task
    /// dropped on a list's button moves to the list. Returns where it is
    /// while the pointer is over it.
    fn rail_icon(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        shelf: Shelf,
        glyph: &str,
        color: Color32,
        label: &str,
    ) -> Option<(Rect, bool)> {
        let (side, text) = (self.pal.side, self.pal.text);
        let (_, r) = ui.allocate_space(vec2(RAIL_ICON, RAIL_ICON));
        let resp = ui.interact(r, ids::rail_icon(shelf), Sense::click());
        self.morph.seen.push((shelf, r.center()));
        // the pointer, not egui's hover, which a drag elsewhere turns off
        let over = ui.rect_contains_pointer(r);
        let open = self.flyer.as_ref().is_some_and(|f| f.shelf == shelf);
        let glow =
            ctx.animate_bool_with_time(ids::rail_icon(shelf), over || open, motion::HOVER.secs());
        let p = ui.painter();
        let soft = mix(color, text, 0.25);
        fill_squircle(
            p,
            r,
            theme::radius::BLOCK,
            mix(side, soft, 0.04 + 0.12 * glow),
        );
        if glyph.is_empty() {
            p.circle_stroke(r.center(), 5.5, Stroke::new(theme::stroke::FOCUS, color));
        } else {
            p.text(
                r.center(),
                Align2::CENTER_CENTER,
                glyph,
                FontId::proportional(theme::size::UI),
                color,
            );
        }
        focus_button(ui, &resp, label);
        let activated = resp.clicked();
        // Escape must close the flyout even if the pointer is still on its icon.
        let dismissed = ctx.data_mut(|d| {
            let key = resp.id.with("dismissed");
            if activated || !over {
                d.remove::<bool>(key);
            }
            d.get_temp::<bool>(key).unwrap_or(false)
        });
        let hot = (over && !dismissed || activated).then_some((r, activated));
        let Shelf::List(lid) = shelf else {
            return hot;
        };
        let drop = self.drag_task.filter(|t| {
            self.data
                .task(*t)
                .is_some_and(|t| t.list != lid && !t.done && !self.data.is_mirrored(t))
        });
        let drop = drop
            .filter(|_| lid == 0 || self.data.lists.iter().any(|x| x.id == lid && !x.read_only));
        if let Some(tid) = drop.filter(|_| over) {
            crate::stroke_squircle(p, r, theme::radius::BLOCK, Stroke::new(1.5, color));
            if ctx.input(|i| i.pointer.any_released()) {
                let name = self.data.list_title(lid);
                self.move_to_list(tid, lid);
                self.drag_task = None;
                self.say(ctx, trf("Moved to {}", &[&name]), true);
            }
        }
        hot
    }

    /// The hovered list, hanging beside the rail. It goes once the pointer
    /// has been away from it and its button for a moment, or at once while
    /// a task is carried out of it, so the calendar under it is free.
    fn ui_flyer(
        &mut self,
        ctx: &egui::Context,
        rail: Rect,
        right: bool,
        hot: Option<(Shelf, Rect, bool)>,
        groups: &[DueGroup],
    ) {
        if let Some((shelf, r, clicked)) = hot {
            match &mut self.flyer {
                Some(f) if f.shelf == shelf => {
                    f.top = r.top();
                    f.pinned |= clicked;
                }
                Some(f) if f.pinned && !clicked && self.drag_task.is_none() => {}
                _ => {
                    self.flyer = Some(crate::Flyer {
                        pinned: clicked,
                        shelf,
                        top: r.top(),
                        away: None,
                        rect: Rect::NOTHING,
                    })
                }
            }
        }
        let Some(f) = &self.flyer else { return };
        let (shelf, top) = (f.shelf, f.top);
        let gone = match shelf {
            Shelf::List(lid) => lid != 0 && !self.data.lists.iter().any(|l| l.id == lid),
            Shelf::Due(key) => !groups.iter().any(|g| g.0 == key),
            Shelf::Done => self.done_ids().is_empty(),
            Shelf::Tool(_) => true,
        };
        if gone {
            self.flyer = None;
            return;
        }
        let (side, muted) = (self.pal.side, self.pal.muted);
        let screen = ctx.content_rect();
        let x = if right {
            rail.left() - 4.0
        } else {
            rail.right() + 4.0
        };
        let y = (top - 10.0).max(screen.top() + 8.0);
        let max_h = (screen.bottom() - y - 12.0).max(160.0);
        let out = egui::Area::new(ids::flyer())
            .order(egui::Order::Foreground)
            .pivot(if right {
                Align2::RIGHT_TOP
            } else {
                Align2::LEFT_TOP
            })
            .fixed_pos(pos2(x, y))
            .constrain(true)
            .show(ctx, |ui| {
                let margin = Margin {
                    left: 14,
                    right: 12,
                    top: 6,
                    bottom: 4,
                };
                egui::Frame::popup(ui.style())
                    .fill(side)
                    .inner_margin(margin)
                    .show(ui, |ui| {
                        ui.set_width(FLYER_W);
                        ui.spacing_mut().scroll = egui::style::ScrollStyle {
                            bar_inner_margin: 9.0,
                            ..egui::style::ScrollStyle::solid()
                        };
                        egui::ScrollArea::vertical()
                            .id_salt("flyer")
                            .max_height(max_h)
                            .min_scrolled_height(max_h)
                            .show(ui, |ui| {
                                ui.add_space(theme::space::SNUG);
                                match shelf {
                                    Shelf::List(lid) => self.flyer_list(ui, ctx, lid),
                                    Shelf::Due(key) => {
                                        if let Some((key, name, icon, color, items)) =
                                            groups.iter().find(|g| g.0 == key)
                                        {
                                            self.section(
                                                ui,
                                                ctx,
                                                &format!("fly{key}"),
                                                name,
                                                Some((icon, *color)),
                                                *color,
                                                items,
                                                None,
                                            );
                                            self.collapsed.remove(&format!("fly{key}"));
                                        }
                                    }
                                    Shelf::Done => {
                                        let items = self.done_ids();
                                        self.section(
                                            ui,
                                            ctx,
                                            "flydone",
                                            tr("Completed"),
                                            Some((icons::CHECK, muted)),
                                            muted,
                                            &items,
                                            None,
                                        );
                                        self.collapsed.remove("flydone");
                                    }
                                    Shelf::Tool(_) => {}
                                }
                                crate::controls::follow_focus(ui);
                            });
                    });
            });
        let rect = out.response.rect;
        let now = ctx.input(|i| i.time);
        let inside = hot.is_some()
            || ctx
                .input(|i| i.pointer.latest_pos())
                .is_some_and(|p| rect.expand(6.0).contains(p));
        // its menus and the list editor hang outside it
        let held = egui::Popup::is_any_open(ctx)
            || self.list_edit.is_some()
            || self.new_list_draft.is_some();
        let carried = self.drag_task.is_some();
        let shown = self.shot.is_some() && crate::testaid::get().flyer.is_some();
        let Some(f) = &mut self.flyer else { return };
        f.rect = rect;
        let focused = ctx
            .memory(|m| m.focused())
            .and_then(|id| ctx.read_response(id))
            .is_some_and(|r| r.layer_id == out.response.layer_id);
        if f.pinned && !inside && !held && ctx.input(|i| i.pointer.any_pressed()) {
            self.flyer = None;
        } else if inside || held || shown || (!carried && (focused || f.pinned)) {
            f.away = None;
        } else if carried {
            self.flyer = None;
        } else {
            let since = *f.away.get_or_insert(now);
            if now - since > FLYER_LINGER_S {
                self.flyer = None;
            } else {
                ctx.request_repaint();
            }
        }
    }

    /// A list as the flyer shows it: the same heading and rows as the
    /// panel, always open.
    fn flyer_list(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, lid: u64) {
        let (_, color, glyph) = self.data.list_look(lid);
        let name = self.data.list_title(lid);
        let color = rgb(color);
        let show_scheduled = self.data.prefs.show_scheduled_tasks;
        let mut tasks = self.open_tasks(None);
        tasks.retain(|t| t.list == lid && (show_scheduled || !self.data.task_is_scheduled(t.id)));
        let items: Vec<u64> = tasks.iter().map(|t| t.id).collect();
        let key = format!("fly{lid}");
        let icon = Some((glyph.as_str(), color)).filter(|g| !g.0.is_empty());
        self.section(ui, ctx, &key, &name, icon, color, &items, Some(lid));
        // its heading folds the panel's lists, not this one
        self.collapsed.remove(&key);
    }

    /// Whether `pos` is on the flyer, where the calendar under it takes no drop.
    pub fn over_flyer(&self, pos: egui::Pos2) -> bool {
        self.flyer.as_ref().is_some_and(|f| f.rect.contains(pos))
    }
}
