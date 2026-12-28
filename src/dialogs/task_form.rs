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
                crate::Editor::Task,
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
        self.task_fields(ui, ed, None);
        let save = save | editor_notes(ui, &mut ed.task.notes, tr("Notes"), &mut to_notes);
        subtask_row(ui, &mut ed.task.notes, tr("Notes"), self.pal.muted);
        ed.focus = to_title || to_notes;
        save
    }

    /// A task's own fields, below its name: in the task editor and in the
    /// editor of each of its blocks, which adds the `block`'s calendar and
    /// time where an event has them.
    pub(super) fn task_fields(
        &mut self,
        ui: &mut egui::Ui,
        ed: &mut TaskEdit,
        mut block: Option<&mut Event>,
    ) {
        let look = self.pick_look();
        let muted = self.pal.muted;
        editor_grid(ui, "taskgrid", |ui| {
            let label = |ui: &mut egui::Ui, t: &str| editor_label(ui, t, muted);
            label(ui, tr("List"));
            let mut items = self.list_items(false);
            if self
                .data
                .task(ed.task.id)
                .is_some_and(|t| self.data.is_mirrored(t))
            {
                // one that comes from GitHub stays in its list
                items.retain(|(id, ..)| *id == ed.task.list);
                super::pick_one(ui, "tlist", &items, &mut ed.task.list);
            } else if let Some(name) = list_pick(ui, "tlist", &items, &mut ed.task.list) {
                ed.task.list = self.new_list(&name);
                self.commit();
            }
            ui.end_row();
            if let Some(ev) = block.as_deref_mut() {
                self.event_calendar_row(ui, ev);
            }
            label(ui, tr("Colour"));
            let base = self.data.color_of_list(ed.task.list);
            swatches(ui, base, tr("List colour"), &mut ed.task.color);
            ui.end_row();
            if let Some(ev) = block {
                self.event_when_rows(ui, ev);
            }
            let day = ed.task.due.unwrap_or_else(|| App::now().date());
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
            label(ui, tr("Tags"));
            let mut tags: Vec<String> = ed
                .tags_text
                .split_whitespace()
                .map(|t| t.trim_start_matches('#').to_string())
                .collect();
            let was = tags.clone();
            tag_pick(ui, "ttags", &self.all_tags(&was), &mut tags);
            if tags != was {
                ed.tags_text = tags.join(" ");
            }
            ui.end_row();
            label(ui, tr("Due"));
            super::pickers::due_field(ui, "tdue", &mut ed.due_text, look);
            ui.end_row();
            label(ui, tr("Priority"));
            priority_pick(ui, "prio", &mut ed.task.priority);
            ui.end_row();
            label(ui, tr("Location"));
            place_field(
                ui,
                "task",
                &mut ed.task.place,
                self.data.prefs.open_places_in,
                self.data.prefs.map_provider,
            );
            ui.end_row();
            if let Some(spot) = ed.task.place.as_ref().and_then(|p| p.map_spot()) {
                ui.label("");
                place_map(ui, "task", spot);
                ui.end_row();
            }
            label(ui, tr("Duration"));
            length_pick(ui, "dur", tr("No estimate"), &mut ed.task.duration_min);
            ui.end_row();
            editor_label_info(
                ui,
                tr("Earliest start"),
                muted,
                tr("The planner leaves the task alone until this day."),
                crate::guide::page::TASKS,
                "Earliest start",
            );
            ui.horizontal(|ui| {
                date_field(
                    ui,
                    "tearliest",
                    &mut ed.earliest_text,
                    super::pickers::DATE_W,
                    look,
                )
            });
            ui.end_row();
            label(ui, tr("Flexible"));
            crate::controls::checkbox(ui, &mut ed.task.flexible, "");
            ui.end_row();
            label(ui, tr("Completed"));
            crate::controls::checkbox(ui, &mut ed.task.done, "");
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
                line += "  ·  ";
                line += &trf("still needed {}", &[&fmt_duration(n)]);
            }
            ui.label(RichText::new(line).size(theme::size::SMALL).color(muted));
        }
    }

    pub(crate) fn finish_task_edit(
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
                self.show_message_in(crate::Editor::Task.window_id());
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
