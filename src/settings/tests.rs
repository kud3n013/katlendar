use super::*;

/// What draws a settings page.
type Draw = fn(&mut App, &mut egui::Ui);

#[test]
fn search_matches_every_word_in_any_order() {
    let w = search_words("  GRID  time ");
    assert!(search_hit(&w, &["Time grid start", ""]));
    assert!(!search_hit(&w, &["Time format", ""]));
    assert!(search_hit(
        &search_words("ctrl+t"),
        &["Create a new task", "Events and tasks", "Ctrl+T"]
    ));
    assert!(search_hit(&search_words(""), &["anything"]));
}

/// Draws one settings page headless, the way the app does, and says
/// where each of `labels` landed, top to bottom.
/// Where `labels` start down the page, and where the name field of the
/// sample's "Work" (a calendar and a list both) starts and ends across it.
fn rows_of(page: Draw, labels: &[&str]) -> (Vec<f32>, [f32; 2]) {
    use egui_kittest::{
        kittest::{By, Queryable},
        Harness,
    };
    let app = App::new(Some(std::path::PathBuf::from("unused.png")));
    let mut h = Harness::builder()
        .with_size(vec2(1100.0, 900.0))
        .with_context_setup(|ctx| crate::fonts::apply(ctx, ""))
        // the rename fields and pickers have no spoken names yet
        .with_accessibility_check(false)
        .build_ui_state(move |ui, app: &mut App| page(app, ui), app);
    h.run_steps(3);
    let name = h
        .get(
            By::new()
                .role(egui::accesskit::Role::TextInput)
                .value("Work"),
        )
        .rect();
    (
        labels
            .iter()
            .map(|l| {
                // a button to add one has the drawn plus before its words
                let plus = format!("{}  {l}", icons::PLUS);
                let n = h.query_by_label(l);
                n.unwrap_or_else(|| h.get_by_label(&plus)).rect().min.y
            })
            .collect(),
        [name.min.x, name.max.x],
    )
}

/// Pages that do the same job for different things are built alike.
/// Calendars and task lists: the title, then the default picker, then
/// the row that adds one, each at the same height on both pages, and
/// the name fields of the rows below at the same place across. A new
/// page of that kind goes in here too.
#[test]
fn calendars_and_task_lists_pages_line_up() {
    let pages: [(Draw, [&str; 3]); 2] = [
        (
            App::page_active,
            ["Active calendars", "Default calendar", "Add calendar"],
        ),
        (
            App::page_lists,
            ["Task lists", "Default task list", "Add list"],
        ),
    ];
    let (rows, names): (Vec<Vec<f32>>, Vec<[f32; 2]>) = pages
        .iter()
        .map(|(page, labels)| rows_of(*page, labels))
        .unzip();
    for ((_, labels), ys) in pages.iter().zip(&rows) {
        assert!(
            ys.windows(2).all(|w| w[0] < w[1]),
            "{labels:?} are out of order: {ys:?}"
        );
    }
    for (a, b) in rows[0].iter().zip(&rows[1]) {
        assert!(
            (a - b).abs() < 1.0,
            "the rows don't line up: {:?} against {:?}",
            rows[0],
            rows[1]
        );
    }
    for (a, b) in names[0].iter().zip(&names[1]) {
        assert!(
            (a - b).abs() < 1.0,
            "the name fields don't line up: {:?} against {:?}",
            names[0],
            names[1]
        );
    }
}

/// Reminders of events and of tasks are set alike, and so are those of a
/// calendar and of a task list.
#[test]
fn notifications_are_set_alike_for_events_and_tasks() {
    use egui_kittest::{kittest::Queryable, Harness};

    let app = App::new(Some(std::path::PathBuf::from("unused.png")));
    let mut h = Harness::builder()
        .with_size(vec2(1100.0, 1800.0))
        .with_context_setup(|ctx| crate::fonts::apply(ctx, ""))
        .with_accessibility_check(false)
        .build_ui_state(|ui, app: &mut App| app.page_notifications(ui), app);
    h.run_steps(3);
    // the heading comes before a calendar of the same name
    let y = |h: &Harness<App>, l: &str| h.query_all_by_label(l).next().unwrap().rect().min.y;
    let events = [y(&h, "Events"), y(&h, "Before an event starts")];
    let tasks = [y(&h, "Tasks"), y(&h, "Before a task’s planned time")];
    assert!(events[1] < tasks[0]);
    assert!((events[1] - events[0] - (tasks[1] - tasks[0])).abs() < 1.0);
    // "Work" is a calendar and a list both
    let work: Vec<_> = h.query_all_by_label("Work").map(|n| n.rect()).collect();
    assert_eq!(work.len(), 2);
    assert!((work[0].min.x - work[1].min.x).abs() < 1.0);

    // off, nothing else is asked
    h.state_mut().data.prefs.notify.on = false;
    h.run_steps(3);
    h.get_by_label("Show notifications");
    assert!(h.query_by_label("Events").is_none());
}

#[test]
fn local_api_on_shows_its_token_file_and_an_example() {
    use egui_kittest::{kittest::Queryable, Harness};

    let mut app = App::new(Some(std::path::PathBuf::from("unused.png")));
    app.data.prefs.local_api = true;
    app.data.prefs.local_api_port = 9123;
    let mut h = Harness::builder()
        .with_size(vec2(1100.0, 1200.0))
        .with_context_setup(|ctx| crate::fonts::apply(ctx, ""))
        .with_accessibility_check(false)
        .build_ui_state(|ui, app: &mut App| app.page_mcp(ui), app);
    h.run_steps(3);
    h.get_by_label("Token file");
    assert!(h
        .query_by_label_contains("http://127.0.0.1:9123/v1/agenda")
        .is_some());
    // a picture has no IPC endpoint, so the API is not served and says why
    assert!(h
        .query_by_label_contains("only from the copy that opened first")
        .is_some());
}

#[test]
fn mcp_page_has_agent_choice_and_copy_control() {
    use egui_kittest::{kittest::Queryable, Harness};

    let app = App::new(Some(std::path::PathBuf::from("unused.png")));
    let mut h = Harness::builder()
        .with_size(vec2(1100.0, 900.0))
        .with_context_setup(|ctx| crate::fonts::apply(ctx, ""))
        .with_accessibility_check(false)
        .build_ui_state(|ui, app: &mut App| app.page_mcp(ui), app);
    h.run_steps(3);
    for label in [
        "MCP",
        "Agent",
        "Configuration file location",
        "Copy",
        "Local HTTP API",
        "Serve the local HTTP API",
        "Port",
    ] {
        h.get_by_label(label);
    }
    // Claude Code is set up with a command, the first agent offered
    assert!(h
        .query_by_label_contains("claude mcp add --scope user katlendar")
        .is_some());
    // off, the API shows no token file or example
    assert!(h.query_by_label_contains("Token file").is_none());
    // the page warns exactly when no katlendar-mcp sits beside the app
    let missing = crate::platform::mcp_config_snippet(crate::platform::McpClient::ClaudeDesktop)
        .is_some_and(|c| !c.command.is_file());
    assert_eq!(
        h.query_by_label_contains("is not installed beside Katlendar")
            .is_some(),
        missing
    );
}

/// The counts of the lists that can be removed end at one place across,
/// on every such page, whatever stands after them.
#[test]
fn counts_stand_in_one_column() {
    use egui_kittest::{
        kittest::{NodeT, Queryable},
        Harness,
    };
    let pages: [(Draw, &str); 3] = [
        (App::page_active, " event"),
        (App::page_lists, " open task"),
        (App::page_tags, " task"),
    ];
    let mut ends: Vec<f32> = vec![];
    for (page, word) in pages {
        let mut app = App::new(Some(std::path::PathBuf::from("unused.png")));
        app.data.tasks[0].tags = vec!["home".into()];
        let mut h = Harness::builder()
            .with_size(vec2(1100.0, 900.0))
            .with_context_setup(|ctx| crate::fonts::apply(ctx, ""))
            .with_accessibility_check(false)
            .build_ui_state(move |ui, app: &mut App| page(app, ui), app);
        h.run_steps(3);
        let before = ends.len();
        for n in h.query_all_by_label_contains(word) {
            // a label's words are its value
            if n.accesskit_node()
                .value()
                .is_some_and(|t| t.starts_with(|c: char| c.is_ascii_digit()))
            {
                ends.push(n.rect().max.x);
            }
        }
        assert!(ends.len() > before, "no counts with{word}");
    }
    assert!(ends.iter().all(|x| (x - ends[0]).abs() < 1.0), "{ends:?}");
}

/// Remove is reached with Tab as well as with the pointer.
#[test]
fn remove_shows_under_the_keyboard() {
    use egui_kittest::{kittest::Queryable, Harness};
    let app = App::new(Some(std::path::PathBuf::from("unused.png")));
    let n = app.data.lists.len();
    let mut h = Harness::builder()
        .with_size(vec2(1100.0, 900.0))
        .with_context_setup(|ctx| crate::fonts::apply(ctx, ""))
        .with_accessibility_check(false)
        .build_ui_state(|ui, app: &mut App| app.page_lists(ui), app);
    h.run_steps(3);
    let first = h.get_all_by_label("Remove").next().expect("a Remove");
    first.focus();
    h.run_steps(3);
    assert!(h.get_all_by_label("Remove").next().unwrap().is_focused());
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert_eq!(h.state().data.lists.len(), n - 1);
}

#[test]
fn a_removed_list_says_where_its_tasks_went_and_comes_back() {
    let ctx = egui::Context::default();
    let mut app = App::new(Some(std::path::PathBuf::from("unused.png")));
    let list = app.data.lists[0].clone();
    for t in &mut app.data.tasks[..2] {
        t.list = list.id;
    }
    let places =
        |app: &App| -> Vec<(u64, u64)> { app.data.tasks.iter().map(|t| (t.id, t.list)).collect() };
    let was = places(&app);
    let n = was.iter().filter(|p| p.1 == list.id).count();

    let r = app.act(Command::RemoveList { id: list.id });
    app.tell(&ctx, &r);
    let toast = app.toast.as_ref().expect("a message");
    assert!(toast.undo);
    let to = app.data.list_title(app.data.default_list());
    assert_eq!(
        toast.text,
        format!("List “{}” removed · {n} tasks went to “{to}”", list.name)
    );
    assert!(places(&app).iter().all(|p| p.1 != list.id));

    app.do_undo(&ctx);
    assert_eq!(app.data.lists[0].name, list.name);
    assert_eq!(places(&app), was);
}

/// Where the editor can't have a window of its own, the settings make room
/// for it; where it can, they stay open under it.
#[test]
fn a_frame_opened_from_the_settings_is_not_hidden_by_them() {
    use egui_kittest::{kittest::Queryable, Harness};
    for (embed, stays) in [(true, false), (false, true)] {
        let mut app = App::new(Some(std::path::PathBuf::from("unused.png")));
        app.show_prefs = true;
        let mut h = Harness::builder()
            .with_size(vec2(1100.0, 900.0))
            .with_context_setup(move |ctx| {
                crate::fonts::apply(ctx, "");
                ctx.set_embed_viewports(embed);
            })
            .with_accessibility_check(false)
            .build_ui_state(|ui, app: &mut App| app.page_frames(ui), app);
        h.run_steps(3);
        h.get_by_label_contains("New frame…").click();
        h.run_steps(3);
        assert!(h.state().frame_editor.is_some());
        assert_eq!(h.state().show_prefs, stays);
    }
}

/// A click on a small link asks for its page to be opened by the app, and
/// not through egui, which has nothing here to open it with.
#[test]
fn a_page_link_is_opened_by_the_app() {
    use egui_kittest::{kittest::Queryable, Harness};
    let draw = |ui: &mut egui::Ui, opened: &mut usize| {
        *opened += usize::from(page_link_clicked(ui, "The guide", "https://example.com/"));
    };
    let mut h = Harness::builder()
        .with_accessibility_check(false)
        .build_ui_state(draw, 0);
    h.run_steps(2);
    assert_eq!(*h.state(), 0);
    h.get_by_label("The guide").click();
    for _ in 0..3 {
        h.step();
        let commands = &h.output().platform_output.commands;
        let left = |c: &egui::OutputCommand| matches!(c, egui::OutputCommand::OpenUrl(_));
        assert!(!commands.iter().any(left), "left to egui: {commands:?}");
    }
    assert_eq!(*h.state(), 1);
}

/// The words drawn in the main window and in the others, in one frame of
/// the app's windows, each in a window of its own as on a desktop.
fn drawn(ctx: &egui::Context, app: &mut App) -> (String, String) {
    use std::{cell::RefCell, rc::Rc};
    fn words(shapes: &[egui::epaint::ClippedShape]) -> String {
        fn of(s: &egui::Shape, out: &mut String) {
            match s {
                egui::Shape::Text(t) => *out += &format!("{}\n", t.galley.text()),
                egui::Shape::Vec(v) => v.iter().for_each(|s| of(s, out)),
                _ => {}
            }
        }
        let mut out = String::new();
        shapes.iter().for_each(|s| of(&s.shape, &mut out));
        out
    }
    // one clock for all of them, as eframe has
    let input = |id: egui::ViewportId, time: f64| {
        let own = |id| (id, egui::ViewportInfo::default());
        egui::RawInput {
            viewport_id: id,
            viewports: [own(egui::ViewportId::ROOT), own(id)].into_iter().collect(),
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                vec2(1000.0, 800.0),
            )),
            time: Some(time),
            focused: id != egui::ViewportId::ROOT,
            ..Default::default()
        }
    };
    ctx.set_embed_viewports(false);
    let others = Rc::new(RefCell::new(String::new()));
    let seen = others.clone();
    egui::Context::set_immediate_viewport_renderer(move |ctx, mut v| {
        let mut out = ctx.run_ui(input(v.ids.this, ctx.input(|i| i.time)), |ui| {
            (v.viewport_ui_cb)(ui)
        });
        out.textures_delta.clear();
        *seen.borrow_mut() += &words(&out.shapes);
    });
    let mut main = String::new();
    // a new area is measured first and drawn in the next frame
    for _ in 0..3 {
        others.borrow_mut().clear();
        let now = ctx.input(|i| i.time) + 0.3;
        let root = input(egui::ViewportId::ROOT, now);
        let mut out = ctx.run_ui(root, |ui| app.ui_dialogs(ui.ctx()));
        out.textures_delta.clear();
        main = words(&out.shapes);
    }
    let others = others.borrow().clone();
    (main, others)
}

#[test]
fn a_message_shows_in_the_window_the_person_acted_in_and_not_in_both() {
    let ctx = egui::Context::default();
    crate::fonts::apply(&ctx, "");
    let mut app = App::new(Some(std::path::PathBuf::from("unused.png")));
    app.show_prefs = true;
    let (_, settings) = drawn(&ctx, &mut app);
    assert!(settings.contains("Search settings"), "a window of its own");
    assert!(app.prefs_focused);

    // what a sync brought while the person is in the settings
    app.say_later(&ctx, "From a sync");
    let (main, settings) = drawn(&ctx, &mut app);
    assert!(settings.contains("From a sync") && !main.contains("From a sync"));
    // the settings closed: the main window takes it over
    app.show_prefs = false;
    let (main, settings) = drawn(&ctx, &mut app);
    assert!(main.contains("From a sync") && settings.is_empty());
    assert!(!app.prefs_focused);

    // from the main window, with the settings open beside it
    app.show_prefs = true;
    app.say(&ctx, "From the main window", false);
    let (main, settings) = drawn(&ctx, &mut app);
    assert!(main.contains("From the main window"));
    assert!(!settings.contains("From the main window"));
}

#[test]
fn a_refused_save_says_so_in_the_editors_window() {
    let ctx = egui::Context::default();
    crate::fonts::apply(&ctx, "");
    let mut app = App::new(Some(std::path::PathBuf::from("unused.png")));
    let id = app.data.tasks[0].id;
    app.edit_task(id);
    drawn(&ctx, &mut app);
    let mut ed = app.task_editor.take().unwrap();
    ed.due_text = "soon".into();
    let said = "The due date should look like 2026-11-30";
    app.finish_task_edit(&ctx, ed, true, false, false);
    let (main, editor) = drawn(&ctx, &mut app);
    assert!(app.task_editor.is_some());
    assert!(editor.contains(said) && !main.contains(said));
}

#[test]
fn colour_priority_moves_without_dragging() {
    use egui_kittest::{kittest::Queryable, Harness};
    let app = App::new(Some("unused.png".into()));
    let before = app.data.prefs.color_order();
    let mut h = Harness::builder()
        .with_size(vec2(960.0, 700.0))
        .with_context_setup(|ctx| crate::fonts::apply(ctx, ""))
        .with_accessibility_check(false)
        .build_ui_state(|ui, app: &mut App| app.page_colors(ui), app);
    h.run_steps(3);
    let name = before[0].source.label();
    h.get_by_label(&format!("Move {name} down")).focus();
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert_eq!(h.state().data.prefs.color_order()[1], before[0]);
    h.get_by_label(&format!("Move {name} up")).click();
    h.run_steps(3);
    assert_eq!(h.state().data.prefs.color_order(), before);
}

#[test]
fn settings_are_found_by_other_words_too() {
    let names = |q: &str| -> Vec<&str> {
        let w = search_words(q);
        let hit = |a: &&(&str, &str)| found_in(&w, &[a.0, a.1]);
        ALSO.iter().filter(hit).map(|a| a.0).collect()
    };
    assert_eq!(names("dark"), ["Theme"]);
    assert!(names("accent").contains(&"Main colour"));
    for q in ["main color", "main colou", "main colour"] {
        assert!(names(q).contains(&"Main colour"), "{q}");
    }
    assert_eq!(names("zoom"), ["Size"]);
}

/// Each name with other words is that of a row, so none is left behind when
/// a row is renamed.
#[test]
fn the_other_words_belong_to_rows() {
    let pages = [include_str!("general.rs"), include_str!("notifications.rs")].concat();
    for (name, _) in ALSO {
        assert!(pages.contains(&format!("tr(\"{name}\")")), "{name}");
    }
}

/// The switch makes the entry the desktop reads and takes it away again,
/// and one made for another copy is pointed at this one.
#[cfg(not(any(windows, target_os = "macos")))]
#[test]
fn start_at_login_makes_and_removes_its_entry() {
    use egui_kittest::{kittest::Queryable, Harness};

    let _lock = crate::frame::tests::RUNTIME_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("katlendar-autostart-{}", std::process::id()));
    let before = std::env::var_os("XDG_CONFIG_HOME");
    std::env::set_var("XDG_CONFIG_HOME", &dir);
    let file = dir.join(format!("autostart/{}.desktop", crate::APP_ID));
    // what starts it where the desktop does not read that file
    let units = dir.join("systemd/user");
    let unit = units.join(format!("{}-autostart.service", crate::APP_ID));
    let link = units
        .join("graphical-session.target.wants")
        .join(unit.file_name().unwrap());

    let mut app = App::new(Some(std::path::PathBuf::from("unused.png")));
    // not a picture from here on, so the switch is a real one
    app.shot = None;
    let mut h = Harness::builder()
        .with_size(vec2(1100.0, 1400.0))
        .with_context_setup(|ctx| crate::fonts::apply(ctx, ""))
        .with_accessibility_check(false)
        .build_ui_state(|ui, app: &mut App| app.page_general(ui), app);
    h.run_steps(3);
    let y = h.get_by_label("Start at login").rect().center().y;
    // the controls stand in a column of their own at the right
    let x = 1100.0 - control_col(1100.0) + 12.0;
    let mut click = || {
        for pressed in [true, false] {
            h.event(egui::Event::PointerMoved(egui::pos2(x, y)));
            h.event(egui::Event::PointerButton {
                pos: egui::pos2(x, y),
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            });
            h.step();
        }
        h.run_steps(3);
    };
    click();
    let made = std::fs::read_to_string(&file);
    let on = crate::autostart::is_on(crate::APP_ID);
    // the link leads to the unit
    let linked = std::fs::read_to_string(&link);
    let _ = std::fs::write(&file, "[Desktop Entry]\nExec=/old/katlendar --hidden\n");
    let _ = std::fs::remove_file(&link);
    let pointed = crate::autostart::refresh(crate::APP_ID);
    let again = std::fs::read_to_string(&file);
    let linked_again = std::fs::read_to_string(&link);
    click();
    let left = file.exists() || unit.exists() || link.symlink_metadata().is_ok();
    // off, opening Katlendar does not bring it back
    let quiet = crate::autostart::refresh(crate::APP_ID);
    let back = file.exists() || unit.exists();

    match before {
        Some(v) => std::env::set_var("XDG_CONFIG_HOME", v),
        None => std::env::remove_var("XDG_CONFIG_HOME"),
    }
    let _ = std::fs::remove_dir_all(&dir);
    let made = made.expect("the switch made no entry");
    assert!(made.contains(" --hidden\n"), "{made}");
    assert!(on);
    pointed.unwrap();
    assert_eq!(again.unwrap(), made);
    let linked = linked.expect("the switch made no unit");
    assert!(linked.contains(" --login\n"), "{linked}");
    assert_eq!(linked_again.unwrap(), linked);
    assert!(!left);
    quiet.unwrap();
    assert!(!back);
}
