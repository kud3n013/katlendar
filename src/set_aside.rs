//! The notice that a file could not be read at the start, and where the
//! copy of it is.

use crate::app::App;
use crate::controls::{bar_frame, bar_row, compact, Btn};
use crate::model::SetAside;
use crate::{icons, ids, theme, tr, trf};
use egui::{Align2, RichText};

/// How wide the text gets before it goes on in the next line.
const TEXT_W: f32 = 380.0;

/// What is said about one file: what happened, and what became of it.
fn words(a: &SetAside) -> (&'static str, String) {
    let title = if a.settings {
        tr("Some settings could not be read")
    } else {
        tr("Your calendar and tasks could not be read")
    };
    let more = match (&a.copy, a.settings) {
        (Some(copy), true) => trf(
            "They are back to how they started. The old file is kept as {}",
            &[&copy.display()],
        ),
        (Some(copy), false) => trf(
            "What you see is a sample. Your file is kept as {}",
            &[&copy.display()],
        ),
        (None, _) => trf(
            "It could not be copied either, so nothing you change now is saved. The file is {}",
            &[&a.file.display()],
        ),
    };
    (title, more)
}

impl App {
    /// Stays until it is closed: it is the only word on where the file is.
    pub fn set_aside_notice(&mut self, ctx: &egui::Context) {
        let Some(a) = self.set_aside.first().cloned() else {
            return;
        };
        let (title, more) = words(&a);
        let muted = self.pal.muted;
        let mut close = false;
        egui::Area::new(ids::set_aside())
            .anchor(Align2::RIGHT_BOTTOM, [-16.0, -16.0])
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                let mut frame = bar_frame(ui.style());
                frame.stroke = egui::Stroke::new(theme::stroke::FOCUS, theme::WARNING);
                frame.show(ui, |ui| {
                    // the text first, so the buttons are centred on all of it
                    let text_w = TEXT_W.min(ctx.content_rect().width() - 220.0).max(120.0);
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
                    let h = title.size().y + more.size().y + ui.spacing().item_spacing.y;
                    bar_row(ui, h, |ui| {
                        ui.label(
                            RichText::new(icons::ALERT)
                                .size(theme::size::UI)
                                .color(theme::WARNING),
                        );
                        ui.vertical(|ui| {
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
                        close = ui
                            .add(compact(ui, Btn::Ghost, icons::X))
                            .on_hover_text(tr("Close"))
                            .clicked();
                    });
                });
            });
        if close {
            self.set_aside.remove(0);
        }
    }
}
