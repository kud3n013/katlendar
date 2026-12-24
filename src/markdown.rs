//! Notes drawn as Markdown (`notes::blocks`): headings, lists, quotes,
//! code, links, and checklist items as the rows of [`crate::subtasks`]. The
//! task editor, the event editor and the cards of details draw notes with
//! it; the task panel draws a task's subtasks with those rows alone.

use crate::checklist::Checklist;
use crate::notes::{self, Block, Mark, Span};
pub use crate::subtasks::NoteAct;
use crate::subtasks::{Rows, Set, Typing, STEP};
use crate::theme::{self, Palette};
use eframe::egui::{self, vec2, Color32, FontId, RichText, Sense, Stroke};

/// The side of a checklist item's box.
pub const BOX: f32 = 13.0;

/// Draws `text` as Markdown at `size`. With `tickable`, the checklist's
/// items can be ticked, dragged and changed, and what was done is given
/// back; else they only show, and fold.
pub fn show(
    ui: &mut egui::Ui,
    pal: &Palette,
    text: &str,
    size: f32,
    tickable: bool,
) -> Option<NoteAct> {
    let list = Checklist::read(text);
    let key = ui.make_persistent_id("checklist typing");
    let mut typing: Option<Typing> = ui.data(|d| d.get_temp(key));
    let act = ui
        .vertical(|ui| {
            let set = Set {
                size,
                pad: 0.0,
                live: tickable,
            };
            let mut rows = Rows::new(ui, pal, &list, &mut typing, set);
            draw(ui, pal, text, &list, size, &mut rows);
            rows.finish(ui)
        })
        .inner;
    ui.data_mut(|d| match typing {
        Some(t) => _ = d.insert_temp(key, t),
        None => d.remove::<Typing>(key),
    });
    act
}

/// Draws the lines of `text`, its checklist's with `rows`.
fn draw(
    ui: &mut egui::Ui,
    pal: &Palette,
    text: &str,
    list: &Checklist,
    size: f32,
    rows: &mut Rows,
) {
    ui.spacing_mut().item_spacing.y = theme::space::HAIR;
    // the lines before this one are folded away
    let mut from = 0;
    for (n, block) in notes::blocks_of(text, list) {
        if n < from {
            continue;
        }
        rows.up_to(ui, n);
        match block {
            Block::Heading { level, spans: s } => {
                let size = match level {
                    1 => size + 4.0,
                    2 => size + 2.0,
                    _ => size,
                };
                ui.add_space(theme::space::HAIR);
                spans(ui, pal, &s, size, pal.text, Look::Bold, None);
            }
            Block::Line(s) => spans(ui, pal, &s, size, pal.text, Look::Plain, None),
            Block::Blank => ui.add_space(size * 0.5),
            Block::Item {
                depth,
                mark: Mark::Check { index, .. },
                spans: s,
            } => {
                rows.row(ui, index, depth, &s);
                from = rows.hidden_to(index).unwrap_or(0);
            }
            Block::Item {
                depth,
                mark,
                spans: s,
            } => {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    ui.add_space(rows.inset(depth) + rows.arrows);
                    let line = ui.fonts_mut(|f| f.row_height(&FontId::proportional(size)));
                    let (m, w) = match mark {
                        Mark::Number(n) => (n, STEP + 6.0),
                        _ => ("•".into(), STEP),
                    };
                    ui.allocate_ui_with_layout(
                        vec2(w, line),
                        egui::Layout::left_to_right(egui::Align::Min),
                        |ui| {
                            ui.set_min_size(vec2(w, line));
                            ui.label(RichText::new(m).size(size).color(pal.muted));
                        },
                    );
                    spans(ui, pal, &s, size, pal.text, Look::Plain, None);
                });
            }
            Block::Quote(s) => {
                let r = ui
                    .horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        ui.add_space(theme::space::INSET);
                        spans(ui, pal, &s, size, pal.muted, Look::Plain, None);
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
}

/// How a run of spans is set over its own marks.
#[derive(Clone, Copy, PartialEq)]
pub enum Look {
    Plain,
    Bold,
    /// a ticked item: struck through
    Struck,
}

/// One line's spans, wrapping as words do, and small after them a `count`
/// of what is under the line. A link opens in the browser.
pub fn spans(
    ui: &mut egui::Ui,
    pal: &Palette,
    s: &[Span],
    size: f32,
    ink: Color32,
    look: Look,
    count: Option<&str>,
) {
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
                        .add(egui::Link::new(rt.color(pal.accent_text)))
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
        if let Some(count) = count {
            ui.add_space(theme::space::SNUG);
            let rt = RichText::new(count).size(theme::size::SMALL);
            ui.add(egui::Label::new(rt.color(pal.muted)));
        }
    });
}

/// Only web and mail addresses open from notes, not files or programs.
fn safe_link(url: &str) -> bool {
    let u = url.to_ascii_lowercase();
    u.starts_with("https://") || u.starts_with("http://") || u.starts_with("mailto:")
}

/// A checklist item's box, in a slot as tall as a line of text: the same
/// squircle as a task's tick (`controls::paint_tick_box`), smaller.
/// Clickable when `tickable`.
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
    let hot = if tickable {
        ui.ctx()
            .animate_bool_with_time(resp.id, resp.hovered(), crate::motion::HOVER.secs())
    } else {
        0.0
    };
    crate::controls::paint_tick_box(
        ui.painter(),
        r,
        done,
        crate::controls::TickLook {
            fill: pal.accent,
            edge: pal.control_edge,
            side: pal.side,
            hot,
        },
    );
    if tickable {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resp
    }
}
