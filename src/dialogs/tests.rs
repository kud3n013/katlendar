use super::*;
use std::path::PathBuf;

fn app_with_event() -> App {
    let mut app = App::new(Some(PathBuf::from("unused.png")));
    app.data.events.clear();
    let start = App::now();
    let calendar = app.data.first_own_calendar();
    app.data.events.push(Event {
        id: 700,
        title: "Talk".into(),
        start,
        end: start + Duration::hours(1),
        calendar,
        ..Default::default()
    });
    app
}

#[test]
fn typing_a_place_keeps_spaces_and_drops_the_old_spot() {
    let mut p = Some(Place {
        text: "Room 4".into(),
        geo: Some((52.5, 13.4)),
        ..Default::default()
    });
    // a space being typed stays, and the spot with it
    set_place_text(&mut p, "Room 4 ");
    assert_eq!(
        p,
        Some(Place {
            text: "Room 4 ".into(),
            geo: Some((52.5, 13.4)),
            ..Default::default()
        })
    );
    // another place: the spot belonged to the old one
    set_place_text(&mut p, "Room 5");
    assert_eq!(
        p,
        Some(Place {
            text: "Room 5".into(),
            geo: None,
            ..Default::default()
        })
    );
    set_place_text(&mut p, "  ");
    assert_eq!(p, None);
}

#[test]
fn an_editor_opens_on_the_name_when_blank_else_the_notes() {
    assert_eq!(first_field(true, "  "), (true, false));
    assert_eq!(first_field(true, "Talk"), (false, true));
    assert_eq!(first_field(false, ""), (false, false));
    let mut app = app_with_event();
    app.edit_event(700);
    assert!(app.editor.as_ref().unwrap().focus);
}

#[test]
fn saving_a_repeat_lays_out_copies_up_to_the_last_day() {
    let mut app = app_with_event();
    app.edit_event(700);
    let mut ed = app.editor.take().unwrap();
    let day = ed.ev.start.date();
    ed.repeat = Repeat::Weekly;
    ed.ends = Ends::On(day + Duration::weeks(3));
    ed.ev.color = Some(EVENT_COLORS[0].0);
    let ctx = egui::Context::default();
    app.finish_event_edit(
        &ctx,
        ed,
        Pressed {
            save: true,
            ..Default::default()
        },
    );
    let mut talks: Vec<_> = app
        .data
        .events
        .iter()
        .filter(|e| e.title == "Talk")
        .map(|e| (e.start.date(), e.color))
        .collect();
    talks.sort();
    let want: Vec<_> = (0..4)
        .map(|w| (day + Duration::weeks(w), Some(EVENT_COLORS[0].0)))
        .collect();
    assert_eq!(talks, want);
}

/// The Talk event repeated weekly four times; its events by date.
fn weekly_talks(app: &mut App) -> Vec<u64> {
    app.edit_event(700);
    let mut ed = app.editor.take().unwrap();
    ed.repeat = Repeat::Weekly;
    ed.ends = Ends::After(4);
    let ctx = egui::Context::default();
    app.finish_event_edit(
        &ctx,
        ed,
        Pressed {
            save: true,
            ..Default::default()
        },
    );
    let mut talks: Vec<_> = app
        .data
        .events
        .iter()
        .filter(|e| e.title == "Talk")
        .map(|e| (e.start, e.id))
        .collect();
    talks.sort();
    talks.into_iter().map(|t| t.1).collect()
}

fn rename(app: &mut App, id: u64, to: &str, scope: Option<SeriesScope>) -> bool {
    app.edit_event(id);
    let mut ed = app.editor.take().unwrap();
    ed.ev.title = to.into();
    ed.ev.start += Duration::hours(1);
    ed.ev.end += Duration::hours(2);
    let ctx = egui::Context::default();
    app.finish_event_edit(
        &ctx,
        ed,
        Pressed {
            save: true,
            ..Default::default()
        },
    );
    let Some(mut ed) = app
        .editor
        .take()
        .filter(|e| e.scope_ask == Some(ScopeFor::Save))
    else {
        return false;
    };
    ed.ev.title = to.into();
    app.finish_event_edit(
        &ctx,
        ed,
        Pressed {
            save: true,
            scope,
            ..Default::default()
        },
    );
    true
}

#[test]
fn saving_one_of_a_repeat_asks_which_events_it_is_for() {
    let mut app = app_with_event();
    let talks = weekly_talks(&mut app);
    assert_eq!(talks.len(), 4);
    let before: Vec<_> = talks
        .iter()
        .map(|id| app.data.event(*id).unwrap().clone())
        .collect();
    let title = |app: &App, id: u64| app.data.event(id).unwrap().title.clone();

    assert!(rename(&mut app, talks[1], "Only", Some(SeriesScope::This)));
    assert_eq!(
        talks.iter().map(|id| title(&app, *id)).collect::<Vec<_>>(),
        ["Talk", "Only", "Talk", "Talk"]
    );

    assert!(rename(
        &mut app,
        talks[2],
        "Later",
        Some(SeriesScope::Following)
    ));
    assert_eq!(
        talks.iter().map(|id| title(&app, *id)).collect::<Vec<_>>(),
        ["Talk", "Only", "Later", "Later"]
    );
    // the later ones moved an hour, kept their days and grew an hour
    let e = app.data.event(talks[3]).unwrap();
    assert_eq!(
        (e.start, e.end),
        (
            before[3].start + Duration::hours(1),
            before[3].end + Duration::hours(2)
        )
    );
    assert_eq!(app.data.event(talks[0]).unwrap().start, before[0].start);
    // and are a repeat of their own now
    assert!(rename(&mut app, talks[0], "Early", Some(SeriesScope::All)));
    assert_eq!(
        talks.iter().map(|id| title(&app, *id)).collect::<Vec<_>>(),
        ["Early", "Early", "Later", "Later"]
    );

    // a lone event saves without asking
    let id = app.data.new_id();
    let lone = Event {
        id,
        title: "Lone".into(),
        ..app.data.event(700).unwrap().clone()
    };
    app.data.events.push(Event {
        series: None,
        ..lone
    });
    assert!(!rename(&mut app, id, "Alone", None));
    assert_eq!(title(&app, id), "Alone");
}

#[test]
fn deleting_one_of_a_repeat_asks_which_events_go() {
    let mut app = app_with_event();
    let talks = weekly_talks(&mut app);
    let ctx = egui::Context::default();
    let delete = |app: &mut App, id: u64, scope: SeriesScope| {
        app.edit_event(id);
        let ed = app.editor.take().unwrap();
        app.finish_event_edit(
            &ctx,
            ed,
            Pressed {
                delete: true,
                ..Default::default()
            },
        );
        let ed = app.editor.take().expect("the editor stays open, asking");
        assert_eq!(ed.scope_ask, Some(ScopeFor::Delete));
        app.finish_event_edit(
            &ctx,
            ed,
            Pressed {
                delete: true,
                scope: Some(scope),
                ..Default::default()
            },
        );
    };
    let left = |app: &App| {
        talks
            .iter()
            .filter(|id| app.data.event(**id).is_some())
            .count()
    };
    delete(&mut app, talks[1], SeriesScope::This);
    assert_eq!(left(&app), 3);
    assert!(app.data.event(talks[1]).is_none());
    delete(&mut app, talks[2], SeriesScope::Following);
    assert_eq!(left(&app), 1);
    assert!(app.data.event(talks[0]).is_some());
    // the last one of a repeat goes without asking
    app.edit_event(talks[0]);
    let ed = app.editor.take().unwrap();
    app.finish_event_edit(
        &ctx,
        ed,
        Pressed {
            delete: true,
            ..Default::default()
        },
    );
    assert!(app.editor.is_none());
    assert_eq!(left(&app), 0);
}

#[test]
fn deleting_all_of_a_repeat_keeps_other_events() {
    let mut app = app_with_event();
    let talks = weekly_talks(&mut app);
    let id = app.data.new_id();
    let other = Event {
        id,
        title: "Other".into(),
        series: None,
        ..app.data.event(talks[0]).unwrap().clone()
    };
    app.data.events.push(other);
    let ctx = egui::Context::default();
    app.delete_from_series(&ctx, talks[3], SeriesScope::All);
    assert!(talks.iter().all(|t| app.data.event(*t).is_none()));
    assert!(app.data.event(id).is_some());
}

#[test]
fn a_task_made_on_the_calendar_starts_in_the_default_list() {
    let mut app = app_with_event();
    let id = app.new_list("Work");
    app.data.prefs.default_list = Some(id);
    app.open_new_task_at(App::now(), 30);
    assert_eq!(
        app.editor
            .as_ref()
            .unwrap()
            .task
            .as_ref()
            .unwrap()
            .task
            .list,
        id
    );
    app.open_create(App::now(), 30, egui::Rect::NOTHING);
    assert_eq!(app.create.as_ref().unwrap().task.list, id);
}

/// The block window drawn headless with its `kind` tab open, on a
/// block made with the default list set to a new "Work".
fn create_window(kind: CreateKind) -> egui_kittest::Harness<'static, App> {
    let mut app = app_with_event();
    let work = app.new_list("Work");
    app.data.prefs.default_list = Some(work);
    let anchor = egui::Rect::from_min_size(egui::pos2(300.0, 200.0), egui::vec2(120.0, 40.0));
    app.open_create(App::now(), 30, anchor);
    app.create.as_mut().unwrap().kind = kind;
    let mut h = egui_kittest::Harness::builder()
        .with_size(egui::vec2(1100.0, 900.0))
        .with_context_setup(|ctx| crate::fonts::apply(ctx, ""))
        .with_accessibility_check(false)
        .build_ui_state(|ui, app: &mut App| app.dlg_create(ui.ctx()), app);
    h.run_steps(3);
    h
}

/// The Event and Task tabs are siblings: the task's list sits where the
/// event's calendar does, and the colour and time rows below it line up.
#[test]
fn the_event_and_task_tabs_line_up() {
    use egui_kittest::kittest::Queryable;
    let ys = |kind, labels: [&str; 3]| -> Vec<f32> {
        let h = create_window(kind);
        labels
            .iter()
            .map(|l| h.get_by_label(l).rect().min.y)
            .collect()
    };
    let event = ys(CreateKind::Event, ["Calendar", "Colour", "Time"]);
    let task = ys(CreateKind::Task, ["List", "Colour", "Time"]);
    for (a, b) in event.iter().zip(&task) {
        assert!(
            (a - b).abs() < 1.0,
            "the tabs don't line up: {event:?} against {task:?}"
        );
    }
    assert!(
        create_window(CreateKind::Task)
            .query_by_label("Calendar")
            .is_none(),
        "a task picks its list, not a calendar"
    );
}

/// A task made on the calendar looks like its list, the default one,
/// and its block goes where task sessions go.
#[test]
fn a_task_made_on_the_calendar_takes_its_lists_colour() {
    use egui_kittest::kittest::Queryable;
    let mut h = create_window(CreateKind::Task);
    h.get_by_label("Save").click();
    h.run_steps(3);
    let app = h.state();
    let task = &app.data.tasks[0];
    assert_eq!(Some(task.list), app.data.prefs.default_list);
    let block = app
        .data
        .events
        .iter()
        .find(|e| e.task_id == Some(task.id))
        .unwrap();
    assert_eq!(block.calendar, app.data.task_calendar());
    assert_eq!(
        app.data.event_color(block),
        app.data.color_of_list(task.list)
    );
}

#[test]
fn a_drag_reaches_an_open_event_editor_and_keeps_typed_text() {
    let mut app = app_with_event();
    app.edit_event(700);
    let mut ed = app.editor.take().unwrap();
    ed.ev.notes = "typed, not saved".into();
    // the block is dragged an hour later in the main window
    let moved = app.data.event(700).unwrap().start + Duration::hours(1);
    let e = app.data.event_mut(700).unwrap();
    (e.start, e.end) = (moved, moved + Duration::hours(1));
    app.sync_event_edit(&mut ed);
    assert_eq!(ed.ev.start, moved);
    assert_eq!(ed.ev.notes, "typed, not saved");
    // a later frame with nothing new changes nothing
    ed.ev.title = "Talk prep".into();
    app.sync_event_edit(&mut ed);
    assert_eq!(ed.ev.title, "Talk prep");
}

#[test]
fn a_task_block_edits_its_whole_task() {
    let mut app = app_with_event();
    let id = app.data.new_id();
    app.data.tasks.push(Task {
        id,
        title: "Write".into(),
        ..Default::default()
    });
    app.data.events[0].task_id = Some(id);
    app.edit_event(700);
    let mut ed = app.editor.take().unwrap();
    let t = ed.task.as_mut().expect("a task block opens with its task");
    (t.task.priority, t.tags_text, t.due_text) = (1, "deep #admin".into(), "2026-12-01".into());
    ed.ev.title = "Write more".into();
    let ctx = egui::Context::default();
    app.finish_event_edit(
        &ctx,
        ed,
        Pressed {
            save: true,
            ..Default::default()
        },
    );
    let t = app.data.task(id).unwrap();
    assert_eq!((t.priority, t.title.as_str()), (1, "Write more"));
    assert_eq!(t.tags, ["deep", "admin"]);
    assert_eq!(t.due, NaiveDate::from_ymd_opt(2026, 12, 1));
}

#[test]
fn a_change_elsewhere_reaches_an_open_task_editor() {
    let mut app = app_with_event();
    let id = app.data.new_id();
    app.data.tasks.push(Task {
        id,
        title: "Write".into(),
        ..Default::default()
    });
    app.edit_task(id);
    let mut ed = app.task_editor.take().unwrap();
    ed.task.notes = "draft".into();
    let day = App::now().date();
    let t = app.data.task_mut(id).unwrap();
    (t.done, t.due) = (true, Some(day));
    app.sync_task_edit(&mut ed);
    assert!(ed.task.done);
    assert_eq!(ed.due_text, day.to_string());
    assert_eq!(ed.task.notes, "draft");
}
#[test]
fn a_read_only_event_keeps_its_fields_and_takes_side_notes() {
    let mut app = app_with_event();
    let cal = 9901;
    app.data.calendars.push(Calendar {
        id: cal,
        name: "Feed".into(),
        url: Some("https://example.org/a.ics".into()),
        visible: true,
        ..Default::default()
    });
    app.data.events[0].calendar = cal;
    app.edit_event(700);
    let mut ed = app.editor.take().unwrap();
    (ed.ev.title, ed.ev.side_notes) = ("Changed".into(), "bring slides".into());
    let ctx = egui::Context::default();
    app.finish_event_edit(
        &ctx,
        ed,
        Pressed {
            save: true,
            ..Default::default()
        },
    );
    let e = app.data.event(700).unwrap();
    assert_eq!(
        (e.title.as_str(), e.side_notes.as_str()),
        ("Talk", "bring slides")
    );
    assert!(app.editor.is_none());
}

#[test]
fn skip_keeps_the_editor_open_and_undoes() {
    let mut app = app_with_event();
    app.edit_event(700);
    let ed = app.editor.take().unwrap();
    let ctx = egui::Context::default();
    app.finish_event_edit(
        &ctx,
        ed,
        Pressed {
            skip: true,
            ..Default::default()
        },
    );
    assert!(app.data.event(700).unwrap().skipped);
    assert!(app.editor.is_some());
    app.toggle_skip(&ctx, 700);
    assert!(!app.data.event(700).unwrap().skipped);
}

#[test]
fn an_editor_knows_when_it_has_unsaved_changes() {
    let mut app = app_with_event();
    app.edit_event(700);
    let mut ed = app.editor.take().unwrap();
    assert!(!ed.changed(), "just opened");
    ed.ev.title.push('!');
    assert!(ed.changed());

    let task = Task {
        id: 5,
        title: "Read".into(),
        tags: vec!["a".into(), "b".into()],
        ..Default::default()
    };
    let mut t = crate::TaskEdit::of(&task);
    assert!(!t.changed());
    t.tags_text = "a  b ".into();
    assert!(!t.changed(), "the same tags, spaced otherwise");
    t.due_text = "2026-12-01".into();
    assert!(t.changed());

    let id = app.data.frames.first().map(|f| f.id);
    if let Some(id) = id {
        app.edit_frame(id);
        let mut f = app.frame_editor.take().unwrap();
        assert!(!f.changed(app.data.frame(id)));
        f.frame.name.push('!');
        assert!(f.changed(app.data.frame(id)));
    }
}

#[test]
fn folded_lists_stay_folded_through_the_rail() {
    let mut app = App::new(Some(PathBuf::from("unused.png")));
    let ctx = egui::Context::default();
    let mut t = 0.0;
    let frame = |app: &mut App, t: &mut f64| {
        *t += 0.05;
        let raw = egui::RawInput {
            time: Some(*t),
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1400.0, 900.0),
            )),
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw, |ui| app.ui_sidebar(ui));
        out.textures_delta.clear();
    };
    for _ in 0..5 {
        frame(&mut app, &mut t);
    }
    let keys = app.section_keys(Local::now().date_naive());
    app.collapsed.extend(keys.clone());
    let before = app.collapsed.clone();
    // folded to the rail and opened again
    for _ in 0..5 {
        frame(&mut app, &mut t);
    }
    app.run(&ctx, Cmd::ToggleTasks);
    for _ in 0..40 {
        frame(&mut app, &mut t);
    }
    app.run(&ctx, Cmd::ToggleTasks);
    for _ in 0..40 {
        frame(&mut app, &mut t);
    }
    assert_eq!(before, app.collapsed);
}
