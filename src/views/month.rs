//! The month grid.

use super::*;

impl App {
    pub fn ui_month(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let days = self.visible_days();
        let cols = if self.data.prefs.weekends_visible {
            7
        } else {
            5
        };
        let rows = (days.len() / cols).max(1);
        let p = self.data.prefs.clone();
        let today = App::now().date();
        let avail = ui.available_size();
        let (rect, resp) = ui.allocate_exact_size(avail, Sense::CLICK);
        let painter = ui.painter_at(rect);
        let head_h = 28.0;
        let cw = rect.width() / cols as f32;
        let ch = (rect.height() - head_h) / rows as f32;
        for c in 0..cols {
            painter.text(
                pos2(rect.left() + c as f32 * cw + 8.0, rect.top() + head_h / 2.0),
                Align2::LEFT_CENTER,
                days[c].format("%a").to_string(),
                FontId::proportional(theme::size::SMALL),
                self.pal.muted,
            );
        }
        #[derive(Clone, Copy)]
        enum Hit {
            Ev(u64),
            Day(NaiveDate),
        }
        let mut hits: Vec<(Rect, Hit)> = vec![];
        let mut cells: Vec<(Rect, NaiveDate)> = vec![];
        let fit = (((ch - 28.0) / 19.0).floor() as usize).max(1);
        let limit = p.day_max_events.min(fit);
        for (i, d) in days.iter().enumerate() {
            let (r, c) = (i / cols, i % cols);
            let cell = Rect::from_min_size(
                pos2(
                    rect.left() + c as f32 * cw,
                    rect.top() + head_h + r as f32 * ch,
                ),
                vec2(cw, ch),
            );
            cells.push((cell, *d));
            if *d == today {
                painter.rect_filled(cell, 0.0, self.pal.today);
            } else if d.weekday().num_days_from_monday() >= 5 {
                painter.rect_filled(cell, 0.0, self.pal.weekend);
            }
            painter.rect_stroke(
                cell,
                0.0,
                Stroke::new(0.5, self.pal.border),
                StrokeKind::Middle,
            );
            let other = d.month() != self.anchor.month();
            let due = self.calendar_deadlines(*d).len();
            let show_month = d.day() == 1 && (due == 0 || cw >= 96.0);
            let num = if show_month {
                d.format("%b %-d").to_string()
            } else {
                d.day().to_string()
            };
            let num_rect = Rect::from_min_size(
                cell.left_top() + vec2(4.0, 3.0),
                vec2(if show_month { 48.0 } else { 24.0 }, 20.0),
            );
            if *d == today {
                today_marker(
                    &painter,
                    num_rect.center(),
                    num,
                    FontId::proportional(theme::size::SMALL),
                    num_rect.height(),
                );
            } else {
                let c = if other { self.pal.muted } else { self.pal.text };
                painter.text(
                    num_rect.center(),
                    Align2::CENTER_CENTER,
                    num,
                    FontId::proportional(theme::size::SMALL),
                    c,
                );
            }
            hits.push((num_rect, Hit::Day(*d)));
            if due > 0 {
                let badge = Rect::from_min_max(
                    pos2(num_rect.right(), cell.top()),
                    pos2(cell.right() - theme::space::TIGHT, cell.top() + 24.0),
                );
                if badge.is_positive() {
                    let label = if badge.width() >= 42.0 {
                        format!("{} {due}", icons::FLAG)
                    } else {
                        icons::FLAG.to_string()
                    };
                    painter.with_clip_rect(badge).text(
                        badge.right_center(),
                        Align2::RIGHT_CENTER,
                        label,
                        FontId::proportional(theme::size::SMALL),
                        if *d < today {
                            self.pal.danger
                        } else {
                            self.pal.text
                        },
                    );
                    hits.push((badge, Hit::Day(*d)));
                    self.blocks.push(Block {
                        at: Stop::Dues(*d),
                        rect: badge,
                        view: painter.clip_rect(),
                    });
                    if resp.hovered()
                        && ctx.input(|i| i.pointer.hover_pos().is_some_and(|p| badge.contains(p)))
                    {
                        resp.clone().on_hover_text(crate::strings::trn(
                            due,
                            "{} task due",
                            "{} tasks due",
                            &[&due],
                        ));
                    }
                }
            }
            let mut evs: Vec<Event> = self.data.all_day_on(*d).into_iter().cloned().collect();
            evs.extend(
                self.data
                    .timed_on(*d)
                    .into_iter()
                    .filter(|e| e.start.date() == *d)
                    .cloned(),
            );
            if let Some(ed) = &self.editor {
                if ed.is_new && ed.ev.start.date() == *d {
                    evs.push(ed.ev.clone());
                }
            }
            let show = if evs.len() > limit {
                limit.saturating_sub(1)
            } else {
                evs.len()
            };
            let clip = painter.with_clip_rect(cell.shrink(1.0));
            for (k, e) in evs.iter().take(show).enumerate() {
                let er = Rect::from_min_size(
                    cell.left_top() + vec2(3.0, 26.0 + k as f32 * 19.0),
                    vec2(cw - 6.0, 17.0),
                );
                let g = fade_to(&ctx, ("month", e.id, *d), e.skipped);
                let color = mix(rgb(self.data.event_color(e)), self.pal.muted, g);
                let title = if e.title.is_empty() {
                    tr("New event")
                } else {
                    &e.title
                };
                let tclip = painter.with_clip_rect(er.intersect(cell));
                let ink = mix(self.pal.text, self.pal.muted, g);
                if e.all_day {
                    clip.rect_filled(er, 4.0, chip_fill(&self.pal, color, 0.55 - 0.3 * g));
                    text_fit(
                        &tclip,
                        er.left_center() + vec2(6.0, 0.0),
                        Align2::LEFT_CENTER,
                        title,
                        FontId::proportional(theme::size::SMALL),
                        ink,
                        er.right() - 4.0,
                    );
                } else {
                    clip.circle_filled(er.left_center() + vec2(6.0, 0.0), 3.5, color);
                    let label = format!("{}  {}", p.fmt_time(e.start.time()), title);
                    let done = e
                        .task_id
                        .and_then(|t| self.data.task(t))
                        .map(|t| t.done)
                        .unwrap_or(false);
                    let c = if done { self.pal.muted } else { ink };
                    text_fit(
                        &tclip,
                        er.left_center() + vec2(14.0, 0.0),
                        Align2::LEFT_CENTER,
                        label,
                        FontId::proportional(theme::size::SMALL),
                        c,
                        er.right() - 4.0,
                    );
                }
                if self.selected == Some(e.id) {
                    clip.rect_stroke(
                        er,
                        4.0,
                        Stroke::new(theme::stroke::HAIR, self.pal.text),
                        StrokeKind::Inside,
                    );
                }
                hits.push((er, Hit::Ev(e.id)));
                self.blocks.push(Block {
                    at: Stop::Event(e.id),
                    rect: er,
                    view: clip.clip_rect(),
                });
            }
            if evs.len() > show {
                let er = Rect::from_min_size(
                    cell.left_top() + vec2(3.0, 26.0 + show as f32 * 19.0),
                    vec2(cw - 6.0, 17.0),
                );
                clip.text(
                    er.left_center() + vec2(6.0, 0.0),
                    Align2::LEFT_CENTER,
                    trf("+{} more", &[&(evs.len() - show)]),
                    FontId::proportional(theme::size::SMALL),
                    self.pal.muted,
                );
                hits.push((er, Hit::Day(*d)));
                self.blocks.push(Block {
                    at: Stop::More(*d),
                    rect: er,
                    view: clip.clip_rect(),
                });
            }
        }
        let cell_at = |pos: Pos2| cells.iter().find(|(r, _)| r.contains(pos)).map(|(_, d)| *d);
        let hit_at = |pos: Pos2| {
            hits.iter()
                .rev()
                .find(|(r, _)| r.contains(pos))
                .map(|(_, h)| *h)
        };
        let hit_rect = |pos: Pos2| {
            hits.iter()
                .rev()
                .find(|(r, _)| r.contains(pos))
                .map(|(r, h)| (*r, *h))
        };
        if resp.clicked() {
            if let Some(pos) = resp.interact_pointer_pos() {
                match hit_rect(pos) {
                    Some((r, Hit::Ev(id))) => self.peek_event(id, r),
                    Some((_, Hit::Day(d))) => {
                        self.anchor = d;
                        self.view = View::Days(1);
                    }
                    None => {
                        if self.editor.is_some() && !self.own_windows {
                            self.close_inline_editor();
                        } else if self.peek.take().is_some() {
                            // a click beside an open card only closes it
                            self.selected = None;
                        } else if self.selected.is_some() {
                            self.selected = None;
                        } else if let Some(d) = cell_at(pos) {
                            self.open_new_event(midnight(d), 1440, true);
                        }
                    }
                }
            }
        }
        if resp.double_clicked() {
            if let Some((r, Hit::Ev(id))) = resp.interact_pointer_pos().and_then(hit_rect) {
                self.edit_event_at(id, Some(r));
            }
        }
        // a right click on a block opens the same menu as in the week
        if resp.secondary_clicked() {
            self.ctx_target = match resp.interact_pointer_pos().and_then(hit_at) {
                Some(Hit::Ev(id)) => Some(id),
                _ => None,
            };
            if self.ctx_target.is_some() {
                self.selected = self.ctx_target;
            }
        }
        if let Some(id) = self.ctx_target {
            block_context_menu(&resp, |ui| self.block_menu(ui, id));
        }
        if let Some(tid) = self.drag_task {
            if let Some(d) = ctx
                .input(|i| i.pointer.latest_pos())
                .filter(|p| !self.over_flyer(*p))
                .and_then(cell_at)
            {
                if let Some((r, _)) = cells.iter().find(|(_, x)| *x == d) {
                    painter.rect_stroke(
                        *r,
                        0.0,
                        Stroke::new(theme::stroke::FOCUS, self.pal.accent),
                        StrokeKind::Inside,
                    );
                }
                if ctx.input(|i| i.pointer.any_released()) {
                    self.set_due(&ctx, tid, d);
                    self.drag_task = None;
                }
            }
        }
    }

    // --------------------------------------------------------------- agenda
}
