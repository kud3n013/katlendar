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
}

fn accent(ui: &egui::Ui) -> Color32 {
    ui.ctx().data(|d| d.get_temp(accent_id())).unwrap_or(theme::ACCENT)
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
        Btn::Primary => egui::Button::new(words.color(Color32::WHITE)).fill(accent(ui)).stroke(Stroke::NONE),
        Btn::Secondary => egui::Button::new(words),
        Btn::Danger => egui::Button::new(words.color(theme::danger(dark))),
        Btn::Ghost => egui::Button::new(words).frame_when_inactive(false),
    };
    b.min_size(egui::vec2(0.0, height)).corner_radius(theme::radius::CONTROL)
}

/// The row of buttons at the foot of a dialog, in the order
/// [danger …] … [secondary …] [primary]. `left` holds the destructive ones,
/// `right` the rest from right to left (the primary first).
pub fn button_row<R>(ui: &mut egui::Ui, left: impl FnOnce(&mut egui::Ui), right: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.horizontal(|ui| {
        left(ui);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), right).inner
    })
    .inner
}
