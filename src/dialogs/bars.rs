//! Small windows in the middle of the main window: the command bar, the
//! new task bar (Ctrl+T), and the question asked when a deadline is let go
//! in the hours.

use super::*;

impl App {
    /// Asked when a deadline is let go in the hours: plan a session of the
    /// task there, or send the deadline back to its day.
    pub(super) fn dlg_due_plan(&mut self, ctx: &egui::Context) {
        let Some(plan) = self.due_plan.as_ref() else {
            return;
        };
        let (tid, start, at) = (plan.task, plan.start, plan.at);
        let Some(t) = self.data.task(tid).cloned() else {
            self.due_plan = None;
            return;
        };
        let p = self.data.prefs.clone();
        let (muted, warn) = (self.pal.muted, self.pal.danger);
        let (mut go, mut back) = (false, false);
        let today = App::now().date();
        let frame = crate::controls::dialog_frame(&ctx.global_style());
        let modal = egui::Modal::new(ids::due_plan()).frame(frame);
        let resp = modal.show(ctx, |ui| {
            ui.set_width(360.0);
            crate::controls::dialog_title(ui, trf("Plan “{}” here?", &[&t.title]));
            ui.add_space(theme::space::TIGHT);
            ui.label(format!(
                "{}, {}",
                fmt_date(start.date(), today),
                p.fmt_time(start.time())
            ));
            if let Some(due) = t.due {
                ui.label(
                    RichText::new(trf("Its deadline stays on {}.", &[&fmt_date(due, today)]))
                        .color(muted),
                );
                if start.date() > due {
                    ui.label(RichText::new(tr("This is after the deadline.")).color(warn));
                }
            }
            ui.add_space(theme::space::ITEM);
            crate::controls::button_row(
                ui,
                |_| {},
                |ui| {
                    use crate::controls::{button, Btn};
                    go = ui
                        .add(button(ui, Btn::Primary, tr("Plan here")))
                        .on_hover_text(tr("Enter"))
                        .clicked();
                    back = ui
                        .add(button(ui, Btn::Secondary, tr("Cancel")))
                        .on_hover_text(tr("Esc"))
                        .clicked();
                },
            );
            if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                go = true;
            }
        });
        if go {
            self.due_plan = None;
            self.schedule_task(ctx, tid, start);
        } else if back || resp.should_close() {
            // the deadline flies back to its day
            self.due_plan = None;
            self.due_chips.from = Some((tid, at));
        }
    }

    /// Ctrl+T: a bar in the middle, like the command bar, for a new task.
    pub(super) fn dlg_new_task(&mut self, ctx: &egui::Context) {
        if !self.new_task_open {
            return;
        }
        let muted = self.pal.muted;
        let focus = std::mem::take(&mut self.new_task_focus);
        let list_name = match self.data.lists.iter().find(|l| l.id == self.new_task_list) {
            Some(l) => self.data.list_title(l.id),
            None => {
                self.new_task_list = 0;
                "your Inbox".to_string()
            }
        };
        let mut close = false;
        let hint = self.data.prefs.quick.tokens().hint();
        let accent = self.pal.accent_text;
        egui::Window::new("newtask")
            .id(ids::new_task())
            .title_bar(false)
            .frame(crate::controls::dialog_frame(&ctx.global_style()))
            .resizable(false)
            .anchor(Align2::CENTER_TOP, [0.0, 90.0])
            .show(ctx, |ui| {
                ui.set_width(520.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(icons::SQUARE_CHECK).size(theme::size::UI).color(muted));
                    let r = ui.add(
                        egui::TextEdit::singleline(&mut self.new_task_text)
                            .hint_text(hint)
                            .font(FontId::proportional(theme::size::UI))
                            .desired_width(ui.available_width() - 24.0),
                    );
                    crate::guide::info(
                        ui,
                        tr("Type the task and its details in one line: a date or time, #tags, !priority, >list and a length such as 30m. A time puts it straight on the calendar. The marks are set under Settings, Quick add."),
                        crate::guide::page::QUICK_ADD,
                        "",
                    );
                    if focus {
                        r.request_focus();
                    }
                    if r.lost_focus() {
                        if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                            let t = std::mem::take(&mut self.new_task_text);
                            if !t.trim().is_empty() {
                                self.add_task(ctx, &t, self.new_task_list);
                                close = true;
                            }
                        } else if ui.input(|i| i.pointer.any_click()) {
                            close = true;
                        }
                    }
                });
                // what the typed text will become, read live
                let now = chrono::Local::now().naive_local();
                let q = parse_quick(&self.new_task_text, now.date(), &self.data.prefs.quick);
                let chips = q.chips(now, self.data.prefs.hour12);
                if !chips.is_empty() {
                    ui.label(RichText::new(chips.join("   ")).size(theme::size::LABEL).color(accent));
                }
                let lead = if q.start(now).is_some() {
                    trf("Enter puts it on the calendar and in {}  ·  Esc closes", &[&list_name])
                } else {
                    trf("Enter adds the task to {}  ·  Esc closes", &[&list_name])
                };
                ui.label(RichText::new(lead).size(theme::size::SMALL).color(muted));
            });
        if close {
            self.new_task_open = false;
        }
    }

    pub(super) fn dlg_command(&mut self, ctx: &egui::Context) {
        let Some(mut q) = self.command_bar.take() else {
            return;
        };
        let mut run: Option<Cmd> = None;
        let mut goto: Option<(u64, NaiveDate)> = None;
        let mut open_task: Option<u64> = None;
        let mut close = false;
        let today = App::now().date();
        let muted = self.pal.muted;
        let focus = std::mem::take(&mut self.command_focus);
        egui::Window::new("command")
            .id(ids::command())
            .title_bar(false)
            .frame(crate::controls::dialog_frame(&ctx.global_style()))
            .resizable(false)
            .anchor(Align2::CENTER_TOP, [0.0, 90.0])
            .show(ctx, |ui| {
                ui.set_width(520.0);
                let r = ui.add(
                    egui::TextEdit::singleline(&mut q)
                        .hint_text(tr("Type a command or search events and tasks"))
                        .font(FontId::proportional(theme::size::UI))
                        .desired_width(f32::INFINITY),
                );
                if focus {
                    r.request_focus();
                }
                let ql = q.to_lowercase();
                let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                let mut first = true;
                egui::ScrollArea::vertical()
                    .max_height(380.0)
                    .show(ui, |ui| {
                        if !ql.is_empty() {
                            for e in self
                                .data
                                .events
                                .iter()
                                .filter(|e| e.title.to_lowercase().contains(&ql))
                                .take(6)
                            {
                                let label = format!(
                                    "{}  {}   —   {}",
                                    icons::CALENDAR,
                                    e.title,
                                    fmt_date(e.start.date(), today)
                                );
                                if crate::controls::pick(ui, false, label).clicked()
                                    || (enter && first)
                                {
                                    goto = Some((e.id, e.start.date()));
                                }
                                first = false;
                            }
                            for t in self
                                .data
                                .tasks
                                .iter()
                                .filter(|t| t.title.to_lowercase().contains(&ql))
                                .take(6)
                            {
                                if crate::controls::pick(
                                    ui,
                                    false,
                                    format!("{}  {}", icons::SQUARE_CHECK, t.title),
                                )
                                .clicked()
                                    || (enter && first)
                                {
                                    open_task = Some(t.id);
                                }
                                first = false;
                            }
                        }
                        for (cmd, label, _, _) in COMMANDS
                            .iter()
                            .map(|c| (&c.0, tr(c.1), c.2, c.3))
                            .filter(|c| c.1.to_lowercase().contains(&ql))
                        {
                            if matches!(cmd, Cmd::CommandBar | Cmd::Search) {
                                continue;
                            }
                            let keys = &self.bind_text(*cmd);
                            ui.horizontal(|ui| {
                                let clicked = crate::controls::pick(ui, false, label).clicked();
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.label(
                                        RichText::new(keys).color(muted).size(theme::size::LABEL),
                                    );
                                });
                                if clicked || (enter && first) {
                                    run = Some(*cmd);
                                }
                            });
                            first = false;
                        }
                    });
                let nothing = run.is_none() && goto.is_none() && open_task.is_none();
                if r.lost_focus() && !enter && nothing && ui.input(|i| i.pointer.any_click()) {
                    close = true;
                }
            });
        if let Some(c) = run {
            self.run(ctx, c);
        } else if let Some((id, d)) = goto {
            self.anchor = d;
            self.selected = Some(id);
        } else if let Some(t) = open_task {
            self.edit_task(t);
        } else if !close {
            self.command_bar = Some(q);
        }
    }
}
