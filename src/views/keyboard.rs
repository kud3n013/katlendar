//! The calendar by keyboard: one stop for Tab, with the arrow keys going
//! from block to block. The agenda is a list, whose rows are stops already.

use super::*;
use egui::{Event as Input, Key, Modifiers};

/// What the arrow keys can stop at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stop {
    Event(u64),
    /// a due task on the all-day rows
    Due(u64),
    /// the flag of a day in the month view, with its due tasks
    Dues(NaiveDate),
    /// "+N more" on a day
    More(NaiveDate),
}

/// A stop as the calendar drew it.
#[derive(Clone, Copy, Debug)]
pub struct Block {
    pub at: Stop,
    pub rect: Rect,
    /// the part of the window it can be seen in
    pub view: Rect,
}

impl App {
    /// Whether the keyboard is on the calendar itself.
    pub fn calendar_has_keys(ctx: &egui::Context) -> bool {
        ctx.memory(|m| m.has_focus(ids::calendar()))
    }

    /// The calendar in the view that is picked.
    pub fn ui_calendar(&mut self, ui: &mut egui::Ui) {
        self.blocks.clear();
        let area = ui.available_rect_before_wrap();
        self.calendar_at = Some(area);
        match self.view {
            View::Month => self.ui_month(ui),
            View::Agenda => return self.ui_agenda(ui),
            _ => self.ui_time_grid(ui),
        }
        self.calendar_stop(ui, area);
    }

    /// What was drawn, in the order the arrow keys go through it: by day,
    /// what lasts all day first. An event over several days is there once.
    fn blocks_in_order(&self) -> Vec<(NaiveDateTime, Block)> {
        let first = self.visible_days().first().copied().unwrap_or(self.anchor);
        let mut all: Vec<(NaiveDate, u8, NaiveDateTime, Block)> = vec![];
        for b in &self.blocks {
            if all.iter().any(|x| x.3.at == b.at) {
                continue;
            }
            let (day, row, time) = match b.at {
                Stop::Event(id) => match self.data.event(id) {
                    Some(e) if e.all_day => {
                        let day = e.start.date().max(first);
                        (day, 0, midnight(day))
                    }
                    Some(e) => (e.start.date().max(first), 3, e.start),
                    None => continue,
                },
                Stop::Due(id) => match self.data.task(id).and_then(|t| t.due) {
                    Some(day) => (day, 1, midnight(day)),
                    None => continue,
                },
                Stop::Dues(day) => (day, 1, midnight(day)),
                // under a day's events in the month, in the week above them
                Stop::More(day) if self.view == View::Month => {
                    (day, 4, midnight(day) + Duration::minutes(24 * 60 - 1))
                }
                Stop::More(day) => (day, 2, midnight(day)),
            };
            all.push((day, row, time, *b));
        }
        // the sort keeps the order they were drawn in, top to bottom
        all.sort_by_key(|x| (x.0, x.1, x.2));
        all.into_iter().map(|(.., time, b)| (time, b)).collect()
    }

    /// Where the arrow keys are: the picked event, or a stop that is none.
    fn keys_stop(&self) -> Option<Stop> {
        let other = self.keys_on.filter(|s| !matches!(s, Stop::Event(_)));
        self.selected.map(Stop::Event).or(other)
    }

    fn go_to_stop(&mut self, at: Option<Stop>) {
        self.selected = match at {
            Some(Stop::Event(id)) => Some(id),
            _ => None,
        };
        self.keys_on = at;
    }

    /// Opens a day by itself with all its all-day items, or folds them again.
    pub fn show_rest(&mut self, day: NaiveDate) {
        let open = self.view == View::Days(1) && self.all_day_open == Some(day);
        self.all_day_open = (!open).then_some(day);
        self.anchor = day;
        self.view = View::Days(1);
    }

    /// A key pressed while the calendar has the keyboard; true when it was
    /// for the calendar.
    pub fn calendar_key(&mut self, ctx: &egui::Context) -> bool {
        if !Self::calendar_has_keys(ctx) {
            return false;
        }
        let key = ctx.input(|i| {
            i.events.iter().find_map(|e| match e {
                Input::Key {
                    key,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                    ..
                } => Some(*key),
                _ => None,
            })
        });
        let all = self.blocks_in_order();
        let at = all.iter().position(|b| Some(b.1.at) == self.keys_stop());
        let to = match (key, at) {
            (Some(Key::ArrowDown), Some(i)) => all.get(i + 1).ok_or(1),
            (Some(Key::ArrowUp), Some(i)) => i.checked_sub(1).map(|i| &all[i]).ok_or(-1),
            (Some(Key::ArrowRight | Key::ArrowDown), None) => Err(1),
            (Some(Key::ArrowLeft | Key::ArrowUp), None) => Err(-1),
            (Some(Key::ArrowRight), Some(i)) => beside(&all, i, 1).ok_or(1),
            (Some(Key::ArrowLeft), Some(i)) => beside(&all, i, -1).ok_or(-1),
            (Some(Key::Enter | Key::Space), Some(i)) => {
                let b = all[i].1;
                let rect = b.rect.intersect(b.view);
                match b.at {
                    Stop::Event(id) => self.peek_event(id, rect),
                    Stop::Due(id) => self.peek_task(id, rect),
                    Stop::Dues(day) | Stop::More(day) => {
                        self.peek = None;
                        self.go_to_stop(None);
                        self.keys_at = Some(midnight(day));
                        if self.view == View::Month {
                            self.anchor = day;
                            self.view = View::Days(1);
                        } else {
                            self.show_rest(day);
                        }
                    }
                }
                return true;
            }
            (Some(Key::Escape), _) => {
                // the card goes first, and the block stays picked
                if self.peek.take().is_none() {
                    self.go_to_stop(None);
                    ctx.memory_mut(|m| m.surrender_focus(ids::calendar()));
                }
                return true;
            }
            _ => return false,
        };
        self.peek = None;
        match to {
            Ok((start, b)) => {
                self.go_to_stop(Some(b.at));
                self.keys_at = Some(*start);
                self.bring_block_in_view(b);
            }
            // past the first or last one the page turns
            Err(dir) => {
                self.go_to_stop(None);
                self.step(dir);
                let days = self.visible_days();
                let day = if dir > 0 { days.first() } else { days.last() };
                self.keys_at = day.map(|d| {
                    let end = Duration::minutes(if dir > 0 { 0 } else { 24 * 60 - 1 });
                    midnight(*d) + end
                });
            }
        }
        true
    }

    /// The stop itself, and the ring around the block it is on.
    fn calendar_stop(&mut self, ui: &mut egui::Ui, area: Rect) {
        let id = ids::calendar();
        let resp = ui.interact(area, id, Sense::focusable_noninteractive());
        if !resp.has_focus() {
            // what the arrow keys picked is not left behind for a stray Del
            let left = self.keys_on.take();
            let left = left.filter(|s| self.selected.map(Stop::Event) == Some(*s));
            if left.is_some() && self.peek.is_none() && self.editor.is_none() {
                self.selected = None;
            }
            resp.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Button, true, tr("Calendar"))
            });
            return;
        }
        let filter = egui::EventFilter {
            horizontal_arrows: true,
            vertical_arrows: true,
            escape: true,
            tab: false,
        };
        ui.memory_mut(|m| m.set_focus_lock_filter(id, filter));
        let all = self.blocks_in_order();
        let now_at = self.keys_stop();
        let on = all.iter().find(|b| Some(b.1.at) == now_at).copied();
        let from = self.keys_at.unwrap_or_else(Self::now);
        let found = on.or_else(|| {
            let near = |b: &&(NaiveDateTime, Block)| (b.0 - from).abs();
            all.iter().min_by_key(near).copied()
        });
        let Some((start, b)) = found else {
            // an empty page: the ring is around all of it
            self.go_to_stop(None);
            self.ring(ui, area.shrink(theme::space::TIGHT), area);
            resp.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Button, true, tr("Calendar, no events"))
            });
            return;
        };
        self.keys_at = Some(start);
        if self.keys_on != Some(b.at) {
            self.go_to_stop(Some(b.at));
            self.bring_block_in_view(&b);
        }
        self.ring(ui, b.rect.expand(theme::stroke::FOCUS), b.view);
        let name = self.stop_name(b.at);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
    }

    /// Scrolls to an event the keys went to, if it is not in view.
    fn bring_block_in_view(&mut self, b: &Block) {
        if let (Stop::Event(id), false) = (b.at, b.view.contains_rect(b.rect)) {
            self.bring_in_view(id);
        }
    }

    /// What a screen reader says at a stop.
    fn stop_name(&self, at: Stop) -> String {
        let date = |d: NaiveDate| fmt_date(d, Self::now().date());
        match at {
            Stop::Event(id) => self.shown_event(id).map_or(String::new(), |e| {
                let day = date(e.start.date());
                if e.all_day {
                    format!("{}, {day}", e.title)
                } else {
                    let time = self.data.prefs.fmt_time(e.start.time());
                    format!("{}, {day}, {time}", e.title)
                }
            }),
            Stop::Due(id) => self.data.task(id).map_or(String::new(), |t| {
                let day = t.due.map(date).unwrap_or_default();
                trf("{}, due {}", &[&t.title, &day])
            }),
            Stop::Dues(day) => trf("Tasks due on {}", &[&date(day)]),
            Stop::More(day) => trf("More on {}", &[&date(day)]),
        }
    }

    fn ring(&self, ui: &egui::Ui, around: Rect, view: Rect) {
        let p = ui.painter().with_clip_rect(view.expand(theme::space::HAIR));
        let stroke = Stroke::new(theme::stroke::FOCUS, self.pal.accent);
        stroke_squircle(&p, around, theme::radius::BLOCK, stroke);
    }
}

/// The block nearest in time of day on the next day with any, that way.
fn beside(
    all: &[(NaiveDateTime, Block)],
    from: usize,
    dir: i64,
) -> Option<&(NaiveDateTime, Block)> {
    let here = all[from].0;
    let ahead = |b: &&(NaiveDateTime, Block)| (b.0.date() - here.date()).num_days() * dir > 0;
    let day = all
        .iter()
        .filter(ahead)
        .map(|b| b.0.date())
        .min_by_key(|d| (*d - here.date()).num_days().abs())?;
    let off = |b: &&(NaiveDateTime, Block)| (b.0.time() - here.time()).abs();
    all.iter().filter(|b| b.0.date() == day).min_by_key(off)
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::Harness;

    /// The sample week, with the keyboard on the calendar.
    fn week(view: View) -> Harness<'static, App> {
        let mut app = App::new(Some("unused.png".into()));
        app.view = view;
        let mut h = Harness::builder()
            .with_size(vec2(1200.0, 800.0))
            .with_context_setup(|ctx| crate::fonts::apply(ctx, ""))
            .with_accessibility_check(false)
            .build_ui_state(
                |ui, app: &mut App| {
                    app.keys(ui.ctx());
                    egui::CentralPanel::default().show(ui, |ui| app.ui_calendar(ui));
                    app.ui_dialogs(ui.ctx());
                },
                app,
            );
        h.run_steps(3);
        h.ctx.memory_mut(|m| m.request_focus(ids::calendar()));
        h.run_steps(3);
        h
    }

    fn title(h: &Harness<'static, App>) -> String {
        let at = h.state().keys_stop().expect("something is picked");
        h.state().stop_name(at).split(", ").next().unwrap().into()
    }

    fn press(h: &mut Harness<'static, App>, key: Key) {
        h.key_press(key);
        h.run_steps(4);
    }

    /// Goes back to the first block of the page.
    fn to_first(h: &mut Harness<'static, App>) {
        let first = h.state().blocks_in_order()[0];
        h.state_mut().go_to_stop(None);
        h.state_mut().keys_at = Some(first.0);
        h.run_steps(2);
    }

    #[test]
    fn the_arrow_keys_reach_every_block_in_view() {
        for view in [View::Week, View::Month] {
            let mut h = week(view);
            to_first(&mut h);
            let all: Vec<Stop> = h.state().blocks_in_order().iter().map(|b| b.1.at).collect();
            assert!(all.len() > 8);
            for (n, at) in all.iter().enumerate() {
                assert_eq!(h.state().keys_stop(), Some(*at), "{view:?} {n}");
                h.run_steps(4);
                let b = h.state().blocks.iter().find(|b| b.at == *at).copied();
                let b = b.unwrap();
                assert!(b.view.intersects(b.rect), "{n}: {b:?}");
                if n + 1 < all.len() {
                    press(&mut h, Key::ArrowDown);
                }
            }
        }
    }

    #[test]
    fn dentist_is_opened_and_deleted_without_the_mouse() {
        let mut h = week(View::Week);
        to_first(&mut h);
        for _ in 0..40 {
            if title(&h) == "Dentist" {
                break;
            }
            press(&mut h, Key::ArrowDown);
        }
        let dentist = h.state().selected.unwrap();
        press(&mut h, Key::Enter);
        assert!(matches!(
            h.state().peek.as_ref().map(|p| p.of),
            Some(crate::PeekOf::Event(id)) if id == dentist
        ));
        // Escape closes the card, and the block stays picked
        press(&mut h, Key::Escape);
        assert!(h.state().peek.is_none());
        assert_eq!(h.state().selected, Some(dentist));
        press(&mut h, Key::Delete);
        assert!(h.state().data.event(dentist).is_none());
        // the keyboard goes on from there
        assert_ne!(title(&h), "Dentist");
        // and Escape leaves the calendar
        press(&mut h, Key::Escape);
        assert!(!App::calendar_has_keys(&h.ctx));
        assert_eq!(h.state().selected, None);
    }

    #[test]
    fn past_the_last_block_the_page_turns() {
        let mut h = week(View::Week);
        let page = h.state().visible_days()[0];
        let last = h.state().blocks_in_order().last().unwrap().1.at;
        h.state_mut().go_to_stop(Some(last));
        h.run_steps(2);
        press(&mut h, Key::ArrowRight);
        assert_eq!(h.state().visible_days()[0], page + Duration::days(7));
        press(&mut h, Key::ArrowLeft);
        if h.state().visible_days()[0] != page {
            press(&mut h, Key::ArrowLeft);
        }
        assert_eq!(h.state().visible_days()[0], page);
    }

    #[test]
    fn a_block_picked_by_the_keyboard_is_let_go_with_it() {
        let mut h = week(View::Week);
        // pick an event: soon after midnight the nearest stop is a due task
        let blocks = h.state().blocks_in_order();
        let event = blocks.iter().find(|b| matches!(b.1.at, Stop::Event(_)));
        let event = event.unwrap().1.at;
        h.state_mut().go_to_stop(Some(event));
        h.run_steps(2);
        assert!(h.state().selected.is_some());
        h.ctx.memory_mut(|m| m.surrender_focus(ids::calendar()));
        h.run_steps(2);
        assert_eq!(h.state().selected, None);
    }

    #[test]
    fn a_due_task_opens_its_card() {
        let mut h = week(View::Week);
        to_first(&mut h);
        for _ in 0..40 {
            if title(&h) == "Send the invoice" {
                break;
            }
            press(&mut h, Key::ArrowDown);
        }
        let Some(Stop::Due(task)) = h.state().keys_stop() else {
            panic!("{:?}", h.state().keys_stop());
        };
        assert_eq!(h.state().selected, None);
        press(&mut h, Key::Enter);
        assert!(matches!(
            h.state().peek.as_ref().map(|p| p.of),
            Some(crate::PeekOf::Task(id)) if id == task
        ));
        press(&mut h, Key::Escape);
        assert!(h.state().peek.is_none());
        assert_eq!(h.state().keys_stop(), Some(Stop::Due(task)));
        // Del is for events; the task is still there
        press(&mut h, Key::Delete);
        assert!(h.state().data.task(task).is_some());
    }

    #[test]
    fn enter_on_more_opens_the_day() {
        for view in [View::Week, View::Month] {
            let mut h = week(view);
            let day = App::now().date();
            for n in 0..9 {
                let id = h.state_mut().data.new_id();
                h.state_mut().data.events.push(Event {
                    id,
                    title: format!("Trip {n}"),
                    start: midnight(day),
                    end: midnight(day) + Duration::days(1),
                    all_day: true,
                    ..Default::default()
                });
            }
            h.run_steps(4);
            let more = h.state().blocks_in_order().into_iter();
            let more = more.map(|b| b.1.at).find(|at| *at == Stop::More(day));
            assert!(more.is_some(), "{view:?}");
            h.state_mut().go_to_stop(more);
            h.run_steps(2);
            press(&mut h, Key::Enter);
            assert_eq!(h.state().view, View::Days(1), "{view:?}");
            assert_eq!(h.state().anchor, day);
            assert!(App::calendar_has_keys(&h.ctx));
            assert!(h.state().keys_stop().is_some());
        }
    }
}
