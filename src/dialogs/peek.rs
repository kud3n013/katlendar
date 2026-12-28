//! The card of details one click on a block or a task opens beside it, as
//! a calendar's popover does: the title, when it is, and a row per fact,
//! with Edit, Duplicate and Delete at the top. Events and tasks are
//! siblings here: both cards are one `Card`, drawn by one function.

use super::*;
use crate::api::NoteOf;
use crate::strings::trn;
use crate::PeekOf;

/// How wide the card's content is.
const PEEK_W: f32 = 320.0;
/// The column the rows' icons sit in.
const ICON_COL: f32 = 28.0;
/// How many lines of notes the card shows before it stops with "…".
const NOTE_LINES: usize = 6;
/// How tall notes get before they scroll.
const NOTES_H: f32 = 280.0;

/// One line of the card: an icon and what it says.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Row {
    pub icon: &'static str,
    pub text: String,
    /// what the row is, shown on hovering its icon
    pub tip: &'static str,
    /// a colour dot before the text: the calendar's or the list's
    pub dot: Option<egui::Color32>,
    /// greyed: a state rather than a fact (read-only, skipped, completed)
    pub muted: bool,
    /// in the danger colour: a deadline gone by
    pub warn: bool,
    /// notes, drawn as Markdown
    pub markdown: bool,
    /// whose notes a tick in them changes; None when they can't be changed
    pub ticks: Option<NoteOf>,
}

impl Row {
    fn new(icon: &'static str, tip: &'static str, text: impl Into<String>) -> Self {
        Row {
            icon,
            text: text.into(),
            tip,
            dot: None,
            muted: false,
            warn: false,
            markdown: false,
            ticks: None,
        }
    }

    /// Notes, drawn as Markdown; a tick in them goes to `ticks`.
    fn notes(icon: &'static str, tip: &'static str, text: String, ticks: Option<NoteOf>) -> Self {
        Row {
            markdown: true,
            ticks,
            ..Row::new(icon, tip, text)
        }
    }
}

/// What the card's icon buttons do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Act {
    Edit,
    Duplicate,
    /// a plain event's delete, which asks which ones for a repeat
    Delete,
    /// take a task session off the calendar, keeping the task
    Unschedule,
    DeleteTask,
    /// open the note a task is written in
    OpenNote,
}

/// What a card shows.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Card {
    pub title: String,
    /// when it happens: an event's time, a task's due date
    pub when: String,
    pub when_warn: bool,
    pub color: egui::Color32,
    pub rows: Vec<Row>,
    pub acts: Vec<Act>,
    /// what Edit is called: a read-only event opens for its side notes
    pub edit_tip: &'static str,
}

/// When an event happens, as one line: "Sat, Dec 19, 11:30 – 16:00", or
/// its days when it lasts all day.
pub(crate) fn when_text(e: &Event, p: &Prefs, today: NaiveDate) -> String {
    let (s, end) = (e.start, e.end);
    if e.all_day {
        // the end of an all-day event is the midnight after its last day
        let last = (end.date().max(s.date() + Duration::days(1))) - Duration::days(1);
        if last == s.date() {
            fmt_date(s.date(), today)
        } else {
            format!("{} – {}", fmt_date(s.date(), today), fmt_date(last, today))
        }
    } else if s.date() == end.date() || end == midnight(s.date()) + Duration::days(1) {
        format!(
            "{}, {} – {}",
            fmt_date(s.date(), today),
            p.fmt_time(s.time()),
            p.fmt_time(end.time())
        )
    } else {
        format!(
            "{}, {} – {}, {}",
            fmt_date(s.date(), today),
            p.fmt_time(s.time()),
            fmt_date(end.date(), today),
            p.fmt_time(end.time())
        )
    }
}

/// The first lines of a note, with "…" where it goes on. One with a
/// checklist is whole: its items are counted and changed on the card.
fn note_text(notes: &str) -> Option<String> {
    if notes.trim().is_empty() {
        return None;
    }
    if crate::notes::progress(notes).is_some() {
        return Some(notes.trim_end().to_string());
    }
    let notes = notes.trim();
    let lines: Vec<&str> = notes.lines().collect();
    let mut out = lines
        .iter()
        .take(NOTE_LINES)
        .copied()
        .collect::<Vec<_>>()
        .join("\n");
    let mut cut = lines.len() > NOTE_LINES;
    if out.chars().count() > 400 {
        out = out.chars().take(400).collect();
        cut = true;
    }
    if cut {
        out = format!("{}…", out.trim_end());
    }
    Some(out)
}

impl App {
    /// The rows a task adds to a card, in the order both cards use: its
    /// list, then its due date (a session's; a task's is the card's time),
    /// length, sessions, priority, tags, repeat and whether it is done.
    fn task_rows(&self, t: &Task, rows: &mut Vec<Row>, session: bool, today: NaiveDate) {
        let mut list = Row::new(icons::LIST_TODO, tr("List"), self.data.list_title(t.list));
        list.dot = Some(rgb(self.data.color_of_list(t.list)));
        rows.push(list);
        if session {
            if let Some(d) = t.due {
                let mut due = Row::new(
                    icons::FLAG,
                    tr("Due"),
                    trf("Due {}", &[&fmt_date(d, today)]),
                );
                due.warn = d < today && !t.done;
                rows.push(due);
            }
        } else {
            if let Some(m) = t.duration_min {
                rows.push(Row::new(icons::CLOCK, tr("Duration"), fmt_duration(m)));
            }
            let mut blocks: Vec<&Event> = self
                .data
                .events
                .iter()
                .filter(|e| e.task_id == Some(t.id))
                .collect();
            blocks.sort_by_key(|e| e.start);
            // the next session, else the last one
            let now = Self::now();
            if let Some(next) = blocks
                .iter()
                .find(|e| e.end > now)
                .or(blocks.last())
                .copied()
            {
                let when = when_text(next, &self.data.prefs, today);
                let text = if blocks.len() > 1 {
                    format!(
                        "{when} · {}",
                        trn(
                            blocks.len() - 1,
                            "1 more session",
                            "{} more sessions",
                            &[&(blocks.len() - 1)],
                        )
                    )
                } else {
                    when
                };
                rows.push(Row::new(icons::CALENDAR_CHECK, tr("Scheduled"), text));
            }
        }
        if let Some(worked) = self.worked_text(t.id) {
            rows.push(Row::new(icons::TIMER, tr("Time worked"), worked));
        }
        if t.priority != 0 {
            let mut prio = Row::new(
                icons::GAUGE,
                tr("Priority"),
                trf("{} priority", &[&priority_name(t.priority)]),
            );
            prio.warn = t.priority <= 3 && !t.done;
            rows.push(prio);
        }
        if !t.tags.is_empty() {
            let tags: Vec<String> = t.tags.iter().map(|g| format!("#{g}")).collect();
            rows.push(Row::new(icons::TAG, tr("Tags"), tags.join("  ")));
        }
        if t.repeat != Repeat::None {
            rows.push(Row::new(
                icons::REPEAT,
                tr("Repeat"),
                t.repeat.label_on(t.due),
            ));
        }
        if t.done {
            let mut done = Row::new(icons::CHECK, tr("Completed"), tr("Completed"));
            done.muted = true;
            rows.push(done);
        }
        if let Some((done, total)) = crate::notes::progress(&t.notes) {
            rows.push(Row::new(
                icons::LIST_CHECKS,
                tr("Subtasks"),
                trn(
                    total,
                    "{} of 1 subtask done",
                    "{} of {} subtasks done",
                    &[&done, &total],
                ),
            ));
        }
    }

    /// The way to the note of a task that is written in one.
    fn note_act(&self, t: &Task) -> Vec<Act> {
        let link = crate::sync::vault::note_link(&self.data, t);
        link.map(|_| Act::OpenNote).into_iter().collect()
    }

    /// Opens the note a task is written in, in Obsidian.
    pub fn open_note(&mut self, id: u64) {
        let link = (self.data.task(id)).and_then(|t| crate::sync::vault::note_link(&self.data, t));
        if let Some(link) = link.filter(|_| self.shot.is_none()) {
            crate::platform::open_url(&link);
        }
    }

    /// What the card of `of` shows; None once it is gone.
    pub(crate) fn peek_card(&self, of: PeekOf) -> Option<Card> {
        let today = Self::now().date();
        let mut rows = vec![];
        let place = |rows: &mut Vec<Row>, p: &Option<Place>| {
            if let Some(p) = p.as_ref().filter(|p| !p.text.trim().is_empty()) {
                rows.push(Row::new(icons::MAP_PIN, tr("Location"), p.text.trim()));
            }
        };
        match of {
            PeekOf::Event(id) => {
                let stored = self.data.event(id)?;
                // a session shows its task's name, place and note
                let e = self.shown_event(id)?;
                let task = e.task_id.and_then(|t| self.data.task(t));
                let locked = self.data.locked(stored);
                place(&mut rows, &e.place);
                if let Some(t) = task {
                    self.task_rows(t, &mut rows, true, today);
                } else {
                    let cal = self.data.calendar(e.calendar);
                    let mut c = Row::new(
                        icons::CALENDAR,
                        tr("Calendar"),
                        cal.map(|c| c.name.clone()).unwrap_or_default(),
                    );
                    c.dot = Some(rgb(self.data.calendar_color(e.calendar)));
                    rows.push(c);
                    if self.data.series_others(id) > 0 {
                        rows.push(Row::new(
                            icons::REPEAT,
                            tr("Repeat"),
                            tr("Part of a repeat"),
                        ));
                    }
                }
                if let Some(why) = locked {
                    let mut r = Row::new(icons::LOCK, tr("Read-only"), why);
                    r.muted = true;
                    rows.push(r);
                }
                if stored.skipped {
                    let mut r = Row::new(icons::BAN, tr("Skipped"), tr("Skipped"));
                    r.muted = true;
                    rows.push(r);
                }
                if let Some(n) = note_text(&stored.side_notes) {
                    rows.push(Row::notes(icons::NOTEBOOK_PEN, tr("Side notes"), n, None));
                }
                if let Some(n) = note_text(&e.notes) {
                    // a session's ticks go to its task's notes
                    let ticks = (task.is_some() || locked.is_none()).then_some(NoteOf::Event(id));
                    rows.push(Row::notes(icons::ALIGN_LEFT, tr("Notes"), n, ticks));
                }
                let acts = if let Some(t) = task {
                    let mut acts = self.note_act(t);
                    acts.extend([Act::Edit, Act::Unschedule, Act::DeleteTask]);
                    acts
                } else if locked.is_some() {
                    vec![Act::Edit, Act::Duplicate]
                } else {
                    vec![Act::Edit, Act::Duplicate, Act::Delete]
                };
                let title = if e.title.trim().is_empty() {
                    tr("(No title)").to_string()
                } else {
                    e.title.clone()
                };
                Some(Card {
                    title,
                    when: when_text(&e, &self.data.prefs, today),
                    when_warn: false,
                    color: rgb(self.data.event_color(stored)),
                    rows,
                    acts,
                    edit_tip: if locked.is_some() {
                        tr("Side notes…")
                    } else {
                        tr("Edit…")
                    },
                })
            }
            PeekOf::Task(id) => {
                let t = self.data.task(id)?;
                place(&mut rows, &t.place);
                self.task_rows(t, &mut rows, false, today);
                if let Some(n) = note_text(&t.notes) {
                    rows.push(Row::notes(
                        icons::ALIGN_LEFT,
                        tr("Notes"),
                        n,
                        Some(NoteOf::Task(id)),
                    ));
                }
                let (when, when_warn) = match t.due {
                    Some(d) => (trf("Due {}", &[&fmt_date(d, today)]), d < today && !t.done),
                    None => (tr("No due date").to_string(), false),
                };
                let title = if t.title.trim().is_empty() {
                    tr("New task").to_string()
                } else {
                    t.title.clone()
                };
                let mut acts = self.note_act(t);
                acts.extend([Act::Edit, Act::DeleteTask]);
                Some(Card {
                    title,
                    when,
                    when_warn,
                    color: rgb(self.data.block_color(Some(t), self.data.task_calendar())),
                    rows,
                    acts,
                    edit_tip: tr("Edit…"),
                })
            }
        }
    }

    /// Draws the card of details, and does what its buttons ask.
    pub(super) fn dlg_peek(&mut self, ctx: &egui::Context) {
        let Some(mut peek) = self.peek.take() else {
            return;
        };
        // an event's card goes with its selection; turning the page closes it
        if matches!(peek.of, PeekOf::Event(id) if self.selected != Some(id))
            || peek.shown != (self.view, self.anchor)
            || self.drag.is_some()
            || self.drag_task.is_some()
        {
            return;
        }
        let Some(card) = self.peek_card(peek.of) else {
            return;
        };
        let pos = place_beside(
            ctx,
            ids::peek(),
            peek.anchor,
            egui::vec2(PEEK_W + 32.0, 220.0),
        );
        let pal = &self.pal;
        let mut act: Option<Act> = None;
        let mut tick: Option<(NoteOf, crate::markdown::NoteAct)> = None;
        let mut close = false;
        // a click in the menu of one of its rows is not a click elsewhere
        let menu = egui::Popup::is_any_open(ctx);
        let out = egui::Window::new("peek")
            .id(ids::peek())
            .title_bar(false)
            .resizable(false)
            .fixed_pos(pos)
            .show(ctx, |ui| {
                ui.set_width(PEEK_W);
                act = peek_card_ui(ui, pal, &card, &mut close, &mut tick);
            });
        let elsewhere = out.is_some_and(|o| o.response.clicked_elsewhere());
        if !peek.fresh && elsewhere && !menu {
            close = true;
        }
        peek.fresh = false;
        let (of, anchor) = (peek.of, peek.anchor);
        if !close && act.is_none() {
            self.peek = Some(peek);
        }
        if let Some(cmd) = tick.and_then(|(of, note)| note.command(of)) {
            let r = self.act(cmd);
            self.tell(ctx, &r);
        }
        let Some(act) = act else { return };
        match (of, act) {
            (PeekOf::Event(id), Act::Edit) => self.edit_event_at(id, Some(anchor)),
            (PeekOf::Event(id), Act::Duplicate) => self.duplicate_event(id, Some(anchor)),
            (PeekOf::Event(id), Act::Delete) => {
                // as the Delete key: one of a repeat's events asks which ones
                self.selected = Some(id);
                self.run(ctx, Cmd::Delete);
            }
            (PeekOf::Event(id), Act::Unschedule) => self.delete_event(ctx, id),
            (PeekOf::Event(id), Act::DeleteTask) => {
                if let Some(t) = self.data.event(id).and_then(|e| e.task_id) {
                    self.delete_task(ctx, t);
                }
            }
            (PeekOf::Event(id), Act::OpenNote) => {
                if let Some(t) = self.data.event(id).and_then(|e| e.task_id) {
                    self.open_note(t);
                }
            }
            (PeekOf::Task(id), Act::OpenNote) => self.open_note(id),
            (PeekOf::Task(id), Act::Edit) => self.edit_task(id),
            (PeekOf::Task(id), Act::DeleteTask) => self.delete_task(ctx, id),
            (PeekOf::Task(_), _) => {}
        }
    }
}

/// Draws a card: its buttons at the top right, the title beside a bar of
/// its colour, then its rows. Gives back the button pressed; `close` is set
/// when the card is closed, `tick` when an item of its notes is ticked or
/// dragged to another place.
fn peek_card_ui(
    ui: &mut egui::Ui,
    pal: &crate::Palette,
    card: &Card,
    close: &mut bool,
    tick: &mut Option<(NoteOf, crate::markdown::NoteAct)>,
) -> Option<Act> {
    let mut act = None;
    let c = (pal.bg, pal.muted, pal.text);
    let w = ui.available_width();
    ui.allocate_ui_with_layout(
        egui::vec2(w, 28.0),
        Layout::right_to_left(Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.x = theme::space::HAIR;
            if crate::panel::icon_btn(ui, icons::X, 16.0, tr("Close"), c).clicked() {
                *close = true;
            }
            // a short line between the card's actions and its way out
            let (r, _) = ui.allocate_exact_size(egui::vec2(9.0, 20.0), egui::Sense::hover());
            ui.painter().vline(
                r.center().x,
                r.y_range(),
                Stroke::new(theme::stroke::HAIR, pal.border),
            );
            for a in card.acts.iter().rev() {
                let (glyph, tip) = match a {
                    Act::Edit => (icons::PEN, card.edit_tip),
                    Act::Duplicate => (icons::COPY_PLUS, tr("Duplicate…")),
                    Act::Delete => (icons::TRASH, tr("Delete event")),
                    Act::Unschedule => (icons::CALENDAR_X, tr("Unschedule session")),
                    Act::DeleteTask => (icons::TRASH, tr("Delete task")),
                    Act::OpenNote => (icons::OBSIDIAN, tr("Open in Obsidian")),
                };
                if crate::panel::icon_btn(ui, glyph, 16.0, tip, c).clicked() {
                    act = Some(*a);
                }
            }
        },
    );
    ui.add_space(theme::space::TIGHT);
    // the title and its time, beside a bar of the colour
    let bar_w = 6.0;
    let head = ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let (bar, _) = ui.allocate_exact_size(egui::vec2(bar_w, 0.0), egui::Sense::hover());
        ui.add_space(ICON_COL - bar_w);
        let text = ui
            .vertical(|ui| {
                ui.spacing_mut().item_spacing.y = theme::space::HAIR;
                ui.add(
                    egui::Label::new(
                        RichText::new(&card.title)
                            .size(theme::size::TITLE)
                            .strong()
                            .color(pal.text),
                    )
                    .wrap(),
                );
                let when = RichText::new(&card.when).size(theme::size::BODY);
                ui.add(
                    egui::Label::new(if card.when_warn {
                        when.color(theme::danger(pal.dark))
                    } else {
                        when.color(pal.text)
                    })
                    .wrap(),
                );
            })
            .response
            .rect;
        (bar, text)
    });
    let (bar, text) = head.inner;
    ui.painter().rect_filled(
        egui::Rect::from_x_y_ranges(bar.x_range(), text.y_range()),
        bar_w / 2.0,
        card.color,
    );
    if !card.rows.is_empty() {
        ui.add_space(theme::space::GROUP);
    }
    for row in &card.rows {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let line = ui.text_style_height(&egui::TextStyle::Body).max(18.0);
            let (r, resp) =
                ui.allocate_exact_size(egui::vec2(ICON_COL, line), egui::Sense::hover());
            ui.painter().text(
                pos2(r.left(), r.center().y),
                Align2::LEFT_CENTER,
                row.icon,
                FontId::proportional(theme::size::UI),
                pal.muted,
            );
            resp.on_hover_text(row.tip);
            if let Some(dot) = row.dot {
                let (d, _) = ui.allocate_exact_size(egui::vec2(16.0, line), egui::Sense::hover());
                ui.painter()
                    .circle_filled(pos2(d.left() + 5.0, d.center().y), 5.0, dot);
            }
            let ink = if row.warn {
                theme::danger(pal.dark)
            } else if row.muted {
                pal.muted
            } else {
                pal.text
            };
            if row.markdown {
                let t = egui::ScrollArea::vertical()
                    .id_salt(row.tip)
                    .max_height(NOTES_H)
                    .show(ui, |ui| {
                        crate::markdown::show(
                            ui,
                            pal,
                            &row.text,
                            theme::size::BODY,
                            row.ticks.is_some(),
                        )
                    })
                    .inner;
                if let (Some(on), Some(act)) = (row.ticks, t) {
                    *tick = Some((on, act));
                }
            } else {
                ui.add(
                    egui::Label::new(RichText::new(&row.text).size(theme::size::BODY).color(ink))
                        .wrap(),
                );
            }
        });
        ui.add_space(theme::space::ITEM);
    }
    act
}
