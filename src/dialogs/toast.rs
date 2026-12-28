//! The message at the bottom of the window, with its undo button.

use super::*;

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

    fn draw_toast(&mut self, ctx: &egui::Context, lift: f32) {
        let now = ctx.input(|i| i.time);
        let Some(t) = &mut self.toast else { return };
        // its time runs from when it is first seen: one made while the window
        // was hidden (a CLI or MCP command) shows in full once it is shown
        if t.born < 0.0 {
            t.born = now;
            t.until = now + t.life;
        }
        if now > t.until {
            self.toast = None;
            return;
        }
        let warn = t.warn;
        // the countdown line runs smoothly, so it repaints often
        ctx.request_repaint_after(std::time::Duration::from_millis(33));
        let (text, undo, move_due) = (t.text.clone(), t.undo, t.move_due);
        let (born, until) = (t.born, t.until);
        // fades and rises in, fades out
        let a_in = (((now - born) as f32) / motion::NORMAL.secs()).clamp(0.0, 1.0);
        let a_out = (((until - now) as f32) / motion::NORMAL.secs()).clamp(0.0, 1.0);
        let alpha = a_in.min(a_out);
        if alpha < 1.0 {
            ctx.request_repaint();
        }
        let (mut do_undo, mut do_move, mut dismiss) = (false, false, false);
        // a warning wears a bright orange edge and sign, so it is not missed
        let mut bar = crate::controls::bar_frame(&ctx.global_style());
        if warn {
            bar.stroke = Stroke::new(theme::stroke::FOCUS, theme::WARNING);
        }
        let accent = self.pal.accent;
        let left = (((until - now) / (until - born).max(0.001)) as f32).clamp(0.0, 1.0);
        egui::Area::new(ids::toast())
            .anchor(
                Align2::CENTER_BOTTOM,
                [0.0, -24.0 - lift + (1.0 - a_in) * 16.0],
            )
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                ui.set_opacity(alpha);
                let frame = bar.show(ui, |ui| {
                    crate::controls::bar_row(ui, 0.0, |ui| {
                        if warn {
                            ui.label(
                                RichText::new(icons::ALERT)
                                    .size(theme::size::UI)
                                    .color(theme::WARNING),
                            );
                        }
                        ui.label(RichText::new(text).size(theme::size::BODY));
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
                        if move_due.is_some() {
                            if ui
                                .add(crate::controls::compact(
                                    ui,
                                    crate::controls::Btn::Secondary,
                                    tr("Move due date"),
                                ))
                                .clicked()
                            {
                                do_move = true;
                            }
                            if ui
                                .add(crate::controls::compact(
                                    ui,
                                    crate::controls::Btn::Secondary,
                                    tr("Keep"),
                                ))
                                .clicked()
                            {
                                dismiss = true;
                            }
                        }
                    });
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
        if do_undo {
            self.do_undo(ctx);
        } else if do_move {
            if let Some((task, day)) = move_due {
                // part of the scheduling's undo step, so no step of its own
                self.same_step();
                let _ = self.data.run(
                    Command::SetDue {
                        task,
                        due: Some(day),
                    },
                    Self::now(),
                );
                self.commit();
            }
            self.toast = None;
        } else if dismiss {
            self.toast = None;
        }
    }
}
