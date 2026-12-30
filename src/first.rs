//! The first steps: what says that the sample is one, and where an empty
//! app starts.

use crate::controls::{self, Btn};
use crate::strings::tr;
use crate::{icons, settings, theme, App};
use eframe::egui::{self, Margin, RichText};

impl App {
    /// The line over the calendar while the sample of a first start is
    /// there: that these are examples, and the two ways on.
    pub fn ui_examples_row(&mut self, ui: &mut egui::Ui) {
        if !self.data.shows_examples() {
            return;
        }
        let ctx = ui.ctx().clone();
        egui::Panel::top("examples")
            .show_separator_line(false)
            .frame(egui::Frame::new().fill(self.pal.bg).inner_margin(Margin {
                left: 16,
                right: 16,
                top: 0,
                bottom: 6,
            }))
            .show(ui, |ui| {
                egui::Frame::new()
                    .stroke(egui::Stroke::new(theme::stroke::HAIR, self.pal.border))
                    .corner_radius(theme::radius::BLOCK)
                    .inner_margin(Margin::symmetric(
                        theme::space::INSET as i8,
                        theme::space::TIGHT as i8,
                    ))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        // the words stand in the middle of the buttons
                        ui.spacing_mut().interact_size.y = controls::COMPACT;
                        ui.horizontal_wrapped(|ui| self.examples_line(ui, &ctx));
                    });
            });
    }

    fn examples_line(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.label(RichText::new(tr("These are examples.")).size(theme::size::BODY));
        let empty = controls::compact(ui, Btn::Secondary, tr("Start empty"));
        if ui.add(empty).clicked() {
            self.snapshot();
            self.data.start_empty();
            self.selected = None;
            self.peek = None;
            self.commit();
            self.say(ctx, tr("Examples removed"), true);
        }
        let connect = controls::compact(ui, Btn::Secondary, tr("Connect a calendar"));
        if ui.add(connect).clicked() {
            self.open_settings(settings::Page::Calendars);
        }
        let keep = controls::compact(ui, Btn::Ghost, tr("Keep them"));
        if ui.add(keep).clicked() {
            self.data.examples = false;
            self.commit();
        }
    }

    /// Under the lists of an empty app: how it begins.
    pub fn first_steps(&mut self, ui: &mut egui::Ui) {
        ui.add_space(theme::space::ITEM);
        ui.label(
            RichText::new(tr("Click a time in the calendar to plan something, or:"))
                .size(theme::size::SMALL)
                .color(self.pal.muted),
        );
        ui.add_space(theme::space::TIGHT);
        ui.horizontal_wrapped(|ui| {
            let task = format!("{} {}", icons::PLUS, tr("New task"));
            if ui
                .add(controls::compact(ui, Btn::Secondary, task))
                .clicked()
            {
                self.open_new_task(self.data.default_list());
            }
            let connect = controls::compact(ui, Btn::Secondary, tr("Connect a calendar"));
            if ui.add(connect).clicked() {
                self.open_settings(settings::Page::Calendars);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::{kittest::Queryable, Harness};

    fn first_start(width: f32) -> Harness<'static, App> {
        let mut app = App::new(Some("unused.png".into()));
        app.data.examples = true;
        app.data.prefs.sidebar_open = width > 700.0;
        let mut h = Harness::builder()
            .with_size(egui::vec2(width, 800.0))
            .with_context_setup(|ctx| crate::fonts::apply(ctx, ""))
            .with_accessibility_check(false)
            .build_ui_state(
                |ui, app: &mut App| {
                    app.ui_sidebar(ui);
                    app.ui_examples_row(ui);
                },
                app,
            );
        h.run_steps(3);
        h
    }

    #[test]
    fn one_click_empties_the_app_and_undo_brings_it_back() {
        let mut h = first_start(1200.0);
        h.get_by_label("These are examples.");
        let before = h.state().data.events.len();
        h.get_by_label("Start empty").click();
        h.run_steps(3);
        assert!(h.state().data.is_bare());
        assert!(h.query_by_label("These are examples.").is_none());
        // the empty app has a way on too
        h.get_by_label("Connect a calendar").click();
        h.run_steps(3);
        assert!(h.state().show_prefs);
        assert!(h.state().settings_page == settings::Page::Calendars);
        let ctx = h.ctx.clone();
        h.state_mut().do_undo(&ctx);
        h.run_steps(3);
        assert_eq!(h.state().data.events.len(), before);
        h.get_by_label("These are examples.");
    }

    #[test]
    fn the_examples_can_stay() {
        let mut h = first_start(420.0);
        for words in ["Start empty", "Connect a calendar", "Keep them"] {
            let r = h.get_by_label(words).rect();
            assert!(r.right() <= 420.0, "{words}: {r:?}");
        }
        h.get_by_label("Keep them").click();
        h.run_steps(3);
        assert!(h.query_by_label("These are examples.").is_none());
        assert!(!h.state().data.is_bare());
    }
}
