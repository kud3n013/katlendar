//! Settings › Active calendars and Settings › Task lists: sibling pages,
//! both topped by `collection_top`, kept side by side so they stay alike.

use super::*;

impl App {
    /// The top of a page that manages a collection (calendars, task lists):
    /// its title, what the page is for, the default picker, then the row that
    /// adds one. Every such page goes through here so they stay alike: put a
    /// new collection page's top through it too, not by hand.
    fn collection_top(
        &mut self,
        ui: &mut egui::Ui,
        title: &str,
        desc: &str,
        default: impl FnOnce(&mut Self, &mut egui::Ui),
        add: impl FnOnce(&mut Self, &mut egui::Ui),
    ) {
        page_top(ui, title, desc);
        default(self, ui);
        ui.add_space(theme::space::ITEM);
        add(self, ui);
        ui.add_space(theme::space::INSET);
    }

    /// Manage calendars: show or hide, rename, recolour, add and remove.
    pub(super) fn page_active(&mut self, ui: &mut egui::Ui) {
        if finding(ui) {
            let names: Vec<&str> = self
                .data
                .calendars
                .iter()
                .map(|c| c.name.as_str())
                .collect();
            let words = [
                &[
                    "show",
                    "hide",
                    "colour",
                    "color",
                    "rename",
                    "add",
                    "remove",
                    "delete",
                    "new calendar",
                    "default",
                ][..],
                &names,
            ]
            .concat();
            page_result(
                ui,
                Page::ActiveCalendars,
                tr("Manage calendars"),
                tr("Show or hide calendars, rename, recolour, add or remove them"),
                &words,
            );
            return;
        }
        let ctx = ui.ctx().clone();
        let (muted, side, text) = (self.pal.muted, self.pal.side, self.pal.text);
        self.collection_top(
            ui,
            tr("Active calendars"),
            tr("Show or hide calendars, rename them, change their colour, add new ones or remove them"),
            |app, ui| {
                // where a drawn block and a new event start
                let mut default = app.data.default_calendar();
                let was = default;
                let cals: Vec<(u64, String)> = app.data.calendars.iter().filter(|c| c.writable()).map(|c| (c.id, c.name.clone())).collect();
                row(ui, tr("Default calendar"), tr("A block drawn on the calendar and a new event start in this calendar"), |ui| combo(ui, "defcal", &mut default, &cals));
                if default != was {
                    // a default is no undo step
                    let _ = app.data.run(Command::SetDefaultCalendar { id: default }, App::now());
                    app.commit();
                }
            },
            |app, ui| {
                // add a calendar of one's own
                let mut subscribe = false;
                let added = add_row(ui, &mut app.new_cal_name, tr("New calendar name"), tr("+ Add calendar"), |ui| {
                    subscribe = ui.add(controls::button(ui, Btn::Secondary, tr("Subscribe by link…"))).clicked();
                });
                if let Some(name) = added {
                    let _ = app.act(Command::AddCalendar { name });
                }
                if subscribe {
                    app.settings_page = Page::Calendars;
                }
            },
        );
        let own_count = self.data.calendars.iter().filter(|c| c.is_local()).count();
        let counts: Vec<usize> = self
            .data
            .calendars
            .iter()
            .map(|c| {
                self.data
                    .events
                    .iter()
                    .filter(|e| e.calendar == c.id)
                    .count()
            })
            .collect();
        let mut remove: Option<u64> = None;
        let mut ask: Option<Option<u64>> = None;
        for (i, c) in self.data.calendars.iter_mut().enumerate() {
            let subscribed = !c.is_local();
            let synced = c.account.is_some();
            let cid = c.id;
            let events = trn(counts[i], "1 event", "{} events", &[&counts[i]]);
            let what = if synced && c.read_only {
                tr("from an account, read-only").to_string()
            } else if synced {
                trf("from an account, {}", &[&events])
            } else if subscribed {
                tr("subscribed, read-only").to_string()
            } else {
                events
            };
            // the buttons first; the name takes what is left. They show on
            // hover, keeping their room so nothing moves
            let hover = self.confirm_remove == Some(cid)
                || ui.rect_contains_pointer(egui::Rect::from_min_size(
                    ui.cursor().min,
                    vec2(ui.available_width(), ROW_H),
                ));
            ui.allocate_ui_with_layout(vec2(ui.available_width(), ROW_H), Layout::right_to_left(Align::Center), |ui| {
                {
                    if self.confirm_remove == Some(cid) {
                        if ui.add(controls::compact(ui, Btn::Secondary, tr("Cancel"))).clicked() {
                            ask = Some(None);
                        }
                        let label = if subscribed { tr("Unsubscribe").to_string() } else { trn(counts[i], "Remove with its event", "Remove with its {} events", &[&counts[i]]) };
                        if ui.add(controls::compact(ui, Btn::Danger, label)).clicked() {
                            remove = Some(cid);
                        }
                    } else {
                        // an account's calendar goes when the account is signed out
                        let last_own = (!subscribed && own_count <= 1) || synced;
                        let b = controls::compact(ui, Btn::Danger, if subscribed { tr("Unsubscribe") } else { tr("Remove") });
                        let resp = ui.add_visible(hover, |ui: &mut egui::Ui| ui.add_enabled(!last_own, b));
                        if synced {
                            resp.on_disabled_hover_text(tr("Untick it under Integrations to stop syncing it, or sign out of its account there"));
                        } else if last_own {
                            resp.on_disabled_hover_text(tr("At least one calendar of your own is needed"));
                        } else if resp.clicked() {
                            ask = Some(Some(cid));
                        }
                    }
                }
                // the count only where there is room for it and a name
                if ui.available_width() > 300.0 {
                    ui.label(RichText::new(what).size(theme::size::LABEL).color(muted));
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    // colour: a dot that opens the palette
                    let (r, resp) = row_lead(ui, Some(&mut c.visible), mix(side, text, 0.08));
                    ui.painter().circle_filled(r.center(), 9.0, rgb(c.color));
                    let resp = resp.on_hover_text(tr("Colour"));
                    // the palette closes it; one's own colour unfolds a picker in it
                    egui::Popup::from_toggle_button_response(&resp).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
                        ui.set_min_width(200.0);
                        ui.set_max_width(236.0);
                        let own_key = ui.scope_id().with(("own-colour", cid));
                        ui.horizontal_wrapped(|ui| {
                            for (col, name) in EVENT_COLORS.iter() {
                                let (cr, cresp) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::click());
                                ui.painter().circle_filled(cr.center(), 8.0, rgb(*col));
                                if c.color == *col {
                                    ui.painter().circle_stroke(cr.center(), 10.0, Stroke::new(1.5, text));
                                }
                                if cresp.on_hover_text(*name).clicked() {
                                    c.color = *col;
                                    crate::dialogs::close_own(ui.ctx(), own_key);
                                    ui.close();
                                }
                            }
                            let own = Some(c.color).filter(|x| crate::dialogs::off_palette(*x));
                            crate::dialogs::own_dot(ui, own_key, own, 22.0, 8.0, 10.0);
                        });
                        if let Some(x) = crate::dialogs::own_picker(ui, own_key, c.color) {
                            c.color = x;
                        }
                    });
                    let w = (ui.available_width() - 8.0).clamp(60.0, 280.0);
                    ui.add(
                        egui::TextEdit::singleline(&mut c.name)
                            .hint_text(RichText::new(tr("Calendar name")).size(theme::size::UI))
                            .font(FontId::proportional(theme::size::UI))
                            .desired_width(w)
                            .id_salt(("calname", cid)),
                    );
                });
            });
        }
        if let Some(a) = ask {
            self.confirm_remove = a;
        }
        if let Some(id) = remove {
            let r = self.drop_calendar(id);
            self.confirm_remove = None;
            self.selected = None;
            self.editor = None;
            self.tell(&ctx, &r);
        }
    }

    /// Task lists: name, colour and icon of each, new ones, and removing.
    pub(super) fn page_lists(&mut self, ui: &mut egui::Ui) {
        if finding(ui) {
            let names: Vec<&str> = self.data.lists.iter().map(|l| l.name.as_str()).collect();
            let words = [
                &[
                    "task list",
                    "inbox",
                    "icon",
                    "colour",
                    "color",
                    "rename",
                    "add",
                    "remove",
                    "delete",
                    "new list",
                    "default",
                ][..],
                &names,
            ]
            .concat();
            page_result(
                ui,
                Page::Lists,
                tr("Manage task lists"),
                tr("Rename task lists, change their colour and icon, add or remove them"),
                &words,
            );
            return;
        }
        let (muted, side, text) = (self.pal.muted, self.pal.side, self.pal.text);
        self.collection_top(
            ui,
            tr("Task lists"),
            tr("Rename your task lists, change their colour and icon, add new ones or remove them"),
            |app, ui| {
                // where a task goes when no list is picked for it
                let mut default = app.data.default_list();
                let was = default;
                let lists: Vec<(u64, String)> = std::iter::once(0)
                    .chain(app.data.lists.iter().filter(|l| !l.read_only).map(|l| l.id))
                    .map(|id| (id, app.data.list_title(id)))
                    .collect();
                row(
                    ui,
                    tr("Default task list"),
                    tr("A new task goes to this list unless you pick another"),
                    |ui| combo(ui, "deflist", &mut default, &lists),
                );
                if default != was {
                    // a default is no undo step
                    let _ = app
                        .data
                        .run(Command::SetDefaultList { id: default }, App::now());
                    app.commit();
                }
            },
            |app, ui| {
                if let Some(name) = add_row(
                    ui,
                    &mut app.new_list_name,
                    tr("New list name"),
                    tr("+ Add list"),
                    |_| {},
                ) {
                    let _ = app.act(Command::AddList { name });
                }
            },
        );
        let ids: Vec<u64> = std::iter::once(0)
            .chain(self.data.lists.iter().map(|l| l.id))
            .collect();
        let mut remove: Option<u64> = None;
        for lid in ids {
            let (mut name, color, icon) = self.data.list_look(lid);
            let synced = self
                .data
                .lists
                .iter()
                .any(|l| l.id == lid && l.account.is_some());
            let count = self
                .data
                .tasks
                .iter()
                .filter(|t| t.list == lid && !t.done)
                .count();
            let open = trn(count, "1 open task", "{} open tasks", &[&count]);
            let what = if synced {
                trf("from an account, {}", &[&open])
            } else {
                open
            };
            // the button first; the name takes what is left
            let hover = ui.rect_contains_pointer(egui::Rect::from_min_size(
                ui.cursor().min,
                vec2(ui.available_width(), ROW_H),
            ));
            ui.allocate_ui_with_layout(vec2(ui.available_width(), ROW_H), Layout::right_to_left(Align::Center), |ui| {
                if lid == 0 {
                    ui.label(RichText::new(tr("always there")).size(theme::size::LABEL).color(muted));
                } else {
                    let b = controls::compact(ui, Btn::Danger, tr("Remove"));
                    let resp = ui.add_visible(hover, |ui: &mut egui::Ui| ui.add_enabled(!synced, b)).on_hover_text(self.data.removed_tasks_go(lid));
                    if resp.on_disabled_hover_text(tr("Untick it under Integrations to stop syncing it, or sign out of its account there")).clicked() {
                        remove = Some(lid);
                    }
                }
                if ui.available_width() > 300.0 {
                    ui.label(RichText::new(what).size(theme::size::LABEL).color(muted));
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                // the ring or icon opens colours and icons; a list has no show box
                let (r, resp) = row_lead(ui, None, mix(side, text, 0.08));
                if icon.is_empty() {
                    ui.painter().circle_stroke(r.center(), 6.5, Stroke::new(theme::stroke::FOCUS, rgb(color)));
                } else {
                    ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, &icon, FontId::proportional(theme::size::TITLE), rgb(color));
                }
                let resp = resp.on_hover_text(tr("Colour and icon"));
                egui::Popup::from_toggle_button_response(&resp).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
                    ui.set_width(236.0);
                    let mut snapped = true;
                    self.list_fields(ui, lid, false, false, &mut snapped);
                });
                let edit = egui::TextEdit::singleline(&mut name)
                    .hint_text(RichText::new(if lid == 0 { tr("Inbox") } else { tr("List name") }).size(theme::size::UI))
                    .font(FontId::proportional(theme::size::UI))
                    .desired_width((ui.available_width() - 8.0).clamp(60.0, 280.0))
                    .id_salt(("listname", lid));
                if ui.add(edit).changed() {
                    let (_, color, icon) = self.data.list_look(lid);
                    self.data.set_list_look(lid, (name.clone(), color, icon));
                }
                });
            });
        }
        if let Some(id) = remove {
            let _ = self.act(Command::RemoveList { id });
        }
    }
}
