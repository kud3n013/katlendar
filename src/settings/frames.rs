//! Settings › Frames: the list of frames and what each one lets in.

use super::*;

impl App {
    /// Frames: how the planner uses them, then the frames themselves.
    pub(super) fn page_frames(&mut self, ui: &mut egui::Ui) {
        let accent = self.pal.accent;
        page_top(ui, tr("Frames"), tr("Frames are blocks of time set aside for certain kinds of work. \u{201c}Plan my tasks\u{201d} puts each task into the frames whose filter it matches."));
        let searching = finding(ui);
        let p = &mut self.data.prefs;
        row(
            ui,
            tr("Plan into frames"),
            tr("Put tasks into the frames whose filter they match."),
            |ui| {
                switch(ui, &mut p.use_frames, accent);
            },
        );
        row(
            ui,
            tr("When no frame fits"),
            tr("What happens to a task that no frame takes."),
            |ui| {
                combo(
                    ui,
                    "po",
                    &mut p.plan_outside_frames,
                    &[
                        (true, tr("Plan in working hours").into()),
                        (false, tr("Leave unplanned").into()),
                    ],
                );
            },
        );
        row(
            ui,
            tr("When today’s frames are full"),
            tr("Where a task goes once its frames have no room left today."),
            |ui| {
                combo(
                    ui,
                    "ff",
                    &mut p.frame_full,
                    &[
                        (FrameFull::NextFrame, tr("Next matching frame").into()),
                        (FrameFull::Now, tr("Free time now").into()),
                    ],
                );
            },
        );
        row(
            ui,
            tr("Frame time goes first to"),
            tr("Which tasks get a frame when there is not room for all of them."),
            |ui| {
                combo(
                    ui,
                    "fp",
                    &mut p.frame_first,
                    &[
                        (FrameFirst::Priority, tr("High priority").into()),
                        (FrameFirst::Tags, tr("Tasks with chosen tags").into()),
                        (FrameFirst::Due, tr("Earliest due date").into()),
                    ],
                );
            },
        );
        if p.frame_first == FrameFirst::Tags {
            row(
                ui,
                tr("Chosen tags"),
                tr("Separated by spaces; # is optional."),
                |ui| {
                    let id = ids::frame_tags();
                    let mut text = ui
                        .data(|d| d.get_temp::<String>(id))
                        .unwrap_or_else(|| p.frame_first_tags.join(" "));
                    let cw = ui
                        .data(|d| d.get_temp::<f32>(ids::control_w()))
                        .unwrap_or(CONTROL_W);
                    if ui
                        .add(
                            egui::TextEdit::singleline(&mut text)
                                .hint_text("deep-work admin")
                                .desired_width(cw),
                        )
                        .changed()
                    {
                        p.frame_first_tags = text
                            .split_whitespace()
                            .map(|t| t.trim_start_matches('#').to_string())
                            .filter(|t| !t.is_empty())
                            .collect();
                    }
                    ui.data_mut(|d| d.insert_temp(id, text));
                },
            );
        }
        gap(ui);
        if searching {
            let names: Vec<&str> = self.data.frames.iter().map(|f| f.name.as_str()).collect();
            page_result(
                ui,
                Page::Frames,
                tr("Frames"),
                tr("Blocks of time set aside for certain kinds of work"),
                &[&["time block", "deep work"][..], &names].concat(),
            );
            return;
        }
        self.frame_list(ui);
    }

    /// Every frame on one line: colour, name, when, what it takes; edit or switch off.
    fn frame_list(&mut self, ui: &mut egui::Ui) {
        let (muted, side, text, accent) = (
            self.pal.muted,
            self.pal.side,
            self.pal.text,
            self.pal.accent,
        );
        ui.add_space(theme::space::SECTION);
        ui.horizontal(|ui| {
            section_name(ui, tr("Your frames"));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let b = add_button(ui, tr("New frame…"));
                if ui.add(b).clicked() {
                    let cal = self.data.first_own_calendar();
                    self.open_new_frame(
                        App::now().date(),
                        9 * 60,
                        11 * 60,
                        cal,
                        String::new(),
                        None,
                    );
                    self.show_frame_editor(ui.ctx());
                }
            });
        });
        ui.add_space(theme::space::SNUG);
        if self.data.frames.is_empty() {
            nothing_here(ui, tr("No frames yet. Make one here, from the + menu, or by right-clicking the calendar."));
            return;
        }
        let p = self.data.prefs.clone();
        let mut edit: Option<u64> = None;
        let lines: Vec<(String, String)> = self
            .data
            .frames
            .iter()
            .map(|f| {
                let t = |m: i64| {
                    p.fmt_time(
                        chrono::NaiveTime::from_hms_opt((m / 60 % 24) as u32, (m % 60) as u32, 0)
                            .unwrap_or_default(),
                    )
                };
                let end = if f.end_min >= 24 * 60 {
                    "24:00".to_string()
                } else {
                    t(f.end_min)
                };
                let mut when = format!("{}, {} – {}", days_label(f.days), t(f.start_min), end);
                if f.every_weeks > 1 {
                    when += &trf(", every {} weeks", &[&f.every_weeks]);
                }
                (when, self.filter_summary(&f.filter, f.exclusive))
            })
            .collect();
        for (i, (when, what)) in lines.into_iter().enumerate() {
            let f = &self.data.frames[i];
            let (id, name, color) = (f.id, f.name.clone(), rgb(self.data.frame_color(f)));
            let f = &mut self.data.frames[i];
            // the buttons first, so the text is cut short rather than run under them
            ui.allocate_ui_with_layout(
                vec2(ui.available_width(), ROW2_H),
                Layout::right_to_left(Align::Center),
                |ui| {
                    let on = switch(ui, &mut f.enabled, accent).on_hover_text(if f.enabled {
                        tr("On: the planner uses it")
                    } else {
                        tr("Off: the planner skips it")
                    });
                    // its editor may be open too, and saves what it holds
                    if let Some(ed) = self
                        .frame_editor
                        .as_mut()
                        .filter(|ed| on.changed() && ed.frame.id == id)
                    {
                        ed.frame.enabled = f.enabled;
                    }
                    let b = controls::compact(
                        ui,
                        Btn::Secondary,
                        format!("{} {}", icons::PEN, tr("Edit…")),
                    );
                    if ui.add(b).clicked() {
                        edit = Some(id);
                    }
                    ui.add_space(theme::space::SNUG);
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::hover());
                        ui.painter().circle_filled(
                            r.center(),
                            8.0,
                            if f.enabled {
                                color
                            } else {
                                mix(side, color, 0.35)
                            },
                        );
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = theme::space::HAIR;
                            let c = if f.enabled { text } else { muted };
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&name).size(theme::size::UI).color(c),
                                )
                                .truncate(),
                            );
                            ui.add(
                                egui::Label::new(
                                    RichText::new(trf("{}  ·  {}", &[&when, &what]))
                                        .size(theme::size::LABEL)
                                        .color(muted),
                                )
                                .truncate(),
                            );
                        });
                    });
                },
            );
        }
        if let Some(id) = edit {
            self.edit_frame(id);
            self.show_frame_editor(ui.ctx());
        }
    }

    /// The editor's own window stands over the settings. Where the system
    /// can't open one, both are drawn in the main window and the settings
    /// would hide it, so they close.
    fn show_frame_editor(&mut self, ctx: &egui::Context) {
        if ctx.embed_viewports() || !self.own_windows {
            self.show_prefs = false;
        }
    }

    fn filter_summary(&self, f: &FrameFilter, exclusive: bool) -> String {
        let mut parts: Vec<String> = vec![];
        // lists and tags: one of them is enough unless both are asked for
        let mut what: Vec<String> = vec![];
        if !f.lists.is_empty() {
            let names: Vec<String> = f
                .lists
                .iter()
                .map(|id| {
                    if *id == 0 {
                        self.data.prefs.inbox_name()
                    } else {
                        self.data
                            .lists
                            .iter()
                            .find(|l| l.id == *id)
                            .map(|l| l.name.clone())
                            .unwrap_or_else(|| "?".into())
                    }
                })
                .collect();
            what.push(names.join(", "));
        }
        if !f.tags.is_empty() {
            let tags: Vec<String> = f.tags.iter().map(|t| format!("#{t}")).collect();
            what.push(tags.join(if f.tags_all { " + " } else { tr(" or ") }));
        }
        if !what.is_empty() {
            parts.push(what.join(tr(" and ")));
        }
        if let Some(m) = f.max_min {
            parts.push(trf("up to {}", &[&fmt_duration(m)]));
        }
        if parts.is_empty() {
            return tr("any task").into();
        }
        let mut s = parts.join(", ");
        if exclusive {
            s += tr(", nothing else");
        }
        s
    }
}
