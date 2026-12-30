//! Pop-up windows: editors, preferences, shortcuts, command bar, messages.

use crate::api::{Command, Outcome};
use crate::icons;
use crate::ids;
use crate::model::*;
use crate::motion;
use crate::repeat_ui;
use crate::strings::{tr, trf};
use crate::theme;
use crate::views::midnight;
use crate::{mix, rgb, App, Cmd, CreateKind, EventEdit, ScopeFor, TaskEdit, COMMANDS};
use chrono::{Duration, Local, NaiveDate};
use eframe::egui::{self, pos2, Align, Align2, FontId, Id, Layout, Margin, RichText, Stroke};

mod bars;
mod colour;
mod create;
mod event_form;
mod frame_form;
mod peek;
mod pickers;
mod task_form;
mod toast;
pub(crate) use colour::{close as close_own, off_palette, own_dot, own_picker};
pub(crate) use pickers::{date_field, date_pick, date_popup, small_month, MonthClick, PickLook};

/// Where a window of about `size` goes beside the block `r`: to its right,
/// else its left, else below, else above, kept on screen. Once the window
/// has been drawn its measured size is used instead of the guess.
pub fn place_beside(ctx: &egui::Context, id: Id, r: egui::Rect, size: egui::Vec2) -> egui::Pos2 {
    let size = ctx
        .memory(|m| m.area_rect(id))
        .map(|a| a.size())
        .unwrap_or(size);
    let (w, h, gap) = (size.x, size.y, 10.0);
    let screen = ctx.content_rect().shrink(SCREEN_GAP);
    let pos = if r.right() + gap + w <= screen.right() {
        pos2(r.right() + gap, r.top())
    } else if r.left() - gap - w >= screen.left() {
        pos2(r.left() - gap - w, r.top())
    } else if r.bottom() + gap + h <= screen.bottom() {
        pos2(r.center().x - w / 2.0, r.bottom() + gap)
    } else {
        pos2(r.center().x - w / 2.0, r.top() - gap - h)
    };
    pos2(
        pos.x
            .clamp(screen.left(), (screen.right() - w).max(screen.left())),
        pos.y
            .clamp(screen.top(), (screen.bottom() - h).max(screen.top())),
    )
}

/// How far a popup stays from the edges of the window.
const SCREEN_GAP: f32 = 8.0;

/// How wide the inside of a popup is: `want`, or what a small window leaves.
fn popup_width(ctx: &egui::Context, want: f32) -> f32 {
    want.min(ctx.content_rect().width() - 2.0 * (SCREEN_GAP + EDITOR_MARGIN))
}

/// How high what stands in a popup may still get below the cursor, when
/// `foot` stays free under it.
fn popup_room(ui: &egui::Ui, foot: f32) -> f32 {
    let used = ui.cursor().top() - ui.max_rect().top();
    let all = ui.ctx().content_rect().height() - 2.0 * (SCREEN_GAP + EDITOR_MARGIN);
    (all - used - foot).max(60.0)
}

/// The fields of a popup. In a window too low for them they scroll, and the
/// buttons that come after them stay in view, with the line of a question
/// over them while it is `asking`.
fn popup_fields<R>(ui: &mut egui::Ui, asking: bool, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let spacing = ui.spacing().item_spacing.y;
    let line = ui.text_style_height(&egui::TextStyle::Body) + spacing;
    let foot = crate::controls::HEIGHT
        + theme::space::TIGHT
        + 3.0 * spacing
        + if asking { line } else { 0.0 };
    let clip = ui.clip_rect();
    egui::ScrollArea::vertical()
        .id_salt("fields")
        .max_height(popup_room(ui, foot))
        .min_scrolled_height(0.0)
        .show(ui, |ui| {
            // the outline of a field runs a little past it
            let own = ui.clip_rect();
            ui.set_clip_rect(own.expand2(egui::vec2(4.0, 0.0)).intersect(clip));
            let out = add(ui);
            crate::controls::follow_focus(ui);
            out
        })
        .inner
}

/// A "+" beside a dropdown: a small field pops up under it, and Enter
/// gives back the name typed there.
fn add_button(ui: &mut egui::Ui, salt: &str, hint: &str) -> Option<String> {
    let b = ui
        .add(egui::Button::new("+").min_size(egui::vec2(24.0, 0.0)))
        .on_hover_text(hint);
    let id = ids::add_text(salt);
    let mut out = None;
    egui::Popup::from_toggle_button_response(&b)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            let mut text = ui.data(|d| d.get_temp::<String>(id)).unwrap_or_default();
            let r = ui.add(
                egui::TextEdit::singleline(&mut text)
                    .hint_text(hint)
                    .desired_width(160.0),
            );
            if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                let name = text.trim().trim_start_matches('#').to_string();
                if !name.is_empty() {
                    out = Some(name);
                }
                text.clear();
                ui.close();
            } else {
                r.request_focus();
            }
            ui.data_mut(|d| d.insert_temp(id, text));
        });
    out
}

/// A dropdown where several things can be ticked; it stays open while
/// ticking. Gives back the place of the one that was clicked.
/// What `pick_many` gives back when its first row clears the picks.
const CLEAR: usize = usize::MAX;

fn pick_many(
    ui: &mut egui::Ui,
    salt: &str,
    none: &str,
    items: &[(String, egui::Color32, bool)],
) -> Option<usize> {
    let on: Vec<&str> = items.iter().filter(|i| i.2).map(|i| i.0.as_str()).collect();
    let summary = match on.len() {
        0 => none.to_string(),
        1 | 2 => on.join(", "),
        n => format!("{}, {} +{}", on[0], on[1], n - 2),
    };
    let mut hit = None;
    egui::ComboBox::from_id_salt(salt)
        .selected_text(summary)
        .height(320.0)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show_ui(ui, |ui| {
            // the first row clears every pick
            if crate::controls::pick(ui, on.is_empty(), none).clicked() && !on.is_empty() {
                hit = Some(CLEAR);
            }
            if items.is_empty() {
                ui.label(RichText::new(tr("Nothing yet; add one with +")).weak());
            }
            for (i, (name, col, ticked)) in items.iter().enumerate() {
                if crate::controls::pick_look(ui, *ticked, name, *col).clicked() {
                    hit = Some(i);
                }
            }
        });
    hit
}

/// The margin of an editor window, as in every dialog.
const EDITOR_MARGIN: f32 = theme::space::GROUP;
/// The event and task editor windows share one size and one layout, so an
/// event, a task's session and a task look alike wherever they are opened.
/// Their fields are as wide as those of the new block window.
const EDITOR_SIZE: [f32; 2] = [POPUP_W + 2.0 * EDITOR_MARGIN, 540.0];
/// Width of the label column in an editor's field grid, shared by the
/// event and task editors, the new block window and the frame editor.
const EDITOR_LABEL_W: f32 = 96.0;
/// Width of the fields of every editor: room for the label column and a
/// from–to time row.
const POPUP_W: f32 = 420.0;

/// Puts the typing cursor in the field `r`, after its last letter, when
/// `pending` is set. It stays set until the field has the cursor, since a
/// window that has just opened may take a pass or two to get the keys.
fn grab_focus(ui: &egui::Ui, r: &egui::Response, len: usize, pending: &mut bool) {
    if !*pending {
        return;
    }
    if r.has_focus() {
        *pending = false;
        return;
    }
    r.request_focus();
    let mut state = egui::text_edit::TextEditState::load(ui.ctx(), r.id).unwrap_or_default();
    state
        .cursor
        .set_char_range(Some(egui::text::CCursorRange::one(
            egui::text::CCursor::new(len),
        )));
    state.store(ui.ctx(), r.id);
    ui.ctx().request_repaint();
}

/// An editor's name field at the top; true when Enter was pressed in it.
fn editor_title(ui: &mut egui::Ui, text: &mut String, hint: &str, focus: &mut bool) -> bool {
    let r = ui.add(
        egui::TextEdit::singleline(text)
            .hint_text(hint)
            .font(FontId::proportional(theme::size::TITLE))
            .desired_width(f32::INFINITY),
    );
    grab_focus(ui, &r, text.chars().count(), focus);
    ui.add_space(theme::space::TIGHT);
    r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))
}

/// Which field an editor opens on: the name when it has none yet, else the
/// notes, so what is typed first goes where it is wanted. Gives (name, notes).
fn first_field(focus: bool, title: &str) -> (bool, bool) {
    let blank = title.trim().is_empty();
    (focus && blank, focus && !blank)
}

/// An editor's labelled fields: muted names in a column of their own.
fn editor_grid(ui: &mut egui::Ui, salt: &str, add: impl FnOnce(&mut egui::Ui)) {
    egui::Grid::new(salt)
        .num_columns(2)
        .spacing([12.0, 8.0])
        .show(ui, add);
}

/// A buffer length to pick, from none to three hours.
pub(crate) fn buffer_pick(
    ui: &mut egui::Ui,
    salt: impl std::hash::Hash + std::fmt::Debug,
    width: f32,
    value: &mut i64,
) {
    egui::ComboBox::from_id_salt(salt)
        .width(width)
        .selected_text(buffer_len(*value))
        .show_ui(ui, |ui| {
            for m in BUFFER_CHOICES {
                crate::controls::pick_value(ui, value, m, buffer_len(m));
            }
        });
}

/// A buffer's length as shown: "None", "15m" or "2h".
pub(crate) fn buffer_len(m: i64) -> String {
    if m == 0 {
        tr("None").to_string()
    } else {
        fmt_duration(m)
    }
}

/// An editor field's name, at the left of its column.
fn editor_label(ui: &mut egui::Ui, text: &str, muted: egui::Color32) -> egui::Response {
    ui.allocate_ui_with_layout(
        egui::vec2(EDITOR_LABEL_W, 20.0),
        egui::Layout::left_to_right(Align::Center),
        |ui| {
            ui.set_min_width(EDITOR_LABEL_W);
            ui.label(RichText::new(text).size(theme::size::LABEL).color(muted))
        },
    )
    .inner
}

/// An editor field's name with an (i) after it that opens the guide.
fn editor_label_info(
    ui: &mut egui::Ui,
    text: &str,
    muted: egui::Color32,
    tip: &str,
    page: &str,
    topic: &str,
) {
    ui.allocate_ui_with_layout(
        egui::vec2(EDITOR_LABEL_W, 20.0),
        egui::Layout::left_to_right(Align::Center),
        |ui| {
            ui.set_min_width(EDITOR_LABEL_W);
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.label(RichText::new(text).size(theme::size::LABEL).color(muted));
            crate::guide::info_sized(ui, tip, page, topic, theme::size::SMALL);
        },
    );
}

/// The (i) after the Task, Event and Frame choice of the new block window.
fn block_kinds_info(ui: &mut egui::Ui) {
    crate::guide::info_sized(
        ui,
        tr("Task: time booked to work on a task, which stays in your list until it is done. Event: an appointment in one of your calendars. Frame: time kept free every week for a kind of work, which the planner fills with matching tasks."),
        crate::guide::page::BLOCKS,
        "Task, event or frame",
        theme::size::SMALL,
    );
}

/// The editor's notes, at the end of its fields; Ctrl+Enter saves. Notes
/// are Markdown: while the text is not being typed in they are drawn so,
/// with the boxes of their checklist to tick, and a click on them opens
/// the text. An editor that would open on its notes shows them drawn when
/// there are some. Enter after a list item starts the next one,
/// and Tab and Shift+Tab change its level.
fn editor_notes(ui: &mut egui::Ui, notes: &mut String, hint: &str, focus: &mut bool) -> bool {
    ui.add_space(theme::space::TIGHT);
    let key = notes_key(ui, hint);
    let text_id = key.with("text");
    let opened = ui.data_mut(|d| d.remove_temp::<bool>(key).unwrap_or(false));
    let typing = ui.memory(|m| m.has_focus(text_id));
    let save = ui.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Enter));
    if !notes.trim().is_empty() && !opened && !typing {
        *focus = false;
        if let Some(act) = notes_drawn(ui, notes, key) {
            if let Some(t) = act.apply(notes) {
                *notes = t;
            }
        }
        return save;
    }
    let levels = typing && shift_typed(ui, notes, text_id);
    let mut out = egui::TextEdit::multiline(notes)
        .id(text_id)
        .hint_text(hint)
        .lock_focus(levels)
        .desired_rows(3)
        .desired_width(f32::INFINITY)
        .show(ui);
    let r = out.response.response.clone();
    // a list goes on past Enter; Shift+Enter is a plain new line
    if r.changed() && ui.input(|i| i.key_pressed(egui::Key::Enter) && !i.modifiers.any()) {
        let at = out.cursor_range.map(|c| c.primary.index.0);
        if let Some((text, cursor)) = at.and_then(|at| crate::notes::continue_list(notes, at)) {
            *notes = text;
            out.state
                .cursor
                .set_char_range(Some(egui::text::CCursorRange::one(
                    egui::text::CCursor::new(cursor),
                )));
            out.state.store(ui.ctx(), text_id);
        }
    }
    let mut pending = *focus || opened;
    grab_focus(ui, &r, notes.chars().count(), &mut pending);
    *focus = *focus && pending;
    save
}

/// Tab and Shift+Tab on a list line of the notes being typed in `id`: it
/// goes a level deeper, or less deep, with what is under it. Whether the
/// cursor is on a line that has a level to go to; else Tab leaves the
/// field, as everywhere.
fn shift_typed(ui: &egui::Ui, notes: &mut String, id: Id) -> bool {
    use crate::checklist::shift_line;
    use egui::{Key, Modifiers};
    let Some(mut state) = egui::text_edit::TextEditState::load(ui.ctx(), id) else {
        return false;
    };
    let Some(at) = state.cursor.char_range().map(|c| c.primary.index.0) else {
        return false;
    };
    let ways = [true, false].map(|out| shift_line(notes, at, out));
    if ways.iter().all(Option::is_none) {
        return false;
    }
    // Shift first: a plain Tab would match it too
    for (way, m) in ways.into_iter().zip([Modifiers::SHIFT, Modifiers::NONE]) {
        if !ui.input_mut(|i| i.consume_key(m, Key::Tab)) {
            continue;
        }
        if let Some((text, cursor)) = way {
            *notes = text;
            let cursor = egui::text::CCursor::new(cursor);
            state
                .cursor
                .set_char_range(Some(egui::text::CCursorRange::one(cursor)));
            state.store(ui.ctx(), id);
        }
        break;
    }
    true
}

/// Notes drawn as Markdown in a box shaped like the text field they open
/// into; a click on them, not on a box or a link, opens it (`key` is set).
/// Gives back an item ticked or dragged to another place.
fn notes_drawn(ui: &mut egui::Ui, notes: &str, key: Id) -> Option<crate::markdown::NoteAct> {
    let pal = crate::Palette::new(ui.visuals().dark_mode);
    let v = ui.visuals().clone();
    let out = ui.scope_builder(egui::UiBuilder::new().sense(egui::Sense::click()), |ui| {
        egui::Frame::new()
            .fill(v.text_edit_bg_color())
            .stroke(crate::controls::edge(v.dark_mode))
            .corner_radius(v.widgets.inactive.corner_radius)
            .inner_margin(Margin::symmetric(4, 4))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                // the words take no clicks, so a click on them opens the text
                ui.style_mut().interaction.selectable_labels = false;
                crate::markdown::show(ui, &pal, notes, theme::size::BODY, true)
            })
            .inner
    });
    let act = out.inner;
    let r = out.response.on_hover_cursor(egui::CursorIcon::Text);
    // a click on the words, an item's too, opens the text
    let words = act == Some(crate::markdown::NoteAct::Clicked);
    if (r.clicked() && act.is_none()) || words {
        open_notes(ui, key);
    }
    act.filter(|_| !words)
}

/// Under a task's notes: a button that starts a new subtask (a `- [ ]`
/// line) at the end of the notes and opens them to type it, with how many
/// subtasks are done. `hint` names the notes field.
fn subtask_row(ui: &mut egui::Ui, notes: &mut String, hint: &str, muted: egui::Color32) {
    ui.add_space(theme::space::HAIR);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = theme::space::TIGHT;
        let add = ui
            .add(crate::controls::compact(
                ui,
                crate::controls::Btn::Ghost,
                format!("{} {}", icons::PLUS, tr("Add subtask")),
            ))
            .on_hover_text(tr("Adds a - [ ] line to the notes"));
        if add.clicked() {
            *notes = crate::notes::add_subtask(notes, "");
            open_notes(ui, notes_key(ui, hint));
        }
        crate::guide::info_sized(
            ui,
            tr("Each line of the notes written - [ ] is a subtask, with a box to tick. Notes are Markdown."),
            crate::guide::page::TASKS,
            "Subtasks",
            theme::size::SMALL,
        );
        if let Some((done, total)) = crate::notes::progress(notes) {
            ui.label(
                RichText::new(trf("{} of {} done", &[&done, &total]))
                    .size(theme::size::SMALL)
                    .color(muted),
            );
        }
    });
}

/// Where the notes field with the hint `hint`, drawn in `ui`, keeps
/// whether it was asked to open.
fn notes_key(ui: &egui::Ui, hint: &str) -> Id {
    ui.make_persistent_id(("notes", hint))
}

/// Opens the notes field of `key` for typing, the cursor at its end.
fn open_notes(ui: &egui::Ui, key: Id) {
    ui.data_mut(|d| d.insert_temp(key, true));
    ui.ctx().request_repaint();
}

/// What was pressed at the foot of an editor window.
#[derive(Clone, Copy, Default)]
struct Pressed {
    save: bool,
    cancel: bool,
    delete: bool,
    skip: bool,
    /// which events of a repeat Save was for, once asked
    scope: Option<SeriesScope>,
    /// while unsaved changes were asked about: drop them, or go on editing
    discard: bool,
    keep: bool,
}

/// What an editor window offers besides Save and Cancel.
#[derive(Clone, Copy, Default)]
struct Offer {
    delete: bool,
    /// Some(is it skipped now) shows Skip or Unskip
    skip: Option<bool>,
    /// ask which events of its repeat to save to or delete, in place of
    /// the buttons
    scope: Option<ScopeFor>,
}

/// [Delete] [Skip event] … [Cancel] [Save], kept at the foot of the editor
/// window whatever its size.
fn editor_buttons(ui: &mut egui::Ui, offer: Offer, asking: bool) -> Pressed {
    use crate::controls::{button, button_row, Btn};
    let mut out = Pressed::default();
    // a question stands on its own line over its buttons, so it is never cut
    if asking {
        ui.label(RichText::new(tr("Discard unsaved changes?")).strong());
        button_row(
            ui,
            |ui| out.discard = ui.add(button(ui, Btn::Danger, tr("Discard"))).clicked(),
            |ui| {
                out.save = ui
                    .add(button(ui, Btn::Primary, tr("Save")))
                    .on_hover_text(tr("Ctrl+Enter"))
                    .clicked();
                out.keep = ui
                    .add(button(ui, Btn::Secondary, tr("Keep editing")))
                    .on_hover_text(tr("Esc"))
                    .clicked();
            },
        );
        return out;
    }
    if let Some(what) = offer.scope {
        // one of a repeat's events: the edit or the deletion may be for the
        // others too
        let (ask, kind) = match what {
            ScopeFor::Delete => (tr("Delete which events?"), Btn::Danger),
            ScopeFor::Save => (tr("Save changes to which events?"), Btn::Secondary),
        };
        ui.label(RichText::new(ask).strong());
        button_row(
            ui,
            |ui| {
                for (scope, text) in [
                    (SeriesScope::This, tr("This one")),
                    (SeriesScope::Following, tr("This and following")),
                    (SeriesScope::All, tr("All")),
                ] {
                    if ui.add(button(ui, kind, text)).clicked() {
                        out.scope = Some(scope);
                        match what {
                            ScopeFor::Save => out.save = true,
                            ScopeFor::Delete => out.delete = true,
                        }
                    }
                }
            },
            |ui| {
                out.keep = ui
                    .add(button(ui, Btn::Secondary, tr("Cancel")))
                    .on_hover_text(tr("Esc"))
                    .clicked();
            },
        );
        return out;
    }
    button_row(
        ui,
        |ui| {
            if offer.delete {
                out.delete = ui.add(button(ui, Btn::Danger, tr("Delete"))).clicked();
            }
            // it acts on the event at once and the window stays open, so
            // it sits with Delete, away from Cancel and Save, and says what
            // it skips, as the block's menu does
            if let Some(skipped) = offer.skip {
                let (text, tip) = if skipped {
                    (tr("Unskip event"), tr("Show it as a usual event again"))
                } else {
                    (tr("Skip event"), tr("Grey out only this event and let other blocks use its time. It stays on the calendar."))
                };
                out.skip = ui
                    .add(button(ui, Btn::Ghost, text))
                    .on_hover_text(tip)
                    .clicked();
            }
        },
        |ui| {
            out.save = ui
                .add(button(ui, Btn::Primary, tr("Save")))
                .on_hover_text(tr("Ctrl+Enter"))
                .clicked();
            out.cancel = ui
                .add(button(ui, Btn::Secondary, tr("Cancel")))
                .on_hover_text(tr("Esc"))
                .clicked();
        },
    );
    out
}

/// A dropdown where one thing is picked, drawn as `pick_many` draws its
/// rows. `items` are (value, text, colour).
fn pick_one(
    ui: &mut egui::Ui,
    salt: &str,
    items: &[(u64, String, egui::Color32)],
    current: &mut u64,
) {
    let shown = items
        .iter()
        .find(|i| i.0 == *current)
        .map(|i| i.1.clone())
        .unwrap_or_default();
    egui::ComboBox::from_id_salt(salt)
        .selected_text(shown)
        .height(320.0)
        .show_ui(ui, |ui| {
            for (v, text, col) in items {
                if crate::controls::pick_look(ui, *v == *current, text, *col).clicked() {
                    *current = *v;
                }
            }
        });
}

/// A calendar out of `from`.
fn calendar_pick<'a>(
    ui: &mut egui::Ui,
    salt: &str,
    from: impl Iterator<Item = &'a Calendar>,
    shown: Option<&Calendar>,
    current: &mut u64,
) {
    egui::ComboBox::from_id_salt(salt)
        .selected_text(shown.map(|c| c.name.clone()).unwrap_or_default())
        .height(320.0)
        .show_ui(ui, |ui| {
            for c in from {
                let row = format!("{} {}", icons::CIRCLE, c.name);
                if crate::controls::pick_look(ui, *current == c.id, &row, rgb(c.color)).clicked() {
                    *current = c.id;
                }
            }
        });
}

/// A task's list out of `items`, with a "+" for a new one, whose name it
/// gives back.
fn list_pick(
    ui: &mut egui::Ui,
    salt: &str,
    items: &[(u64, String, egui::Color32)],
    current: &mut u64,
) -> Option<String> {
    ui.horizontal(|ui| {
        pick_one(ui, salt, items, current);
        add_button(ui, salt, tr("New list"))
    })
    .inner
}

/// Tags ticked in the list of `all`, or typed after the "+".
fn tag_pick(ui: &mut egui::Ui, salt: &str, all: &[String], tags: &mut Vec<String>) {
    let has = |tags: &[String], t: &str| tags.iter().any(|x| x.eq_ignore_ascii_case(t));
    ui.horizontal(|ui| {
        let text = ui.visuals().text_color();
        let items: Vec<(String, egui::Color32, bool)> = all
            .iter()
            .map(|t| (format!("#{t}"), text, has(tags, t)))
            .collect();
        match pick_many(ui, salt, tr("No tags"), &items) {
            Some(CLEAR) => tags.clear(),
            Some(i) if items[i].2 => tags.retain(|t| !t.eq_ignore_ascii_case(&all[i])),
            Some(i) => tags.push(all[i].clone()),
            None => {}
        }
        // a tag is one word, so several typed at once are several tags
        let typed = add_button(ui, salt, tr("New tag")).unwrap_or_default();
        for tag in typed.split_whitespace() {
            let tag = tag.trim_start_matches('#');
            if !tag.is_empty() && !has(tags, tag) {
                tags.push(tag.to_string());
            }
        }
    });
}

fn priority_pick(ui: &mut egui::Ui, salt: &str, priority: &mut u8) {
    egui::ComboBox::from_id_salt(salt)
        .selected_text(priority_name(*priority))
        .show_ui(ui, |ui| {
            for v in [0u8, 1, 5, 9] {
                crate::controls::pick_value(ui, priority, v, priority_name(v));
            }
        });
}

/// The lengths a task may be given or a frame may take at most; `none`
/// names the choice of no length.
fn length_pick(ui: &mut egui::Ui, salt: &str, none: &str, length: &mut Option<i64>) {
    let name = |d: Option<i64>| d.map(fmt_duration).unwrap_or_else(|| none.to_string());
    egui::ComboBox::from_id_salt(salt)
        .selected_text(name(*length))
        .show_ui(ui, |ui| {
            crate::controls::pick_value(ui, length, None, name(None));
            for m in [15, 30, 45, 60, 90, 120, 180, 240] {
                crate::controls::pick_value(ui, length, Some(m), name(Some(m)));
            }
        });
}

/// A row of colour swatches: the calendar's own first, then the event
/// colours. `color` is None for the calendar's.
fn color_row(ui: &mut egui::Ui, cal_color: [u8; 3], color: &mut Option<[u8; 3]>) {
    swatches(ui, cal_color, tr("Calendar colour"), color);
}

/// The colour dots of an item that takes `base`, its calendar's or list's
/// colour, while it has none of its own: the first dot is that one, for
/// None. Tells whether a dot was clicked, rather than the picker used.
pub(crate) fn swatches(
    ui: &mut egui::Ui,
    base: [u8; 3],
    base_tip: &str,
    color: &mut Option<[u8; 3]>,
) -> bool {
    swatch_grid(ui, Some((base, base_tip)), color)
}

/// The colour dots of a calendar, list or tag, which always has a colour.
/// Tells whether a dot was clicked, rather than the picker used.
pub(crate) fn swatches_of(ui: &mut egui::Ui, color: &mut [u8; 3]) -> bool {
    let mut c = Some(*color);
    let clicked = swatch_grid(ui, None, &mut c);
    *color = c.unwrap_or(*color);
    clicked
}

/// Every palette is drawn here: the base colour if there is one, then the
/// palette, then one of one's own, which unfolds a picker under them. Each
/// dot takes clicks across 24 px, the smallest target. Where one row
/// doesn't fit, they go in rows of seven.
fn swatch_grid(
    ui: &mut egui::Ui,
    base: Option<([u8; 3], &str)>,
    color: &mut Option<[u8; 3]>,
) -> bool {
    const CELL: f32 = 24.0;
    let key = ui.scope_id().with("own-colour");
    let own = color.filter(|c| off_palette(*c) && base.is_none_or(|b| b.0 != *c));
    // (what picking it sets, the colour shown, its name)
    type Dot<'a> = (Option<[u8; 3]>, [u8; 3], &'a str);
    let dots: Vec<Dot> = base
        .iter()
        .map(|(c, tip)| (None, *c, *tip))
        .chain(EVENT_COLORS.iter().map(|(c, n)| (Some(*c), *c, tr(n))))
        .collect();
    // the palette and the own-colour dot
    let one_row = ui.available_width() >= CELL * (dots.len() + 1) as f32 + theme::space::SNUG;
    let mut clicked = false;
    // in a column of its own, as it may stand in a grid's cell
    ui.vertical(|ui| {
        let spacing = ui.spacing().item_spacing;
        ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
        let rows: Vec<&[Dot]> = dots.chunks(if one_row { dots.len() } else { 7 }).collect();
        let last = rows.len() - 1;
        for (k, row) in rows.into_iter().enumerate() {
            ui.horizontal(|ui| {
                for (i, (pick, col, tip)) in row.iter().enumerate() {
                    let (cr, resp) =
                        ui.allocate_exact_size(egui::vec2(CELL, CELL), egui::Sense::click());
                    ui.painter().circle_filled(cr.center(), 8.0, rgb(*col));
                    if *color == *pick {
                        ui.painter().circle_stroke(
                            cr.center(),
                            10.0,
                            Stroke::new(1.5_f32, ui.visuals().text_color()),
                        );
                    }
                    if resp.on_hover_text(*tip).clicked() {
                        *color = *pick;
                        clicked = true;
                        close_own(ui.ctx(), key);
                    }
                    // in one row the calendar's own colour stands apart
                    if one_row && base.is_some() && k == 0 && i == 0 {
                        ui.add_space(theme::space::SNUG);
                    }
                }
                if k == last {
                    own_dot(ui, key, own, CELL, 8.0, 10.0);
                }
            });
        }
        // the picker keeps the usual spacing
        ui.spacing_mut().item_spacing = spacing;
        let start = color.or(base.map(|b| b.0)).unwrap_or_default();
        if let Some(c) = own_picker(ui, key, start) {
            *color = Some(c);
        }
    });
    clicked
}

/// The place of an event or task, as one line of text. Typing a new
/// text forgets the spot on the map the old one had.
/// Beside it, a button that finds the place, and one that shows it on the
/// map `open` names, or on Google's when it was found there. `salt` tells
/// the editors' pickers apart.
fn place_field(
    ui: &mut egui::Ui,
    salt: &str,
    place: &mut Option<Place>,
    open: OpenIn,
    provider: MapProvider,
) {
    let picker = crate::ids::place_picker(salt);
    let open = open.for_place(place.as_ref());
    // test aid: the first field drawn opens its picker
    if let Some(words) = &crate::testaid::get().pick {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| {
            crate::maps::picker::open_searching(ui.ctx(), picker, place, provider, words)
        });
    }
    ui.horizontal(|ui| {
        // a window that can't be changed has its own, enabled one
        let link = place
            .as_ref()
            .filter(|_| ui.is_enabled())
            .and_then(|p| open.link(p));
        let find = ui.is_enabled();
        // the room the buttons took last time, so the field leaves them
        // just that: a button is drawn at least as wide as it is high, so
        // its icon alone doesn't tell
        let gap = ui.spacing().item_spacing.x;
        let room_id = ui
            .scope_id()
            .with(("place buttons", salt, find, link.is_some()));
        let guess = if find {
            icon_button_w(ui, icons::MAP_PIN) + gap
        } else {
            0.0
        } + if link.is_some() {
            icon_button_w(ui, icons::EXTERNAL_LINK) + gap
        } else {
            0.0
        };
        let buttons = ui.data(|d| d.get_temp::<f32>(room_id)).unwrap_or(guess);
        let mut text = one_line(place_text(place));
        let w = (ui.available_width() - buttons).max(80.0);
        let field = ui.add(
            egui::TextEdit::singleline(&mut text)
                .hint_text(tr("Add a place"))
                .desired_width(w),
        );
        if field.changed() {
            set_place_text(place, &text);
        }
        let mut right = field.rect.right();
        if find {
            // Google's places are a list, with no map
            let what = match crate::maps::Source::of(provider) {
                crate::maps::Source::Osm => tr("Find on the map"),
                crate::maps::Source::Google => tr("Find a place"),
            };
            let b = ui.button(icons::MAP_PIN).on_hover_text(what);
            right = b.rect.right();
            if b.clicked() {
                crate::maps::picker::open(ui.ctx(), picker, place, provider);
            }
        }
        if let Some(url) = link {
            right = open_place_button(ui, &url, open, false).right();
        }
        let took = right - field.rect.right();
        if (took - buttons).abs() > 0.5 {
            ui.data_mut(|d| d.insert_temp(room_id, took));
            ui.ctx()
                .request_discard("the place buttons took other room");
        }
    });
    match crate::maps::picker::show(ui.ctx(), picker) {
        Some(crate::maps::picker::Closed::Use(p)) => *place = p,
        Some(crate::maps::picker::Closed::Cancel) | None => {}
    }
}

/// How much wider the widest of `names` is in the language shown than in
/// English, as a window's muted field names are drawn.
fn label_growth(ctx: &egui::Context, names: &[&'static str]) -> f32 {
    let font = egui::TextStyle::Body.resolve(&ctx.global_style());
    let width = |t: &str| {
        ctx.fonts_mut(|f| {
            f.layout_no_wrap(t.to_string(), font.clone(), egui::Color32::WHITE)
                .size()
                .x
        })
    };
    let widest = |shown: &dyn Fn(&'static str) -> &'static str| {
        names.iter().map(|n| width(shown(n))).fold(0.0, f32::max)
    };
    (widest(&tr) - widest(&|n| n)).max(0.0)
}

/// How wide a button showing only `icon` is drawn.
fn icon_button_w(ui: &egui::Ui, icon: &str) -> f32 {
    let galley = egui::WidgetText::from(icon).into_galley(
        ui,
        Some(egui::TextWrapMode::Extend),
        f32::INFINITY,
        egui::TextStyle::Button,
    );
    galley.size().x + 2.0 * ui.spacing().button_padding.x
}

/// The map under a place whose spot is known, which can be dragged and
/// zoomed. It starts on the spot, and goes back there when the spot changes.
fn place_map(ui: &mut egui::Ui, salt: &str, spot: (f64, f64)) {
    let id = crate::ids::place_map(salt);
    let kept = ui.data(|d| d.get_temp::<(crate::maps::MapView, (f64, f64))>(id));
    let mut view = kept
        .filter(|k| k.1 == spot)
        .map(|k| k.0)
        .unwrap_or(crate::maps::MapView {
            center: spot,
            zoom: 16.0,
        });
    let size = egui::vec2(ui.available_width().max(160.0), 160.0);
    crate::maps::show(ui, &mut view, Some(spot), size);
    ui.data_mut(|d| d.insert_temp(id, (view, spot)));
}

/// What `open_place_button` shows.
fn open_place_label(open: OpenIn, words: bool) -> String {
    if words {
        format!("{}  {}", icons::MAP_PIN, trf("Open in {}", &[&open.name()]))
    } else {
        icons::EXTERNAL_LINK.to_string()
    }
}

/// Opens a place's link in the browser or map app: a pin alone, or a
/// pin and "Open in …" for a window where the place can't be edited.
fn open_place_button(ui: &mut egui::Ui, url: &str, open: OpenIn, words: bool) -> egui::Rect {
    let what = trf("Open in {}", &[&open.name()]);
    let b = ui
        .button(open_place_label(open, words))
        .on_hover_text(if words { url.to_string() } else { what });
    if b.clicked() {
        crate::platform::open_url(url);
    }
    b.rect
}

/// Starts the part of a window that changes with what is being made. It
/// comes back as a `Ui` of its own: the fields drawn in it fade in after
/// `kind` changes, and the room they take glides to their height.
fn morph_begin(ui: &mut egui::Ui, kind: u8) -> egui::Ui {
    let ctx = ui.ctx().clone();
    let id = ui.scope_id().with("morph");
    let frame = ctx.cumulative_frame_nr();
    let now = ctx.input(|i| i.time);
    // (height of the fields, the frame they were drawn in, the kind, when it changed)
    let last = ctx
        .data(|d| d.get_temp::<(f32, u64, u8, f64)>(id))
        .filter(|l| l.1 + 1 >= frame);
    let since = match last {
        Some(l) if l.2 == kind => l.3,
        Some(_) => now,
        None => now - 10.0,
    };
    let secs = motion::LONG.secs();
    let h = last.map(|l| ctx.animate_value_with_time(id.with("h"), l.0, secs));
    ctx.data_mut(|d| d.insert_temp(id.with("now"), (frame, kind, since)));
    let top = ui.cursor().min;
    let w = ui.available_width();
    let rect = match h {
        Some(h) => {
            ui.allocate_exact_size(egui::vec2(w, h), egui::Sense::hover())
                .0
        }
        None => egui::Rect::from_min_size(top, egui::vec2(w, 0.0)),
    };
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(egui::Rect::from_min_size(
        rect.min,
        egui::vec2(w, f32::INFINITY),
    )));
    if h.is_some() {
        child.set_clip_rect(rect.expand2(egui::vec2(4.0, 0.0)).intersect(ui.clip_rect()));
    }
    let fade = if secs > 0.0 {
        (((now - since) as f32) / secs).clamp(0.0, 1.0)
    } else {
        1.0
    };
    if fade < 1.0 {
        child.set_opacity(fade);
        ctx.request_repaint();
    }
    if h.is_none() {
        // nothing was set aside yet: the fields take their room as they come
        ctx.data_mut(|d| d.insert_temp(id.with("grow"), true));
    }
    child
}

/// Ends what `morph_begin` began, with the `Ui` it gave.
fn morph_end(outer: &mut egui::Ui, child: &egui::Ui) {
    let ctx = outer.ctx().clone();
    let id = outer.scope_id().with("morph");
    let real = child.min_rect().height();
    if ctx
        .data_mut(|d| d.remove_temp::<bool>(id.with("grow")))
        .is_some()
    {
        outer.allocate_space(egui::vec2(child.min_rect().width(), real));
        // a window that just opened is its own size at once
        ctx.animate_value_with_time(id.with("h"), real, 0.0);
    }
    if let Some((frame, kind, since)) = ctx.data(|d| d.get_temp::<(u64, u8, f64)>(id.with("now"))) {
        ctx.data_mut(|d| d.insert_temp(id, (real, frame, kind, since)));
    }
}

impl App {
    /// The task lists as dropdown rows: (id, icon and name, colour), the
    /// Inbox first. `writable` leaves out lists that cannot take a task.
    pub(crate) fn list_items(&self, writable: bool) -> Vec<(u64, String, egui::Color32)> {
        let ids = std::iter::once(0).chain(
            self.data
                .lists
                .iter()
                .filter(|l| !writable || !l.read_only)
                .map(|l| l.id),
        );
        ids.map(|id| {
            let (_, col, icon) = self.data.list_look(id);
            let name = self.data.list_title(id);
            let icon = if icon.is_empty() {
                icons::CIRCLE.to_string()
            } else {
                icon
            };
            (id, format!("{icon} {name}"), rgb(col))
        })
        .collect()
    }

    /// Every tag in use on a task, and the ones in `own`, by name.
    fn all_tags(&self, own: &[String]) -> Vec<String> {
        let mut all: Vec<String> = self
            .data
            .tasks
            .iter()
            .flat_map(|t| &t.tags)
            .chain(own)
            .cloned()
            .collect();
        all.sort_by_key(|t| t.to_lowercase());
        all.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
        all
    }

    pub fn ui_dialogs(&mut self, ctx: &egui::Context) {
        let had_frame = self.frame_editor.is_some();
        self.dlg_peek(ctx);
        self.dlg_create(ctx);
        self.dlg_event(ctx);
        self.dlg_task(ctx);
        // a block window that has just turned to Frame was drawn in this pass
        // already, under the same id; the frame fields come in the next pass
        if had_frame
            || self
                .frame_editor
                .as_ref()
                .is_none_or(|f| f.from_block.is_none())
        {
            self.dlg_frame(ctx);
        }
        self.open_waiting();
        self.ui_settings_window(ctx);
        self.dlg_command(ctx);
        self.dlg_new_task(ctx);
        self.dlg_due_plan(ctx);
        self.set_aside_notice(ctx);
        self.update_notice(ctx);
        self.ui_feedback(ctx);
        self.dlg_toast(ctx);
    }

    /// Where an editor window opens: beside the block it came from, else at
    /// the main window's top right. Kept for as long as it edits that item.
    fn editor_spot(
        &self,
        ctx: &egui::Context,
        key: egui::Id,
        anchor: Option<egui::Rect>,
    ) -> egui::Pos2 {
        if let Some(p) = ctx.data(|d| d.get_temp::<egui::Pos2>(key)) {
            return p;
        }
        let main = ctx
            .input(|i| i.viewport().inner_rect)
            .unwrap_or(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 800.0),
            ));
        let p = match anchor {
            Some(r) => main.min + egui::vec2(r.right() + 12.0, r.top().max(40.0)),
            None => egui::pos2(main.right() - EDITOR_SIZE[0], main.top() + 64.0),
        };
        ctx.data_mut(|d| d.insert_temp(key, p));
        p
    }

    /// Shows an editor in a window of its own, so the person can work in the
    /// main window and come back to it; where the system can't open one it
    /// sits inside the main window. Closing it or Esc cancels. While `focus`
    /// is set the window asks the system for the keys, so typing goes in.
    #[allow(clippy::too_many_arguments)]
    fn edit_window(
        &mut self,
        ctx: &egui::Context,
        which: crate::Editor,
        title: &str,
        at: egui::Pos2,
        focus: bool,
        offer: Offer,
        changed: impl Fn(&App) -> bool,
        mut form: impl FnMut(&mut App, &mut egui::Ui) -> bool,
    ) -> Pressed {
        let asking = self.asking.contains(&which);
        let choosing = offer.scope.is_some() && !asking;
        let mut builder = egui::ViewportBuilder::default()
            .with_title(title)
            .with_app_id(crate::APP_ID)
            .with_position(at)
            .with_inner_size(EDITOR_SIZE)
            .with_min_inner_size([380.0, 300.0])
            .with_window_level(egui::WindowLevel::AlwaysOnTop);
        // drawn inside the main window, it sizes to its fields as dialogs
        // do, with no grip; a window of its own keeps the system's edges
        if ctx.embed_viewports() || !self.own_windows {
            builder = builder.with_resizable(false);
        }
        let mut out = Pressed::default();
        ctx.show_viewport_immediate(which.window_id(), builder, |ui, class| {
            if class == egui::ViewportClass::EmbeddedWindow {
                self.own_windows = false;
                // the window egui draws has a margin of its own, a
                // smaller one
                let own = ui.spacing().window_margin.left as f32;
                egui::Frame::new()
                    .inner_margin(EDITOR_MARGIN - own)
                    .show(ui, |ui| {
                        ui.set_width(popup_width(ui.ctx(), POPUP_W));
                        let save = popup_fields(ui, asking || choosing, |ui| form(self, ui));
                        ui.add_space(theme::space::TIGHT);
                        out = editor_buttons(ui, offer, asking);
                        out.save |= save;
                    });
                return;
            }
            self.own_windows = true;
            let ctx = ui.ctx().clone();
            if focus {
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            }
            // the buttons sit at the foot of the window; the fields scroll above them
            let foot = egui::Panel::bottom(ids::editor_buttons())
                .show_separator_line(false)
                .frame(
                    egui::Frame::new()
                        .fill(self.pal.bg)
                        .inner_margin(egui::Margin {
                            top: theme::space::ITEM as i8,
                            ..Margin::same(EDITOR_MARGIN as i8)
                        }),
                )
                .show(ui, |ui| out = editor_buttons(ui, offer, asking));
            let mut save = false;
            let mut content = egui::Vec2::ZERO;
            egui::CentralPanel::default()
                .frame(
                    egui::Frame::new()
                        .fill(self.pal.bg)
                        .inner_margin(egui::Margin {
                            bottom: 0,
                            ..Margin::same(EDITOR_MARGIN as i8)
                        }),
                )
                .show(ui, |ui| {
                    content = egui::ScrollArea::vertical()
                        .auto_shrink([false; 2])
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            save = form(self, ui);
                        })
                        .content_size;
                });
            out.save |= save;
            self.toast_in_window(&ctx, foot.response.rect.height());
            // a window just opened grows to show all its fields, the notes
            // at the end too, within the screen; after that its size is the
            // person's
            // (egui forgets a closed window, so its passes count from 0 again;
            // the system may not tell where a window is, as on Wayland, but
            // its size is the size of what is drawn in it)
            if ctx.cumulative_pass_nr() < 6 {
                let want = egui::vec2(
                    content.x + 2.0 * EDITOR_MARGIN,
                    content.y + EDITOR_MARGIN + foot.response.rect.height(),
                )
                .max(EDITOR_SIZE.into());
                let screen = ctx.input(|i| i.viewport().monitor_size);
                let want = screen.map_or(want, |s| want.min(s - egui::vec2(40.0, 80.0)));
                let now = ctx.viewport_rect().size();
                if want.x > now.x + 0.5 || want.y > now.y + 0.5 {
                    ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(want));
                    if let Some(s) = screen {
                        // kept on the screen, as far as the system lets it be moved
                        let at = egui::pos2(
                            at.x.min(s.x - want.x - 20.0).max(0.0),
                            at.y.min(s.y - want.y - 60.0).max(0.0),
                        );
                        ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(at));
                    }
                }
            }
            let (close, esc) = ctx.input(|i| {
                (
                    i.viewport().close_requested(),
                    i.key_pressed(egui::Key::Escape),
                )
            });
            if close {
                // the window stays until the unsaved changes are asked about
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            }
            out.cancel |= close;
            out.keep |= (asking || choosing) && esc;
            out.cancel |= esc && !asking && !choosing;
        });
        // leaving with changes not saved asks first; while it asks, closing
        // again only keeps the question up
        if asking {
            if out.discard {
                out.cancel = true;
            } else if out.cancel || out.keep {
                out.cancel = false;
                if out.keep {
                    self.asking.remove(&which);
                }
            }
        } else if out.cancel && changed(self) {
            out.cancel = false;
            self.asking.insert(which);
        }
        if out.save || out.cancel || out.delete {
            self.asking.remove(&which);
        }
        out
    }
}

#[cfg(test)]
mod tests;
