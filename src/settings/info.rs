//! Settings › Info.

use super::*;

impl App {
    pub(super) fn page_info(&mut self, ui: &mut egui::Ui) {
        if finding(ui) {
            let words = [
                "about",
                "katlendar",
                "version",
                env!("CARGO_PKG_VERSION"),
                "update",
                "updates",
                "upgrade",
                "release",
                "beta",
                "data",
                "file",
                "folder",
                "path",
                "location",
                "config",
                "json",
                "privacy",
            ];
            page_result(
                ui,
                Page::Info,
                tr("Version, updates and data files"),
                tr("Where your calendars, tasks and settings are kept"),
                &words,
            );
            return;
        }
        let muted = self.pal.muted;
        let accent = self.pal.accent;
        page_top(
            ui,
            tr("Katlendar"),
            &trf("Version {}", &[&env!("CARGO_PKG_VERSION")]),
        );
        row(ui, tr("Check for updates"), tr("Ask GitHub on start and twice a day whether a newer version is out. Only the list of releases is fetched; nothing about you or your calendars is sent."), |ui| {
            switch(ui, &mut self.data.prefs.check_updates, accent);
        });
        self.update_status(ui);
        ui.add_space(theme::space::ITEM);
        ui.label(
            RichText::new(tr(
                "Your calendars and tasks are kept on this computer, in:",
            ))
            .size(theme::size::UI)
            .color(muted),
        );
        ui.label(
            RichText::new(data_path().display().to_string())
                .size(theme::size::UI)
                .monospace(),
        );
        ui.add_space(theme::space::ITEM);
        ui.label(
            RichText::new(tr("Your settings and shortcuts are kept in:"))
                .size(theme::size::UI)
                .color(muted),
        );
        ui.label(
            RichText::new(config_path().display().to_string())
                .size(theme::size::UI)
                .monospace(),
        );
        ui.add_space(theme::space::ITEM);
        ui.label(
            RichText::new(tr("Account passwords and Proton Calendar links are kept in your desktop’s keyring, not in these files. Links of other subscribed calendars are stored in data.json as plain text. Without a running keyring a Proton link stays in data.json too; it contains the keys that give access to that calendar, so keep that file private."))
                .size(theme::size::UI)
                .color(muted),
        );
    }
}
