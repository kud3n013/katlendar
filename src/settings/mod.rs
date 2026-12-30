//! The settings window: a window of its own with a list of pages on the left.

use crate::api::Command;
use crate::controls::{self, Btn};
use crate::icons;
use crate::ids;
use crate::model::*;
use crate::motion;
use crate::strings::{later, tr, trf, trn};
use crate::theme;
use crate::{bind_label, ics, mix, parse_bind, rgb, secrets, App, Cmd, KeyBind, COMMANDS};
use eframe::egui::Key;
use eframe::egui::{self, vec2, Align, Color32, FontId, Layout, Margin, RichText, Sense, Stroke};

mod calendars;
mod collections;
mod colours;
mod focus;
mod frames;
mod general;
mod info;
mod logos;
mod maps;
mod mcp;
mod notifications;
mod planner;
mod quick_add;
mod shortcuts;
mod tags;
mod vault;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Page {
    Shortcuts,
    Calendars,
    General,
    Appearance,
    ActiveCalendars,
    Lists,
    Tags,
    Colors,
    Planner,
    Focus,
    Frames,
    Notifications,
    QuickAdd,
    Maps,
    Mcp,
    Info,
}

const CONTROL_W: f32 = 390.0;
/// The widest a page's content gets, so a row's name and its control stay
/// close enough to read across in a wide window.
const PAGE_MAX_W: f32 = 680.0;
/// A row of one line, and one of two (a frame, a search result), on every
/// page. Rows are parted by room, not by lines.
const ROW_H: f32 = 36.0;
const ROW2_H: f32 = 56.0;

/// The order pages are listed in search results.
const SEARCH_ORDER: [(Page, &str); 16] = [
    (Page::General, later("General")),
    (Page::Appearance, later("Appearance")),
    (Page::ActiveCalendars, later("Active calendars")),
    (Page::Lists, later("Task lists")),
    (Page::Tags, later("Tags")),
    (Page::Colors, later("Colours")),
    (Page::Planner, later("Planner")),
    (Page::Focus, later("Focus timer")),
    (Page::Frames, later("Frames")),
    (Page::Notifications, later("Notifications")),
    (Page::QuickAdd, later("Quick add")),
    (Page::Calendars, later("Calendars")),
    (Page::Maps, later("Maps")),
    (Page::Mcp, later("MCP")),
    (Page::Info, later("Info")),
    (Page::Shortcuts, later("Shortcuts")),
];

/// A settings search in progress: the words looked for, the page heading
/// still to draw before that page's first match, how many matched, and the
/// page to open when a result heading is clicked.
#[derive(Clone, Default)]
struct Find {
    words: Vec<String>,
    head: Option<(Page, &'static str)>,
    hits: usize,
    jump: Option<Page>,
}

fn find_id() -> egui::Id {
    ids::settings_find()
}

fn finding(ui: &egui::Ui) -> bool {
    ui.data(|d| d.get_temp::<Find>(find_id()).is_some())
}

/// Other words people type for a setting, which its name doesn't have.
const ALSO: [(&str, &str); 17] = [
    (
        later("Theme"),
        later("dark mode light mode night appearance"),
    ),
    (later("Main colour"), later("accent highlight theme")),
    (later("Font"), later("typeface text")),
    (later("Size"), later("zoom scale larger smaller bigger")),
    (later("Animations"), later("motion movement effects")),
    (
        later("Task panel position"),
        later("sidebar left right side"),
    ),
    (later("Time format"), later("12-hour 24-hour clock am pm")),
    (later("First day of the week"), later("start monday sunday")),
    (
        later("Initial calendar view"),
        later("default start day week month agenda"),
    ),
    (later("Time grid start"), later("hours morning day begins")),
    (later("Time grid end"), later("hours evening day ends")),
    (later("Show weekends"), later("saturday sunday hide")),
    (
        later("Default block length"),
        later("duration minutes session"),
    ),
    (later("Move task due date"), later("deadline")),
    (later("Automatically assign due dates"), later("deadline")),
    (later("Due dates on the calendar"), later("deadline flags")),
    (later("Show notifications"), later("reminders alerts")),
];

pub fn search_words(q: &str) -> Vec<String> {
    q.to_lowercase()
        .split_whitespace()
        .map(String::from)
        .collect()
}

/// Whether every word appears somewhere in `texts`, ignoring case.
pub fn search_hit(words: &[String], texts: &[&str]) -> bool {
    // typed with a straight apostrophe, shown with a curly one
    // and "color" finds "colour"
    let plain = |s: &str| s.replace('’', "'").replace("colour", "color");
    let hay = plain(&texts.join(" ").to_lowercase());
    words.iter().all(|w| hay.contains(&plain(w)))
}

/// While searching: whether this item matches, drawing its page's heading
/// before the first match on that page. Outside a search everything shows.
fn shown(ui: &mut egui::Ui, texts: &[&str]) -> bool {
    let Some(mut f) = ui.data(|d| d.get_temp::<Find>(find_id())) else {
        return true;
    };
    if !search_hit(&f.words, texts) {
        return false;
    }
    let head = f.head.take();
    let first = f.hits == 0;
    f.hits += 1;
    ui.data_mut(|d| d.insert_temp(find_id(), f));
    if let Some((page, name)) = head {
        if !first {
            ui.add_space(theme::space::SECTION);
        }
        let r = ui.add(
            egui::Label::new(RichText::new(name).font(theme::bold(theme::size::TITLE)))
                .sense(Sense::click()),
        );
        if r.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if r.on_hover_text(tr("Open this page")).clicked() {
            ui.data_mut(|d| d.get_temp_mut_or_default::<Find>(find_id()).jump = Some(page));
        }
        ui.add_space(theme::space::TIGHT);
    }
    true
}

/// A search result that stands for a whole page: its title and what is
/// there, opening the page when clicked.
fn page_result(ui: &mut egui::Ui, page: Page, title: &str, desc: &str, extra: &[&str]) {
    let texts: Vec<&str> = [title, desc]
        .into_iter()
        .chain(extra.iter().copied())
        .collect();
    if !shown(ui, &texts) {
        return;
    }
    let (muted, text) = (ui.visuals().weak_text_color(), ui.visuals().text_color());
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW2_H), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        ui.painter().rect_filled(
            r,
            theme::radius::BLOCK,
            mix(ui.visuals().panel_fill, text, 0.05),
        );
    }
    let p = ui.painter();
    p.text(
        r.left_center() + vec2(0.0, -9.0),
        egui::Align2::LEFT_CENTER,
        title,
        FontId::proportional(theme::size::TITLE),
        text,
    );
    // cut short before the arrow; whole on hover
    let mut job = egui::text::LayoutJob::simple_singleline(
        desc.to_string(),
        FontId::proportional(theme::size::LABEL),
        muted,
    );
    job.wrap = egui::text::TextWrapping::truncate_at_width((r.width() - 40.0).max(0.0));
    let line = p.layout_job(job);
    let cut = line.elided;
    p.galley(
        egui::pos2(r.left(), r.center().y + 12.0 - line.size().y / 2.0),
        line,
        muted,
    );
    p.text(
        r.right_center() - vec2(10.0, 0.0),
        egui::Align2::RIGHT_CENTER,
        icons::CHEVRON_RIGHT,
        FontId::proportional(theme::size::UI),
        muted,
    );
    let resp = if cut { resp.on_hover_text(desc) } else { resp };
    if resp.clicked() {
        ui.data_mut(|d| d.get_temp_mut_or_default::<Find>(find_id()).jump = Some(page));
    }
}

/// A search field: icon, hint, and Esc clears what was typed.
fn search_field(ui: &mut egui::Ui, text: &mut String, hint: &str, width: f32) {
    // a field's own fill: its edge shows it on the sidebar, and the hint
    // stays 4.5:1 on it
    let r = ui.add(
        egui::TextEdit::singleline(text)
            .hint_text(format!("{}   {hint}", icons::SEARCH))
            .font(FontId::proportional(theme::size::UI))
            .margin(Margin::symmetric(10, 8))
            .desired_width(width),
    );
    if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Escape)) {
        // the first Esc empties the field; only the next one closes settings
        text.clear();
        ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
    }
}

/// A "+ Add …" button: no fill until hovered, with the drawn plus.
fn add_button(ui: &egui::Ui, text: &str) -> egui::Button<'static> {
    controls::button(ui, Btn::Ghost, format!("{}  {text}", icons::PLUS))
}

/// The line on a page or in a list that has nothing to show.
fn nothing_here(ui: &mut egui::Ui, text: impl Into<String>) {
    let muted = ui.visuals().weak_text_color();
    let line = RichText::new(text).size(theme::size::SMALL).color(muted);
    ui.add(egui::Label::new(line).wrap());
}

/// The right end of a list's row, as wide on every page as its widest
/// content, so the counts before it stand in one column. Call it first in a
/// right-to-left row.
fn row_end<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let wide = |text: &str, size: f32| {
        let font = FontId::proportional(size);
        let line = ui
            .painter()
            .layout_no_wrap(text.to_string(), font, Color32::WHITE);
        line.size().x
    };
    let pad = 2.0 * ui.spacing().button_padding.x;
    let w = (wide(tr("Remove"), theme::size::BODY) + pad)
        .max(wide(tr("Unsubscribe"), theme::size::BODY) + pad)
        .max(wide(tr("always there"), theme::size::LABEL));
    let (r, _) = ui.allocate_exact_size(vec2(w.ceil() + 2.0, ROW_H), Sense::hover());
    let mut end = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(r)
            .layout(Layout::right_to_left(Align::Center)),
    );
    add(&mut end)
}

/// The button at a row's end that removes what the row is about. It shows
/// while the pointer is on the row or the keyboard is on the button, and
/// keeps its room, so nothing moves.
fn row_remove(ui: &mut egui::Ui, enabled: bool, text: &str) -> egui::Response {
    let hover = ui.rect_contains_pointer(ui.max_rect());
    let key = ui.next_auto_id().with("remove focused");
    let had = ui.data(|d| d.get_temp::<bool>(key)).unwrap_or(false);
    let resp = row_end(ui, |ui| {
        // unseen, it still takes the keyboard
        if !hover && !had {
            ui.set_opacity(0.0);
        }
        let b = controls::compact(ui, Btn::Danger, text);
        ui.add_enabled(enabled, b)
    });
    let has = resp.has_focus();
    if has != had {
        ui.data_mut(|d| d.insert_temp(key, has));
        ui.ctx().request_repaint();
    }
    resp
}

/// The settings' window, where they have one of their own.
pub fn window_id() -> egui::ViewportId {
    egui::ViewportId::from_hash_of("settings")
}

/// The two buttons of a question about removing what a row is about, for a
/// row laid out from the right. `Some(true)` to remove it, `Some(false)` to
/// leave it.
fn row_question(ui: &mut egui::Ui, remove: &str) -> Option<bool> {
    let mut said = None;
    let cancel = controls::compact(ui, Btn::Secondary, tr("Cancel"));
    if ui.add(cancel).clicked() {
        said = Some(false);
    }
    if ui.add(controls::compact(ui, Btn::Danger, remove)).clicked() {
        said = Some(true);
    }
    said
}

/// Under a row that asks: what goes, and what the server never heard of.
fn leaving_note(ui: &mut egui::Ui, going: &crate::model::Leaving) {
    let line = |ui: &mut egui::Ui, text: String, color: Color32| {
        let text = RichText::new(text).size(theme::size::LABEL).color(color);
        ui.add(egui::Label::new(text).wrap());
    };
    line(ui, going.text(), ui.visuals().weak_text_color());
    if let Some(lost) = going.warning() {
        line(ui, lost, theme::danger(ui.visuals().dark_mode));
    }
}

/// The name field and "+ Add …" button of a page that manages calendars,
/// lists and the like, so each such page looks the same. `extra` puts more
/// buttons after it. The trimmed name when one is added.
fn add_row(
    ui: &mut egui::Ui,
    name: &mut String,
    hint: &str,
    button: &str,
    extra: impl FnOnce(&mut egui::Ui),
) -> Option<String> {
    let mut added = None;
    ui.horizontal(|ui| {
        let r = ui.add(
            egui::TextEdit::singleline(name)
                .hint_text(hint)
                .font(FontId::proportional(theme::size::UI))
                .margin(Margin::symmetric(10, 8))
                .desired_width((ui.available_width() - 330.0).clamp(120.0, 300.0)),
        );
        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let b = add_button(ui, button);
        if (ui.add(b).clicked() || enter) && !name.trim().is_empty() {
            added = Some(std::mem::take(name).trim().to_string());
        }
        extra(ui);
    });
    added
}

/// The front of a calendar's or task list's row: its show box, or the room
/// for one where there is none, then the button that opens its colour, so
/// the names after it start at the same place on both pages. The caller
/// draws the colour into the rectangle given back.
fn row_lead(
    ui: &mut egui::Ui,
    shown: Option<&mut bool>,
    hover: Color32,
) -> (egui::Rect, egui::Response) {
    let s = ui.spacing().interact_size.y;
    match shown {
        Some(v) => {
            // the box in the middle of its slot
            let (slot, _) = ui.allocate_exact_size(vec2(s, s), Sense::hover());
            let left = slot.center().x - ui.spacing().icon_width / 2.0;
            let mut cell = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(slot.with_min_x(left))
                    .layout(Layout::left_to_right(Align::Center)),
            );
            controls::checkbox(&mut cell, v, "").on_hover_text(tr("Show on the calendar"));
        }
        None => {
            ui.allocate_exact_size(vec2(s, s), Sense::hover());
        }
    }
    color_button(ui, hover)
}

/// The square a colour is drawn in that opens its picker, lit when hovered.
fn color_button(ui: &mut egui::Ui, hover: Color32) -> (egui::Rect, egui::Response) {
    let (r, resp) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::click());
    if resp.hovered() {
        crate::fill_squircle(ui.painter(), r, theme::radius::CONTROL, hover);
    }
    (r, resp)
}

/// Makes the (i) of the rows drawn next open the guide page of `page`.
fn guide_at(ui: &egui::Ui, page: Page) {
    ui.data_mut(|d| d.insert_temp(ids::guide_page(), crate::guide::of_settings(page)));
}

/// One settings line: the name on the left, its control in a wide box on the right.
fn row(ui: &mut egui::Ui, label: &str, tip: &str, add: impl FnOnce(&mut egui::Ui)) {
    let also = ALSO.iter().find(|(name, _)| tr(name) == label);
    if !shown(ui, &[label, tip, also.map_or("", |(_, words)| tr(words))]) {
        return;
    }
    let avail = ui.available_width();
    let label_w = ui
        .painter()
        .layout_no_wrap(
            label.to_string(),
            FontId::proportional(theme::size::UI),
            Color32::WHITE,
        )
        .size()
        .x
        + if tip.is_empty() { 0.0 } else { 26.0 };
    let wide = control_col(avail);
    // too narrow for the name beside its control: the control goes below
    let stack = label_w + 24.0 + wide > avail;
    let cw = if stack { avail.min(CONTROL_W) } else { wide };
    ui.data_mut(|d| d.insert_temp(ids::control_w(), cw));
    let name = |ui: &mut egui::Ui| {
        // the name and the (i) after it both show the tip; a label alone
        // takes no hover, so they ask for it
        let name = ui.add(
            egui::Label::new(RichText::new(label).size(theme::size::UI))
                .truncate()
                .sense(egui::Sense::hover()),
        );
        if !tip.is_empty() {
            name.on_hover_text(tip);
            let page = ui
                .data(|d| d.get_temp::<&'static str>(ids::guide_page()))
                .unwrap_or(crate::guide::page::SETTINGS_GENERAL);
            crate::guide::info(ui, tip, page, crate::strings::english(label));
        }
    };
    let control = |ui: &mut egui::Ui| control_box(ui, cw, add);
    if stack {
        ui.add_space(theme::space::SNUG);
        ui.horizontal(name);
        ui.add_space(theme::space::HAIR);
        control(ui);
        ui.add_space(theme::space::ITEM);
        return;
    }
    ui.allocate_ui_with_layout(
        vec2(avail, ROW_H),
        Layout::left_to_right(Align::Center),
        |ui| {
            name(ui);
            ui.with_layout(Layout::right_to_left(Align::Center), control);
        },
    );
}

/// How wide the column of controls is on a page `avail` wide.
fn control_col(avail: f32) -> f32 {
    (avail * 0.42).clamp(170.0, CONTROL_W)
}

/// The box a row's controls are drawn in, `cw` wide.
fn control_box(ui: &mut egui::Ui, cw: f32, add: impl FnOnce(&mut egui::Ui)) {
    ui.allocate_ui_with_layout(
        vec2(cw, controls::HEIGHT),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.set_max_width(cw);
            ui.spacing_mut().interact_size.y = controls::HEIGHT;
            ui.spacing_mut().button_padding = vec2(theme::space::INSET, theme::space::TIGHT);
            ui.style_mut().override_font_id = Some(FontId::proportional(theme::size::UI));
            add(ui);
        },
    );
}

/// How wide the controls of the `cal_row`s are, and whether they go under
/// the names: they keep the page's column of controls, or grow to the
/// `need` they ask for while the names keep some room, else go below.
fn cal_col(avail: f32, need: f32) -> (f32, bool) {
    const NAME_W: f32 = 140.0;
    let cw = control_col(avail);
    if cw >= need {
        (cw, false)
    } else if need + 16.0 + NAME_W <= avail {
        (need, false)
    } else {
        (avail.min(CONTROL_W).max(cw), true)
    }
}

/// How wide a `pick` has to be to show the longest of its `options` whole.
fn pick_need<T>(ui: &egui::Ui, options: &[(T, String)]) -> f32 {
    let font = FontId::proportional(theme::size::UI);
    let text = options
        .iter()
        .map(|(_, l)| {
            ui.painter()
                .layout_no_wrap(l.clone(), font.clone(), Color32::WHITE)
                .size()
                .x
        })
        .fold(0.0, f32::max);
    // the padding of a row's controls, and the arrow after the text
    text + 2.0 * 14.0 + ui.spacing().icon_width + ui.spacing().item_spacing.x
}

/// A calendar's line on a page that sets something for each calendar. Its
/// controls keep the column under `column_heads`; a long name is cut short
/// instead, and shown whole on hover. When that column is narrower than
/// the controls `need`, they go under the name.
fn cal_row(ui: &mut egui::Ui, name: &str, need: f32, add: impl FnOnce(&mut egui::Ui)) {
    if !shown(ui, &[name]) {
        return;
    }
    let avail = ui.available_width();
    let (cw, stack) = cal_col(avail, need);
    ui.data_mut(|d| d.insert_temp(ids::control_w(), cw));
    if stack {
        ui.add_space(theme::space::SNUG);
        ui.add(egui::Label::new(RichText::new(name).size(theme::size::UI)).truncate());
        ui.add_space(theme::space::HAIR);
        control_box(ui, cw, add);
        ui.add_space(theme::space::ITEM);
        return;
    }
    ui.allocate_ui_with_layout(
        vec2(avail, ROW_H),
        Layout::left_to_right(Align::Center),
        |ui| {
            let name_w = (avail - cw - 16.0).max(0.0);
            ui.allocate_ui_with_layout(
                vec2(name_w, ROW_H),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.set_max_width(name_w);
                    ui.add(egui::Label::new(RichText::new(name).size(theme::size::UI)).truncate());
                },
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                control_box(ui, cw, add)
            });
        },
    );
}

/// Names over the columns of the `cal_row`s below, which ask for `need`: for each, where it starts
/// in the box of controls, how wide it is, and the name.
fn column_heads(ui: &mut egui::Ui, need: f32, heads: &[(f32, f32, &str)], muted: Color32) {
    if finding(ui) {
        return;
    }
    let avail = ui.available_width();
    let (cw, stack) = cal_col(avail, need);
    let left = if stack { 0.0 } else { avail - cw };
    let (r, _) = ui.allocate_exact_size(vec2(avail, 22.0), Sense::hover());
    for &(x, w, text) in heads {
        let cell = egui::Rect::from_min_size(
            egui::pos2(r.left() + left + x + 4.0, r.top()),
            vec2((w - 4.0).max(0.0), r.height()),
        );
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(cell)
                .layout(Layout::left_to_right(Align::Center)),
            |ui| {
                ui.add(
                    egui::Label::new(RichText::new(text).size(theme::size::LABEL).color(muted))
                        .truncate(),
                );
            },
        );
    }
}

/// What the Maps page knows of the Google key: what is being typed, and
/// how keeping the last one went.
#[derive(Clone, Default)]
struct KeyField {
    text: String,
    /// the saved key is being replaced
    changing: bool,
    kept: std::sync::Arc<std::sync::Mutex<Option<Result<(), String>>>>,
}

/// The Google Maps API key: typed in hidden, kept in the keyring, and
/// never shown again once saved.
fn google_key_row(ui: &mut egui::Ui, allow_file: bool) {
    let id = ids::maps_key("field");
    let mut f = ui.data(|d| d.get_temp::<KeyField>(id)).unwrap_or_default();
    let has_key = crate::maps::google::key().is_some();
    let tip = tr("A key from the Google Cloud console with the Places API (New) turned on. It is kept in the keyring and is billed to its project.");
    row(ui, tr("Google API key"), tip, |ui| {
        let save = |f: &mut KeyField, key: String| {
            f.text.clear();
            f.changing = false;
            let kept = f.kept.clone();
            *kept.lock().unwrap_or_else(|e| e.into_inner()) = None;
            crate::maps::google::save_key(key, allow_file, move |r| {
                *kept.lock().unwrap_or_else(|e| e.into_inner()) = Some(r)
            });
        };
        if has_key && !f.changing {
            if ui
                .add(controls::button(ui, Btn::Danger, tr("Remove")))
                .clicked()
            {
                save(&mut f, String::new());
            }
            if ui
                .add(controls::button(ui, Btn::Secondary, tr("Change")))
                .clicked()
            {
                f.changing = true;
            }
        } else {
            let can = !f.text.trim().is_empty();
            let w = (ui.available_width() - 90.0).max(80.0);
            let r = ui.add(
                egui::TextEdit::singleline(&mut f.text)
                    .password(true)
                    .hint_text(tr("Paste the key"))
                    .desired_width(w),
            );
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            if ui
                .add_enabled(can, controls::button(ui, Btn::Primary, tr("Save")))
                .clicked()
                || (enter && can)
            {
                let key = f.text.clone();
                save(&mut f, key);
            }
        }
    });
    let kept = f.kept.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let line = match kept {
        Some(Err(e)) if !has_key => trf("The key couldn’t be removed: {}", &[&e]),
        Some(Err(e)) => trf("The key couldn’t be kept: {}", &[&e]),
        _ if !has_key => tr("Until a key is saved, places come from OpenStreetMap.").to_string(),
        // under the row: beside the buttons it would widen a narrow page
        _ => tr("Saved in the keyring").to_string(),
    };
    if !finding(ui) {
        ui.label(RichText::new(line).size(theme::size::LABEL).weak());
    }
    ui.data_mut(|d| d.insert_temp(id, f));
}

/// A narrow choice, `w` wide, in a row that holds more than one.
fn pick<T: PartialEq + Copy>(
    ui: &mut egui::Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    w: f32,
    value: &mut T,
    options: &[(T, String)],
) -> egui::Response {
    let current = options
        .iter()
        .find(|(v, _)| v == value)
        .map(|(_, l)| l.clone())
        .unwrap_or_default();
    // the width is only the least a combo takes; a box of its own keeps
    // a long choice from pushing the next one away
    let h = ui.spacing().interact_size.y;
    ui.allocate_ui_with_layout(vec2(w, h), Layout::left_to_right(Align::Center), |ui| {
        ui.set_max_width(w);
        egui::ComboBox::from_id_salt(id)
            .width(w)
            .truncate()
            .selected_text(current)
            .show_ui(ui, |ui| {
                for (v, l) in options {
                    crate::controls::pick_value(ui, value, *v, l);
                }
            })
            .response
    })
    .inner
}

fn combo<T: PartialEq + Copy>(ui: &mut egui::Ui, id: &str, value: &mut T, options: &[(T, String)]) {
    let current = options
        .iter()
        .find(|(v, _)| v == value)
        .map(|(_, l)| l.clone())
        .unwrap_or_default();
    let cw = ui
        .data(|d| d.get_temp::<f32>(ids::control_w()))
        .unwrap_or(CONTROL_W);
    egui::ComboBox::from_id_salt(id)
        .width(cw)
        .selected_text(current)
        .show_ui(ui, |ui| {
            for (v, l) in options {
                crate::controls::pick_value(ui, value, *v, l);
            }
        });
}

/// The room between two groups of rows on a page.
fn gap(ui: &mut egui::Ui) {
    if finding(ui) {
        return;
    }
    ui.add_space(theme::space::GROUP);
}

/// The top of every page: its title, then a line on what the page is for.
fn page_top(ui: &mut egui::Ui, title: &str, desc: &str) {
    if finding(ui) {
        return;
    }
    ui.add_space(theme::space::SNUG);
    ui.label(RichText::new(title).font(theme::bold(theme::size::TITLE)));
    ui.add_space(theme::space::HAIR);
    let muted = ui.visuals().weak_text_color();
    ui.add(egui::Label::new(RichText::new(desc).size(theme::size::LABEL).color(muted)).wrap());
    ui.add_space(theme::space::INSET);
}

/// A part of a page: small grey bold words with room above them.
fn heading(ui: &mut egui::Ui, text: &str) {
    if finding(ui) {
        return;
    }
    section(ui, text);
}

/// A heading's look, for one drawn while searching too.
fn section(ui: &mut egui::Ui, text: &str) {
    ui.add_space(theme::space::SECTION);
    section_name(ui, text);
    ui.add_space(theme::space::SNUG);
}

/// The words of a heading, without the room around them.
fn section_name(ui: &mut egui::Ui, text: &str) {
    let muted = ui.visuals().weak_text_color();
    ui.label(
        RichText::new(text)
            .font(theme::bold(theme::size::LABEL))
            .color(muted),
    );
}

/// An on/off switch: a pill with a knob that slides across.
fn switch(ui: &mut egui::Ui, on: &mut bool, accent: Color32) -> egui::Response {
    let (r, mut resp) = ui.allocate_exact_size(vec2(38.0, 22.0), Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let t = ui
        .ctx()
        .animate_bool_with_time(resp.id, *on, motion::HOVER.secs());
    let off = ui.visuals().widgets.inactive.bg_fill;
    let track = if resp.hovered() {
        mix(off, ui.visuals().text_color(), 0.06)
    } else {
        off
    };
    ui.painter().rect_filled(r, 11.0, mix(track, accent, t));
    // off, the edge shows where the switch is; on, the accent does
    let edge = crate::controls::edge(ui.visuals().dark_mode);
    ui.painter().rect_stroke(
        r,
        11.0,
        egui::Stroke::new(edge.width, edge.color.gamma_multiply(1.0 - t)),
        egui::StrokeKind::Inside,
    );
    let x = egui::lerp(r.left() + 11.0..=r.right() - 11.0, t);
    ui.painter()
        .circle_filled(egui::pos2(x, r.center().y), 8.0, Color32::WHITE);
    resp
}

/// "Weekdays", "Every day", or the short day names, from a Monday-first bit set.
fn days_label(days: u8) -> String {
    match days & 0x7f {
        0x7f => tr("Every day").into(),
        FRAME_WEEKDAYS => tr("Weekdays").into(),
        0b110_0000 => tr("Weekends").into(),
        d => [
            tr("Mo"),
            tr("Tu"),
            tr("We"),
            tr("Th"),
            tr("Fr"),
            tr("Sa"),
            tr("Su"),
        ]
        .iter()
        .enumerate()
        .filter(|(i, _)| d & (1 << i) != 0)
        .map(|(_, n)| *n)
        .collect::<Vec<_>>()
        .join(" "),
    }
}

fn hour_label(p: &Prefs, h: i64) -> String {
    let t = chrono::NaiveTime::from_hms_opt((h % 24) as u32, 0, 0).unwrap();
    let base = if p.hour12 {
        let (pm, h12) = chrono::Timelike::hour12(&t);
        trf("{}:00 {}", &[&h12, &if pm { "PM" } else { "AM" }])
    } else {
        format!("{:02}:00", h % 24)
    };
    if h >= 24 {
        trf("{} (+1 day)", &[&base])
    } else {
        base
    }
}

impl App {
    pub fn open_settings(&mut self, page: Page) {
        self.settings_page = page;
        self.show_prefs = true;
    }

    /// Shows the settings in a window of their own while they are open.
    pub fn ui_settings_window(&mut self, ctx: &egui::Context) {
        // shortcuts can also be changed from the search results
        if !self.show_prefs
            || (self.settings_page != Page::Shortcuts && self.settings_query.trim().is_empty())
        {
            self.recording = None;
        }
        self.prefs_focused = false;
        if !self.show_prefs {
            self.confirm_remove = None;
            return;
        }
        let builder = egui::ViewportBuilder::default()
            .with_title(tr("Settings"))
            .with_app_id(crate::APP_ID)
            .with_inner_size([1060.0, 820.0])
            .with_min_inner_size([760.0, 480.0]);
        ctx.show_viewport_immediate(window_id(), builder, |ui, class| {
            if class == egui::ViewportClass::EmbeddedWindow {
                // this system can't open a second window: egui shows this one
                // inside the app, and Esc closes it
                ui.set_min_size(vec2(900.0, 640.0));
                self.settings_body(ui);
                return;
            }
            let ctx = ui.ctx().clone();
            egui::CentralPanel::default()
                .frame(egui::Frame::new().fill(self.pal.bg))
                .show(ui, |ui| self.settings_body(ui));
            self.toast_in_window(&ctx, 0.0);
            self.prefs_focused = ctx.input(|i| i.focused);
            let (close, esc) = ctx.input(|i| {
                (
                    i.viewport().close_requested(),
                    i.key_pressed(egui::Key::Escape),
                )
            });
            if close || (esc && !ctx.egui_wants_keyboard_input() && self.recording.is_none()) {
                self.show_prefs = false;
            }
        });
    }

    /// The whole content: page list on the left, the chosen page on the right.
    pub fn settings_body(&mut self, ui: &mut egui::Ui) {
        let before = serde_json::to_string(&(
            &self.data.prefs,
            &self.data.calendars,
            &self.data.frames,
            &self.data.lists,
        ))
        .unwrap_or_default();
        let (rail, bg, muted, text, border) = (
            self.pal.rail,
            self.pal.bg,
            self.pal.muted,
            self.pal.text,
            self.pal.border,
        );
        let full = ui.max_rect();
        let nav_w = (full.width() * 0.3).clamp(190.0, 264.0);
        let (nav_rect, page_rect) = full.split_left_right_at_x(full.left() + nav_w);
        ui.painter().rect_filled(nav_rect, 0.0, rail);
        ui.painter().rect_filled(page_rect, 0.0, bg);
        ui.painter().line_segment(
            [nav_rect.right_top(), nav_rect.right_bottom()],
            Stroke::new(theme::stroke::HAIR, border),
        );

        // page list
        ui.scope_builder(
            egui::UiBuilder::new().max_rect(nav_rect.shrink2(vec2(10.0, 0.0))),
            |ui| {
                egui::ScrollArea::vertical().id_salt("nav").show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = theme::space::HAIR;
                    ui.add_space(theme::space::SECTION);
                    search_field(
                        ui,
                        &mut self.settings_query,
                        tr("Search settings"),
                        ui.available_width(),
                    );
                    ui.add_space(theme::space::SECTION);
                    let searching = !self.settings_query.trim().is_empty();
                    for (group, pages) in [
                        (
                            tr("Explore"),
                            vec![(Page::Shortcuts, icons::KEYBOARD, tr("Shortcuts"))],
                        ),
                        (
                            tr("Integrations"),
                            vec![
                                (Page::Calendars, icons::CALENDAR, tr("Calendars")),
                                (Page::Maps, icons::MAP, tr("Maps")),
                                (Page::Mcp, icons::EXTERNAL_LINK, tr("MCP")),
                            ],
                        ),
                        (
                            tr("Preferences"),
                            vec![
                                (Page::General, icons::SETTINGS, tr("General")),
                                (Page::Appearance, icons::PALETTE, tr("Appearance")),
                                (
                                    Page::ActiveCalendars,
                                    icons::SQUARE_CHECK,
                                    tr("Active calendars"),
                                ),
                                (Page::Lists, icons::LIST_TODO, tr("Task lists")),
                                (Page::Tags, icons::TAG, tr("Tags")),
                                (Page::Colors, icons::BLEND, tr("Colours")),
                                (Page::Planner, icons::SHUFFLE, tr("Planner")),
                                (Page::Focus, icons::TIMER, tr("Focus timer")),
                                (Page::Frames, icons::CLOCK, tr("Frames")),
                                (Page::Notifications, icons::BELL, tr("Notifications")),
                                (Page::QuickAdd, icons::KEYBOARD, tr("Quick add")),
                            ],
                        ),
                        (tr("About"), vec![(Page::Info, icons::INFO, tr("Info"))]),
                    ] {
                        ui.horizontal(|ui| {
                            ui.add_space(theme::space::ITEM);
                            ui.label(RichText::new(group).size(theme::size::UI).color(muted));
                        });
                        ui.add_space(theme::space::SNUG);
                        for (page, icon, name) in pages {
                            let on = self.settings_page == page && !searching;
                            let (r, resp) = ui.allocate_exact_size(
                                vec2(ui.available_width(), 40.0),
                                Sense::click(),
                            );
                            let glow = ui.ctx().animate_bool_with_time(
                                ui.scope_id().with(("nav", name)),
                                resp.hovered() || on,
                                motion::HOVER.secs(),
                            );
                            if glow > 0.0 {
                                ui.painter().rect_filled(
                                    r,
                                    theme::radius::BLOCK,
                                    mix(rail, text, if on { 0.10 } else { 0.05 } * glow),
                                );
                            }
                            ui.painter().text(
                                r.left_center() + vec2(28.0, 0.0),
                                egui::Align2::CENTER_CENTER,
                                icon,
                                FontId::proportional(theme::size::UI),
                                muted,
                            );
                            ui.painter().text(
                                r.left_center() + vec2(52.0, 0.0),
                                egui::Align2::LEFT_CENTER,
                                name,
                                FontId::proportional(theme::size::UI),
                                text,
                            );
                            if resp.clicked() {
                                self.settings_page = page;
                                self.settings_query.clear();
                            }
                        }
                        ui.add_space(theme::space::SECTION);
                    }
                });
            },
        );

        // the page
        let ctx = ui.ctx().clone();
        ui.scope_builder(egui::UiBuilder::new().max_rect(page_rect), |ui| {
            let words = search_words(&self.settings_query);
            let salt = if words.is_empty() {
                self.settings_page as u8
            } else {
                u8::MAX
            };
            // narrow windows get narrower margins
            let (ml, mr) = if page_rect.width() < 640.0 {
                (24, 28)
            } else {
                (44, 56)
            };
            egui::ScrollArea::vertical()
                .id_salt(("page", salt))
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    egui::Frame::new()
                        .inner_margin(Margin {
                            left: ml,
                            right: mr,
                            top: 30,
                            bottom: 30,
                        })
                        .show(ui, |ui| {
                            let w = ui.available_width().min(PAGE_MAX_W);
                            ui.set_max_width(w);
                            if !words.is_empty() {
                                self.search_results(ui, &ctx, words);
                                return;
                            }
                            guide_at(ui, self.settings_page);
                            match self.settings_page {
                                Page::General => self.page_general(ui),
                                Page::Appearance => self.page_appearance(ui),
                                Page::Planner => self.page_planner(ui),
                                Page::Focus => self.page_focus(ui),
                                Page::Frames => self.page_frames(ui),
                                Page::Notifications => self.page_notifications(ui),
                                Page::QuickAdd => self.page_quick_add(ui),
                                Page::ActiveCalendars => self.page_active(ui),
                                Page::Lists => self.page_lists(ui),
                                Page::Tags => self.page_tags(ui),
                                Page::Colors => self.page_colors(ui),
                                Page::Calendars => self.page_calendars(ui, &ctx),
                                Page::Maps => self.page_maps(ui),
                                Page::Mcp => self.page_mcp(ui),
                                Page::Shortcuts => self.page_shortcuts(ui),
                                Page::Info => self.page_info(ui),
                            }
                        });
                });
        });
        if before
            != serde_json::to_string(&(
                &self.data.prefs,
                &self.data.calendars,
                &self.data.frames,
                &self.data.lists,
            ))
            .unwrap_or_default()
        {
            self.commit();
        }
    }

    /// Every page's settings that match the search, under their page's name,
    /// with their controls working as on the page itself.
    fn search_results(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, words: Vec<String>) {
        ui.data_mut(|d| {
            d.insert_temp(
                find_id(),
                Find {
                    words,
                    ..Default::default()
                },
            )
        });
        for (page, name) in SEARCH_ORDER {
            let name = tr(name);
            ui.data_mut(|d| d.get_temp_mut_or_default::<Find>(find_id()).head = Some((page, name)));
            guide_at(ui, page);
            ui.push_id(("found", page as u8), |ui| match page {
                Page::General => self.page_general(ui),
                Page::Appearance => self.page_appearance(ui),
                Page::Planner => self.page_planner(ui),
                Page::Focus => self.page_focus(ui),
                Page::Frames => self.page_frames(ui),
                Page::Notifications => self.page_notifications(ui),
                Page::QuickAdd => self.page_quick_add(ui),
                Page::ActiveCalendars => self.page_active(ui),
                Page::Lists => self.page_lists(ui),
                Page::Tags => self.page_tags(ui),
                Page::Colors => self.page_colors(ui),
                Page::Calendars => self.page_calendars(ui, ctx),
                Page::Maps => self.page_maps(ui),
                Page::Mcp => self.page_mcp(ui),
                Page::Shortcuts => self.page_shortcuts(ui),
                Page::Info => self.page_info(ui),
            });
        }
        let found = ui
            .data_mut(|d| d.remove_temp::<Find>(find_id()))
            .unwrap_or_default();
        if found.hits == 0 {
            nothing_here(
                ui,
                trf("No settings match “{}”", &[&self.settings_query.trim()]),
            );
        }
        if let Some(page) = found.jump {
            self.settings_page = page;
            self.settings_query.clear();
        }
    }
}

#[cfg(test)]
mod tests;

// Addresses on Katlendar's own site, which send on to wherever the guide
// lives; every copy shipped keeps them.

/// A row of small links to the pages a sign-in has to be set up on.
fn setup_links(ui: &mut egui::Ui, links: &[(&str, &str)]) {
    ui.horizontal_wrapped(|ui| {
        for (i, (name, url)) in links.iter().enumerate() {
            if i > 0 {
                ui.label(RichText::new("·").size(theme::size::LABEL).weak());
            }
            page_link(ui, name, url);
        }
    });
    ui.add_space(theme::space::HAIR);
}

/// A small link that opens a web page.
fn page_link(ui: &mut egui::Ui, name: &str, url: &str) {
    if page_link_clicked(ui, name, url) {
        crate::platform::open_url(url);
    }
}

/// Draws the link and says whether to open it. Not `ui.hyperlink_to`: it
/// leaves the opening to eframe's "links" feature, which is off here, so a
/// click on it does nothing.
fn page_link_clicked(ui: &mut egui::Ui, name: &str, url: &str) -> bool {
    let r = ui
        .link(RichText::new(name).size(theme::size::LABEL))
        .on_hover_text(url);
    r.clicked() || r.middle_clicked()
}
