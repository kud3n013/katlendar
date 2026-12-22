//! The frame editor: a frame's hours, days, filters and lists.

use super::*;

impl App {
    /// The frame editor, in a window of its own as the event and task
    /// editors are: name, calendar, colour, hours, weekdays, repeat, end
    /// date, which tasks it takes, and whether it keeps others out.
    pub(super) fn dlg_frame(&mut self, ctx: &egui::Context) {
        let Some(mut ed) = self.frame_editor.take() else {
            return;
        };
        let title = if ed.is_new {
            tr("New frame")
        } else {
            tr("Frame")
        };
        let key = ids::frame_editor().with(ed.frame.id);
        let at = self.editor_spot(ctx, key, ed.from_block.as_ref().map(|b| b.1));
        let mut new_list: Option<String> = None;
        let focus = ed.focus;
        let is_new = ed.is_new;
        let mut back: Option<CreateKind> = None;
        // a frame being made stays in the flyout beside its block (or the
        // centre); only one already made gets a window of its own
        let p = if ed.is_new && ed.from_block.is_some() {
            self.frame_flyout(ctx, &mut ed, &mut new_list, &mut back)
        } else {
            {
                let ed = std::cell::RefCell::new(&mut ed);
                self.edit_window(
                    ctx,
                    "frame_editor",
                    title,
                    at,
                    focus,
                    Offer {
                        delete: !is_new,
                        skip: None,
                        scope: None,
                    },
                    |app| ed.borrow().changed(app.data.frame(ed.borrow().frame.id)),
                    |app, ui| app.frame_form(ui, &mut ed.borrow_mut(), &mut new_list),
                )
            }
        };
        let Pressed {
            save,
            cancel,
            delete,
            ..
        } = p;
        if let Some(name) = new_list {
            // a list added from here is taken by the frame at once
            let id = self.new_list(&name);
            ed.frame.filter.lists.push(id);
            self.commit();
        }
        if let (Some(kind), Some((mut ev, rect))) = (back, ed.from_block.clone()) {
            // back to a task or an event, keeping the name and the calendar
            ev.title = ed.frame.name.clone();
            ev.calendar = ed.frame.calendar;
            self.create = Some(crate::CreateEdit::new(
                ev,
                kind,
                rect,
                self.data.default_list(),
            ));
            // the block window ran earlier in this pass; run it again at once
            ctx.request_discard("the frame window turned back to a block");
            return;
        }
        if save {
            let text = ed.until_text.trim();
            let until = if text.is_empty() {
                None
            } else if let Ok(d) = NaiveDate::parse_from_str(text, "%Y-%m-%d") {
                Some(d)
            } else {
                self.warn(ctx, tr("The end date should look like 2026-12-31"));
                return self.frame_editor = Some(ed);
            };
            let r = self.act(Command::SaveFrame {
                frame: Frame {
                    until,
                    ..ed.frame.clone()
                },
            });
            if r.is_err() {
                self.tell(ctx, &r);
                return self.frame_editor = Some(ed);
            }
        } else if delete {
            self.delete_frame(ctx, ed.frame.id);
        } else if !cancel {
            return self.frame_editor = Some(ed);
        }
        ctx.data_mut(|d| d.remove_temp::<egui::Pos2>(key));
    }

    /// A new frame's in-app flyout: in the very window a drawn block was set
    /// up in, with the Task and Event tabs to go back, else in the centre.
    fn frame_flyout(
        &mut self,
        ctx: &egui::Context,
        ed: &mut crate::FrameEdit,
        new_list: &mut Option<String>,
        back: &mut Option<CreateKind>,
    ) -> Pressed {
        let mut p = Pressed::default();
        let muted = self.pal.muted;
        let win_id = if ed.from_block.is_some() {
            ids::create_popup()
        } else {
            ids::frame_editor()
        };
        let win = egui::Window::new(tr("New frame"))
            .id(win_id)
            .collapsible(false)
            .resizable(false);
        let win = match &ed.from_block {
            Some((_, r)) => win.title_bar(false).fixed_pos(place_beside(
                ctx,
                win_id,
                *r,
                egui::vec2(POPUP_W + 20.0, 400.0),
            )),
            None => win.anchor(Align2::CENTER_CENTER, [0.0, -30.0]),
        };
        let at = |m: i64| {
            chrono::NaiveTime::from_num_seconds_from_midnight_opt(
                (m.clamp(0, 24 * 60 - 1) * 60) as u32,
                0,
            )
            .unwrap_or_default()
        };
        let hours = format!(
            "{} – {}",
            self.data.prefs.fmt_time(at(ed.frame.start_min)),
            self.data.prefs.fmt_time(at(ed.frame.end_min))
        );
        win.show(ctx, |ui| {
            ui.set_width(POPUP_W);
            if ed.from_block.is_some() {
                ui.horizontal(|ui| {
                    let kinds = [CreateKind::Task, CreateKind::Event, CreateKind::Frame];
                    for (kind, r) in kinds.into_iter().zip(crate::controls::segmented(
                        ui,
                        2,
                        &[tr("Task"), tr("Event"), tr("Frame")],
                    )) {
                        let r = if kind == CreateKind::Frame {
                            r.on_hover_text(tr("Reserve this time every week for a kind of work"))
                        } else {
                            r
                        };
                        if r.clicked() && kind != CreateKind::Frame {
                            *back = Some(kind);
                        }
                    }
                    block_kinds_info(ui);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(RichText::new(&hours).size(theme::size::SMALL).color(muted));
                    });
                });
            }
            // the fields fade in and the window grows or shrinks to them
            let mut morph = morph_begin(ui, 2);
            p.save = self.frame_form(&mut morph, ed, new_list);
            morph_end(ui, &morph);
            ui.add_space(theme::space::TIGHT);
            crate::controls::button_row(
                ui,
                |_| {},
                |ui| {
                    use crate::controls::{button, Btn};
                    if ui
                        .add(button(ui, Btn::Primary, tr("Save")))
                        .on_hover_text(tr("Ctrl+Enter"))
                        .clicked()
                    {
                        p.save = true;
                    }
                    if ui
                        .add(button(ui, Btn::Secondary, tr("Cancel")))
                        .on_hover_text(tr("Esc"))
                        .clicked()
                    {
                        p.cancel = true;
                    }
                },
            );
        });
        p
    }

    /// The frame editor's fields; returns whether to save.
    fn frame_form(
        &mut self,
        ui: &mut egui::Ui,
        ed: &mut crate::FrameEdit,
        new_list: &mut Option<String>,
    ) -> bool {
        let muted = self.pal.muted;
        let look = self.pick_look();
        let cal_color = self.data.calendar_color(ed.frame.calendar);
        // every tag in use, plus the ones the frame already asks for
        let mut all_tags: Vec<String> = self
            .data
            .tasks
            .iter()
            .flat_map(|t| t.tags.iter().cloned())
            .collect();
        all_tags.extend(ed.frame.filter.tags.iter().cloned());
        all_tags.sort_by_key(|t| t.to_lowercase());
        all_tags.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
        let lists = self.list_items(false);
        let hour12 = self.data.prefs.hour12;
        let save = editor_title(
            ui,
            &mut ed.frame.name,
            tr("Frame name, e.g. Deep work"),
            &mut ed.focus,
        );
        ui.add_space(theme::space::TIGHT);
        let label = |ui: &mut egui::Ui, t: &str| {
            editor_label(ui, t, muted);
        };
        egui::Grid::new("framegrid")
            .num_columns(2)
            .spacing([12.0, 8.0])
            .show(ui, |ui| {
                label(ui, tr("Calendar"));
                let cname = |id: u64| {
                    self.data
                        .calendar(id)
                        .map(|c| c.name.clone())
                        .unwrap_or_default()
                };
                egui::ComboBox::from_id_salt("fcal")
                    .selected_text(cname(ed.frame.calendar))
                    .show_ui(ui, |ui| {
                        for cal in self.data.calendars.iter().filter(|c| c.is_local()) {
                            let row = format!("{} {}", icons::CIRCLE, cal.name);
                            let on = ed.frame.calendar == cal.id;
                            if crate::controls::pick_look(ui, on, &row, rgb(cal.color)).clicked() {
                                ed.frame.calendar = cal.id;
                            }
                        }
                    });
                ui.end_row();

                label(ui, tr("Colour"));
                color_row(ui, cal_color, &mut ed.frame.color);
                ui.end_row();

                // hours, in 5-minute steps; a frame ends on its own day
                let time = |ui: &mut egui::Ui, m: &mut i64, lo: i64, hi: i64| {
                    super::pickers::time_drag(ui, m, lo, hi, hour12, muted)
                };
                label(ui, tr("Time"));
                ui.horizontal(|ui| {
                    time(ui, &mut ed.frame.start_min, 0, 24 * 60 - 15);
                    if let Some(v) = time_pick(
                        ui,
                        "fstart",
                        ed.frame.start_min,
                        0,
                        24 * 60 - 15,
                        None,
                        hour12,
                    ) {
                        let len = ed.frame.end_min - ed.frame.start_min;
                        ed.frame.start_min = v;
                        ed.frame.end_min = (v + len).min(24 * 60);
                    }
                    ui.label(RichText::new(tr("to")).color(muted));
                    let lo = ed.frame.start_min + 15;
                    time(ui, &mut ed.frame.end_min, lo, 24 * 60);
                    if let Some(v) = time_pick(
                        ui,
                        "fend",
                        ed.frame.end_min,
                        lo,
                        24 * 60,
                        Some(ed.frame.start_min),
                        hour12,
                    ) {
                        ed.frame.end_min = v;
                    }
                });
                ui.end_row();

                label(ui, tr("Days"));
                weekday_chips(ui, &mut ed.frame.days);
                ui.end_row();

                label(ui, tr("Repeat"));
                ui.horizontal(|ui| {
                    ui.label("every");
                    ui.add(
                        egui::DragValue::new(&mut ed.frame.every_weeks)
                            .range(1..=8)
                            .speed(0.05),
                    );
                    ui.label(if ed.frame.every_weeks == 1 {
                        "week"
                    } else {
                        "weeks"
                    });
                    ui.label(
                        RichText::new(format!("from {}", ed.frame.from.format("%b %-d")))
                            .color(muted),
                    );
                });
                ui.end_row();

                label(ui, tr("Until"));
                ui.horizontal(|ui| {
                    date_field(ui, "funtil", &mut ed.until_text, 100.0, look);
                    if !ed.until_text.is_empty() && ui.small_button(tr("Forever")).clicked() {
                        ed.until_text.clear();
                    }
                });
                ui.end_row();

                if !ed.frame.skip.is_empty() {
                    label(ui, tr("Skipped"));
                    ui.horizontal(|ui| {
                        let n = ed.frame.skip.len();
                        ui.label(trf("{} day{}", &[&n, &if n == 1 { "" } else { "s" }]));
                        if ui.small_button(tr("Bring back")).clicked() {
                            ed.frame.skip.clear();
                        }
                    });
                    ui.end_row();
                }
            });

        ui.add_space(theme::space::SNUG);
        ui.horizontal(|ui| {
                    ui.label(RichText::new(tr("Tasks it takes")).strong());
                    crate::guide::info_sized(ui, tr("Which tasks the planner may put into this frame: those of chosen lists, with chosen tags, or up to a length."), crate::guide::page::FRAMES, "Tasks it takes", theme::size::SMALL);
                });
        ui.label(
            RichText::new(tr("With no list and no tags it takes any task."))
                .size(theme::size::SMALL)
                .color(muted),
        );
        ui.add_space(theme::space::HAIR);
        egui::Grid::new("framefilter")
            .num_columns(2)
            .spacing([12.0, 8.0])
            .show(ui, |ui| {
                label(ui, tr("Lists"));
                ui.horizontal(|ui| {
                    let items: Vec<(String, egui::Color32, bool)> = lists
                        .iter()
                        .map(|(id, text, col)| {
                            (text.clone(), *col, ed.frame.filter.lists.contains(id))
                        })
                        .collect();
                    if let Some(i) = pick_many(ui, "flists", tr("No list"), &items) {
                        if i == CLEAR {
                            ed.frame.filter.lists.clear();
                        } else {
                            let id = lists[i].0;
                            if items[i].2 {
                                ed.frame.filter.lists.retain(|l| *l != id);
                            } else {
                                ed.frame.filter.lists.push(id);
                            }
                        }
                    }
                    if let Some(name) = add_button(ui, "flist", tr("New list")) {
                        *new_list = Some(name);
                    }
                });
                ui.end_row();

                label(ui, tr("Tags"));
                ui.horizontal(|ui| {
                    let text = ui.visuals().text_color();
                    let items: Vec<(String, egui::Color32, bool)> = all_tags
                        .iter()
                        .map(|t| {
                            (
                                format!("#{t}"),
                                text,
                                ed.frame
                                    .filter
                                    .tags
                                    .iter()
                                    .any(|x| x.eq_ignore_ascii_case(t)),
                            )
                        })
                        .collect();
                    if let Some(i) = pick_many(ui, "ftags", tr("No tags"), &items) {
                        if i == CLEAR {
                            ed.frame.filter.tags.clear();
                        } else {
                            let tag = &all_tags[i];
                            if items[i].2 {
                                ed.frame
                                    .filter
                                    .tags
                                    .retain(|t| !t.eq_ignore_ascii_case(tag));
                            } else {
                                ed.frame.filter.tags.push(tag.clone());
                            }
                        }
                    }
                    if let Some(tag) = add_button(ui, "ftag", tr("New tag")) {
                        if !ed
                            .frame
                            .filter
                            .tags
                            .iter()
                            .any(|t| t.eq_ignore_ascii_case(&tag))
                        {
                            ed.frame.filter.tags.push(tag);
                        }
                    }
                });
                ui.end_row();

                if ed.frame.filter.tags.len() > 1 {
                    label(ui, tr("Match"));
                    ui.horizontal(|ui| {
                        crate::controls::pick_value(
                            ui,
                            &mut ed.frame.filter.tags_all,
                            false,
                            tr("Any tag"),
                        );
                        crate::controls::pick_value(
                            ui,
                            &mut ed.frame.filter.tags_all,
                            true,
                            tr("All tags"),
                        );
                    });
                    ui.end_row();
                }

                label(ui, tr("Up to"));
                let dur = |d: Option<i64>| {
                    d.map(fmt_duration)
                        .unwrap_or_else(|| tr("Any length").into())
                };
                egui::ComboBox::from_id_salt("fmax")
                    .selected_text(dur(ed.frame.filter.max_min))
                    .show_ui(ui, |ui| {
                        for v in [
                            None,
                            Some(15),
                            Some(30),
                            Some(45),
                            Some(60),
                            Some(90),
                            Some(120),
                            Some(180),
                            Some(240),
                        ] {
                            crate::controls::pick_value(
                                ui,
                                &mut ed.frame.filter.max_min,
                                v,
                                dur(v),
                            );
                        }
                    });
                ui.end_row();
            });
        ui.add_space(theme::space::TIGHT);
        ui.horizontal(|ui| {
            ui.checkbox(&mut ed.frame.exclusive, tr("Keep other tasks out"))
                .on_hover_text(tr("The planner puts no other task here"));
            crate::guide::info_sized(
                ui,
                tr("The planner puts no other task here"),
                crate::guide::page::FRAMES,
                "Keep other tasks out",
                theme::size::SMALL,
            );
        });
        ui.checkbox(&mut ed.frame.enabled, tr("Enabled"));
        save | ui.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Enter))
    }
}
