//! A colour of one's own, off the palette: the dot after the palette's
//! dots, and the picker it opens with a hex field. The picker unfolds
//! under the dots rather than in a window of its own, so it works inside
//! the menus and pop-ups the palettes are drawn in.

use crate::model::{hex, parse_hex, EVENT_COLORS};
use crate::strings::tr;
use crate::{rgb, theme};
use eframe::egui::{self, ecolor::Hsva, pos2, vec2, Color32, Id, Mesh, Rect, Sense, Stroke};

/// Whether `c` is none of the palette's colours.
pub(crate) fn off_palette(c: [u8; 3]) -> bool {
    !EVENT_COLORS.iter().any(|(p, _)| *p == c)
}

/// The dot that opens the picker: a little colour wheel, or the colour
/// itself while one off the palette is in use (`own`), ringed. `key` ties
/// it to its [`own_picker`].
pub(crate) fn own_dot(
    ui: &mut egui::Ui,
    key: Id,
    own: Option<[u8; 3]>,
    cell: f32,
    dot: f32,
    ring: f32,
) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(cell, cell), Sense::click());
    let c = r.center();
    match own {
        Some(col) => {
            ui.painter().circle_filled(c, dot, rgb(col));
            ui.painter()
                .circle_stroke(c, ring, Stroke::new(1.5, ui.visuals().text_color()));
        }
        None => {
            // a ring of hues around a plus
            let mut mesh = Mesh::default();
            let n = 24;
            let at = |i: usize, rad: f32| {
                let a = i as f32 / n as f32 * std::f32::consts::TAU;
                c + vec2(a.cos(), a.sin()) * rad
            };
            for i in 0..n {
                let hue = |i: usize| Color32::from(Hsva::new(i as f32 / n as f32, 0.75, 0.95, 1.0));
                let base = mesh.vertices.len() as u32;
                mesh.colored_vertex(at(i, dot - 2.5), hue(i));
                mesh.colored_vertex(at(i, dot), hue(i));
                mesh.colored_vertex(at(i + 1, dot - 2.5), hue(i + 1));
                mesh.colored_vertex(at(i + 1, dot), hue(i + 1));
                mesh.add_triangle(base, base + 1, base + 2);
                mesh.add_triangle(base + 1, base + 3, base + 2);
            }
            ui.painter().add(mesh);
            let s = Stroke::new(1.5, ui.visuals().text_color());
            let arm = (dot - 4.5).max(2.0);
            ui.painter()
                .line_segment([c - vec2(arm, 0.0), c + vec2(arm, 0.0)], s);
            ui.painter()
                .line_segment([c - vec2(0.0, arm), c + vec2(0.0, arm)], s);
        }
    }
    let resp = resp.on_hover_text(tr("Custom colour"));
    if resp.clicked() {
        let open = is_open(ui.ctx(), key);
        ui.ctx().data_mut(|d| d.insert_temp(key, !open));
    }
    resp
}

/// Whether the picker of `key` is unfolded.
pub(crate) fn is_open(ctx: &egui::Context, key: Id) -> bool {
    ctx.data(|d| d.get_temp::<bool>(key))
        .unwrap_or(crate::testaid::get().own_colour)
}

/// Folds the picker of `key` away, as when a palette colour is picked.
pub(crate) fn close(ctx: &egui::Context, key: Id) {
    ctx.data_mut(|d| d.remove::<bool>(key));
}

/// The picker of `key`, when unfolded: a field of shades, a strip of hues
/// and the hex code, starting from `start`. Gives back the colour while
/// it is being changed.
pub(crate) fn own_picker(ui: &mut egui::Ui, key: Id, start: [u8; 3]) -> Option<[u8; 3]> {
    if !is_open(ui.ctx(), key) {
        return None;
    }
    // the hue is kept, as a grey or black alone would lose it
    let hsv_id = key.with("hsv");
    let mut hsv = ui
        .data(|d| d.get_temp::<Hsva>(hsv_id))
        .filter(|h| h.to_srgb() == start)
        .unwrap_or_else(|| Hsva::from_srgb(start));
    let mut out = None;
    let w = ui.available_width().clamp(120.0, 220.0);
    ui.add_space(theme::space::SNUG);

    // saturation across, brightness up
    let (field, resp) = ui.allocate_exact_size(vec2(w, 96.0), Sense::click_and_drag());
    let steps = 12;
    let mut mesh = Mesh::default();
    for y in 0..=steps {
        for x in 0..=steps {
            let (s, v) = (x as f32 / steps as f32, 1.0 - y as f32 / steps as f32);
            let p = pos2(
                field.left() + s * field.width(),
                field.top() + (1.0 - v) * field.height(),
            );
            mesh.colored_vertex(p, Color32::from(Hsva::new(hsv.h, s, v, 1.0)));
        }
    }
    let row = steps as u32 + 1;
    for y in 0..steps as u32 {
        for x in 0..steps as u32 {
            let i = y * row + x;
            mesh.add_triangle(i, i + 1, i + row);
            mesh.add_triangle(i + 1, i + row + 1, i + row);
        }
    }
    ui.painter().add(mesh);
    let mark = pos2(
        field.left() + hsv.s * field.width(),
        field.top() + (1.0 - hsv.v) * field.height(),
    );
    ui.painter()
        .circle_stroke(mark, 5.0, Stroke::new(2.0, Color32::WHITE));
    ui.painter()
        .circle_stroke(mark, 6.0, Stroke::new(1.0, Color32::BLACK));
    if let Some(p) = resp.interact_pointer_pos() {
        hsv.s = ((p.x - field.left()) / field.width()).clamp(0.0, 1.0);
        hsv.v = 1.0 - ((p.y - field.top()) / field.height()).clamp(0.0, 1.0);
        out = Some(hsv.to_srgb());
    }

    // the hues
    ui.add_space(theme::space::SNUG);
    let (strip, resp) = ui.allocate_exact_size(vec2(w, 12.0), Sense::click_and_drag());
    let mut mesh = Mesh::default();
    let n = 24;
    for i in 0..=n {
        let h = i as f32 / n as f32;
        let x = strip.left() + h * strip.width();
        let c = Color32::from(Hsva::new(h, 1.0, 1.0, 1.0));
        mesh.colored_vertex(pos2(x, strip.top()), c);
        mesh.colored_vertex(pos2(x, strip.bottom()), c);
        if i > 0 {
            let b = (i as u32) * 2;
            mesh.add_triangle(b - 2, b - 1, b);
            mesh.add_triangle(b - 1, b + 1, b);
        }
    }
    ui.painter().add(mesh);
    let x = strip.left() + hsv.h * strip.width();
    let knob = Rect::from_center_size(pos2(x, strip.center().y), vec2(4.0, strip.height() + 4.0));
    ui.painter().rect_stroke(
        knob,
        2.0,
        Stroke::new(1.5, Color32::WHITE),
        egui::StrokeKind::Middle,
    );
    if let Some(p) = resp.on_hover_text(tr("Hue")).interact_pointer_pos() {
        hsv.h = ((p.x - strip.left()) / strip.width()).clamp(0.0, 0.9999);
        // a hue means little without colour: a grey picked so far gets some
        if hsv.s < 0.05 {
            hsv.s = 0.7;
        }
        if hsv.v < 0.05 {
            hsv.v = 0.9;
        }
        out = Some(hsv.to_srgb());
    }

    // the hex code, kept as typed while the field has focus
    ui.add_space(theme::space::SNUG);
    ui.horizontal(|ui| {
        let now = out.unwrap_or(start);
        let (sw, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
        ui.painter().circle_filled(sw.center(), 8.0, rgb(now));
        let text_id = key.with("hex");
        let mut text = ui
            .data(|d| d.get_temp::<String>(text_id))
            .unwrap_or_else(|| hex(now));
        let r = ui.add(
            egui::TextEdit::singleline(&mut text)
                .desired_width(90.0)
                .char_limit(9)
                .id_salt(text_id)
                .hint_text("#rrggbb"),
        );
        if r.has_focus() {
            if r.changed() {
                if let Some(c) = parse_hex(&text) {
                    hsv = Hsva::from_srgb(c);
                    out = Some(c);
                }
            }
            ui.data_mut(|d| d.insert_temp(text_id, text));
        } else {
            ui.data_mut(|d| d.remove::<String>(text_id));
        }
        r.on_hover_text(tr("A hex code, like #9f7fa7"));
    });
    ui.data_mut(|d| d.insert_temp(hsv_id, hsv));
    out
}
