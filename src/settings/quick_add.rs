//! Settings › Quick add.

use super::*;

impl App {
    /// How the quick task field reads text: a preset of marks like another
    /// app's, each mark changeable, plain dates, and the person's own words.
    pub(super) fn page_quick_add(&mut self, ui: &mut egui::Ui) {
        let (muted, accent) = (self.pal.muted, self.pal.accent);
        let hour12 = self.data.prefs.hour12;
        page_top(
            ui,
            tr("Quick add"),
            tr("How the new task bar (Ctrl+T) reads what you type. A time, as in \"call mum fri at 5pm\", puts the task straight on the calendar; \
                a date alone makes it the due date. Put words in \"quotes\" to keep them in the title."),
        );
        let searching = finding(ui);
        let q = &mut self.data.prefs.quick;
        let presets: Vec<(QuickPreset, String)> = QuickPreset::ALL
            .iter()
            .map(|p| (*p, p.label().to_string()))
            .collect();
        row(ui, tr("Preset"), tr("Marks like those of the app you are used to. Changing a mark below makes them your own."), |ui| {
            combo(ui, "qp", &mut q.preset, &presets)
        });
        row(
            ui,
            tr("Understand plain dates and times"),
            tr("\"tomorrow\", \"fri 5pm\", \"every monday\" without a mark before them."),
            |ui| {
                switch(ui, &mut q.natural, accent);
            },
        );
        row(ui, tr("Numeric dates"), "", |ui| {
            combo(
                ui,
                "qd",
                &mut q.day_first,
                &[
                    (true, tr("Day/Month (12/4 is 12 April)").into()),
                    (false, tr("Month/Day (12/4 is December 4)").into()),
                ],
            )
        });
        heading(ui, tr("Marks"));
        let mut toks = q.tokens();
        let before = toks.clone();
        for k in Kind::ALL {
            let sample = toks.sample(k);
            let tip = trf("Marks for the {}, split by spaces. A mark of two or more letters is a word before the value.", &[&k.label().to_lowercase()]);
            row(ui, k.label(), &tip, |ui| {
                ui.add(
                    egui::TextEdit::singleline(toks.get_mut(k))
                        .desired_width(110.0)
                        .hint_text(tr("none")),
                );
                ui.add_space(theme::space::INSET);
                ui.label(RichText::new(sample).size(theme::size::UI).color(muted));
            });
        }
        if toks != before {
            q.custom = toks;
            q.preset = QuickPreset::Custom;
        }
        gap(ui);
        if searching {
            page_result(
                ui,
                Page::QuickAdd,
                tr("Abbreviations"),
                tr("Your own short words, each standing for others"),
                &[
                    "tmr",
                    "shortcut",
                    "natural language",
                    "todoist",
                    "ticktick",
                    "things",
                ],
            );
            return;
        }
        heading(ui, tr("Abbreviations"));
        ui.label(RichText::new(tr("A word of yours that stands for others: \u{201c}eod\u{201d} for \u{201c}at 17:00\u{201d}, \u{201c}w\u{201d} for \u{201c}>Work\u{201d}.")).size(theme::size::LABEL).color(muted));
        ui.add_space(theme::space::SNUG);
        let mut remove = None;
        for (i, (short, long)) in q.abbrevs.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(short)
                        .desired_width(110.0)
                        .hint_text(tr("eod")),
                );
                ui.label(RichText::new(icons::CHEVRON_RIGHT).color(muted));
                ui.add(
                    egui::TextEdit::singleline(long)
                        .desired_width((ui.available_width() - 40.0).max(120.0))
                        .hint_text(tr("at 17:00")),
                );
                if ui
                    .add(egui::Button::new(RichText::new(icons::X).color(muted)).frame(false))
                    .on_hover_text(tr("Remove"))
                    .clicked()
                {
                    remove = Some(i);
                }
            });
        }
        if let Some(i) = remove {
            q.abbrevs.remove(i);
        }
        if ui
            .add(controls::button(
                ui,
                Btn::Ghost,
                format!("{}  {}", icons::PLUS, tr("Add abbreviation")),
            ))
            .clicked()
        {
            q.abbrevs.push((String::new(), String::new()));
        }
        heading(ui, tr("Try it"));
        let id = ids::quick_try();
        let mut text = ui.data(|d| d.get_temp::<String>(id)).unwrap_or_default();
        ui.add(
            egui::TextEdit::singleline(&mut text)
                .hint_text(q.tokens().hint())
                .desired_width(f32::INFINITY),
        );
        let now = App::now();
        let r = parse_quick(&text, now.date(), q);
        if !text.trim().is_empty() {
            ui.add_space(theme::space::TIGHT);
            ui.label(RichText::new(format!("\u{201c}{}\u{201d}", r.title)).size(theme::size::UI));
            let chips = r.chips(now, hour12);
            if !chips.is_empty() {
                ui.label(
                    RichText::new(chips.join("   "))
                        .size(theme::size::UI)
                        .color(accent),
                );
            }
        }
        ui.data_mut(|d| d.insert_temp(id, text));
    }
}
