//! Notes drawn as Markdown (`notes::blocks`): headings, lists, quotes,
//! code, links, and checklist items as boxes that tick. The task editor,
//! the event editor and the cards of details draw notes with it; the task
//! panel draws a task's subtasks with [`sub_check`] and [`spans`].

use crate::notes::{self, Block, Mark, Span};
use crate::theme::{self, Palette};
use eframe::egui::{self, vec2, Color32, FontId, RichText, Sense, Stroke};

/// The side of a checklist item's box.
pub const BOX: f32 = 13.0;
/// How far a list item is indented for each step of depth.
const STEP: f32 = 16.0;

/// Draws `text` as Markdown at `size`. With `tickable`, a click on an
/// item's box gives back that item's index and whether it is to be done;
/// else the boxes only show.
pub fn show(
    ui: &mut egui::Ui,
    pal: &Palette,
    text: &str,
    size: f32,
    tickable: bool,
) -> Option<(usize, bool)> {
    let mut ticked = None;
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = theme::space::HAIR;
        for block in notes::blocks(text) {
            match block {
                Block::Heading { level, spans: s } => {
                    let size = match level {
                        1 => size + 4.0,
                        2 => size + 2.0,
                        _ => size,
                    };
                    ui.add_space(theme::space::HAIR);
                    spans(ui, pal, &s, size, pal.text, Look::Bold);
                }
                Block::Line(s) => spans(ui, pal, &s, size, pal.text, Look::Plain),
                Block::Blank => ui.add_space(size * 0.5),
                Block::Item {
                    depth,
                    mark,
                    spans: s,
                } => {
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        ui.add_space(depth as f32 * STEP);
                        let line = ui.fonts_mut(|f| f.row_height(&FontId::proportional(size)));
                        match mark {
                            Mark::Check { done, index } => {
                                let r = sub_check(ui, pal, done, line, tickable);
                                if r.clicked() {
                                    ticked = Some((index, !done));
                                }
                                let (ink, look) = if done {
                                    (pal.muted, Look::Struck)
                                } else {
                                    (pal.text, Look::Plain)
                                };
                                spans(ui, pal, &s, size, ink, look);
                            }
                            Mark::Bullet | Mark::Number(_) => {
                                let m = match &mark {
                                    Mark::Number(n) => n.clone(),
                                    _ => "•".into(),
                                };
                                let w = if matches!(mark, Mark::Bullet) {
                                    STEP
                                } else {
                                    STEP + 6.0
                                };
                                ui.allocate_ui_with_layout(
                                    vec2(w, line),
                                    egui::Layout::left_to_right(egui::Align::Min),
                                    |ui| {
                                        ui.set_min_size(vec2(w, line));
                                        ui.label(RichText::new(m).size(size).color(pal.muted));
                                    },
                                );
                                spans(ui, pal, &s, size, pal.text, Look::Plain);
                            }
                        }
                    });
                }
                Block::Quote(s) => {
                    let r = ui
                        .horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            ui.add_space(theme::space::INSET);
                            spans(ui, pal, &s, size, pal.muted, Look::Plain);
                        })
                        .response
                        .rect;
                    ui.painter().vline(
                        r.left() + 2.0,
                        r.y_range(),
                        Stroke::new(theme::stroke::FOCUS, pal.border),
                    );
                }
                Block::Code(lines) => {
                    egui::Frame::new()
                        .fill(pal.fill)
                        .stroke(Stroke::new(theme::stroke::HAIR, pal.border))
                        .corner_radius(theme::radius::CHIP)
                        .inner_margin(theme::space::SNUG)
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.spacing_mut().item_spacing.y = 0.0;
                            for l in lines {
                                ui.label(
                                    RichText::new(l)
                                        .font(FontId::monospace(size - 1.0))
                                        .color(pal.text),
                                );
                            }
                        });
                }
                Block::Rule => {
                    ui.separator();
                }
            }
        }
    });
    ticked
}

/// How a run of spans is set over its own marks.
#[derive(Clone, Copy, PartialEq)]
pub enum Look {
    Plain,
    Bold,
    /// a ticked item: struck through
    Struck,
}

/// One line's spans, wrapping as words do. A link opens in the browser.
pub fn spans(ui: &mut egui::Ui, pal: &Palette, s: &[Span], size: f32, ink: Color32, look: Look) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        for span in s {
            let st = span.style;
            let bold = st.bold || look == Look::Bold;
            let mut rt = RichText::new(&span.text).color(ink);
            rt = if st.code {
                rt.font(FontId::monospace(size - 1.0))
                    .background_color(pal.fill)
            } else if bold {
                rt.font(theme::strong(size))
            } else {
                rt.size(size)
            };
            if st.italic {
                rt = rt.italics();
            }
            if st.strike || look == Look::Struck {
                rt = rt.strikethrough();
            }
            match &span.link {
                Some(url) => {
                    let r = ui
                        .add(egui::Link::new(rt.color(pal.accent)))
                        .on_hover_text(url);
                    if r.clicked() && safe_link(url) {
                        crate::platform::open_url(url);
                    }
                }
                None => {
                    ui.add(egui::Label::new(rt).wrap());
                }
            }
        }
    });
}

/// Only web and mail addresses open from notes, not files or programs.
fn safe_link(url: &str) -> bool {
    let u = url.to_ascii_lowercase();
    u.starts_with("https://") || u.starts_with("http://") || u.starts_with("mailto:")
}

/// A checklist item's box, in a slot as tall as a line of text. A rounded
/// square, so it reads apart from a task's round tick: filled in the
/// accent with a white tick when done. Clickable when `tickable`.
pub fn sub_check(
    ui: &mut egui::Ui,
    pal: &Palette,
    done: bool,
    line: f32,
    tickable: bool,
) -> egui::Response {
    let sense = if tickable {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (slot, resp) = ui.allocate_exact_size(vec2(BOX + theme::space::SNUG, line), sense);
    let r = egui::Rect::from_center_size(
        egui::pos2(slot.left() + BOX / 2.0, slot.center().y),
        vec2(BOX, BOX),
    );
    let hot = tickable && resp.hovered();
    let p = ui.painter();
    if done {
        let fill = if hot {
            theme::mix(pal.accent, pal.side, 0.15)
        } else {
            pal.accent
        };
        p.rect_filled(r, 3.0, fill);
        let s = BOX;
        let c = r.center();
        p.add(egui::Shape::line(
            vec![
                c + vec2(-0.26 * s, 0.0),
                c + vec2(-0.08 * s, 0.2 * s),
                c + vec2(0.27 * s, -0.2 * s),
            ],
            Stroke::new(1.6, Color32::WHITE),
        ));
    } else {
        let edge = if hot { pal.accent } else { pal.muted };
        p.rect_stroke(r, 3.0, Stroke::new(1.3, edge), egui::StrokeKind::Inside);
    }
    if tickable {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resp
    }
}
