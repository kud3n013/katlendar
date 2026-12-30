//! What is drawn in the main window: toolbar, task list and calendar views.

use crate::icons;
use crate::ids;
use crate::model::*;
use crate::motion;
use crate::strings::{tr, trf};
use crate::theme;
use crate::{
    fill_squircle, mix, rgb, stroke_squircle, App, Cmd, CreateEdit, CreateKind, Drag, Palette,
};
use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime, Timelike};
use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, FontId, Layout, Margin, PointerButton, Pos2, Rect,
    RichText, Sense, Stroke, StrokeKind,
};

impl App {
    fn calendar_deadlines(&self, day: NaiveDate) -> Vec<u64> {
        if self.data.prefs.due_on_calendar {
            self.data.deadlines_on(day)
        } else {
            Vec::new()
        }
    }
}

mod agenda;
mod keyboard;
pub use keyboard::{Block, Stop};
mod menu;
mod month;
#[cfg(test)]
mod tests;
mod time_grid;
pub use menu::{block_context_menu, context_menu, menu_on, Menu};

/// How much of a skipped block shows through.
const SKIPPED_OPACITY: f32 = 0.45;
/// Empty room under the last hour, so a block's bottom edge can be grabbed
/// without landing on the window's resize border.
const GRID_BOTTOM_PAD: f32 = 24.0;

#[derive(Clone)]
struct Item {
    id: u64,
    rect: Rect,
    title: String,
    sub: String,
    color: Color32,
    /// a gradient over the block, corner by corner, in place of `color`
    grad: Option<[Color32; 4]>,
    task: Option<(u64, bool)>,
    draft: bool,
    past: bool,
    /// set aside: greyed, see-through, under the other blocks
    skipped: bool,
}

/// A deadline let go in the hours: its session is planned there once the
/// person says so.
pub struct DuePlan {
    pub task: u64,
    pub start: NaiveDateTime,
    /// where its block was last drawn, to fly back from when it is not
    pub at: Rect,
}

/// The deadlines on the all-day rows as last drawn, so they can glide to a
/// new place, fade in when they come into view and fade out when they go.
#[derive(Default)]
pub struct DueChips {
    /// each one's place (from the top left of the day columns), title, and
    /// whether it was only the gap held open for one being carried
    last: std::collections::HashMap<u64, (Rect, String, bool)>,
    /// when each one came into view
    born: std::collections::HashMap<u64, f64>,
    /// ones gone from view, fading out where they were
    gone: Vec<(Rect, String, f64)>,
    /// the first day, number of days and column width they were laid out for
    geom: Option<(NaiveDate, usize, i32)>,
    /// the all-day area as last drawn
    head: Option<Rect>,
    /// one to fly back to its day from a place on screen, and until when
    pub from: Option<(u64, Rect)>,
    flight: Option<(u64, f64)>,
}

/// Where one day's stretch of a frame was painted.
struct FrameBox {
    id: u64,
    day: NaiveDate,
    rect: Rect,
    /// the name label, double-clicked to edit the frame
    label: Rect,
    color: Color32,
    /// left out on this day: shown grey, and takes no tasks
    skipped: bool,
}

/// Draws one calendar block. Plain events are filled with their colour and
/// carry dark text (on a dark theme: a deeper tint under light text); task
/// sessions are a wash with a coloured bar and a box to
/// tick. Both carry the same coloured edge, so the shape reads against the
/// page. `hover` is 0..1 and brightens the block. `fade` is how far it has
/// gone grey (finished or skipped) and how far see-through (skipped), each
/// 0..1, so the change can fade in and out.
/// Gives back where its words are.
fn draw_item(
    p: &egui::Painter,
    pal: &Palette,
    it: &Item,
    selected: bool,
    hover: f32,
    fade: Fade,
) -> [Rect; 2] {
    let r = it.rect.shrink2(vec2(1.0, 0.0));
    let done = matches!(it.task, Some((_, true)));
    let is_task = it.task.is_some();
    // a finished task goes grey; a skipped event goes grey and see-through
    let g = fade.grey;
    let to_grey = |c: Color32| mix(c, mix(pal.muted, pal.bg, 0.35), g);
    let grey = Item {
        color: to_grey(it.color),
        grad: it.grad.filter(|_| g < 1.0).map(|c| c.map(to_grey)),
        ..it.clone()
    };
    let it = &grey;
    let mut faded = p.clone();
    if !selected && fade.see_through > 0.0 {
        faded.multiply_opacity(1.0 - (1.0 - SKIPPED_OPACITY) * fade.see_through);
    }
    let p = &faded;
    // the fill a colour gives: a task's a wash of it, an event's a soft tint
    let fill_of = |c: Color32| -> Color32 {
        if is_task {
            // a gradient's colours need a stronger wash to tell apart
            let wash = if it.grad.is_some() {
                0.26 - 0.12 * g
            } else {
                0.14
            };
            let base = mix(
                pal.bg,
                c,
                if it.draft || it.past {
                    wash * 0.6
                } else {
                    wash
                },
            );
            mix(base, c, 0.10 * hover)
        } else if pal.dark {
            // a deeper tint of the colour under `text`, as the all-day chips
            let base = theme::dark_tint(
                pal.bg,
                pal.text,
                c,
                theme::DARK_TINT + if selected { 0.1 } else { 0.0 } + 0.1 * hover,
            );
            if it.draft || it.past {
                mix(pal.bg, base, 0.55)
            } else {
                base
            }
        } else {
            // selected or hovered it is stronger, as far as its text allows
            let rest = if selected { 1.0 } else { 0.5 };
            let base = theme::light_tint(c, rest + (1.0 - rest) * 0.5 * hover);
            if it.draft || it.past {
                mix(pal.bg, base, 0.45 + 0.3 * hover)
            } else {
                base
            }
        }
    };
    let fill = fill_of(it.color);
    let (text, sub) = if is_task {
        (
            mix(if it.past { pal.muted } else { pal.text }, pal.muted, g),
            // on the darker end of a gradient's wash too
            it.grad
                .unwrap_or([it.color; 4])
                .into_iter()
                .fold(pal.muted, |c, end| {
                    theme::readable(c, pal.text, fill_of(end))
                }),
        )
    } else if pal.dark {
        (pal.text, theme::dark_sub(pal.text, fill))
    } else {
        (theme::INK, theme::light_sub(fill))
    };
    match it.grad {
        Some(g) => theme::fill_gradient_squircle(p, r, theme::radius::BLOCK, g.map(fill_of)),
        None => fill_squircle(p, r, theme::radius::BLOCK, fill),
    }
    // the same edge weight as a task's, which is the colour at 75% on the page
    // against a pale wash. An event's fill is already that strong, so that
    // mix disappears against it: darken the colour toward black on a light
    // theme, and use the colour itself on a dark theme, where it is brighter
    // than the tint. Selection draws over it.
    let edge = if selected {
        pal.text
    } else if is_task {
        mix(pal.bg, it.color, 0.75)
    } else if pal.dark {
        it.color
    } else {
        mix(it.color, Color32::BLACK, 0.35)
    };
    stroke_squircle(
        p,
        r.shrink(0.5),
        theme::radius::BLOCK,
        Stroke::new(if selected { 1.5 } else { 1.0 }, edge),
    );
    let mut x = r.left() + 6.0;
    let tall = r.height() >= 36.0;
    if is_task {
        if r.width() > 14.0 {
            let bar = Rect::from_min_max(
                pos2(r.left() + 4.0, r.top() + 4.0),
                pos2(r.left() + 7.0, r.bottom() - 4.0),
            );
            p.rect_filled(bar, 1.5, it.color);
        }
        x = r.left() + 12.0;
    }
    let clip = p.with_clip_rect(r.shrink(2.0).intersect(p.clip_rect()));
    let title = if it.title.is_empty() {
        tr("New event")
    } else {
        &it.title
    };
    let title_font = theme::bold(theme::size::LABEL);
    let mut ty = r.top() + 2.5;
    let mut time = Rect::NOTHING;
    if tall {
        time = text_fit(
            &clip,
            pos2(x, r.top() + 3.0),
            Align2::LEFT_TOP,
            &it.sub,
            FontId::proportional(theme::size::SMALL),
            sub,
            r.right() - 4.0,
        );
        ty = r.top() + 18.0;
    }
    let mut tx = x;
    if is_task {
        let c = Rect::from_min_size(pos2(x, ty + 1.5), vec2(12.0, 12.0));
        // the same squircle as the task panel's tick, in the block's colour
        crate::controls::paint_tick_box(
            &clip,
            c,
            done,
            crate::controls::TickLook {
                fill: it.color,
                edge: mix(pal.muted, pal.text, 0.5),
                side: pal.bg,
                hot: 0.0,
            },
        );
        tx = c.right() + 7.0;
    }
    let font = if !tall && r.height() < 20.0 {
        theme::bold(theme::size::CAPTION)
    } else {
        title_font
    };
    let name = text_fit(
        &clip,
        pos2(tx, ty),
        Align2::LEFT_TOP,
        title,
        font,
        text,
        r.right() - 4.0,
    );
    [time, name]
}

/// Today's marker, the same in every view and small month: `text` on an
/// `accent` capsule `h` tall, round when the text is short (a day's number).
/// Longer text gets half the height as room at each side. Gives back where
/// it is.
pub(crate) fn today_marker(
    p: &egui::Painter,
    center: Pos2,
    text: impl Into<String>,
    font: FontId,
    h: f32,
) -> Rect {
    let accent = crate::controls::accent(p.ctx());
    let ink = theme::on(accent);
    let g = p.layout_no_wrap(text.into(), font, ink);
    let tw = g.size().x;
    let w = if tw + 2.0 * theme::space::HAIR <= h {
        h
    } else {
        tw + h
    };
    let r = Rect::from_center_size(center, vec2(w, h));
    p.rect_filled(r, h / 2.0, accent);
    p.galley(r.center() - g.size() / 2.0, g, ink);
    r
}

/// An all-day event's chip fill: the colour at `strength` on `bg` in light,
/// and in dark the same tint as a timed block's (`theme::dark_tint`), so its
/// `text` title reads alike everywhere.
fn chip_fill(pal: &Palette, color: Color32, strength: f32) -> Color32 {
    if pal.dark {
        theme::dark_tint(pal.bg, pal.text, color, strength.min(theme::DARK_TINT))
    } else {
        mix(pal.bg, color, strength)
    }
}

/// A block drawn as on the calendar, for a preview: a task's when `task`.
/// Text on one line that ends in "…" where it would pass `right`, rather
/// than being cut off by the block's edge.
pub(crate) fn text_fit(
    p: &egui::Painter,
    pos: Pos2,
    align: Align2,
    text: impl Into<String>,
    font: FontId,
    color: Color32,
    right: f32,
) -> Rect {
    let mut job = egui::text::LayoutJob::simple_singleline(text.into(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width((right - pos.x).max(0.0));
    let g = p.layout_job(job);
    let at = align.anchor_size(pos, g.size()).min;
    let r = Rect::from_min_size(at, g.size());
    p.galley(at, g, color);
    r
}

pub(crate) fn sample_block(
    p: &egui::Painter,
    pal: &Palette,
    rect: Rect,
    title: &str,
    sub: &str,
    paint: BlockPaint,
    task: bool,
) {
    let (color, grad) = match paint {
        BlockPaint::Solid(c) => (rgb(c), None),
        BlockPaint::Gradient(g) => (rgb(g[0]), Some(g.map(rgb))),
    };
    let it = Item {
        id: 0,
        rect,
        title: title.into(),
        sub: sub.into(),
        color,
        grad,
        task: task.then_some((0, false)),
        draft: false,
        past: false,
        skipped: false,
    };
    draw_item(p, pal, &it, false, 0.0, Fade::default());
}

/// How far a block has gone grey and see-through, each 0..1.
#[derive(Clone, Copy, Default)]
struct Fade {
    grey: f32,
    see_through: f32,
}

/// 0..1 towards `on`, fading when it changes; it starts where it is, so
/// nothing fades on the first sight of it.
fn fade_to(ctx: &egui::Context, key: impl std::hash::Hash + std::fmt::Debug, on: bool) -> f32 {
    ctx.animate_bool_with_time(ids::greyed(key), on, motion::LONG.secs())
}

/// Where the tick box of a task session sits inside its block.
fn check_rect(r: Rect) -> Rect {
    let ty = if r.height() >= 36.0 {
        r.top() + 18.0
    } else {
        r.top() + 2.5
    };
    Rect::from_min_size(pos2(r.left() + 12.0, ty + 1.5), vec2(12.0, 12.0))
}

pub fn midnight(d: NaiveDate) -> NaiveDateTime {
    d.and_hms_opt(0, 0, 0).unwrap()
}

/// mode: -1 floor, 0 nearest, 1 ceil
fn snap_dt(t: NaiveDateTime, snap: i64, mode: i8) -> NaiveDateTime {
    let m = t.hour() as i64 * 60 + t.minute() as i64;
    let s = match mode {
        -1 => m / snap * snap,
        1 => (m + snap - 1) / snap * snap,
        _ => (m + snap / 2) / snap * snap,
    };
    midnight(t.date()) + Duration::minutes(s)
}
