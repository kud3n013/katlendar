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
        h.run();
    }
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
