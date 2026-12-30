//! How things look: the palette, the colours that mean something, the text
//! sizes and the corner radii. Drawing code names a role from here instead
//! of writing a number, so the same thing looks the same everywhere.

use eframe::egui::{self, Color32, FontId};

// ---- colours that mean the same in light and dark ----

/// the app's own colour: selection, the current choice
pub const ACCENT: Color32 = Color32::from_rgb(0x62, 0x5e, 0xfc);
/// text on an [`ACCENT`] fill (4.6:1)
pub const ON_ACCENT: Color32 = Color32::WHITE;
/// Text on a `fill` of the person's own colour, such as their main colour:
/// white where it reads (4.5:1), else white or [`INK`], whichever reads better.
pub fn on(fill: Color32) -> Color32 {
    let white = contrast(ON_ACCENT, fill);
    if white >= 4.5 || white >= contrast(INK, fill) {
        ON_ACCENT
    } else {
        INK
    }
}
/// deleting, removing, errors, overdue: a fill under white text, or text on
/// a light surface (4.5:1 either way). On a dark surface text uses
/// [`danger`] instead.
pub const DANGER: Color32 = Color32::from_rgb(0xd1, 0x43, 0x43);
/// red text on a dark surface (4.9:1 on the dark background)
const DANGER_ON_DARK: Color32 = Color32::from_rgb(0xeb, 0x62, 0x62);

/// Red for text and icons that read 4.5:1 on this theme's surfaces.
pub fn danger(dark: bool) -> Color32 {
    if dark {
        DANGER_ON_DARK
    } else {
        DANGER
    }
}
/// connected, working
pub const SUCCESS: Color32 = Color32::from_rgb(0x4c, 0xc3, 0x7a);
/// due today or soon
pub const WARNING: Color32 = Color32::from_rgb(0xff, 0x8f, 0x1e);
/// the same darker, so an icon reads 3:1 on a light background
const WARNING_ON_LIGHT: Color32 = Color32::from_rgb(0xc7, 0x6b, 0x00);

/// Orange for an icon that warns, on this theme's surfaces.
pub fn warning(dark: bool) -> Color32 {
    if dark {
        WARNING
    } else {
        WARNING_ON_LIGHT
    }
}
/// the line at the current time
pub const NOW: Color32 = Color32::from_rgb(0xea, 0x43, 0x35);
/// dark text on a light block
pub const INK: Color32 = Color32::from_rgb(0x10, 0x20, 0x26);

/// The colours that change with light and dark.
pub struct Palette {
    pub dark: bool,
    pub bg: Color32,
    pub side: Color32,
    pub rail: Color32,
    pub border: Color32,
    pub border_minor: Color32,
    pub text: Color32,
    /// secondary text and a field's placeholder: 4.5:1 on `bg`, `rail`,
    /// `raised` and `fill`
    pub muted: Color32,
    pub accent: Color32,
    /// the accent as text or an icon on the page: [`accent_text`]
    pub accent_text: Color32,
    /// menus, popups and windows that sit above the page
    pub raised: Color32,
    /// a secondary button, field or combo at rest
    pub fill: Color32,
    /// the same, under the pointer
    pub fill_hover: Color32,
    /// the edge of a checkbox, radio or field at rest: 3:1 against `bg`,
    /// `rail` and `raised`, so the control can be found before it is focused
    pub control_edge: Color32,
    /// red text and icons
    pub danger: Color32,
    pub today: Color32,
    pub weekend: Color32,
    pub now: Color32,
}

impl Palette {
    pub fn new(dark: bool) -> Self {
        if dark {
            Palette {
                dark,
                bg: Color32::from_rgb(0x22, 0x22, 0x22),
                side: Color32::from_rgb(0x1c, 0x1c, 0x1c),
                rail: Color32::from_rgb(0x1c, 0x1c, 0x1c),
                border: Color32::from_rgb(0x3a, 0x3a, 0x3a),
                border_minor: Color32::from_rgb(0x30, 0x30, 0x30),
                text: Color32::from_rgb(0xf4, 0xf4, 0xf5),
                muted: Color32::from_rgb(0x9c, 0x9b, 0xa6),
                accent: ACCENT,
                accent_text: accent_text(ACCENT, dark),
                raised: Color32::from_rgb(0x2a, 0x2a, 0x2a),
                fill: Color32::from_rgb(0x34, 0x34, 0x3a),
                fill_hover: Color32::from_rgb(0x3e, 0x3e, 0x46),
                control_edge: Color32::from_rgb(0x75, 0x75, 0x7b),
                danger: danger(true),
                today: Color32::from_rgb(0x2a, 0x2d, 0x35),
                weekend: Color32::from_rgb(0x29, 0x29, 0x29),
                now: NOW,
            }
        } else {
            Palette {
                dark,
                bg: Color32::WHITE,
                side: Color32::WHITE,
                rail: Color32::from_rgb(0xf7, 0xf7, 0xf7),
                border: Color32::from_rgb(0xe1, 0xe0, 0xe0),
                border_minor: Color32::from_rgb(0xec, 0xec, 0xec),
                text: Color32::from_rgb(0x1f, 0x23, 0x28),
                muted: Color32::from_rgb(0x6a, 0x6d, 0x71),
                accent: ACCENT,
                accent_text: accent_text(ACCENT, dark),
                raised: Color32::WHITE,
                fill: Color32::from_rgb(0xf0, 0xf0, 0xf2),
                fill_hover: Color32::from_rgb(0xe6, 0xe6, 0xea),
                control_edge: Color32::from_rgb(0x8a, 0x8d, 0x92),
                danger: danger(false),
                today: Color32::from_rgb(0xf3, 0xf7, 0xfe),
                weekend: Color32::from_rgb(0xf9, 0xf9, 0xf9),
                now: NOW,
            }
        }
    }
}

/// `accent` as text or an icon: moved towards the theme's text colour until
/// it reads (4.5:1) on every surface of the page.
pub fn accent_text(accent: Color32, dark: bool) -> Color32 {
    // the lightest surface of the dark theme, the darkest of the light one
    let (text, on) = if dark {
        (
            Color32::from_rgb(0xf4, 0xf4, 0xf5),
            Color32::from_rgb(0x2a, 0x2a, 0x2a),
        )
    } else {
        (INK, Color32::from_rgb(0xf7, 0xf7, 0xf7))
    };
    readable_on(accent, text, on)
}

/// Keep the preferred ink as close as possible on a tinted surface.
pub fn readable_on(ink: Color32, text: Color32, on: Color32) -> Color32 {
    (0..=20)
        .map(|i| mix(ink, text, i as f32 / 20.0))
        .find(|c| contrast(*c, on) >= 4.5)
        .unwrap_or(text)
}

/// `a` moved towards `b` by `t` (0 to 1).
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
}

pub fn rgb(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

/// The contrast ratio between two colours (WCAG 2), 1 to 21.
pub fn contrast(a: Color32, b: Color32) -> f32 {
    let lum = |c: Color32| {
        let lin = |v: u8| {
            let v = v as f32 / 255.0;
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * lin(c.r()) + 0.7152 * lin(c.g()) + 0.0722 * lin(c.b())
    };
    let (x, y) = (lum(a), lum(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// How strongly an event's colour tints its fill on a dark theme.
pub const DARK_TINT: f32 = 0.5;

/// The second line of an event's text on a dark tinted fill: `text`, a
/// little towards the fill.
pub fn dark_sub(text: Color32, fill: Color32) -> Color32 {
    mix(text, fill, 0.15)
}

/// An event's fill on a dark theme, for timed blocks and all-day chips
/// alike: `c` mixed into `bg` at `strength` (at most [`DARK_TINT`] at rest),
/// held back as far as needed for its time line ([`dark_sub`] of `text`) to
/// keep 4.5:1, so `text` on it always does.
pub fn dark_tint(bg: Color32, text: Color32, c: Color32, strength: f32) -> Color32 {
    let mut t = strength.clamp(0.0, 1.0);
    loop {
        let fill = mix(bg, c, t);
        if t <= 0.0 || contrast(dark_sub(text, fill), fill) >= 4.5 {
            return fill;
        }
        t = (t - 0.02).max(0.0);
    }
}

/// An event's fill on a light theme: `c` at `strength` on a pale grey, held
/// back as far as needed for its time line ([`light_sub`]) to keep 4.5:1.
pub fn light_tint(c: Color32, strength: f32) -> Color32 {
    let light = Color32::from_gray(245);
    let mut t = strength.clamp(0.0, 1.0);
    loop {
        let fill = mix(light, c, t);
        if t <= 0.0 || contrast(light_sub(fill), fill) >= 4.5 {
            return fill;
        }
        t = (t - 0.02).max(0.0);
    }
}

/// `c` moved towards `text` just as far as it takes to read 4.5:1 on `on`.
pub fn readable(c: Color32, text: Color32, on: Color32) -> Color32 {
    let mut t = 0.0;
    loop {
        let out = mix(c, text, t);
        if t >= 1.0 || contrast(out, on) >= 4.5 {
            return out;
        }
        t = (t + 0.05).min(1.0);
    }
}

/// The time line on an event's `fill` on a light theme.
pub fn light_sub(fill: Color32) -> Color32 {
    mix(INK, fill, 0.25)
}

// ---- text ----

/// Text sizes, smallest first. Six sizes in one family; weight and colour
/// show hierarchy, and the size changes only when the role does.
pub mod size {
    /// week numbers, hour labels, chip text, counters, key hints
    pub const CAPTION: f32 = 11.0;
    /// block times, hints under a field
    pub const SMALL: f32 = 12.0;
    /// field labels, descriptions, menu shortcuts
    pub const LABEL: f32 = 13.0;
    /// block titles, list rows, editor fields
    pub const BODY: f32 = 14.0;
    /// settings rows, menu items, buttons, the task panel's rows
    pub const UI: f32 = 15.0;
    /// page and window titles, the calendar's date range
    pub const TITLE: f32 = 17.0;
}

/// The bold face at `size`.
pub fn bold(size: f32) -> FontId {
    FontId::new(size, egui::FontFamily::Name("bold".into()))
}

/// Text that is really bold, as `**this**` in notes: the family's bold
/// face, where [`bold`] keeps the weight of the rest.
pub fn strong(size: f32) -> FontId {
    FontId::new(size, egui::FontFamily::Name("strong".into()))
}

// ---- space ----

/// Gaps between things. The ramp is 2, 4, 6, 8, 12, 16, 24 and 32.
pub mod space {
    /// between an icon and its badge; inside a chip
    pub const HAIR: f32 = 2.0;
    /// between the parts of one control: icon and label, value and unit
    pub const TIGHT: f32 = 4.0;
    /// between the lines of one item, such as a task and its chips
    pub const SNUG: f32 = 6.0;
    /// between neighbouring controls in a row
    pub const ITEM: f32 = 8.0;
    /// inside a card, popup or menu; a row's side padding
    pub const INSET: f32 = 12.0;
    /// between groups on a page or in a dialog
    pub const GROUP: f32 = 16.0;
    /// above a settings heading
    pub const SECTION: f32 = 24.0;
    /// a settings page's margin
    pub const PAGE: f32 = 32.0;
}

// ---- shapes ----

/// Corner radii. A nested corner is the outer one less the padding.
pub mod radius {
    /// chips, badges, key caps, the all-day task pill
    pub const CHIP: f32 = 4.0;
    /// buttons, fields, combos, menu rows
    pub const CONTROL: f32 = 6.0;
    /// event and task blocks, list cards, frames
    pub const BLOCK: f32 = 8.0;
    /// menus, popups, windows, toasts
    pub const POPUP: f32 = 12.0;
}

/// Line widths.
pub mod stroke {
    /// borders, dividers, the grid
    pub const HAIR: f32 = 1.0;
    /// keyboard focus, the now line, a selected block
    pub const FOCUS: f32 = 2.0;
}

/// The outline of a squircle: a rectangle whose corners are superellipse
/// arcs (continuous curvature) instead of circular ones.
pub fn squircle_points(rect: egui::Rect, radius: f32) -> Vec<egui::Pos2> {
    let r = radius.min(rect.width() / 2.0).min(rect.height() / 2.0);
    if r <= 0.5 {
        return vec![
            rect.left_top(),
            rect.right_top(),
            rect.right_bottom(),
            rect.left_bottom(),
        ];
    }
    const STEPS: usize = 10;
    // |x|^4 + |y|^4 = r^4, so the offsets are cos(t)^0.5 and sin(t)^0.5
    let arc = |i: usize| {
        let t = std::f32::consts::FRAC_PI_2 * i as f32 / STEPS as f32;
        (t.cos().max(0.0).sqrt(), t.sin().max(0.0).sqrt())
    };
    let mut pts = Vec::with_capacity(4 * (STEPS + 1));
    let (l, t, rt, b) = (rect.left(), rect.top(), rect.right(), rect.bottom());
    for i in 0..=STEPS {
        let (c, s) = arc(i);
        pts.push(egui::pos2(rt - r + r * s, t + r - r * c)); // top right
    }
    for i in 0..=STEPS {
        let (c, s) = arc(i);
        pts.push(egui::pos2(rt - r + r * c, b - r + r * s)); // bottom right
    }
    for i in 0..=STEPS {
        let (c, s) = arc(i);
        pts.push(egui::pos2(l + r - r * s, b - r + r * c)); // bottom left
    }
    for i in 0..=STEPS {
        let (c, s) = arc(i);
        pts.push(egui::pos2(l + r - r * c, t + r - r * s)); // top left
    }
    pts
}

pub fn fill_squircle(p: &egui::Painter, rect: egui::Rect, radius: f32, fill: Color32) {
    p.add(egui::Shape::convex_polygon(
        squircle_points(rect, radius),
        fill,
        egui::Stroke::NONE,
    ));
}

pub fn stroke_squircle(p: &egui::Painter, rect: egui::Rect, radius: f32, stroke: egui::Stroke) {
    p.add(egui::Shape::closed_line(
        squircle_points(rect, radius),
        stroke,
    ));
}

/// A squircle filled with a gradient between four corner colours: top left,
/// top right, bottom left, bottom right. Its edge is smoothed like a plain
/// fill's.
pub fn fill_gradient_squircle(
    p: &egui::Painter,
    rect: egui::Rect,
    radius: f32,
    corners: [Color32; 4],
) {
    let shape = egui::epaint::PathShape::convex_polygon(
        squircle_points(rect, radius),
        Color32::WHITE,
        egui::Stroke::NONE,
    );
    let mut mesh = egui::epaint::Mesh::default();
    egui::epaint::Tessellator::new(p.pixels_per_point(), Default::default(), [1, 1], vec![])
        .tessellate_path(&shape, &mut mesh);
    for v in &mut mesh.vertices {
        let u = ((v.pos.x - rect.left()) / rect.width().max(1.0)).clamp(0.0, 1.0);
        let t = ((v.pos.y - rect.top()) / rect.height().max(1.0)).clamp(0.0, 1.0);
        let c = mix(
            mix(corners[0], corners[1], u),
            mix(corners[2], corners[3], u),
            t,
        );
        // white times coverage: keep the coverage
        v.color = c.gamma_multiply(v.color.a() as f32 / 255.0);
    }
    p.add(egui::Shape::mesh(mesh));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn event_text_reads_on_every_colour() {
        let pal = Palette::new(true);
        let mut colours: Vec<Color32> = crate::model::EVENT_COLORS
            .iter()
            .map(|c| rgb(c.0))
            .collect();
        colours.extend([
            ACCENT,
            Color32::WHITE,
            Color32::from_rgb(0xfa, 0xd0, 0x00),
            Color32::BLACK,
        ]);
        for c in colours {
            for strength in [0.5, 0.75, 1.0] {
                let fill = light_tint(c, strength);
                assert!(contrast(INK, fill) >= 4.5, "{c:?} at {strength}");
                let time = contrast(light_sub(fill), fill);
                assert!(time >= 4.5, "{c:?} at {strength}: {time}");
            }
            for strength in [DARK_TINT, 0.6, 1.0] {
                let fill = dark_tint(pal.bg, pal.text, c, strength);
                assert!(contrast(pal.text, fill) >= 4.5, "{c:?} at {strength}");
                assert!(
                    contrast(dark_sub(pal.text, fill), fill) >= 4.5,
                    "{c:?} at {strength}"
                );
            }
        }
    }

    #[test]
    fn contrast_matches_wcag() {
        assert!((contrast(Color32::BLACK, Color32::WHITE) - 21.0).abs() < 0.01);
        assert!((contrast(ACCENT, ON_ACCENT) - 4.6).abs() < 0.1);
        assert!(contrast(warning(false), Color32::from_gray(0xf4)) > 3.0);
    }

    #[test]
    fn grey_text_is_darkened_until_it_reads() {
        for dark in [true, false] {
            let pal = Palette::new(dark);
            for on in [pal.bg, pal.side, mix(pal.side, pal.text, 0.10)] {
                assert!(contrast(readable(pal.muted, pal.text, on), on) >= 4.5);
            }
            // where it reads already it stays as it is
            assert_eq!(readable(pal.muted, pal.text, pal.bg), pal.muted);
            for c in crate::model::EVENT_COLORS {
                let wash = mix(pal.bg, rgb(c.0), 0.24);
                assert!(contrast(readable(pal.muted, pal.text, wash), wash) >= 4.5);
            }
        }
    }

    #[test]
    fn the_accent_reads_as_text() {
        for c in [
            ACCENT,
            Color32::from_rgb(0xe8, 0xae, 0x26),
            INK,
            Color32::WHITE,
        ] {
            for dark in [true, false] {
                let (t, pal) = (accent_text(c, dark), Palette::new(dark));
                for on in [pal.bg, pal.side, pal.rail, pal.raised] {
                    assert!(contrast(t, on) >= 4.5, "{c:?} on {on:?}");
                }
            }
        }
    }

    #[test]
    fn menus_and_windows_hold_text_and_controls() {
        for dark in [true, false] {
            let pal = Palette::new(dark);
            for on in [pal.bg, pal.side, pal.rail, pal.raised, pal.fill] {
                assert!(contrast(pal.muted, on) >= 4.5, "muted on {on:?}");
            }
            for on in [pal.bg, pal.rail, pal.raised] {
                assert!(contrast(pal.control_edge, on) >= 3.0, "edge on {on:?}");
                // a button's fill is seen, and it answers the pointer
                assert!(contrast(pal.fill, on) >= 1.05, "fill on {on:?}");
                assert!(contrast(pal.fill_hover, on) > contrast(pal.fill, on));
            }
        }
    }

    #[test]
    fn text_on_any_main_colour_reads() {
        assert_eq!(on(ACCENT), ON_ACCENT);
        assert_eq!(on(Color32::from_rgb(0xe8, 0xae, 0x26)), INK);
        for r in (0..=255).step_by(15) {
            for g in (0..=255).step_by(15) {
                for b in (0..=255).step_by(15) {
                    let c = Color32::from_rgb(r, g, b);
                    assert!(contrast(on(c), c) >= 3.9, "{c:?}");
                }
            }
        }
    }
}

#[test]
fn frame_labels_read_over_tinted_days() {
    for dark in [false, true] {
        let p = Palette::new(dark);
        for bg in [p.bg, p.weekend, p.today] {
            for color in [
                Color32::WHITE,
                Color32::BLACK,
                Color32::from_rgb(25, 190, 195),
            ] {
                let wash = if dark {
                    mix(color, Color32::WHITE, 0.25).gamma_multiply(0.14)
                } else {
                    color.gamma_multiply(0.09)
                };
                let surface = bg.blend(wash);
                assert!(contrast(readable_on(p.muted, p.text, surface), surface) >= 4.5);
            }
        }
    }
}
