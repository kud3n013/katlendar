//! The time grid: the day and week columns with their hours, blocks,
//! deadlines and drags.

use super::*;

/// An all-day chip's height, and the step from one row of them to the next
const CHIP_H: f32 = 22.0;
const CHIP_PITCH: f32 = CHIP_H + theme::space::HAIR;
/// All-day rows a week shows, events and deadlines together, before the
/// last one turns into "+N more"
const MAX_ROWS: usize = 3;
/// How much of the calendar's height the all-day rows of a single day may
/// take before they are cut the same way
const DAY_ROWS_SHARE: f32 = 0.3;
/// A day narrower than this has no letter beside its number in the header
const DAY_NAME_W: f32 = 50.0;
/// The today marker around a day's number in the header
const TODAY_DISC: f32 = 24.0;

/// One day's all-day rows: its events, then its deadlines, then "+N more".
#[derive(Clone, Copy, PartialEq, Debug)]
struct DayRows {
    /// the row its deadlines start in
    from: usize,
    /// how many of them are shown
    due: usize,
    /// how many events and deadlines "+N more" stands for
    more: usize,
}

/// Fits the all-day rows of the days shown into `cap` rows. `events` are
/// (first day, last day, row), `due` how many deadlines each day has. A day
/// with more than `cap` keeps its last row for "+N more". Gives which events
/// are left out, and each day's rows.
fn all_day_rows(
    events: &[(usize, usize, usize)],
    due: &[usize],
    cap: usize,
) -> (Vec<bool>, Vec<DayRows>) {
    let mut out = vec![false; events.len()];
    let mut over = vec![false; due.len()];
    let on = |e: &(usize, usize, usize), d: usize| e.0 <= d && d <= e.1;
    loop {
        // the first row free under what is shown of a day's events
        let from: Vec<usize> = (0..due.len())
            .map(|d| {
                let shown = events.iter().zip(&out).filter(|(e, o)| !**o && on(e, d));
                shown.map(|(e, _)| e.2 + 1).max().unwrap_or(0)
            })
            .collect();
        let before = (out.clone(), over.clone());
        for d in 0..due.len() {
            over[d] |= from[d] + due[d] > cap;
            // an event left out on one of its days is left out on them all
            over[d] |= events.iter().zip(&out).any(|(e, o)| *o && on(e, d));
        }
        for (e, o) in events.iter().zip(&mut out) {
            *o |= e.2 + 1 >= cap && (e.0..=e.1).any(|d| over[d]);
        }
        if before == (out.clone(), over.clone()) {
            let days = (0..due.len()).map(|d| {
                let hidden = events.iter().zip(&out).filter(|(e, o)| **o && on(e, d));
                let room = match over[d] {
                    true => (cap - 1).saturating_sub(from[d]),
                    false => due[d],
                };
                let shown = due[d].min(room);
                DayRows {
                    from: from[d],
                    due: shown,
                    more: hidden.count() + due[d] - shown,
                }
            });
            let days = days.collect();
            return (out, days);
        }
    }
}

/// Places the events of one day side by side ("overlap" layout). `boxes` are (top, bottom) in pixels, already in
/// event order; `inset` is the overlap inset as a share of the day's width.
/// Returns (left, width, layer) with left and width as shares of the width.
fn overlap_layout(boxes: &[(f32, f32)], inset: f32) -> Vec<(f32, f32, usize)> {
    let n = boxes.len();
    let mut out = vec![(0.0f32, 1.0f32, 1usize); n];
    // the part of an event that must stay readable
    let head = |i: usize| boxes[i].1.min(boxes[i].0 + OVERLAP_CONTENT_H);
    let hits = |a: (f32, f32), b: (f32, f32)| a.0 < b.1 && b.0 < a.1;
    let mut by_top: Vec<usize> = (0..n).collect();
    by_top.sort_by(|&x, &y| boxes[x].0.total_cmp(&boxes[y].0).then(x.cmp(&y)));
    let mut groups: Vec<Vec<usize>> = vec![];
    let mut cur: Vec<usize> = vec![];
    let mut reach = f32::NEG_INFINITY;
    for i in by_top {
        if !cur.is_empty() && boxes[i].0 >= reach {
            groups.push(std::mem::take(&mut cur));
            reach = f32::NEG_INFINITY;
        }
        cur.push(i);
        reach = reach.max(boxes[i].1);
    }
    if !cur.is_empty() {
        groups.push(cur);
    }
    for g in groups {
        let last_top = boxes[*g.last().unwrap()].0;
        let mut ranked = g.clone();
        ranked.sort();
        // every event's heading is still open when the last one starts:
        // a fan of equal steps, each two steps wide
        if g.iter().all(|&i| last_top < head(i)) {
            let m = ranked.len();
            let step = 1.0 / (m + usize::from(m > 1)) as f32;
            for (k, &i) in ranked.iter().enumerate() {
                out[i] = (
                    k as f32 * step,
                    if m > 1 { 2.0 * step } else { step },
                    k + 1,
                );
            }
            continue;
        }
        let mut cols: Vec<Vec<usize>> = vec![];
        for &i in &ranked {
            let c = cols
                .iter()
                .position(|col| col.iter().all(|&j| !hits(boxes[i], boxes[j])))
                .unwrap_or(cols.len());
            if c == cols.len() {
                cols.push(vec![]);
            }
            cols[c].push(i);
        }
        let s = cols.len();
        let step = 1.0 / (s + 1) as f32;
        let small = inset.clamp(0.0, step);
        if small == step || g.iter().all(|&i| head(i) >= boxes[i].1) {
            for (c, col) in cols.iter().enumerate() {
                for &i in col {
                    let top_part = (boxes[i].0, head(i));
                    let mut j = c + 1;
                    while j < s && cols[j].iter().all(|&k| !hits(top_part, boxes[k])) {
                        j += 1;
                    }
                    let left = c as f32 * step;
                    let right = if j < s { (j + 1) as f32 * step } else { 1.0 };
                    out[i] = (left, right - left, c + 1);
                }
            }
            continue;
        }
        // tall events: later columns step in by a full step where a heading
        // would be covered, and by the small inset otherwise
        let mut left = vec![0.0f32; n];
        let mut right = vec![1.0f32; n];
        let covers = |x: usize, y: usize| boxes[y].0 < head(x) && boxes[x].0 < boxes[y].1;
        for a in 0..s {
            for b in a + 1..s {
                for &x in &cols[a] {
                    for &y in &cols[b] {
                        if hits(boxes[x], boxes[y]) {
                            left[y] =
                                left[y].max(left[x] + if covers(x, y) { step } else { small });
                        }
                    }
                }
            }
        }
        for a in 0..s {
            for b in a + 1..s {
                for &x in &cols[a] {
                    for &y in &cols[b] {
                        if hits(boxes[x], boxes[y]) && covers(x, y) {
                            right[x] = right[x].min(left[y] + step);
                        }
                    }
                }
            }
        }
        for (c, col) in cols.iter().enumerate() {
            for &i in col {
                out[i] = (left[i], (right[i] - left[i]).max(step * 0.5), c + 1);
            }
        }
    }
    out
}

impl App {
    /// The name of the frame that keeps this task session out of where it
    /// now sits, if one does.
    fn session_kept_out(&self, id: u64) -> Option<String> {
        let e = self.data.event(id)?;
        let t = self.data.task(e.task_id?)?;
        self.data
            .frame_keeping_out(t, e.start, e.end)
            .map(|f| f.name.clone())
    }

    /// How long the block is that a task has where it is let go.
    fn minutes_there(&self, tid: u64) -> i64 {
        let block = self.block_to_move(tid).and_then(|id| self.data.event(id));
        block
            .map(Event::minutes)
            .or_else(|| self.data.task(tid)?.duration_min)
            .unwrap_or(self.data.prefs.default_task_min)
    }

    /// Moves a task's deadline to `d`, undoably; the same day changes nothing.
    pub(super) fn set_due(&mut self, ctx: &egui::Context, tid: u64, d: NaiveDate) {
        if self.data.task(tid).is_none_or(|t| t.due == Some(d)) {
            return;
        }
        self.snapshot();
        if let Some(t) = self.data.task_mut(tid) {
            t.choose_due(Some(d));
        }
        self.commit();
        self.say(
            ctx,
            trf("Due date set to {}", &[&fmt_date(d, Self::now().date())]),
            true,
        );
    }

    /// Lets a deadline go on the all-day rows: it moves to `day`, and that
    /// day keeps `order` (with it in its place) as its order by hand.
    fn drop_deadline(&mut self, ctx: &egui::Context, tid: u64, day: NaiveDate, order: &[u64]) {
        let Some(t) = self.data.task(tid) else { return };
        let moved = t.due != Some(day);
        if !moved && self.data.deadlines_on(day) == order {
            return;
        }
        self.snapshot();
        if let Some(t) = self.data.task_mut(tid) {
            t.choose_due(Some(day));
        }
        self.data.order_deadlines(day, order);
        self.commit();
        if moved {
            self.say(
                ctx,
                trf("Due date set to {}", &[&fmt_date(day, Self::now().date())]),
                true,
            );
        }
    }

    /// Paints each day's deadlines and gives back where each one is, to be
    /// clicked or dragged. They glide to a new place, wherever their due
    /// date was changed; ones coming into view fade in, ones leaving fade
    /// out, and the others close up. `gap` is the one being carried: only
    /// an outline where it would land. `rows` says where each day's start and
    /// how many are shown. `at` is the left of the day columns, the top of
    /// the all-day area and the column width.
    #[allow(clippy::too_many_arguments)]
    fn paint_deadlines(
        &mut self,
        ctx: &egui::Context,
        hp: &egui::Painter,
        hresp: &egui::Response,
        due_by_day: &[Vec<u64>],
        rows: &[DayRows],
        gap: Option<u64>,
        at: (f32, f32, f32),
        snap: bool,
        now: f64,
    ) -> Vec<(u64, Rect)> {
        let (x0, top, col_w) = at;
        let origin = vec2(x0, top);
        let mut out = vec![];
        let mut shown = std::collections::HashMap::new();
        // one coming back flies over everything, from where it was let go
        if let Some((tid, r)) = self.due_chips.from.take() {
            let key = ids::due_chip(tid);
            ctx.animate_value_with_time(key.with("x"), r.left() - x0, 0.0);
            ctx.animate_value_with_time(key.with("y"), r.top() - top, 0.0);
            self.due_chips.flight = Some((tid, now + motion::LONG.secs() as f64));
            self.due_chips
                .last
                .insert(tid, (r.translate(-origin), String::new(), false));
        }
        let flying = self.due_chips.flight.filter(|f| now < f.1).map(|f| f.0);
        let fly_layer =
            ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, ids::due_fly()));
        for (i, (list, rows)) in due_by_day.iter().zip(rows).enumerate() {
            let rows_top = top + 47.0 + rows.from as f32 * CHIP_PITCH;
            for (k, tid) in list.iter().take(rows.due).enumerate() {
                let Some(t) = self.data.task(*tid) else {
                    continue;
                };
                let y = rows_top + k as f32 * CHIP_PITCH;
                let goal = Rect::from_min_max(
                    pos2(x0 + i as f32 * col_w + 2.0, y),
                    pos2(x0 + (i + 1) as f32 * col_w - 4.0, y + CHIP_H),
                );
                let is_gap = gap == Some(*tid);
                let fresh = !self.due_chips.last.contains_key(tid);
                let secs = if snap || fresh {
                    0.0
                } else if flying == Some(*tid) {
                    motion::LONG.secs()
                } else {
                    motion::NORMAL.secs()
                };
                let key = ids::due_chip(*tid);
                let ax = ctx.animate_value_with_time(key.with("x"), goal.left() - x0, secs);
                let ay = ctx.animate_value_with_time(key.with("y"), goal.top() - top, secs);
                let r = Rect::from_min_size(pos2(x0 + ax, top + ay), goal.size());
                // new in view: it fades in where it belongs
                let born = *self
                    .due_chips
                    .born
                    .entry(*tid)
                    .or_insert(if fresh && !snap {
                        now
                    } else {
                        f64::NEG_INFINITY
                    });
                let alpha = motion::ease_in_out(
                    ((now - born) as f32 / motion::LONG.secs().max(0.001)).min(1.0),
                );
                if alpha < 1.0 {
                    ctx.request_repaint();
                }
                let mut p = if flying == Some(*tid) {
                    fly_layer.clone()
                } else {
                    hp.clone()
                };
                p.multiply_opacity(alpha);
                if is_gap {
                    let accent = self.pal.accent;
                    p.rect_filled(r, theme::radius::CHIP, mix(self.pal.bg, accent, 0.12));
                    p.rect_stroke(
                        r,
                        theme::radius::CHIP,
                        Stroke::new(1.5, accent),
                        StrokeKind::Inside,
                    );
                    let c = p.with_clip_rect(r.shrink(2.0).intersect(p.clip_rect()));
                    c.text(
                        r.left_center() + vec2(5.0, 0.0),
                        Align2::LEFT_CENTER,
                        icons::FLAG,
                        FontId::proportional(theme::size::SMALL),
                        self.pal.muted,
                    );
                    text_fit(
                        &c,
                        r.left_center() + vec2(22.0, 0.0),
                        Align2::LEFT_CENTER,
                        &t.title,
                        theme::bold(theme::size::SMALL),
                        self.pal.muted,
                        r.right() - 4.0,
                    );
                } else {
                    let over = hresp.hover_pos().is_some_and(|q| r.contains(q));
                    let glow =
                        ctx.animate_bool_with_time(ids::due_glow(*tid), over, motion::HOVER.secs());
                    let late = t.due.is_some_and(|d| d < Self::now().date());
                    self.paint_deadline(&p, r, &t.title, glow, late);
                    out.push((*tid, r));
                }
                shown.insert(*tid, (r.translate(-origin), t.title.clone(), is_gap));
            }
        }
        // gone from view: it fades out where it was while the others close up
        if !snap {
            for (tid, (r, title, was_gap)) in &self.due_chips.last {
                if !shown.contains_key(tid)
                    && !was_gap
                    && !title.is_empty()
                    && self.drag_due != Some(*tid)
                    && self.due_plan.as_ref().is_none_or(|p| p.task != *tid)
                {
                    self.due_chips.gone.push((*r, title.clone(), now));
                }
            }
        }
        self.due_chips.born.retain(|tid, _| shown.contains_key(tid));
        self.due_chips
            .gone
            .retain(|g| now - g.2 < motion::NORMAL.secs() as f64);
        for (r, title, since) in self.due_chips.gone.clone() {
            let mut p = hp.clone();
            p.multiply_opacity(
                1.0 - ((now - since) as f32 / motion::NORMAL.secs().max(0.001)).min(1.0),
            );
            self.paint_deadline(&p, r.translate(origin), &title, 0.0, false);
            ctx.request_repaint();
        }
        self.due_chips.last = shown;
        out
    }

    /// One deadline on the all-day rows: a flag, red once it is `late`, and
    /// the task's title.
    fn paint_deadline(&self, p: &egui::Painter, r: Rect, title: &str, glow: f32, late: bool) {
        p.rect_filled(
            r,
            theme::radius::CHIP,
            mix(self.pal.bg, self.pal.text, 0.03 + 0.07 * glow),
        );
        p.rect_stroke(
            r,
            theme::radius::CHIP,
            Stroke::new(
                theme::stroke::HAIR,
                mix(self.pal.border, self.pal.text, 0.25),
            ),
            StrokeKind::Inside,
        );
        let c = p.with_clip_rect(r.shrink(2.0).intersect(p.clip_rect()));
        c.text(
            r.left_center() + vec2(5.0, 0.0),
            Align2::LEFT_CENTER,
            icons::FLAG,
            FontId::proportional(theme::size::SMALL),
            if late { self.pal.danger } else { self.pal.text },
        );
        text_fit(
            &c,
            r.left_center() + vec2(22.0, 0.0),
            Align2::LEFT_CENTER,
            title,
            theme::bold(theme::size::SMALL),
            self.pal.text,
            r.right() - 4.0,
        );
    }

    pub fn ui_drag_ghost(&mut self, ctx: &egui::Context) {
        let Some(id) = self.drag_task else { return };
        let Some(pos) = ctx.input(|i| i.pointer.latest_pos()) else {
            return;
        };
        let Some(t) = self.data.task(id) else { return };
        // Some(true): the frame under it keeps this task out altogether
        let refused = ctx.data_mut(|d| d.remove_temp::<bool>(ids::drag_misfit()));
        let misfit = refused.is_some();
        // over a landing slot in the task panel, the card's edge takes the accent
        let slot = ctx
            .data_mut(|d| d.remove_temp::<bool>(ids::drag_over_slot()))
            .is_some();
        let found = ctx.animate_bool_with_time(ids::drag_over_slot(), slot, motion::HOVER.secs());
        let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, ids::ghost()));
        let h = if misfit { 50.0 } else { 34.0 };
        let r = Rect::from_min_size(pos + vec2(10.0, 8.0), vec2(230.0, h));
        let edge = mix(rgb(self.data.list_look(t.list).1), self.pal.accent, found);
        crate::controls::paint_card(&p, r, &self.pal, edge, found);
        let clip = p.with_clip_rect(r.shrink(4.0));
        let title_y = if misfit { r.top() + 17.0 } else { r.center().y };
        clip.text(
            pos2(r.left() + 10.0, title_y),
            Align2::LEFT_CENTER,
            &t.title,
            FontId::proportional(theme::size::LABEL),
            self.pal.text,
        );
        if misfit {
            clip.text(
                pos2(r.left() + 10.0, r.bottom() - 14.0),
                Align2::LEFT_CENTER,
                if refused == Some(true) {
                    tr("This frame keeps other tasks out")
                } else {
                    tr("Not in this frame’s filter")
                },
                FontId::proportional(theme::size::CAPTION),
                self.pal.muted,
            );
        }
        ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
    }

    // ------------------------------------------------------------ time grid

    pub fn ui_time_grid(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        let days = self.visible_days();
        let n = days.len().max(1);
        let now = App::now();
        let today = now.date();
        let full_w = ui.available_width();
        let col_w = (full_w - GUTTER_W) / n as f32;

        // all-day rows: one row per event across the days it covers
        let range = (days[0], *days.last().unwrap());
        let mut allday: Vec<Event> = self
            .data
            .events
            .iter()
            .filter(|e| e.all_day && self.data.event_visible(e))
            .cloned()
            .collect();
        let mut draft_id = None;
        if let Some(ed) = &self.editor {
            if ed.is_new && ed.ev.all_day {
                draft_id = Some(ed.ev.id);
                allday.push(ed.ev.clone());
            }
        }
        let end_of = |e: &Event| e.end.date().max(e.start.date() + Duration::days(1));
        allday.retain(|e| e.start.date() <= range.1 && end_of(e) > range.0);
        allday.sort_by(|a, b| a.start.cmp(&b.start).then(a.title.cmp(&b.title)));
        let mut row_end: Vec<NaiveDate> = vec![];
        let mut placed: Vec<(Event, usize)> = vec![];
        for e in allday {
            let end = end_of(&e);
            let row = row_end
                .iter()
                .position(|re| *re <= e.start.date())
                .unwrap_or(row_end.len());
            if row == row_end.len() {
                row_end.push(end);
            } else {
                row_end[row] = end;
            }
            placed.push((e, row));
        }
        // deadlines of open tasks sit under the all-day events, each day's by
        // priority unless put in order by hand. One lifted off is taken out
        // of its day, and the day under the pointer opens a gap where it
        // would land, so the others move aside.
        let ctx = ui.ctx().clone();
        let now_s = ctx.input(|i| i.time);
        let top = ui.cursor().top();
        let x0 = ui.cursor().left() + GUTTER_W;
        // a crowded week keeps three rows, the last one "+N more" chips. A
        // single day has room for more of them, and shows all when asked to
        let open = n == 1 && self.all_day_open == Some(days[0]);
        let share = (ui.available_height() * DAY_ROWS_SHARE / CHIP_PITCH) as usize;
        let cap = match n {
            1 if open => usize::MAX,
            1 => share.max(MAX_ROWS),
            _ => MAX_ROWS,
        };
        let spans: Vec<(usize, usize, usize)> = placed
            .iter()
            .map(|(e, row)| {
                let on = |d: &NaiveDate| *d >= e.start.date() && *d < end_of(e);
                let first = days.iter().position(on).unwrap_or(0);
                (first, days.iter().rposition(on).unwrap_or(0), *row)
            })
            .collect();
        let row_y = |row: usize| 47.0 + row as f32 * CHIP_PITCH;
        let on = self.data.prefs.due_on_calendar;
        let mut due_by_day: Vec<Vec<u64>> =
            days.iter().map(|d| self.calendar_deadlines(*d)).collect();
        let lifted = self
            .drag_task
            .filter(|t| self.drag_due == Some(*t))
            .or(self.due_plan.as_ref().map(|p| p.task));
        if let Some(tid) = lifted {
            due_by_day.iter_mut().for_each(|v| v.retain(|x| *x != tid));
        }
        let mut slot: Option<(usize, u64)> = None;
        if let Some(tid) = self.drag_task.filter(|_| on) {
            let head = self.due_chips.head.unwrap_or(Rect::NOTHING);
            let pos = ctx.input(|i| i.pointer.latest_pos());
            if let Some(q) = pos.filter(|q| {
                !self.over_flyer(*q) && head.contains(*q) && q.x >= x0 && q.y > top + 44.0
            }) {
                let di = (((q.x - x0) / col_w) as usize).min(n - 1);
                due_by_day.iter_mut().for_each(|v| v.retain(|x| *x != tid));
                let len = due_by_day[di].len();
                // with it, the day has one more; it lands among those shown
                let mut with: Vec<usize> = due_by_day.iter().map(Vec::len).collect();
                with[di] += 1;
                let r = all_day_rows(&spans, &with, cap).1[di];
                let last = if r.more > 0 {
                    r.due.saturating_sub(1)
                } else {
                    len
                };
                let k = (((q.y - top - row_y(r.from)) / CHIP_PITCH).floor().max(0.0) as usize)
                    .min(last);
                due_by_day[di].insert(k, tid);
                slot = Some((di, tid));
            }
        }
        let counts: Vec<usize> = due_by_day.iter().map(Vec::len).collect();
        let (left_out, day_rows) = all_day_rows(&spans, &counts, cap);
        // a day opened to show them all has a row to close it again
        let shut = open && day_rows[0].from + day_rows[0].due > share.max(MAX_ROWS);
        let of_day = |r: &DayRows| r.from + r.due + (r.more > 0 || shut) as usize;
        let of_events = spans.iter().zip(&left_out).filter(|(_, o)| !**o);
        let rows = day_rows
            .iter()
            .map(of_day)
            .chain(of_events.map(|(e, _)| e.2 + 1))
            .max()
            .unwrap_or(0)
            .max(1) as f32;
        // laid out anew (other days, other widths): everything is just there
        let geom = (days[0], n, col_w.round() as i32);
        let snap = self.due_chips.geom != Some(geom);
        self.due_chips.geom = Some(geom);
        let settle = if snap { 0.0 } else { motion::NORMAL.secs() };
        // the rows grow and shrink smoothly as deadlines come and go
        let head_h =
            ctx.animate_value_with_time(ids::due_head(), 44.0 + rows * CHIP_PITCH + 6.0, settle);
        // the pointer's only: it could do nothing with the keyboard
        let (hrect, hresp) =
            ui.allocate_exact_size(vec2(full_w, head_h), Sense::CLICK | Sense::DRAG);
        self.due_chips.head = Some(hrect);
        let hp = ui.painter_at(hrect);
        hp.text(
            pos2(x0 - 8.0, hrect.top() + 50.0),
            Align2::RIGHT_TOP,
            tr("all-day"),
            FontId::proportional(theme::size::CAPTION),
            self.pal.muted,
        );
        hp.text(
            pos2(x0 - 8.0, hrect.top() + 22.0),
            Align2::RIGHT_CENTER,
            // beside the first day, and its week's when more than one is shown
            trf("W{}", &[&self.data.prefs.week_number(days[0])]),
            FontId::proportional(theme::size::CAPTION),
            self.pal.muted,
        );
        for (i, d) in days.iter().enumerate() {
            let cx = x0 + i as f32 * col_w;
            // "Wed 11" centred over its day; today's number is in the today marker
            let name = if col_w < 70.0 {
                d.format("%a").to_string()[..1].to_string()
            } else {
                d.format("%a").to_string()
            };
            let num = d.day().to_string();
            let is_today = *d == today;
            let font = FontId::proportional(theme::size::UI);
            let gn = hp.layout_no_wrap(
                name,
                font.clone(),
                if is_today {
                    self.pal.text
                } else {
                    self.pal.muted
                },
            );
            let gd = hp.layout_no_wrap(num.clone(), font.clone(), self.pal.muted);
            let disc = if is_today { TODAY_DISC } else { gd.size().x };
            // columns too narrow for both have the number only
            let named = match col_w < DAY_NAME_W {
                true => 0.0,
                false => gn.size().x + theme::space::SNUG,
            };
            let total = named + disc;
            let left = cx + (col_w - total) / 2.0;
            let cy = hrect.top() + 22.0;
            if named > 0.0 {
                let at = pos2(left, cy - gn.size().y / 2.0);
                hp.galley(at, gn, self.pal.muted);
            }
            let dc = pos2(left + named + disc / 2.0, cy);
            if is_today {
                today_marker(&hp, dc, num, font, TODAY_DISC);
            } else {
                hp.galley(dc - gd.size() / 2.0, gd, self.pal.muted);
            }
            hp.line_segment(
                [pos2(cx, hrect.top() + 44.0), pos2(cx, hrect.bottom())],
                Stroke::new(theme::stroke::HAIR, self.pal.border_minor),
            );
        }
        hp.line_segment(
            [
                pos2(hrect.left(), hrect.top() + 44.0),
                pos2(hrect.right(), hrect.top() + 44.0),
            ],
            Stroke::new(theme::stroke::HAIR, self.pal.border_minor),
        );
        hp.line_segment(
            [hrect.left_bottom(), hrect.right_bottom()],
            Stroke::new(theme::stroke::HAIR, self.pal.border),
        );
        let mut chips: Vec<(u64, Rect)> = vec![];
        for ((e, _), ((a, b, row), out)) in placed.iter().zip(spans.iter().zip(&left_out)) {
            if *out {
                continue;
            }
            let y = hrect.top() + row_y(*row);
            let r = Rect::from_min_max(
                pos2(x0 + *a as f32 * col_w + 2.0, y),
                pos2(x0 + (*b + 1) as f32 * col_w - 4.0, y + CHIP_H),
            );
            let g = fade_to(ui.ctx(), ("chip", e.id), e.skipped);
            let color = mix(rgb(self.data.event_color(e)), self.pal.muted, g);
            let is_draft = draft_id == Some(e.id);
            hp.rect_filled(
                r,
                theme::radius::CHIP,
                chip_fill(
                    &self.pal,
                    color,
                    if is_draft { 0.25 } else { 0.55 - 0.3 * g },
                ),
            );
            if self.selected == Some(e.id) {
                hp.rect_stroke(
                    r,
                    theme::radius::CHIP,
                    Stroke::new(1.5, self.pal.text),
                    StrokeKind::Inside,
                );
            }
            let title = if e.title.is_empty() {
                tr("New event")
            } else {
                &e.title
            };
            text_fit(
                &hp.with_clip_rect(r.shrink(2.0)),
                r.left_center() + vec2(6.0, 0.0),
                Align2::LEFT_CENTER,
                title,
                FontId::proportional(theme::size::SMALL),
                mix(self.pal.text, self.pal.muted, g),
                r.right() - 4.0,
            );
            if !is_draft {
                chips.push((e.id, r));
                self.blocks.push(Block {
                    at: Stop::Event(e.id),
                    rect: r,
                    view: hp.clip_rect(),
                });
            }
        }
        // what the last row holds back, a chip per day; it opens that day
        let mut more: Vec<(NaiveDate, Rect)> = vec![];
        {
            for (i, (d, r)) in days.iter().zip(&day_rows).enumerate() {
                if r.more == 0 && !shut {
                    continue;
                }
                // one carried to a day that is full lands behind the chip
                let lands = slot.is_some_and(|(di, tid)| {
                    di == i && !due_by_day[i].iter().take(r.due).any(|t| *t == tid)
                });
                let words = match shut {
                    true => tr("Show less").to_string(),
                    false => trf("+{} more", &[&r.more]),
                };
                let y = hrect.top() + row_y(of_day(r) - 1);
                let r = Rect::from_min_max(
                    pos2(x0 + i as f32 * col_w + 2.0, y),
                    pos2(x0 + (i + 1) as f32 * col_w - 4.0, y + CHIP_H),
                );
                let over = hresp.hover_pos().is_some_and(|q| r.contains(q));
                hp.rect_filled(
                    r,
                    theme::radius::CHIP,
                    if over {
                        self.pal.fill_hover
                    } else {
                        self.pal.fill
                    },
                );
                if lands {
                    let line = Stroke::new(1.5, self.pal.accent);
                    hp.rect_stroke(r, theme::radius::CHIP, line, StrokeKind::Inside);
                }
                text_fit(
                    &hp.with_clip_rect(r.shrink(2.0)),
                    r.left_center() + vec2(6.0, 0.0),
                    Align2::LEFT_CENTER,
                    words,
                    FontId::proportional(theme::size::SMALL),
                    self.pal.muted,
                    r.right() - 4.0,
                );
                more.push((*d, r));
            }
        }
        let due_chips = self.paint_deadlines(
            &ctx,
            &hp,
            &hresp,
            &due_by_day,
            &day_rows,
            slot.map(|s| s.1),
            (x0, top, col_w),
            snap,
            now_s,
        );
        let dues = due_chips.iter().map(|(tid, r)| (Stop::Due(*tid), *r));
        let rest = more.iter().map(|(d, r)| (Stop::More(*d), *r));
        let view = hp.clip_rect();
        self.blocks
            .extend(dues.chain(rest).map(|(at, rect)| Block { at, rect, view }));
        // a deadline is dragged like a task from the list: onto the all-day
        // rows it moves to that day and place, into the hours it plans a
        // session once that is confirmed
        if hresp.drag_started() {
            let from = ctx.input(|i| i.pointer.press_origin());
            if let Some((tid, _)) = from.and_then(|q| due_chips.iter().find(|(_, r)| r.contains(q)))
            {
                self.drag_task = Some(*tid);
                self.drag_due = Some(*tid);
            }
        }
        if self.drag_task.is_none()
            && hresp
                .hover_pos()
                .is_some_and(|q| due_chips.iter().any(|(_, r)| r.contains(q)))
        {
            ctx.set_cursor_icon(egui::CursorIcon::Grab);
        }
        if let (Some((di, tid)), true) = (slot, ctx.input(|i| i.pointer.any_released())) {
            self.drop_deadline(&ctx, tid, days[di], &due_by_day[di]);
            self.drag_task = None;
            self.drag_due = None;
        } else if let (Some(tid), false) = (self.drag_task, on) {
            // with deadlines kept off the calendar, a day column still takes one
            if let Some(q) = ctx.input(|i| i.pointer.latest_pos()).filter(|q| {
                !self.over_flyer(*q) && hrect.contains(*q) && q.x >= x0 && q.y > hrect.top() + 44.0
            }) {
                let di = (((q.x - x0) / col_w) as usize).min(n - 1);
                let col = Rect::from_min_max(
                    pos2(x0 + di as f32 * col_w, hrect.top() + 44.0),
                    pos2(x0 + (di + 1) as f32 * col_w, hrect.bottom()),
                );
                hp.rect_stroke(
                    col.shrink(1.0),
                    4.0,
                    Stroke::new(theme::stroke::FOCUS, self.pal.accent),
                    StrokeKind::Inside,
                );
                if ctx.input(|i| i.pointer.any_released()) {
                    self.set_due(&ctx, tid, days[di]);
                    self.drag_task = None;
                }
            }
        }
        if hresp.clicked() {
            if let Some(pos) = hresp.interact_pointer_pos() {
                if let Some((tid, r)) = due_chips.iter().find(|(_, r)| r.contains(pos)) {
                    self.peek_task(*tid, *r);
                } else if let Some((id, r)) = chips.iter().find(|(_, r)| r.contains(pos)) {
                    self.peek_event(*id, *r);
                } else if let Some((d, _)) = more.iter().find(|(_, r)| r.contains(pos)) {
                    self.show_rest(*d);
                } else if self.peek.take().is_some() {
                    // a click beside an open card only closes it
                } else if pos.x >= x0 && pos.y > hrect.top() + 44.0 {
                    let di = (((pos.x - x0) / col_w) as usize).min(n - 1);
                    self.open_new_event(midnight(days[di]), 1440, true);
                }
            }
        }
        if hresp.double_clicked() {
            if let Some(pos) = hresp.interact_pointer_pos() {
                if let Some((tid, _)) = due_chips.iter().find(|(_, r)| r.contains(pos)) {
                    self.edit_task(*tid);
                } else if let Some((id, r)) = chips.iter().find(|(_, r)| r.contains(pos)) {
                    self.edit_event_at(*id, Some(*r));
                }
            }
        }
        // all-day blocks get the same right-click menu as timed ones
        if hresp.secondary_clicked() {
            let pos = hresp.interact_pointer_pos();
            self.ctx_target = pos
                .and_then(|q| chips.iter().find(|(_, r)| r.contains(q)))
                .map(|(id, _)| *id);
            if self.ctx_target.is_some() {
                self.selected = self.ctx_target;
            }
        }
        if let Some(id) = self.ctx_target {
            block_context_menu(&hresp, |ui| self.block_menu(ui, id));
        }

        let mut sa = egui::ScrollArea::vertical()
            .id_salt("grid")
            .auto_shrink([false, false])
            .scroll_source(egui::scroll_area::ScrollSource {
                drag: egui::scroll_area::DragScroll::Never,
                ..Default::default()
            });
        if let Some(o) = self.scroll_to.take() {
            sa = sa.vertical_scroll_offset(o);
        }
        // Ctrl+wheel (or a pinch) zooms the hours; Shift+wheel moves by days
        let ctx = ui.ctx().clone();
        if ui.rect_contains_pointer(ui.available_rect_before_wrap()) {
            let (zoom, side) = ctx.input(|i| (i.zoom_delta(), i.smooth_scroll_delta.x));
            if (zoom - 1.0).abs() > 0.001 {
                // the zoom heads for a goal and glides there; the hour under
                // the mouse stays under the mouse
                let now_h = self.data.prefs.hour_height();
                let (from, at) = self.zoom_goal.map_or((now_h, now_h), |g| (g.0, g.2));
                let my = ctx
                    .pointer_latest_pos()
                    .map_or(0.0, |p| (p.y - self.grid_scroll.1).max(0.0));
                self.zoom_goal =
                    Some(((from * zoom).clamp(HOUR_H_MIN, HOUR_H_MAX).round(), my, at));
            }
            self.side_scroll += side;
            if self.side_scroll.abs() > 60.0 {
                // a day at a time where the days follow the anchor; a week
                // view shows whole weeks, so it moves by a page
                let dir = -self.side_scroll.signum() as i64;
                match self.view {
                    View::Days(_) => self.anchor += Duration::days(dir),
                    _ => self.step(dir),
                }
                self.side_scroll = 0.0;
            }
        }
        if let Some((goal, my, at)) = self.zoom_goal {
            // it ends on a whole number of points, close enough that the last
            // step cannot be seen
            let was = self.data.prefs.hour_height();
            let dt = ctx.input(|i| i.stable_dt).min(0.05);
            let mut h = if motion::on() {
                at + (goal - at) * (1.0 - (-dt * motion::ZOOM_RATE).exp())
            } else {
                goal
            };
            if (goal - h).abs() < 0.02 {
                h = goal;
                self.zoom_goal = None;
            } else {
                self.zoom_goal = Some((goal, my, h));
                ctx.request_repaint();
            }
            self.data.prefs.hour_height_px = Some(h);
            let shown = self.data.prefs.hour_height();
            if shown != was {
                sa = sa.vertical_scroll_offset(
                    ((self.grid_scroll.0 + my) * shown / was - my).max(0.0),
                );
            }
        }
        let out = sa.show(ui, |ui| {
            self.grid_body(ui, &days, col_w, now);
            ui.add_space(GRID_BOTTOM_PAD);
        });
        self.grid_scroll = (out.state.clamped_offset().y, out.inner_rect.top());
    }

    /// A word beside the pointer that says what letting go does here.
    fn pointer_note(&self, ctx: &egui::Context, at: Pos2, words: &str) {
        let layer = egui::LayerId::new(egui::Order::Tooltip, ids::pointer_note());
        let p = ctx.layer_painter(layer);
        let font = FontId::proportional(theme::size::BODY);
        let text = p.layout_no_wrap(words.into(), font, self.pal.text);
        let pad = vec2(theme::space::ITEM, theme::space::TIGHT);
        let size = text.size() + 2.0 * pad;
        // right of the pointer, or left of it where there is no room
        let right = at.x + 16.0 + size.x <= ctx.content_rect().right();
        let x = if right {
            at.x + 16.0
        } else {
            at.x - 16.0 - size.x
        };
        let r = Rect::from_min_size(pos2(x, at.y - size.y / 2.0), size);
        fill_squircle(&p, r, theme::radius::CONTROL, self.pal.bg);
        let edge = Stroke::new(theme::stroke::HAIR, self.pal.border);
        stroke_squircle(&p, r, theme::radius::CONTROL, edge);
        p.galley(r.min + pad, text, self.pal.text);
    }

    fn grid_body(&mut self, ui: &mut egui::Ui, days: &[NaiveDate], col_w: f32, now: NaiveDateTime) {
        let ctx = ui.ctx().clone();
        let p = self.data.prefs.clone();
        let hh = p.hour_height();
        let n = days.len();
        let gs = p.grid_start_h * 60;
        let ge = (p.grid_end_h * 60).max(gs + 60);
        let total_h = (ge - gs) as f32 / 60.0 * hh;
        let (rect, resp) = ui.allocate_exact_size(
            vec2(ui.available_width(), total_h),
            Sense::CLICK | Sense::DRAG,
        );
        let painter = ui.painter_at(rect);
        let x0 = rect.left() + GUTTER_W;
        let top = rect.top();
        let y_of = |m: i64| top + (m - gs) as f32 / 60.0 * hh;
        let today = now.date();

        for (i, d) in days.iter().enumerate() {
            let c = Rect::from_min_max(
                pos2(x0 + i as f32 * col_w, top),
                pos2(x0 + (i + 1) as f32 * col_w, rect.bottom()),
            );
            if *d == today {
                painter.rect_filled(c, 0.0, self.pal.today);
            } else if d.weekday().num_days_from_monday() >= 5 {
                painter.rect_filled(c, 0.0, self.pal.weekend);
            }
        }
        let slot_px = hh * p.slot_min as f32 / 60.0;
        // an hour label fades out as it meets the top or bottom of the
        // scrolled view, so half a label is never shown under the header
        let view = painter.clip_rect();
        let label_h = theme::size::CAPTION;
        let mut m = gs;
        while m <= ge {
            let y = y_of(m);
            if m % 60 == 0 {
                painter.line_segment(
                    [pos2(x0, y), pos2(rect.right(), y)],
                    Stroke::new(theme::stroke::HAIR, self.pal.border),
                );
                let room = (y - view.top()).min(view.bottom() - y) - label_h / 2.0;
                if m > gs && m < ge && room > 0.0 {
                    let t = chrono::NaiveTime::from_hms_opt((m / 60) as u32 % 24, 0, 0).unwrap();
                    let c = self.pal.muted.gamma_multiply((room / label_h).min(1.0));
                    painter.text(
                        pos2(x0 - 8.0, y),
                        Align2::RIGHT_CENTER,
                        p.fmt_hour(t),
                        FontId::proportional(theme::size::CAPTION),
                        c,
                    );
                }
            } else if slot_px >= 12.0 {
                painter.line_segment(
                    [pos2(x0, y), pos2(rect.right(), y)],
                    Stroke::new(theme::stroke::HAIR, self.pal.border_minor),
                );
            }
            m += p.slot_min;
        }
        for i in 0..=n {
            let x = x0 + i as f32 * col_w;
            painter.line_segment(
                [pos2(x, top), pos2(x, rect.bottom())],
                Stroke::new(theme::stroke::HAIR, self.pal.border),
            );
        }

        // frames: tinted bands under the events; painting only, so clicks
        // and drags still reach the grid
        let mut frame_boxes: Vec<FrameBox> = vec![];
        for (di, day) in days.iter().enumerate() {
            // the frame in the editor is shown as it is being set up
            let edited = self.frame_editor.as_ref().map(|ed| &ed.frame);
            let mut shown: Vec<&Frame> = self
                .data
                .frames_on(*day)
                .iter()
                .filter_map(|o| self.data.frame(o.frame))
                .filter(|f| edited.is_none_or(|e| e.id != f.id))
                .collect();
            if let Some(f) = edited {
                if f.end_min > f.start_min && Data::frame_occurs_on(f, *day) {
                    shown.push(f);
                }
            }
            let shown: Vec<(&Frame, bool)> = shown
                .into_iter()
                .map(|f| (f, false))
                .chain(
                    self.data
                        .frames_skipped_on(*day)
                        .into_iter()
                        .filter(|f| edited.is_none_or(|e| e.id != f.id))
                        .map(|f| (f, true)),
                )
                .collect();
            for (f, skipped) in shown {
                let s = (f.start_min.max(gs)).min(ge);
                let e = (f.end_min.min(ge)).max(gs);
                if e <= s {
                    continue;
                }
                let col_l = x0 + di as f32 * col_w;
                let r = Rect::from_min_max(
                    pos2(col_l + 2.0, y_of(s)),
                    pos2(col_l + col_w - 2.0, y_of(e)),
                );
                // a skipped day stays in view, greyed out
                let g = fade_to(ui.ctx(), ("frame", f.id, *day), skipped);
                let color = mix(
                    rgb(self.data.frame_color(f)),
                    mix(self.pal.muted, self.pal.bg, 0.45),
                    g,
                );
                // see-through, so the grid lines stay visible: lightened on a
                // dark theme, a plain tint on a light one
                let wash = if self.pal.dark {
                    mix(color, Color32::WHITE, 0.25).gamma_multiply(0.14)
                } else {
                    color.gamma_multiply(0.09)
                };
                fill_squircle(&painter, r, theme::radius::BLOCK, wash);
                // a line of its colour along the top only: a line at the
                // bottom too would read as the now line or a block's edge
                if r.height() > 8.0 {
                    let y = r.top() + 1.0;
                    painter.rect_filled(
                        Rect::from_min_max(pos2(r.left() + 4.0, y), pos2(r.right() - 4.0, y + 2.0)),
                        1.0,
                        color,
                    );
                }
                let surface = if *day == today {
                    self.pal.today
                } else if day.weekday().num_days_from_monday() >= 5 {
                    self.pal.weekend
                } else {
                    self.pal.bg
                };
                let label = painter
                    .with_clip_rect(r.intersect(painter.clip_rect()))
                    .text(
                        r.left_top() + vec2(6.0, 5.0),
                        Align2::LEFT_TOP,
                        if skipped {
                            trf("{} (skipped)", &[&f.name])
                        } else {
                            f.name.clone()
                        },
                        FontId::proportional(theme::size::CAPTION),
                        theme::readable_on(self.pal.muted, self.pal.text, surface.blend(wash)),
                    );
                frame_boxes.push(FrameBox {
                    id: f.id,
                    day: *day,
                    rect: r,
                    label,
                    color,
                    skipped,
                });
            }
            // buffers: the same kind of band, in the colour of their event,
            // with its line on the side away from the event
            let midnight = day.and_hms_opt(0, 0, 0).unwrap();
            for o in self.data.buffers_on(*day) {
                let Some(ev) = self.data.event(o.event) else {
                    continue;
                };
                let s = ((o.start.max(midnight) - midnight).num_minutes().max(gs)).min(ge);
                let e = ((o.end.min(midnight + Duration::days(1)) - midnight)
                    .num_minutes()
                    .min(ge))
                .max(gs);
                if e <= s {
                    continue;
                }
                let col_l = x0 + di as f32 * col_w;
                let r = Rect::from_min_max(
                    pos2(col_l + 2.0, y_of(s)),
                    pos2(col_l + col_w - 2.0, y_of(e)),
                );
                let color = rgb(self.data.event_color(ev));
                let wash = if self.pal.dark {
                    mix(color, Color32::WHITE, 0.25).gamma_multiply(0.12)
                } else {
                    color.gamma_multiply(0.08)
                };
                fill_squircle(&painter, r, theme::radius::BLOCK, wash);
                if r.height() > 4.0 {
                    let y = if o.before {
                        r.top() + 1.0
                    } else {
                        r.bottom() - 3.0
                    };
                    painter.rect_filled(
                        Rect::from_min_max(pos2(r.left() + 4.0, y), pos2(r.right() - 4.0, y + 2.0)),
                        1.0,
                        color.gamma_multiply(0.7),
                    );
                }
                let at = if o.before {
                    r.left_top() + vec2(6.0, 5.0)
                } else {
                    r.left_top() + vec2(6.0, 2.0)
                };
                // a frame's name already there keeps its place
                let crowded = frame_boxes.iter().any(|b| {
                    b.day == *day
                        && b.label
                            .expand(2.0)
                            .intersects(Rect::from_min_size(at, vec2(r.width() - 12.0, 14.0)))
                });
                if r.height() >= 18.0 && !crowded {
                    let mins = (o.end - o.start).num_minutes();
                    painter
                        .with_clip_rect(r.intersect(painter.clip_rect()))
                        .text(
                            at,
                            Align2::LEFT_TOP,
                            trf("Buffer {}", &[&fmt_duration(mins)]),
                            FontId::proportional(theme::size::CAPTION),
                            self.pal.muted,
                        );
                }
            }
        }

        // has the grid itself changed size since the last frame?
        let grid_id = ids::grid_shape();
        // other days count too: the page slide carries the blocks then, so
        // they must not also glide on their own to where they now belong
        let shape = (hh, col_w, days[0], n);
        let regrid =
            ctx.data(|d| d.get_temp::<(f32, f32, NaiveDate, usize)>(grid_id)) != Some(shape);
        ctx.data_mut(|d| d.insert_temp(grid_id, shape));
        let mut items: Vec<Item> = vec![];
        for (di, day) in days.iter().enumerate() {
            let d0 = midnight(*day);
            let d1 = d0 + Duration::days(1);
            let mut evs: Vec<(Event, bool)> = self
                .data
                .timed_on(*day)
                .into_iter()
                .map(|e| (e.clone(), false))
                .collect();
            if let Some(ed) = &self.editor {
                if ed.is_new && !ed.ev.all_day && ed.ev.start < d1 && ed.ev.end > d0 {
                    evs.push((ed.ev.clone(), true));
                }
            }
            if let Some(cr) = &self.create {
                if !cr.ev.all_day && cr.ev.start < d1 && cr.ev.end > d0 {
                    evs.push((cr.ev.clone(), true));
                }
            }
            if let Some(Drag::Create { draft, .. }) = &self.drag {
                if draft.start < d1 && draft.end > d0 {
                    evs.push((draft.clone(), true));
                }
            }
            evs.sort_by(|a, b| {
                a.0.start
                    .cmp(&b.0.start)
                    .then(b.0.minutes().cmp(&a.0.minutes()))
                    .then(a.0.calendar.cmp(&b.0.calendar))
                    .then(b.0.title.cmp(&a.0.title))
            });
            // each event loses 1 px at top and bottom and is at least 12 px tall
            let boxes: Vec<(f32, f32)> = evs
                .iter()
                .map(|(e, _)| {
                    let s = (e.start.max(d0) - d0).num_minutes();
                    let en = (e.end.min(d1) - d0).num_minutes();
                    let (t, b) = (y_of(s), y_of(en));
                    let h = (b - t).max(0.0);
                    let gap = EVENT_EDGE_GAP.min(h / 4.0);
                    (t + gap, t + gap + (h - 2.0 * gap).max(EVENT_MIN_H))
                })
                .collect();
            let cw = col_w - 8.0;
            // skipped events take the whole width beneath the others, which
            // are laid out as if they were not there
            let live: Vec<usize> = (0..evs.len()).filter(|&k| !evs[k].0.skipped).collect();
            let live_boxes: Vec<(f32, f32)> = live.iter().map(|&k| boxes[k]).collect();
            let mut lay = vec![(0.0f32, 1.0f32, 0usize); evs.len()];
            for (k, l) in live
                .iter()
                .zip(overlap_layout(&live_boxes, OVERLAP_INSET / col_w))
            {
                lay[*k] = l;
            }
            let mut day_items: Vec<(usize, Item)> = vec![];
            for (k, (e, draft)) in evs.iter().enumerate() {
                let (top_y, bottom_y) = boxes[k];
                let (left, width, layer) = lay[k];
                let x = x0 + di as f32 * col_w + left * cw;
                let mut task = e
                    .task_id
                    .and_then(|t| self.data.task(t))
                    .map(|t| (t.id, t.done));
                // a block still being drawn or named looks like what it will be
                let editing = self.editor.as_ref().is_some_and(|ed| ed.ev.id == e.id);
                if *draft
                    && !editing
                    && self
                        .create
                        .as_ref()
                        .is_none_or(|c| c.kind == CreateKind::Task)
                {
                    task = Some((0, false));
                }
                // a new task's block takes the colour of the list it goes in
                let new_task = self
                    .editor
                    .as_ref()
                    .filter(|ed| *draft && ed.ev.id == e.id)
                    .and_then(|ed| ed.task.as_ref());
                let paint = match (new_task, *draft && task.is_some()) {
                    (Some(t), _) => self.data.block_paint(e.color, Some(&t.task), e.calendar),
                    (None, true) => BlockPaint::Solid(e.color.unwrap_or_else(|| {
                        self.data.color_of_list(
                            self.create
                                .as_ref()
                                .map_or_else(|| self.data.default_list(), |c| c.task.list),
                        )
                    })),
                    (None, false) => self.data.event_paint(e),
                };
                // the first source's colour, for the side bar and the edge
                let draft_color = match (paint, new_task) {
                    (BlockPaint::Solid(c), _) => c,
                    (_, Some(t)) => self.data.block_color(Some(&t.task), e.calendar),
                    _ => self.data.event_color(e),
                };
                let mut target = Rect::from_min_max(pos2(x, top_y), pos2(x + width * cw, bottom_y));
                if !*draft {
                    let dragging = matches!(&self.drag, Some(Drag::Move { id, .. }) | Some(Drag::Resize { id }) if *id == e.id);
                    // a zoom or a new column width moves every block at once, like the frames
                    let secs = if regrid {
                        0.0
                    } else if dragging {
                        motion::FOLLOW.secs()
                    } else {
                        motion::NORMAL.secs()
                    };
                    let key = ids::block((e.id, (*day - e.start.date()).num_days()));
                    let ax = ctx.animate_value_with_time(key.with("x"), target.left() - x0, secs);
                    let aw = ctx.animate_value_with_time(key.with("w"), target.width(), secs);
                    let at = ctx.animate_value_with_time(key.with("t"), target.top() - top, secs);
                    let ab =
                        ctx.animate_value_with_time(key.with("b"), target.bottom() - top, secs);
                    target =
                        Rect::from_min_max(pos2(x0 + ax, top + at), pos2(x0 + ax + aw, top + ab));
                }
                day_items.push((
                    layer,
                    Item {
                        id: e.id,
                        rect: target,
                        // a block without a name says what it is
                        title: if !e.title.is_empty() {
                            e.title.clone()
                        } else if task.is_some()
                            || self
                                .create
                                .as_ref()
                                .is_some_and(|c| c.ev.id == e.id && c.kind == CreateKind::Task)
                        {
                            tr("New task").into()
                        } else {
                            tr("New event").into()
                        },
                        sub: format!(
                            "{} – {}",
                            p.fmt_time(e.start.time()),
                            p.fmt_time(e.end.time())
                        ),
                        color: rgb(draft_color),
                        grad: paint.gradient().map(|g| g.map(rgb)),
                        task,
                        draft: *draft,
                        past: p.dim_past && e.end < now,
                        skipped: e.skipped,
                    },
                ));
            }
            day_items.sort_by_key(|x| x.0);
            items.extend(day_items.into_iter().map(|x| x.1));
        }
        let hover_id = resp
            .hover_pos()
            .and_then(|hp| {
                items
                    .iter()
                    .rev()
                    .find(|it| !it.draft && it.rect.contains(hp))
            })
            .map(|it| it.id);
        // the block that would go along with a task held over the hours is
        // faint where it still is
        let over_hours = |q: &Pos2| {
            rect.intersect(ui.clip_rect()).contains(*q) && q.x >= x0 && !self.over_flyer(*q)
        };
        let held = self.drag_task.filter(|_| {
            ctx.input(|i| i.pointer.latest_pos())
                .is_some_and(|q| over_hours(&q))
        });
        let leaving = held
            .or(self.due_plan.as_ref().map(|p| p.task))
            .and_then(|t| self.block_to_move(t));
        // the words on blocks, which the now line leaves readable
        let mut words: Vec<Rect> = vec![];
        for it in &items {
            let hovered = !it.draft
                && self.drag.is_none()
                && self.drag_task.is_none()
                && hover_id == Some(it.id);
            let glow =
                ctx.animate_bool_with_time(ids::block_glow(it.id), hovered, motion::HOVER.secs());
            let done = matches!(it.task, Some((_, true)));
            let fade = Fade {
                grey: fade_to(&ctx, ("block", it.id), done || it.skipped),
                see_through: fade_to(&ctx, ("skip", it.id), it.skipped || leaving == Some(it.id)),
            };
            // a block covers the words of those under it
            words.retain(|w| !w.intersects(it.rect));
            words.extend(draw_item(
                &painter,
                &self.pal,
                it,
                self.selected == Some(it.id) && !it.draft && leaving != Some(it.id),
                glow,
                fade,
            ));
            if !it.draft {
                self.blocks.push(Block {
                    at: Stop::Event(it.id),
                    rect: it.rect,
                    view: painter.clip_rect(),
                });
            }
        }

        if let Some(i) = days.iter().position(|d| *d == today) {
            let m = now.hour() as i64 * 60 + now.minute() as i64;
            if m >= gs && m <= ge {
                let y = y_of(m);
                let xa = x0 + i as f32 * col_w;
                for (a, b) in line_around(&words, y, xa, xa + col_w) {
                    let line = Stroke::new(1.5, self.pal.now);
                    painter.line_segment([pos2(a, y), pos2(b, y)], line);
                }
                painter.circle_filled(pos2(xa, y), 4.0, self.pal.now);
            }
        }

        let right = rect.right();
        let bottom = rect.bottom();
        let days_v = days.to_vec();
        let pos_to = move |pos: Pos2| -> NaiveDateTime {
            let x = pos.x.clamp(x0, right - 1.0);
            let di = (((x - x0) / col_w) as usize).min(n - 1);
            let y = pos.y.clamp(top, bottom);
            let m = gs + ((y - top) / hh * 60.0) as i64;
            midnight(days_v[di]) + Duration::minutes(m.clamp(gs, ge))
        };
        let hit = |pos: Pos2| {
            items
                .iter()
                .rev()
                .find(|it| !it.draft && it.rect.contains(pos))
        };
        let snap = p.snap_min;

        if let Some(hp) = resp.hover_pos() {
            if self.drag_task.is_none() {
                if let Some(it) = hit(hp) {
                    ctx.set_cursor_icon(if hp.y > it.rect.bottom() - 6.0 {
                        egui::CursorIcon::ResizeVertical
                    } else {
                        egui::CursorIcon::PointingHand
                    });
                }
            }
        }

        if resp.drag_started_by(PointerButton::Primary) {
            if let Some(o) = ui.input(|i| i.pointer.press_origin()) {
                // a skipped event is drawn over, not moved
                let on = hit(o).filter(|it| !self.data.event(it.id).is_some_and(|e| e.skipped));
                if on.is_some_and(|it| self.refuse_remote(&ctx, it.id)) {
                    // it stays, and the message says why
                } else if let Some(it) = on {
                    let id = it.id;
                    let resize = o.y > it.rect.bottom() - 6.0;
                    self.snapshot();
                    self.selected = Some(id);
                    if resize {
                        self.drag = Some(Drag::Resize { id });
                    } else if let Some(e) = self.data.event(id) {
                        let grab_min = (pos_to(o) - e.start).num_minutes();
                        self.drag = Some(Drag::Move { id, grab_min });
                    }
                } else if o.x >= x0 && self.leave_block_window() {
                    let anchor = snap_dt(pos_to(o), snap, -1);
                    self.close_inline_editor();
                    self.selected = None;
                    self.drag = Some(Drag::Create {
                        anchor,
                        draft: Event {
                            id: 0,
                            title: String::new(),
                            start: anchor,
                            end: anchor + Duration::minutes(snap),
                            all_day: false,
                            calendar: self.data.default_calendar(),
                            notes: String::new(),
                            task_id: None,
                            color: None,
                            ..Default::default()
                        },
                    });
                }
            }
        }
        // over the task panel, or a list folded out of it, a block is not on
        // the calendar: it shows where it was. Let go there, a task's block
        // is taken off the calendar and an event stays
        let off = ctx.input(|i| i.pointer.latest_pos()).is_some_and(|q| {
            self.over_flyer(q)
                || match p.sidebar_side {
                    PanelSide::Left => q.x < rect.left(),
                    PanelSide::Right => q.x > rect.right(),
                }
        });
        // outside the window it means neither
        let inside = |q: Pos2| ctx.content_rect().contains(q);
        let unplan = match self.drag {
            Some(Drag::Move { id, .. }) if off => self.data.event(id).and_then(|e| e.task_id),
            _ => None,
        }
        .filter(|_| ctx.input(|i| i.pointer.latest_pos()).is_some_and(inside));
        if resp.dragged_by(PointerButton::Primary) {
            if let Some(pos) = resp.interact_pointer_pos() {
                let t = pos_to(pos);
                match &mut self.drag {
                    Some(Drag::Move { id, .. }) if off => {
                        let id = *id;
                        self.block_home(id);
                        if unplan.is_some() {
                            ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
                            self.pointer_note(&ctx, pos, tr("Unschedule"));
                        } else {
                            ctx.set_cursor_icon(egui::CursorIcon::NoDrop);
                        }
                    }
                    Some(Drag::Move { id, grab_min }) => {
                        let ns = snap_dt(t - Duration::minutes(*grab_min), snap, 0);
                        // its buffers stop at another event's, never over them
                        let ns = self.data.buffer_clear_start(*id, ns);
                        if let Some(e) = self.data.event_mut(*id) {
                            let len = e.end - e.start;
                            e.start = ns;
                            e.end = ns + len;
                        }
                        ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
                    }
                    Some(Drag::Resize { id }) => {
                        let end = self.data.buffer_clear_end(*id, snap_dt(t, snap, 0));
                        if let Some(e) = self.data.event_mut(*id) {
                            e.end = end.max(e.start + Duration::minutes(snap));
                        }
                        ctx.set_cursor_icon(egui::CursorIcon::ResizeVertical);
                    }
                    Some(Drag::Create { anchor, draft }) => {
                        let t2 = snap_dt(t, snap, 1);
                        if t2 > *anchor {
                            draft.start = *anchor;
                            draft.end = t2;
                        } else {
                            draft.start = snap_dt(t, snap, -1);
                            draft.end = *anchor + Duration::minutes(snap);
                        }
                    }
                    None => {}
                }
            }
        }
        // held at an edge, a drag carries on past it: up and down the day
        // scrolls, and a block being moved turns the page after a moment
        let edge_id = ids::drag_edge();
        let mut at_edge: Option<(i64, f64)> = None;
        if resp.dragged_by(PointerButton::Primary) && self.drag.is_some() {
            if let Some(pos) = ctx.pointer_latest_pos() {
                let view = rect.intersect(ui.clip_rect());
                let dt = ctx.input(|i| i.stable_dt).min(0.05);
                let zone = 26.0;
                let push = if pos.y < view.top() + zone {
                    (view.top() + zone - pos.y).min(zone * 2.0)
                } else if pos.y > view.bottom() - zone {
                    -(pos.y - (view.bottom() - zone)).min(zone * 2.0)
                } else {
                    0.0
                };
                if push != 0.0 {
                    ui.scroll_with_delta(vec2(0.0, push * 14.0 * dt));
                    ctx.request_repaint();
                }
                if matches!(self.drag, Some(Drag::Move { .. })) && !off {
                    let dir = if pos.x > view.right() - zone {
                        1
                    } else if pos.x < x0 + zone {
                        -1
                    } else {
                        0
                    };
                    if dir != 0 {
                        let now_s = ctx.input(|i| i.time);
                        let since = ctx
                            .data(|d| d.get_temp::<(i64, f64)>(edge_id))
                            .filter(|e| e.0 == dir)
                            .map_or(now_s, |e| e.1);
                        if now_s - since > motion::EDGE_HOLD_S {
                            self.step(dir);
                            // and again, a little slower, while it stays there
                            at_edge = Some((dir, now_s + motion::EDGE_REPEAT_S));
                        } else {
                            at_edge = Some((dir, since));
                        }
                        ctx.request_repaint();
                    }
                }
            }
        }
        match at_edge {
            Some(e) => {
                ctx.data_mut(|d| d.insert_temp(edge_id, e));
            }
            None => {
                ctx.data_mut(|d| d.remove_temp::<(i64, f64)>(edge_id));
            }
        }
        if resp.drag_stopped() {
            let held = match self.drag {
                Some(Drag::Move { id, .. } | Drag::Resize { id }) => Some(id),
                _ => None,
            };
            if off && matches!(self.drag, Some(Drag::Move { .. })) {
                self.put_back();
                if let Some(id) = held.filter(|_| unplan.is_some()) {
                    self.delete_event(&ctx, id);
                }
            } else if let Some(name) = held.and_then(|id| self.session_kept_out(id)) {
                self.put_back();
                self.warn(&ctx, trf("“{}” keeps other tasks out", &[&name]));
            }
        }
        if resp.drag_stopped() {
            match self.drag.take() {
                Some(Drag::Create { mut draft, .. }) => {
                    draft.id = self.data.new_id();
                    // the create window sits beside the drawn block
                    let anchor = items
                        .iter()
                        .filter(|it| it.draft && it.id == 0)
                        .map(|it| it.rect)
                        .reduce(|a, b| a.union(b))
                        .unwrap_or_else(|| {
                            Rect::from_center_size(rect.center(), vec2(120.0, 40.0))
                        });
                    if self.leave_block_window() {
                        self.create = Some(CreateEdit::new(
                            draft,
                            CreateKind::Task,
                            anchor,
                            self.data.default_list(),
                        ));
                    }
                }
                Some(Drag::Move { id, .. }) => {
                    let sched = self
                        .data
                        .event(id)
                        .and_then(|e| e.task_id.map(|t| (t, e.start.date())));
                    if let Some((tid, day)) = sched {
                        self.after_task_scheduled(&ctx, tid, day);
                    }
                    self.commit();
                }
                Some(Drag::Resize { .. }) => self.commit(),
                None => {}
            }
        }

        let hit_info = |pos: Pos2| hit(pos).map(|it| (it.id, it.task, it.rect));
        // test aid for pictures: open the editor on the Nth visible block, as
        // a double-click would (KATLENDAR_SHOW_EDIT=N; only in picture mode)
        if self.shot.is_some() && self.frames == 30 {
            if let Some(n) = crate::testaid::get().show_edit {
                let mut real: Vec<_> = items
                    .iter()
                    .filter(|it| !it.draft)
                    .map(|it| (it.id, it.rect))
                    .collect();
                real.sort_by(|a, b| {
                    a.1.left()
                        .total_cmp(&b.1.left())
                        .then(a.1.top().total_cmp(&b.1.top()))
                });
                if let Some((id, r)) = real.get(n.min(real.len().saturating_sub(1))).copied() {
                    self.edit_event_at(id, Some(r));
                }
            }
            // and the card of details of the Nth block, as a click opens it
            // (KATLENDAR_SHOW_PEEK=N)
            if let Some(n) = crate::testaid::get()
                .show_peek
                .as_deref()
                .and_then(|s| s.parse::<usize>().ok())
            {
                let mut real: Vec<_> = items
                    .iter()
                    .filter(|it| !it.draft)
                    .map(|it| (it.id, it.rect))
                    .collect();
                real.sort_by(|a, b| {
                    a.1.left()
                        .total_cmp(&b.1.left())
                        .then(a.1.top().total_cmp(&b.1.top()))
                });
                if let Some((id, r)) = real.get(n.min(real.len().saturating_sub(1))).copied() {
                    self.peek_event(id, r);
                }
            }
        }
        if resp.clicked() {
            if let Some(pos) = resp.interact_pointer_pos() {
                if let Some((id, task, r)) = hit_info(pos) {
                    match task {
                        Some((tid, _))
                            if check_rect(r.shrink2(vec2(1.0, 0.0)))
                                .expand(3.0)
                                .contains(pos) =>
                        {
                            self.toggle_task(tid)
                        }
                        _ => self.peek_event(id, r),
                    }
                } else if (self.editor.is_some() && !self.own_windows) || self.block_window_open() {
                    self.close_inline_editor();
                    self.leave_block_window();
                } else if self.peek.take().is_some() {
                    // a click beside an open card only closes it
                    self.selected = None;
                } else if self.selected.is_some() {
                    self.selected = None;
                } else if pos.x >= x0 {
                    // one click makes a draft of the usual length, up to
                    // midnight
                    let start = snap_dt(pos_to(pos), snap, -1);
                    let di = days.iter().position(|d| *d == start.date()).unwrap_or(0);
                    let s = (start - midnight(start.date())).num_minutes();
                    let mins = p.default_task_min.min(24 * 60 - s).max(p.slot_min);
                    let block = Rect::from_min_max(
                        pos2(x0 + di as f32 * col_w, y_of(s)),
                        pos2(x0 + (di + 1) as f32 * col_w - 8.0, y_of(s + mins)),
                    );
                    self.open_create(start, mins, block);
                }
            }
        }
        // the frame under a point, when no event is there
        let frame_at = |pos: Pos2| frame_boxes.iter().rev().find(|b| b.rect.contains(pos));
        if resp.double_clicked() {
            if let Some((id, _, r)) = resp.interact_pointer_pos().and_then(hit_info) {
                self.edit_event_at(id, Some(r));
            } else if let Some(b) = resp
                .interact_pointer_pos()
                .and_then(|q| frame_boxes.iter().find(|b| b.label.expand(2.0).contains(q)))
            {
                // the frame's name label opens its editor
                self.edit_frame(b.id);
            }
        }
        if resp.secondary_clicked() {
            let pos = resp.interact_pointer_pos();
            self.ctx_target = pos.and_then(hit_info).map(|x| x.0);
            self.ctx_time = pos.map(|q| snap_dt(pos_to(q), snap, -1));
            self.ctx_frame = if self.ctx_target.is_none() {
                pos.and_then(frame_at).map(|b| (b.id, b.day))
            } else {
                None
            };
            if self.ctx_target.is_some() {
                self.selected = self.ctx_target;
            }
        }
        let target = self.ctx_target;
        let at = self.ctx_time;
        let in_frame = self.ctx_frame.and_then(|(id, day)| {
            self.data
                .frame(id)
                .map(|f| (id, day, f.name.clone(), f.skip.contains(&day)))
        });
        // a block's menu stays open for its colour picker; the grid's closes on any click
        let close = if target.is_some() {
            egui::PopupCloseBehavior::CloseOnClickOutside
        } else {
            egui::PopupCloseBehavior::CloseOnClick
        };
        menu_on(&resp, close, |ui| {
            if let Some(id) = target {
                self.block_menu(ui, id);
            } else if let Some(t) = at {
                let mut m = Menu::start(ui);
                if self.clipboard.is_some()
                    && m.item(ui, icons::PASTE, tr("Paste here"), false).clicked()
                {
                    self.paste_at(t, Some(false));
                    ui.close();
                }
                if m.item(ui, icons::CALENDAR_PLUS, tr("New event…"), false)
                    .clicked()
                {
                    self.open_new_event(t, NEW_EVENT_MIN, false);
                    ui.close();
                }
                if m.item(ui, icons::SQUARE_CHECK, tr("New task…"), false)
                    .clicked()
                {
                    self.open_new_task_at(t, self.data.prefs.default_task_min);
                    ui.close();
                }
                let ctx = ui.ctx().clone();
                if let Some((fid, day, name, skipped)) = &in_frame {
                    m.line(ui);
                    m.heading(ui, &trf("Frame: {}", &[&name]));
                    if m.item(ui, icons::PEN, tr("Edit frame…"), false).clicked() {
                        self.edit_frame(*fid);
                        ui.close();
                    }
                    if *skipped {
                        if m.item(ui, icons::UNDO, tr("Use it this day again"), false)
                            .clicked()
                        {
                            self.restore_frame_day(*fid, *day);
                            ui.close();
                        }
                    } else if m.item(ui, icons::BAN, tr("Skip this day"), false).clicked() {
                        self.skip_frame_day(&ctx, *fid, *day);
                        ui.close();
                    }
                    m.line(ui);
                    if m.item(ui, icons::TRASH, tr("Delete frame"), true).clicked() {
                        self.delete_frame(&ctx, *fid);
                        ui.close();
                    }
                } else if m
                    .item(ui, icons::CALENDAR_DAYS, tr("New frame…"), false)
                    .clicked()
                {
                    let s = (t - midnight(t.date())).num_minutes();
                    self.open_new_frame(
                        t.date(),
                        s,
                        (s + 60).min(24 * 60),
                        self.data.default_calendar(),
                        String::new(),
                        None,
                    );
                    ui.close();
                }
                m.end(ui);
            }
        });

        // a task dragged from the list
        if let Some(tid) = self.drag_task {
            if let Some(pos) = ctx.input(|i| i.pointer.latest_pos()) {
                if rect.intersect(ui.clip_rect()).contains(pos)
                    && pos.x >= x0
                    && !self.over_flyer(pos)
                {
                    let start = snap_dt(pos_to(pos), snap, 0);
                    let mins = self.minutes_there(tid);
                    let di = days.iter().position(|d| *d == start.date()).unwrap_or(0);
                    let s = (start - midnight(start.date())).num_minutes();
                    let r = Rect::from_min_max(
                        pos2(x0 + di as f32 * col_w, y_of(s)),
                        pos2(x0 + (di + 1) as f32 * col_w - 8.0, y_of(s + mins)),
                    );
                    // it glides from slot to slot like a block being moved;
                    // where it first shows, or the grid changes, it is just there
                    let key = ids::task_ghost(tid);
                    let frame = ctx.cumulative_frame_nr();
                    let seen = ctx
                        .data(|d| d.get_temp::<u64>(key))
                        .is_some_and(|f| f + 1 >= frame);
                    ctx.data_mut(|d| d.insert_temp(key, frame));
                    let secs = if regrid || !seen {
                        0.0
                    } else {
                        motion::FOLLOW.secs()
                    };
                    let ax = ctx.animate_value_with_time(key.with("x"), r.left() - x0, secs);
                    let at = ctx.animate_value_with_time(key.with("t"), r.top() - rect.top(), secs);
                    let ab =
                        ctx.animate_value_with_time(key.with("b"), r.bottom() - rect.top(), secs);
                    let r = Rect::from_min_max(
                        pos2(x0 + ax, rect.top() + at),
                        pos2(x0 + ax + r.width(), rect.top() + ab),
                    );
                    // over a frame the ghost takes its colour, dimmed when the
                    // frame would not take this task; a frame that keeps
                    // other tasks out refuses the drop
                    let over = frame_at(pos).filter(|b| b.day == start.date() && !b.skipped);
                    let kept_out = self
                        .data
                        .task(tid)
                        .and_then(|t| {
                            self.data
                                .frame_keeping_out(t, start, start + Duration::minutes(mins))
                        })
                        .map(|f| f.name.clone());
                    let fits = over.is_none_or(|b| {
                        let f = self.data.frame(b.id);
                        let t = self.data.task(tid);
                        f.zip(t)
                            .is_none_or(|(f, t)| f.matches(t, p.default_task_min))
                    });
                    let bg = self.pal.bg;
                    let own = rgb(self
                        .data
                        .block_color(self.data.task(tid), self.data.default_calendar()));
                    let (fill, line, text) = match over {
                        Some(b) if fits => (mix(bg, own, 0.35), b.color, self.pal.text),
                        Some(b) => (
                            mix(bg, b.color, 0.10),
                            mix(bg, b.color, 0.40),
                            self.pal.muted,
                        ),
                        None => (mix(bg, own, 0.25), own, self.pal.text),
                    };
                    fill_squircle(&painter, r, theme::radius::BLOCK, fill);
                    stroke_squircle(
                        &painter,
                        r.shrink(0.5),
                        theme::radius::BLOCK,
                        Stroke::new(theme::stroke::HAIR, line),
                    );
                    painter.text(
                        r.left_top() + vec2(8.0, 4.0),
                        Align2::LEFT_TOP,
                        p.fmt_time(start.time()),
                        FontId::proportional(theme::size::CAPTION),
                        text,
                    );
                    if !fits || kept_out.is_some() {
                        // shown under the title by ui_drag_ghost, which runs after the grid
                        ctx.data_mut(|d| d.insert_temp(ids::drag_misfit(), kept_out.is_some()));
                    }
                    if ctx.input(|i| i.pointer.any_released()) {
                        match kept_out {
                            Some(name) => {
                                self.warn(&ctx, trf("“{}” keeps other tasks out", &[&name]))
                            }
                            // a deadline pulled down asks first: the
                            // session would sit beside a deadline that stays
                            None if self.drag_due == Some(tid) => {
                                self.due_plan = Some(DuePlan {
                                    task: tid,
                                    start,
                                    at: r,
                                })
                            }
                            None => self.schedule_task(&ctx, tid, start),
                        }
                        self.drag_task = None;
                        self.drag_due = None;
                    }
                }
            }
        }
        // a deadline let go in the hours waits there for an answer
        if let Some(plan) = &self.due_plan {
            let start = plan.start;
            if let Some(di) = days.iter().position(|d| *d == start.date()) {
                let mins = self.minutes_there(plan.task);
                let s = (start - midnight(start.date())).num_minutes();
                let r = Rect::from_min_max(
                    pos2(x0 + di as f32 * col_w, y_of(s)),
                    pos2(x0 + (di + 1) as f32 * col_w - 8.0, y_of(s + mins)),
                );
                let bg = self.pal.bg;
                let own = rgb(self
                    .data
                    .block_color(self.data.task(plan.task), self.data.default_calendar()));
                fill_squircle(&painter, r, theme::radius::BLOCK, mix(bg, own, 0.25));
                stroke_squircle(
                    &painter,
                    r.shrink(0.5),
                    theme::radius::BLOCK,
                    Stroke::new(1.5, own),
                );
                painter.text(
                    r.left_top() + vec2(8.0, 4.0),
                    Align2::LEFT_TOP,
                    p.fmt_time(start.time()),
                    FontId::proportional(theme::size::CAPTION),
                    self.pal.text,
                );
                if let Some(t) = self.data.task(plan.task) {
                    let c = painter.with_clip_rect(r.shrink(2.0).intersect(painter.clip_rect()));
                    c.text(
                        r.left_top() + vec2(8.0, 18.0),
                        Align2::LEFT_TOP,
                        &t.title,
                        theme::bold(theme::size::SMALL),
                        self.pal.text,
                    );
                }
                if let Some(plan) = self.due_plan.as_mut() {
                    plan.at = r;
                }
            }
        }
    }
}

#[test]
fn a_crowded_day_keeps_its_last_all_day_row_for_the_rest() {
    let row = |from, due, more| DayRows { from, due, more };
    // what fits is all shown, each day's deadlines right under its events
    let (out, days) = all_day_rows(&[(0, 1, 0), (1, 1, 1)], &[2, 1, 3], 3);
    assert_eq!(out, [false, false]);
    assert_eq!(days, [row(1, 2, 0), row(2, 1, 0), row(0, 3, 0)]);
    // five events and twenty deadlines on one day
    let five: Vec<_> = (0..5).map(|r| (0, 0, r)).collect();
    let (out, days) = all_day_rows(&five, &[20], 3);
    assert_eq!(out, [false, false, true, true, true]);
    assert_eq!(days, [row(2, 0, 23)]);
    assert_eq!(all_day_rows(&[], &[20], 3).1, [row(0, 2, 18)]);
    // an event left out on the full day is missing on its other day too
    let (out, days) = all_day_rows(&[(0, 0, 0), (0, 0, 1), (0, 1, 2)], &[1, 0], 3);
    assert_eq!(out, [false, false, true]);
    assert_eq!(days, [row(2, 0, 2), row(0, 0, 1)]);
    // opened, a day shows them all
    assert_eq!(all_day_rows(&five, &[20], usize::MAX).1, [row(5, 20, 0)]);
}

/// The parts of a level line at `y` from `x0` to `x1` that cross no words.
pub(super) fn line_around(words: &[Rect], y: f32, x0: f32, x1: f32) -> Vec<(f32, f32)> {
    let mut crossed: Vec<(f32, f32)> = words
        .iter()
        .filter(|w| w.y_range().contains(y) && w.left() < x1 && w.right() > x0)
        .map(|w| {
            (
                w.left() - theme::space::TIGHT,
                w.right() + theme::space::TIGHT,
            )
        })
        .collect();
    crossed.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut parts = vec![];
    let mut x = x0;
    for (a, b) in crossed {
        if a > x {
            parts.push((x, a));
        }
        x = x.max(b);
    }
    if x < x1 {
        parts.push((x, x1));
    }
    parts
}
