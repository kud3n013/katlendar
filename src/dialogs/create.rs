//! The new block window: its Event tab and Task tab side by side.

use super::pickers::time_drag;
use super::*;

impl App {
    /// The small window beside a block drawn on the calendar: it saves the
    /// block as a task session (the default) or as a plain event, into one
    /// chosen calendar, or turns it into a frame in the frame editor.
    pub(super) fn dlg_create(&mut self, ctx: &egui::Context) {
        let Some(mut c) = self.create.take() else {
            return;
        };
        let (mut save, mut cancel, mut to_frame) = (false, false, false);
        let mut new_list: Option<String> = None;
        let mut all_tags: Vec<String> = self
            .data
            .tasks
            .iter()
            .flat_map(|t| t.tags.iter().cloned())
            .chain(c.task.tags.iter().cloned())
            .collect();
        all_tags.sort_by_key(|t| t.to_lowercase());
        all_tags.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
        let muted = self.pal.muted;
        let p = self.data.prefs.clone();
        // each calendar's maps, for the place of the calendar picked
        let cal_maps: std::collections::HashMap<u64, (OpenIn, MapProvider)> = self
            .data
            .calendars
            .iter()
            .map(|c| {
                (
                    c.id,
                    (self.data.open_in_of(c.id), self.data.map_provider_of(c.id)),
                )
            })
            .collect();
        let look = self.pick_look();
        // a language with longer names for the fields widens the window by
        // as much, so the fields keep the room they have in English
        let names = [
            "Calendar", "Colour", "Time", "Repeat", "Every", "On", "Ends", "List", "Tags", "Due",
            "Priority", "Location", "Notes",
        ];
        let w = POPUP_W + label_growth(ctx, &names);
        let pos = place_beside(
            ctx,
            ids::create_popup(),
            c.anchor_rect,
            egui::vec2(w + 20.0, 400.0),
        );
        let cal_color = self.data.calendar_color(c.ev.calendar);
        let today = Local::now().date_naive();
        egui::Window::new("create")
            .id(ids::create_popup())
            .title_bar(false)
            .resizable(false)
            .fixed_pos(pos)
            .show(ctx, |ui| {
                ui.set_width(w);
                // what the block becomes: a task session, a plain event or a frame
                ui.horizontal(|ui| {
                    let kinds = [CreateKind::Task, CreateKind::Event, CreateKind::Frame];
                    let at = kinds.iter().position(|k| *k == c.kind).unwrap_or(0);
                    for (kind, r) in kinds.into_iter().zip(crate::controls::segmented(
                        ui,
                        at,
                        &[tr("Task"), tr("Event"), tr("Frame")],
                    )) {
                        let r = if kind == CreateKind::Frame {
                            r.on_hover_text(tr("Reserve this time every week for a kind of work"))
                        } else {
                            r
                        };
                        if r.clicked() {
                            c.kind = kind;
                            to_frame = kind == CreateKind::Frame;
                        }
                    }
                    block_kinds_info(ui);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new(c.ev.start.format("%a, %b %-d").to_string())
                                .size(theme::size::SMALL)
                                .color(muted),
                        );
                    });
                });
                let is_task = c.kind != CreateKind::Event;
                let hint = if is_task {
                    tr("New task")
                } else {
                    tr("New event")
                };
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut c.ev.title)
                        .hint_text(hint)
                        .font(FontId::proportional(theme::size::TITLE))
                        .desired_width(f32::INFINITY),
                );
                if c.focus {
                    resp.request_focus();
                    c.focus = false;
                }
                if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    save = true;
                }
                // the fields below change with the kind: they fade in and the
                // window grows or shrinks to them
                let outer_ui = ui;
                let mut morph = morph_begin(outer_ui, c.kind as u8);
                let ui = &mut morph;
                ui.add_space(theme::space::TIGHT);
                let label = |ui: &mut egui::Ui, t: &str| editor_label(ui, t, muted);
                egui::Grid::new("creategrid")
                    .num_columns(2)
                    .spacing([12.0, 8.0])
                    .show(ui, |ui| {
                        // a task leads with its list, where an event has its calendar,
                        // and takes its colour from it, as in the task editor
                        if is_task {
                            label(ui, tr("List"));
                            let items = self.list_items(true);
                            ui.horizontal(|ui| {
                                pick_one(ui, "clist", &items, &mut c.task.list);
                                if let Some(name) = add_button(ui, "clist", tr("New list")) {
                                    new_list = Some(name);
                                }
                            });
                            ui.end_row();

                            label(ui, tr("Colour"));
                            swatches(
                                ui,
                                self.data.color_of_list(c.task.list),
                                tr("List colour"),
                                &mut c.ev.color,
                            );
                            ui.end_row();
                        } else {
                            // every calendar that takes changes, one's own and synced ones
                            label(ui, tr("Calendar"));
                            let cname = |id: u64| {
                                self.data
                                    .calendar(id)
                                    .map(|c| c.name.clone())
                                    .unwrap_or_default()
                            };
                            egui::ComboBox::from_id_salt("ccal")
                                .selected_text(cname(c.ev.calendar))
                                .height(320.0)
                                .show_ui(ui, |ui| {
                                    for cal in
                                        self.data.calendars.iter().filter(|cal| cal.writable())
                                    {
                                        ui.selectable_value(
                                            &mut c.ev.calendar,
                                            cal.id,
                                            RichText::new(format!(
                                                "{} {}",
                                                icons::CIRCLE,
                                                cal.name
                                            ))
                                            .color(rgb(cal.color)),
                                        );
                                    }
                                });
                            ui.end_row();

                            label(ui, tr("Colour"));
                            color_row(ui, cal_color, &mut c.ev.color);
                            ui.end_row();
                        }

                        // hours, in 5-minute steps, within the block's day
                        label(ui, tr("Time"));
                        ui.horizontal(|ui| {
                            let day = midnight(c.ev.start.date());
                            let mut s = (c.ev.start - day).num_minutes();
                            let mut e = (c.ev.end - day).num_minutes().min(24 * 60);
                            let len = e - s;
                            time_drag(ui, &mut s, 0, 24 * 60 - 5, p.hour12, muted);
                            if let Some(v) =
                                time_pick(ui, "cstart", s, 0, 24 * 60 - 15, None, p.hour12)
                            {
                                // a new start keeps the block's length
                                (s, e) = (v, (v + len).min(24 * 60));
                            }
                            ui.label(RichText::new(tr("to")).color(muted));
                            time_drag(ui, &mut e, s + 5, 24 * 60, p.hour12, muted);
                            if let Some(v) =
                                time_pick(ui, "cend", e, s + 15, 24 * 60, Some(s), p.hour12)
                            {
                                e = v;
                            }
                            c.ev.start = day + Duration::minutes(s);
                            c.ev.end = day + Duration::minutes(e.max(s + 5));
                        });
                        ui.end_row();

                        let day = c.ev.start.date();
                        let ends_tip = is_task.then(|| {
                            tr("Ticking the task off leaves a fresh one, due the next time")
                        });
                        repeat_ui::repeat_rows(
                            ui,
                            "crep",
                            &mut c.repeat,
                            &mut c.ends,
                            day,
                            look,
                            is_task,
                            &label,
                            None,
                            ends_tip,
                        );

                        if is_task {
                            label(ui, tr("Tags"));
                            ui.horizontal(|ui| {
                                let text = ui.visuals().text_color();
                                let items: Vec<(String, egui::Color32, bool)> = all_tags
                                    .iter()
                                    .map(|t| {
                                        (
                                            format!("#{t}"),
                                            text,
                                            c.task.tags.iter().any(|x| x.eq_ignore_ascii_case(t)),
                                        )
                                    })
                                    .collect();
                                if let Some(i) = pick_many(ui, "ctags", tr("No tags"), &items) {
                                    if i == CLEAR {
                                        c.task.tags.clear();
                                    } else {
                                        let tag = &all_tags[i];
                                        if items[i].2 {
                                            c.task.tags.retain(|t| !t.eq_ignore_ascii_case(tag));
                                        } else {
                                            c.task.tags.push(tag.clone());
                                        }
                                    }
                                }
                                if let Some(tag) = add_button(ui, "ctag", tr("New tag")) {
                                    if !c.task.tags.iter().any(|t| t.eq_ignore_ascii_case(&tag)) {
                                        c.task.tags.push(tag);
                                    }
                                }
                            });
                            ui.end_row();

                            label(ui, tr("Due"));
                            ui.horizontal(|ui| {
                                date_field(ui, "cdue", &mut c.due_text, 100.0, look);
                                if ui.small_button(tr("Today")).clicked() {
                                    c.due_text = today.to_string();
                                }
                                if ui
                                    .small_button(tr("That day"))
                                    .on_hover_text(tr("The day of this block"))
                                    .clicked()
                                {
                                    c.due_text = c.ev.start.date().to_string();
                                }
                            });
                            ui.end_row();

                            label(ui, tr("Priority"));
                            egui::ComboBox::from_id_salt("cprio")
                                .selected_text(priority_name(c.task.priority))
                                .show_ui(ui, |ui| {
                                    for v in [0u8, 1, 5, 9] {
                                        ui.selectable_value(
                                            &mut c.task.priority,
                                            v,
                                            priority_name(v),
                                        );
                                    }
                                });
                            ui.end_row();
                        }

                        label(ui, tr("Location"));
                        // a task's place opens as the task editor opens it
                        let (open, provider) = cal_maps
                            .get(&c.ev.calendar)
                            .filter(|_| !is_task)
                            .copied()
                            .unwrap_or((p.open_places_in, p.map_provider));
                        place_field(ui, "create", &mut c.ev.place, open, provider);
                        ui.end_row();

                        label(ui, tr("Notes"));
                        ui.add(
                            egui::TextEdit::multiline(&mut c.ev.notes)
                                .hint_text(tr("Add a note"))
                                .desired_rows(3)
                                .desired_width(f32::INFINITY),
                        );
                        ui.end_row();
                    });
                morph_end(outer_ui, &morph);
                let ui = outer_ui;
                ui.add_space(theme::space::TIGHT);
                crate::controls::button_row(
                    ui,
                    |_| {},
                    |ui| {
                        use crate::controls::{button, Btn};
                        if ui
                            .add(button(ui, Btn::Primary, tr("Save")))
                            .on_hover_text(tr("Enter"))
                            .clicked()
                        {
                            save = true;
                        }
                        if ui
                            .add(button(ui, Btn::Secondary, tr("Cancel")))
                            .on_hover_text(tr("Esc"))
                            .clicked()
                        {
                            cancel = true;
                        }
                    },
                );
                if ui.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Enter)) {
                    save = true;
                }
            });
        if let Some(name) = new_list {
            c.task.list = self.new_list(&name);
            self.commit();
        }
        // a due date that cannot be read keeps the window open
        let due = match c.due_text.trim() {
            "" => None,
            t => match NaiveDate::parse_from_str(t, "%Y-%m-%d") {
                Ok(d) => Some(d),
                Err(_) => {
                    if save && c.kind == CreateKind::Task {
                        self.warn(ctx, tr("The due date should look like 2026-11-30"));
                        save = false;
                    }
                    None
                }
            },
        };
        if to_frame {
            let day = c.ev.start.date();
            let s = (c.ev.start - midnight(day)).num_minutes();
            let e = if c.ev.end.date() == day {
                (c.ev.end - midnight(day)).num_minutes()
            } else {
                24 * 60
            };
            self.open_new_frame(day, s, e, c.ev.calendar, c.ev.title.clone());
            // the frame's fields take over this window, beside the same block
            if let Some(fe) = &mut self.frame_editor {
                fe.from_block = Some((c.ev.clone(), c.anchor_rect));
            }
            // run the pass again at once, so no frame shows without the window
            ctx.request_discard("the block window turned to Frame");
        } else if save {
            let (event, repeat, ends) = (c.ev.clone(), c.repeat, c.ends);
            let r = if c.kind == CreateKind::Task {
                // the block becomes a session of a new task
                self.act(Command::AddTaskBlock {
                    event,
                    task: c.task.clone(),
                    due,
                    repeat,
                    ends,
                })
            } else {
                self.act(Command::AddEvent {
                    event,
                    repeat,
                    ends,
                })
            };
            self.ask_due_of_block(ctx, &r);
            self.tell(ctx, &r);
            self.selected = Some(c.ev.id);
        } else if !cancel {
            self.create = Some(c);
        }
    }
}
