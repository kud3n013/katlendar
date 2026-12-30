//! Small windows in the middle of the main window: the command bar, the
//! new task bar (Ctrl+T), and the question asked when a deadline is let go
//! in the hours.

use super::*;

/// How wide the command bar and the new task bar are where there is room.
const BAR_W: f32 = 520.0;

/// How far below the top edge they sit: less in a low window.
fn bar_top(ctx: &egui::Context) -> f32 {
    (ctx.content_rect().height() * 0.12).min(90.0)
}

/// A row of the command bar.
#[derive(Clone, Copy)]
enum Found {
    Event(u64),
    Task(u64),
    Command(Cmd),
}

impl App {
    /// Asked when a deadline is let go in the hours: plan a session of the
    /// task there, or move the one it has, or send the deadline back to its
    /// day.
    pub(crate) fn dlg_due_plan(&mut self, ctx: &egui::Context) {
        let Some(plan) = self.due_plan.as_ref() else {
            return;
        };
        let (tid, start, at) = (plan.task, plan.start, plan.at);
        let Some(t) = self.data.task(tid).cloned() else {
            self.due_plan = None;
            return;
        };
        let block = self.block_to_move(tid).and_then(|id| self.data.event(id));
        let from = block.map(|e| e.start);
        let p = self.data.prefs.clone();
        let (muted, warn) = (self.pal.muted, self.pal.danger);
        let (mut go, mut back) = (false, false);
        let today = App::now().date();
        let frame = crate::controls::dialog_frame(&ctx.global_style());
        let modal = egui::Modal::new(ids::due_plan()).frame(frame);
        let resp = modal.show(ctx, |ui| {
            ui.set_width(360.0);
            let title = match from {
                Some(_) => trf("Move “{}” here?", &[&t.title]),
                None => trf("Plan “{}” here?", &[&t.title]),
            };
            crate::controls::dialog_title(ui, title);
            ui.add_space(theme::space::TIGHT);
            ui.label(format!(
                "{}, {}",
                fmt_date(start.date(), today),
                p.fmt_time(start.time())
            ));
            if let Some(from) = from {
                let (day, time) = (fmt_date(from.date(), today), p.fmt_time(from.time()));
                let was = trf("It is planned for {}, {}.", &[&day, &time]);
                ui.label(RichText::new(was).color(muted));
            }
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
                    let yes = match from {
                        Some(_) => tr("Move here"),
                        None => tr("Plan here"),
                    };
                    go = ui
                        .add(button(ui, Btn::Primary, yes))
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
            .anchor(Align2::CENTER_TOP, [0.0, bar_top(ctx)])
            .show(ctx, |ui| {
                ui.set_width(popup_width(ctx, BAR_W));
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

    /// What the command bar lists for the words in it: events and tasks they
    /// name, then commands. Each with its label and what stands at its end.
    fn command_rows(&self, q: &str, now: chrono::NaiveDateTime) -> Vec<(Found, String, String)> {
        const MOST: usize = 6;
        let ql = q.trim().to_lowercase();
        let mut rows = vec![];
        let p = &self.data.prefs;
        for e in self.data.find_events(&ql, now).into_iter().take(MOST) {
            let day = fmt_date(e.start.date(), now.date());
            let when = match e.all_day {
                true => day,
                false => format!("{day}, {}", p.fmt_time(e.start.time())),
            };
            let label = format!("{}  {}", icons::CALENDAR, e.title);
            rows.push((Found::Event(e.id), label, when));
        }
        if !ql.is_empty() {
            let mut tasks: Vec<&Task> = self.data.tasks.iter().collect();
            tasks.retain(|t| t.title.to_lowercase().contains(&ql));
            // open ones first
            tasks.sort_by_key(|t| t.done);
            for t in tasks.into_iter().take(MOST) {
                let label = format!("{}  {}", icons::SQUARE_CHECK, t.title);
                let due = match t.due {
                    _ if t.done => tr("Done").to_string(),
                    Some(d) => trf("Due {}", &[&fmt_date(d, now.date())]),
                    None => String::new(),
                };
                rows.push((Found::Task(t.id), label, due));
            }
        }
        for (cmd, label, _, _) in COMMANDS {
            let label = tr(label);
            if label.to_lowercase().contains(&ql) && !matches!(cmd, Cmd::CommandBar | Cmd::Search) {
                rows.push((
                    Found::Command(*cmd),
                    label.to_string(),
                    self.bind_text(*cmd),
                ));
            }
        }
        rows
    }

    pub(super) fn dlg_command(&mut self, ctx: &egui::Context) {
        let Some(mut q) = self.command_bar.take() else {
            return;
        };
        let mut run: Option<Cmd> = None;
        let mut goto: Option<u64> = None;
        let mut open_task: Option<u64> = None;
        let mut close = false;
        let now = App::now();
        let muted = self.pal.muted;
        let focus = std::mem::take(&mut self.command_focus);
        egui::Window::new("command")
            .id(ids::command())
            .title_bar(false)
            .frame(crate::controls::dialog_frame(&ctx.global_style()))
            .resizable(false)
            .anchor(Align2::CENTER_TOP, [0.0, bar_top(ctx)])
            .show(ctx, |ui| {
                ui.set_width(popup_width(ctx, BAR_W));
                // the arrows choose a row, so the field must not take them
                let (up, down) = ui.input_mut(|i| {
                    let mut hit = |k| i.count_and_consume_key(egui::Modifiers::NONE, k);
                    (hit(egui::Key::ArrowUp), hit(egui::Key::ArrowDown))
                });
                let r = ui.add(
                    egui::TextEdit::singleline(&mut q)
                        .hint_text(tr("Type a command or search events and tasks"))
                        .font(FontId::proportional(theme::size::UI))
                        .desired_width(f32::INFINITY),
                );
                if focus {
                    r.request_focus();
                }
                if focus || r.changed() {
                    self.command_mark = 0;
                }
                let rows = self.command_rows(&q, now);
                let last = rows.len().saturating_sub(1);
                self.command_mark = (self.command_mark + down).min(last).saturating_sub(up);
                let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                egui::ScrollArea::vertical()
                    .max_height((popup_room(ui, 0.0) - bar_top(ctx)).min(380.0))
                    .show(ui, |ui| {
                        // the scroll bar has its own place, beside the times
                        ui.set_width(ui.available_width() - theme::space::INSET);
                        if rows.is_empty() {
                            ui.label(
                                RichText::new(trf("Nothing found for “{}”", &[&q.trim()]))
                                    .size(theme::size::SMALL)
                                    .color(muted),
                            );
                        }
                        for (i, (what, label, side)) in rows.into_iter().enumerate() {
                            let marked = i == self.command_mark;
                            ui.horizontal(|ui| {
                                let row = crate::controls::pick(ui, marked, label);
                                if marked && (up, down) != (0, 0) {
                                    row.scroll_to_me(None);
                                }
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.label(
                                        RichText::new(side).color(muted).size(theme::size::LABEL),
                                    );
                                });
                                if row.clicked() || (enter && marked) {
                                    match what {
                                        Found::Event(id) => goto = Some(id),
                                        Found::Task(id) => open_task = Some(id),
                                        Found::Command(cmd) => run = Some(cmd),
                                    }
                                }
                            });
                        }
                    });
                let nothing = run.is_none() && goto.is_none() && open_task.is_none();
                if r.lost_focus() && !enter && nothing && ui.input(|i| i.pointer.any_click()) {
                    close = true;
                }
            });
        if let Some(c) = run {
            self.run(ctx, c);
        } else if let Some(id) = goto {
            self.bring_in_view(id);
            self.selected = Some(id);
        } else if let Some(t) = open_task {
            self.edit_task(t);
        } else if !close {
            self.command_bar = Some(q);
        }
    }
}
