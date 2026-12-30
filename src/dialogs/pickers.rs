//! The date and time pickers the editors and settings share.

use super::*;

/// Minutes in a day.
const DAY_MIN: i64 = 24 * 60;

/// The one "from – to" row of times, in minutes after the midnight `start`
/// is on, with how long that is after it. A new start keeps the length.
/// An end at or before the start is on the next day where `overnight`
/// allows it; else the end stays on the day, a quarter hour on at least.
pub(super) fn time_range(
    ui: &mut egui::Ui,
    salt: &str,
    start: &mut i64,
    end: &mut i64,
    overnight: bool,
    hour12: bool,
    muted: egui::Color32,
) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = theme::space::SNUG;
        let typed = clock_field(ui, *start, 23, overnight, hour12, muted);
        let picked = time_pick(
            ui,
            &format!("{salt}start"),
            *start,
            0,
            DAY_MIN - 15,
            None,
            hour12,
        );
        if let Some(v) = picked.or(typed) {
            let len = *end - *start;
            *start = v;
            *end = v + len;
            if !overnight {
                *start = v.min(DAY_MIN - 15);
                *end = (*start + len).min(DAY_MIN);
            }
        }
        ui.label(RichText::new(tr("to")).color(muted));
        let typed = clock_field(ui, *end, 24, overnight, hour12, muted);
        let picked = time_pick(
            ui,
            &format!("{salt}end"),
            *end,
            *start + 15,
            if overnight { *start + DAY_MIN } else { DAY_MIN },
            Some(*start),
            hour12,
        );
        if let Some(v) = picked.or(typed) {
            *end = end_at(*start, v, overnight);
        }
        let len = fmt_duration(*end - *start);
        ui.label(RichText::new(len).color(muted).size(theme::size::SMALL));
    });
}

/// The end, in minutes after the start's midnight, for the time of day `v`.
fn end_at(start: i64, v: i64, overnight: bool) -> i64 {
    match v.rem_euclid(DAY_MIN) {
        v if overnight && v <= start => v + DAY_MIN,
        v if overnight => v,
        0 => DAY_MIN,
        v => v.max(start + 15),
    }
}

/// The hour and the minute of the time `m`, to type or drag, drawn tight,
/// "09:00", as times read everywhere else. A drag moves the minutes in
/// steps of 5. `live` takes what is typed letter by letter, else once it is
/// complete. Gives back the time when it was changed.
fn clock_field(
    ui: &mut egui::Ui,
    m: i64,
    last_hour: i64,
    live: bool,
    hour12: bool,
    muted: egui::Color32,
) -> Option<i64> {
    let (h, mm) = (m / 60 % 24, m % 60);
    let (mut new_h, mut new_mm) = (h, mm);
    ui.scope(|ui| {
        // close together, and each only as wide as its digits
        let s = ui.spacing_mut();
        s.item_spacing.x = theme::space::HAIR;
        s.interact_size.x = 0.0;
        s.button_padding.x = theme::space::TIGHT;
        ui.add(
            egui::DragValue::new(&mut new_h)
                .range(0..=last_hour)
                .speed(0.1)
                .update_while_editing(live)
                .custom_formatter(|v, _| {
                    let v = v as i64 % 24;
                    if hour12 {
                        format!("{}", if v % 12 == 0 { 12 } else { v % 12 })
                    } else {
                        format!("{v:02}")
                    }
                })
                .custom_parser(|t| typed_hour(t, hour12.then_some(h >= 12)).map(|h| h as f64)),
        );
        ui.label(":");
        let minutes = ui.add(
            egui::DragValue::new(&mut new_mm)
                .range(0..=59)
                .speed(0.25)
                .update_while_editing(live)
                .custom_formatter(|v, _| format!("{:02}", v as i64)),
        );
        if minutes.dragged() && new_mm != mm {
            new_mm = new_mm / 5 * 5;
        }
        if hour12 {
            ui.label(RichText::new(if h < 12 { "AM" } else { "PM" }).color(muted));
        }
    });
    ((new_h, new_mm) != (h, mm)).then_some(new_h * 60 + new_mm)
}

/// The hour that `text` says. On a 12-hour clock (`pm` tells the half of
/// the day it shows now) 1 to 12 stay in that half, unless "am" or "pm" is
/// typed after them.
fn typed_hour(text: &str, pm: Option<bool>) -> Option<i64> {
    let text = text.trim().to_lowercase();
    let digits = text.trim_end_matches(|c: char| !c.is_ascii_digit());
    let half = text[digits.len()..].trim_start();
    let n: i64 = digits.parse().ok()?;
    let Some(pm) = pm.filter(|_| (1..=12).contains(&n)) else {
        return Some(n);
    };
    let pm = half.starts_with('p') || (pm && !half.starts_with('a'));
    Some(n % 12 + if pm { 12 } else { 0 })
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
fn time_pick(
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
                            text = format!("{text}  ({})", fmt_duration(m - f));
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

/// How wide the box of a typed date is.
pub(super) const DATE_W: f32 = 84.0;

/// How wide a due date's row is with everything on one line.
const DUE_ROW_W: f32 = 300.0;

/// The due date, with the days most used beside it.
pub(super) fn due_field(ui: &mut egui::Ui, salt: &str, text: &mut String, look: PickLook) {
    use crate::controls::{compact, Btn};
    let today = App::now().date();
    let days = |ui: &mut egui::Ui, text: &mut String| {
        for (name, day) in [
            (tr("Today"), today),
            (tr("Tomorrow"), today + Duration::days(1)),
        ] {
            if ui.add(compact(ui, Btn::Secondary, name)).clicked() {
                *text = day.to_string();
            }
        }
        if !text.is_empty()
            && ui
                .add(compact(ui, Btn::Ghost, icons::X))
                .on_hover_text(tr("No due date"))
                .clicked()
        {
            text.clear();
        }
    };
    // in a narrow popup the buttons have a line of their own
    let narrow = ui.available_width() < DUE_ROW_W;
    ui.vertical(|ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = theme::space::SNUG;
            date_field(ui, salt, text, DATE_W, look);
            if !narrow {
                days(ui, text);
            }
        });
        if narrow {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = theme::space::SNUG;
                days(ui, text);
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_end_before_its_start_is_the_next_day_only_overnight() {
        let nine = 9 * 60;
        assert_eq!(end_at(nine, 10 * 60, true), 10 * 60);
        assert_eq!(end_at(nine, 60, true), DAY_MIN + 60);
        assert_eq!(end_at(nine, nine, true), DAY_MIN + nine);
        assert_eq!(end_at(nine, 60, false), nine + 15);
        assert_eq!(end_at(nine, DAY_MIN, false), DAY_MIN);
    }

    #[test]
    fn a_typed_hour_keeps_its_half_of_the_day() {
        assert_eq!(typed_hour("9", None), Some(9));
        assert_eq!(typed_hour("9", Some(true)), Some(21));
        assert_eq!(typed_hour("12", Some(false)), Some(0));
        assert_eq!(typed_hour("9 am", Some(true)), Some(9));
        assert_eq!(typed_hour("9p", Some(false)), Some(21));
        assert_eq!(typed_hour("14", Some(false)), Some(14));
        assert_eq!(typed_hour("", Some(false)), None);
    }
}
