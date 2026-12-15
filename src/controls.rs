//! The buttons of docs/design.md › Buttons. Every button in the app is made
//! here, so they share one height, padding, corner and set of colours.
//!
//! - `Primary`: the accent fill, white text. The action Return runs; one per
//!   window, rightmost, never destructive.
//! - `Secondary`: the neutral fill. Cancel and every other action.
//! - `Danger`: a secondary button with red text, for removing things. In a
//!   dialog's button row it goes leftmost.
//! - `Ghost`: no fill until hovered. "+ Add …" and inline links.

use crate::theme;
use eframe::egui::{self, Color32, Id, RichText, Stroke};
use egui::class::HasClasses as _;
use egui::theme::{DefaultStyle, StyleProvider};
use egui::widget_style::{CheckboxStyle, StyleArgs, TextEditStyle, WidgetState};
use std::sync::atomic::{AtomicU32, Ordering};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Btn {
    Primary,
    Secondary,
    Danger,
    Ghost,
}

/// How tall a button is, and a compact one beside a row in a list.
pub const HEIGHT: f32 = 28.0;
pub const COMPACT: f32 = 24.0;

fn accent_id() -> Id {
    Id::unique("katlendar-accent")
}

/// Notes the accent for this frame (the user can pick their own), so a
/// primary button can be drawn without the palette at hand.
pub fn set_accent(ctx: &egui::Context, accent: Color32) {
    ctx.data_mut(|d| d.insert_temp(accent_id(), accent));
    FOCUS_ACCENT.store(u32::from_be_bytes(accent.to_array()), Ordering::Relaxed);
    let first = ctx.data_mut(|d| {
        !std::mem::replace(
            d.get_temp_mut_or_default::<bool>(Id::unique("katlendar-focus-ring")),
            true,
        )
    });
    if first {
        ctx.replace_widget_theme::<TextEditStyle>(FocusRing);
        ctx.replace_widget_theme::<CheckboxStyle>(FocusRing);
    }
}

/// The edge of a checkbox, radio or field at rest (docs/design.md › Fields):
/// `control_edge` in this theme, so it reads 3:1 against the page.
pub fn edge(dark: bool) -> Stroke {
    Stroke::new(theme::stroke::HAIR, theme::Palette::new(dark).control_edge)
}

/// The accent a focused field's ring is drawn in, kept where egui's style
/// hook can read it without the context.
static FOCUS_ACCENT: AtomicU32 = AtomicU32::new(0);

/// A field has a 1 px `control_edge` at rest and a 2 px accent ring when
/// focused (docs/design.md › Fields). egui draws the ring in the selection
/// colour, which is also the text on a selected item's accent fill, so it
/// would be white; this hook draws it in the accent. A checkbox's box gets
/// the same edge, which egui leaves off.
struct FocusRing;

impl StyleProvider<TextEditStyle> for FocusRing {
    fn style(&mut self, args: &StyleArgs<'_>) -> TextEditStyle {
        let mut s: TextEditStyle = StyleProvider::<TextEditStyle>::style(&mut DefaultStyle, args);
        if args.classes.has_class(&egui::TextEdit::CLASS_READ_ONLY) {
            return s;
        }
        let ring = if args.state == WidgetState::Active {
            let [r, g, b, a] = FOCUS_ACCENT.load(Ordering::Relaxed).to_be_bytes();
            let accent = if a == 0 {
                theme::ACCENT
            } else {
                Color32::from_rgba_premultiplied(r, g, b, a)
            };
            Stroke::new(theme::stroke::FOCUS, accent)
        } else {
            edge(args.style.visuals.dark_mode)
        };
        s.atom_layout.frame = s
            .atom_layout
            .frame
            .apply_stroke_and_expansion_without_layout_shift(ring, 0.0);
        s
    }
}

impl StyleProvider<CheckboxStyle> for FocusRing {
    fn style(&mut self, args: &StyleArgs<'_>) -> CheckboxStyle {
        let mut s: CheckboxStyle = StyleProvider::<CheckboxStyle>::style(&mut DefaultStyle, args);
        s.checkbox_frame.stroke = edge(args.style.visuals.dark_mode);
        s
    }
}

/// A radio button with a `control_edge` ring. egui paints the ring from
/// the widget visuals, where an edge would also outline every button, so
/// it is set only around this one.
pub fn radio_value<V: PartialEq>(
    ui: &mut egui::Ui,
    current: &mut V,
    alt: V,
    text: impl Into<egui::WidgetText>,
) -> egui::Response {
    let ring = edge(ui.visuals().dark_mode);
    ui.scope(|ui| {
        let w = &mut ui.visuals_mut().widgets;
        for v in [&mut w.inactive, &mut w.hovered, &mut w.active] {
            v.bg_stroke = ring;
        }
        ui.radio_value(current, alt, text)
    })
    .inner
}

fn accent(ui: &egui::Ui) -> Color32 {
    ui.ctx()
        .data(|d| d.get_temp(accent_id()))
        .unwrap_or(theme::ACCENT)
}

/// A button 28 px tall in UI text.
pub fn button(ui: &egui::Ui, kind: Btn, text: impl Into<String>) -> egui::Button<'static> {
    make(ui, kind, text.into(), theme::size::UI, HEIGHT)
}

/// A button 24 px tall in body text, for the actions on a list's row.
pub fn compact(ui: &egui::Ui, kind: Btn, text: impl Into<String>) -> egui::Button<'static> {
    make(ui, kind, text.into(), theme::size::BODY, COMPACT)
}

fn make(ui: &egui::Ui, kind: Btn, text: String, size: f32, height: f32) -> egui::Button<'static> {
    let dark = ui.visuals().dark_mode;
    let words = RichText::new(text).size(size);
    let b = match kind {
        Btn::Primary => egui::Button::new(words.color(Color32::WHITE))
            .fill(accent(ui))
            .stroke(Stroke::NONE),
        Btn::Secondary => egui::Button::new(words),
        Btn::Danger => egui::Button::new(words.color(theme::danger(dark))),
        Btn::Ghost => egui::Button::new(words).frame_when_inactive(false),
    };
    b.min_size(egui::vec2(0.0, height))
        .corner_radius(theme::radius::CONTROL)
}

/// Tabs that pick one of a few kinds (Task / Event / Frame): one `fill`
/// track `HEIGHT` tall, the picked tab raised on the window's `bg` with a
/// hairline edge. Returns each tab's response, in order.
pub fn segmented(ui: &mut egui::Ui, selected: usize, labels: &[&str]) -> Vec<egui::Response> {
    let v = ui.visuals().clone();
    let font = egui::FontId::proportional(theme::size::LABEL);
    let pad = theme::space::HAIR;
    let galleys: Vec<_> = labels
        .iter()
        .map(|l| {
            ui.painter()
                .layout_no_wrap(l.to_string(), font.clone(), v.text_color())
        })
        .collect();
    let tab_w: Vec<f32> = galleys
        .iter()
        .map(|g| g.size().x + 2.0 * theme::space::INSET)
        .collect();
    let size = egui::vec2(tab_w.iter().sum::<f32>() + 2.0 * pad, HEIGHT);
    let (track, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let p = ui.painter();
    p.rect_filled(
        track,
        theme::radius::CONTROL,
        v.widgets.inactive.weak_bg_fill,
    );
    let mut x = track.left() + pad;
    let mut out = vec![];
    for (i, (g, w)) in galleys.into_iter().zip(tab_w).enumerate() {
        let r = egui::Rect::from_min_size(
            egui::pos2(x, track.top() + pad),
            egui::vec2(w, HEIGHT - 2.0 * pad),
        );
        x += w;
        let resp = ui.interact(
            r,
            ui.scope_id().with(("segmented", i)),
            egui::Sense::click(),
        );
        let on = i == selected;
        if on {
            p.rect_filled(r, theme::radius::CONTROL - pad, v.window_fill);
            p.rect_stroke(
                r,
                theme::radius::CONTROL - pad,
                v.widgets.noninteractive.bg_stroke,
                egui::StrokeKind::Inside,
            );
        } else if resp.hovered() {
            p.rect_filled(
                r,
                theme::radius::CONTROL - pad,
                v.widgets.hovered.weak_bg_fill,
            );
        }
        let ink = if on {
            v.strong_text_color()
        } else {
            v.weak_text_color()
        };
        p.galley(r.center() - g.size() / 2.0, g, ink);
        out.push(resp);
    }
    out
}

/// The row of buttons at the foot of a dialog, in the order
/// [danger …] … [secondary …] [primary]. `left` holds the destructive ones,
/// `right` the rest from right to left (the primary first).
pub fn button_row<R>(
    ui: &mut egui::Ui,
    left: impl FnOnce(&mut egui::Ui),
    right: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    ui.horizontal(|ui| {
        left(ui);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), right)
            .inner
    })
    .inner
}
