//! The agenda: the days ahead as a list.

use super::*;

impl App {
    pub fn ui_agenda(&mut self, ui: &mut egui::Ui) {
        let days = self.visible_days();
        let today = App::now().date();
        let p = self.data.prefs.clone();
        let (muted, border) = (self.pal.muted, self.pal.border_minor);
        // each row is three columns: a lead slot (the colour dot, or a
        // task's box), the time and the title, so every title starts at
        // the same place. The time column is as wide as the widest time.
        let body = egui::TextStyle::Body.resolve(ui.style());
        // every slot is a title row tall, so the time and the title share a line
        let row_h = (ui.text_style_height(&egui::TextStyle::Body)
            + 2.0 * ui.spacing().button_padding.y)
            .max(ui.spacing().interact_size.y);
        const BOX: f32 = 16.0;
        let lead = vec2(BOX + theme::space::HAIR, row_h);
        let widest = |s: String| ui.painter().layout_no_wrap(s, body.clone(), muted).size().x;
        let late = chrono::NaiveTime::from_hms_opt(22, 58, 0).unwrap();
        let time_w = widest(format!("{} – {}", p.fmt_time(late), p.fmt_time(late)))
            .max(widest(tr("All day").into()))
            .ceil();
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                egui::Frame::new()
                    .inner_margin(Margin::symmetric(
                        theme::space::SECTION as i8,
                        theme::space::INSET as i8,
                    ))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(trf("Week of {}", &[&days[0].format("%B %-d")]))
                                .color(muted),
                        );
                        for d in &days {
                            ui.add_space(theme::space::ITEM);
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = theme::space::ITEM;
                                ui.label(
                                    RichText::new(d.format("%A, %B %-d").to_string())
                                        .size(theme::size::UI)
                                        .strong(),
                                );
                                if *d == today {
                                    let font = FontId::proportional(theme::size::CAPTION);
                                    let h = ui.spacing().interact_size.y;
                                    let w = ui
                                        .painter()
                                        .layout_no_wrap(tr("Today").into(), font.clone(), muted)
                                        .size()
                                        .x
                                        + h;
                                    let (r, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
                                    today_marker(ui.painter(), r.center(), tr("Today"), font, h);
                                }
                                // small, but clickable across 24 px
                                if ui
                                    .add(egui::Button::new("+").small().min_size(vec2(24.0, 24.0)))
                                    .on_hover_text(tr("New event…"))
                                    .clicked()
                                {
                                    self.open_new_event(
                                        midnight(*d) + Duration::hours(NEW_EVENT_NOON_H),
                                        NEW_EVENT_MIN,
                                        false,
                                    );
                                }
                            });
                            let mut evs: Vec<Event> =
                                self.data.all_day_on(*d).into_iter().cloned().collect();
                            evs.extend(self.data.timed_on(*d).into_iter().cloned());
                            if evs.is_empty() {
                                ui.label(
                                    RichText::new(tr("Nothing planned"))
                                        .size(theme::size::SMALL)
                                        .color(muted),
                                );
                            }
                            for e in evs {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = theme::space::ITEM;
                                    let task = e
                                        .task_id
                                        .and_then(|t| self.data.task(t))
                                        .map(|t| (t.id, t.done));
                                    // the box and the dot take the same slot, so a
                                    // task's title lines up with an event's
                                    let (slot, _) = ui.allocate_exact_size(lead, Sense::hover());
                                    if let Some((tid, mut done)) = task {
                                        // its 24 px reach past the slot
                                        let at = pos2(slot.left() + BOX / 2.0, slot.center().y);
                                        let mut cell =
                                            ui.new_child(egui::UiBuilder::new().max_rect(
                                                Rect::from_center_size(at, vec2(24.0, 24.0)),
                                            ));
                                        if crate::controls::task_check(
                                            &mut cell, &mut done, &e.title,
                                        )
                                        .changed()
                                        {
                                            self.toggle_task(tid);
                                        }
                                    } else {
                                        // centred where the box would be
                                        let c = pos2(slot.left() + BOX / 2.0, slot.center().y);
                                        ui.painter().circle_filled(
                                            c,
                                            4.5,
                                            if e.skipped {
                                                muted
                                            } else {
                                                rgb(self.data.event_color(&e))
                                            },
                                        );
                                    }
                                    let when = if e.all_day {
                                        tr("All day").to_string()
                                    } else {
                                        format!(
                                            "{} – {}",
                                            p.fmt_time(e.start.time()),
                                            p.fmt_time(e.end.time())
                                        )
                                    };
                                    ui.allocate_ui_with_layout(
                                        vec2(time_w, lead.y),
                                        Layout::left_to_right(Align::Center),
                                        |ui| {
                                            ui.set_min_size(vec2(time_w, lead.y));
                                            ui.label(RichText::new(when).color(muted));
                                        },
                                    );
                                    let sel = self.selected == Some(e.id);
                                    let title = if e.title.is_empty() {
                                        tr("(No title)")
                                    } else {
                                        &e.title
                                    };
                                    let title = if e.skipped {
                                        RichText::new(title).color(muted).strikethrough()
                                    } else {
                                        RichText::new(title)
                                    };
                                    let r = crate::controls::pick(ui, sel, title);
                                    if r.clicked() {
                                        self.peek_event(e.id, r.rect);
                                    }
                                    if r.double_clicked() {
                                        self.edit_event_at(e.id, Some(r.rect));
                                    }
                                    block_context_menu(&r, |ui| self.block_menu(ui, e.id));
                                });
                            }
                            let (r, _) = ui.allocate_exact_size(
                                vec2(ui.available_width(), theme::space::SNUG),
                                Sense::hover(),
                            );
                            ui.painter().line_segment(
                                [r.left_bottom(), r.right_bottom()],
                                Stroke::new(theme::stroke::HAIR, border),
                            );
                        }
                    });
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::{kittest::Queryable, Harness};

    #[test]
    fn a_tasks_box_ticks_it() {
        let mut app = App::new(Some(std::path::PathBuf::from("unused.png")));
        app.view = View::Agenda;
        let task = app.data.tasks[0].id;
        let start = App::now().date().and_hms_opt(9, 0, 0).unwrap();
        app.data.events.clear();
        app.data.place_task(task, start);
        let title = app.data.task(task).unwrap().title.clone();
        let mut h = Harness::builder()
            .with_size(vec2(900.0, 1400.0))
            .with_context_setup(|ctx| crate::fonts::apply(ctx, ""))
            .build_ui_state(|ui, app: &mut App| app.ui_agenda(ui), app);
        for done in [true, false] {
            h.run_steps(3);
            h.get_by_role_and_label(egui::accesskit::Role::CheckBox, &title)
                .click();
            h.run_steps(3);
            assert_eq!(h.state().data.task(task).unwrap().done, done);
        }
    }
}
