use super::*;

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
fn rows_of(page: fn(&mut App, &mut egui::Ui), labels: &[&str]) -> (Vec<f32>, [f32; 2]) {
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
            .map(|l| h.get_by_label(l).rect().min.y)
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
    let pages: [(fn(&mut App, &mut egui::Ui), [&str; 3]); 2] = [
        (
            App::page_active,
            ["Active calendars", "Default calendar", "+ Add calendar"],
        ),
        (
            App::page_lists,
            ["Task lists", "Default task list", "+ Add list"],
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
