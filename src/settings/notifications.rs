//! Settings › Notifications: reminders of events and tasks. The two are
//! set the same way, one after the other, and so are calendars and task
//! lists.

use super::*;
use crate::controls::{self, Btn};

/// "10m before", "At the start", or none.
fn lead_label(m: Option<i64>) -> String {
    match m {
        None => tr("None").into(),
        Some(0) => tr("At the start").into(),
        Some(m) if m % 1440 == 0 => trn(m / 1440, "1 day before", "{} days before", &[&(m / 1440)]),
        Some(m) => trf("{} before", &[&fmt_duration(m)]),
    }
}

impl App {
    pub(super) fn page_notifications(&mut self, ui: &mut egui::Ui) {
        let (accent, muted) = (self.pal.accent, self.pal.muted);
        page_top(
            ui,
            tr("Notifications"),
            tr("Reminders of events and tasks, shown by your system while Katlendar runs, also when it is closed to the tray"),
        );
        let snapshot = self.data.prefs.clone();
        let n = &mut self.data.prefs.notify;
        row(ui, tr("Show notifications"), "", |ui| {
            switch(ui, &mut n.on, accent);
        });
        // a search finds the rest all the same
        if !n.on && !finding(ui) {
            return;
        }
        row(
            ui,
            tr("Show names"),
            tr("Off, a notification says when something starts or is due, but not what: for a lock screen or a shared one."),
            |ui| {
                switch(ui, &mut n.titles, accent);
            },
        );
        row(
            ui,
            tr("Time for day reminders"),
            tr("When reminders of all-day events and of due and overdue tasks come."),
            |ui| {
                let opts: Vec<(i64, String)> = (0..48)
                    .map(|h| h * 30)
                    .map(|m| {
                        let t = chrono::NaiveTime::MIN + chrono::Duration::minutes(m);
                        (m, snapshot.fmt_time(t))
                    })
                    .collect();
                combo(ui, "nd", &mut n.day_at_min, &opts);
            },
        );
        row(
            ui,
            tr("Snooze length"),
            tr("How long the Snooze button on a notification puts it off."),
            |ui| {
                let opts: Vec<(i64, String)> = SNOOZE_CHOICES
                    .iter()
                    .map(|m| (*m, fmt_duration(*m)))
                    .collect();
                combo(ui, "nz", &mut n.snooze_min, &opts);
            },
        );
        let mut send = false;
        row(
            ui,
            tr("Test notification"),
            tr("Shows a made-up reminder, to see how they look on this system."),
            |ui| {
                send = ui
                    .add(controls::button(ui, Btn::Secondary, tr("Send")))
                    .clicked();
            },
        );
        if send {
            self.try_notification();
        }
        let trouble = self.remind.as_ref().and_then(|r| r.notifier.trouble());
        if let Some(why) = trouble.filter(|_| !finding(ui)) {
            let line = trf("The last notification could not be shown: {}", &[&why]);
            let line = RichText::new(line)
                .size(theme::size::LABEL)
                .color(self.pal.danger);
            ui.add(egui::Label::new(line).wrap());
        }

        let n = &mut self.data.prefs.notify;
        let leads: Vec<(Option<i64>, String)> = std::iter::once(None)
            .chain(LEAD_CHOICES.map(Some))
            .map(|m| (m, lead_label(m)))
            .collect();
        heading(ui, tr("Events"));
        row(ui, tr("Before an event starts"), "", |ui| {
            combo(ui, "ne", &mut n.event_before, &leads);
        });
        row(
            ui,
            tr("Reminders set on events"),
            tr("Where an event has reminders of its own, set in Google Calendar, Outlook, Proton or elsewhere, those are used instead. Katlendar reads them and never changes them."),
            |ui| {
                switch(ui, &mut n.event_alarms, accent);
            },
        );
        row(ui, tr("All-day events"), "", |ui| {
            combo(
                ui,
                "na",
                &mut n.all_day,
                &[
                    (AllDayOn::Never, tr("None").into()),
                    (AllDayOn::SameDay, tr("On the day").into()),
                    (AllDayOn::DayBefore, tr("The day before").into()),
                ],
            );
        });
        heading(ui, tr("Tasks"));
        row(ui, tr("Before a task’s planned time"), "", |ui| {
            combo(ui, "nt", &mut n.task_before, &leads);
        });
        row(ui, tr("Due tasks"), tr("On the day they are due."), |ui| {
            switch(ui, &mut n.due, accent);
        });
        row(
            ui,
            tr("Overdue tasks"),
            tr("Once, on the day after they were due."),
            |ui| {
                switch(ui, &mut n.overdue, accent);
            },
        );
        row(
            ui,
            tr("Focus timer notifications"),
            tr("When work and breaks begin, and when the time planned for a task is over."),
            |ui| {
                switch(ui, &mut self.data.prefs.focus_notify, accent);
            },
        );

        let calendars: Vec<(u64, String)> = self
            .data
            .calendars
            .iter()
            .map(|c| (c.id, c.name.clone()))
            .collect();
        let lists: Vec<(u64, String)> = std::iter::once(0)
            .chain(self.data.lists.iter().map(|l| l.id))
            .map(|id| (id, self.data.list_title(id)))
            .collect();
        let n = &mut self.data.prefs.notify;
        heading(ui, tr("Calendars"));
        each(ui, "nc", &calendars, &mut n.calendars, (accent, muted));
        heading(ui, tr("Task lists"));
        each(ui, "nl", &lists, &mut n.lists, (accent, muted));
    }
}

/// A row for each calendar or each task list: whether it reminds at all,
/// and how long before.
fn each(
    ui: &mut egui::Ui,
    salt: &str,
    names: &[(u64, String)],
    set: &mut Vec<NotifyFor>,
    (accent, muted): (Color32, Color32),
) {
    const SWITCH_W: f32 = 38.0;
    let leads: Vec<(Lead, String)> = [
        (Lead::Usual, tr("As set above").to_string()),
        (Lead::Never, lead_label(None)),
    ]
    .into_iter()
    .chain(LEAD_CHOICES.map(|m| (Lead::Min(m), lead_label(Some(m)))))
    .collect();
    let need = SWITCH_W + theme::space::ITEM + pick_need(ui, &leads);
    let lead_w = |cw: f32| (cw - SWITCH_W - theme::space::ITEM).floor();
    let w = lead_w(cal_col(ui.available_width(), need).0);
    let x = SWITCH_W + theme::space::ITEM;
    column_heads(ui, need, &[(x, w, tr("Reminder"))], muted);
    for (id, name) in names {
        let was = notify_for(set, *id);
        let mut now = was;
        cal_row(ui, name, need, |ui| {
            let cw = ui
                .data(|d| d.get_temp::<f32>(ids::control_w()))
                .unwrap_or(CONTROL_W);
            ui.spacing_mut().item_spacing.x = theme::space::ITEM;
            switch(ui, &mut now.on, accent);
            if now.on {
                pick(ui, (salt, *id), lead_w(cw), &mut now.before, &leads);
            }
        });
        if now != was {
            set_notify_for(set, now);
        }
    }
}
