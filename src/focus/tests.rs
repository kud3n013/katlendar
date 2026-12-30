use super::*;
use egui_kittest::{kittest::Queryable, Harness};
use std::path::PathBuf;

/// An app with one open task, "Write report", whose block began `ago`
/// minutes ago and lasts `len`. A picture's app saves nothing.
fn app_with_block(ago: i64, len: i64) -> App {
    let mut app = App::new(Some(PathBuf::from("unused.png")));
    app.data.events.clear();
    app.data.tasks.clear();
    app.data.tasks.push(Task {
        id: 800,
        title: "Write report".into(),
        duration_min: Some(len),
        ..Default::default()
    });
    let start = App::now() - chrono::Duration::minutes(ago);
    app.data.events.push(Event {
        id: 700,
        title: "Write report".into(),
        start,
        end: start + chrono::Duration::minutes(len),
        calendar: app.data.task_calendar(),
        task_id: Some(800),
        ..Default::default()
    });
    app
}

fn ctx() -> egui::Context {
    egui::Context::default()
}

fn harness(app: App, w: f32) -> Harness<'static, App> {
    let mut h = Harness::builder()
        .with_size(vec2(w, 700.0))
        .with_context_setup(|ctx| crate::fonts::apply(ctx, ""))
        .with_accessibility_check(false)
        .build_ui_state(
            |ui, app: &mut App| {
                app.ui_toolbar(ui);
                app.ui_focus_row(ui);
            },
            app,
        );
    h.run_steps(3);
    h
}

#[test]
fn a_block_that_is_on_starts_its_timer_and_a_later_one_wakes_the_window() {
    let mut app = app_with_block(0, 60);
    app.focus_tick(&ctx());
    let s = app.focus_now();
    assert_eq!((s.state, s.task), (Phase::Work, Some(800)));

    // one in the future starts nothing yet, but asks to be woken for it
    let mut app = app_with_block(-10, 60);
    app.focus_tick(&ctx());
    assert_eq!(app.focus_now().state, Phase::Off);
    let now = chrono::Utc::now();
    let wake = app.data.focus_next(now).expect("the clock is set for it") - now;
    assert!((500..=601).contains(&wake.num_seconds()), "{wake}");
}

#[test]
fn an_undo_leaves_the_timer_as_it_is() {
    let mut app = app_with_block(0, 60);
    let ctx = ctx();
    app.focus_tick(&ctx);
    app.act(Command::RenameTask {
        id: 800,
        title: "Write it".into(),
    })
    .unwrap();
    let steps = app.undo.len();
    app.focus_do(&ctx, FocusAction::Pause);
    assert_eq!(app.undo.len(), steps, "pausing is no undo step");
    app.do_undo(&ctx);
    assert_eq!(app.data.task(800).unwrap().title, "Write report");
    assert!(app.focus_now().paused, "still paused after the undo");
}

#[test]
fn ticking_off_elsewhere_ends_it_and_time_that_is_over_is_asked_about() {
    let mut app = app_with_block(0, 60);
    let ctx = ctx();
    app.focus_tick(&ctx);
    app.toggle_task(800);
    app.focus_tick(&ctx);
    assert_eq!(app.focus_now().state, Phase::Off);
    assert_eq!(app.focus.over, None, "a done task is not asked about");

    // the block of a running timer is cut to end now, the task still open
    let mut app = app_with_block(30, 60);
    app.focus_tick(&ctx);
    app.data.event_mut(700).unwrap().end = App::now();
    app.focus_tick(&ctx);
    assert_eq!(app.focus_now().state, Phase::Off);
    assert_eq!(
        app.focus.over.map(|o| (o.task, o.block)),
        Some((800, Some(700)))
    );
    // ticked off in another place, the question goes
    app.toggle_task(800);
    app.focus_tick(&ctx);
    assert_eq!(app.focus.over, None);
}

/// Clicks the bar's button of that name, and lets its answer be drawn.
fn click(h: &mut Harness<'static, App>, name: &str) {
    h.get_by_label(name).click();
    h.run_steps(3);
}

#[test]
fn the_bar_pauses_continues_and_ticks_off() {
    let mut app = app_with_block(0, 60);
    app.focus_tick(&ctx());
    let mut h = harness(app, 1200.0);
    assert!(!h.state().focus.below);
    click(&mut h, "Pause");
    assert!(h.state().focus_now().paused);
    assert!(h.query_by_label("Pause").is_none());
    click(&mut h, "Continue");
    assert!(!h.state().focus_now().paused);
    // a break can be skipped; work has nothing to skip
    assert!(h.query_by_label("Skip the break").is_none());
    let run = h.state_mut().data.focus.run.as_mut().unwrap();
    run.since -= chrono::Duration::seconds(run.len_s + 60);
    h.run_steps(3);
    assert_eq!(h.state().focus_now().state, Phase::Break);
    click(&mut h, "Skip the break");
    let s = h.state().focus_now();
    assert_eq!((s.state, s.round), (Phase::Work, 2));
    // the box in front of the name ticks the task off and ends the timer
    let name = h
        .get_all_by_label("Write report")
        .map(|n| n.rect())
        .min_by(|a, b| a.min.x.total_cmp(&b.min.x))
        .unwrap();
    h.hover_at(name.center());
    h.run_steps(1);
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: name.center(),
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        });
        h.run_steps(1);
    }
    h.run_steps(2);
    assert!(h.state().data.task(800).unwrap().done);
    assert_eq!(h.state().focus_now().state, Phase::Off);
    assert!(h.query_by_label("Pause").is_none(), "the bar is gone");
    // the message left in its place offers the way back
    let said = h.state().toast.as_ref().map(|t| (t.text.as_str(), t.undo));
    assert_eq!(said, Some(("Task completed", true)));
    let ctx = h.ctx.clone();
    h.state_mut().do_undo(&ctx);
    h.state_mut().focus_tick(&ctx);
    let s = h.state().focus_now();
    assert_eq!((s.state, s.task), (Phase::Work, Some(800)));
    assert_eq!(s.round, 2, "it goes on where it was");
    // an undo of something else, with the task opened again by hand since,
    // starts nothing over
    let app = h.state_mut();
    app.toggle_task(800);
    app.focus_tick(&ctx);
    app.data.prefs.focus_auto = false;
    app.toggle_task(800);
    app.act(Command::AddList { name: "Own".into() }).unwrap();
    app.do_undo(&ctx);
    app.focus_tick(&ctx);
    assert_eq!(app.focus_now().state, Phase::Off);
}

#[test]
fn one_click_in_the_bars_menu_turns_the_timer_off() {
    let mut app = app_with_block(0, 60);
    app.focus_tick(&ctx());
    let mut h = harness(app, 1200.0);
    click(&mut h, "Focus timer");
    h.get_by_label_contains("Turn off the focus timer").click();
    h.run_steps(3);
    let app = h.state_mut();
    assert!(!app.data.prefs.focus_timer);
    assert_eq!(app.focus_now().state, Phase::Off);
    // and it stays off while the block goes on
    app.focus_tick(&egui::Context::default());
    assert_eq!(app.focus_now().state, Phase::Off);
}

#[test]
fn a_narrow_header_gives_the_bar_a_row_of_its_own() {
    let mut app = app_with_block(0, 60);
    app.focus_tick(&ctx());
    let h = harness(app, 380.0);
    assert!(h.state().focus.below);
    // all of it is in the window
    for name in ["Pause", "Focus timer"] {
        let r = h.get_by_label(name).rect();
        assert!(r.min.x > 0.0 && r.max.x < 380.0, "{name}: {r:?}");
    }
}

/// The round goes on when the block gets longer, so the bar says when the
/// planned time ends; and a new start begins the round again.
#[test]
fn the_bar_shows_a_block_that_was_changed() {
    let mut app = app_with_block(0, 60);
    app.focus_tick(&ctx());
    let mut h = harness(app, 1200.0);
    let ends = |h: &Harness<'static, App>| {
        let app = h.state();
        let end = app.data.event(700).unwrap().end;
        format!("ends {}", app.data.prefs.fmt_time(end.time()))
    };
    let before = ends(&h);
    h.get_by_label_contains(&before);
    h.state_mut().data.event_mut(700).unwrap().end += chrono::Duration::minutes(45);
    h.run_steps(3);
    assert_ne!(ends(&h), before);
    h.get_by_label_contains(&ends(&h));

    let left = h.state().focus_now().left_s;
    let e = h.state_mut().data.event_mut(700).unwrap();
    e.start -= chrono::Duration::minutes(10);
    h.state_mut().focus_tick(&ctx());
    let gone = left - h.state().focus_now().left_s;
    assert!((598..=602).contains(&gone), "{gone}");
}

#[test]
fn only_what_just_happened_is_news() {
    let mut app = app_with_block(0, 120);
    let began = instant(App::now());
    let changes = app.data.focus_settle(began, true);
    let (title, _) = App::focus_news(&changes, true).expect("work began");
    assert!(title.contains("Write report"));
    let (title, body) = App::focus_news(&changes, false).unwrap();
    assert!(!format!("{title}{body}").contains("Write report"));
    let mut old = changes.clone();
    old[0].at -= chrono::Duration::minutes(10);
    assert_eq!(App::focus_news(&old, true), None, "the computer was asleep");
}

#[test]
fn the_tray_offers_what_the_timer_can_do() {
    use crate::tray::Msg;
    let mut app = app_with_block(0, 60);
    let ctx = ctx();
    app.focus_tick(&ctx);
    assert!(app.focus_from_tray(&ctx, Msg::Focus(FocusAction::Pause)));
    assert!(app.focus_now().paused);
    assert!(!app.focus_from_tray(&ctx, Msg::Open), "the window's to do");
    assert!(app.focus_from_tray(&ctx, Msg::Focus(FocusAction::Stop)));
    assert_eq!(app.focus_now().state, Phase::Off);
}

/// The buttons of its notification do what they say, for the task it was
/// about, and one pressed twice does nothing more.
#[test]
fn the_buttons_of_a_notification_act_on_its_task() {
    let ctx = ctx();
    let running = || {
        let mut app = app_with_block(0, 60);
        app.focus_tick(&ctx);
        assert_eq!(
            app.focus.noted.map(|n| (n.task, n.block)),
            Some((800, Some(700)))
        );
        app
    };
    let mut app = running();
    app.focus_pressed(&ctx, STOP);
    assert_eq!(app.focus_now().state, Phase::Off);
    assert!(!app.data.task(800).unwrap().done);

    let mut app = running();
    app.focus_pressed(&ctx, DONE);
    assert_eq!(app.focus_now().state, Phase::Off);
    assert!(app.data.task(800).unwrap().done);
    app.focus_pressed(&ctx, DONE);
    assert!(app.data.task(800).unwrap().done, "it is not opened again");

    // the block ran out, and more time is wanted
    let mut app = running();
    let end = App::now();
    app.data.event_mut(700).unwrap().end = end;
    app.focus_tick(&ctx);
    assert!(app.focus.over.is_some());
    app.focus_pressed(&ctx, MORE);
    assert!(app.focus.over.is_none());
    let blocks = app.data.events.iter().filter(|e| e.task_id == Some(800));
    assert_eq!(blocks.count(), 2);
}

/// Pausing it takes its notification back; switched off, none is shown.
#[test]
fn a_notification_holds_only_as_long_as_what_it_says() {
    let ctx = ctx();
    let mut app = app_with_block(0, 60);
    app.focus_tick(&ctx);
    app.focus_do(&ctx, FocusAction::Pause);
    app.focus_tick(&ctx);
    assert!(app.focus.noted.is_none());

    let mut app = app_with_block(0, 60);
    app.data.prefs.focus_notify = false;
    app.focus_tick(&ctx);
    assert_eq!(app.focus_now().state, Phase::Work);
    assert!(app.focus.noted.is_none());
}

#[test]
fn the_bar_keeps_the_name_while_a_moved_task_is_looked_for() {
    let mut app = app_with_block(0, 60);
    app.data.accounts.push(Account {
        id: 900,
        ..Default::default()
    });
    for id in [901, 902] {
        app.data.lists.push(TaskList {
            id,
            account: Some(900),
            ..Default::default()
        });
    }
    let t = app.data.task_mut(800).unwrap();
    (t.list, t.uid, t.href) = (901, Some("u".into()), Some("/901/u".into()));
    app.focus_tick(&ctx());
    // gone from its list, and the other one is not read yet
    let gone = katlendar_core::sync::Delta {
        full: true,
        ..Default::default()
    };
    app.data.apply_tasks(901, gone);
    assert!(app.data.task(800).is_none());
    app.focus_tick(&ctx());
    let mut h = harness(app, 1200.0);
    assert_eq!(h.state().focus_now().state, Phase::Work);
    assert!(h.query_by_label("Write report").is_some());
    click(&mut h, "Pause");
    assert!(h.state().focus_now().paused);
}
