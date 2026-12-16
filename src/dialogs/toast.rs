//! The message at the bottom of the window, with its undo button.

use super::*;

impl App {
    pub fn dlg_toast_public(&mut self, ctx: &egui::Context) {
        self.dlg_toast(ctx);
    }

    pub(super) fn dlg_toast(&mut self, ctx: &egui::Context) {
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
        let fill = mix(self.pal.side, self.pal.text, 0.12);
        // a warning wears a bright orange edge and sign, so it is not missed
        let border = if warn {
            Stroke::new(theme::stroke::FOCUS, theme::WARNING)
        } else {
            Stroke::new(theme::stroke::HAIR, self.pal.border)
        };
        let accent = self.pal.accent;
        let left = (((until - now) / (until - born).max(0.001)) as f32).clamp(0.0, 1.0);
        egui::Area::new(ids::toast())
            .anchor(Align2::CENTER_BOTTOM, [0.0, -24.0 + (1.0 - a_in) * 16.0])
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                ui.set_opacity(alpha);
                let frame = egui::Frame::new()
                    .fill(fill)
                    .stroke(border)
                    .corner_radius(theme::radius::POPUP)
                    .inner_margin(Margin::symmetric(14, 8))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            if warn {
                                ui.label(
                                    RichText::new(icons::ALERT)
                                        .size(theme::size::UI)
                                        .color(theme::WARNING),
                                );
                            }
                            ui.label(text);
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
