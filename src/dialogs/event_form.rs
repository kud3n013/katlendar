//! The event editor. Its sibling is the task editor in `task_form.rs`.

use super::*;

impl App {
    pub(super) fn dlg_event(&mut self, ctx: &egui::Context) {
        let Some(mut ed) = self.editor.take() else {
            return;
        };
        self.sync_event_edit(&mut ed);
        let is_task = ed.ev.task_id.is_some();
        let title = if ed.is_new && is_task {
            tr("New task")
        } else if ed.is_new {
            tr("New event")
        } else if is_task {
            tr("Task session")
        } else {
            tr("Event")
        };
        let at = self.editor_spot(ctx, ids::event_editor().with(ed.ev.id), ed.anchor_rect);
        let stored = (!ed.is_new).then(|| self.data.event(ed.ev.id)).flatten();
        let offer = Offer {
            delete: stored.is_some_and(|e| self.data.locked(e).is_none()),
            skip: stored.filter(|e| e.task_id.is_none()).map(|e| e.skipped),
            scope: ed.scope_ask,
        };
        let focus = ed.focus;
        let pressed = {
            let ed = std::cell::RefCell::new(&mut ed);
            self.edit_window(
                ctx,
                "event_editor",
                title,
                at,
                focus,
                offer,
                |_| ed.borrow().changed(),
                |app, ui| app.event_form(ui, &mut ed.borrow_mut()),
            )
        };
        self.finish_event_edit(ctx, ed, pressed);
    }

    /// Takes into the editor what changed in the stored event since it last
    /// looked (a drag, a resize, undo), keeping the person's other edits.
    pub(super) fn sync_event_edit(&self, ed: &mut EventEdit) {
        if let Some(t) = ed.task.as_mut() {
            self.sync_task_edit(t);
        }
        let Some(base) = ed.base.as_ref() else { return };
        let Some(now) = self.shown_event(ed.ev.id) else {
            return;
        };
        if (now.start, now.end, now.all_day) != (base.start, base.end, base.all_day) {
            (ed.ev.start, ed.ev.end, ed.ev.all_day) = (now.start, now.end, now.all_day);
        }
        if now.title != base.title {
            ed.ev.title = now.title.clone();
        }
        if now.notes != base.notes {
            ed.ev.notes = now.notes.clone();
        }
        if now.place != base.place {
            ed.ev.place = now.place.clone();
        }
        if now.calendar != base.calendar {
            ed.ev.calendar = now.calendar;
        }
        if now.color != base.color {
            ed.ev.color = now.color;
        }
        if now.buffer != base.buffer {
            ed.ev.buffer = now.buffer;
        }
        ed.base = Some(now);
    }

    /// The event editor's fields; returns whether to save.
    fn event_form(&mut self, ui: &mut egui::Ui, ed: &mut EventEdit) -> bool {
        let is_task = ed.ev.task_id.is_some();
        let hour12 = self.data.prefs.hour12;
        let look = self.pick_look();
        let muted = self.pal.muted;
        // a read-only event: only Skip and the side notes can change
        let locked = if ed.is_new {
            None
        } else {
            self.data.locked(&ed.ev)
        };
        let open = self.data.open_in_of(ed.ev.calendar);
        let provider = self.data.map_provider_of(ed.ev.calendar);
        if let Some(why) = locked {
            ui.label(RichText::new(why).size(theme::size::SMALL).color(muted));
            ui.add_space(theme::space::HAIR);
        }
        let mut save = false;
        // a read-only event's name can't take the cursor: its side notes do
        let (mut to_title, mut to_notes) = first_field(ed.focus, &ed.ev.title);
        if locked.is_some() {
            (to_title, to_notes) = (false, ed.focus);
        }
        let mut notes = ed.ev.notes.clone();
        // a read-only event's place can still be looked up: the button keeps
        // its row under the place, and is drawn after the fields, enabled
        let maps_link = ed
            .ev
            .place
            .as_ref()
            .filter(|_| locked.is_some() && !is_task)
            .and_then(|p| open.link(p));
        let mut maps_at = None;
        ui.add_enabled_ui(locked.is_none(), |ui| {
            save |= editor_title(
                ui,
                &mut ed.ev.title,
                if is_task {
                    tr("New task")
                } else {
                    tr("New event")
                },
                &mut to_title,
            );
            let was_all_day = ed.ev.all_day;
            ui.checkbox(&mut ed.ev.all_day, tr("All day"));
            if ed.ev.all_day && !was_all_day {
                ed.ev.start = midnight(ed.ev.start.date());
                ed.ev.end = ed.ev.start + Duration::days(1);
            } else if !ed.ev.all_day && was_all_day {
                ed.ev.start = midnight(ed.ev.start.date()) + Duration::hours(NEW_EVENT_NOON_H);
                ed.ev.end = ed.ev.start + Duration::minutes(NEW_EVENT_MIN);
            }
            editor_grid(ui, "eventgrid", |ui| {
                editor_label(ui, tr("Date"), muted);
                ui.horizontal(|ui| {
                    if ui.small_button(icons::CHEVRON_LEFT).clicked() {
                        ed.ev.start -= Duration::days(1);
                        ed.ev.end -= Duration::days(1);
                    }
                    ui.label(ed.ev.start.format("%a, %b %-d %Y").to_string());
                    if ui.small_button(icons::CHEVRON_RIGHT).clicked() {
                        ed.ev.start += Duration::days(1);
                        ed.ev.end += Duration::days(1);
                    }
                    // moves the whole event, keeping its times and length
                    if let Some(d) = date_pick(ui, "edate", Some(ed.ev.start.date()), look) {
                        let by = d - ed.ev.start.date();
                        ed.ev.start += by;
                        ed.ev.end += by;
                    }
                });
                ui.end_row();
                if ed.ev.all_day {
                    let mut n = (ed.ev.end.date() - ed.ev.start.date()).num_days().max(1);
                    editor_label(ui, tr("Days"), muted);
                    ui.add(egui::DragValue::new(&mut n).range(1..=60));
                    ui.end_row();
                    ed.ev.end = midnight(ed.ev.start.date()) + Duration::days(n);
                } else {
                    let len = ed.ev.end - ed.ev.start;
                    let (mut sh, mut sm) = (ed.ev.start.hour(), ed.ev.start.minute());
                    let (mut eh, mut em) = (ed.ev.end.hour(), ed.ev.end.minute());
                    let start_m = (sh * 60 + sm) as i64;
                    // the end's list runs a day on from the start, as it may end tomorrow
                    let time = |ui: &mut egui::Ui,
                                h: &mut u32,
                                m: &mut u32,
                                after: Option<String>|
                     -> bool {
                        let mut ch = false;
                        ui.horizontal(|ui| {
                            let end = after.is_some();
                            let (salt, lo, hi, from) = if end {
                                ("eend", start_m + 15, start_m + 24 * 60, Some(start_m))
                            } else {
                                ("estart", 0, 24 * 60 - 15, None)
                            };
                            ch |= super::pickers::clock_fields(ui, |ui| {
                                let hc = ui
                                    .add(
                                        egui::DragValue::new(h)
                                            .range(0..=23)
                                            .speed(0.1)
                                            .custom_formatter(|v, _| format!("{:02}", v as u32)),
                                    )
                                    .changed();
                                ui.label(":");
                                hc | ui
                                    .add(
                                        egui::DragValue::new(m)
                                            .range(0..=59)
                                            .speed(0.25)
                                            .custom_formatter(|v, _| format!("{:02}", v as u32)),
                                    )
                                    .changed()
                            });
                            if let Some(v) =
                                time_pick(ui, salt, (*h * 60 + *m) as i64, lo, hi, from, hour12)
                            {
                                let v = v.rem_euclid(24 * 60) as u32;
                                (*h, *m) = (v / 60, v % 60);
                                ch = true;
                            }
                            if hour12 {
                                let h12 = if *h % 12 == 0 { 12 } else { *h % 12 };
                                let ap = if *h < 12 { "AM" } else { "PM" };
                                ui.label(
                                    RichText::new(format!("{h12}:{:02} {ap}", *m)).color(muted),
                                );
                            }
                            if let Some(a) = after {
                                ui.label(RichText::new(a).color(muted).size(theme::size::SMALL));
                            }
                        });
                        ch
                    };
                    editor_label(ui, tr("Start"), muted);
                    if time(ui, &mut sh, &mut sm, None) {
                        ed.ev.start = ed.ev.start.date().and_hms_opt(sh, sm, 0).unwrap();
                        ed.ev.end = ed.ev.start + len;
                    }
                    ui.end_row();
                    let mins = ed.ev.minutes();
                    let length = if mins % 60 == 0 {
                        trf("{} h", &[&(mins / 60)])
                    } else if mins > 60 {
                        trf("{} h {} min", &[&(mins / 60), &(mins % 60)])
                    } else {
                        trf("{} min", &[&mins])
                    };
                    editor_label(ui, tr("End"), muted);
                    if time(ui, &mut eh, &mut em, Some(length)) {
                        let mut e = ed.ev.start.date().and_hms_opt(eh, em, 0).unwrap();
                        if e <= ed.ev.start {
                            e += Duration::days(1);
                        }
                        ed.ev.end = e;
                    }
                    ui.end_row();
                }
                editor_label(ui, tr("Calendar"), muted);
                let name = self
                    .data
                    .calendar(ed.ev.calendar)
                    .map(|c| c.name.clone())
                    .unwrap_or_default();
                egui::ComboBox::from_id_salt("cal")
                    .selected_text(name)
                    .show_ui(ui, |ui| {
                        for c in self.data.calendars.iter().filter(|c| c.writable()) {
                            let row = format!("{} {}", icons::CIRCLE, c.name);
                            let on = ed.ev.calendar == c.id;
                            if crate::controls::pick_look(ui, on, &row, rgb(c.color)).clicked() {
                                ed.ev.calendar = c.id;
                            }
                        }
                    });
                ui.end_row();
                if !is_task {
                    // a task's block takes its list's colour and its task's repeat
                    editor_label(ui, tr("Colour"), muted);
                    // a label the event carries on its server stands in for the calendar's
                    let (base, tip) = self.data.event_base_color(&ed.ev);
                    swatches(ui, base, &tip, &mut ed.ev.color);
                    ui.end_row();
                    // a task's block has its task's place, in the task's fields
                    editor_label(ui, tr("Location"), muted);
                    place_field(ui, "event", &mut ed.ev.place, open, provider);
                    ui.end_row();
                    if maps_link.is_some() {
                        ui.label("");
                        let size = ui
                            .data(|d| d.get_temp::<egui::Vec2>(ids::maps_button()))
                            .unwrap_or_else(|| {
                                egui::vec2(
                                    icon_button_w(ui, &open_place_label(open, true)),
                                    ui.spacing().interact_size.y,
                                )
                            });
                        maps_at = Some(ui.allocate_exact_size(size, egui::Sense::hover()).0);
                        ui.end_row();
                    }
                    if let Some(spot) = ed
                        .ev
                        .place
                        .as_ref()
                        .and_then(|p| p.geo)
                        .filter(|_| locked.is_none())
                    {
                        ui.label("");
                        place_map(ui, "event", spot, provider);
                        ui.end_row();
                    }
                    let day = ed.ev.start.date();
                    let label = |ui: &mut egui::Ui, t: &str| editor_label(ui, t, muted);
                    let tip = tr("Saving adds a copy of this event each time, up to the last one");
                    repeat_ui::repeat_rows(
                        ui,
                        "erep",
                        &mut ed.repeat,
                        &mut ed.ends,
                        day,
                        look,
                        false,
                        &label,
                        Some(tip),
                        None,
                    );
                }
            });
            // a task's block shows the whole task, as its own editor does
            if let Some(t) = ed.task.as_mut() {
                ui.add_space(theme::space::SNUG);
                ui.separator();
                ui.add_space(theme::space::HAIR);
                self.task_fields(ui, t);
            }
        });
        if let (Some(url), Some(at)) = (&maps_link, maps_at) {
            let b = open_place_button(
                &mut ui.new_child(egui::UiBuilder::new().max_rect(at)),
                url,
                open,
                true,
            );
            if (b.size() - at.size()).length() > 0.5 {
                ui.data_mut(|d| d.insert_temp(ids::maps_button(), b.size()));
                ui.ctx().request_discard("the map button took other room");
            }
        }
        // the map of an event that can't be changed can still be moved
        if locked.is_some() && !is_task {
            if let Some(spot) = ed.ev.place.as_ref().and_then(|p| p.geo) {
                ui.add_space(theme::space::TIGHT);
                place_map(ui, "event", spot, provider);
            }
        }
        if !is_task && !ed.ev.all_day {
            // buffers are this app's own, so a read-only event may have them too
            editor_grid(ui, "ebufgrid", |ui| {
                editor_label_info(ui, tr("Buffer"), muted, tr("Time kept free before and after this event, for travel or a breather. The planner keeps tasks out of it."), crate::guide::page::PLANNER, "Buffer time");
                self.event_buffer_row(ui, &mut ed.ev);
                ui.end_row();
            });
        }
        if locked.is_none() {
            save |= editor_notes(ui, &mut notes, tr("Notes"), &mut to_notes);
            if is_task {
                subtask_row(ui, &mut notes, tr("Notes"), muted);
            }
            ed.ev.notes = notes;
        } else if !ed.ev.notes.trim().is_empty() {
            // its own notes, to read and copy from
            ui.add_space(theme::space::TIGHT);
            let mut notes = ed.ev.notes.as_str();
            ui.add(
                egui::TextEdit::multiline(&mut notes)
                    .desired_rows(2)
                    .desired_width(f32::INFINITY),
            );
        }
        if locked.is_some() || !ed.ev.side_notes.is_empty() {
            ui.add_space(theme::space::SNUG);
            ui.label(
                RichText::new(tr("Side notes · kept in this app only"))
                    .size(theme::size::SMALL)
                    .color(muted),
            );
            save |= editor_notes(
                ui,
                &mut ed.ev.side_notes,
                tr("Your own notes on this event"),
                &mut to_notes,
            );
        }
        ed.focus = to_title || to_notes;
        save
    }

    /// An event's buffer: its calendar's, its own before and after, or none.
    fn event_buffer_row(&self, ui: &mut egui::Ui, ev: &mut Event) {
        #[derive(PartialEq, Clone, Copy)]
        enum Mode {
            Calendar,
            Own,
            Off,
        }
        let muted = self.pal.muted;
        let cal = self
            .data
            .prefs
            .buffer_for(ev.calendar)
            .map(|c| (c.before_min, c.after_min));
        let mut mode = match ev.buffer {
            None => Mode::Calendar,
            Some(b) if b == EventBuffer::default() => Mode::Off,
            Some(_) => Mode::Own,
        };
        let was = mode;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let name = |m: Mode| match m {
                Mode::Calendar => tr("Calendar's"),
                Mode::Own => tr("Own"),
                Mode::Off => tr("None"),
            };
            egui::ComboBox::from_id_salt("ebufmode")
                .width(52.0)
                .selected_text(name(mode))
                .show_ui(ui, |ui| {
                    for m in [Mode::Calendar, Mode::Own, Mode::Off] {
                        crate::controls::pick_value(ui, &mut mode, m, name(m));
                    }
                });
            if mode != was {
                ev.buffer = match mode {
                    Mode::Calendar => None,
                    Mode::Off => Some(EventBuffer::default()),
                    // starts from the calendar's lengths, else a quarter hour each
                    Mode::Own => {
                        let (b, a) = cal.unwrap_or((15, 15));
                        Some(EventBuffer {
                            before_min: b,
                            after_min: a,
                        })
                    }
                };
            }
            let small = |t: String| RichText::new(t).size(theme::size::SMALL).color(muted);
            match (mode, ev.buffer.as_mut()) {
                (Mode::Own, Some(b)) => {
                    ui.label(small(tr("before").into()));
                    buffer_pick(ui, "ebufb", 56.0, &mut b.before_min);
                    ui.label(small(tr("after").into()));
                    buffer_pick(ui, "ebufa", 56.0, &mut b.after_min);
                }
                (Mode::Calendar, _) => {
                    let what = match cal {
                        Some((b, a)) => {
                            trf("{} before · {} after", &[&buffer_len(b), &buffer_len(a)])
                        }
                        None => tr("none set").into(),
                    };
                    ui.label(small(what));
                }
                _ => {}
            }
        });
    }

    pub(super) fn finish_event_edit(&mut self, ctx: &egui::Context, mut ed: EventEdit, p: Pressed) {
        let Pressed {
            save,
            cancel,
            delete,
            skip,
            ..
        } = p;
        if skip {
            // the editor stays open, showing Unskip
            self.toggle_skip(ctx, ed.ev.id);
            return self.editor = Some(ed);
        }
        if ed.scope_ask.is_some() && p.keep {
            // back to editing, from the question of which events it is for
            ed.scope_ask = None;
            return self.editor = Some(ed);
        }
        // one of a repeat's events asks first which of them the edit or the
        // deletion is for; a new repeat set on it makes a repeat of its own
        let in_series = !ed.is_new
            && self.data.locked(&ed.ev).is_none()
            && self.data.series_others(ed.ev.id) > 0;
        let series = in_series && ed.repeat == Repeat::None;
        if p.scope.is_none() && ((save && series) || (delete && in_series)) {
            ed.scope_ask = Some(if save {
                ScopeFor::Save
            } else {
                ScopeFor::Delete
            });
            return self.editor = Some(ed);
        }
        if save && ed.task.as_mut().is_some_and(|t| t.read_text().is_err()) {
            self.warn(ctx, tr("The due date should look like 2026-11-30"));
            return self.editor = Some(ed);
        }
        if save {
            let id = ed.ev.id;
            let r = self.act(Command::SaveEvent {
                event: ed.ev.clone(),
                task: ed.task.as_ref().map(|t| t.task.clone()),
                repeat: ed.repeat,
                ends: ed.ends,
                scope: p.scope,
                base: ed.base.clone(),
            });
            self.ask_due_of_block(ctx, &r);
            self.tell(ctx, &r);
            // an event that can't be changed here stays as it was, unselected
            if matches!(r, Ok(Outcome::EventSaved { .. })) {
                self.selected = Some(id);
            }
        } else if let (true, Some(scope)) = (delete && in_series, p.scope) {
            self.delete_from_series(ctx, ed.ev.id, scope);
        } else if delete {
            self.delete_event(ctx, ed.ev.id);
        } else if !cancel {
            return self.editor = Some(ed);
        }
        ctx.data_mut(|d| d.remove_temp::<egui::Pos2>(ids::event_editor().with(ed.ev.id)));
    }
}
