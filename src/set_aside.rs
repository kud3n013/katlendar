//! The notice that a file could not be read at the start, and where the
//! copy of it is.

use crate::app::App;
use crate::controls::{bar_frame, bar_row, compact, Btn};
use crate::model::{Kept, SetAside, Why};
use crate::{icons, ids, theme, tr, trf};
use egui::{Align2, RichText};

/// How wide the text gets before it goes on in the next line.
const TEXT_W: f32 = 380.0;

/// What is said about one file: what happened, and what became of it.
fn words(a: &SetAside) -> (&'static str, String) {
    let title = match (a.what, a.why) {
        (Kept::Data, Why::Shut) => tr("Your calendar and tasks could not be opened"),
        (Kept::Data, _) => tr("Your calendar and tasks could not be read"),
        (Kept::Settings, Why::Shut) => tr("Your settings could not be opened"),
        (Kept::Settings, _) => tr("Some settings could not be read"),
        (Kept::Passwords, Why::Shut) => tr("Your saved passwords could not be opened"),
        (Kept::Passwords, _) => tr("Your saved passwords could not be read"),
    };
    let file = a.copy.as_ref().unwrap_or(&a.file).display();
    let more = match (&a.copy, a.what, a.why) {
        (Some(_), Kept::Settings, Why::Unknown) => trf(
            "They may be from a newer version, and are back to how they started. The old file is kept as {}",
            &[&file],
        ),
        (Some(_), Kept::Settings, _) => trf(
            "They are back to how they started. The old file is kept as {}",
            &[&file],
        ),
        (Some(_), Kept::Data, Why::Unknown) => trf(
            "They may be from a newer version of Katlendar. You start with an empty calendar, and your file is kept as {}",
            &[&file],
        ),
        (Some(_), Kept::Data, _) => trf(
            "You start with an empty calendar, and your file is kept as {}",
            &[&file],
        ),
        (Some(_), Kept::Passwords, _) => trf(
            "Connect again what was in the file: accounts, private links, the Google Maps key. The old file may still hold passwords, and is kept as {}",
            &[&file],
        ),
        (None, Kept::Data, Why::Shut) => trf(
            "Another program may be using the file. Nothing you change now is saved. Close Katlendar and open it again once the file can be opened: {}",
            &[&file],
        ),
        (None, Kept::Settings, Why::Shut) => trf(
            "Another program may be using the file. No setting you change now is saved. Close Katlendar and open it again once the file can be opened: {}",
            &[&file],
        ),
        (None, Kept::Data, _) => trf(
            "Your file could not be copied to keep it, so nothing you change now is saved. It is still there: {}",
            &[&file],
        ),
        (None, Kept::Settings, _) => trf(
            "The file could not be copied to keep it, so no setting you change now is saved. It is still there: {}",
            &[&file],
        ),
        (None, Kept::Passwords, Why::Shut) => trf(
            "Another program may be using the file. No password is saved in it until it can be opened. Then close Katlendar and open it again: {}",
            &[&file],
        ),
        (None, Kept::Passwords, _) => trf(
            "The file could not be copied to keep it, so no password is saved in it. It is still there: {}",
            &[&file],
        ),
    };
    (title, more)
}

impl App {
    /// Stays until it is closed: it is the only word on where the file is.
    /// While no change is saved it can't be closed; a password that can't be
    /// saved says so by itself.
    pub fn set_aside_notice(&mut self, ctx: &egui::Context) {
        if self.set_aside.is_empty() {
            return;
        }
        let muted = self.pal.muted;
        let mut close = None;
        egui::Area::new(ids::set_aside())
            .anchor(Align2::RIGHT_BOTTOM, [-16.0, -16.0])
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.y = theme::space::SNUG;
                for (i, a) in self.set_aside.iter().enumerate() {
                    if notice(ui, a, muted) {
                        close = Some(i);
                    }
                }
            });
        if let Some(i) = close {
            self.set_aside.remove(i);
        }
    }
}

/// The notice on one file. Whether it was closed.
fn notice(ui: &mut egui::Ui, a: &SetAside, muted: egui::Color32) -> bool {
    let (title, more) = words(a);
    let mut close = false;
    let warning = theme::warning(ui.visuals().dark_mode);
    let mut frame = bar_frame(ui.style());
    frame.stroke = egui::Stroke::new(theme::stroke::FOCUS, warning);
    frame.show(ui, |ui| {
        // the text first, so the buttons are centred on all of it
        let text_w = TEXT_W
            .min(ui.ctx().content_rect().width() - 220.0)
            .max(120.0);
        let small = egui::FontId::proportional(theme::size::SMALL);
        let title = ui.fonts_mut(|f| {
            f.layout(
                title.to_string(),
                theme::bold(theme::size::BODY),
                ui.visuals().text_color(),
                text_w,
            )
        });
        let more = ui.fonts_mut(|f| f.layout(more, small, muted, text_w));
        let h = title.size().y + more.size().y + 4.0;
        bar_row(ui, h, |ui| {
            ui.label(
                RichText::new(icons::ALERT)
                    .size(theme::size::UI)
                    .color(warning),
            );
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                // as wide in each notice, so two of them line up
                ui.set_width(text_w);
                ui.label(title);
                ui.label(more);
            });
            ui.add_space(theme::space::SNUG);
            if ui
                .add(compact(ui, Btn::Secondary, tr("Open folder")))
                .clicked()
            {
                if let Some(dir) = a.file.parent() {
                    crate::platform::open_url(&dir.display().to_string());
                }
            }
            if a.copy.is_some() || a.what == Kept::Passwords {
                close = ui
                    .add(compact(ui, Btn::Ghost, icons::X))
                    .on_hover_text(tr("Close"))
                    .clicked();
            }
        });
    });
    close
}
