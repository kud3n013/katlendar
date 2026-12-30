use super::*;
use egui_kittest::{
    kittest::{NodeT, Queryable},
    Harness,
};

/// The task panel drawn headless with the sample data, open or folded to
/// its rail, in a window of `size`.
fn panel(size: egui::Vec2, open: bool) -> Harness<'static, App> {
    let mut app = App::new(Some(std::path::PathBuf::from("unused.png")));
    app.data.prefs.sidebar_open = open;
    let mut h = Harness::builder()
        .with_size(size)
        .with_context_setup(|ctx| crate::fonts::apply(ctx, ""))
        .with_accessibility_check(false)
        .build_ui_state(
            |ui, app: &mut App| {
                app.keys(ui.ctx());
                app.ui_sidebar(ui)
            },
            app,
        );
    h.run_steps(3);
    h
}

fn press(h: &mut Harness<'static, App>, at: egui::Pos2, pressed: bool) {
    h.input_mut().events.push(egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Secondary,
        pressed,
        modifiers: Default::default(),
    });
    h.run();
}

fn right_click(h: &mut Harness<'static, App>, at: egui::Pos2) {
    h.input_mut().events.push(egui::Event::PointerMoved(at));
    h.run();
    press(h, at, true);
    press(h, at, false);
    h.run_steps(2);
}

/// A row of an open menu, found by its words after the icon; the
/// panel's buttons carry some of the same words as their tooltips.
fn item(h: &Harness<'static, App>, words: &str) -> Option<egui::Rect> {
    h.query_by_label_contains(&format!("   {words}"))
        .map(|n| n.rect())
}

fn click(h: &mut Harness<'static, App>, words: &str) {
    h.get_by_label_contains(&format!("   {words}")).click();
}

/// The bottom of the part of the task list on screen.
fn list_bottom(h: &Harness<'static, App>) -> f32 {
    h.state().morph.view.expect("the list was drawn").max
}

#[test]
fn a_right_click_on_the_panels_empty_space_opens_its_menu() {
    let mut h = panel(vec2(500.0, 1400.0), true);
    assert!(item(&h, "Collapse all lists").is_none());
    // below the last list, inside the scroll area
    let at = pos2(200.0, list_bottom(&h) - 20.0);
    right_click(&mut h, at);
    click(&mut h, "Collapse all lists");
    h.run_steps(2);
    let today = Local::now().date_naive();
    let keys = h.state().section_keys(today);
    assert!(keys.iter().all(|k| h.state().collapsed.contains(k)));
    // and back open from the title
    let title = h.get_by_label("Tasks").rect().center();
    right_click(&mut h, title);
    click(&mut h, "Expand all lists");
    h.run_steps(2);
    assert!(keys.iter().all(|k| !h.state().collapsed.contains(k)));
}

/// In a short window the list scrolls. On a touch screen a scroll area takes
/// a click on its background for dragging; the menu must still open there.
#[test]
fn the_menu_opens_behind_a_list_that_scrolls() {
    let mut h = panel(vec2(500.0, 420.0), true);
    // a touch, beside the panel, makes egui drag lists to scroll them
    for phase in [egui::TouchPhase::Start, egui::TouchPhase::End] {
        h.input_mut().events.push(egui::Event::Touch {
            device_id: egui::TouchDeviceId(1),
            id: egui::TouchId(1),
            phase,
            pos: pos2(480.0, 400.0),
            force: None,
        });
    }
    h.run();
    assert!(h.ctx.input(|i| i.has_touch_screen()));
    let mid = pos2(200.0, 200.0);
    h.input_mut().events.push(egui::Event::PointerMoved(mid));
    for _ in 0..20 {
        h.input_mut().events.push(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: vec2(0.0, -400.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
            modifiers: Default::default(),
        });
        h.run();
    }
    h.run_steps(5);
    assert!(h.state().morph.scroll > 0.0, "the list should scroll");
    // the padding under the last list, scrolled into view
    let at = pos2(200.0, list_bottom(&h) - 10.0);
    right_click(&mut h, at);
    assert!(item(&h, "Collapse all lists").is_some());
}

#[test]
fn the_menu_moves_and_hides_the_panel() {
    let mut h = panel(vec2(500.0, 1400.0), true);
    let at = pos2(200.0, list_bottom(&h) - 20.0);
    right_click(&mut h, at);
    click(&mut h, "Move the panel to the right");
    h.run_steps(2);
    assert_eq!(h.state().data.prefs.sidebar_side, PanelSide::Right);
    let title = h.get_by_label("Tasks").rect().center();
    right_click(&mut h, title);
    assert!(item(&h, "Move the panel to the left").is_some());
    click(&mut h, "Hide the task panel");
    h.run_steps(2);
    assert!(!h.state().data.prefs.sidebar_open);
}

/// Folded, the rail has the menu too, without the lists' folding.
#[test]
fn the_rail_has_the_menu_too() {
    let mut h = panel(vec2(500.0, 900.0), false);
    // low on the rail, under its list buttons and above its tools
    right_click(&mut h, pos2(RAIL_W * 0.5, 450.0));
    assert!(item(&h, "Collapse all lists").is_none());
    click(&mut h, "Show the task panel");
    h.run_steps(2);
    assert!(h.state().data.prefs.sidebar_open);
}

/// Holds the left button at `from` and carries it to `to` in steps, as a
/// hand does, still holding it.
fn carry(h: &mut Harness<'static, App>, from: egui::Pos2, to: egui::Pos2) {
    h.input_mut().events.push(egui::Event::PointerMoved(from));
    h.run();
    h.input_mut().events.push(egui::Event::PointerButton {
        pos: from,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: Default::default(),
    });
    h.run();
    for i in 1..=8 {
        let at = from + (to - from) * (i as f32 / 8.0);
        h.input_mut().events.push(egui::Event::PointerMoved(at));
        // a row that moved can move the slot once more
        h.run_steps(8);
    }
}

fn let_go(h: &mut Harness<'static, App>, at: egui::Pos2) {
    h.input_mut().events.push(egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: Default::default(),
    });
    h.run_steps(3);
}

/// Holds the left button at `from` and lets go at `to`, moving there in
/// steps as a hand does.
fn drag(h: &mut Harness<'static, App>, from: egui::Pos2, to: egui::Pos2) {
    carry(h, from, to);
    let_go(h, to);
}

/// Where a task is in the panel's own order.
fn place(h: &Harness<'static, App>, title: &str) -> usize {
    let d = &h.state().data;
    d.tasks.iter().position(|t| t.title == title).unwrap()
}

/// Where these words are written in the panel, top to bottom. A task's tick
/// box goes by the task's name too, so it is left out.
fn labels(h: &Harness<'static, App>, words: &str) -> Vec<egui::Rect> {
    let mut all: Vec<_> = h
        .query_all_by_label(words)
        .filter(|n| n.accesskit_node().role() != egui::accesskit::Role::CheckBox)
        .map(|n| n.rect())
        .collect();
    all.sort_by(|a, b| a.top().total_cmp(&b.top()));
    all
}

/// The first of them.
fn label(h: &Harness<'static, App>, words: &str) -> egui::Rect {
    labels(h, words)[0]
}

#[test]
fn a_task_dragged_in_its_list_stays_where_it_is_let_go() {
    let mut h = panel(vec2(500.0, 1600.0), true);
    assert!(place(&h, "Prepare slides") < place(&h, "Review the budget"));
    let from = label(&h, "Prepare slides").center();
    // under the last task of Due soon: its chips' line
    let last = label(&h, "Review the budget");
    drag(&mut h, from, pos2(from.x, last.bottom() + 12.0));
    assert_eq!(
        place(&h, "Prepare slides"),
        place(&h, "Review the budget") + 1
    );
    assert!(h.state().drag_task.is_none());
}

#[test]
fn subtasks_tick_and_drag_into_another_order() {
    let mut h = panel(vec2(500.0, 1600.0), true);
    let id = h
        .state()
        .data
        .tasks
        .iter()
        .find(|t| t.title == "Send the invoice")
        .unwrap()
        .id;
    h.ctx.data_mut(|d| d.insert_temp(ids::subtasks(id), true));
    h.run_steps(3);
    let notes = |h: &Harness<'static, App>| h.state().data.task(id).unwrap().notes.clone();
    // the box in front of the words takes a click, under the rows' drag
    let fill = label(&h, "Fill in the template");
    let boxed = pos2(fill.left() - 12.5, fill.center().y);
    h.input_mut().events.push(egui::Event::PointerMoved(boxed));
    h.run();
    for pressed in [true, false] {
        h.input_mut().events.push(egui::Event::PointerButton {
            pos: boxed,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        });
        h.run();
    }
    h.run_steps(2);
    assert!(
        notes(&h).contains("- [x] Fill in the template"),
        "{}",
        notes(&h)
    );
    // the first, dragged under the last
    let from = label(&h, "Count the hours").center();
    let last = label(&h, "billing@example.com");
    drag(&mut h, from, pos2(from.x, last.bottom() + 2.0));
    let lines: Vec<String> = notes(&h).lines().map(str::to_string).collect();
    assert_eq!(
        lines[2..],
        [
            "- [x] Fill in the template",
            "- [ ] Send it to `billing@example.com`",
            "- [x] Count the hours"
        ],
        "{lines:?}"
    );
}

/// A subtask that is carried folds out of the list with those under it, and
/// the others make room where it would land. Let go, it takes that room and
/// nothing else moves.
#[test]
fn a_carried_subtask_makes_room_where_it_lands() {
    let mut h = panel(vec2(500.0, 1800.0), true);
    let title = "Send the invoice";
    let id = h.state().data.tasks[place(&h, title)].id;
    // out of the pinned groups, so it shows once
    h.state_mut().data.task_mut(id).unwrap().due = None;
    h.state_mut().data.task_mut(id).unwrap().notes =
        "- [ ] a one\n  - [ ] b one\n- [ ] a two\n- [ ] a three".into();
    h.ctx.data_mut(|d| d.insert_temp(ids::subtasks(id), true));
    h.run_steps(3);
    let top = |h: &Harness<'static, App>, words: &str| label(h, words).top();
    let near = |a: f32, b: f32| assert!((a - b).abs() < 1.0, "{a} {b}");
    let was = ["a one", "b one", "a two", "a three"].map(|w| top(&h, w));
    let (from, to) = (
        label(&h, "a one").center(),
        // where "a two" is once what is under "a one" folded away
        label(&h, "b one").center() + vec2(0.0, 4.0),
    );
    carry(&mut h, from, to);
    assert!(labels(&h, "a one").is_empty() && labels(&h, "b one").is_empty());
    near(top(&h, "a two"), was[0]);
    // the room is one row, though it has one under it
    near(top(&h, "a three"), was[2]);
    let_go(&mut h, to);
    assert_eq!(
        h.state().data.task(id).unwrap().notes,
        "- [ ] a two\n- [ ] a one\n  - [ ] b one\n- [ ] a three"
    );
    let now = ["a two", "a one", "b one", "a three"].map(|w| top(&h, w));
    near(now[0], was[0]);
    near(now[1], was[1]);
    near(now[3], was[3]);
    // with Escape it goes back, and what was chosen stays so
    let notes = h.state().data.task(id).unwrap().notes.clone();
    let from = label(&h, "a one").center();
    h.state_mut().selected = Some(1);
    carry(&mut h, from, from + vec2(0.0, 80.0));
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    let_go(&mut h, from + vec2(0.0, 80.0));
    assert_eq!(h.state().data.task(id).unwrap().notes, notes);
    assert_eq!(h.state().selected, Some(1));
    near(top(&h, "a one"), now[1]);
    // carried to its own place it stays, and the text is as it was
    let notes = h.state().data.task(id).unwrap().notes.clone();
    let from = label(&h, "a one").center();
    carry(&mut h, from, from + vec2(0.0, 5.0));
    let_go(&mut h, from + vec2(0.0, 5.0));
    assert_eq!(h.state().data.task(id).unwrap().notes, notes);
    near(top(&h, "a one"), now[1]);
}

/// Carries `held` past `next`, frame by frame at 60 a second: the rows slide
/// aside a little at a time and nothing jumps at the drop. `last` stays where
/// it is, or with `under`, what is under `held` folds away and `last` follows
/// that, and back. `down` is from the words of `next` to past its row's middle.
fn slides_aside(app: App, [held, next, last]: [&str; 3], down: f32, under: bool) {
    let id = app.data.tasks[0].id;
    let mut h = Harness::builder()
        .with_size(vec2(500.0, 1800.0))
        .with_step_dt(1.0 / 60.0)
        .with_context_setup(|ctx| crate::fonts::apply(ctx, ""))
        .with_accessibility_check(false)
        .build_ui_state(|ui, app: &mut App| app.ui_sidebar(ui), app);
    h.ctx.data_mut(|d| d.insert_temp(ids::subtasks(id), true));
    h.run_steps(60);
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    };
    let tops = |h: &Harness<'static, App>| (label(h, next).top(), label(h, last).top());
    let rest = tops(&h);
    let from = label(&h, held).center();
    let to = pos2(from.x, label(&h, next).center().y + down);
    let (mut seen, mut before) = (vec![], rest.1);
    // on past `next` before the first slot is open
    for n in 0..40 {
        let event = match n {
            0 => egui::Event::PointerMoved(from),
            1 => button(from, true),
            2..=4 => egui::Event::PointerMoved(from + vec2(0.0, 4.0 * n as f32)),
            _ => egui::Event::PointerMoved(to),
        };
        h.input_mut().events.push(event);
        h.step();
        let (x, y) = tops(&h);
        assert!(under || (y - rest.1).abs() < 1.5, "{n}: {y} {rest:?}");
        assert!((y - before).abs() < 16.0, "{n}: {before} {y}");
        before = y;
        seen.push(x);
    }
    assert!(seen[39] < rest.0 - 10.0, "{seen:?} {rest:?}");
    seen.dedup();
    assert!(seen.len() > 4, "it moves over many frames: {seen:?}");
    let jump = seen.windows(2).map(|w| (w[0] - w[1]).abs());
    let far = rest.0 - seen[seen.len() - 1];
    assert!(jump.fold(0.0, f32::max) < far * 0.4, "{seen:?}");
    let end = tops(&h);
    h.input_mut().events.push(button(to, false));
    for _ in 0..30 {
        h.step();
        let now = tops(&h);
        assert!((now.0 - end.0).abs() < 1.0);
        assert!((now.1 - before).abs() < 16.0, "{before} {now:?}");
        before = now.1;
    }
    assert_eq!(under, end.1 < rest.1 - 10.0, "{end:?} {rest:?}");
    assert!((before - rest.1).abs() < 1.0, "{before} {rest:?}");
}

#[test]
fn rows_slide_aside_for_what_is_carried() {
    let app = || {
        let mut app = App::new(Some(std::path::PathBuf::from("unused.png")));
        app.data.prefs.sidebar_open = true;
        // out of the pinned groups, so each shows once
        app.data.tasks.iter_mut().for_each(|t| t.due = None);
        app
    };
    let mut with = app();
    with.data.tasks[0].notes = "- [ ] a one\n  - [ ] b one\n- [ ] a two\n- [ ] a three".into();
    slides_aside(with, ["a one", "a two", "a three"], -18.0, true);
    let mut plain = app();
    plain.data.tasks[0].notes = String::new();
    let titles = [
        "Send the invoice",
        "Write the monthly report",
        "Reply to open emails",
    ];
    slides_aside(plain, titles, 26.0, false);
    // and with one under it on its server
    let mut nested = app();
    nested.data.tasks[0].notes = String::new();
    nested.data.tasks[0].href = Some("A".into());
    let slides = nested
        .data
        .tasks
        .iter_mut()
        .find(|t| t.title == "Prepare slides");
    slides.unwrap().parent_href = Some("A".into());
    slides_aside(nested, titles, -28.0, true);
}

/// Let go under a subtask that is folded, it unfolds, so what was carried
/// stays in sight.
#[test]
fn a_subtask_put_into_a_folded_one_stays_in_sight() {
    let mut h = panel(vec2(500.0, 1800.0), true);
    let id = h.state().data.tasks[place(&h, "Send the invoice")].id;
    // out of the pinned groups, so it shows once
    h.state_mut().data.task_mut(id).unwrap().due = None;
    h.state_mut().data.task_mut(id).unwrap().notes =
        "- [ ] a one\n  - [ ] b one\n- [ ] a two".into();
    h.ctx.data_mut(|d| d.insert_temp(ids::subtasks(id), true));
    h.run_steps(3);
    let one = label(&h, "a one");
    let arrow = pos2(one.left() - 26.0, one.center().y);
    h.input_mut().events.push(egui::Event::PointerMoved(arrow));
    h.run();
    for pressed in [true, false] {
        h.input_mut().events.push(egui::Event::PointerButton {
            pos: arrow,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        });
        h.step();
    }
    h.run_steps(3);
    assert!(labels(&h, "b one").is_empty(), "it is folded");
    let from = label(&h, "a two").center();
    let to = from + vec2(25.0, 0.0);
    carry(&mut h, from, to);
    let_go(&mut h, to);
    assert_eq!(
        h.state().data.task(id).unwrap().notes,
        "- [ ] a one\n  - [ ] b one\n  - [ ] a two"
    );
    assert!(label(&h, "b one").top() < label(&h, "a two").top());
}

/// Tasks that are subtasks on their server are drawn under their parent in
/// their list, and a task dragged among them goes beside the parent.
#[test]
fn a_servers_subtasks_are_under_their_parent() {
    let mut h = panel(vec2(500.0, 1800.0), true);
    {
        let d = &mut h.state_mut().data;
        let id =
            |d: &crate::model::Data, t: &str| d.tasks.iter().find(|x| x.title == t).unwrap().id;
        let (a, b) = (id(d, "Send the invoice"), id(d, "Prepare slides"));
        d.task_mut(a).unwrap().href = Some("A".into());
        d.task_mut(b).unwrap().parent_href = Some("A".into());
        // out of the pinned groups, so each shows once
        for t in &mut d.tasks {
            t.due = None;
        }
    }
    h.run_steps(3);
    let (a, b) = (label(&h, "Send the invoice"), label(&h, "Prepare slides"));
    assert!((b.left() - a.left() - 16.0).abs() < 1.0, "{a:?} {b:?}");
    let next = label(&h, "Write the monthly report");
    assert!(a.top() < b.top() && b.top() < next.top());
    // dropped between the two, a task goes after both
    let from = label(&h, "Review the budget").center();
    drag(&mut h, from, b.center_top());
    let (a, b) = (label(&h, "Send the invoice"), label(&h, "Prepare slides"));
    let moved = label(&h, "Review the budget");
    let next = label(&h, "Write the monthly report");
    assert!(a.top() < b.top() && b.top() < moved.top() && moved.top() < next.top());
    // carried itself, it takes those under it along
    let from = a.center();
    // past the middle of the row, its chips included, once "Prepare slides"
    // folded away
    let to = next.center() + vec2(0.0, 26.0 - (b.top() - a.top()));
    carry(&mut h, from, to);
    let folded = [label(&h, "Send the invoice"), label(&h, "Prepare slides")];
    assert!(
        (folded[0].top() - folded[1].top()).abs() < 1.0,
        "{folded:?}"
    );
    let above = label(&h, "Write the monthly report");
    let_go(&mut h, to);
    let (a, b) = (label(&h, "Send the invoice"), label(&h, "Prepare slides"));
    let now = label(&h, "Write the monthly report");
    assert!((now.top() - above.top()).abs() < 1.0);
    assert!(now.top() < a.top() && a.top() < b.top());
    assert!(b.top() < label(&h, "Reply to open emails").top());
}

/// In the panel subtasks nest to any depth: the menu adds one under
/// another, Enter goes on beside it, and Tab changes the level.
#[test]
fn subtasks_of_subtasks_are_added_in_the_panel() {
    let mut h = panel(vec2(500.0, 1800.0), true);
    let id = h
        .state()
        .data
        .tasks
        .iter()
        .find(|t| t.title == "Send the invoice")
        .unwrap()
        .id;
    h.state_mut().data.task_mut(id).unwrap().notes = "- [ ] a one\n- [ ] a two".into();
    h.ctx.data_mut(|d| d.insert_temp(ids::subtasks(id), true));
    h.run_steps(3);
    let notes = |h: &Harness<'static, App>| h.state().data.task(id).unwrap().notes.clone();
    let type_in = |h: &mut Harness<'static, App>, text: &str| {
        h.input_mut().events.push(egui::Event::Text(text.into()));
        h.run_steps(2);
    };
    let key = |h: &mut Harness<'static, App>, key, modifiers| {
        h.input_mut().events.push(egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        });
        h.step();
        h.run_steps(3);
    };
    let none = egui::Modifiers::NONE;
    let at = label(&h, "a one").center();
    right_click(&mut h, at);
    click(&mut h, "Add one under this");
    h.run_steps(3);
    type_in(&mut h, "b one");
    key(&mut h, egui::Key::Enter, none);
    assert_eq!(notes(&h), "- [ ] a one\n  - [ ] b one\n- [ ] a two");
    // the next one, a level deeper
    key(&mut h, egui::Key::Tab, none);
    type_in(&mut h, "c one");
    key(&mut h, egui::Key::Enter, none);
    // and one more, two levels back
    key(&mut h, egui::Key::Tab, egui::Modifiers::SHIFT);
    key(&mut h, egui::Key::Tab, egui::Modifiers::SHIFT);
    type_in(&mut h, "a three");
    key(&mut h, egui::Key::Enter, none);
    let all = "- [ ] a one\n  - [ ] b one\n    - [ ] c one\n- [ ] a three\n- [ ] a two";
    assert_eq!(notes(&h), all);
    // a blank one ends it
    key(&mut h, egui::Key::Enter, none);
    assert!(h.state().renaming.is_none());
    // renaming one, Tab takes it under the one before it
    let at = label(&h, "a two").center();
    double_click(&mut h, at);
    key(&mut h, egui::Key::Tab, none);
    assert!(
        notes(&h).ends_with("- [ ] a three\n  - [ ] a two"),
        "{}",
        notes(&h)
    );
    key(&mut h, egui::Key::Escape, none);
    // deleting one takes all under it
    let at = label(&h, "b one").center();
    right_click(&mut h, at);
    click(&mut h, "Delete");
    h.run_steps(3);
    assert_eq!(notes(&h), "- [ ] a one\n- [ ] a three\n  - [ ] a two");
}

/// While a task is carried over its list, it lifts out of its place and a
/// slot opens where it would land, the rows under it sliding down; let go,
/// it takes the slot's place and glows there a moment.
#[test]
fn a_carried_task_opens_a_slot_where_it_would_land() {
    let mut h = panel(vec2(500.0, 1800.0), true);
    // the rows of the Work list, the last section each task is in
    let last = |h: &Harness<'static, App>, t: &str| *labels(h, t).last().unwrap();
    let slides = last(&h, "Prepare slides");
    let first = last(&h, "Send the invoice");
    assert!(first.top() < slides.top());
    // carried up to above the list's first task, and held there
    let to = pos2(slides.center().x, first.top() + 2.0);
    carry(&mut h, slides.center(), to);
    for _ in 0..30 {
        h.step();
    }
    assert!(h.state().drag_task.is_some());
    let moved = last(&h, "Send the invoice").top() - first.top();
    assert!(moved > 20.0, "the rows under the slot slide down: {moved}");
    h.input_mut().events.push(egui::Event::PointerButton {
        pos: to,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: Default::default(),
    });
    h.run_steps(2);
    assert!(place(&h, "Prepare slides") < place(&h, "Send the invoice"));
    let id = h
        .state()
        .data
        .tasks
        .iter()
        .find(|t| t.title == "Prepare slides")
        .unwrap()
        .id;
    let just = h.ctx.data(|d| d.get_temp::<(u64, f64)>(ids::just_moved()));
    assert_eq!(just.map(|j| j.0), Some(id), "it glows where it landed");
    // once settled, the rows are back where they rest, the task in the slot's place
    h.run_steps(30);
    assert!((last(&h, "Prepare slides").top() - first.top()).abs() < 2.0);
}

/// Let go among another list's tasks, a task moves to that list, there.
#[test]
fn a_task_let_go_in_another_list_lands_where_it_was_let_go() {
    let mut h = panel(vec2(500.0, 1600.0), true);
    let to = h
        .state()
        .data
        .tasks
        .iter()
        .find(|t| t.title == "Renew library card")
        .unwrap()
        .list;
    // Inbox's task, to between the two tasks of the train's list
    let renew = *labels(&h, "Renew library card").last().unwrap();
    let tidy = label(&h, "Tidy up the notes").center();
    drag(&mut h, tidy, pos2(tidy.x, renew.top() + 2.0));
    let t = h
        .state()
        .data
        .tasks
        .iter()
        .find(|t| t.title == "Tidy up the notes")
        .unwrap();
    assert_eq!(t.list, to);
    assert_eq!(
        place(&h, "Tidy up the notes") + 1,
        place(&h, "Renew library card")
    );
}

/// Carried to another list, frame by frame at 60 a second: the row folds out
/// of its own list just as the slot opens in the other, so what is after
/// both stays. The slot stays open over a heading and between two lists, is
/// there in a list without tasks, and nothing jumps at the drop.
#[test]
fn a_task_moves_from_list_to_list_as_within_one() {
    let mut app = App::new(Some(std::path::PathBuf::from("unused.png")));
    app.data.prefs.sidebar_open = true;
    // out of the pinned groups, so each shows once
    app.data.tasks.iter_mut().for_each(|t| t.due = None);
    let mut h = Harness::builder()
        .with_size(vec2(500.0, 1800.0))
        .with_step_dt(1.0 / 60.0)
        .with_context_setup(|ctx| crate::fonts::apply(ctx, ""))
        .with_accessibility_check(false)
        .build_ui_state(|ui, app: &mut App| app.ui_sidebar(ui), app);
    h.run_steps(60);
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    };
    let task = |h: &Harness<'static, App>, t: &str| h.state().data.tasks[place(h, t)].clone();
    let (held, other, last) = ("Review the budget", "Renew library card", "Read chapter 4");
    let personal = task(&h, other).list;
    let top = |h: &Harness<'static, App>, t: &str| label(h, t).top();
    let rest = top(&h, last);
    let from = label(&h, held).center();
    // down over the end of its list, the gap and the heading, to the rows
    let to = label(&h, other).center() + vec2(0.0, 6.0);
    for event in [egui::Event::PointerMoved(from), button(from, true)] {
        h.input_mut().events.push(event);
        h.step();
    }
    for n in 0..=90 {
        let at = from + (to - from) * (n as f32 / 60.0).min(1.0);
        h.input_mut().events.push(egui::Event::PointerMoved(at));
        h.step();
        assert!((top(&h, last) - rest).abs() < 1.5, "{n}: it stays");
        if n > 10 {
            let slot = h.state().drag_to.as_ref().and_then(|to| to.slot);
            assert!(slot.is_some(), "{n}: a slot is always open");
        }
    }
    assert_eq!(h.state().drag_to.as_ref().unwrap().list, Some(personal));
    h.input_mut().events.push(button(to, false));
    for n in 0..30 {
        h.step();
        assert!((top(&h, last) - rest).abs() < 1.5, "{n}: it stays");
    }
    assert_eq!(task(&h, held).list, personal);

    // the only task of a list, carried off and let go in an empty one
    let study = task(&h, last).list;
    let rest = |h: &Harness<'static, App>| {
        h.state()
            .data
            .tasks
            .iter()
            .filter(|t| t.list == study)
            .count()
    };
    assert_eq!(rest(&h), 1);
    let inbox = task(&h, "Tidy up the notes").list;
    let id = task(&h, "Tidy up the notes").id;
    h.state_mut().data.task_mut(id).unwrap().list = personal;
    h.run_steps(30);
    let empty = label(&h, "No open tasks");
    let from = label(&h, last).center();
    let to = empty.center();
    for event in [egui::Event::PointerMoved(from), button(from, true)] {
        h.input_mut().events.push(event);
        h.step();
    }
    for n in 0..=60 {
        let at = from + (to - from) * (n as f32 / 30.0).min(1.0);
        h.input_mut().events.push(egui::Event::PointerMoved(at));
        h.step();
    }
    let says = labels(&h, "No open tasks");
    assert_eq!(
        says.len(),
        1,
        "of the list it left, not where it would land"
    );
    assert!(says[0].top() > empty.top() + 50.0, "{says:?}");
    let was = says[0].top();
    h.input_mut().events.push(button(to, false));
    h.run_steps(30);
    assert_eq!((task(&h, last).list, rest(&h)), (inbox, 0));
    assert!((label(&h, "No open tasks").top() - was).abs() < 1.5);
}

fn double_click(h: &mut Harness<'static, App>, at: egui::Pos2) {
    // a step of the harness is a quarter second, past egui's 0.3 s
    h.ctx
        .options_mut(|o| o.input_options.max_double_click_delay = 2.0);
    h.input_mut().events.push(egui::Event::PointerMoved(at));
    h.run();
    for _ in 0..2 {
        for pressed in [true, false] {
            h.input_mut().events.push(egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            });
            h.step();
        }
    }
    h.run_steps(2);
}

fn type_and(h: &mut Harness<'static, App>, text: &str, key: egui::Key) {
    // all of it selected, so the typing replaces it
    h.input_mut().events.push(egui::Event::Key {
        key: egui::Key::A,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::COMMAND,
    });
    h.input_mut().events.push(egui::Event::Text(text.into()));
    h.run();
    h.input_mut().events.push(egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Default::default(),
    });
    h.run_steps(3);
}

/// A double click on a task's name, or a subtask's words, changes them in
/// place: Enter keeps the new words, Escape the old.
#[test]
fn a_double_click_renames_a_task_or_a_subtask_in_place() {
    let mut h = panel(vec2(500.0, 1600.0), true);
    let title = |h: &Harness<'static, App>, id| h.state().data.task(id).unwrap().title.clone();
    let id = h
        .state()
        .data
        .tasks
        .iter()
        .find(|t| t.title == "Book train tickets")
        .unwrap()
        .id;
    let at = label(&h, "Book train tickets").center();
    double_click(&mut h, at);
    let r = h.state().renaming.clone().expect("a field to rename it in");
    assert_eq!((r.task, r.sub), (id, None));
    assert!(h.state().peek.is_none(), "no card over the field");
    type_and(&mut h, "Book the night train", egui::Key::Enter);
    assert_eq!(title(&h, id), "Book the night train");
    assert!(h.state().renaming.is_none());
    // Escape keeps the name
    let at = label(&h, "Book the night train").center();
    double_click(&mut h, at);
    type_and(&mut h, "Something else", egui::Key::Escape);
    assert_eq!(title(&h, id), "Book the night train");
    assert!(h.state().renaming.is_none());

    // a subtask, unfolded under its task
    let inv = h
        .state()
        .data
        .tasks
        .iter()
        .find(|t| t.title == "Send the invoice")
        .unwrap()
        .id;
    h.ctx.data_mut(|d| d.insert_temp(ids::subtasks(inv), true));
    h.run_steps(3);
    let at = label(&h, "Fill in the template").center();
    double_click(&mut h, at);
    assert_eq!(
        h.state().renaming.as_ref().map(|r| r.sub),
        Some(Some(Typed::Item(1)))
    );
    type_and(&mut h, "Use the **new** template", egui::Key::Enter);
    let notes = h.state().data.task(inv).unwrap().notes.clone();
    assert!(
        notes.contains("\n- [ ] Use the **new** template\n"),
        "{notes}"
    );
}

/// The list options are menu rows: one switches what shows, one picks the
/// order, and each acts wherever on the row it is clicked.
#[test]
fn list_options_switch_and_pick_by_their_rows() {
    let mut h = panel(vec2(500.0, 1400.0), true);
    let open = |h: &mut Harness<'static, App>| {
        let at = h.get_by_label("Tasks").rect().center();
        right_click(h, at);
        click(h, "List options");
        h.run_steps(3);
    };
    open(&mut h);
    let shown = h.state().data.prefs.show_due_soon;
    click(&mut h, "Due soon");
    h.run_steps(3);
    assert_eq!(h.state().data.prefs.show_due_soon, !shown);
    if item(&h, "Importance").is_none() {
        open(&mut h);
    }
    click(&mut h, "Importance");
    h.run_steps(3);
    assert_eq!(h.state().sort_by, 2);
}

#[test]
fn a_list_without_tasks_says_so() {
    let mut h = panel(vec2(500.0, 1600.0), true);
    let before = h.query_all_by_label("No open tasks").count();
    h.state_mut().new_list("Quiet");
    h.run_steps(3);
    assert_eq!(h.query_all_by_label("No open tasks").count(), before + 1);
}

#[test]
fn cancel_drops_a_new_list() {
    let mut h = panel(vec2(500.0, 1400.0), true);
    let lists = h.state().data.lists.len();
    h.state_mut()
        .start_new_list(pos2(40.0, 200.0), Align2::LEFT_TOP);
    h.state_mut().new_list_draft.as_mut().unwrap().look.0 = "Garden".into();
    h.run_steps(3);
    h.get_by_label("Cancel").click();
    h.run_steps(3);
    assert!(h.state().new_list_draft.is_none());
    assert_eq!(h.state().data.lists.len(), lists);
}

#[test]
fn rail_opens_from_keyboard_and_returns_focus() {
    let mut h = panel(vec2(500.0, 900.0), false);
    let id = ids::rail_icon(Shelf::List(0));
    h.ctx.memory_mut(|m| m.request_focus(id));
    h.run_steps(2);
    assert!(h.state().flyer.is_none());
    for key in [egui::Key::Enter, egui::Key::Space] {
        h.key_press(key);
        h.run_steps(6);
        assert_eq!(h.state().flyer.as_ref().unwrap().shelf, Shelf::List(0));
        h.hover_at(h.ctx.read_response(id).unwrap().rect.center());
        h.run_steps(2);
        h.key_press(egui::Key::Escape);
        h.run_steps(2);
        assert!(h.state().flyer.is_none());
        assert!(h.ctx.memory(|m| m.has_focus(id)));
    }
}

#[test]
fn task_actions_are_named_and_focusable_without_hover() {
    let mut h = panel(vec2(500.0, 1400.0), true);
    for action in ["Edit task Send the invoice", "Delete task Send the invoice"] {
        h.get_all_by_label(action).next().unwrap().focus();
        h.run_steps(2);
        assert!(h.get_all_by_label(action).any(|n| n.is_focused()));
    }
}

/// All of a task's row answers, not its title alone, and its buttons keep
/// what they do.
#[test]
fn a_task_row_is_a_target_from_end_to_end() {
    let mut h = panel(vec2(500.0, 1400.0), true);
    let id = |h: &Harness<'static, App>, title: &str| {
        let t = h.state().data.tasks.iter().find(|t| t.title == title);
        t.unwrap().id
    };
    let task = id(&h, "Send the invoice");
    let name = label(&h, "Send the invoice");
    let at = |h: &mut Harness<'static, App>, pos: egui::Pos2| {
        h.state_mut().peek = None;
        h.input_mut().events.push(egui::Event::PointerMoved(pos));
        h.run_steps(2);
        for pressed in [true, false] {
            h.input_mut().events.push(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            });
            h.run_steps(2);
        }
        // no double click with the next one
        h.run_steps(40);
        h.state().peek.as_ref().map(|p| p.of)
    };
    // right of the title, and among the chips under it
    let beside = pos2(name.right() + 60.0, name.center().y);
    let chips = pos2(name.left() + 100.0, name.bottom() + 14.0);
    assert_eq!(at(&mut h, beside), Some(crate::PeekOf::Task(task)));
    assert_eq!(at(&mut h, chips), Some(crate::PeekOf::Task(task)));
    // the subtasks' chip unfolds them, and opens no card
    let sub = pos2(name.left() + 14.0, name.bottom() + 14.0);
    assert_eq!(at(&mut h, sub), None);
    assert_eq!(
        h.ctx.data(|d| d.get_temp::<bool>(ids::subtasks(task))),
        Some(true)
    );
    // the tick box ticks
    let tick = pos2(name.left() - 18.0, name.center().y);
    assert_eq!(at(&mut h, tick), None);
    assert!(h.state().data.task(task).unwrap().done);
    let name = label(&h, "Write the monthly report");
    let beside = pos2(name.right() + 60.0, name.center().y);
    right_click(&mut h, beside);
    assert!(item(&h, "Delete task").is_some());
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    carry(&mut h, beside, beside + vec2(0.0, 40.0));
    let report = id(&h, "Write the monthly report");
    assert_eq!(h.state().drag_task, Some(report));
}

/// Tab walks through the panel with what has the focus always in view, also
/// where the list has to scroll for it, and back up again.
#[test]
fn the_list_scrolls_to_what_has_the_keyboard() {
    let mut h = panel(vec2(500.0, 420.0), true);
    let mut far = 0.0_f32;
    for back in [false, true] {
        for press in 0..50 {
            let shift = if back {
                egui::Modifiers::SHIFT
            } else {
                egui::Modifiers::NONE
            };
            h.key_press_modifiers(shift, egui::Key::Tab);
            h.run_steps(30);
            let id = h.ctx.memory(|m| m.focused()).expect("something has it");
            // what the list cuts off is not in the part that can be clicked
            let r = h.ctx.read_response(id).unwrap();
            assert!(
                r.interact_rect.height() >= r.rect.height() - 1.0,
                "press {press}, back {back}: {:?} of {:?}",
                r.interact_rect,
                r.rect
            );
            far = far.max(h.state().morph.scroll);
        }
    }
    assert!(far > 100.0, "the list should have scrolled: {far}");
}

/// A section's heading is named, and the keyboard folds it.
#[test]
fn a_heading_folds_from_the_keyboard() {
    let mut h = panel(vec2(500.0, 1400.0), true);
    let head = |h: &Harness<'static, App>| {
        h.get_by_role_and_label(egui::accesskit::Role::Button, "Due today")
            .focus()
    };
    head(&h);
    h.run_steps(2);
    let folded = h.state().collapsed.len();
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    assert_eq!(h.state().collapsed.len(), folded + 1);
}

/// The buttons under the list lie where its hidden rows would be; giving
/// them the keyboard leaves the list where it is.
#[test]
fn a_button_under_the_list_does_not_scroll_it() {
    let mut h = panel(vec2(500.0, 420.0), true);
    h.key_press(egui::Key::Tab);
    h.run_steps(30);
    let id = h.ctx.memory(|m| m.focused()).unwrap();
    let r = h.ctx.read_response(id).unwrap().rect;
    assert!(r.top() > h.state().morph.view.unwrap().max, "{r:?}");
    assert_eq!(h.state().morph.scroll, 0.0);
}

#[test]
fn the_arrow_keys_move_the_panels_edge() {
    let mut h = panel(egui::vec2(1200.0, 800.0), true);
    let was = h.state().data.prefs.sidebar_w;
    // the edge is the one stop that is as high as the window
    let mut on_edge = false;
    for _ in 0..200 {
        h.key_press(egui::Key::Tab);
        h.run_steps(2);
        on_edge = h
            .ctx
            .memory(|m| m.focused())
            .and_then(|id| h.ctx.read_response(id))
            .is_some_and(|r| r.rect.height() > 700.0 && r.rect.width() < 30.0);
        if on_edge {
            break;
        }
    }
    assert!(on_edge);
    for (key, by) in [
        (egui::Key::ArrowRight, PANEL_STEP),
        (egui::Key::ArrowRight, 2.0 * PANEL_STEP),
        (egui::Key::ArrowLeft, PANEL_STEP),
    ] {
        h.key_press(key);
        h.run_steps(4);
        assert_eq!(h.state().data.prefs.sidebar_w, was + by);
        assert_eq!(h.state().morph.width, was + by);
    }
    // no further than it can be dragged
    for _ in 0..30 {
        h.key_press(egui::Key::ArrowLeft);
        h.run_steps(2);
    }
    assert_eq!(h.state().data.prefs.sidebar_w, *PANEL_W.start());
    assert!(h.state().data.prefs.sidebar_open);
}
