//! Settings › Planner, with the buffers around events.

use super::*;

impl App {
    pub(super) fn page_planner(&mut self, ui: &mut egui::Ui) {
        let accent = self.pal.accent;
        page_top(ui, tr("Planner"), tr("\u{201c}Plan my tasks\u{201d} fits open tasks into your frames: blocks of time set aside for certain kinds of work. Frames come first (see Frames); otherwise it uses free time on working days, 08:00 to 18:00."));
        let p = &mut self.data.prefs;
        row(
            ui,
            tr("Split long tasks"),
            tr("Tasks of two hours or more may be cut into several sessions."),
            |ui| {
                switch(ui, &mut p.split_long_tasks, accent);
            },
        );
        row(ui, tr("Schedule tasks with no due date"), "", |ui| {
            switch(ui, &mut p.plan_without_due, accent);
        });
        self.buffer_settings(ui);
    }

    /// Buffer time: minutes kept free before and after the events of chosen
    /// calendars, and whether tasks may go there.
    fn buffer_settings(&mut self, ui: &mut egui::Ui) {
        let (muted, accent) = (self.pal.muted, self.pal.accent);
        heading(ui, tr("Buffer time"));
        if !finding(ui) {
            ui.add(
                egui::Label::new(
                    RichText::new(tr("Keep time free before and after the events of a calendar, for travel, traffic or a breather. Buffers are shown beside their events and are not sent to any server.")).size(theme::size::UI).color(muted),
                )
                .wrap(),
            );
            ui.add_space(theme::space::INSET);
        }
        let p = &mut self.data.prefs;
        row(
            ui,
            tr("Tasks in buffers"),
            tr("Whether \"Plan my tasks\" may put tasks into buffer time."),
            |ui| {
                combo(
                    ui,
                    "bk",
                    &mut p.buffers_keep_out,
                    &[
                        (true, tr("Keep tasks out").into()),
                        (false, tr("Allow tasks").into()),
                    ],
                );
            },
        );
        // each calendar: a switch, then the two lengths under their names
        const SWITCH_W: f32 = 38.0;
        let lens: Vec<(i64, String)> = BUFFER_CHOICES
            .iter()
            .map(|m| (*m, crate::dialogs::buffer_len(*m)))
            .collect();
        let len_w = |cw: f32| ((cw - SWITCH_W - 16.0) / 2.0).floor();
        let need = SWITCH_W + 16.0 + 2.0 * pick_need(ui, &lens);
        let w = len_w(cal_col(ui.available_width(), need).0);
        column_heads(
            ui,
            need,
            &[
                (SWITCH_W + 8.0, w, tr("Before")),
                (SWITCH_W + 16.0 + w, w, tr("After")),
            ],
            muted,
        );
        let cals: Vec<(u64, String)> = self
            .data
            .calendars
            .iter()
            .map(|c| (c.id, c.name.clone()))
            .collect();
        for (cid, name) in cals {
            let b = self.data.prefs.buffer_mut(cid);
            cal_row(ui, &name, need, |ui| {
                let cw = ui
                    .data(|d| d.get_temp::<f32>(ids::control_w()))
                    .unwrap_or(CONTROL_W);
                let w = len_w(cw);
                ui.spacing_mut().item_spacing.x = theme::space::ITEM;
                switch(ui, &mut b.enabled, accent);
                if b.enabled {
                    pick(ui, ("bb", cid), w, &mut b.before_min, &lens)
                        .on_hover_text(tr("Free time before each event"));
                    pick(ui, ("ba", cid), w, &mut b.after_min, &lens)
                        .on_hover_text(tr("Free time after each event"));
                }
            });
        }
        // settings never switched on need not be kept
        self.data.prefs.buffers.retain(|b| {
            b.enabled
                || b != &CalBuffer {
                    calendar: b.calendar,
                    enabled: false,
                    before_min: 15,
                    after_min: 15,
                }
        });
    }
}
