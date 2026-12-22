//! The date and time pickers the editors and settings share.

use super::*;

/// Hours and minutes to drag, in 5-minute steps, kept between two bounds.
/// Drawn tight, "09:00", as times read everywhere else.
pub(super) fn time_drag(
    ui: &mut egui::Ui,
    m: &mut i64,
    lo: i64,
    hi: i64,
    hour12: bool,
    muted: egui::Color32,
) {
    let (mut h, mut mm) = (*m / 60, *m % 60);
    clock_fields(ui, |ui| {
        ui.add(
            egui::DragValue::new(&mut h)
                .range(0..=24)
                .speed(0.1)
                .custom_formatter(|v, _| {
                    let v = v as i64;
                    if hour12 {
                        format!("{}", if v % 12 == 0 { 12 } else { v % 12 })
                    } else {
                        format!("{v:02}")
                    }
                }),
        );
        ui.label(":");
        ui.add(
            egui::DragValue::new(&mut mm)
                .range(0..=55)
                .speed(0.2)
                .custom_formatter(|v, _| format!("{:02}", v as i64 / 5 * 5)),
        );
    });
    if hour12 {
        ui.label(RichText::new(if h % 24 < 12 { "AM" } else { "PM" }).color(muted));
    }
    *m = (h * 60 + mm / 5 * 5).clamp(lo, hi);
}

/// The hour field, the colon and the minute field of a time, drawn close
/// together and each only as wide as its digits, so it reads "09:00".
pub(super) fn clock_fields<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.scope(|ui| {
        let s = ui.spacing_mut();
        s.item_spacing.x = theme::space::HAIR;
        s.interact_size.x = 0.0;
        s.button_padding.x = theme::space::TIGHT;
        add(ui)
    })
    .inner
}

/// How a date picker looks: the week's first day and a few colours.
#[derive(Clone, Copy)]
pub(crate) struct PickLook {
    pub first_day: u8,
    pub text: egui::Color32,
    pub muted: egui::Color32,
    pub side: egui::Color32,
    pub accent: egui::Color32,
}

impl App {
    pub(crate) fn pick_look(&self) -> PickLook {
        PickLook {
            first_day: self.data.prefs.first_day,
            text: self.pal.text,
            muted: self.pal.muted,
            side: self.pal.side,
            accent: self.pal.accent,
        }
    }
}

/// A calendar button that drops down a month to click a day in, the way
/// calendar apps pick dates. `cur` is the day shown picked (and the month
/// it opens on, else today's). Gives back the day clicked.
pub(crate) fn date_pick(
    ui: &mut egui::Ui,
    salt: &str,
    cur: Option<NaiveDate>,
    look: PickLook,
) -> Option<NaiveDate> {
    let b = ui
        .add(
            egui::Button::new(RichText::new(icons::CALENDAR).size(theme::size::BODY))
                .min_size(egui::vec2(24.0, 0.0)),
        )
        .on_hover_text(tr("Pick a date"));
    date_popup(ui, &b, salt, cur, look)
}

/// What was clicked in a [`small_month`].
#[derive(Default)]
pub(crate) struct MonthClick {
    /// a month back (-1) or on (1)
    step: i32,
    pub day: Option<NaiveDate>,
}

impl MonthClick {
    /// The first of the month to show next, from `first`, when an arrow was
    /// clicked.
    pub fn turn(&self, first: NaiveDate) -> Option<NaiveDate> {
        let m = chrono::Months::new(1);
        match self.step {
            0 => None,
            s if s > 0 => first.checked_add_months(m),
            _ => first.checked_sub_months(m),
        }
    }
}

/// The one small month of the app, in "go to date" and every date picker:
/// its name with an arrow to either side, six weeks of days to click, and
/// Today. Today has the same marker as in the views; the day `picked` has
/// the ring of a selected thing round it, and the days `shown` in the view
/// behind have a dot.
pub(crate) fn small_month(
    ui: &mut egui::Ui,
    salt: &str,
    first: NaiveDate,
    picked: Option<NaiveDate>,
    shown: &[NaiveDate],
    look: PickLook,
) -> MonthClick {
    use crate::controls::{compact, Btn};
    use chrono::Datelike;
    let today = Local::now().date_naive();
    let back =
        (first.weekday().num_days_from_sunday() as i64 - look.first_day as i64).rem_euclid(7);
    let start = first - Duration::days(back);
    let mut out = MonthClick::default();
    ui.set_width(7.0 * DAY.x);
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(first.format("%B %Y").to_string()).font(theme::bold(theme::size::BODY)),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            for (icon, tip, step) in [
                (icons::CHEVRON_RIGHT, tr("Next month"), 1),
                (icons::CHEVRON_LEFT, tr("Previous month"), -1),
            ] {
                let arrow = egui::Button::new(RichText::new(icon).size(theme::size::BODY));
                if ui.add(arrow.frame(false)).on_hover_text(tip).clicked() {
                    out.step = step;
                }
            }
        });
    });
    egui::Grid::new(ids::date_pick(salt).with("grid"))
        .spacing([0.0, 0.0])
        .min_col_width(DAY.x)
        .show(ui, |ui| {
            for i in 0..7 {
                let d = start + Duration::days(i);
                ui.vertical_centered(|ui| {
                    ui.label(
                        RichText::new(&d.format("%a").to_string()[..2])
                            .size(theme::size::CAPTION)
                            .color(look.muted),
                    )
                });
            }
            ui.end_row();
            for i in 0..42 {
                let d = start + Duration::days(i);
                let (r, resp) = ui.allocate_exact_size(DAY, egui::Sense::click());
                let on = picked == Some(d);
                let glow = ui.ctx().animate_bool_with_time(
                    ids::small_month_day((salt, i)),
                    resp.hovered(),
                    crate::motion::HOVER.secs(),
                );
                let p = ui.painter();
                if glow > 0.0 && d != today {
                    let wash = mix(look.side, look.text, 0.14 * glow);
                    p.circle_filled(r.center(), 11.0, wash);
                }
                let font = FontId::proportional(theme::size::SMALL);
                if d == today {
                    // inside the ring, when it is the picked day too
                    let h = if on { 18.0 } else { 22.0 };
                    crate::views::today_marker(p, r.center(), d.day().to_string(), font, h);
                } else {
                    let c = if d.month() != first.month() {
                        look.muted
                    } else {
                        look.text
                    };
                    p.text(
                        r.center(),
                        Align2::CENTER_CENTER,
                        d.day().to_string(),
                        font,
                        c,
                    );
                }
                if on {
                    let ring = Stroke::new(theme::stroke::FOCUS, look.accent);
                    p.circle_stroke(r.center(), 11.5, ring);
                }
                if d != today && shown.contains(&d) {
                    p.circle_filled(r.center_bottom() + egui::vec2(0.0, -2.0), 1.5, look.accent);
                }
                if resp.clicked() {
                    out.day = Some(d);
                }
                if i % 7 == 6 {
                    ui.end_row();
                }
            }
        });
    ui.horizontal(|ui| {
        if ui.add(compact(ui, Btn::Secondary, tr("Today"))).clicked() {
            out.day = Some(today);
        }
    });
    out
}

/// A day of a [`small_month`]: what takes the click.
const DAY: egui::Vec2 = egui::vec2(30.0, 26.0);

/// The month that drops down under `b`, any button, when it is clicked.
pub(crate) fn date_popup(
    ui: &mut egui::Ui,
    b: &egui::Response,
    salt: &str,
    cur: Option<NaiveDate>,
    look: PickLook,
) -> Option<NaiveDate> {
    use chrono::Datelike;
    let id = ids::date_pick(salt);
    let today = Local::now().date_naive();
    let open_on = cur.unwrap_or(today).with_day(1).unwrap_or(today);
    // the month shown starts at the picked day's each time it opens
    if b.clicked() {
        ui.data_mut(|d| d.insert_temp(id, open_on));
    }
    let mut out = None;
    egui::Popup::from_toggle_button_response(b)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .frame(egui::Frame::popup(ui.style()).inner_margin(theme::space::INSET))
        .show(|ui| {
            let first = ui.data(|d| d.get_temp::<NaiveDate>(id)).unwrap_or(open_on);
            let click = small_month(ui, salt, first, cur, &[], look);
            if let Some(to) = click.turn(first) {
                ui.data_mut(|d| d.insert_temp(id, to));
            }
            out = click.day;
            if out.is_some() {
                ui.close();
            }
        });
    out
}

/// Minutes after midnight as the clock shows them, e.g. 13:30 or 1:30 PM.
fn clock(m: i64, hour12: bool) -> String {
    let (h, mm) = (m.rem_euclid(24 * 60) / 60, m % 60);
    if hour12 {
        format!(
            "{}:{:02} {}",
            if h % 12 == 0 { 12 } else { h % 12 },
            mm,
            if h < 12 { "AM" } else { "PM" }
        )
    } else {
        format!("{h:02}:{mm:02}")
    }
}

/// A clock button that drops down a list of times every quarter hour,
/// from `lo` to `hi` minutes after midnight (`hi` past a day wraps), the
/// way calendar apps pick times. With `from` (an end time) each row also
/// says how long that makes it. Gives back the minutes picked.
pub(crate) fn time_pick(
    ui: &mut egui::Ui,
    salt: &str,
    cur: i64,
    lo: i64,
    hi: i64,
    from: Option<i64>,
    hour12: bool,
) -> Option<i64> {
    let b = ui
        .add(
            egui::Button::new(RichText::new(icons::CLOCK).size(theme::size::BODY))
                .min_size(egui::vec2(24.0, 0.0)),
        )
        .on_hover_text(tr("Pick a time"));
    let id = ids::time_pick(salt);
    if b.clicked() {
        ui.data_mut(|d| d.insert_temp(id, true));
    }
    // an end past midnight sits a day on in the list
    let cur = if cur < lo { cur + 24 * 60 } else { cur };
    let mut out = None;
    egui::Popup::from_toggle_button_response(&b)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            let jump = ui.data_mut(|d| d.remove_temp::<bool>(id)).unwrap_or(false);
            egui::ScrollArea::vertical()
                .max_height(260.0)
                .show(ui, |ui| {
                    ui.set_min_width(if from.is_some() { 150.0 } else { 100.0 });
                    // a start on the quarter hour, an end a quarter after its start
                    let first = if from.is_some() {
                        lo
                    } else {
                        (lo + 14) / 15 * 15
                    };
                    let mut m = first;
                    while m <= hi {
                        let mut text = clock(m, hour12);
                        if let Some(f) = from {
                            let len = m - f;
                            let dur = if len < 60 {
                                trf("{} min", &[&len])
                            } else if len % 60 == 0 {
                                trf("{} h", &[&(len / 60)])
                            } else {
                                trf("{} h {} min", &[&(len / 60), &(len % 60)])
                            };
                            text = format!("{text}  ({dur})");
                        }
                        let on = m == cur;
                        let r = crate::controls::pick(ui, on, text);
                        // opens on the time picked, or the nearest quarter to it
                        if jump && (on || (m <= cur && cur < m + 15)) {
                            r.scroll_to_me(Some(Align::Center));
                        }
                        if r.clicked() {
                            out = Some(m);
                        }
                        m += 15;
                    }
                });
            if out.is_some() {
                ui.close();
            }
        });
    out
}

/// A YYYY-MM-DD box with the date picker beside it. Empty, it shows
/// today's date in the shape it takes.
pub(crate) fn date_field(
    ui: &mut egui::Ui,
    salt: &str,
    text: &mut String,
    width: f32,
    look: PickLook,
) {
    let example = App::now().date().format("%Y-%m-%d").to_string();
    ui.add(
        egui::TextEdit::singleline(text)
            .hint_text(example)
            .desired_width(width),
    );
    let cur = NaiveDate::parse_from_str(text.trim(), "%Y-%m-%d").ok();
    if let Some(d) = date_pick(ui, salt, cur, look) {
        *text = d.to_string();
    }
}
