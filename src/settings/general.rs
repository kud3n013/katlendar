//! Settings › General and Settings › Appearance.

use super::*;
use crate::autostart;

impl App {
    pub(super) fn page_general(&mut self, ui: &mut egui::Ui) {
        let accent = self.pal.accent;
        page_top(
            ui,
            tr("General"),
            tr("How tasks get their dates, how the calendar opens and what it shows"),
        );
        let p = &mut self.data.prefs;
        heading(ui, tr("Tasks"));
        row(
            ui,
            tr("Move task due date"),
            tr("When a task is scheduled after its due date: move the due date, ask, or leave it."),
            |ui| {
                combo(
                    ui,
                    "dm",
                    &mut p.due_move,
                    &[
                        (DueMove::Always, tr("Always").into()),
                        (DueMove::Ask, tr("Ask every time").into()),
                        (DueMove::Never, tr("Never").into()),
                    ],
                );
            },
        );
        row(
            ui,
            tr("Automatically assign due dates"),
            tr("A task put on the calendar gets that day as its due date."),
            |ui| {
                switch(ui, &mut p.auto_due, accent);
            },
        );
        row(
            ui,
            tr("Default block length"),
            tr("How long a task’s block is when the task has no time given."),
            |ui| {
                let opts: Vec<(i64, String)> = [15, 30, 45, 60, 90, 120]
                    .iter()
                    .map(|m| (*m, fmt_duration(*m)))
                    .collect();
                combo(ui, "pd", &mut p.default_task_min, &opts);
            },
        );
        heading(ui, tr("Calendar"));
        row(ui, tr("Time format"), "", |ui| {
            combo(
                ui,
                "tf",
                &mut p.hour12,
                &[
                    (false, tr("24 hours").into()),
                    (true, tr("12 hours (AM/PM)").into()),
                ],
            );
        });
        row(ui, tr("First day of the week"), "", |ui| {
            let names = [
                tr("Sunday"),
                tr("Monday"),
                tr("Tuesday"),
                tr("Wednesday"),
                tr("Thursday"),
                tr("Friday"),
                tr("Saturday"),
            ];
            let opts: Vec<(u8, String)> = names
                .iter()
                .enumerate()
                .map(|(i, n)| (i as u8, n.to_string()))
                .collect();
            combo(ui, "fd", &mut p.first_day, &opts);
        });
        row(ui, tr("Initial calendar view"), "", |ui| {
            // None stands for the view last used
            let mut opts: Vec<(Option<View>, String)> = vec![(None, tr("Last used").into())];
            opts.extend(View::all().into_iter().map(|v| (Some(v), v.label())));
            let mut pick = (!p.start_last_view).then_some(p.initial_view);
            combo(ui, "iv", &mut pick, &opts);
            p.start_last_view = pick.is_none();
            if let Some(v) = pick {
                p.initial_view = v;
            }
        });
        row(
            ui,
            tr("Limit events per day"),
            tr("How many events a day shows in the month view before “+ more”."),
            |ui| {
                let opts: Vec<(usize, String)> = (2..=20).map(|n| (n, n.to_string())).collect();
                combo(ui, "dx", &mut p.day_max_events, &opts);
            },
        );
        heading(ui, tr("Time grid"));
        let snapshot = p.clone();
        row(ui, tr("Time grid start"), "", |ui| {
            let opts: Vec<(i64, String)> = (0..24).map(|h| (h, hour_label(&snapshot, h))).collect();
            combo(ui, "gs", &mut p.grid_start_h, &opts);
        });
        row(ui, tr("Time grid end"), "", |ui| {
            let opts: Vec<(i64, String)> =
                (1..=24).map(|h| (h, hour_label(&snapshot, h))).collect();
            combo(ui, "ge", &mut p.grid_end_h, &opts);
        });
        if p.grid_end_h <= p.grid_start_h {
            p.grid_end_h = p.grid_start_h + 1;
        }
        row(ui, tr("Time display resolution"), "", |ui| {
            let before = p.slot_min;
            let opts: Vec<(i64, String)> = SLOT_CHOICES
                .iter()
                .map(|m| (*m, fmt_duration(*m)))
                .collect();
            combo(ui, "sl", &mut p.slot_min, &opts);
            if p.slot_min != before {
                p.hour_height_px = None;
            }
        });
        row(ui, tr("Time dragging resolution"), "", |ui| {
            let opts: Vec<(i64, String)> = SNAP_CHOICES
                .iter()
                .map(|m| (*m, fmt_duration(*m)))
                .collect();
            combo(ui, "sn", &mut p.snap_min, &opts);
        });
        heading(ui, tr("Display"));
        row(ui, tr("Show weekends"), "", |ui| {
            switch(ui, &mut p.weekends_visible, accent);
        });
        row(ui, tr("Dim past events"), "", |ui| {
            switch(ui, &mut p.dim_past, accent);
        });
        row(
            ui,
            tr("Show completed tasks"),
            tr("On the calendar."),
            |ui| {
                switch(ui, &mut p.show_completed_tasks, accent);
            },
        );
        row(
            ui,
            tr("Show scheduled tasks in the list"),
            tr("A task put on the calendar stays in its list, marked scheduled. Off, it leaves the list until its sessions are gone."),
            |ui| {
                switch(ui, &mut p.show_scheduled_tasks, accent);
            },
        );
        row(ui, tr("Due dates on the calendar"), "", |ui| {
            switch(ui, &mut p.due_on_calendar, accent);
        });
        heading(ui, tr("Behaviour"));
        row(ui, tr("Undo grace period"), "", |ui| {
            let opts: Vec<(u32, String)> = UNDO_CHOICES
                .iter()
                .map(|s| {
                    (
                        *s,
                        if *s == 0 {
                            tr("Disabled").into()
                        } else {
                            trn(*s, "1 second", "{} seconds", &[&s])
                        },
                    )
                })
                .collect();
            combo(ui, "ug", &mut p.undo_grace_s, &opts);
        });
        row(ui, tr("Close to tray"), tr("Closing the window keeps Katlendar running in the system tray; quit from the tray icon’s menu. Where there is no tray, closing quits."), |ui| {
            switch(ui, &mut p.close_to_tray, accent);
        });
        self.start_at_login(ui);
    }

    /// The entry the system keeps is the setting, so it is read each time:
    /// it can be switched off in the system's own settings too.
    fn start_at_login(&mut self, ui: &mut egui::Ui) {
        // a picture shows the made-up data, not this computer
        let real = self.shot.is_none();
        let accent = self.pal.accent;
        let (mut on, mut drawn) = (false, false);
        let mut asked = None;
        row(
            ui,
            tr("Start at login"),
            tr("Katlendar starts in the system tray when you log in, so reminders come without opening it. Where there is no tray, its window opens."),
            |ui| {
                drawn = true;
                on = real && autostart::is_on(crate::APP_ID);
                if switch(ui, &mut on, accent).changed() && real {
                    asked = Some(on);
                }
            },
        );
        if let Some(on) = asked {
            if let Err(e) = autostart::set(crate::APP_ID, on) {
                let text = trf("Start at login could not be changed: {}", &[&e]);
                self.say_later(&ui.ctx().clone(), text);
            }
        }
        // the entry does nothing by itself there, so say what does
        if drawn && on && autostart::may_be_ignored() {
            if let Some(command) = autostart::command() {
                let text = trf(
                    "Your desktop may not start programs by itself. If Katlendar is not there after you log in, have your window manager run: {}",
                    &[&command],
                );
                let text = RichText::new(text)
                    .size(theme::size::LABEL)
                    .color(self.pal.muted);
                ui.add(egui::Label::new(text).wrap());
            }
        }
    }

    pub(super) fn page_appearance(&mut self, ui: &mut egui::Ui) {
        page_top(
            ui,
            tr("Appearance"),
            tr("Theme, accent colour and where the task panel sits"),
        );
        let p = &mut self.data.prefs;
        row(ui, tr("Theme"), "", |ui| {
            combo(
                ui,
                "th",
                &mut p.theme,
                &[
                    (Theme::System, tr("System").into()),
                    (Theme::Light, tr("Light").into()),
                    (Theme::Dark, tr("Dark").into()),
                ],
            );
        });
        row(
            ui,
            tr("Task panel position"),
            tr("Which side of the window the task panel sits on."),
            |ui| {
                combo(
                    ui,
                    "ps",
                    &mut p.sidebar_side,
                    &[
                        (PanelSide::Left, tr("Left").into()),
                        (PanelSide::Right, tr("Right").into()),
                    ],
                );
            },
        );
        let names = self.font_names.get_or_insert_with(crate::fonts::families);
        row(
            ui,
            tr("Font"),
            tr("For all text. Emoji always use the system’s emoji font."),
            |ui| {
                let cw = ui
                    .data(|d| d.get_temp::<f32>(ids::control_w()))
                    .unwrap_or(CONTROL_W);
                let shown = if p.font.is_empty() {
                    tr("System default").to_string()
                } else {
                    p.font.clone()
                };
                egui::ComboBox::from_id_salt("font")
                    .width(cw)
                    .height(320.0)
                    .selected_text(shown)
                    .show_ui(ui, |ui| {
                        crate::controls::pick_value(
                            ui,
                            &mut p.font,
                            String::new(),
                            tr("System default"),
                        );
                        ui.separator();
                        for n in names.iter() {
                            crate::controls::pick_value(ui, &mut p.font, n.clone(), n);
                        }
                    });
            },
        );
        row(
            ui,
            tr("Size"),
            tr("How large text and everything else is drawn."),
            |ui| {
                let sizes: Vec<(u32, String)> = [80u32, 90, 100, 110, 125, 150, 175, 200]
                    .iter()
                    .map(|s| (*s, trf("{}%", &[&s])))
                    .collect();
                let mut pct = (p.ui_scale * 100.0).round() as u32;
                combo(ui, "sz", &mut pct, &sizes);
                p.ui_scale = pct as f32 / 100.0;
            },
        );
        row(ui, tr("Main colour"), tr("For buttons, switches and marks, and for a block that takes no other colour. Where blocks take their colours from is set under Colours."), |ui| {
            crate::dialogs::swatches(ui, MAIN_COLOR, tr("Default"), &mut p.main_color);
        });
        let accent = self.pal.accent;
        row(ui, tr("Animations"), tr("Sliding pages, gliding blocks, the zoom and fades. Off, everything changes at once."), |ui| {
            switch(ui, &mut p.animations, accent);
        });
    }
}
