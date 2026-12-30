//! Settings › Colours: which colour a block takes when several apply.

use super::*;

impl App {
    /// Where a block's colour comes from: the scheme, then the sources in
    /// the order they win, each one on or off, and a preview.
    pub(super) fn page_colors(&mut self, ui: &mut egui::Ui) {
        let scheme_tip = tr("Primary paints a block in the first colour of the list below that it has. Dynamic blends them all: the list’s colour along the top, the tag’s from the bottom left, the calendar’s from the bottom right.");
        let schemes = vec![
            (BlockScheme::Primary, tr("Primary").to_string()),
            (BlockScheme::Dynamic, tr("Dynamic (gradient)").to_string()),
        ];
        if finding(ui) {
            let p = &mut self.data.prefs;
            if shown(
                ui,
                &[
                    tr("Block colours"),
                    scheme_tip,
                    "gradient",
                    "primary",
                    "dynamic",
                    "colour",
                    "color",
                ],
            ) {
                row(ui, tr("Block colours"), scheme_tip, |ui| {
                    combo(ui, "scheme", &mut p.block_scheme, &schemes)
                });
            }
            page_result(
                ui,
                Page::Colors,
                tr("Colour priority"),
                tr("Whose colour a block takes first: its tag’s, its list’s or its calendar’s"),
                &[
                    "colour", "color", "priority", "order", "tag", "list", "calendar",
                ],
            );
            return;
        }
        let muted = self.pal.muted;
        page_top(ui, tr("Colours"), tr("Choose where a block on the calendar takes its colour from: its task’s tag, its task’s list or its calendar. A colour picked for a block or a task always wins."));
        let p = &mut self.data.prefs;
        row(ui, tr("Block colours"), scheme_tip, |ui| {
            combo(ui, "scheme", &mut p.block_scheme, &schemes)
        });
        heading(ui, tr("Colour priority"));
        ui.add(egui::Label::new(RichText::new(tr("Drag or use the arrows to change the order. The top colour comes first. Untick one to leave it out.")).size(theme::size::LABEL).color(muted)).wrap());
        ui.add_space(theme::space::ITEM);
        let mut order = p.color_order();
        let before = order.clone();
        self.priority_rows(ui, &mut order);
        let p = &mut self.data.prefs;
        if order != before {
            p.color_order = order;
        }
        // what that looks like, with colours of the palette
        heading(ui, tr("Preview"));
        let sample = BlockColors {
            list: Some(EVENT_COLORS[8].0),
            tag: Some(EVENT_COLORS[2].0),
            cal: Some(EVENT_COLORS[6].0),
        };
        let blocks = [
            (tr("Task with a tag"), sample, true),
            (
                tr("Task without tags"),
                BlockColors {
                    tag: None,
                    ..sample
                },
                true,
            ),
            (
                tr("Event"),
                BlockColors {
                    list: None,
                    tag: None,
                    ..sample
                },
                false,
            ),
        ];
        let w = ((ui.available_width() - 24.0) / 3.0).clamp(90.0, 200.0);
        let (strip, _) = ui.allocate_exact_size(vec2(ui.available_width(), 64.0), Sense::hover());
        let main = self.data.main_color();
        for (k, (title, c, task)) in blocks.into_iter().enumerate() {
            let r = egui::Rect::from_min_size(
                strip.left_top() + vec2(k as f32 * (w + 12.0), 0.0),
                vec2(w, 64.0),
            );
            crate::views::sample_block(
                ui.painter(),
                &self.pal,
                r,
                title,
                "10:00 – 11:00",
                self.data.prefs.paint_of(&c, main),
                task,
            );
        }
        ui.add_space(theme::space::TIGHT);
        ui.label(
            RichText::new(tr("Blue is the list, orange the tag, green the calendar."))
                .size(theme::size::LABEL)
                .color(muted),
        );
    }

    /// The colour sources, one row each, picked up by the grip and carried
    /// to a new place; the others slide aside to make room, and the one let
    /// go settles into its slot.
    fn priority_rows(&mut self, ui: &mut egui::Ui, order: &mut Vec<SourcePref>) {
        const ROW: f32 = ROW_H;
        // as far apart as the rows of every page
        let pitch = ROW + ui.spacing().item_spacing.y;
        let (muted, border, text, side) = (
            self.pal.muted,
            self.pal.border,
            self.pal.text,
            self.pal.side,
        );
        let ctx = ui.ctx().clone();
        let n = order.len();
        let (area, _) =
            ui.allocate_exact_size(vec2(ui.available_width(), pitch * n as f32), Sense::hover());
        // the row held, and how far below its top it was taken
        let held_id = ids::color_held();
        let mut held: Option<(usize, f32)> = ctx.data(|d| d.get_temp(held_id));
        // test aid: the row the drag aid names is held, by its middle
        let aid = self.shot.as_ref().and(crate::testaid::get().drag.as_ref());
        if let Some((name, _)) = aid {
            held = order
                .iter()
                .position(|sp| sp.source.label().eq_ignore_ascii_case(name))
                .map(|i| (i, ROW / 2.0));
        }
        let pointer = ctx.pointer_interact_pos();
        let slot_of = |y: f32| (((y - area.top()) / pitch).round().max(0.0) as usize).min(n - 1);
        // where the held row is now, and the slot it would land in
        let carried = held.and_then(|(i, grab)| {
            pointer.map(|p| {
                (
                    i,
                    (p.y - grab).clamp(area.top(), area.top() + pitch * (n - 1) as f32),
                )
            })
        });
        let target = carried.map(|(i, y)| (i, slot_of(y)));
        // each row's slot as things would be if it were let go now
        let slot = |i: usize| -> usize {
            match target {
                Some((h, t)) if i == h => t,
                Some((h, t)) => {
                    let without = if i > h { i - 1 } else { i };
                    if without >= t {
                        without + 1
                    } else {
                        without
                    }
                }
                None => i,
            }
        };
        let mut start: Option<(usize, f32)> = None;
        let mut letgo = false;
        let mut step = None;
        let mut draw = |ui: &mut egui::Ui, i: usize, sp: &mut SourcePref| {
            let rest = area.top() + pitch * slot(i) as f32;
            let anim = ids::color_source(sp.source);
            let y = match carried {
                // the held row follows the pointer at once
                Some((h, y)) if h == i => ctx.animate_value_with_time(anim, y, 0.0),
                _ => ctx.animate_value_with_time(anim, rest, motion::NORMAL.secs()),
            };
            let r = egui::Rect::from_min_size(egui::pos2(area.left(), y), vec2(area.width(), ROW));
            let lifted = carried.is_some_and(|(h, _)| h == i);
            if lifted {
                let lift = r.expand2(vec2(4.0, 0.0));
                crate::fill_squircle(
                    ui.painter(),
                    lift.translate(vec2(0.0, 3.0)),
                    theme::radius::BLOCK,
                    Color32::from_black_alpha(if self.pal.dark { 90 } else { 30 }),
                );
                crate::fill_squircle(
                    ui.painter(),
                    lift,
                    theme::radius::BLOCK,
                    mix(side, text, 0.06),
                );
                crate::stroke_squircle(
                    ui.painter(),
                    lift.shrink(0.5),
                    theme::radius::BLOCK,
                    Stroke::new(theme::stroke::HAIR, border),
                );
            }
            let what = match sp.source {
                ColorSource::Lists => tr("the list a task is in; the Inbox is a list too"),
                ColorSource::Tags => tr("a task’s first tag"),
                ColorSource::Calendars => tr("the calendar a block is in"),
            };
            let mut row = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(r)
                    .layout(Layout::left_to_right(Align::Center))
                    .id_salt(anim),
            );
            // the grip and number are the handle
            let grip = row.horizontal(|ui| {
                ui.label(
                    RichText::new(icons::GRIP)
                        .size(theme::size::UI)
                        .color(if lifted { text } else { muted }),
                );
                ui.label(
                    RichText::new(format!("{}", slot(i) + 1))
                        .size(theme::size::UI)
                        .color(muted),
                );
            });
            let handle = row.interact(
                grip.response.rect.expand(4.0),
                anim.with("grip"),
                Sense::DRAG,
            );
            if handle.drag_started() {
                if let Some(p) = handle.interact_pointer_pos() {
                    start = Some((i, p.y - r.top()));
                }
            }
            if handle.drag_stopped() {
                letgo = true;
            }
            let handle = handle.on_hover_text(tr("Drag to reorder"));
            if handle.hovered() || lifted {
                ctx.set_cursor_icon(if lifted {
                    egui::CursorIcon::Grabbing
                } else {
                    egui::CursorIcon::Grab
                });
            }
            for (arrow, label, to) in [
                (
                    icons::CHEVRON_UP,
                    trf("Move {} up", &[&sp.source.label()]),
                    i.checked_sub(1),
                ),
                (
                    icons::CHEVRON_DOWN,
                    trf("Move {} down", &[&sp.source.label()]),
                    (i + 1 < n).then_some(i + 1),
                ),
            ] {
                let b = row.add_enabled(
                    to.is_some() && carried.is_none(),
                    egui::Button::new(arrow).min_size(vec2(24.0, 24.0)),
                );
                b.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::Button, b.enabled(), &label)
                });
                if b.on_hover_text(label).clicked() {
                    step = to.map(|j| (i, j));
                }
            }
            controls::checkbox(&mut row, &mut sp.on, "").on_hover_text(tr("Use this colour"));
            row.label(
                RichText::new(sp.source.label())
                    .size(theme::size::UI)
                    .color(if sp.on { text } else { muted }),
            );
            row.add_space(theme::space::ITEM);
            row.label(RichText::new(what).size(theme::size::LABEL).color(muted));
        };
        // the held row last, over the others
        let held_i = carried.map(|(h, _)| h);
        for (i, sp) in order.iter_mut().enumerate() {
            if Some(i) != held_i {
                draw(ui, i, sp);
            }
        }
        if let Some(h) = held_i {
            draw(ui, h, &mut order[h]);
        }
        if let Some((i, j)) = step {
            order.swap(i, j);
        }
        if let Some(s) = start {
            held = Some(s);
        }
        if held.is_some() && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape)) {
            // put back where it was
            (held, letgo) = (None, false);
        }
        if aid.is_none() && (letgo || (held.is_some() && !ctx.input(|i| i.pointer.any_down()))) {
            if let Some((h, t)) = target {
                let x = order.remove(h);
                order.insert(t, x);
            }
            held = None;
        }
        ctx.data_mut(|d| match held {
            Some(h) => {
                d.insert_temp(held_id, h);
            }
            None => d.remove::<(usize, f32)>(held_id),
        });
        if held.is_some() {
            ctx.request_repaint();
        }
    }
}
