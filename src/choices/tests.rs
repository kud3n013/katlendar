use super::*;
use crate::App;
use egui_kittest::{
    kittest::{NodeT, Queryable},
    Harness,
};

fn app(n: usize) -> App {
    let mut app = App::new(Some(std::path::PathBuf::from("unused.png")));
    crate::testaid::many_calendars(&mut app.data, n);
    app
}

/// The header with `n` calendars in a window of `size`, its calendars menu
/// open as a click opens it.
fn menu(n: usize, size: egui::Vec2) -> Harness<'static, App> {
    let mut h = Harness::builder()
        .with_size(size)
        .with_context_setup(|ctx| crate::fonts::apply(ctx, ""))
        .with_accessibility_check(false)
        .build_ui_state(
            |ui, app: &mut App| {
                app.keys(ui.ctx());
                app.ui_toolbar(ui);
            },
            app(n),
        );
    h.run_steps(3);
    h.get_by_label("Calendars: show, hide, refresh").click();
    h.run_steps(6);
    h
}

/// The rows of calendars drawn, scrolled out of sight or not: name, box.
fn rows(h: &Harness<'static, App>) -> Vec<(String, Rect)> {
    let lead = format!("{}   ", icons::CIRCLE);
    (h.query_all_by_label_contains(&lead))
        .filter_map(|n| {
            let label = n.accesskit_node().label()?;
            Some((label.strip_prefix(&lead)?.to_string(), n.rect()))
        })
        .collect()
}

fn names(h: &Harness<'static, App>) -> Vec<String> {
    rows(h).into_iter().map(|r| r.0).collect()
}

fn last_items(h: &Harness<'static, App>) -> [Rect; 3] {
    ["Subscribe to a calendar…", "Refresh", "Re-sync"].map(|t| {
        let words = format!("   {t}");
        h.get_by_label_contains(&words).rect()
    })
}

fn open(h: &Harness<'static, App>) -> bool {
    h.query_by_label("Calendars").is_some()
}

/// Letters as a keyboard sends them: a key, then its text.
fn type_text(h: &mut Harness<'static, App>, text: &str) {
    for c in text.chars() {
        if let Some(key) = Key::from_name(&c.to_uppercase().to_string()) {
            h.key_down(key);
        }
        h.event(Event::Text(c.to_string()));
        h.run_steps(2);
    }
}

fn press(h: &mut Harness<'static, App>, key: Key) {
    h.key_press(key);
    h.run_steps(3);
}

fn click(h: &mut Harness<'static, App>, at: egui::Pos2) {
    h.hover_at(at);
    h.run_steps(1);
    for pressed in [true, false] {
        h.event(Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        h.run_steps(1);
    }
    h.run_steps(3);
}

fn shown(h: &Harness<'static, App>, id: u64) -> bool {
    h.state().data.calendar(id).unwrap().visible
}

#[test]
fn the_menu_stays_inside_the_window() {
    for size in [(400.0, 400.0), (360.0, 300.0), (1000.0, 760.0)] {
        let size = egui::Vec2::from(size);
        let window = Rect::from_min_size(egui::Pos2::ZERO, size);
        for n in [3, 16, 60] {
            let h = menu(n, size);
            let title = h.get_by_label("Calendars").rect();
            assert!(window.contains_rect(title), "{n} in {size}: {title}");
            let button = h.get_by_label("Calendars: show, hide, refresh").rect();
            // with less room than its rows need, it may cover its button
            let under = title.top() > button.bottom();
            assert!(under || size.y < 320.0, "{n} in {size}: {title}");
            for r in last_items(&h) {
                assert!(window.contains_rect(r), "{n} in {size}: {r}");
            }
            assert_eq!(rows(&h).len(), n);
            let first = rows(&h)[0].1;
            assert!(first.bottom() < last_items(&h)[0].top(), "{n} in {size}");
            let search = h.query_by_role(egui::accesskit::Role::TextInput);
            assert_eq!(search.is_some(), n >= SEARCH_FROM);
        }
    }
}

#[test]
fn the_last_items_work_in_a_small_window() {
    let mut h = menu(60, vec2(400.0, 400.0));
    let at = last_items(&h)[0].center();
    click(&mut h, at);
    assert!(h.state().show_prefs, "the settings to subscribe in");
    assert!(!open(&h));
}

#[test]
fn typing_searches_and_a_found_row_is_ticked() {
    let mut h = menu(16, vec2(400.0, 400.0));
    let (last, wide) = (last_items(&h), rows(&h)[0].1.width());
    // without its accents, by keyboard alone
    type_text(&mut h, "le viet");
    assert_eq!(names(&h), ["Ngày lễ ở Việt Nam"]);
    assert_eq!(last_items(&h), last, "what is under the rows stays put");
    assert_eq!(rows(&h)[0].1.width(), wide);

    let id = h.state().data.calendars.iter();
    let id = id.clone().find(|c| c.name.starts_with("Ngày")).unwrap().id;
    let row = rows(&h)[0].1.center();
    click(&mut h, row);
    assert!(!shown(&h, id));
    assert!(open(&h), "the menu stays open");
    assert_eq!(names(&h), ["Ngày lễ ở Việt Nam"], "and stays searched");
    // Enter ticks the first one found
    press(&mut h, Key::Enter);
    assert!(shown(&h, id) && open(&h));

    // Esc empties the search, and only the next one closes the menu
    press(&mut h, Key::Escape);
    assert_eq!(names(&h).len(), 16);
    type_text(&mut h, "zebra");
    assert!(names(&h).is_empty());
    h.get_by_label("No calendars match “zebra”");
    assert_eq!(last_items(&h), last);
    press(&mut h, Key::Escape);
    assert!(open(&h));
    press(&mut h, Key::Escape);
    assert!(!open(&h));
    // open again, nothing is searched
    h.get_by_label("Calendars: show, hide, refresh").click();
    h.run_steps(6);
    assert_eq!(names(&h).len(), 16);
}

#[test]
fn letters_in_the_search_run_no_shortcut() {
    let mut h = menu(16, vec2(1000.0, 760.0));
    let view = h.state().view;
    assert!(view != katlendar_core::model::View::Month);
    // M is the month view, R refreshes
    type_text(&mut h, "mr");
    // right after a click on a row, which takes the keyboard for itself
    press(&mut h, Key::Escape);
    let row = rows(&h)[0].1.center();
    click(&mut h, row);
    type_text(&mut h, "mr");
    // and while the arrow keys are on a row
    press(&mut h, Key::Escape);
    press(&mut h, Key::ArrowDown);
    type_text(&mut h, "mr");
    assert!(h.state().view == view);
    assert!(h.state().toast.is_none());
    h.get_by_label("No calendars match “mr”");
    // with the menu closed the same key does run
    press(&mut h, Key::Escape);
    press(&mut h, Key::Escape);
    assert!(!open(&h));
    press(&mut h, Key::M);
    assert!(h.state().view != view);
}

#[test]
fn the_arrow_keys_move_and_space_ticks() {
    let mut h = menu(16, vec2(400.0, 400.0));
    let first = h.state().data.calendars[0].id;
    press(&mut h, Key::ArrowDown);
    h.key_press(Key::Space);
    h.event(Event::Text(" ".into()));
    h.run_steps(3);
    assert!(!shown(&h, first) && open(&h));
    assert_eq!(names(&h).len(), 16, "a space on a row searches nothing");
    press(&mut h, Key::Enter);
    assert!(shown(&h, first) && open(&h));
    // down to the last row, which comes into sight
    for _ in 1..16 {
        press(&mut h, Key::ArrowDown);
    }
    h.run_steps(8);
    let (last, below) = (rows(&h)[15].1, last_items(&h)[0]);
    assert!(last.bottom() <= below.top(), "{last} over {below}");
    press(&mut h, Key::Space);
    let hidden = h.state().data.calendars.iter().filter(|c| !c.visible);
    assert_eq!(hidden.count(), 1);
    // then the items under the rows
    press(&mut h, Key::ArrowDown);
    press(&mut h, Key::Enter);
    assert!(h.state().show_prefs);
}

#[test]
fn ticking_leaves_the_rows_where_they_are() {
    let mut h = menu(60, vec2(400.0, 400.0));
    let over = rows(&h)[1].1.center();
    h.hover_at(over);
    for _ in 0..6 {
        h.event(Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            source: egui::MouseWheelSource::Wheel,
            delta: vec2(0.0, -120.0),
            phase: egui::TouchPhase::Move,
            modifiers: Modifiers::NONE,
        });
        h.run_steps(3);
    }
    h.run_steps(10);
    let was = rows(&h);
    assert!(was[0].1.bottom() < 0.0, "scrolled: {}", was[0].1);
    let near = |r: &&(String, Rect)| (r.1.center().y - over.y).abs() < 30.0;
    let (_, r) = was.iter().find(near).unwrap();
    let r = r.center();
    click(&mut h, r);
    let hidden = h.state().data.calendars.iter().filter(|c| !c.visible);
    assert_eq!(hidden.count(), 1);
    assert_eq!(rows(&h), was);
}

/// Two calendars of one name stand under different accounts, in the order
/// of Settings › Calendars, and an account's name finds them.
#[test]
fn calendars_of_one_name_are_told_apart() {
    let mut h = menu(16, vec2(1000.0, 1400.0));
    let y = |h: &Harness<'static, App>, label: &str| h.get_by_label(label).rect().top();
    let family: Vec<f32> = (rows(&h).iter())
        .filter(|r| r.0 == "Family")
        .map(|r| r.1.top())
        .collect();
    let [own, google, cloud] = family[..] else {
        panic!("{family:?}")
    };
    let heads = [
        "On this computer",
        "Subscribed",
        "sam@example.com",
        "sam.taylor@university.example",
        "sam @ cloud.example.org",
    ]
    .map(|l| y(&h, l));
    assert!(heads.is_sorted());
    assert!(heads[0] < own && own < heads[1]);
    assert!(heads[2] < google && google < heads[3]);
    assert!(heads[4] < cloud);
    type_text(&mut h, "family cloud");
    assert_eq!(names(&h), ["Family"]);
    assert!(h.query_by_label("sam@example.com").is_none());
}

/// A dropdown of task lists, over nothing else.
fn dropdown(n: usize, size: egui::Vec2) -> Harness<'static, (App, u64)> {
    let mut h = Harness::builder()
        .with_size(size)
        .with_context_setup(|ctx| crate::fonts::apply(ctx, ""))
        .with_accessibility_check(false)
        .build_ui_state(
            |ui, (app, list): &mut (App, u64)| {
                app.keys(ui.ctx());
                ui.add_space(150.0);
                Choices::lists(&app.data, true).dropdown(ui, "lists", None, list);
            },
            (app(n), 0),
        );
    h.run_steps(2);
    h.get_by_role(egui::accesskit::Role::ComboBox).click();
    h.run_steps(6);
    h
}

#[test]
fn a_dropdown_searches_picks_and_keeps_its_window_open() {
    let mut h = dropdown(16, vec2(400.0, 400.0));
    let search = |h: &Harness<'static, (App, u64)>| {
        h.query_by_role(egui::accesskit::Role::TextInput)
            .map(|n| n.rect())
    };
    let at = search(&h).expect("a search");
    assert!(at.top() > 150.0 && at.bottom() < 400.0);
    h.state_mut().0.new_task_open = true;
    h.event(Event::Text("university sem".into()));
    h.run_steps(3);
    // Esc empties the search, then shuts the dropdown, and leaves what the
    // dropdown is in alone
    h.key_press(Key::Escape);
    h.run_steps(3);
    assert!(search(&h).is_some());
    h.key_press(Key::Escape);
    h.run_steps(3);
    assert!(search(&h).is_none());
    assert!(h.state().0.new_task_open);

    h.get_by_role(egui::accesskit::Role::ComboBox).click();
    h.run_steps(6);
    h.event(Event::Text("university sem".into()));
    h.run_steps(3);
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert!(search(&h).is_none(), "a pick shuts it");
    let (app, list) = h.state();
    assert_eq!(app.data.list_look(*list).0, "Semester 1");
}

#[test]
fn a_dropdown_of_many_stays_open_as_they_are_ticked() {
    let mut h = Harness::builder()
        .with_size(vec2(400.0, 400.0))
        .with_context_setup(|ctx| crate::fonts::apply(ctx, ""))
        .with_accessibility_check(false)
        .build_ui_state(
            |ui, (app, picked): &mut (App, Vec<u64>)| {
                Choices::lists(&app.data, false).dropdown_many(ui, "lists", "No list", picked);
            },
            (app(16), Vec::new()),
        );
    h.run_steps(2);
    h.get_by_role(egui::accesskit::Role::ComboBox).click();
    h.run_steps(6);
    for keys in ["semester 1", "films"] {
        h.event(Event::Text(keys.into()));
        h.run_steps(3);
        h.key_press(Key::Enter);
        h.run_steps(3);
        h.key_press(Key::Escape);
        h.run_steps(3);
    }
    let (app, picked) = h.state();
    let names: Vec<_> = picked.iter().map(|&l| app.data.list_look(l).0).collect();
    assert_eq!(names, ["Semester 1", "Films to see"]);
    assert!(h.query_by_role(egui::accesskit::Role::TextInput).is_some());
}
