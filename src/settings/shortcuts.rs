//! Settings › Shortcuts, and recording a new key.

use super::*;

impl App {
    /// Takes the next key combination typed while a shortcut is being
    /// recorded; Escape cancels.
    fn record_key(&mut self, ctx: &egui::Context) {
        let Some(cmd) = self.recording else { return };
        let got = ctx.input(|i| {
            i.events.iter().find_map(|e| match e {
                egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } => Some((modifiers.command, modifiers.shift, *key)),
                // egui reports these combinations as clipboard events
                egui::Event::Copy => Some((true, false, Key::C)),
                egui::Event::Cut => Some((true, false, Key::X)),
                egui::Event::Paste(_) => Some((true, false, Key::V)),
                _ => None,
            })
        });
        let Some((ctrl, shift, key)) = got else {
            return;
        };
        ctx.input_mut(|i| i.events.clear());
        self.recording = None;
        if key == Key::Escape {
            return;
        }
        let bind = KeyBind { ctrl, shift, key };
        self.data
            .prefs
            .keybinds
            .insert(cmd.id().to_string(), bind_label(&bind));
    }

    pub(super) fn page_shortcuts(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        self.record_key(&ctx);
        let (muted, text, side, accent) = (
            self.pal.muted,
            self.pal.text,
            self.pal.side,
            self.pal.accent,
        );
        let chip = |ui: &mut egui::Ui, k: &str, fill: Color32, color: Color32| {
            egui::Frame::new()
                .fill(fill)
                .corner_radius(theme::radius::BLOCK as u8)
                .inner_margin(Margin::symmetric(9, 5))
                .show(ui, |ui| {
                    ui.label(RichText::new(k).size(theme::size::UI).color(color));
                });
        };
        // drawn right to left: last alternative first, last key first
        let chips = |ui: &mut egui::Ui, keys: &str| {
            let alts: Vec<&str> = keys.split(" / ").collect();
            for (ai, alt) in alts.iter().enumerate().rev() {
                let parts: Vec<&str> = if alt.contains(" then ") {
                    alt.split(" then ").collect()
                } else {
                    alt.split('+').collect()
                };
                for k in parts.iter().rev() {
                    chip(ui, k, mix(side, text, 0.14), text);
                }
                if ai > 0 {
                    ui.label(RichText::new(tr("or")).size(theme::size::UI).color(muted));
                }
            }
        };
        let fixed_row = |ui: &mut egui::Ui, label: &str, keys: &str| {
            // the keys first; the name is cut short if they leave too little room
            ui.allocate_ui_with_layout(
                vec2(ui.available_width(), ROW_H),
                Layout::right_to_left(Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing.x = theme::space::SNUG;
                    chips(ui, keys);
                    ui.add_space(theme::space::INSET);
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        ui.add(
                            egui::Label::new(
                                RichText::new(label)
                                    .size(theme::size::UI)
                                    .color(mix(muted, text, 0.6)),
                            )
                            .truncate(),
                        );
                    });
                },
            );
        };
        let section_head = |ui: &mut egui::Ui, sec: &str, _first: bool| section(ui, sec);
        // in the settings search the matches come without section headings,
        // under the page's own; on the page a field narrows the list
        let searching = finding(ui);
        let words = search_words(&self.shortcut_query);
        if !searching {
            page_top(
                ui,
                tr("Shortcuts"),
                tr("Click a shortcut to change it, then press the new keys. Esc cancels."),
            );
            search_field(
                ui,
                &mut self.shortcut_query,
                tr("Search shortcuts"),
                (ui.available_width() * 0.5).clamp(220.0, 360.0),
            );
            ui.add_space(theme::space::INSET);
        }
        // a section name only counts on this page, where the sections show;
        // across all settings "calendar" would otherwise list half of them
        let wanted = |ui: &mut egui::Ui, label: &str, keys: &str, sec: &str| {
            if searching {
                shown(ui, &[label, keys])
            } else {
                search_hit(&words, &[label, keys, sec])
            }
        };
        // every command's keys, to warn when two share one
        let all: Vec<(Cmd, &str, Vec<KeyBind>)> = COMMANDS
            .iter()
            .map(|c| (c.0, tr(c.1), self.binds(c.0)))
            .collect();
        let mut section = "";
        let mut rows = 0;
        for (cmd, label, default, sec) in COMMANDS {
            let (label, sec) = (&tr(label), &tr(sec));
            if *cmd == Cmd::Paste {
                // pasting is done with the mouse
                continue;
            }
            let keys = self.bind_text(*cmd);
            if !wanted(ui, label, &keys, sec) {
                continue;
            }
            rows += 1;
            if *sec != section && !searching {
                section_head(ui, sec, section.is_empty());
                section = sec;
            }
            let custom = self.data.prefs.keybinds.contains_key(cmd.id());
            let mine = parse_bind(&keys);
            let clash: Vec<&str> = all
                .iter()
                .filter(|(c, _, bs)| c != cmd && bs.iter().any(|b| mine.contains(b)))
                .map(|(_, l, _)| *l)
                .collect();
            let recording = self.recording == Some(*cmd);
            let (mut start, mut reset, mut clear) = (false, false, false);
            // the keys first; the name is cut short if they leave too little room
            ui.allocate_ui_with_layout(
                vec2(ui.available_width(), ROW_H),
                Layout::right_to_left(Align::Center),
                |ui| {
                    {
                        ui.spacing_mut().item_spacing.x = theme::space::SNUG;
                        // reset and clear sit to the right of the keys
                        if custom {
                            let r = ui.add(
                                egui::Button::new(
                                    RichText::new(icons::UNDO)
                                        .size(theme::size::BODY)
                                        .color(muted),
                                )
                                .frame(false),
                            );
                            reset = r
                                .on_hover_text(trf(
                                    "Back to the default ({})",
                                    &[&if default.is_empty() {
                                        tr("none")
                                    } else {
                                        default
                                    }],
                                ))
                                .clicked();
                        }
                        if !keys.is_empty() {
                            let r = ui.add(
                                egui::Button::new(
                                    RichText::new(icons::X).size(theme::size::BODY).color(muted),
                                )
                                .frame(false),
                            );
                            clear = r.on_hover_text(tr("Remove this shortcut")).clicked();
                        }
                        let inner = ui.scope(|ui| {
                            if recording {
                                chip(ui, tr("Press keys…"), mix(side, accent, 0.35), text);
                            } else if keys.is_empty() {
                                chip(ui, tr("Not set"), mix(side, text, 0.06), muted);
                            } else {
                                chips(ui, &keys);
                            }
                        });
                        let r = ui.interact(
                            inner.response.rect,
                            ui.scope_id().with(("bind", cmd.id())),
                            Sense::click(),
                        );
                        if r.hovered() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        start = r
                            .on_hover_text(tr("Click, then press the new keys"))
                            .clicked();
                    }
                    ui.add_space(theme::space::INSET);
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        ui.add(
                            egui::Label::new(
                                RichText::new(*label)
                                    .size(theme::size::UI)
                                    .color(mix(muted, text, 0.6)),
                            )
                            .truncate(),
                        );
                        if !clash.is_empty() {
                            ui.label(
                                RichText::new(icons::INFO)
                                    .size(theme::size::BODY)
                                    .color(theme::danger(ui.visuals().dark_mode)),
                            )
                            .on_hover_text(trf("Also used by: {}", &[&clash.join(", ")]));
                        }
                    });
                },
            );
            if start {
                self.recording = if recording { None } else { Some(*cmd) };
            }
            if reset {
                self.data.prefs.keybinds.remove(cmd.id());
            }
            if clear {
                self.data
                    .prefs
                    .keybinds
                    .insert(cmd.id().to_string(), String::new());
            }
        }
        let mut fixed_head = false;
        for (label, keys) in [
            (tr("Paste here"), tr("Right-click")),
            (tr("Discard the creation of an event"), tr("Esc")),
            (tr("Save changes"), tr("Ctrl+Enter")),
            (tr("Zoom the hours"), tr("Ctrl+Wheel")),
            (tr("Move sideways by days"), tr("Shift+Wheel")),
            (
                tr("Move back or forward (a day in day views)"),
                tr("Mouse 4 / Mouse 5"),
            ),
        ] {
            if !wanted(ui, label, keys, tr("Fixed")) {
                continue;
            }
            rows += 1;
            if !fixed_head && !searching {
                section_head(ui, tr("Fixed"), section.is_empty());
                fixed_head = true;
            }
            fixed_row(ui, label, keys);
        }
        if rows == 0 && !searching {
            ui.add_space(theme::space::PAGE);
            nothing_here(
                ui,
                trf("No shortcuts match “{}”", &[&self.shortcut_query.trim()]),
            );
        }
        if self.recording.is_some() {
            ctx.request_repaint();
        }
    }
}
