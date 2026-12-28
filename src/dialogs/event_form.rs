//! The event editor. Its sibling is the task editor in `task_form.rs`.

use super::*;

/// The times of an event or a task's block; it may end the day after.
pub(super) fn event_times(
    ui: &mut egui::Ui,
    salt: &str,
    ev: &mut Event,
    hour12: bool,
    muted: egui::Color32,
) {
    let day = midnight(ev.start.date());
    let was = ((ev.start - day).num_minutes(), (ev.end - day).num_minutes());
    let (mut s, mut e) = was;
    super::pickers::time_range(ui, salt, &mut s, &mut e, true, hour12, muted);
    if (s, e) != was {
        ev.start = day + Duration::minutes(s);
        ev.end = day + Duration::minutes(e);
    }
}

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
                crate::Editor::Event,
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
    pub(super) fn event_form(&mut self, ui: &mut egui::Ui, ed: &mut EventEdit) -> bool {
        let is_task = ed.ev.task_id.is_some();
        let look = self.pick_look();
        let muted = self.pal.muted;
        // a read-only event: only Skip and the side notes can change
        let locked = if ed.is_new {
            None
        } else {
            self.data.locked(&ed.ev)
        };
        let open = self
            .data
            .open_in_of(ed.ev.calendar)
            .for_place(ed.ev.place.as_ref());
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
            // a task's block shows the whole task, as its own editor does
            if let Some(t) = ed.task.as_mut() {
                return self.task_fields(ui, t, Some(&mut ed.ev));
            }
            editor_grid(ui, "eventgrid", |ui| {
                self.event_calendar_row(ui, &mut ed.ev);
                if !is_task {
                    editor_label(ui, tr("Colour"), muted);
                    // a label the event carries on its server stands in for the calendar's
                    let (base, tip) = self.data.event_base_color(&ed.ev);
                    swatches(ui, base, &tip, &mut ed.ev.color);
                    ui.end_row();
                }
                self.event_when_rows(ui, &mut ed.ev);
                if !is_task {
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
                        .and_then(|p| p.map_spot())
                        .filter(|_| locked.is_none())
                    {
                        ui.label("");
                        place_map(ui, "event", spot);
                        ui.end_row();
                    }
                }
            });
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
            if let Some(spot) = ed.ev.place.as_ref().and_then(|p| p.map_spot()) {
                ui.add_space(theme::space::TIGHT);
                place_map(ui, "event", spot);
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

    /// The calendar an event or a task's block is in.
    pub(super) fn event_calendar_row(&self, ui: &mut egui::Ui, ev: &mut Event) {
        editor_label(ui, tr("Calendar"), self.pal.muted);
        calendar_pick(
            ui,
            "cal",
            self.data.calendars.iter().filter(|c| c.writable()),
            self.data.calendar(ev.calendar),
            &mut ev.calendar,
        );
        ui.end_row();
    }

    /// When an event or a task's block is: its day, and its times or, all
    /// day, how many days it takes.
    pub(super) fn event_when_rows(&self, ui: &mut egui::Ui, ev: &mut Event) {
        use crate::controls::{compact, Btn};
        let muted = self.pal.muted;
        editor_label(ui, tr("Date"), muted);
        ui.horizontal(|ui| {
            // each moves the whole event, keeping its times and length
            let day = ev.start.date();
            let mut to = day;
            let arrow = |ui: &mut egui::Ui, icon| ui.add(compact(ui, Btn::Secondary, icon));
            if arrow(ui, icons::CHEVRON_LEFT).clicked() {
                to = day - Duration::days(1);
            }
            ui.label(fmt_date(day, App::now().date()));
            if arrow(ui, icons::CHEVRON_RIGHT).clicked() {
                to = day + Duration::days(1);
            }
            if let Some(d) = date_pick(ui, "edate", Some(day), self.pick_look()) {
                to = d;
            }
            ev.start += to - day;
            ev.end += to - day;
        });
        ui.end_row();
        editor_label(ui, tr("All day"), muted);
        if crate::controls::checkbox(ui, &mut ev.all_day, "").changed() {
            ev.start = midnight(ev.start.date());
            if ev.all_day {
                ev.end = ev.start + Duration::days(1);
            } else {
                ev.start += Duration::hours(NEW_EVENT_NOON_H);
                ev.end = ev.start + Duration::minutes(NEW_EVENT_MIN);
            }
        }
        ui.end_row();
        if ev.all_day {
            let mut n = (ev.end.date() - ev.start.date()).num_days().max(1);
            editor_label(ui, tr("Days"), muted);
            ui.add(egui::DragValue::new(&mut n).range(1..=60));
            ev.end = midnight(ev.start.date()) + Duration::days(n);
        } else {
            editor_label(ui, tr("Time"), muted);
            event_times(ui, "e", ev, self.data.prefs.hour12, muted);
        }
        ui.end_row();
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
                Mode::Calendar => tr("Calendar’s"),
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
            self.show_message_in(crate::Editor::Event.window_id());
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
            self.show_message_in(crate::Editor::Event.window_id());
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
