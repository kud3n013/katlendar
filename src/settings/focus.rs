//! Settings › Focus timer.

use super::*;

/// The lengths offered, in minutes. One set by hand in the file stays, and
/// is offered beside them.
const WORK_MIN: [i64; 9] = [15, 20, 25, 30, 40, 45, 50, 60, 90];
const BREAK_MIN: [i64; 6] = [3, 5, 10, 15, 20, 30];

/// `lens` with `now` in its place among them, each as a choice.
fn lengths(lens: &[i64], now: i64) -> Vec<(i64, String)> {
    let mut all = lens.to_vec();
    if !all.contains(&now) {
        all.push(now);
        all.sort_unstable();
    }
    all.into_iter().map(|m| (m, fmt_duration(m))).collect()
}

impl App {
    pub(super) fn page_focus(&mut self, ui: &mut egui::Ui) {
        let accent = self.pal.accent;
        page_top(
            ui,
            tr("Focus timer"),
            tr("Work and short breaks in turns, for as long as the time planned for a task lasts"),
        );
        let p = &mut self.data.prefs;
        row(
            ui,
            tr("Use the focus timer"),
            tr("Shows the task you are on and the time left at the top of the window. Off, no timer runs."),
            |ui| {
                switch(ui, &mut p.focus_timer, accent);
            },
        );
        if !p.focus_timer && !finding(ui) {
            return;
        }
        row(
            ui,
            tr("Start by itself"),
            tr("The timer starts when the time planned for a task begins. A task’s menu can leave out that task. Off, you start it from the menu of a task."),
            |ui| {
                switch(ui, &mut p.focus_auto, accent);
            },
        );
        row(
            ui,
            tr("Work for"),
            tr("How long you work before a break. A change counts from the next round on."),
            |ui| {
                let lens = lengths(&WORK_MIN, p.focus_work_min);
                combo(ui, "focus-work", &mut p.focus_work_min, &lens);
            },
        );
        row(ui, tr("Break for"), "", |ui| {
            let lens = lengths(&BREAK_MIN, p.focus_break_min);
            combo(ui, "focus-break", &mut p.focus_break_min, &lens);
        });
        row(
            ui,
            tr("Focus timer notifications"),
            tr("When work and breaks begin, and when the time planned for a task is over. They make no sound."),
            |ui| {
                switch(ui, &mut p.focus_notify, accent);
            },
        );
    }
}
