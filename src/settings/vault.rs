//! Settings › Calendars, Obsidian: choosing a folder of notes, and what in
//! it is a task.

use super::*;
use std::path::Path;

impl App {
    /// The form that connects a folder of notes.
    pub(super) fn vault_form_ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let muted = self.pal.muted;
        let help = |ui: &mut egui::Ui, text: &str| {
            ui.add(
                egui::Label::new(RichText::new(text).size(theme::size::LABEL).color(muted)).wrap(),
            );
            ui.add_space(theme::space::SNUG);
        };
        help(ui, tr("The tasks in your notes come in as a task list, and stay in step both ways: tasks you add, change, finish or delete here are written into the notes. Only a task’s own lines and properties are changed, and nothing leaves this computer."));
        help(ui, tr("Choose your vault, or one folder in it. Before Katlendar first changes a note each day, it keeps a copy of it for 30 days."));
        // the button first, so the path takes what is left
        let line = vec2(ui.available_width(), 36.0);
        ui.allocate_ui_with_layout(line, Layout::right_to_left(Align::Center), |ui| {
            let browse = controls::button(ui, Btn::Secondary, tr("Choose folder…"));
            if ui.add(browse).clicked() && self.shot.is_none() {
                if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                    self.vault_form.folder = dir.to_string_lossy().into_owned();
                    self.acct_error = None;
                }
            }
            ui.add(
                egui::TextEdit::singleline(&mut self.vault_form.folder)
                    .hint_text(tr("Folder of your notes"))
                    .font(FontId::proportional(theme::size::UI))
                    .margin(Margin::symmetric(10, 8))
                    .desired_width(f32::INFINITY),
            );
        });
        ui.add_space(theme::space::TIGHT);
        let folder = self.vault_form.folder.trim();
        if Path::new(folder).is_absolute()
            && crate::sync::vault::vault_of(Path::new(folder)).is_some()
        {
            ui.horizontal(|ui| {
                calendars::ok_status(
                    ui,
                    tr("Obsidian vault recognised"),
                    theme::size::LABEL,
                    muted,
                )
            });
        }
        ui.add_space(theme::space::SNUG);
        rows(ui, "new", &mut self.vault_form);
        ui.add_space(theme::space::SNUG);
        let connecting = (self.data.accounts.iter())
            .any(|a| a.vault.is_some() && a.home.is_none() && self.sync.syncing.contains(&a.id));
        ui.horizontal(|ui| {
            let b = controls::button(ui, Btn::Primary, tr("Connect"));
            if ui.add_enabled(!connecting, b).clicked() {
                self.connect_vault(ctx);
            }
            if connecting {
                ui.spinner();
                ui.label(
                    RichText::new(tr("Reading the notes…"))
                        .size(theme::size::UI)
                        .color(muted),
                );
            }
        });
        ui.add_space(theme::space::TIGHT);
        help(
            ui,
            tr("Katlendar is not created by, affiliated with, or supported by Obsidian."),
        );
    }
}

/// What in a folder is a task. Whether a field is being typed in, so what
/// it holds is not meant yet.
fn rows(ui: &mut egui::Ui, salt: &str, v: &mut VaultOptions) -> bool {
    let accent = controls::accent(ui.ctx());
    let before = ui.data(|d| d.get_temp::<&'static str>(ids::guide_page()));
    ui.data_mut(|d| d.insert_temp(ids::guide_page(), crate::guide::page::OBSIDIAN));
    let mut typing = false;
    let mut text = |ui: &mut egui::Ui, value: &mut String, hint: &str| {
        let w = ui
            .data(|d| d.get_temp::<f32>(ids::control_w()))
            .unwrap_or(CONTROL_W);
        let r = ui.add(
            egui::TextEdit::singleline(value)
                .hint_text(hint)
                .desired_width(w),
        );
        typing |= r.has_focus();
    };
    row(ui, tr("Notes as tasks"), tr("A note with the task tag, in its text or its properties, is a task. Its checkboxes are the subtasks."), |ui| {
        if switch(ui, &mut v.notes, accent).changed() && !v.notes && v.lines == VaultLines::Off {
            v.lines = VaultLines::Tagged;
        }
    });
    row(ui, tr("Checkboxes as tasks"), tr("A “- [ ]” line in any note is a task. The checkboxes indented under it are its subtasks."), |ui| {
        combo(
            ui,
            &format!("vault-lines-{salt}"),
            &mut v.lines,
            &[
                (VaultLines::Tagged, tr("With the task tag").into()),
                (VaultLines::All, tr("All").into()),
                (VaultLines::Off, tr("None").into()),
            ],
        );
        // one of the two has to be a task
        v.notes |= v.lines == VaultLines::Off;
    });
    row(ui, tr("Task tag"), tr("The tag that makes a note or a checkbox a task. Tags inside it count too, such as #task/home."), |ui| {
        text(ui, &mut v.tag, "task")
    });
    if v.lines != VaultLines::Off {
        row(ui, tr("Note for new tasks"), tr("Tasks you add in Katlendar are written at the end of this note. It is made when there is none."), |ui| {
            text(ui, &mut v.new_note, "Tasks")
        });
    }
    if let Some(page) = before {
        ui.data_mut(|d| d.insert_temp(ids::guide_page(), page));
    }
    typing
}

/// The same choices for a folder that is connected, folded away under its
/// row. Gives back the new ones once they are made: a name being typed
/// waits until the field is left.
pub(super) fn reading(ui: &mut egui::Ui, id: u64, now: &VaultOptions) -> Option<VaultOptions> {
    let draft_id = ids::vault_draft(id);
    let mut draft = ui
        .data(|d| d.get_temp::<VaultOptions>(draft_id))
        .unwrap_or_else(|| now.clone());
    let muted = ui.visuals().weak_text_color();
    let name = RichText::new(tr("What is a task"))
        .size(theme::size::BODY)
        .color(muted);
    let open = egui::CollapsingHeader::new(name)
        .id_salt(("vault-reading-open", id))
        .show(ui, |ui| {
            ui.add(
                egui::Label::new(
                    RichText::new(&now.folder)
                        .size(theme::size::LABEL)
                        .color(muted),
                )
                .wrap(),
            );
            ui.add_space(theme::space::TIGHT);
            rows(ui, &id.to_string(), &mut draft)
        });
    if open.body_returned == Some(true) {
        ui.data_mut(|d| d.insert_temp(draft_id, draft));
        return None;
    }
    ui.data_mut(|d| d.remove::<VaultOptions>(draft_id));
    draft.tidy();
    (draft != *now).then_some(draft)
}
