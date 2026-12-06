//! The agenda: the days ahead as a list.

use super::*;

impl App {
    pub fn ui_agenda(&mut self, ui: &mut egui::Ui) {
        let days = self.visible_days();
        let today = Local::now().date_naive();
        let p = self.data.prefs.clone();
        let (muted, accent, border) = (self.pal.muted, self.pal.accent, self.pal.border_minor);
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            egui::Frame::new().inner_margin(Margin::symmetric(24, 12)).show(ui, |ui| {
                ui.label(RichText::new(trf("Week of {}", &[&days[0].format("%B %-d")])).color(muted));
                for d in &days {
                    ui.add_space(theme::space::ITEM);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(d.format("%A, %B %-d").to_string()).size(theme::size::UI).strong());
                        if *d == today {
                            egui::Frame::new().fill(accent).corner_radius(theme::radius::BLOCK).inner_margin(Margin::symmetric(8, 1)).show(ui, |ui| {
                                ui.label(RichText::new(tr("Today")).size(theme::size::CAPTION).color(Color32::WHITE));
                            });
                        }
                        // small, but clickable across 24 px
                        if ui.add(egui::Button::new("+").small().min_size(vec2(24.0, 24.0))).on_hover_text(tr("New event")).clicked() {
                            self.open_new_event(midnight(*d) + Duration::hours(NEW_EVENT_NOON_H), NEW_EVENT_MIN, false);
                        }
                    });
                    let mut evs: Vec<Event> = self.data.all_day_on(*d).into_iter().cloned().collect();
                    evs.extend(self.data.timed_on(*d).into_iter().cloned());
                    if evs.is_empty() {
                        ui.label(RichText::new(tr("Nothing planned")).color(muted));
                    }
                    for e in evs {
                        ui.horizontal(|ui| {
                            let (r, _) = ui.allocate_exact_size(vec2(12.0, 16.0), Sense::hover());
                            ui.painter().circle_filled(r.center(), 4.5, if e.skipped { muted } else { rgb(self.data.event_color(&e)) });
                            let when = if e.all_day {
                                tr("All day").to_string()
                            } else {
                                format!("{} – {}", p.fmt_time(e.start.time()), p.fmt_time(e.end.time()))
                            };
                            ui.add_sized([150.0, 16.0], egui::Label::new(RichText::new(when).color(muted)).halign(Align::LEFT));
                            let task = e.task_id.and_then(|t| self.data.task(t)).map(|t| (t.id, t.done));
                            if let Some((tid, mut done)) = task {
                                if ui.checkbox(&mut done, "").changed() {
                                    self.toggle_task(tid);
                                }
                            }
                            let sel = self.selected == Some(e.id);
                            let title = if e.title.is_empty() { "(No title)" } else { &e.title };
                            let title = if e.skipped { RichText::new(title).color(muted).strikethrough() } else { RichText::new(title) };
                            let r = ui.selectable_label(sel, title);
                            if r.clicked() {
                                self.selected = Some(e.id);
                            }
                            if r.double_clicked() {
                                self.edit_event_at(e.id, Some(r.rect));
                            }
                            context_menu(&r, |ui| self.block_menu(ui, e.id));
                        });
                    }
                    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 6.0), Sense::hover());
                    ui.painter().line_segment([r.left_bottom(), r.right_bottom()], Stroke::new(theme::stroke::HAIR, border));
                }
            });
        });
    }
}
