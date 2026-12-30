//! The new block window: its Event tab and Task tab side by side.

use super::event_form::event_times;
use super::pickers::due_field;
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
        let asking = c.asking && c.typed();
        let mut new_list: Option<String> = None;
        let all_tags = self.all_tags(&c.task.tags);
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
            "Priority", "Location",
        ];
        let w = popup_width(ctx, POPUP_W + label_growth(ctx, &names));
        let pos = place_beside(
            ctx,
            ids::create_popup(),
            c.anchor_rect,
            egui::vec2(w + 2.0 * EDITOR_MARGIN, 400.0),
        );
        let cal_color = self.data.calendar_color(c.ev.calendar);
        let today = App::now().date();
        egui::Window::new("create")
            .id(ids::create_popup())
            .title_bar(false)
            .resizable(false)
            .fixed_pos(pos)
            .frame(crate::controls::dialog_frame(&ctx.global_style()))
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
                            RichText::new(fmt_date(c.ev.start.date(), today))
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
                save |= editor_title(ui, &mut c.ev.title, hint, &mut c.focus);
                // the fields below change with the kind: they fade in and the
                // window grows or shrinks to them
                popup_fields(ui, asking, |outer_ui| {
                    let mut morph = morph_begin(outer_ui, c.kind as u8);
                    let ui = &mut morph;
                    let label = |ui: &mut egui::Ui, t: &str| editor_label(ui, t, muted);
                    editor_grid(ui, "creategrid", |ui| {
                        // a task leads with its list, where an event has its calendar,
                        // and takes its colour from it, as in the task editor
                        if is_task {
                            label(ui, tr("List"));
                            let items = self.list_items(true);
                            new_list = list_pick(ui, "clist", &items, &mut c.task.list);
                            ui.end_row();

                            label(ui, tr("Colour"));
                            let base = self.data.color_of_list(c.task.list);
                            swatches(ui, base, tr("List colour"), &mut c.ev.color);
                            ui.end_row();
                        } else {
                            // every calendar that takes changes, one's own and synced ones
                            label(ui, tr("Calendar"));
                            calendar_pick(
                                ui,
                                "ccal",
                                self.data.calendars.iter().filter(|c| c.writable()),
                                self.data.calendar(c.ev.calendar),
                                &mut c.ev.calendar,
                            );
                            ui.end_row();

                            label(ui, tr("Colour"));
                            color_row(ui, cal_color, &mut c.ev.color);
                            ui.end_row();
                        }

                        label(ui, tr("Time"));
                        event_times(ui, "c", &mut c.ev, p.hour12, muted);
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
                            tag_pick(ui, "ctags", &all_tags, &mut c.task.tags);
                            ui.end_row();

                            label(ui, tr("Due"));
                            due_field(ui, "cdue", &mut c.due_text, look);
                            ui.end_row();

                            label(ui, tr("Priority"));
                            priority_pick(ui, "cprio", &mut c.task.priority);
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
                    });
                    save |= editor_notes(ui, &mut c.ev.notes, tr("Notes"), &mut false);
                    if is_task {
                        subtask_row(ui, &mut c.ev.notes, tr("Notes"), muted);
                    }
                    morph_end(outer_ui, &morph);
                });
                ui.add_space(theme::space::TIGHT);
                let pressed = editor_buttons(ui, Offer::default(), asking);
                save |= pressed.save;
                cancel = pressed.discard || (pressed.cancel && !c.typed());
                c.asking = (asking || pressed.cancel) && !pressed.keep;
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
            // the frame's fields take over this window, beside the same block
            let block = Some((c.ev.clone(), c.anchor_rect));
            self.open_new_frame(day, s, e, c.ev.calendar, c.ev.title.clone(), block);
            let opened = |f: &crate::FrameEdit| f.from_block.is_some();
            if !self.frame_editor.as_ref().is_some_and(opened) {
                // another editor asks about its changes first
                self.create = Some(c);
                return;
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
