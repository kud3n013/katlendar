//! The toolbar above the grid, with its calendars and view menus and the
//! quick jump.

use super::*;

fn month_range(first: NaiveDate, last: NaiveDate, tiny: bool) -> (String, Option<i32>) {
    if first.year() != last.year() {
        let fmt = if tiny { "%b ’%y" } else { "%b %Y" };
        return (
            format!("{} – {}", first.format(fmt), last.format(fmt)),
            None,
        );
    }
    let month = if first.month() != last.month() {
        format!("{} – {}", first.format("%b"), last.format("%b"))
    } else {
        first.format("%B").to_string()
    };
    (month, (!tiny).then(|| last.year()))
}

impl App {
    /// The small month for jumping to a date.
    fn ui_quick_nav(&mut self, ctx: &egui::Context, at: egui::Pos2) {
        let a = ctx.animate_bool_with_time(ids::quick_nav(), self.quick_nav, motion::NORMAL.secs());
        if a <= 0.0 {
            return;
        }
        let first = self.anchor.with_day(1).unwrap();
        let (shown, look) = (self.visible_days(), self.pick_look());
        let mut click = crate::dialogs::MonthClick::default();
        egui::Area::new(ids::quick_nav_area())
            .fixed_pos(at + vec2(0.0, (1.0 - a) * 12.0))
            .constrain(true)
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                ui.set_opacity(a);
                egui::Frame::popup(ui.style())
                    .inner_margin(theme::space::INSET)
                    .show(ui, |ui| {
                        click = crate::dialogs::small_month(ui, "go to", first, None, &shown, look);
                    });
            });
        if let Some(d) = click.turn(first).or(click.day) {
            self.anchor = d;
        }
    }

    /// What is not up to date, one line each: its name, why, and when it was
    /// last read. Empty when all is well.
    pub(crate) fn sync_trouble_lines(&self) -> Vec<String> {
        const MOST: usize = 5;
        let mut lines: Vec<String> = vec![];
        for t in self.data.sync_troubles() {
            let when = match &t.last {
                Some(last) => trf("Last updated {}.", &[last]),
                None => tr("Never updated so far.").to_string(),
            };
            let why = crate::sync::plain(&t.why);
            lines.push(format!("{}: {} {}", t.name, why, when));
        }
        for (id, why) in &self.sync.unsaved {
            if let Some(a) = self.data.account(*id).filter(|a| a.error.is_none()) {
                lines.push(format!("{}: {}", a.label(), crate::sync::plain(why)));
            }
        }
        if lines.len() > MOST {
            let rest = lines.len() - MOST;
            lines.truncate(MOST);
            lines.push(trf("+{} more", &[&rest]));
        }
        lines
    }

    /// A warning sign while something is not synced. It stays until a sync
    /// works, says what is wrong, and opens the settings where it is mended.
    fn sync_mark(&mut self, ui: &mut egui::Ui) {
        let lines = self.sync_trouble_lines();
        if lines.is_empty() {
            return;
        }
        let warn = theme::warning(self.pal.dark);
        let c = (self.pal.bg, warn, warn);
        let tip = format!("{}\n{}", tr("Not up to date"), lines.join("\n"));
        if icon_btn(ui, icons::ALERT, 16.0, &tip, c).clicked() {
            self.open_settings(crate::settings::Page::Calendars);
        }
    }

    /// The button and menu that show and hide calendars.
    fn calendars_menu(&mut self, ui: &mut egui::Ui, c: (Color32, Color32, Color32)) {
        let tip = tr("Calendars: show, hide, refresh");
        let b = icon_btn(ui, icons::LAYERS, 16.0, tip, c);
        // for a picture of the menu, opened once the window has its size
        if self.frames == 40 && self.demo_menu.as_deref() == Some("calendars") {
            egui::Popup::open_id(ui.ctx(), egui::Popup::default_response_id(&b));
        }
        let menu = egui::Popup::menu(&b);
        // several can be ticked in one go
        let close = egui::PopupCloseBehavior::CloseOnClickOutside;
        menu.close_behavior(close).show(|ui| {
            let mut m = Menu::start(ui);
            m.heading(ui, tr("Calendars"));
            let room = crate::choices::room_beside(ui.ctx(), b.rect);
            let all = Choices::calendars(&self.data, |_| true);
            let shows = |id| self.data.calendar(id).is_some_and(|c| c.visible);
            let hit = all.toggles(ui, &m, room, shows);
            if let Some(c) = hit.and_then(|id| self.data.calendar_mut(id)) {
                c.visible = !c.visible;
                self.commit();
            }
            m.line(ui);
            if m.item(ui, icons::PLUS, tr("Subscribe to a calendar…"), false)
                .clicked()
            {
                self.open_settings(crate::settings::Page::Calendars);
                ui.close();
            }
            let again = tr("Reads everything from your accounts again, not only what changed. What you changed here is sent first.");
            for (cmd, icon, label, tip) in [
                (Cmd::Refresh, icons::REFRESH, tr("Refresh"), ""),
                (Cmd::Resync, icons::RESYNC, tr("Re-sync"), again),
            ] {
                let keys = self.menu_keys(cmd);
                let mut row = m.item_keys(ui, icon, label, &keys, false);
                if !tip.is_empty() {
                    row = row.on_hover_text(tip);
                }
                if row.clicked() {
                    let ctx = ui.ctx().clone();
                    self.run(&ctx, cmd);
                    ui.close();
                }
            }
            m.end(ui);
        });
    }

    /// The button and menu that pick the view: day, week, month and so on.
    fn view_menu(&mut self, ui: &mut egui::Ui) {
        let words = RichText::new(format!("{}  {}", self.view.label(), icons::CHEVRON_DOWN))
            .size(theme::size::LABEL)
            .color(self.pal.muted);
        // a ghost button, filled as when hovered while its menu is open
        let mut b = egui::Button::new(words).frame_when_inactive(false);
        let id = ui.next_auto_id().with("popup");
        if egui::Popup::is_id_open(ui.ctx(), id) {
            b = b
                .frame_when_inactive(true)
                .fill(ui.visuals().widgets.hovered.weak_bg_fill);
        }
        let b = ui.add(b).on_hover_text(tr("Calendar view"));
        egui::Popup::menu(&b).id(id).show(|ui| {
            let mut m = Menu::start(ui);
            for (v, icon, cmd) in [
                (View::Days(1), icons::SUN, Cmd::ViewDay),
                (View::Week, icons::CALENDAR_DAYS, Cmd::ViewWeek),
                (View::Month, icons::CALENDAR, Cmd::ViewMonth),
                (View::Agenda, icons::ALIGN_LEFT, Cmd::ViewAgenda),
                (View::TwoWeeks, icons::CALENDAR_DAYS, Cmd::ViewTwoWeeks),
            ] {
                let keys = self.menu_keys(cmd);
                if m.pick(ui, self.view == v, (icon, None), &v.label(), &keys)
                    .clicked()
                {
                    self.view = v;
                    ui.close();
                }
            }
            m.line(ui);
            m.sub(ui, icons::CALENDAR_DAYS, tr("Number of days"), |ui| {
                let s = Menu::start(ui);
                for v in (2..=9).map(View::Days) {
                    let icon = (icons::CALENDAR_DAYS, None);
                    if s.pick(ui, self.view == v, icon, &v.label(), "").clicked() {
                        self.view = v;
                        ui.close();
                    }
                }
                s.end(ui);
            });
            m.end(ui);
        });
    }

    // ------------------------------------------------------------ top bar

    /// The words of [`Self::date_title`], laid out.
    fn date_words(
        &self,
        ui: &egui::Ui,
        month: &str,
        year: Option<i32>,
    ) -> std::sync::Arc<egui::Galley> {
        let (muted, text) = (self.pal.muted, self.pal.text);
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
        ui.fonts_mut(|f| f.layout_job(job))
    }

    /// How wide [`Self::date_title`] gets.
    fn date_title_w(&self, ui: &egui::Ui, month: &str, year: Option<i32>) -> f32 {
        self.date_words(ui, month, year).size().x + 2.0 * theme::space::ITEM
    }

    /// The dates on screen, `month` in bold and then `year`, with a
    /// chevron: a ghost button that opens the small month to go to a date.
    fn date_title(&self, ui: &mut egui::Ui, month: &str, year: Option<i32>) -> egui::Response {
        let (bg, text) = (self.pal.bg, self.pal.text);
        let galley = self.date_words(ui, month, year);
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
        focus_button(ui, &resp, tr("Go to a date"));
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
                    let from = ui.cursor().left();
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
                    // the dates shown, as long as they fit before the menus at
                    // the far end, whose width is known from the frame before;
                    // clicking them opens the small month
                    let menus = ui.data(|d| d.get_temp::<f32>(ids::header_menus()));
                    let room = ui.available_width() - menus.unwrap_or(120.0);
                    let roomy = ui.available_width() + ui.cursor().left() - from >= 560.0;
                    let title = [!roomy, true]
                        .into_iter()
                        .map(|tiny| month_range(first, last, tiny))
                        .chain([(first.format("%b").to_string(), None)])
                        .find(|(m, y)| self.date_title_w(ui, m, *y) <= room);
                    if let Some((month, year)) = title {
                        let r = self.date_title(ui, &month, year);
                        if r.clicked() {
                            self.quick_nav = !self.quick_nav;
                        }
                        go_at = r.rect.left_bottom() + vec2(0.0, theme::space::SNUG);
                    }
                    // the view menu sits in the far corner
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        self.view_menu(ui);
                        self.calendars_menu(ui, c);
                        self.sync_mark(ui);
                        let w = ui.max_rect().right() - ui.cursor().right();
                        ui.data_mut(|d| d.insert_temp(ids::header_menus(), w));
                        self.focus_in_header(ui);
                    });
                });
            });
        let ctx = ui.ctx().clone();
        self.ui_quick_nav(&ctx, go_at);
    }

    // --------------------------------------------------------- task panel
}

#[test]
fn new_year_names_both_years() {
    let first = NaiveDate::from_ymd_opt(2026, 12, 27).unwrap();
    let last = first + Duration::days(6);
    assert_eq!(
        month_range(first, last, false),
        ("Dec 2026 – Jan 2027".into(), None)
    );
    assert_eq!(
        month_range(first, last, true),
        ("Dec ’26 – Jan ’27".into(), None)
    );
    assert_eq!(
        month_range(first, first, false),
        ("December".into(), Some(2026))
    );
}
