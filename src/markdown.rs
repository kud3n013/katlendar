//! Notes drawn as Markdown (`notes::blocks`): headings, lists, quotes,
//! code, links, and checklist items as boxes that tick and rows that drag
//! into another order. The task editor, the event editor and the cards of
//! details draw notes with it; the task panel draws a task's subtasks with
//! [`sub_check`] and [`spans`].

use crate::notes::{self, Block, Mark, Span};
use crate::theme::{self, Palette};
use eframe::egui::{self, vec2, Color32, FontId, RichText, Sense, Stroke};

/// What was done to a note's checklist.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoteAct {
    /// the item, and whether it is to be done
    Tick(usize, bool),
    /// the item dragged, and the one it now goes before (the number of
    /// items for after the last)
    Move(usize, usize),
    /// an item's words were clicked
    Clicked,
}

impl NoteAct {
    /// The command that does this to the notes `of` names; None for a
    /// click, which changes nothing.
    pub fn command(self, of: crate::api::NoteOf) -> Option<crate::api::Command> {
        use crate::api::Command;
        match self {
            NoteAct::Tick(index, done) => Some(Command::TickSubtask { of, index, done }),
            NoteAct::Move(from, to) => Some(Command::MoveSubtask { of, from, to }),
            NoteAct::Clicked => None,
        }
    }

    /// The notes with this done to them; None when nothing changes.
    pub fn apply(self, notes: &str) -> Option<String> {
        match self {
            NoteAct::Tick(i, done) => notes::tick(notes, i, done),
            NoteAct::Move(from, to) => notes::move_subtask(notes, from, to),
            NoteAct::Clicked => None,
        }
    }
}

/// The side of a checklist item's box.
pub const BOX: f32 = 13.0;
/// How far a list item is indented for each step of depth.
const STEP: f32 = 16.0;

/// Draws `text` as Markdown at `size`. With `tickable`, a click on an
/// item's box ticks it and an item can be dragged to another place in the
/// checklist, which is given back; else the boxes only show.
pub fn show(
    ui: &mut egui::Ui,
    pal: &Palette,
    text: &str,
    size: f32,
    tickable: bool,
) -> Option<NoteAct> {
    let mut ticked = None;
    let mut order = crate::controls::Reorder::new(ui, ui.make_persistent_id("checklist order"));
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
                    let check = tickable && matches!(mark, Mark::Check { .. });
                    let mut item = |ui: &mut egui::Ui| {
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            ui.add_space(depth as f32 * STEP);
                            let line = ui.fonts_mut(|f| f.row_height(&FontId::proportional(size)));
                            match mark {
                                Mark::Check { done, index } => {
                                    let r = sub_check(ui, pal, done, line, tickable);
                                    if r.clicked() {
                                        ticked = Some(NoteAct::Tick(index, !done));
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
                    };
                    // a checklist item is a row that drags into another place
                    if check {
                        order.row(ui, item);
                    } else {
                        item(ui);
                    }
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
    let clicked = order.clicked.then_some(NoteAct::Clicked);
    let moved = order
        .finish(ui, pal.accent)
        .map(|(from, to)| NoteAct::Move(from, to));
    ticked.or(moved).or(clicked)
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
