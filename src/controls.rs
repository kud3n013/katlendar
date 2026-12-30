//! The buttons of docs/design.md › Buttons. Every button in the app is made
//! here, so they share one height, padding, corner and set of colours.
//!
//! - `Primary`: the accent fill, white text (dark on a pale main colour). The action Return runs; one per
//!   window, rightmost, never destructive.
//! - `Secondary`: the neutral fill. Cancel and every other action.
//! - `Danger`: a secondary button with red text, for removing things. In a
//!   dialog's button row it goes leftmost.
//! - `Ghost`: no fill until hovered. "+ Add …" and inline links.

use crate::theme;
use eframe::egui::{self, Color32, Id, RichText, Stroke};
use egui::class::HasClasses as _;
use egui::emath::GuiRounding as _;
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
        if args.classes.has_class(OWN_BOX) {
            // `checkbox` paints the box itself
            s.checkbox_frame.fill = Color32::TRANSPARENT;
            s.checkbox_frame.stroke = Stroke::NONE;
            s.check_stroke = Stroke::NONE;
        } else {
            s.checkbox_frame.stroke = edge(args.style.visuals.dark_mode);
        }
        s
    }
}

/// Marks a checkbox whose box [`checkbox`] paints.
const OWN_BOX: &str = "katlendar-own-box";

/// A checkbox: `ui.checkbox` with the app's own box ([`paint_tick_box`]),
/// filled with the accent when ticked. egui's style hook is not told
/// whether a box is ticked, so it can't do this for a bare `ui.checkbox`.
pub fn checkbox<'a>(
    ui: &mut egui::Ui,
    checked: &'a mut bool,
    text: impl egui::IntoAtoms<'a>,
) -> egui::Response {
    let was = *checked;
    let resp = ui.add(egui::Checkbox::new(checked, text).with_class(OWN_BOX));
    // a click flips it, and is the only change there is
    let now = was != resp.changed();
    if ui.is_rect_visible(resp.rect) {
        let s = ui.spacing().icon_width;
        let r = egui::Rect::from_center_size(
            egui::pos2(resp.rect.left() + s / 2.0, resp.rect.center().y),
            egui::Vec2::splat(s),
        );
        paint_own_box(ui, r, now, &resp, ui.visuals().window_fill);
    }
    resp
}

/// The tick box in front of a task: 16 px, and the whole 24 px square
/// around it takes the click. `name` is the task's, for screen readers.
pub fn task_check(ui: &mut egui::Ui, on: &mut bool, name: &str) -> egui::Response {
    let (r, mut resp) = ui.allocate_exact_size(egui::Vec2::splat(24.0), egui::Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let done = *on;
    resp.widget_info(|| {
        egui::WidgetInfo::selected(egui::accesskit::Role::CheckBox, ui.is_enabled(), done, name)
    });
    let b = egui::Rect::from_center_size(r.center(), egui::Vec2::splat(16.0));
    paint_own_box(ui, b, done, &resp, ui.visuals().panel_fill);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Paints the box of a checkbox in the accent: hovered as far as `resp`
/// is, and ringed while it has the keyboard.
fn paint_own_box(ui: &egui::Ui, r: egui::Rect, done: bool, resp: &egui::Response, page: Color32) {
    let look = TickLook {
        fill: accent(ui.ctx()),
        edge: edge(ui.visuals().dark_mode).color,
        side: page,
        hot: ui.ctx().animate_bool_with_time(
            resp.id.with("hot"),
            resp.hovered(),
            crate::motion::HOVER.secs(),
        ),
    };
    paint_tick_box(ui.painter(), r, done, look);
    if resp.has_focus() {
        let ring = r.expand(theme::space::HAIR + theme::stroke::FOCUS / 2.0);
        theme::stroke_squircle(
            ui.painter(),
            ring,
            ring.width() * 0.32,
            Stroke::new(theme::stroke::FOCUS, look.fill),
        );
    }
}

/// The person's main colour, as noted by [`set_accent`].
pub fn accent(ctx: &egui::Context) -> Color32 {
    ctx.data(|d| d.get_temp(accent_id()))
        .unwrap_or(theme::ACCENT)
}

/// A choice in a menu, dropdown or row of chips, filled with the accent
/// while it is `on`. Its text is then in the colour that reads on the
/// accent, whatever colour it has at rest: egui alone would keep the text
/// colour the app sets for everything. So no choice is drawn with
/// `ui.selectable_label` or `ui.selectable_value`.
pub fn pick(ui: &mut egui::Ui, on: bool, text: impl Into<RichText>) -> egui::Response {
    let mut text = text.into();
    if on {
        text = text.color(theme::on(accent(ui.ctx())));
    }
    ui.add(egui::Button::selectable(on, text))
}

/// A [`pick`] that sets `current` to `value`.
pub fn pick_value<T: PartialEq>(
    ui: &mut egui::Ui,
    current: &mut T,
    value: T,
    text: impl Into<RichText>,
) -> egui::Response {
    let mut r = pick(ui, *current == value, text);
    if r.clicked() && *current != value {
        *current = value;
        r.mark_changed();
    }
    r
}

/// A [`pick`] of a list, calendar or tag: the icon that leads `text` is in
/// its colour `col`, the name in the text colour. Picked, both are in the
/// colour that reads on the accent.
pub fn pick_look(ui: &mut egui::Ui, on: bool, text: &str, col: Color32) -> egui::Response {
    let b = look_button(ui, on, text, col);
    ui.add(b)
}

/// The button of a [`pick_look`], for a list that sets its width.
pub fn look_button(ui: &egui::Ui, on: bool, text: &str, col: Color32) -> egui::Button<'static> {
    let icon = text
        .chars()
        .next()
        .filter(|c| ('\u{e000}'..='\u{f8ff}').contains(c))
        .map_or(0, char::len_utf8);
    let (icon, name) = text.split_at(icon);
    let (col, ink) = if on {
        let ink = theme::on(accent(ui.ctx()));
        (ink, ink)
    } else {
        (col, ui.visuals().text_color())
    };
    let mut job = egui::text::LayoutJob::default();
    for (part, c) in [(icon, col), (name, ink)] {
        RichText::new(part).color(c).append_to(
            &mut job,
            ui.style(),
            egui::TextStyle::Button.into(),
            egui::Align::Center,
        );
    }
    egui::Button::selectable(on, job)
}

/// The field of every search: an icon, then the hint.
pub fn search_box<'a>(text: &'a mut String, hint: &str) -> egui::TextEdit<'a> {
    // a field's own fill: its edge shows it on the sidebar, and the hint
    // stays 4.5:1 on it
    egui::TextEdit::singleline(text)
        .hint_text(format!("{}   {hint}", crate::icons::SEARCH))
        .font(egui::FontId::proportional(theme::size::UI))
        .margin(egui::Margin::symmetric(10, 8))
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
        Btn::Primary => egui::Button::new(words.color(theme::on(accent(ui.ctx()))))
            .fill(accent(ui.ctx()))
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
            p.rect_filled(r, theme::radius::CONTROL - pad, v.panel_fill);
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

/// The frame of a dialog, question or editor drawn over the main window:
/// a popup's look with `GROUP` (16) inside.
pub fn dialog_frame(style: &egui::Style) -> egui::Frame {
    egui::Frame::popup(style).inner_margin(theme::space::GROUP)
}

/// The frame of a bar that floats over the page: a message, or the notice
/// of a new version. Its buttons are [`compact`] and its row is [`bar_row`].
pub fn bar_frame(style: &egui::Style) -> egui::Frame {
    egui::Frame::popup(style).inner_margin(egui::Margin::symmetric(
        theme::space::INSET as i8,
        theme::space::ITEM as i8,
    ))
}

/// The row inside a [`bar_frame`], `height` tall from the start (at least a
/// [`compact`] button), so text that comes before a button is centred on it.
pub fn bar_row<R>(ui: &mut egui::Ui, height: f32, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let font = egui::FontId::proportional(theme::size::BODY);
    let button = ui.ctx().fonts_mut(|f| f.row_height(&font)) + 2.0 * ui.spacing().button_padding.y;
    ui.horizontal(|ui| {
        ui.set_min_height(height.max(button).max(COMPACT));
        add(ui)
    })
    .inner
}

/// Called at the end of what scrolls in `ui`: when a key moved the focus to
/// something in it that is out of view, it scrolls there.
pub fn follow_focus(ui: &mut egui::Ui) {
    // reading a widget in the frame of a click elsewhere takes the focus from
    // it, so a field that a click has just opened waits for the next frame
    if ui.input(|i| i.pointer.any_pressed() || i.pointer.any_click()) {
        ui.ctx().request_repaint();
        return;
    }
    let seen = ui.scope_id().with("focus seen");
    let now = ui.memory(|m| m.focused());
    let last = ui.data_mut(|d| {
        let last = d.get_temp::<Option<Id>>(seen).flatten();
        d.insert_temp(seen, now);
        last
    });
    let Some(id) = now.filter(|_| now != last) else {
        return;
    };
    let Some(r) = ui.ctx().read_response(id) else {
        return;
    };
    // what shows outside this area is a button beside it, that only lies
    // where the hidden part of the content would be
    let beside =
        r.interact_rect.is_positive() && !ui.clip_rect().expand(1.0).contains_rect(r.interact_rect);
    let inside = r.layer_id == ui.layer_id() && ui.min_rect().contains(r.rect.center());
    if inside && !beside && !ui.clip_rect().contains_rect(r.rect) {
        // a little of what comes next stays in view too
        ui.scroll_to_rect(r.rect.expand2(egui::vec2(0.0, theme::space::GROUP)), None);
    }
}

/// The title a dialog without a title bar starts with.
pub fn dialog_title(ui: &mut egui::Ui, text: impl Into<String>) -> egui::Response {
    ui.label(RichText::new(text).font(theme::bold(theme::size::TITLE)))
}

/// How a tick box is painted: its colours, and how far it is hovered.
#[derive(Clone, Copy)]
pub struct TickLook {
    /// what a done box is filled with; a hovered open one is tinted with it
    pub fill: Color32,
    /// an open box's outline at rest
    pub edge: Color32,
    /// the page under it: a hovered done box lightens toward it
    pub side: Color32,
    /// 0..1, how far it is hovered
    pub hot: f32,
}

/// The box of a task or a subtask, in `r`: a squircle, like every other
/// box in the app. Open, an outline that turns `fill` while hovered, with
/// a faint tick of what a click does; done, filled with `fill` under a
/// tick in the colour that reads on it.
pub fn paint_tick_box(p: &egui::Painter, r: egui::Rect, done: bool, look: TickLook) {
    let s = r.width();
    let radius = s * 0.32;
    let hot = look.hot;
    if done {
        // a little lighter while hovered, so it still answers the pointer
        theme::fill_squircle(p, r, radius, theme::mix(look.fill, look.side, 0.15 * hot));
        paint_tick(p, r, theme::on(look.fill));
    } else {
        if hot > 0.0 {
            theme::fill_squircle(p, r, radius, look.fill.gamma_multiply(0.10 * hot));
            paint_tick(p, r, look.fill.gamma_multiply(0.55 * hot));
        }
        let inset = r.shrink(0.75);
        theme::stroke_squircle(
            p,
            inset,
            radius - 0.75,
            Stroke::new(1.5, theme::mix(look.edge, look.fill, hot)),
        );
    }
}

/// The icon font's tick, its ink centred in the box `r`. The font's line is
/// thin at this size, so it is laid down twice, one screen pixel apart.
fn paint_tick(p: &egui::Painter, r: egui::Rect, color: Color32) {
    let font = egui::FontId::proportional(r.width() * 0.88);
    let g = p.layout_no_wrap(crate::icons::CHECK.to_string(), font, color);
    let ppp = p.pixels_per_point();
    let px = 1.0 / ppp;
    let ink = g.mesh_bounds.center().to_vec2() + egui::vec2(px / 2.0, 0.0);
    let at = (r.center() - ink).round_to_pixels(ppp);
    p.galley(at, g.clone(), color);
    p.galley(at + egui::vec2(px, 0.0), g, color);
}

/// Rows a person can drag into another order. Each row is drawn through
/// [`Reorder::row`], and dragging anywhere on it picks it up; what is on it
/// (a box, a link) keeps its clicks. While one is held [`Reorder::carried`]
/// says where it would land, and then that it was let go. `crate::subtasks`
/// is the one that uses it, and draws the rows making room.
pub struct Reorder {
    id: Id,
    rows: Vec<egui::Rect>,
    held: Option<usize>,
    /// held for a picture
    posed: bool,
    /// a row clicked, not dragged
    pub clicked: bool,
    /// the row double-clicked
    pub double_clicked: Option<usize>,
}

impl Reorder {
    pub fn new(ui: &egui::Ui, id: Id) -> Self {
        Reorder {
            id,
            rows: vec![],
            held: ui.data(|d| d.get_temp::<usize>(id)),
            posed: false,
            clicked: false,
            double_clicked: None,
        }
    }

    /// Draws the next row with `add`. Its drag is sensed under what `add`
    /// puts on it, so those keep their clicks.
    pub fn row(&mut self, ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) -> egui::Response {
        let i = self.rows.len();
        let out = ui.scope_builder(
            egui::UiBuilder::new()
                .id_salt(("reorder row", i))
                .sense(egui::Sense::click_and_drag()),
            add,
        );
        let (r, resp) = (out.response.rect, out.response);
        if resp.drag_started() {
            ui.data_mut(|d| d.insert_temp(self.id, i));
            self.held = Some(i);
        }
        self.clicked |= resp.clicked();
        if resp.double_clicked() {
            self.double_clicked = Some(i);
        }
        if self.held.is_none() && resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
        }
        self.rows.push(r);
        resp
    }

    /// The next row, out of sight at `r` and not drawn.
    pub fn unseen(&mut self, r: egui::Rect) {
        self.rows.push(r);
    }

    /// Takes up a row with no pointer on it, for a picture.
    pub fn hold(&mut self, row: usize) {
        self.held = Some(row);
        self.posed = true;
    }

    /// Where the rows were drawn.
    pub fn rows(&self) -> &[egui::Rect] {
        &self.rows
    }

    /// The row being dragged.
    pub fn held(&self) -> Option<usize> {
        self.held
    }

    /// Whether a row of any such list is being dragged. Escape is then the
    /// list's own.
    pub fn is_held(ctx: &egui::Context) -> bool {
        let seen = ctx.data(|d| d.get_temp::<(egui::ViewportId, u64)>(crate::ids::reordering()));
        // each window counts its own frames
        seen.is_some_and(|(w, f)| w == ctx.viewport_id() && f + 1 >= ctx.cumulative_frame_nr())
    }

    /// Whether Escape was pressed while a row is held: it is let go and
    /// nothing moves.
    pub fn given_up(&mut self, ui: &egui::Ui) -> bool {
        if self.held.is_none() || self.posed {
            return false;
        }
        let seen = (ui.ctx().viewport_id(), ui.ctx().cumulative_frame_nr());
        ui.data_mut(|d| d.insert_temp(crate::ids::reordering(), seen));
        let esc = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        if esc {
            self.held = None;
            ui.data_mut(|d| d.remove_temp::<usize>(self.id));
        }
        esc
    }

    /// While a row is held: the gap between rows it is over, and how far to
    /// the side it was carried. None once it is let go.
    pub fn carried(&self, ui: &egui::Ui) -> Option<(usize, f32)> {
        let (down, pos, from) = ui.input(|i| {
            let p = &i.pointer;
            (p.any_down(), p.latest_pos(), p.press_origin())
        });
        if !down && !self.posed {
            ui.data_mut(|d| d.remove_temp::<usize>(self.id));
            return None;
        }
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        let pos = pos.or(from).unwrap_or_default();
        let aside = pos.x - from.unwrap_or(pos).x;
        Some((drop_slot(&self.rows, pos.y), aside))
    }
}

/// Which gap of `rows` the height `y` is nearest: the row it would go
/// before, or the number of rows for after the last.
pub fn drop_slot(rows: &[egui::Rect], y: f32) -> usize {
    rows.iter()
        .position(|r| y < r.center().y)
        .unwrap_or(rows.len())
}

/// The slot something carried would land in, `t` (0..1) of the way open.
pub fn paint_slot(p: &egui::Painter, r: egui::Rect, accent: Color32, t: f32) {
    if r.height() <= 2.0 {
        return;
    }
    let radius = theme::radius::BLOCK.min(r.height() / 2.0);
    theme::fill_squircle(p, r, radius, accent.gamma_multiply(0.10 * t));
    let line = Stroke::new(theme::stroke::HAIR, accent.gamma_multiply(0.6 * t));
    theme::stroke_squircle(p, r.shrink(0.5), radius, line);
}

/// The card carried under the pointer, lifted off the page by a soft
/// shadow. Its `edge` grows as it has `found` (0..1) a place.
pub fn paint_card(
    p: &egui::Painter,
    r: egui::Rect,
    pal: &theme::Palette,
    edge: Color32,
    found: f32,
) {
    p.add(
        egui::epaint::Shadow {
            offset: [0, 6],
            blur: 18,
            spread: 0,
            color: Color32::from_black_alpha(if pal.dark { 110 } else { 50 }),
        }
        .as_shape(r, theme::radius::BLOCK as u8),
    );
    let fill = theme::mix(pal.side, pal.text, 0.12);
    theme::fill_squircle(p, r, theme::radius::BLOCK, fill);
    let line = Stroke::new(theme::stroke::HAIR + found, edge);
    theme::stroke_squircle(p, r.shrink(0.5), theme::radius::BLOCK, line);
}

/// The glow of a row that was just let go at its new place, `k` (1..0) as
/// [`crate::motion::settling`] says.
pub fn settle_glow(r: egui::Rect, accent: Color32, k: f32) -> egui::Shape {
    let radius = theme::radius::BLOCK.min(r.height() / 2.0);
    egui::Shape::convex_polygon(
        theme::squircle_points(r, radius),
        accent.gamma_multiply(0.16 * k),
        Stroke::new(theme::stroke::HAIR, accent.gamma_multiply(0.7 * k)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The colours of the text drawn by `add`, with the app's own text
    /// colour set for everything, as `App::frame` does.
    fn inks(accent: Color32, add: impl Fn(&mut egui::Ui)) -> Vec<Color32> {
        let ctx = egui::Context::default();
        crate::fonts::apply(&ctx, "");
        ctx.global_style_mut(|s| s.visuals.override_text_color = Some(theme::INK));
        let mut out = vec![];
        for _ in 0..2 {
            out.clear();
            let mut drawn = ctx.run_ui(Default::default(), |ui| {
                set_accent(ui.ctx(), accent);
                add(ui);
            });
            drawn.textures_delta.clear();
            for s in drawn.shapes {
                if let egui::Shape::Text(t) = s.shape {
                    out.extend(t.galley.job.sections.iter().map(|x| x.format.color));
                }
            }
        }
        out
    }

    #[test]
    fn a_picked_row_reads_on_the_accent_whatever_its_colour() {
        let (own, yellow) = (Color32::from_rgb(0x78, 0x7a, 0xf0), Color32::YELLOW);
        let list = format!("{} Work", crate::icons::CIRCLE);
        for (accent, on) in [(theme::ACCENT, theme::ON_ACCENT), (yellow, theme::INK)] {
            let picked = inks(accent, |ui| {
                pick(ui, true, "Week");
                pick(ui, true, RichText::new("#admin").color(own));
                pick_look(ui, true, &list, own);
            });
            // icon and name, now of one colour, may come as one piece
            assert!(picked.len() >= 3);
            assert!(picked.iter().all(|c| *c == on), "{picked:?}");
        }
        // at rest only the icon keeps the list's colour
        let rest = inks(theme::ACCENT, |ui| {
            pick_look(ui, false, &list, own);
        });
        assert_eq!(rest, [own, theme::INK]);
    }

    #[test]
    fn every_ticked_box_has_the_same_tick() {
        for (accent, on) in [
            (theme::ACCENT, theme::ON_ACCENT),
            (Color32::YELLOW, theme::INK),
        ] {
            let ticks = inks(accent, |ui| {
                checkbox(ui, &mut true, ());
                task_check(ui, &mut true, "Task");
            });
            // each is laid down twice
            assert_eq!(ticks, [on; 4]);
        }
        let open = inks(theme::ACCENT, |ui| {
            checkbox(ui, &mut false, ());
            task_check(ui, &mut false, "Task");
        });
        assert_eq!(open, []);
    }

    #[test]
    fn a_checkbox_flips_by_box_and_by_text() {
        use egui_kittest::{kittest::Queryable, Harness};
        let mut h = Harness::builder()
            .with_context_setup(|ctx| crate::fonts::apply(ctx, ""))
            .build_ui_state(
                |ui, (on, changes): &mut (bool, u32)| {
                    if checkbox(ui, on, "Due today").changed() {
                        *changes += 1;
                    }
                },
                (false, 0),
            );
        h.run_steps(2);
        let r = h.get_by_label("Due today").rect();
        for (i, x) in [r.left() + 6.0, r.right() - 6.0].into_iter().enumerate() {
            let at = egui::pos2(x, r.center().y);
            h.event(egui::Event::PointerMoved(at));
            for pressed in [true, false] {
                h.event(egui::Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                });
            }
            h.run_steps(3);
            assert_eq!(*h.state(), (i == 0, i as u32 + 1));
        }
    }

    /// egui's own choices keep the app's text colour on the accent, so
    /// every one is made with [`pick`], [`pick_value`] or [`pick_look`]. A
    /// bare checkbox has egui's grey box, so those are [`checkbox`].
    #[test]
    fn every_choice_is_made_here() {
        let mut dirs = vec![std::path::PathBuf::from(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src"
        ))];
        while let Some(dir) = dirs.pop() {
            for f in std::fs::read_dir(dir).unwrap() {
                let f = f.unwrap().path();
                if f.is_dir() {
                    dirs.push(f);
                } else if !f.ends_with("controls.rs") {
                    let s = std::fs::read_to_string(&f).unwrap_or_default();
                    for name in [
                        ".selectable_label(",
                        ".selectable_value(",
                        ".checkbox(",
                        "Checkbox::",
                    ] {
                        assert!(!s.contains(name), "{} in {}", name, f.display());
                    }
                }
            }
        }
    }
}
