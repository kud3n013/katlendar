//! The calendar by keyboard: one stop for Tab, with the arrow keys going
//! from block to block. The agenda is a list, whose rows are stops already.

use super::*;
use egui::{Event as Input, Key, Modifiers};

/// An event as the calendar drew it.
#[derive(Clone, Copy, Debug)]
pub struct Block {
    pub id: u64,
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

    /// The events drawn, in the order the arrow keys go through them: by
    /// day, all-day ones first. One over several days is there once.
    fn blocks_in_order(&self) -> Vec<(NaiveDateTime, Block)> {
        let first = self.visible_days().first().copied().unwrap_or(self.anchor);
        let mut all: Vec<(NaiveDate, bool, NaiveDateTime, Block)> = vec![];
        for b in &self.blocks {
            if all.iter().any(|x| x.3.id == b.id) {
                continue;
            }
            if let Some(e) = self.data.event(b.id) {
                all.push((e.start.date().max(first), !e.all_day, e.start, *b));
            }
        }
        all.sort_by_key(|x| (x.0, x.1, x.2, x.3.id));
        all.into_iter()
            .map(|(day, timed, start, b)| (if timed { start } else { midnight(day) }, b))
            .collect()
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
        let at = all.iter().position(|b| Some(b.1.id) == self.selected);
        let to = match (key, at) {
            (Some(Key::ArrowDown), Some(i)) => all.get(i + 1).ok_or(1),
            (Some(Key::ArrowUp), Some(i)) => i.checked_sub(1).map(|i| &all[i]).ok_or(-1),
            (Some(Key::ArrowRight | Key::ArrowDown), None) => Err(1),
            (Some(Key::ArrowLeft | Key::ArrowUp), None) => Err(-1),
            (Some(Key::ArrowRight), Some(i)) => beside(&all, i, 1).ok_or(1),
            (Some(Key::ArrowLeft), Some(i)) => beside(&all, i, -1).ok_or(-1),
            (Some(Key::Enter | Key::Space), Some(i)) => {
                let b = all[i].1;
                self.peek_event(b.id, b.rect.intersect(b.view));
                return true;
            }
            (Some(Key::Escape), _) => {
                // the card goes first, and the block stays picked
                if self.peek.take().is_none() {
                    self.selected = None;
                    ctx.memory_mut(|m| m.surrender_focus(ids::calendar()));
                }
                return true;
            }
            _ => return false,
        };
        self.peek = None;
        match to {
            Ok((start, b)) => {
                self.selected = Some(b.id);
                self.keys_at = Some(*start);
            }
            // past the first or last one the page turns
            Err(dir) => {
                self.selected = None;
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
            let left = self.keys_on.take().filter(|b| Some(*b) == self.selected);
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
        let on = |id: Option<u64>| all.iter().find(|b| Some(b.1.id) == id).copied();
        let from = self.keys_at.unwrap_or_else(Self::now);
        let found = on(self.selected).or_else(|| {
            let near = |b: &&(NaiveDateTime, Block)| (b.0 - from).abs();
            all.iter().min_by_key(near).copied()
        });
        let Some((start, b)) = found else {
            // an empty page: the ring is around all of it
            self.keys_on = None;
            self.ring(ui, area.shrink(theme::space::TIGHT), area);
            resp.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Button, true, tr("Calendar, no events"))
            });
            return;
        };
        self.selected = Some(b.id);
        self.keys_at = Some(start);
        if self.keys_on.replace(b.id) != Some(b.id) && !b.view.contains_rect(b.rect) {
            self.bring_in_view(b.id);
        }
        self.ring(ui, b.rect.expand(theme::stroke::FOCUS), b.view);
        if let Some(e) = self.shown_event(b.id) {
            let day = fmt_date(e.start.date(), Self::now().date());
            let when = if e.all_day {
                day
            } else {
                format!("{day}, {}", self.data.prefs.fmt_time(e.start.time()))
            };
            let name = format!("{}, {when}", e.title);
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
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
        let id = h.state().selected.expect("a block is picked");
        h.state().shown_event(id).unwrap().title
    }

    fn press(h: &mut Harness<'static, App>, key: Key) {
        h.key_press(key);
        h.run_steps(4);
    }

    /// Goes back to the first block of the page.
    fn to_first(h: &mut Harness<'static, App>) {
        let first = h.state().blocks_in_order()[0];
        h.state_mut().selected = Some(first.1.id);
        h.run_steps(2);
    }

    #[test]
    fn the_arrow_keys_reach_every_block_in_view() {
        for view in [View::Week, View::Month] {
            let mut h = week(view);
            to_first(&mut h);
            let all: Vec<u64> = h.state().blocks_in_order().iter().map(|b| b.1.id).collect();
            assert!(all.len() > 8);
            for (n, id) in all.iter().enumerate() {
                assert_eq!(h.state().selected, Some(*id), "{view:?} {n}");
                h.run_steps(4);
                let b = h.state().blocks.iter().find(|b| b.id == *id).copied();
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
        let last = h.state().blocks_in_order().last().unwrap().1.id;
        h.state_mut().selected = Some(last);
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
        assert!(h.state().selected.is_some());
        h.ctx.memory_mut(|m| m.surrender_focus(ids::calendar()));
        h.run_steps(2);
        assert_eq!(h.state().selected, None);
    }
}
