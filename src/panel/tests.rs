use super::*;
use egui_kittest::{kittest::Queryable, Harness};

/// The task panel drawn headless with the sample data, open or folded to
/// its rail, in a window of `size`.
fn panel(size: egui::Vec2, open: bool) -> Harness<'static, App> {
    let mut app = App::new(Some(std::path::PathBuf::from("unused.png")));
    app.data.prefs.sidebar_open = open;
    let mut h = Harness::builder()
        .with_size(size)
        .with_context_setup(|ctx| crate::fonts::apply(ctx, ""))
        .with_accessibility_check(false)
        .build_ui_state(|ui, app: &mut App| app.ui_sidebar(ui), app);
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

/// Holds the left button at `from` and lets go at `to`, moving there in
/// steps as a hand does.
fn drag(h: &mut Harness<'static, App>, from: egui::Pos2, to: egui::Pos2) {
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    };
    h.input_mut().events.push(egui::Event::PointerMoved(from));
    h.run();
    h.input_mut().events.push(button(from, true));
    h.run();
    for i in 1..=8 {
        let at = from + (to - from) * (i as f32 / 8.0);
        h.input_mut().events.push(egui::Event::PointerMoved(at));
        h.run();
    }
    h.input_mut().events.push(button(to, false));
    h.run_steps(3);
}

/// Where a task is in the panel's own order.
fn place(h: &Harness<'static, App>, title: &str) -> usize {
    let d = &h.state().data;
    d.tasks.iter().position(|t| t.title == title).unwrap()
}

/// The first label of the panel with these words.
fn label(h: &Harness<'static, App>, words: &str) -> egui::Rect {
    h.query_all_by_label(words).next().unwrap().rect()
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
    drag(&mut h, from, pos2(from.x + 40.0, last.bottom() + 2.0));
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
