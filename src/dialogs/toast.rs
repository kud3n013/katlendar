//! The message at the bottom of the window, with its undo button.

use super::*;
use crate::AskDue;

impl App {
    pub fn dlg_toast_public(&mut self, ctx: &egui::Context) {
        self.dlg_toast(ctx);
    }

    /// The message in a window other than the main one, if it was made
    /// there; `lift` keeps it above what is at that window's foot.
    pub fn toast_in_window(&mut self, ctx: &egui::Context, lift: f32) {
        let here = ctx.viewport_id();
        if let Some(t) = self.toast.as_mut().filter(|t| t.at == here) {
            t.drawn = true;
            self.draw_toast(ctx, lift);
        }
    }

    /// The message in the main window, drawn after the other windows: its
    /// own ones, and those whose window is not there.
    pub(super) fn dlg_toast(&mut self, ctx: &egui::Context) {
        if let Some(t) = &mut self.toast {
            if !std::mem::take(&mut t.drawn) {
                self.draw_toast(ctx, 0.0);
            }
        }
    }

    /// Does what a due-date question asked about, or keeps the date. A date
    /// that is kept is the person's own from then on.
    pub(super) fn answer_due(&mut self, ask: AskDue, yes: bool) {
        // part of the undo step that led to the question, not one of its own
        self.same_step();
        match ask {
            AskDue::Move { task, day } if yes => self.data.move_due_along(task, day),
            AskDue::Move { task, .. } | AskDue::Remove { task } => {
                let due = self.data.task(task).and_then(|t| t.due).filter(|_| !yes);
                let _ = self.data.run(Command::SetDue { task, due }, Self::now());
            }
        }
        self.commit();
    }

    fn draw_toast(&mut self, ctx: &egui::Context, lift: f32) {
        let now = ctx.input(|i| i.time);
        let Some(t) = &mut self.toast else { return };
        // its time runs from when it is first seen: one made while the window
        // was hidden (a CLI or MCP command) shows in full once it is shown
        if t.born < 0.0 {
            t.born = now;
            t.until = now + t.life;
        }
        let paused = t.paused_at.take();
        if let Some(at) = paused {
            let pause = now - at;
            t.until += pause;
            t.born += pause;
        }
        if now > t.until {
            self.toast = None;
            return;
        }
        let warn = t.warn;
        // the countdown line runs smoothly, so it repaints often
        ctx.request_repaint_after(std::time::Duration::from_millis(33));
        let (text, undo, ask_due) = (t.text.clone(), t.undo, t.ask_due);
        let show = t.show;
        let (born, until) = (t.born, t.until);
        // fades and rises in, fades out
        let a_in = (((now - born) as f32) / motion::NORMAL.secs()).clamp(0.0, 1.0);
        let a_out = (((until - now) as f32) / motion::NORMAL.secs()).clamp(0.0, 1.0);
        // Hovering during a fade must not freeze a half-visible question.
        let alpha = if paused.is_some() {
            1.0
        } else {
            a_in.min(a_out)
        };
        if alpha < 1.0 {
            ctx.request_repaint();
        }
        let (mut do_undo, mut do_it, mut keep) = (false, false, false);
        let mut do_show = false;
        // a warning wears a bright orange edge and sign, so it is not missed
        let mut bar = crate::controls::bar_frame(&ctx.global_style());
        if warn {
            bar.stroke = Stroke::new(theme::stroke::FOCUS, theme::warning(self.pal.dark));
        }
        let warning = theme::warning(self.pal.dark);
        let accent = self.pal.accent;
        let left = (((until - now) / (until - born).max(0.001)) as f32).clamp(0.0, 1.0);
        // in the main window it is in the middle of the calendar, clear of the
        // task panel's tools
        let mid = match ctx.viewport_id() {
            egui::ViewportId::ROOT => self
                .calendar_at
                .map_or(0.0, |r| r.center().x - ctx.content_rect().center().x),
            _ => 0.0,
        };
        let area = egui::Area::new(ids::toast())
            .anchor(
                Align2::CENTER_BOTTOM,
                [mid, -24.0 - lift + (1.0 - a_in) * 16.0],
            )
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                ui.set_opacity(alpha);
                let frame = bar.show(ui, |ui| {
                    let contents = |ui: &mut egui::Ui| {
                        if warn {
                            ui.label(
                                RichText::new(icons::ALERT)
                                    .size(theme::size::UI)
                                    .color(warning),
                            );
                        }
                        ui.label(RichText::new(text).size(theme::size::BODY));
                        if show.is_some()
                            && ui
                                .add(crate::controls::compact(
                                    ui,
                                    crate::controls::Btn::Secondary,
                                    tr("Show"),
                                ))
                                .clicked()
                        {
                            do_show = true;
                        }
                        if undo
                            && ui
                                .add(crate::controls::compact(
                                    ui,
                                    crate::controls::Btn::Secondary,
                                    tr("Undo"),
                                ))
                                .clicked()
                        {
                            do_undo = true;
                        }
                        if let Some(ask) = ask_due {
                            let it = match ask {
                                AskDue::Move { .. } => tr("Move due date"),
                                AskDue::Remove { .. } => tr("Remove due date"),
                            };
                            if ui
                                .add(crate::controls::compact(
                                    ui,
                                    crate::controls::Btn::Secondary,
                                    it,
                                ))
                                .clicked()
                            {
                                do_it = true;
                            }
                            if ui
                                .add(crate::controls::compact(
                                    ui,
                                    crate::controls::Btn::Secondary,
                                    tr("Keep"),
                                ))
                                .clicked()
                            {
                                keep = true;
                            }
                        }
                    };
                    if ask_due.is_some() || show.is_some() {
                        ui.set_max_width((ctx.content_rect().width() - 64.0).max(1.0));
                        ui.horizontal_wrapped(contents);
                    } else {
                        crate::controls::bar_row(ui, 0.0, contents);
                    }
                });
                // the time left shows as a theme-coloured line that runs out
                {
                    let r = frame.response.rect;
                    let inset = theme::radius::POPUP;
                    let y = r.bottom() - 4.0;
                    let x0 = r.left() + inset;
                    let x1 = x0 + (r.width() - 2.0 * inset).max(0.0) * left;
                    ui.painter().line_segment(
                        [egui::pos2(x0, y), egui::pos2(x1, y)],
                        Stroke::new(theme::stroke::FOCUS, accent),
                    );
                }
            });
        if (ask_due.is_some() || show.is_some())
            && a_in >= 1.0
            && (area.response.contains_pointer()
                || ctx
                    .memory(|m| m.focused())
                    .and_then(|id| ctx.read_response(id))
                    .is_some_and(|r| r.layer_id == area.response.layer_id))
        {
            t.paused_at = Some(now);
        }
        if let Some(event) = show.filter(|_| do_show) {
            // the message stays, for its Undo
            self.selected = Some(event);
            self.peek = None;
            self.bring_in_view(event);
        }
        if do_undo {
            self.do_undo(ctx);
        } else if let Some(ask) = ask_due.filter(|_| do_it || keep) {
            self.answer_due(ask, do_it);
            self.toast = None;
        }
    }
}
