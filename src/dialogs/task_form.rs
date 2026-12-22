//! The task editor. Its sibling is the event editor in `event_form.rs`.

use super::*;

impl App {
    pub(super) fn dlg_task(&mut self, ctx: &egui::Context) {
        let Some(mut ed) = self.task_editor.take() else {
            return;
        };
        self.sync_task_edit(&mut ed);
        let at = self.editor_spot(ctx, ids::task_editor().with(ed.task.id), None);
        let focus = ed.focus;
        let p = {
            let ed = std::cell::RefCell::new(&mut ed);
            self.edit_window(
                ctx,
                "task_editor",
                tr("Task"),
                at,
                focus,
                Offer {
                    delete: true,
                    skip: None,
                    scope: None,
                },
                |_| ed.borrow().changed(),
                |app, ui| app.task_form(ui, &mut ed.borrow_mut()),
            )
        };
        self.finish_task_edit(ctx, ed, p.save, p.cancel, p.delete);
    }

    /// As [`Self::sync_event_edit`], for a task: what changed elsewhere
    /// (ticked off, moved to a list, a due date from scheduling) comes in.
    pub(super) fn sync_task_edit(&self, ed: &mut TaskEdit) {
        let Some(now) = self.data.task(ed.task.id).cloned() else {
            return;
        };
        let (b, t) = (&ed.base, &mut ed.task);
        macro_rules! take {
            ($($f:ident),*) => { $( if now.$f != b.$f { t.$f = now.$f.clone(); } )* };
        }
        take!(
            title,
            notes,
            place,
            done,
            priority,
            duration_min,
            list,
            repeat,
            flexible,
            color
        );
        if now.due != b.due {
            ed.due_text = now.due.map(|d| d.to_string()).unwrap_or_default();
        }
        if now.tags != b.tags {
            ed.tags_text = now.tags.join(" ");
        }
        if now.earliest != b.earliest {
            ed.earliest_text = now.earliest.map(|d| d.to_string()).unwrap_or_default();
        }
        ed.base = now;
    }

    /// The task editor's fields; returns whether to save.
    pub(super) fn task_form(&mut self, ui: &mut egui::Ui, ed: &mut TaskEdit) -> bool {
        let (mut to_title, mut to_notes) = first_field(ed.focus, &ed.task.title);
        let save = editor_title(ui, &mut ed.task.title, tr("New task"), &mut to_title);
        self.task_fields(ui, ed);
        let save = save | editor_notes(ui, &mut ed.task.notes, tr("Notes"), &mut to_notes);
        subtask_row(ui, &mut ed.task.notes, tr("Notes"), self.pal.muted);
        ed.focus = to_title || to_notes;
        save
    }

    /// A task's own fields, below its name: in the task editor and in the
    /// editor of each of its blocks.
    pub(super) fn task_fields(&mut self, ui: &mut egui::Ui, ed: &mut TaskEdit) {
        let look = self.pick_look();
        let today = Local::now().date_naive();
        let muted = self.pal.muted;
        ui.checkbox(&mut ed.task.done, tr("Completed"));
        editor_grid(ui, "taskgrid", |ui| {
            editor_label(ui, tr("Due"), muted);
            // the quick days go under the date: in one row they'd be wider
            // than the window, and push the place's buttons past its edge
            ui.horizontal(|ui| {
                date_field(ui, "tdue", &mut ed.due_text, 96.0, look);
                if ui
                    .small_button(icons::X)
                    .on_hover_text(tr("No due date"))
                    .clicked()
                {
                    ed.due_text.clear();
                }
            });
            ui.end_row();
            ui.label("");
            ui.horizontal(|ui| {
                if ui.small_button(tr("Today")).clicked() {
                    ed.due_text = today.to_string();
                }
                if ui.small_button(tr("Tomorrow")).clicked() {
                    ed.due_text = (today + Duration::days(1)).to_string();
                }
            });
            ui.end_row();
            editor_label(ui, tr("Priority"), muted);
            egui::ComboBox::from_id_salt("prio")
                .selected_text(priority_name(ed.task.priority))
                .show_ui(ui, |ui| {
                    for v in [0u8, 1, 5, 9] {
                        crate::controls::pick_value(ui, &mut ed.task.priority, v, priority_name(v));
                    }
                });
            ui.end_row();
            editor_label(ui, tr("Duration"), muted);
            let dur = |d: Option<i64>| {
                d.map(|m| trf("{} min", &[&m]))
                    .unwrap_or_else(|| tr("No estimate").into())
            };
            egui::ComboBox::from_id_salt("dur")
                .selected_text(dur(ed.task.duration_min))
                .show_ui(ui, |ui| {
                    for v in [
                        None,
                        Some(15),
                        Some(30),
                        Some(45),
                        Some(60),
                        Some(90),
                        Some(120),
                        Some(180),
                        Some(240),
                    ] {
                        crate::controls::pick_value(ui, &mut ed.task.duration_min, v, dur(v));
                    }
                });
            ui.end_row();
            editor_label(ui, tr("Location"), muted);
            place_field(
                ui,
                "task",
                &mut ed.task.place,
                self.data.prefs.open_places_in,
                self.data.prefs.map_provider,
            );
            ui.end_row();
            if let Some(spot) = ed.task.place.as_ref().and_then(|p| p.geo) {
                ui.label("");
                place_map(ui, "task", spot, self.data.prefs.map_provider);
                ui.end_row();
            }
            let day = ed
                .task
                .due
                .unwrap_or_else(|| chrono::Local::now().date_naive());
            let label = |ui: &mut egui::Ui, t: &str| editor_label(ui, t, muted);
            let tip = tr("Ticking the task off leaves a fresh one, due the next time");
            repeat_ui::repeat_rows(
                ui,
                "rep",
                &mut ed.task.repeat,
                &mut ed.task.repeat_end,
                day,
                look,
                true,
                &label,
                Some(tip),
                Some(tip),
            );
            editor_label_info(
                ui,
                tr("Earliest start"),
                muted,
                tr("The planner leaves the task alone until this day."),
                crate::guide::page::TASKS,
                "Earliest start",
            );
            ui.horizontal(|ui| date_field(ui, "tearliest", &mut ed.earliest_text, 96.0, look));
            ui.end_row();
            editor_label(ui, tr("List"), muted);
            let items = self.list_items(false);
            pick_one(ui, "tlist", &items, &mut ed.task.list);
            ui.end_row();
            editor_label(ui, tr("Colour"), muted);
            let base = self.data.color_of_list(ed.task.list);
            swatches(ui, base, tr("List colour"), &mut ed.task.color);
            ui.end_row();
            editor_label(ui, tr("Tags"), muted);
            ui.add(
                egui::TextEdit::singleline(&mut ed.tags_text)
                    .hint_text("admin deep-work")
                    .desired_width(200.0),
            );
            ui.end_row();
            editor_label(ui, tr("Flexible"), muted);
            ui.checkbox(&mut ed.task.flexible, "");
            ui.end_row();
        });
        // time already planned for this task
        let planned: i64 = self
            .data
            .events
            .iter()
            .filter(|e| e.task_id == Some(ed.task.id))
            .map(|e| e.minutes())
            .sum();
        if planned > 0 {
            let need = ed.task.duration_min.map(|d| (d - planned).max(0));
            let mut line = trf("Scheduled {}", &[&fmt_duration(planned)]);
            if let Some(n) = need {
                line += &format!("  ·  still needed {}", fmt_duration(n));
            }
            ui.label(RichText::new(line).size(theme::size::SMALL).color(muted));
        }
    }

    fn finish_task_edit(
        &mut self,
        ctx: &egui::Context,
        mut ed: TaskEdit,
        save: bool,
        cancel: bool,
        delete: bool,
    ) {
        let key = ids::task_editor().with(ed.task.id);
        if save {
            if ed.read_text().is_err() {
                self.warn(ctx, tr("The due date should look like 2026-11-30"));
                self.task_editor = Some(ed);
                return;
            }
            let r = self.act(Command::SaveTask { task: ed.task });
            self.tell(ctx, &r);
        } else if delete {
            let r = self.act(Command::DeleteTask { id: ed.task.id });
            self.tell(ctx, &r);
        } else if !cancel {
            return self.task_editor = Some(ed);
        }
        ctx.data_mut(|d| d.remove_temp::<egui::Pos2>(key));
    }
}
