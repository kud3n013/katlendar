//! What dragging does in the calendar, with the task panel beside it.

use super::time_grid::line_around;
use super::*;
use egui_kittest::Harness;

const DRAGGED: u64 = 700;

/// The panel and one day beside it, with one event of one's own at noon in
/// `calendar`.
fn day(setup: impl FnOnce(&mut App)) -> Harness<'static, App> {
    let mut app = App::new(Some(std::path::PathBuf::from("unused.png")));
    app.view = View::Days(1);
    app.anchor = App::now().date();
    app.data.prefs.sidebar_open = true;
    app.data.events = vec![Event {
        id: DRAGGED,
        title: "Dragged".into(),
        start: app.anchor.and_hms_opt(12, 0, 0).unwrap(),
        end: app.anchor.and_hms_opt(13, 0, 0).unwrap(),
        calendar: app.data.first_own_calendar(),
        ..Default::default()
    }];
    app.data.frames.clear();
    app.scroll_to = Some(10.0 * app.data.prefs.hour_height());
    setup(&mut app);
    app.commit();
    app.undo.clear();
    let mut h = Harness::builder()
        .with_size(vec2(1200.0, 800.0))
        .with_context_setup(|ctx| crate::fonts::apply(ctx, ""))
        .with_accessibility_check(false)
        .build_ui_state(
            |ui, app: &mut App| {
                app.keys(ui.ctx());
                app.ui_sidebar(ui);
                egui::CentralPanel::default().show(ui, |ui| match app.view {
                    View::Month => app.ui_month(ui),
                    _ => app.ui_time_grid(ui),
                });
                let ctx = ui.ctx().clone();
                app.dlg_due_plan(&ctx);
            },
            app,
        );
    h.run_steps(4);
    h
}

/// Where a time of the day shown is on the screen, in the middle of its column.
fn at(h: &Harness<'static, App>, hour: f32) -> egui::Pos2 {
    let app = h.state();
    let (scroll, top) = app.grid_scroll;
    let y = top + hour * app.data.prefs.hour_height() - scroll;
    pos2(800.0, y)
}

fn button(h: &mut Harness<'static, App>, pos: egui::Pos2, pressed: bool) {
    h.input_mut().events.push(egui::Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    });
    h.run_steps(2);
}

/// Picks up what is at `from` and holds it at `to` for a second.
fn hold(h: &mut Harness<'static, App>, from: egui::Pos2, to: egui::Pos2) {
    h.input_mut().events.push(egui::Event::PointerMoved(from));
    h.run_steps(2);
    button(h, from, true);
    for i in 1..=6 {
        let to = from + (to - from) * (i as f32 / 6.0);
        h.input_mut().events.push(egui::Event::PointerMoved(to));
        h.run_steps(2);
    }
    h.run_steps(60);
}

fn starts(h: &Harness<'static, App>) -> NaiveDateTime {
    h.state().data.event(DRAGGED).unwrap().start
}

fn noon() -> NaiveDateTime {
    App::now().date().and_hms_opt(12, 0, 0).unwrap()
}

#[test]
fn a_block_let_go_over_the_panel_stays_where_it_was() {
    let mut h = day(|_| {});
    let (from, to) = (at(&h, 12.5), at(&h, 14.5));
    // the calendar itself takes it
    hold(&mut h, from, to);
    assert_eq!(starts(&h), noon() + Duration::hours(2));
    // over the panel it is back, and no page turns
    let over = pos2(120.0, to.y);
    h.input_mut().events.push(egui::Event::PointerMoved(over));
    h.run_steps(90);
    assert_eq!(starts(&h), noon());
    assert_eq!(h.state().anchor, noon().date());
    button(&mut h, over, false);
    assert_eq!(starts(&h), noon());
    assert!(h.state().undo.is_empty());
}

/// A task's block let go on the panel is off the calendar, with a message to
/// undo it; outside the window it stays where it was.
#[test]
fn a_planned_task_dropped_on_the_panel_is_unscheduled() {
    let planned = || {
        day(|app| {
            let task = app.data.tasks[0].id;
            app.data.events[0].task_id = Some(task);
        })
    };
    let mut h = planned();
    let from = at(&h, 12.5);
    hold(&mut h, from, pos2(120.0, 400.0));
    // still there while it is held
    assert_eq!(starts(&h), noon());
    button(&mut h, pos2(120.0, 400.0), false);
    assert!(h.state().data.event(DRAGGED).is_none());
    assert!(h.state().toast.is_some());
    let ctx = h.ctx.clone();
    h.state_mut().do_undo(&ctx);
    assert_eq!(starts(&h), noon());

    let mut h = planned();
    hold(&mut h, from, pos2(-40.0, 400.0));
    button(&mut h, pos2(-40.0, 400.0), false);
    assert_eq!(starts(&h), noon());

    // Escape still means no
    let mut h = planned();
    hold(&mut h, from, pos2(120.0, 400.0));
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    button(&mut h, pos2(120.0, 400.0), false);
    assert_eq!(starts(&h), noon());
}

/// The row of the task `title` in the panel, or in a list folded out of it.
fn row(h: &Harness<'static, App>, title: &str) -> egui::Pos2 {
    use egui_kittest::kittest::{NodeT, Queryable};
    let edge = h.state().data.prefs.sidebar_w;
    h.query_all_by_label(title)
        .filter(|n| n.accesskit_node().role() != egui::accesskit::Role::CheckBox)
        .map(|n| n.rect().center())
        .find(|c| c.x < edge)
        .expect("the task in the panel")
}

/// Carries the task `title` from the panel to that hour of the day shown.
fn carry_in(h: &mut Harness<'static, App>, title: &str, hour: f32) {
    let from = row(h, title);
    let to = at(h, hour);
    hold(h, from, to);
    button(h, to, false);
}

const CARRIED: &str = "Buy bread";

/// A day so many days from today, with one task in the panel whose blocks
/// begin at these hours of it and last 45 minutes. The task takes 30.
fn day_of_a_task(ahead: i64, hours: &[u32]) -> (Harness<'static, App>, u64) {
    let day = App::now().date() + Duration::days(ahead);
    let task = 9000;
    let hours = hours.to_vec();
    let h = self::day(move |app| {
        app.anchor = day;
        app.data.prefs.show_scheduled_tasks = true;
        app.data.tasks = vec![Task {
            id: task,
            title: CARRIED.into(),
            duration_min: Some(30),
            ..Default::default()
        }];
        let blocks = hours.iter().enumerate().map(|(i, h)| Event {
            id: DRAGGED + i as u64,
            title: CARRIED.into(),
            start: day.and_hms_opt(*h, 0, 0).unwrap(),
            end: day.and_hms_opt(*h, 45, 0).unwrap(),
            calendar: app.data.first_own_calendar(),
            task_id: Some(task),
            ..Default::default()
        });
        app.data.events = blocks.collect();
    });
    (h, task)
}

/// The hour each block of the task begins, and its minutes.
fn blocks(h: &Harness<'static, App>, task: u64) -> Vec<(u32, i64)> {
    let mine = h.state().data.events.iter();
    let mut all: Vec<_> = mine
        .filter(|e| e.task_id == Some(task))
        .map(|e| (e.start.hour(), e.minutes()))
        .collect();
    all.sort();
    all
}

/// However often a task is dropped on the calendar, it has the one block,
/// which goes along and keeps its length. Each drop is one step to undo.
#[test]
fn a_planned_task_dropped_again_moves_its_block() {
    let (mut h, task) = day_of_a_task(1, &[12]);
    for hour in [14, 11, 16, 13, 15] {
        carry_in(&mut h, CARRIED, hour as f32 + 0.05);
        assert_eq!(blocks(&h, task), [(hour, 45)]);
        assert_eq!(h.state().selected, Some(DRAGGED));
        let toast = h.state().toast.as_ref().expect("a message");
        assert!(toast.undo && toast.text.starts_with("Moved to"));
    }
    let ctx = h.ctx.clone();
    for hour in [13, 16, 11, 14, 12] {
        h.state_mut().do_undo(&ctx);
        assert_eq!(blocks(&h, task), [(hour, 45)]);
    }
    assert!(h.state().undo.is_empty());
}

/// One that is not on the calendar gets its block with the first drop.
#[test]
fn a_task_dropped_five_times_has_one_block() {
    let (mut h, task) = day_of_a_task(1, &[]);
    for hour in [14, 11, 16, 13, 15] {
        carry_in(&mut h, CARRIED, hour as f32 + 0.05);
        assert_eq!(blocks(&h, task), [(hour, 30)]);
    }
}

/// Of several blocks the next one moves, and the same one again while it is
/// being put right.
#[test]
fn of_several_blocks_the_next_one_moves() {
    let (mut h, task) = day_of_a_task(1, &[11, 13]);
    carry_in(&mut h, CARRIED, 15.05);
    assert_eq!(blocks(&h, task), [(13, 45), (15, 45)]);
    carry_in(&mut h, CARRIED, 16.05);
    assert_eq!(blocks(&h, task), [(13, 45), (16, 45)]);
}

/// Work that is over stays where it was, and the task gets a new block. One
/// let go in the past by mistake can still be put right.
#[test]
fn a_block_that_is_over_stays_when_its_task_is_dropped() {
    let (mut h, task) = day_of_a_task(-1, &[11]);
    carry_in(&mut h, CARRIED, 13.05);
    assert_eq!(blocks(&h, task), [(11, 45), (13, 30)]);
    carry_in(&mut h, CARRIED, 15.05);
    assert_eq!(blocks(&h, task), [(11, 45), (15, 30)]);
    // something else was changed: that drop is settled
    h.state_mut().snapshot();
    h.state_mut().commit();
    carry_in(&mut h, CARRIED, 13.05);
    assert_eq!(blocks(&h, task), [(11, 45), (13, 30), (15, 30)]);
}

/// The deadline of a task that has a block asks first, and then that block
/// moves to where it was let go.
#[test]
fn a_deadline_let_go_in_the_hours_moves_the_block_there_is() {
    let (mut h, task) = day_of_a_task(1, &[12]);
    let day = h.state().anchor;
    h.state_mut().data.prefs.due_on_calendar = true;
    let t = h.state_mut().data.task_mut(task);
    t.unwrap().choose_due(Some(day));
    h.run_steps(4);
    let flag = h.state().blocks.iter().find_map(|b| match b.at {
        Stop::Due(id) if id == task => Some(b.rect.center()),
        _ => None,
    });
    let to = at(&h, 15.05);
    hold(&mut h, flag.expect("its flag"), to);
    button(&mut h, to, false);
    // nothing moves before the answer
    assert_eq!(blocks(&h, task), [(12, 45)]);
    let start = h.state().due_plan.as_ref().expect("a question").start;
    assert_eq!(start.hour(), 15);
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    assert!(h.state().due_plan.is_none());
    assert_eq!(blocks(&h, task), [(15, 45)]);
    assert_eq!(h.state().data.task(task).unwrap().due, Some(day));
}

/// On a day of the month a task from the panel gets its due date, as
/// before, and its block stays.
#[test]
fn a_task_dropped_on_the_month_changes_its_due_date_alone() {
    let (mut h, task) = day_of_a_task(1, &[12]);
    h.state_mut().view = View::Month;
    h.run_steps(4);
    let from = row(&h, CARRIED);
    let to = pos2(800.0, 500.0);
    hold(&mut h, from, to);
    button(&mut h, to, false);
    assert!(h.state().data.task(task).unwrap().due.is_some());
    assert_eq!(blocks(&h, task), [(12, 45)]);
}

/// From a list folded out of the rail it is the same, and a block let go on
/// the rail or on a panel at the right is off the calendar.
#[test]
fn the_rail_and_a_panel_at_the_right_do_the_same() {
    for (side, open) in [
        (PanelSide::Left, false),
        (PanelSide::Right, false),
        (PanelSide::Right, true),
    ] {
        let (mut h, task) = day_of_a_task(1, &[12]);
        let p = &mut h.state_mut().data.prefs;
        (p.sidebar_side, p.sidebar_open) = (side, open);
        h.run_steps(40);
        let block = |b: &Block| b.at == Stop::Event(DRAGGED);
        // the last of them, as it is drawn now
        let column = h.state().blocks.iter().rfind(|b| block(b)).unwrap().rect;
        let mid = column.center().x;
        let beside = match (side, open) {
            (PanelSide::Left, _) => 20.0,
            (PanelSide::Right, false) => 1180.0,
            (PanelSide::Right, true) => 1080.0,
        };
        let hour = |h: &Harness<'static, App>, hour| pos2(mid, at(h, hour).y);
        if !open {
            // the Inbox, folded out by its button
            let list = |h: &Harness<'static, App>| h.state().flyer.as_ref().map(|f| f.rect);
            let mut y = 60.0;
            while list(&h).is_none_or(|r| r.width() < 10.0) && y < 780.0 {
                y += 12.0;
                h.input_mut()
                    .events
                    .push(egui::Event::PointerMoved(pos2(beside, y)));
                h.run_steps(3);
            }
            let from = {
                use egui_kittest::kittest::{NodeT, Queryable};
                let r = list(&h).expect("a list");
                h.query_all_by_label(CARRIED)
                    .filter(|n| n.accesskit_node().role() != egui::accesskit::Role::CheckBox)
                    .map(|n| n.rect().center())
                    .find(|c| r.contains(*c))
                    .expect("the task in the list")
            };
            let to = hour(&h, 15.05);
            hold(&mut h, from, to);
            button(&mut h, to, false);
            assert_eq!(blocks(&h, task), [(15, 45)], "{side:?}");
        } else {
            let to = hour(&h, 15.35);
            let from = hour(&h, 12.3);
            hold(&mut h, from, to);
            button(&mut h, to, false);
            assert_eq!(blocks(&h, task), [(15, 45)]);
        }
        let from = hour(&h, 15.3);
        hold(&mut h, from, pos2(beside, 400.0));
        button(&mut h, pos2(beside, 400.0), false);
        assert!(blocks(&h, task).is_empty(), "{side:?} {open}");
        let ctx = h.ctx.clone();
        h.state_mut().do_undo(&ctx);
        assert_eq!(blocks(&h, task), [(15, 45)]);
    }
}

#[test]
fn a_block_held_at_the_calendars_edge_turns_the_page() {
    let mut h = day(|_| {});
    let from = at(&h, 12.5);
    // the gutter with the hours, between the panel and the day
    let edge = h.state().data.prefs.sidebar_w + GUTTER_W;
    hold(&mut h, from, pos2(edge, from.y));
    assert!(h.state().anchor < noon().date());
    // Escape brings the block and its page back
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert_eq!(starts(&h), noon());
    assert_eq!(h.state().anchor, noon().date());
}

#[test]
fn escape_puts_back_what_is_dragged() {
    let mut h = day(|_| {});
    let last = at(&h, 12.0 + 58.0 / 60.0);
    for from in [at(&h, 12.5), last] {
        let to = at(&h, 15.0);
        hold(&mut h, from, to);
        let e = h.state().data.event(DRAGGED).unwrap();
        assert!(e.end > noon() + Duration::hours(2), "{from}");
        h.key_press(egui::Key::Escape);
        h.run_steps(3);
        button(&mut h, to, false);
        let e = h.state().data.event(DRAGGED).unwrap();
        assert_eq!((e.start, e.end), (noon(), noon() + Duration::hours(1)));
        assert!(h.state().undo.is_empty());
    }
    // a new block being drawn is dropped
    let (from, to) = (at(&h, 14.0), at(&h, 15.0));
    hold(&mut h, from, to);
    assert!(h.state().drag.is_some());
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    button(&mut h, to, false);
    assert!(h.state().create.is_none());
}

#[test]
fn escape_puts_back_a_task_from_the_panel() {
    let mut h = day(|_| {});
    let id = h.state().data.tasks[0].id;
    let to = at(&h, 14.0);
    let from = at(&h, 15.0);
    hold(&mut h, from, to);
    // as when it is picked up in the panel
    h.state_mut().drag = None;
    h.state_mut().drag_task = Some(id);
    h.run_steps(2);
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    button(&mut h, to, false);
    assert!(!h.state().data.events.iter().any(|e| e.task_id == Some(id)));
    assert!(h.state().undo.is_empty());
}

#[test]
fn a_read_only_event_says_so_when_it_is_dragged() {
    let mut h = day(|app| {
        let id = app.data.events[0].calendar;
        let cal = app.data.calendars.iter_mut().find(|c| c.id == id);
        cal.unwrap().url = Some("https://example.org/a.ics".into());
    });
    let (from, to) = (at(&h, 12.5), at(&h, 15.0));
    hold(&mut h, from, to);
    assert!(h.state().drag.is_none());
    assert!(h.state().toast.is_some());
    button(&mut h, to, false);
    assert_eq!(starts(&h), noon());
    assert!(h.state().create.is_none());
}

/// The panel makes room for days that would be too narrow to read, and
/// comes back; opened or closed by hand, it stays so at that width.
#[test]
fn the_panel_folds_when_the_days_have_no_room() {
    let mut app = App::new(Some(std::path::PathBuf::from("unused.png")));
    let ctx = egui::Context::default();
    app.view = View::Week;
    app.data.prefs.sidebar_open = true;
    app.data.prefs.sidebar_w = 410.0;
    let open = |app: &mut App, w: f32| {
        app.fold_for_room(w);
        app.data.prefs.sidebar_open
    };
    assert!(open(&mut app, 1280.0));
    assert!(!open(&mut app, 850.0));
    // one day has room beside it
    app.view = View::Days(1);
    assert!(open(&mut app, 850.0));
    app.view = View::Week;
    assert!(!open(&mut app, 850.0));
    app.run(&ctx, Cmd::ToggleTasks);
    assert!(open(&mut app, 850.0));
    // closed by hand it is not brought back
    app.run(&ctx, Cmd::ToggleTasks);
    assert!(!open(&mut app, 850.0) && !open(&mut app, 1280.0));
}

/// Escape at the window of a new block closes it when nothing is typed, asks
/// when something is, and at the question goes back to editing.
#[test]
fn escape_asks_before_it_drops_typed_words() {
    let mut h = day(|_| {});
    let open = |h: &mut Harness<'static, App>| {
        let start = noon() + Duration::hours(3);
        let app = h.state_mut();
        app.open_create(start, 30, Rect::from_min_size(at_zero(), vec2(10.0, 10.0)));
    };
    let esc = |h: &mut Harness<'static, App>| {
        h.key_press(egui::Key::Escape);
        h.run_steps(2);
        h.state().create.as_ref().map(|c| c.asking)
    };
    open(&mut h);
    assert_eq!(esc(&mut h), None);
    open(&mut h);
    h.state_mut().create.as_mut().unwrap().ev.title = "Talk".into();
    assert_eq!(esc(&mut h), Some(true));
    assert_eq!(esc(&mut h), Some(false));
    // so does a click beside it
    let beside = at(&h, 16.0);
    h.input_mut().events.push(egui::Event::PointerMoved(beside));
    h.run_steps(2);
    button(&mut h, beside, true);
    button(&mut h, beside, false);
    assert!(h.state().create.as_ref().unwrap().asking);
}

fn at_zero() -> egui::Pos2 {
    pos2(500.0, 300.0)
}

#[test]
fn a_click_makes_a_block_of_the_usual_length() {
    for (hour, mins) in [(15.0, 45), (23.75, 15)] {
        let mut h = day(|app| {
            app.data.prefs.default_task_min = 45;
            app.scroll_to = Some((hour - 2.0) * app.data.prefs.hour_height());
        });
        let pos = at(&h, hour + 0.02);
        h.input_mut().events.push(egui::Event::PointerMoved(pos));
        h.run_steps(2);
        button(&mut h, pos, true);
        button(&mut h, pos, false);
        let ev = &h.state().create.as_ref().expect("a new block").ev;
        assert_eq!((ev.end - ev.start).num_minutes(), mins, "{hour}");
    }
}

#[test]
fn the_now_line_leaves_words_readable() {
    let word = |a: f32, b: f32| Rect::from_min_max(pos2(a, 90.0), pos2(b, 105.0));
    let gap = theme::space::TIGHT;
    // nothing at its height
    assert_eq!(
        line_around(&[word(20.0, 40.0)], 120.0, 0.0, 100.0),
        [(0.0, 100.0)]
    );
    assert_eq!(
        line_around(&[word(60.0, 70.0), word(20.0, 40.0)], 100.0, 0.0, 100.0),
        [
            (0.0, 20.0 - gap),
            (40.0 + gap, 60.0 - gap),
            (70.0 + gap, 100.0)
        ]
    );
    // in another day, or not there at all
    let far = [word(120.0, 150.0), Rect::NOTHING];
    assert_eq!(line_around(&far, 100.0, 0.0, 100.0), [(0.0, 100.0)]);
}
