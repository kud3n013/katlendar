//! Settings › Tags.

use super::*;

impl App {
    pub(super) fn page_tags(&mut self, ui: &mut egui::Ui) {
        let tags = self.data.all_tags();
        if finding(ui) {
            let names: Vec<&str> = tags.iter().map(|u| u.name.as_str()).collect();
            let words = [
                &[
                    "tag", "tags", "label", "hashtag", "rename", "merge", "remove", "delete",
                    "bulk", "colour", "color",
                ][..],
                &names,
            ]
            .concat();
            page_result(ui, Page::Tags, tr("Manage tags"), tr("Rename, merge or remove tags on all tasks and frames at once, and change their colour"), &words);
            return;
        }
        let ctx = ui.ctx().clone();
        let (muted, border, side, text) = (
            self.pal.muted,
            self.pal.border,
            self.pal.side,
            self.pal.text,
        );
        page_top(ui, tr("Tags"), tr("Rename a tag by editing its name, or click its dot to change its colour. Tick several to rename, merge or remove them together; tasks, frames and the planner follow."));
        if tags.is_empty() {
            ui.label(
                RichText::new(tr(
                    "No tags yet. Type #tag in a task's title or add tags in a task's details.",
                ))
                .size(theme::size::UI)
                .color(muted),
            );
            return;
        }
        self.tag_sel
            .retain(|s| tags.iter().any(|u| u.name.eq_ignore_ascii_case(s)));
        let picked: Vec<String> = tags
            .iter()
            .filter(|u| self.tag_sel.contains(&u.name.to_lowercase()))
            .map(|u| u.name.clone())
            .collect();

        // what to do with the ticked ones
        let mut apply: Option<(Vec<String>, Option<String>)> = None;
        let mut bad = false;
        egui::Frame::new()
            .fill(mix(side, text, 0.04))
            .stroke(Stroke::new(theme::stroke::HAIR, border))
            .corner_radius(theme::radius::BLOCK)
            .inner_margin(Margin::symmetric(12, 10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let all = picked.len() == tags.len();
                    let mut tick = all;
                    let label = if picked.is_empty() {
                        tr("Select all").to_string()
                    } else {
                        trf("{} selected", &[&picked.len()])
                    };
                    if ui
                        .checkbox(&mut tick, RichText::new(label).size(theme::size::UI))
                        .changed()
                    {
                        self.tag_sel = if tick {
                            tags.iter().map(|u| u.name.to_lowercase()).collect()
                        } else {
                            Default::default()
                        };
                    }
                    ui.add_space(theme::space::ITEM);
                    ui.add_enabled_ui(!picked.is_empty(), |ui| {
                        let r = ui.add(
                            egui::TextEdit::singleline(&mut self.tag_to)
                                .hint_text(if picked.len() > 1 {
                                    tr("Merge into…")
                                } else {
                                    tr("Rename to…")
                                })
                                .font(FontId::proportional(theme::size::UI))
                                .margin(Margin::symmetric(10, 6))
                                .desired_width((ui.available_width() - 220.0).clamp(100.0, 240.0)),
                        );
                        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                        let name = self.tag_to.trim().trim_start_matches('#').to_string();
                        let ok = !name.is_empty() && !name.contains(char::is_whitespace);
                        let verb = if picked.len() > 1 {
                            tr("Merge")
                        } else {
                            tr("Rename")
                        };
                        let b = controls::compact(ui, Btn::Primary, verb);
                        if (ui
                            .add_enabled(ok, b)
                            .on_disabled_hover_text(tr("Type one word for the new name"))
                            .clicked()
                            || (enter && ok))
                            && !picked.is_empty()
                        {
                            apply = Some((picked.clone(), Some(name)));
                        }
                        let b = controls::compact(ui, Btn::Danger, tr("Remove"));
                        if ui
                            .add(b)
                            .on_hover_text(tr("Take these tags off every task and frame"))
                            .clicked()
                        {
                            apply = Some((picked.clone(), None));
                        }
                    });
                });
            });
        ui.add_space(theme::space::ITEM);

        for u in &tags {
            let key = u.name.to_lowercase();
            let id = crate::ids::tag_name(&key);
            ui.allocate_ui_with_layout(
                vec2(ui.available_width(), 44.0),
                Layout::right_to_left(Align::Center),
                |ui| {
                    let b = controls::compact(ui, Btn::Danger, tr("Remove"));
                    if ui
                        .add(b)
                        .on_hover_text(tr("Take this tag off every task and frame"))
                        .clicked()
                    {
                        apply = Some((vec![u.name.clone()], None));
                    }
                    if ui.available_width() > 300.0 {
                        let mut what = trn(u.tasks, "1 task", "{} tasks", &[&u.tasks]);
                        if u.frames > 0 {
                            let f = trn(u.frames, "1 frame", "{} frames", &[&u.frames]);
                            what += &format!(", {f}");
                        }
                        ui.label(RichText::new(what).size(theme::size::LABEL).color(muted));
                    }
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        let mut on = self.tag_sel.contains(&key);
                        if ui.checkbox(&mut on, "").changed() {
                            if on {
                                self.tag_sel.insert(key.clone());
                            } else {
                                self.tag_sel.remove(&key);
                            }
                        }
                        // the dot opens the colours: its own, or one picked
                        let (r, resp) = color_button(ui, mix(side, text, 0.08));
                        ui.painter().circle_filled(
                            r.center(),
                            6.5,
                            rgb(self.data.tag_color(&u.name)),
                        );
                        let resp = resp.on_hover_text(tr("Colour"));
                        egui::Popup::from_toggle_button_response(&resp)
                            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                            .show(|ui| {
                                ui.set_width(236.0);
                                let mut c = self.data.tag_picked(&u.name);
                                crate::dialogs::swatches(
                                    ui,
                                    crate::model::auto_tag_color(&u.name),
                                    tr("Automatic"),
                                    &mut c,
                                );
                                if c != self.data.tag_picked(&u.name) {
                                    self.data.set_tag_color(&u.name, c);
                                }
                            });
                        ui.label(RichText::new("#").size(theme::size::UI).color(muted));
                        let mut name = ui
                            .data(|d| d.get_temp::<String>(id))
                            .unwrap_or_else(|| u.name.clone());
                        let r = ui.add(
                            egui::TextEdit::singleline(&mut name)
                                .font(FontId::proportional(theme::size::UI))
                                .desired_width((ui.available_width() - 8.0).clamp(60.0, 240.0))
                                .id_salt(("tagedit", &key)),
                        );
                        if r.has_focus() {
                            ui.data_mut(|d| d.insert_temp(id, name.clone()));
                        }
                        if r.lost_focus() {
                            ui.data_mut(|d| d.remove::<String>(id));
                            let new = name.trim().trim_start_matches('#');
                            if ui.input(|i| i.key_pressed(Key::Escape))
                                || new.is_empty()
                                || new == u.name
                            {
                            } else if new.contains(char::is_whitespace) {
                                bad = true;
                            } else {
                                apply = Some((vec![u.name.clone()], Some(new.to_string())));
                            }
                        }
                    });
                },
            );
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
            ui.painter().rect_filled(r, 0.0, border);
        }

        if bad {
            self.warn(&ctx, tr("A tag is one word, with no spaces"));
        }
        if let Some((from, to)) = apply {
            let r = self.act(match to {
                Some(to) => Command::RenameTags { from, to },
                None => Command::RemoveTags { from },
            });
            self.tell(&ctx, &r);
            self.tag_sel.clear();
            self.tag_to.clear();
        }
    }
}
