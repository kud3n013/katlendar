//! The rows of a checklist, drawn alike in the notes of an editor or a card
//! of details (`markdown::show`) and under a task in the panel. Each row
//! folds what is under it and shows how much of that is done; it ticks,
//! drags to another place and level, and has a menu to add, rename, indent
//! or delete. Words are typed in place.
//!
//! What is folded and what is being typed are the window's own; the tree is
//! the text's ([`crate::checklist`]).

use crate::checklist::{Checklist, Item, Spot};
use crate::controls::{paint_drop_line, Reorder};
use crate::markdown::{self, Look, BOX};
use crate::notes::Span;
use crate::theme::{self, Palette};
use crate::views::{context_menu, Menu};
use crate::{icons, ids, tr};
use eframe::egui::{self, pos2, vec2, Align2, FontId, Id, Margin, Rect, Sense, Stroke};
use std::collections::{HashMap, HashSet};

/// What was done to a checklist.
#[derive(Clone, Debug, PartialEq)]
pub enum NoteAct {
    /// the item, and whether it is to be done
    Tick(usize, bool),
    /// the item, with all under it, and where it goes
    Place(usize, Spot),
    Rename(usize, String),
    /// a new item; None for the end of the text
    Add(Option<Spot>, String),
    /// the item, with all under it
    Remove(usize),
    /// an item's words were clicked
    Clicked,
}

impl NoteAct {
    /// The command that does this to the notes `of` names; None for a
    /// click, which changes nothing.
    pub fn command(self, of: crate::api::NoteOf) -> Option<crate::api::Command> {
        use crate::api::Command;
        Some(match self {
            NoteAct::Tick(index, done) => Command::TickSubtask { of, index, done },
            NoteAct::Place(index, spot) => Command::PlaceSubtask { of, index, spot },
            NoteAct::Rename(index, text) => Command::RenameSubtask { of, index, text },
            NoteAct::Add(spot, text) => Command::AddSubtask { of, spot, text },
            NoteAct::Remove(index) => Command::RemoveSubtask { of, index },
            NoteAct::Clicked => return None,
        })
    }

    /// The notes with this done to them; None when nothing changes.
    pub fn apply(self, notes: &str) -> Option<String> {
        let list = Checklist::read(notes);
        match self {
            NoteAct::Tick(i, done) => list.tick(i, done),
            NoteAct::Place(i, spot) => list.place(i, spot),
            NoteAct::Rename(i, text) => list.rename(i, &text),
            NoteAct::Add(spot, text) => {
                crate::notes::add_subtask_at(notes, spot, &text).map(|(t, _)| t)
            }
            NoteAct::Remove(i) => list.remove(i),
            NoteAct::Clicked => None,
        }
    }
}

/// Which item words are typed for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Typed {
    /// new words for this one
    Item(usize),
    /// a new one here; None for the end of the text
    New(Option<Spot>),
}

/// An item's words being typed in its place.
#[derive(Clone, Debug, PartialEq)]
pub struct Typing {
    pub of: Typed,
    pub text: String,
    /// not focused yet: the next frame puts the cursor in, all selected
    pub fresh: bool,
}

impl Typing {
    pub fn new(of: Typed, text: &str) -> Self {
        Typing {
            of,
            text: text.to_string(),
            fresh: true,
        }
    }
}

/// How typing in a field ended, or where Tab wants its item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    /// Enter
    Enter,
    /// a click elsewhere
    Left,
    /// Escape
    Dropped,
    /// Tab: one level deeper
    Deeper,
    /// Shift+Tab: one level less deep
    Shallower,
}

/// The one-line field that words are changed in, in their place and `size`.
/// With `levels`, Tab and Shift+Tab don't leave it.
pub fn field(
    ui: &mut egui::Ui,
    id: Id,
    (text, fresh): (&mut String, &mut bool),
    size: f32,
    levels: bool,
) -> Option<Field> {
    use egui::{Key, Modifiers};
    let focused = ui.memory(|m| m.has_focus(id));
    let tab = |m| levels && focused && ui.input_mut(|i| i.consume_key(m, Key::Tab));
    // Shift first: a plain Tab would match it too
    let shallower = tab(Modifiers::SHIFT);
    let deeper = !shallower && tab(Modifiers::NONE);
    let mut out = egui::TextEdit::singleline(text)
        .id(id)
        .font(FontId::proportional(size))
        .margin(Margin::symmetric(4, 0))
        .desired_width(ui.available_width())
        .lock_focus(levels)
        .show(ui);
    let pass = ui.ctx().cumulative_pass_nr();
    ui.data_mut(|d| d.insert_temp(ids::typing_in_place(), pass));
    if *fresh {
        *fresh = false;
        out.response.request_focus();
        out.state
            .cursor
            .set_char_range(Some(egui::text::CCursorRange::select_all_str(text)));
        out.state.store(ui.ctx(), id);
        return None;
    }
    // the window around it doesn't close on the same press
    if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        return Some(Field::Dropped);
    }
    // Ctrl+Enter saves the editor around it, with these words
    if focused && ui.input(|i| i.modifiers.command && i.key_pressed(Key::Enter)) {
        return Some(Field::Left);
    }
    if out.response.lost_focus() {
        let enter = ui.input(|i| i.key_pressed(Key::Enter));
        return Some(if enter { Field::Enter } else { Field::Left });
    }
    if shallower {
        return Some(Field::Shallower);
    }
    deeper.then_some(Field::Deeper)
}

/// Whether words were being typed in place in the last frame, so Escape is
/// theirs.
pub fn is_typing(ctx: &egui::Context) -> bool {
    let now = ctx.cumulative_pass_nr();
    ctx.data(|d| d.get_temp::<u64>(ids::typing_in_place()))
        .is_some_and(|at| at + 1 >= now)
}

/// How far a level is indented.
pub const STEP: f32 = 16.0;
/// The arrow that folds an item, in front of its box.
const ARROW: f32 = 14.0;
/// How far a row is dragged to the side for each level.
const DRAG_STEP: f32 = 20.0;

/// How far an item at `depth` is indented in a list `width` wide: a full
/// step each at first, then ever less, never past half the width. So every
/// level is further in than the one over it, and the words keep their room.
pub fn inset(depth: usize, width: f32) -> f32 {
    let x = depth as f32 * STEP;
    let (even, most) = (width * 0.3, width * 0.5);
    if x <= even {
        return x;
    }
    let left = most - even;
    even + left * (1.0 - (-(x - even) / left).exp())
}

/// What stays of a checklist's rows from frame to frame.
#[derive(Clone, Debug, Default)]
struct Kept {
    folded: HashSet<u64>,
    /// where the row carried would go
    carried: Option<Spot>,
    /// how tall the rows were in a list `wide`, so those out of sight are
    /// not drawn
    tall: HashMap<u64, f32>,
    wide: f32,
}

/// What an item is known by while its text stands: its words, and which
/// of those alike it is.
fn key_of(text: &str, nth: u32) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut h = DefaultHasher::new();
    (text, nth).hash(&mut h);
    h.finish()
}

/// A checklist's rows, as they are drawn. Call [`Rows::row`] for each item
/// and [`Rows::up_to`] before every other line, then [`Rows::finish`].
pub struct Rows<'a> {
    list: &'a Checklist<'a>,
    pal: &'a Palette,
    typing: &'a mut Option<Typing>,
    id: Id,
    size: f32,
    /// space over and under the words of a row
    pad: f32,
    /// whether it can be changed, or only read
    live: bool,
    width: f32,
    left: f32,
    /// room for the fold arrows; none in a list of one level
    pub arrows: f32,
    kept: Kept,
    keys: Vec<u64>,
    order: Reorder,
    /// the items drawn, and how far in
    shown: Vec<(usize, f32)>,
    act: Option<NoteAct>,
    /// a new item's field was drawn
    asked: bool,
}

/// How rows are set.
#[derive(Clone, Copy)]
pub struct Set {
    pub size: f32,
    pub pad: f32,
    pub live: bool,
}

impl<'a> Rows<'a> {
    pub fn new(
        ui: &egui::Ui,
        pal: &'a Palette,
        list: &'a Checklist<'a>,
        typing: &'a mut Option<Typing>,
        set: Set,
    ) -> Self {
        let id = ui.make_persistent_id("checklist");
        let mut kept: Kept = ui.data(|d| d.get_temp(id)).unwrap_or_default();
        // an item is known by its words, and which of those alike it is
        let mut alike = HashMap::<&str, u32>::new();
        let keys: Vec<u64> = list
            .items
            .iter()
            .map(|i| {
                let n = alike.entry(&i.text).or_default();
                *n += 1;
                key_of(&i.text, *n)
            })
            .collect();
        if kept.wide != ui.available_width() {
            kept.wide = ui.available_width();
            kept.tall.clear();
        }
        if let Some(words) = &crate::testaid::get().fold {
            kept.folded.extend(
                list.items
                    .iter()
                    .zip(&keys)
                    .filter(|(i, _)| i.text == *words)
                    .map(|(_, k)| *k),
            );
        }
        // the text changed under it
        if typing.as_ref().is_some_and(|t| match t.of {
            Typed::Item(i) => i >= list.items.len(),
            Typed::New(s) => s.is_some_and(|s| s.item() >= list.items.len()),
        }) {
            *typing = None;
        }
        // what is typed is never folded away
        let at = typing.as_ref().and_then(|t| match t.of {
            Typed::Item(i) => list.items[i].parent,
            Typed::New(Some(Spot::Under(i))) => Some(i),
            Typed::New(s) => list.items[s?.item()].parent,
        });
        for i in std::iter::successors(at, |i| list.items[*i].parent) {
            kept.folded.remove(&keys[i]);
        }
        let nested = list.items.iter().any(|i| i.parent.is_some());
        Rows {
            list,
            pal,
            typing,
            id,
            size: set.size,
            pad: set.pad,
            live: set.live,
            width: ui.available_width(),
            left: ui.cursor().left(),
            arrows: if nested { ARROW } else { 0.0 },
            kept,
            keys,
            order: Reorder::new(ui, id.with("order")),
            shown: vec![],
            act: None,
            asked: false,
        }
    }

    fn folded(&self, i: usize) -> bool {
        self.kept.folded.contains(&self.keys[i])
    }

    /// How far a list line at `depth` is indented, its arrow's room aside.
    pub fn inset(&self, depth: usize) -> f32 {
        inset(depth, self.width)
    }

    /// The last line, after `line`, that is folded away together with it.
    pub fn hidden_to(&self, index: usize) -> Option<usize> {
        let i = &self.list.items[index];
        (i.next > index + 1 && self.folded(index)).then_some(i.end)
    }

    /// Before line `line` of the text is drawn: a new item that goes there
    /// gets its field.
    pub fn up_to(&mut self, ui: &mut egui::Ui, line: usize) {
        let Some(Typing {
            of: Typed::New(spot),
            ..
        }) = *self.typing
        else {
            return;
        };
        let at = spot.and_then(|s| self.list.line_of(s));
        if self.asked || at.is_none_or(|at| at > line) {
            return;
        }
        self.asked = true;
        let depth = spot.map_or(0, |s| {
            self.list.items[s.item()].depth + matches!(s, Spot::Under(_)) as usize
        });
        let x = self.inset(depth) + self.arrows;
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.add_space(x);
            let line = self.line(ui);
            markdown::sub_check(ui, self.pal, false, line, false);
            self.typed(ui);
        });
    }

    /// The height of a row's first line.
    fn line(&self, ui: &egui::Ui) -> f32 {
        ui.fonts_mut(|f| f.row_height(&FontId::proportional(self.size))) + 2.0 * self.pad
    }

    /// The field of what is being typed, and what comes of it.
    fn typed(&mut self, ui: &mut egui::Ui) {
        let id = self.id.with("words");
        let Some(t) = self.typing.as_mut() else {
            return;
        };
        let ended = ui
            .vertical(|ui| {
                ui.add_space(self.pad);
                field(ui, id, (&mut t.text, &mut t.fresh), self.size, true)
            })
            .inner;
        let Some(ended) = ended else { return };
        let (of, text) = (t.of, t.text.trim().to_string());
        let items = &self.list.items;
        match (ended, of) {
            (Field::Dropped, _) => *self.typing = None,
            (Field::Enter | Field::Left, Typed::Item(i)) => {
                *self.typing = None;
                if !text.is_empty() && text != items[i].text {
                    self.act = Some(NoteAct::Rename(i, text));
                }
            }
            (Field::Enter | Field::Left, Typed::New(_)) if text.is_empty() => *self.typing = None,
            (Field::Enter | Field::Left, Typed::New(spot)) => {
                // Enter goes on with one more after it
                let made = match spot {
                    Some(Spot::Before(i)) => i,
                    Some(s) => items[s.item()].next,
                    None => items.len(),
                };
                *self.typing = (ended == Field::Enter)
                    .then(|| Typing::new(Typed::New(Some(Spot::After(made))), ""));
                self.act = Some(NoteAct::Add(spot, text));
            }
            (Field::Deeper | Field::Shallower, Typed::Item(i)) => {
                let out = ended == Field::Shallower;
                let spot = if out {
                    self.list.shallower(i)
                } else {
                    self.list.deeper(i)
                };
                if let Some(spot) = spot {
                    // it stays the same one, now after its parent's others
                    if let Some(p) = items[i].parent.filter(|_| out) {
                        t.of = Typed::Item(items[p].next - (items[i].next - i));
                    }
                    self.act = Some(NoteAct::Place(i, spot));
                }
            }
            (Field::Deeper, Typed::New(Some(s))) => {
                let over = match s {
                    Spot::After(i) => Some(i),
                    Spot::Under(i) => self.list.children(Some(i)).last(),
                    Spot::Before(i) => match self.list.deeper(i) {
                        Some(Spot::Under(o)) => Some(o),
                        _ => None,
                    },
                };
                if let Some(o) = over {
                    t.of = Typed::New(Some(Spot::Under(o)));
                }
            }
            (Field::Shallower, Typed::New(Some(s))) => {
                let after = match s {
                    Spot::Under(i) => Some(i),
                    Spot::After(i) | Spot::Before(i) => items[i].parent,
                };
                if let Some(a) = after {
                    t.of = Typed::New(Some(Spot::After(a)));
                }
            }
            (Field::Deeper | Field::Shallower, Typed::New(None)) => {}
        }
    }

    /// Draws item `index`, `depth` list lines in, with its words `s`.
    pub fn row(&mut self, ui: &mut egui::Ui, index: usize, depth: usize, s: &[Span]) {
        let item: &Item = &self.list.items[index];
        self.up_to(ui, item.line);
        let x = self.inset(depth);
        let typed = self.typing.as_ref().map(|t| t.of) == Some(Typed::Item(index));
        let key = self.keys[index];
        if let Some(tall) = self.kept.tall.get(&key).filter(|_| self.live && !typed) {
            // out of sight it only takes its room
            let r = Rect::from_min_size(ui.cursor().min, vec2(self.width, *tall));
            if !ui.is_rect_visible(r.expand(tall + 100.0)) {
                ui.allocate_space(r.size());
                self.order.unseen(r);
                self.shown.push((index, x));
                return;
            }
        }
        let under = item.total_under(index);
        let folded = self.folded(index);
        let line = self.line(ui);
        let mut fold = false;
        let mut tick = false;
        let mut draw = |me: &mut Self, ui: &mut egui::Ui| {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.add_space(x);
                if under > 0 {
                    fold = arrow(ui, me.pal, folded, line);
                } else {
                    ui.add_space(me.arrows);
                }
                tick = markdown::sub_check(ui, me.pal, item.done, line, me.live).clicked();
                if typed {
                    me.typed(ui);
                    return;
                }
                let (ink, look) = if item.done {
                    (me.pal.muted, Look::Struck)
                } else {
                    (me.pal.text, Look::Plain)
                };
                let count = (under > 0).then(|| format!("{}/{under}", item.done_under));
                // the words sit on the box's line
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.add_space(me.pad);
                    markdown::spans(ui, me.pal, s, me.size, ink, look, count.as_deref());
                });
            });
        };
        if self.live {
            let mut order = std::mem::replace(&mut self.order, Reorder::new(ui, self.id));
            let resp = order.row(ui, |ui| draw(self, ui));
            self.order = order;
            self.shown.push((index, x));
            if typed {
                self.kept.tall.remove(&key);
            } else {
                self.kept.tall.insert(key, resp.rect.height());
            }
            context_menu(&resp, |ui| self.menu(ui, index));
        } else {
            draw(self, ui);
        }
        if tick {
            self.act = Some(NoteAct::Tick(index, !item.done));
        }
        if fold {
            if !self.kept.folded.remove(&key) {
                self.kept.folded.insert(key);
            }
        }
    }

    /// An item's right-click menu.
    fn menu(&mut self, ui: &mut egui::Ui, i: usize) {
        let mut m = Menu::start(ui);
        if m.item(ui, icons::PLUS, tr("Add one under this"), false)
            .clicked()
        {
            *self.typing = Some(Typing::new(Typed::New(Some(Spot::Under(i))), ""));
        }
        if m.item(ui, icons::PEN, tr("Rename"), false).clicked() {
            *self.typing = Some(Typing::new(Typed::Item(i), &self.list.items[i].text));
        }
        for (icon, name, spot) in [
            (icons::INDENT, tr("Indent"), self.list.deeper(i)),
            (icons::OUTDENT, tr("Outdent"), self.list.shallower(i)),
        ] {
            if m.item_if(ui, spot.is_some(), icon, name, false).clicked() {
                self.act = spot.map(|s| NoteAct::Place(i, s));
            }
        }
        m.line(ui);
        if m.item(ui, icons::TRASH, tr("Delete"), true).clicked() {
            self.act = Some(NoteAct::Remove(i));
        }
        m.end(ui);
    }

    /// Where the row carried goes, dropped before the `slot`th row: its
    /// level is the one it had, and one more for each step to the side, as
    /// far as its new neighbours allow. With how far in that is.
    fn landing(&self, from: usize, slot: usize, aside: f32) -> Option<(Spot, f32)> {
        let items = &self.list.items;
        let own = from..items[from].next;
        let rest = |r: &&(usize, f32)| !own.contains(&r.0);
        let above = self.shown[..slot].iter().rev().find(rest).map(|r| r.0);
        let below = self.shown[slot..].iter().find(rest).map(|r| r.0);
        let Some(above) = above else {
            return below.map(|b| (Spot::Before(b), 0.0));
        };
        let least = below.map_or(0, |b| items[b].depth);
        let most = items[above].depth + 1;
        let want = items[from].depth as i64 + (aside / DRAG_STEP) as i64;
        let depth = want.clamp(least.min(most) as i64, most as i64) as usize;
        let spot = if depth == most {
            match below.filter(|b| items[*b].parent == Some(above)) {
                Some(b) => Spot::Before(b),
                None => Spot::Under(above),
            }
        } else {
            let beside = std::iter::successors(Some(above), |i| items[*i].parent)
                .find(|i| items[*i].depth == depth)?;
            Spot::After(beside)
        };
        Some((spot, self.inset(depth)))
    }

    /// Draws what comes after the last item, and gives back what was done.
    pub fn finish(mut self, ui: &mut egui::Ui) -> Option<NoteAct> {
        self.up_to(ui, usize::MAX);
        if matches!(&*self.typing, Some(t) if t.of == Typed::New(None)) && !self.asked {
            self.asked = true;
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.add_space(self.arrows);
                let line = self.line(ui);
                markdown::sub_check(ui, self.pal, false, line, false);
                self.typed(ui);
            });
        }
        self.guides(ui);
        if let Some(row) = self.order.double_clicked {
            let i = self.shown[row].0;
            *self.typing = Some(Typing::new(Typed::Item(i), &self.list.items[i].text));
        } else if self.order.clicked && self.act.is_none() {
            self.act = Some(NoteAct::Clicked);
        }
        if let Some(row) = self.order.held() {
            let from = self.shown.get(row).map(|r| r.0);
            match self.order.carried(ui) {
                Some((slot, aside)) => {
                    let to = from.and_then(|f| self.landing(f, slot, aside));
                    self.kept.carried = to.map(|t| t.0);
                    if let Some((_, x)) =
                        to.filter(|t| self.list.place(from.unwrap_or(0), t.0).is_some())
                    {
                        let accent = self.pal.accent;
                        let left = self.left + x + self.arrows;
                        paint_drop_line(ui.painter(), self.order.rows(), slot, left, accent);
                    }
                }
                None => {
                    if let (Some(f), Some(s)) = (from, self.kept.carried.take()) {
                        self.act = Some(NoteAct::Place(f, s));
                    }
                }
            }
        }
        ui.data_mut(|d| d.insert_temp(self.id, self.kept));
        self.act
    }

    /// A thin line down from each item's arrow along all that is under it,
    /// where the levels are a full step apart.
    fn guides(&self, ui: &egui::Ui) {
        let rows = self.order.rows();
        // the items over the row at hand that are drawn, and their rows
        let mut over: Vec<(usize, usize)> = vec![];
        let line = |(i, row): (usize, usize), last: usize| {
            let x = self.shown[row].1;
            if last > row && x <= self.width * 0.3 {
                let _ = i;
                ui.painter().vline(
                    self.left + x + ARROW / 2.0,
                    rows[row].top() + self.line(ui)..=rows[last].bottom() - theme::space::HAIR,
                    Stroke::new(theme::stroke::HAIR, self.pal.border),
                );
            }
        };
        for (row, (i, _)) in self.shown.iter().enumerate() {
            while let Some(o) = over.pop_if(|o| self.list.items[o.0].next <= *i) {
                line(o, row - 1);
            }
            over.push((*i, row));
        }
        for o in over {
            line(o, self.shown.len() - 1);
        }
    }
}

/// The arrow that folds an item: right while folded, else down. Whether it
/// was clicked.
fn arrow(ui: &mut egui::Ui, pal: &Palette, folded: bool, line: f32) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(ARROW, line), Sense::click());
    let ink = if resp.hovered() { pal.text } else { pal.muted };
    let glyph = if folded {
        icons::CHEVRON_RIGHT
    } else {
        icons::CHEVRON_DOWN
    };
    let at = Rect::from_center_size(r.center(), vec2(BOX, BOX)).center();
    ui.painter().text(
        pos2(at.x - 1.0, at.y),
        Align2::CENTER_CENTER,
        glyph,
        FontId::proportional(theme::size::SMALL),
        ink,
    );
    let tip = if folded { tr("Unfold") } else { tr("Fold") };
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tip)
        .clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_level_is_further_in_and_none_takes_the_room() {
        for width in [180.0, 300.0, 600.0] {
            for d in 0..60 {
                assert!(inset(d + 1, width) >= inset(d, width));
            }
            assert_eq!(inset(2, width), 2.0 * STEP);
            assert!(inset(8, width) > inset(7, width) + 1.0);
            assert!(inset(5_000, width) <= width * 0.5);
        }
    }

    /// Draws a long, deep checklist and says how long a frame takes; run by
    /// hand, with `--ignored --nocapture`.
    #[test]
    #[ignore]
    fn how_long_a_long_list_takes() {
        let text: String = (0..3000)
            .map(|n| format!("{}- [ ] item {n}\n", "  ".repeat(n % 30)))
            .collect();
        let ctx = egui::Context::default();
        crate::fonts::apply(&ctx, "");
        let pal = Palette::new(true);
        for pass in 0..4 {
            let at = std::time::Instant::now();
            let mut out = ctx.run_ui(Default::default(), |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    markdown::show(ui, &pal, &text, 14.0, true);
                });
            });
            out.textures_delta.clear();
            println!("frame {pass}: {:?}", at.elapsed());
        }
    }
}
