//! The toolbar above the grid, with its calendars and view menus and the
//! quick jump.

use super::*;

impl App {
    /// The small month for jumping to a date.
    fn ui_quick_nav(&mut self, ctx: &egui::Context, at: egui::Pos2) {
        let a = ctx.animate_bool_with_time(ids::quick_nav(), self.quick_nav, motion::NORMAL.secs());
        if a <= 0.0 {
            return;
        }
        let today = Local::now().date_naive();
        let first = self.anchor.with_day(1).unwrap();
        let start = self.data.prefs.week_start(first);
        let (muted, text, accent) = (self.pal.muted, self.pal.text, self.pal.accent);
        let mut go: Option<NaiveDate> = None;
        let mut step = 0;
        egui::Area::new(ids::quick_nav_area())
            .fixed_pos(at + vec2(0.0, (1.0 - a) * 12.0))
            .constrain(true)
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                ui.set_opacity(a);
                egui::Frame::popup(ui.style())
                    .inner_margin(Margin::same(12))
                    .show(ui, |ui| {
                        ui.set_width(7.0 * 30.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(first.format("%B %Y").to_string())
                                    .font(theme::bold(theme::size::BODY)),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if flat(
                                    ui,
                                    RichText::new(icons::CHEVRON_RIGHT).size(theme::size::BODY),
                                )
                                .clicked()
                                {
                                    step = 1;
                                }
                                if flat(
                                    ui,
                                    RichText::new(icons::CHEVRON_LEFT).size(theme::size::BODY),
                                )
                                .clicked()
                                {
                                    step = -1;
                                }
                            });
                        });
                        egui::Grid::new("qn")
                            .spacing([0.0, 0.0])
                            .min_col_width(30.0)
                            .show(ui, |ui| {
                                for i in 0..7 {
                                    let d = start + Duration::days(i);
                                    ui.vertical_centered(|ui| {
                                        ui.label(
                                            RichText::new(&d.format("%a").to_string()[..2])
                                                .size(theme::size::CAPTION)
                                                .color(muted),
                                        )
                                    });
                                }
                                ui.end_row();
                                for i in 0..42 {
                                    let d = start + Duration::days(i);
                                    let (r, resp) =
                                        ui.allocate_exact_size(vec2(30.0, 26.0), Sense::click());
                                    let glow = ctx.animate_bool_with_time(
                                        ids::quick_nav_day(i),
                                        resp.hovered(),
                                        motion::HOVER.secs(),
                                    );
                                    if d == today {
                                        ui.painter().circle_filled(r.center(), 11.0, theme::DANGER);
                                    } else if glow > 0.0 {
                                        ui.painter().circle_filled(
                                            r.center(),
                                            11.0,
                                            mix(self.pal.side, text, 0.14 * glow),
                                        );
                                    }
                                    let c = if d == today {
                                        Color32::WHITE
                                    } else if d.month() != first.month() {
                                        muted
                                    } else {
                                        text
                                    };
                                    ui.painter().text(
                                        r.center(),
                                        Align2::CENTER_CENTER,
                                        d.day().to_string(),
                                        FontId::proportional(theme::size::SMALL),
                                        c,
                                    );
                                    if self.visible_days().contains(&d) && d != today {
                                        ui.painter().circle_filled(
                                            r.center_bottom() + vec2(0.0, -2.0),
                                            1.5,
                                            accent,
                                        );
                                    }
                                    if resp.clicked() {
                                        go = Some(d);
                                    }
                                    if i % 7 == 6 {
                                        ui.end_row();
                                    }
                                }
                            });
                    });
            });
        if step != 0 {
            let m = chrono::Months::new(1);
            self.anchor = if step > 0 {
                first.checked_add_months(m)
            } else {
                first.checked_sub_months(m)
            }
            .unwrap_or(first);
        }
        if let Some(d) = go {
            self.anchor = d;
        }
    }

    /// The menu that shows and hides calendars.
    fn calendars_menu(&mut self, ui: &mut egui::Ui) {
        let muted = self.pal.muted;
        let ctx = &ui.ctx().clone();
        ui.menu_button(
            RichText::new(icons::LAYERS)
                .size(theme::size::UI)
                .color(muted),
            |ui| {
                ui.label(RichText::new(tr("Calendars")).color(muted));
                let mut changed = false;
                for cal in self.data.calendars.iter_mut() {
                    changed |= ui
                        .checkbox(
                            &mut cal.visible,
                            RichText::new(format!("{} {}", icons::CIRCLE, cal.name))
                                .color(rgb(cal.color)),
                        )
                        .changed();
                }
                if changed {
                    self.commit();
                }
                ui.separator();
                if ui.button(tr("Subscribe to a calendar…")).clicked() {
                    self.open_settings(crate::settings::Page::Calendars);
                    ui.close();
                }
                if ui.button(tr("Refresh")).clicked() {
                    self.run(ctx, Cmd::Refresh);
                    ui.close();
                }
            },
        )
        .response
        .on_hover_text(tr("Calendars: show, hide, refresh"));
    }

    /// The menu that picks the view: day, week, month and so on.
    fn view_menu(&mut self, ui: &mut egui::Ui) {
        let muted = self.pal.muted;
        let mut v = self.view;
        ui.menu_button(
            RichText::new(format!("{}  {}", v.label(), icons::CHEVRON_DOWN))
                .size(theme::size::LABEL)
                .color(muted),
            |ui| {
                // just wide enough for the names and their keys
                ui.set_width(130.0);
                for (o, key) in [
                    (View::Days(1), "D"),
                    (View::Week, "W"),
                    (View::Month, "M"),
                    (View::Agenda, "A"),
                    (View::TwoWeeks, "X"),
                ] {
                    ui.horizontal(|ui| {
                        if ui.selectable_label(v == o, o.label()).clicked() {
                            v = o;
                            ui.close();
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(
                                RichText::new(key)
                                    .monospace()
                                    .size(theme::size::CAPTION)
                                    .color(muted),
                            );
                        });
                    });
                }
                ui.separator();
                ui.menu_button(tr("Number of days"), |ui| {
                    for n in 2..=9u8 {
                        if ui
                            .selectable_label(v == View::Days(n), trn(n, "1 day", "{} days", &[&n]))
                            .clicked()
                        {
                            v = View::Days(n);
                            ui.close();
                        }
                    }
                });
            },
        )
        .response
        .on_hover_text(tr("Calendar view"));
        self.view = v;
    }

    // ------------------------------------------------------------ top bar

    /// The dates on screen, `month` in bold and then `year`, with a
    /// chevron: a ghost button that opens the small month to go to a date.
    fn date_title(&self, ui: &mut egui::Ui, month: &str, year: Option<i32>) -> egui::Response {
        let (bg, muted, text) = (self.pal.bg, self.pal.muted, self.pal.text);
        let mut job = egui::text::LayoutJob::default();
        let fmt = |font: FontId, color: Color32| egui::TextFormat {
            font_id: font,
            color,
            valign: Align::Center,
            ..Default::default()
        };
        job.append(month, 0.0, fmt(theme::bold(theme::size::TITLE), text));
        if let Some(y) = year {
            job.append(
                &y.to_string(),
                theme::space::SNUG,
                fmt(FontId::proportional(theme::size::TITLE), muted),
            );
        }
        job.append(
            icons::CHEVRON_DOWN,
            theme::space::SNUG,
            fmt(FontId::proportional(theme::size::BODY), muted),
        );
        let galley = ui.fonts_mut(|f| f.layout_job(job));
        let pad = vec2(theme::space::ITEM, 0.0);
        let size = vec2(
            galley.size().x + 2.0 * pad.x,
            galley.size().y.max(crate::controls::HEIGHT),
        );
        let (r, resp) = ui.allocate_exact_size(size, Sense::click());
        let glow = ui.ctx().animate_bool_with_time(
            resp.id,
            resp.hovered() || self.quick_nav,
            motion::HOVER.secs(),
        );
        if glow > 0.0 {
            fill_squircle(
                ui.painter(),
                r,
                theme::radius::CONTROL,
                mix(bg, text, 0.08 * glow),
            );
        }
        ui.painter().galley(
            pos2(r.left() + pad.x, r.center().y - galley.size().y / 2.0),
            galley,
            text,
        );
        resp.on_hover_text(tr("Go to a date"))
    }

    pub fn ui_toolbar(&mut self, ui: &mut egui::Ui) {
        let (muted, text) = (self.pal.muted, self.pal.text);
        let mut go_at = egui::Pos2::ZERO;
        egui::Panel::top("bar")
            .show_separator_line(false)
            .frame(egui::Frame::new().fill(self.pal.bg).inner_margin(Margin {
                left: 24,
                right: 16,
                top: 12,
                bottom: 6,
            }))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let days = self.visible_days();
                    let (first, last) = match self.view {
                        View::Month => (self.anchor, self.anchor),
                        _ => (
                            days.first().copied().unwrap_or(self.anchor),
                            days.last().copied().unwrap_or(self.anchor),
                        ),
                    };
                    let month = if first.month() != last.month() {
                        format!("{} – {}", first.format("%b"), last.format("%b"))
                    } else {
                        first.format("%B").to_string()
                    };
                    let tiny = ui.available_width() < 560.0;
                    ui.spacing_mut().item_spacing.x = theme::space::TIGHT;
                    // back, today and forward, beside the dates they move
                    let ctx = ui.ctx().clone();
                    let c = (self.pal.bg, muted, text);
                    if icon_btn(
                        ui,
                        icons::CHEVRON_LEFT,
                        17.0,
                        &self.tip(tr("Previous"), Cmd::Prev),
                        c,
                    )
                    .clicked()
                    {
                        self.run(&ctx, Cmd::Prev);
                    }
                    let today = ui.add(crate::controls::button(
                        ui,
                        crate::controls::Btn::Secondary,
                        tr("Today"),
                    ));
                    if today
                        .on_hover_text(self.tip(tr("Go to today"), Cmd::Today))
                        .clicked()
                    {
                        self.run(&ctx, Cmd::Today);
                    }
                    if icon_btn(
                        ui,
                        icons::CHEVRON_RIGHT,
                        17.0,
                        &self.tip(tr("Next"), Cmd::Next),
                        c,
                    )
                    .clicked()
                    {
                        self.run(&ctx, Cmd::Next);
                    }
                    ui.add_space(theme::space::ITEM);
                    // the dates shown; clicking them opens the small month
                    let r = self.date_title(ui, &month, (!tiny).then(|| last.year()));
                    if r.clicked() {
                        self.quick_nav = !self.quick_nav;
                    }
                    go_at = r.rect.left_bottom() + vec2(0.0, theme::space::SNUG);
                    // the view menu sits in the far corner
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        self.view_menu(ui);
                        self.calendars_menu(ui);
                    });
                });
            });
        let ctx = ui.ctx().clone();
        self.ui_quick_nav(&ctx, go_at);
    }

    // --------------------------------------------------------- task panel
}
