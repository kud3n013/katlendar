use super::peek::{when_text, Act};
use super::*;
use crate::PeekOf;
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
    let at = |h: &egui_kittest::Harness<'static, App>, labels: &[&str]| -> Vec<egui::Pos2> {
        let at = |l: &&str| h.get_by_label(l).rect().min;
        labels.iter().map(at).collect()
    };
    let same = |a: Vec<egui::Pos2>, b: Vec<egui::Pos2>| {
        for (p, q) in a.iter().zip(&b) {
            assert!(
                (*p - *q).length() < 1.0,
                "the forms don't line up: {a:?} against {b:?}"
            );
        }
    };
    same(
        at(
            &create_window(CreateKind::Event),
            &["Calendar", "Colour", "Time", "Repeat"],
        ),
        at(
            &create_window(CreateKind::Task),
            &["List", "Colour", "Time", "Repeat"],
        ),
    );
    // so do the editors, down to where an event has its time
    same(
        at(&editor_with(Form::Event), &["Calendar", "Colour"]),
        at(&editor_with(Form::Task), &["List", "Colour"]),
    );
    assert!(
        create_window(CreateKind::Task)
            .query_by_label("Calendar")
            .is_none(),
        "a task picks its list, not a calendar"
    );
}

/// The forms something is made or edited in.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Form {
    NewTask,
    NewEvent,
    Task,
    Event,
    /// a task's block
    Session,
    Frame,
}

/// The fields of the editor of `form` drawn headless.
fn editor_with(form: Form) -> egui_kittest::Harness<'static, App> {
    let (mut app, tid, sid) = app_with_task();
    match form {
        Form::NewTask => return create_window(CreateKind::Task),
        Form::NewEvent => return create_window(CreateKind::Event),
        Form::Task => app.edit_task(tid),
        Form::Event => app.edit_event(700),
        Form::Session => app.edit_event(sid),
        Form::Frame => {
            let day = App::now().date();
            app.open_new_frame(day, 540, 600, 0, "Deep work".into(), None);
        }
    }
    let mut h = egui_kittest::Harness::builder()
        .with_size(egui::vec2(EDITOR_SIZE[0], 1100.0))
        .with_context_setup(|ctx| crate::fonts::apply(ctx, ""))
        .with_accessibility_check(false)
        .build_ui_state(
            |ui, app: &mut App| {
                if let Some(mut ed) = app.task_editor.take() {
                    app.task_form(ui, &mut ed);
                    app.task_editor = Some(ed);
                } else if let Some(mut ed) = app.editor.take() {
                    app.event_form(ui, &mut ed);
                    app.editor = Some(ed);
                } else if let Some(mut ed) = app.frame_editor.take() {
                    app.frame_form(ui, &mut ed, &mut None);
                    app.frame_editor = Some(ed);
                }
            },
            app,
        );
    h.run_steps(3);
    h
}

/// Every form has its fields in the one order, their names in one column.
#[test]
fn the_fields_of_every_form_come_in_one_order() {
    use egui_kittest::kittest::Queryable;
    const ORDER: [&str; 17] = [
        "List",
        "Calendar",
        "Colour",
        "Date",
        "All day",
        "Time",
        "Days",
        "Repeat",
        "Until",
        "Tags",
        "Due",
        "Priority",
        "Location",
        "Buffer",
        "Duration",
        "Earliest start",
        "Flexible",
    ];
    let event = ["Calendar", "Colour", "Date", "All day", "Time", "Repeat"];
    let task = [
        "List", "Colour", "Repeat", "Tags", "Due", "Priority", "Location",
    ];
    for (form, has) in [
        (Form::NewTask, [&task[..], &["Time"]].concat()),
        (
            Form::NewEvent,
            vec!["Calendar", "Colour", "Time", "Repeat", "Location"],
        ),
        (Form::Task, [&task[..], &["Duration", "Flexible"]].concat()),
        (Form::Event, [&event[..], &["Location", "Buffer"]].concat()),
        (
            Form::Session,
            [&event[..], &task[..], &["Duration"]].concat(),
        ),
        (
            Form::Frame,
            vec![
                "Calendar", "Colour", "Time", "Days", "Repeat", "Until", "Tags",
            ],
        ),
    ] {
        let h = editor_with(form);
        let seen: Vec<(&str, egui::Pos2)> = ORDER
            .iter()
            .filter_map(|l| Some((*l, h.query_by_label(l)?.rect().min)))
            .collect();
        for l in has {
            assert!(seen.iter().any(|s| s.0 == l), "{form:?} has no {l}");
        }
        for w in seen.windows(2) {
            let ((a, p), (b, q)) = (w[0], w[1]);
            assert!(p.y < q.y, "{form:?}: {a} should be above {b}");
            assert!((p.x - q.x).abs() < 1.0, "{form:?}: {a} and {b} not in line");
        }
    }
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

/// An app with the Talk event and a task "Report" in a new list "Work",
/// due tomorrow, with a session on the calendar.
fn app_with_task() -> (App, u64, u64) {
    let mut app = app_with_event();
    let work = app.new_list("Work");
    let tid = app.data.new_id();
    app.data.tasks.push(Task {
        id: tid,
        title: "Report".into(),
        list: work,
        due: Some(App::now().date() + Duration::days(1)),
        priority: 1,
        tags: vec!["admin".into()],
        notes: "First line\nsecond line".into(),
        place: Place::named("Library"),
        ..Default::default()
    });
    let start = App::now() + Duration::hours(3);
    let sid = app.data.new_id();
    app.data.events.push(Event {
        id: sid,
        start,
        end: start + Duration::minutes(30),
        calendar: app.data.task_calendar(),
        task_id: Some(tid),
        ..Default::default()
    });
    (app, tid, sid)
}

/// The icons of a card's rows, in order.
fn row_icons(app: &App, of: PeekOf) -> Vec<&'static str> {
    app.peek_card(of)
        .unwrap()
        .rows
        .iter()
        .map(|r| r.icon)
        .collect()
}

/// One click shows the details of an event, a task session and a task in
/// the same order: place, calendar or list, the task's facts, notes last.
#[test]
fn a_card_of_details_shows_events_and_tasks_alike() {
    let (mut app, tid, sid) = app_with_task();
    if let Some(e) = app.data.event_mut(700) {
        e.place = Place::named("Room 4");
        e.notes = "Bring slides".into();
    }
    let ev = app.peek_card(PeekOf::Event(700)).unwrap();
    assert_eq!(ev.title, "Talk");
    assert_eq!(
        row_icons(&app, PeekOf::Event(700)),
        [icons::MAP_PIN, icons::CALENDAR, icons::ALIGN_LEFT]
    );
    assert_eq!(ev.acts, [Act::Edit, Act::Duplicate, Act::Delete]);

    // a session carries its task's name, place and note, and its due date
    let session = app.peek_card(PeekOf::Event(sid)).unwrap();
    assert_eq!(session.title, "Report");
    assert_eq!(
        row_icons(&app, PeekOf::Event(sid)),
        [
            icons::MAP_PIN,
            icons::LIST_TODO,
            icons::FLAG,
            icons::GAUGE,
            icons::TAG,
            icons::ALIGN_LEFT
        ]
    );
    assert_eq!(session.acts, [Act::Edit, Act::Unschedule, Act::DeleteTask]);

    // a task's card leads with its due date, and tells when it is planned
    let task = app.peek_card(PeekOf::Task(tid)).unwrap();
    assert!(task.when.starts_with("Due "), "{}", task.when);
    assert_eq!(
        row_icons(&app, PeekOf::Task(tid)),
        [
            icons::MAP_PIN,
            icons::LIST_TODO,
            icons::CALENDAR_CHECK,
            icons::GAUGE,
            icons::TAG,
            icons::ALIGN_LEFT
        ]
    );
    assert_eq!(task.acts, [Act::Edit, Act::DeleteTask]);

    // gone, the card closes
    app.data.tasks.clear();
    assert!(app.peek_card(PeekOf::Task(tid)).is_none());
}

#[test]
fn an_event_card_says_when_in_one_line() {
    let p = Prefs::default();
    let day = NaiveDate::from_ymd_opt(2026, 12, 19).unwrap();
    let at = |h, m| day.and_hms_opt(h, m, 0).unwrap();
    let mut e = Event {
        start: at(11, 30),
        end: at(16, 0),
        ..Default::default()
    };
    assert_eq!(when_text(&e, &p, day), "Sat, Dec 19, 11:30 – 16:00");
    // another year shows it
    assert_eq!(
        when_text(&e, &p, day + Duration::days(30)),
        "Sat, Dec 19, 2026, 11:30 – 16:00"
    );
    e.end = at(23, 0) + Duration::hours(2);
    assert_eq!(
        when_text(&e, &p, day),
        "Sat, Dec 19, 11:30 – Sun, Dec 20, 01:00"
    );
    // all day, to the midnight after its last day
    e.all_day = true;
    e.start = midnight(day);
    e.end = midnight(day) + Duration::days(1);
    assert_eq!(when_text(&e, &p, day), "Sat, Dec 19");
    e.end = midnight(day) + Duration::days(3);
    assert_eq!(when_text(&e, &p, day), "Sat, Dec 19 – Mon, Dec 21");
}

/// One click opens the card and selects; two open the editor, which
/// closes it. Duplicate opens a new event that copies it.
#[test]
fn a_click_peeks_and_the_editor_takes_over() {
    let (mut app, tid, _) = app_with_task();
    let r = egui::Rect::from_min_size(egui::pos2(300.0, 200.0), egui::vec2(120.0, 40.0));
    app.peek_event(700, r);
    assert_eq!(app.selected, Some(700));
    assert_eq!(app.peek.as_ref().map(|p| p.of), Some(PeekOf::Event(700)));
    app.edit_event_at(700, Some(r));
    assert!(app.peek.is_none());

    app.editor = None;
    app.peek_task(tid, r);
    app.edit_task(tid);
    assert!(app.peek.is_none() && app.task_editor.is_some());

    app.peek_event(700, r);
    app.duplicate_event(700, Some(r));
    let ed = app.editor.as_ref().unwrap();
    assert!(ed.is_new && ed.ev.id != 700 && ed.ev.title == "Talk");
    assert!(app.peek.is_none());
}

/// The card drawn headless for `of`, beside a block at the same place.
fn peek_window(app: App, of: PeekOf) -> egui_kittest::Harness<'static, App> {
    let mut app = app;
    let r = egui::Rect::from_min_size(egui::pos2(300.0, 200.0), egui::vec2(120.0, 40.0));
    match of {
        PeekOf::Event(id) => app.peek_event(id, r),
        PeekOf::Task(id) => app.peek_task(id, r),
    }
    let mut h = egui_kittest::Harness::builder()
        .with_size(egui::vec2(1100.0, 900.0))
        .with_context_setup(|ctx| crate::fonts::apply(ctx, ""))
        .with_accessibility_check(false)
        .build_ui_state(|ui, app: &mut App| app.dlg_peek(ui.ctx()), app);
    h.run_steps(3);
    h
}

/// The event's and the task's cards are siblings: the title, its time and
/// the calendar or list row sit at the same heights.
#[test]
fn the_event_and_task_cards_line_up() {
    use egui_kittest::kittest::Queryable;
    let (mut app, tid, _) = app_with_task();
    // both cards with a place and a note, the task with nothing else
    let cal = app.data.event(700).unwrap().calendar;
    let cal_name = app.data.calendar(cal).unwrap().name.clone();
    if let Some(e) = app.data.event_mut(700) {
        e.place = Place::named("Room 4");
        e.notes = "Bring slides".into();
    }
    app.data.events.retain(|e| e.task_id.is_none());
    if let Some(t) = app.data.task_mut(tid) {
        (t.priority, t.tags) = (0, vec![]);
    }
    let when = app.peek_card(PeekOf::Event(700)).unwrap().when;
    let due = app.peek_card(PeekOf::Task(tid)).unwrap().when;
    let ys = |of, labels: [&str; 4]| -> Vec<f32> {
        let h = peek_window(app_clone(&app), of);
        assert!(h.state().peek.is_some(), "the card stays open");
        labels
            .iter()
            .map(|l| h.get_by_label(l).rect().min.y)
            .collect()
    };
    let event = ys(PeekOf::Event(700), ["Talk", &when, "Room 4", &cal_name]);
    let task = ys(PeekOf::Task(tid), ["Report", &due, "Library", "Work"]);
    for (a, b) in event.iter().zip(&task) {
        assert!(
            (a - b).abs() < 1.0,
            "the cards don't line up: {event:?} against {task:?}"
        );
    }
}

fn app_clone(app: &App) -> App {
    let mut copy = App::new(Some(PathBuf::from("unused.png")));
    copy.data = app.data.clone();
    copy
}

/// The task editor's fields drawn headless, editing a task with `notes`.
fn task_form_with(notes: &str) -> egui_kittest::Harness<'static, App> {
    let mut app = app_with_event();
    let id = app.data.new_id();
    app.data.tasks.push(Task {
        id,
        title: "Pack".into(),
        notes: notes.into(),
        ..Default::default()
    });
    app.edit_task(id);
    let mut h = egui_kittest::Harness::builder()
        .with_size(egui::vec2(500.0, 900.0))
        .with_context_setup(|ctx| crate::fonts::apply(ctx, ""))
        .with_accessibility_check(false)
        .build_ui_state(
            |ui, app: &mut App| {
                let mut ed = app.task_editor.take().unwrap();
                app.task_form(ui, &mut ed);
                app.task_editor = Some(ed);
            },
            app,
        );
    h.run_steps(3);
    h
}

fn press_at(h: &mut egui_kittest::Harness<'static, App>, at: egui::Pos2, pressed: bool) {
    h.input_mut().events.push(egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    });
    h.run();
}

fn click_at(h: &mut egui_kittest::Harness<'static, App>, at: egui::Pos2) {
    h.input_mut().events.push(egui::Event::PointerMoved(at));
    h.run();
    press_at(h, at, true);
    press_at(h, at, false);
    h.run_steps(2);
}

/// In the editor a checklist item's box ticks it, a drag moves it, and a
/// click on its words opens the notes to type in.
#[test]
fn the_editors_checklist_ticks_drags_and_opens() {
    use egui_kittest::kittest::Queryable;
    const NOTES: &str = "- [ ] one\n- [ ] two\n- [ ] three";
    let notes = |h: &egui_kittest::Harness<'static, App>| {
        h.state().task_editor.as_ref().unwrap().task.notes.clone()
    };
    let mut h = task_form_with(NOTES);
    let two = h.get_by_label("two").rect();
    click_at(&mut h, pos2(two.left() - 12.5, two.center().y));
    assert_eq!(notes(&h), "- [ ] one\n- [x] two\n- [ ] three");

    let mut h = task_form_with(NOTES);
    let (one, three) = (h.get_by_label("one").rect(), h.get_by_label("three").rect());
    let (from, to) = (
        one.center(),
        pos2(one.center().x + 10.0, three.bottom() + 2.0),
    );
    h.input_mut().events.push(egui::Event::PointerMoved(from));
    h.run();
    press_at(&mut h, from, true);
    for i in 1..=8 {
        let at = from + (to - from) * (i as f32 / 8.0);
        h.input_mut().events.push(egui::Event::PointerMoved(at));
        h.run();
    }
    press_at(&mut h, to, false);
    h.run_steps(2);
    assert_eq!(notes(&h), "- [ ] two\n- [ ] three\n- [ ] one");

    let mut h = task_form_with(NOTES);
    let two = h.get_by_label("two").rect().center();
    click_at(&mut h, two);
    assert!(
        h.query_by_label("two").is_none(),
        "the text field took its place"
    );
    assert_eq!(notes(&h), NOTES);
}

/// Presses a key, with the modifiers held.
fn key(h: &mut egui_kittest::Harness<'static, App>, key: egui::Key, modifiers: egui::Modifiers) {
    for pressed in [true, false] {
        h.input_mut().events.push(egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        });
    }
    h.step();
    h.run_steps(2);
}

/// Subtasks of subtasks in the editor: a drag to the side sets the level,
/// an arrow folds one, and Tab sets the level of a line being typed.
#[test]
fn the_editors_checklist_nests() {
    use egui_kittest::kittest::Queryable;
    let notes = |h: &egui_kittest::Harness<'static, App>| {
        h.state().task_editor.as_ref().unwrap().task.notes.clone()
    };
    let mut h = task_form_with("- [ ] one\n- [ ] two\n- [ ] three");
    let (from, two) = (
        h.get_by_label("three").rect().center(),
        h.get_by_label("two").rect(),
    );
    let to = pos2(from.x + 25.0, two.bottom() + 1.0);
    h.input_mut().events.push(egui::Event::PointerMoved(from));
    h.run();
    press_at(&mut h, from, true);
    for i in 1..=8 {
        let at = from + (to - from) * (i as f32 / 8.0);
        h.input_mut().events.push(egui::Event::PointerMoved(at));
        h.run();
    }
    press_at(&mut h, to, false);
    h.run_steps(2);
    assert_eq!(notes(&h), "- [ ] one\n- [ ] two\n  - [ ] three");
    // the one over it shows how much of it is done, and folds it away
    let count = h.get_by_label("0/1").rect();
    let two = h.get_by_label("two").rect();
    assert!((count.center().y - two.center().y).abs() < 4.0);
    click_at(&mut h, pos2(two.left() - 26.0, two.center().y));
    assert!(h.query_by_label("three").is_none());
    assert!(h.query_by_label("0/1").is_some());

    // typed as text: the cursor is at the end, on the last item
    let mut h = task_form_with("- [ ] one\n- [ ] two");
    let two = h.get_by_label("two").rect().center();
    click_at(&mut h, two);
    key(&mut h, egui::Key::Tab, Default::default());
    assert_eq!(notes(&h), "- [ ] one\n  - [ ] two");
    h.input_mut().events.push(egui::Event::Text("!".into()));
    h.run_steps(2);
    key(&mut h, egui::Key::Tab, egui::Modifiers::SHIFT);
    assert_eq!(notes(&h), "- [ ] one\n- [ ] two!");
}

/// The foot of an editor window, asking about unsaved changes or `scope`.
fn foot(asking: bool, scope: Option<ScopeFor>) -> egui_kittest::Harness<'static, Pressed> {
    let offer = Offer {
        delete: true,
        skip: None,
        scope,
    };
    let mut h = egui_kittest::Harness::builder()
        .with_size(egui::vec2(EDITOR_SIZE[0], 120.0))
        .with_context_setup(|ctx| crate::fonts::apply(ctx, ""))
        .with_accessibility_check(false)
        .build_ui_state(
            move |ui, out: &mut Pressed| {
                ui.set_width(POPUP_W);
                *out = editor_buttons(ui, offer, asking);
            },
            Pressed::default(),
        );
    h.run();
    h
}

#[test]
fn a_question_stands_clear_of_its_buttons() {
    use egui_kittest::kittest::Queryable;
    for (asking, scope, ask, row) in [
        (
            true,
            None,
            "Discard unsaved changes?",
            &["Discard", "Keep editing", "Save"][..],
        ),
        (
            false,
            Some(ScopeFor::Delete),
            "Delete which events?",
            &["This one", "This and following", "All", "Cancel"][..],
        ),
        (
            false,
            Some(ScopeFor::Save),
            "Save changes to which events?",
            &["This one", "This and following", "All", "Cancel"][..],
        ),
    ] {
        let h = foot(asking, scope);
        let ask = h.get_by_label(ask).rect();
        let mut x = -6.0;
        let top = h.get_by_label(row[0]).rect().top();
        for b in row {
            let r = h.get_by_label(b).rect();
            assert!(r.top() >= ask.bottom(), "{b} runs into the question");
            assert!((r.top() - top).abs() < 1.0, "{b} is on another line");
            assert!(r.left() >= x + 6.0, "{b} touches the button before it");
            x = r.right();
        }
        assert!(
            x <= EDITOR_SIZE[0] - EDITOR_MARGIN,
            "the row is too wide: {x}"
        );
    }
}

#[test]
fn the_small_month_turns_and_gives_the_day_clicked() {
    use egui_kittest::kittest::Queryable;
    let look = App::new(Some(PathBuf::from("unused.png"))).pick_look();
    // no month here holds today, whenever the test runs
    let first = NaiveDate::from_ymd_opt(2001, 5, 1).unwrap();
    let mut h = egui_kittest::Harness::builder()
        .with_size(egui::vec2(260.0, 260.0))
        .with_context_setup(|ctx| crate::fonts::apply(ctx, ""))
        .with_accessibility_check(false)
        .build_ui_state(
            move |ui, got: &mut (Option<NaiveDate>, Option<NaiveDate>)| {
                let c = small_month(ui, "test", first, None, &[], look);
                got.0 = got.0.or(c.turn(first));
                got.1 = got.1.or(c.day);
            },
            (None, None),
        );
    h.run();
    h.get_by_label(icons::CHEVRON_LEFT).click();
    h.run();
    assert_eq!(h.state().0, NaiveDate::from_ymd_opt(2001, 4, 1));
    h.get_by_label("Today").click();
    h.run();
    assert_eq!(h.state().1, Some(Local::now().date_naive()));
}

/// The editors drawn in the main window, over an app with two tasks, two
/// frames and an event of its own; the first task's name is being changed.
fn editing_a_task(own_windows: bool) -> (egui_kittest::Harness<'static, App>, [u64; 2]) {
    let (mut app, first, _) = app_with_task();
    let second = app.data.new_id();
    app.data.tasks.push(Task {
        id: second,
        title: "Second".into(),
        ..Default::default()
    });
    app.own_windows = own_windows;
    app.edit_task(first);
    app.task_editor.as_mut().unwrap().task.title = "Changed".into();
    let h = egui_kittest::Harness::builder()
        .with_size(egui::vec2(1100.0, 900.0))
        .with_context_setup(|ctx| crate::fonts::apply(ctx, ""))
        .with_accessibility_check(false)
        .build_ui_state(|ui, app: &mut App| app.ui_dialogs(ui.ctx()), app);
    (h, [first, second])
}

#[test]
fn opening_another_task_asks_about_unsaved_changes() {
    use egui_kittest::kittest::Queryable;
    for (button, open, title) in [
        ("Discard", 1, "Read"),
        ("Save", 1, "Changed"),
        ("Keep editing", 0, "Read"),
    ] {
        let (mut h, ids) = editing_a_task(false);
        let old = h.state().data.task(ids[0]).unwrap().title.clone();
        h.run_steps(3);
        h.state_mut().edit_task(ids[1]);
        h.run_steps(3);
        let ed = h.state().task_editor.as_ref().unwrap();
        assert_eq!((ed.task.id, ed.task.title.as_str()), (ids[0], "Changed"));
        assert!(h.query_by_label("Discard unsaved changes?").is_some());

        h.get_by_label(button).click();
        h.run_steps(3);
        let app = h.state();
        assert_eq!(
            app.task_editor.as_ref().unwrap().task.id,
            ids[open],
            "{button}"
        );
        let want = if title == "Read" { old.as_str() } else { title };
        assert_eq!(app.data.task(ids[0]).unwrap().title, want, "{button}");
        assert!(app.waiting.is_empty() && app.asking.is_empty(), "{button}");
        assert!(h.query_by_label("Discard unsaved changes?").is_none());
    }
}

/// Another program asks to see an event or a task: the editors a person
/// opens come up, and nothing being typed is lost.
#[test]
fn showing_an_item_opens_its_editor_and_loses_nothing() {
    use crate::ipc::Shown;
    use katlendar_core::reminders::About;
    let (mut h, ids) = editing_a_task(true);
    let app = h.state_mut();
    app.editor = None;
    assert_eq!(app.show_item(About::Event(u64::MAX)), Shown::NotFound);
    assert_eq!(app.show_item(About::Task(u64::MAX)), Shown::NotFound);

    // an event a month on: the calendar turns to it
    let day = App::now().date() + Duration::days(31);
    let e = app.data.event_mut(700).unwrap();
    (e.start, e.end) = (midnight(day), midnight(day) + Duration::hours(1));
    assert_eq!(app.show_item(About::Event(700)), Shown::Opened);
    assert_eq!(app.editor.as_ref().unwrap().ev.id, 700);
    assert!(app.visible_days().contains(&day));

    // a task whose editor is open stays as it was typed; another one asks
    assert_eq!(app.show_item(About::Task(ids[0])), Shown::Opened);
    assert_eq!(app.task_editor.as_ref().unwrap().task.title, "Changed");
    assert_eq!(app.show_item(About::Task(ids[1])), Shown::Asking);
    assert_eq!(app.task_editor.as_ref().unwrap().task.title, "Changed");
    app.task_editor = None;
    app.open_waiting();
    assert_eq!(app.task_editor.as_ref().unwrap().task.id, ids[1]);

    // an event being changed asks as well
    app.editor.as_mut().unwrap().ev.title = "Changed".into();
    let other = app.data.events.iter().find(|e| e.id != 700).unwrap().id;
    assert_eq!(app.show_item(About::Event(other)), Shown::Asking);
    assert_eq!(app.editor.as_ref().unwrap().ev.title, "Changed");

    // a new block being filled in stays, for an event and a task alike
    (app.editor, app.task_editor) = (None, None);
    app.waiting.clear();
    app.open_create(App::now(), 30, egui::Rect::ZERO);
    app.create.as_mut().unwrap().ev.title = "Half typed".into();
    for item in [About::Event(700), About::Task(ids[0])] {
        assert_eq!(app.show_item(item), Shown::Busy);
        assert_eq!(app.create.as_ref().unwrap().ev.title, "Half typed");
        assert!(app.editor.is_none() && app.task_editor.is_none());
    }
}

/// An event that can't be changed opens to be read, as from its card.
#[test]
fn showing_a_read_only_event_opens_it() {
    use crate::ipc::Shown;
    use katlendar_core::reminders::About;
    let (mut app, _, _) = app_with_task();
    let cal = app.data.event(700).unwrap().calendar;
    app.data.calendar_mut(cal).unwrap().url = Some("https://example.org/a.ics".into());
    assert!(app.data.locked(app.data.event(700).unwrap()).is_some());
    assert_eq!(app.show_item(About::Event(700)), Shown::Opened);
    assert_eq!(app.editor.as_ref().unwrap().ev.id, 700);
}

#[test]
fn opening_the_same_task_again_keeps_what_was_typed() {
    let (mut h, ids) = editing_a_task(false);
    h.run_steps(3);
    let app = h.state_mut();
    app.edit_task(ids[0]);
    assert_eq!(app.task_editor.as_ref().unwrap().task.title, "Changed");
    assert!(app.waiting.is_empty() && app.asking.is_empty());
}

#[test]
fn an_unchanged_editor_gives_way_at_once() {
    let (mut h, ids) = editing_a_task(false);
    let app = h.state_mut();
    app.task_editor = app.data.task(ids[0]).map(crate::TaskEdit::of);
    app.edit_task(ids[1]);
    assert_eq!(app.task_editor.as_ref().unwrap().task.id, ids[1]);
}

#[test]
fn every_way_to_open_an_event_or_a_frame_asks_first() {
    use crate::Editor;
    let day = chrono::NaiveDate::from_ymd_opt(2026, 11, 11).unwrap();
    let at = day.and_hms_opt(9, 0, 0).unwrap();
    let rect = egui::Rect::from_min_size(egui::pos2(9.0, 9.0), egui::vec2(9.0, 9.0));
    let events: [fn(&mut App, chrono::NaiveDateTime); 3] = [
        |app, at| app.open_new_event(at, 60, false),
        |app, at| app.open_new_task_at(at, 60),
        |app, _| app.duplicate_event(700, None),
    ];
    for open in events {
        let mut app = app_with_event();
        app.edit_event(700);
        app.editor.as_mut().unwrap().ev.title = "Changed".into();
        open(&mut app, at);
        assert_eq!(app.editor.as_ref().unwrap().ev.title, "Changed");
        assert!(app.asking.contains(&Editor::Event) && app.waiting.len() == 1);
    }

    let mut app = app_with_event();
    app.open_new_frame(day, 540, 600, 0, "Deep work".into(), None);
    let kept = app.frame_editor.as_ref().unwrap().frame.id;
    // a block turned into a frame must not land on the frame being edited
    let block = Some((app.data.event(700).unwrap().clone(), rect));
    app.open_new_frame(day, 660, 720, 0, "Drawn".into(), block);
    let ed = app.frame_editor.as_ref().unwrap();
    assert!(ed.frame.id == kept && ed.from_block.is_none());
    assert!(app.asking.contains(&Editor::Frame));
}

/// Inside the main window a frame takes the event editor's place, and a
/// click on the calendar closes that editor: both ask.
#[test]
fn an_event_edited_in_the_main_window_is_not_lost() {
    use crate::Editor;
    let day = chrono::NaiveDate::from_ymd_opt(2026, 11, 11).unwrap();
    let mut app = app_with_event();
    app.own_windows = false;
    app.edit_event(700);
    app.editor.as_mut().unwrap().ev.title = "Changed".into();
    app.close_inline_editor();
    assert!(app.editor.is_some() && app.asking.remove(&Editor::Event));

    app.open_new_frame(day, 540, 600, 0, String::new(), None);
    assert!(app.editor.is_some() && app.frame_editor.is_none());
    // discarded
    app.asking.clear();
    app.editor = None;
    app.open_waiting();
    assert!(app.frame_editor.is_some());

    app.frame_editor = None;
    app.open_new_task_at(day.and_hms_opt(9, 0, 0).unwrap(), 60);
    assert!(app.editor.is_some(), "a new task opens there too");
}

/// Saving one of a repeat's events asks which ones before the other opens.
#[test]
fn what_waits_stays_through_the_question_of_which_events() {
    use egui_kittest::kittest::Queryable;
    let mut app = app_with_event();
    let ids = weekly_talks(&mut app);
    app.own_windows = false;
    app.edit_event(ids[0]);
    app.editor.as_mut().unwrap().ev.title = "Changed".into();
    let mut h = egui_kittest::Harness::builder()
        .with_size(egui::vec2(1100.0, 900.0))
        .with_context_setup(|ctx| crate::fonts::apply(ctx, ""))
        .with_accessibility_check(false)
        .build_ui_state(|ui, app: &mut App| app.ui_dialogs(ui.ctx()), app);
    h.run_steps(3);
    h.state_mut().edit_event(ids[1]);
    h.run_steps(3);
    h.get_by_label("Save").click();
    h.run_steps(3);
    assert_eq!(h.state().editor.as_ref().unwrap().ev.id, ids[0]);
    h.get_by_label("This one").click();
    h.run_steps(3);
    let app = h.state();
    assert_eq!(app.data.event(ids[0]).unwrap().title, "Changed");
    assert_eq!(app.editor.as_ref().unwrap().ev.id, ids[1]);
    assert_eq!(app.selected, Some(ids[1]));
}

#[test]
fn deleting_a_task_that_is_not_there_says_nothing_and_keeps_the_undo() {
    let mut app = app_with_event();
    let ctx = egui::Context::default();
    app.data.tasks.push(Task {
        id: 710,
        title: "Report".into(),
        ..Default::default()
    });
    app.data.event_mut(700).unwrap().task_id = Some(710);
    app.delete_task(&ctx, 710);
    assert!(app.data.events.is_empty() && app.data.task(710).is_none());
    assert_eq!(app.toast.take().unwrap().text, "Task deleted");
    let steps = app.undo.len();
    // the window, and a request from outside
    app.delete_task(&ctx, 710);
    let r = app.act(Command::DeleteTask { id: 999_999 });
    app.tell(&ctx, &r);
    assert_eq!(r, Err(crate::api::Refusal::NotFound));
    assert!(app.toast.is_none(), "no false message");
    assert_eq!(app.undo.len(), steps, "no step that undoes nothing");
}

/// The message at the bottom of a window, over this app.
fn toast_window(app: App) -> egui_kittest::Harness<'static, App> {
    egui_kittest::Harness::builder()
        .with_size(egui::vec2(800.0, 300.0))
        .with_context_setup(|ctx| crate::fonts::apply(ctx, ""))
        .build_ui_state(|ui, app: &mut App| app.dlg_toast_public(ui.ctx()), app)
}

/// Unscheduling asks about a due date that may have come from scheduling;
/// one undo takes back the session and the answer.
#[test]
fn unscheduling_asks_about_a_due_date_of_nobodys() {
    use egui_kittest::kittest::Queryable;
    for (answer, stays) in [("Remove due date", false), ("Keep", true), ("Undo", true)] {
        let (mut app, tid, sid) = app_with_task();
        let day = app.data.event(sid).unwrap().start.date();
        app.data.task_mut(tid).unwrap().due = Some(day);
        let steps = app.undo.len();
        app.delete_event(&egui::Context::default(), sid);
        assert_eq!(app.data.task(tid).unwrap().due, Some(day), "only asked");
        let mut h = toast_window(app);
        h.run_steps(3);
        let said = format!(
            "Unscheduled, but still due {}.",
            fmt_date(day, App::now().date())
        );
        h.get_by_label(&said);
        h.get_by_label(answer).click();
        h.run_steps(3);
        let app = h.state_mut();
        assert_eq!(app.data.task(tid).unwrap().due.is_some(), stays, "{answer}");
        assert_eq!(app.data.event(sid).is_some(), answer == "Undo");
        if answer == "Undo" {
            continue;
        }
        assert!(app.toast.is_none());
        let by = app.data.task(tid).unwrap().due_by();
        assert_eq!(by, stays.then_some(DueBy::Person));
        assert_eq!(app.undo.len(), steps + 1, "one step");
        app.do_undo(&egui::Context::default());
        assert!(app.data.event(sid).is_some());
        assert_eq!(app.data.task(tid).unwrap().due, Some(day));
    }
}

/// A due date that only scheduling gave goes without a question: the
/// message says so, and its undo brings back both.
#[test]
fn unscheduling_takes_schedulings_due_date_along() {
    use egui_kittest::kittest::Queryable;
    let (mut app, tid, sid) = app_with_task();
    app.data.task_mut(tid).unwrap().due = None;
    let day = app.data.event(sid).unwrap().start.date();
    app.data.after_task_scheduled(tid, day);
    app.delete_event(&egui::Context::default(), sid);
    assert_eq!(app.data.task(tid).unwrap().due, None);
    let mut h = toast_window(app);
    h.run_steps(3);
    h.get_by_label("Session unscheduled; due date removed");
    assert!(h.query_by_label("Keep").is_none());
    h.get_by_label("Undo").click();
    h.run_steps(3);
    let app = h.state_mut();
    assert_eq!(app.data.event(sid).unwrap().task_id, Some(tid));
    assert_eq!(app.data.task(tid).unwrap().due, Some(day));
    assert_eq!(
        app.data.task(tid).unwrap().due_by(),
        Some(DueBy::Scheduling)
    );
}

/// "Move due date" and "Keep" of the question's counterpart.
#[test]
fn an_answer_to_scheduled_after_its_due_date_says_whose_it_is() {
    use egui_kittest::kittest::Queryable;
    for (answer, by) in [
        ("Move due date", DueBy::Scheduling),
        ("Keep", DueBy::Person),
    ] {
        let (mut app, tid, sid) = app_with_task();
        let day = app.data.event(sid).unwrap().start.date();
        app.data.task_mut(tid).unwrap().due = None;
        app.data.after_task_scheduled(tid, day);
        let later = day + Duration::days(2);
        app.snapshot();
        app.after_task_scheduled(&egui::Context::default(), tid, later);
        app.commit();
        let mut h = toast_window(app);
        h.run_steps(3);
        let today = App::now().date();
        h.get_by_label(&format!(
            "Scheduled for {}. Due {}.",
            fmt_date(later, today),
            fmt_date(day, today)
        ));
        h.get_by_label(answer).click();
        h.run_steps(3);
        let t = h.state().data.task(tid).unwrap();
        let moved = by == DueBy::Scheduling;
        assert_eq!(t.due, Some(if moved { later } else { day }));
        assert_eq!(t.due_by(), Some(by), "{answer}");
    }
}

#[test]
fn a_due_question_waits_under_pointer_or_keyboard() {
    use egui_kittest::kittest::Queryable;
    for keyboard in [false, true] {
        let (mut app, tid, sid) = app_with_task();
        let day = app.data.event(sid).unwrap().start.date();
        app.data.task_mut(tid).unwrap().due = Some(day);
        app.delete_event(&egui::Context::default(), sid);
        let mut h = toast_window(app);
        h.run_steps(3);
        let keep = h.get_by_label("Keep");
        if keyboard {
            keep.focus();
        } else {
            keep.hover();
        }
        h.run_steps(50);
        assert!(h.state().toast.is_some());
        h.get_by_label("Keep").click();
        h.run_steps(3);
        assert!(h.state().toast.is_none());
        assert_eq!(h.state().data.task(tid).unwrap().due, Some(day));
    }
}

/// The arrows choose a row of the command bar, Enter takes it, and the
/// calendar turns to the day and the hour of an event.
#[test]
fn the_command_bar_takes_the_marked_row() {
    use egui_kittest::kittest::Queryable;
    let mut app = app_with_event();
    let noon = App::now().date().and_hms_opt(12, 0, 0).unwrap();
    app.data.events.clear();
    for (id, days) in [(700, -40), (701, 9), (702, 30)] {
        app.data.events.push(Event {
            id,
            title: format!("Talk {id}"),
            start: noon + Duration::days(days),
            end: noon + Duration::days(days) + Duration::hours(1),
            calendar: app.data.first_own_calendar(),
            ..Default::default()
        });
    }
    app.scroll_to = None;
    app.command_bar = Some("talk".into());
    app.command_focus = true;
    let mut h = egui_kittest::Harness::builder()
        .with_size(egui::vec2(1100.0, 900.0))
        .with_context_setup(|ctx| crate::fonts::apply(ctx, ""))
        .with_accessibility_check(false)
        .build_ui_state(|ui, app: &mut App| app.ui_dialogs(ui.ctx()), app);
    h.run_steps(3);
    // the next one is on top, the past one last; the mark stops at the ends
    h.key_press(egui::Key::ArrowUp);
    h.run_steps(2);
    assert_eq!(h.state().command_mark, 0);
    for _ in 0..2 {
        h.key_press(egui::Key::ArrowDown);
        h.run_steps(2);
    }
    assert_eq!(h.state().command_mark, 2);
    h.key_press(egui::Key::ArrowUp);
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    let app = h.state_mut();
    assert!(app.command_bar.is_none());
    assert_eq!(app.selected, Some(702));
    assert!(app
        .visible_days()
        .contains(&(noon.date() + Duration::days(30))));
    assert!(app.scroll_to.is_some_and(|y| y > 0.0));
    // typing something else starts at the top again, and nothing is said so
    app.command_bar = Some("zzz".into());
    app.command_mark = 3;
    app.command_focus = true;
    h.run_steps(3);
    h.get_by_label("Nothing found for “zzz”");
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    assert!(h.state().command_bar.is_some());
}

/// The new block window drops nothing typed without asking; untouched, it
/// closes at once.
#[test]
fn the_new_block_window_asks_before_it_drops_words() {
    use egui_kittest::kittest::Queryable;
    let mut h = create_window(CreateKind::Task);
    assert!(h.state_mut().leave_block_window());
    assert!(h.state().create.is_none());
    let mut h = create_window(CreateKind::Task);
    h.state_mut().create.as_mut().unwrap().ev.title = "Prepare the talk".into();
    assert!(!h.state_mut().leave_block_window());
    h.run_steps(3);
    h.get_by_label("Discard unsaved changes?");
    h.get_by_label("Keep editing").click();
    h.run_steps(3);
    assert!(h.query_by_label("Discard unsaved changes?").is_none());
    // another block opens nothing while it asks
    h.state_mut().peek_event(700, egui::Rect::NOTHING);
    h.state_mut().edit_event(700);
    h.run_steps(3);
    assert!(h.state().peek.is_none() && h.state().editor.is_none());
    h.get_by_label("Discard").click();
    h.run_steps(3);
    assert!(h.state().create.is_none());
    assert_eq!(h.state().data.events.len(), 1);
}

/// The message after planning names a late task, and Show selects its block;
/// the message and its Undo stay.
#[test]
fn show_selects_the_late_task() {
    use egui_kittest::kittest::Queryable;
    let mut app = app_with_event();
    let start = App::now() + Duration::days(20);
    app.data.event_mut(700).unwrap().start = start;
    let outcome = crate::api::Outcome::Planned {
        made: 2,
        left: 0,
        moved: 0,
        late: 1,
        first_late: Some(crate::model::LateTask {
            task: 1,
            event: 700,
            title: "Report".into(),
            due: App::now().date(),
            start,
            today: App::now().date(),
        }),
        more_late: 0,
    };
    let mut h = egui_kittest::Harness::builder()
        .with_size(egui::vec2(1100.0, 900.0))
        .with_context_setup(|ctx| crate::fonts::apply(ctx, ""))
        .with_accessibility_check(false)
        .build_ui_state(|ui, app: &mut App| app.dlg_toast(ui.ctx()), app);
    let ctx = h.ctx.clone();
    h.state_mut().tell(&ctx, &Ok(outcome));
    h.run_steps(20);
    h.get_by_label("Show").click();
    h.run_steps(3);
    assert_eq!(h.state().selected, Some(700));
    assert!(h.state().visible_days().contains(&start.date()));
    h.get_by_label("Undo");
}
