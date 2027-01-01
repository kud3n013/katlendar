//! One frame of the window: styling, input, the panels and views in order,
//! and the screenshot mode.

use crate::model::*;
use crate::*;
use chrono::Duration;
use eframe::egui;

impl App {
    /// Folds the task panel when the days beside it get too narrow to read,
    /// and brings it back when there is room again. Decided anew only when
    /// the window or the view changes, so a panel opened by hand stays.
    pub fn fold_for_room(&mut self, width: f32) {
        let days = match self.view {
            View::Days(n) => (n as usize).min(7),
            View::Agenda => 1,
            _ => 7,
        };
        let now = Some((width.round() as i32, days));
        if self.compact.is_some() || self.room_for == now {
            return;
        }
        self.room_for = now;
        let prefs = &mut self.data.prefs;
        let tight = width - prefs.sidebar_w - GUTTER_W < days as f32 * DAY_MIN_W;
        if tight && prefs.sidebar_open {
            (prefs.sidebar_open, self.panel_folded) = (false, true);
        } else if !tight && self.panel_folded {
            (prefs.sidebar_open, self.panel_folded) = (true, false);
        }
    }

    pub fn screenshot(&mut self, ctx: &egui::Context) {
        let Some(path) = self.shot.clone() else {
            return;
        };
        self.frames += 1;
        ctx.request_repaint();
        // a map in the picture waits for its tiles, for at most about ten seconds
        static WAITED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        if self.frames == 120
            && crate::maps::busy()
            && WAITED.fetch_add(1, std::sync::atomic::Ordering::Relaxed) < 600
        {
            self.frames -= 1;
        }
        // for screenshots: step this many periods just before the picture,
        // to catch the slide half way
        if self.frames == 104 {
            if let Some(n) = testaid::get().nav {
                self.step(n);
            }
            if let Some(n) = testaid::get().nav_days {
                self.anchor += Duration::days(n);
            }
        }
        if self.shot.is_some() && self.frames == 20 {
            if let Some(n) = testaid::get().days {
                self.view = View::Days(n as _);
            }
            match testaid::get().view.as_deref() {
                Some("agenda") => self.view = View::Agenda,
                Some("week") => self.view = View::Week,
                Some("2weeks") => self.view = View::TwoWeeks,
                Some("month") => self.view = View::Month,
                _ => {}
            }
        }
        // the picture arrives later, from the renderer, so it is passed back here
        static PICTURE: std::sync::Mutex<Option<std::sync::Arc<egui::ColorImage>>> =
            std::sync::Mutex::new(None);
        if self.frames == 120 {
            let c = ctx.clone();
            ctx.request_screenshot(move |img| {
                *PICTURE.lock().unwrap_or_else(|e| e.into_inner()) = Some(img);
                c.request_repaint();
            });
        }
        let img = PICTURE.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(img) = img {
            if let Some(dir) = path.parent() {
                if !dir.as_os_str().is_empty() {
                    let _ = std::fs::create_dir_all(dir);
                }
            }
            let ok = image::save_buffer(
                &path,
                img.as_raw(),
                img.size[0] as u32,
                img.size[1] as u32,
                image::ColorType::Rgba8,
            );
            match ok {
                Ok(()) => std::process::exit(0),
                Err(e) => {
                    eprintln!("could not save the picture: {e}");
                    std::process::exit(1);
                }
            }
        }
        if self.frames > 1200 {
            eprintln!("no picture arrived");
            std::process::exit(1);
        }
    }
}

impl eframe::App for App {
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        // keeps the view, the scroll and the panel for next time
        self.save();
    }

    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        if let Some((_, pos)) = self.shot.as_ref().and(testaid::get().drag.as_ref()) {
            raw_input.events.push(egui::Event::PointerMoved(*pos));
        }
        if self.shot.is_some() && self.frames == 60 {
            if let Some(text) = testaid::get().type_text.clone() {
                raw_input.events.push(egui::Event::Text(text));
            }
        }
    }

    /// What runs whether or not the window is drawn: eframe calls this
    /// before each frame, and on its own while the window is hidden (another
    /// workspace, minimised, covered) once something asked for a repaint.
    /// A CLI or MCP request asks for one, so it is answered either way.
    /// Nothing here may draw.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        #[cfg(not(any(windows, target_os = "macos")))]
        if let Some(Some(token)) = &self.come_forward {
            crate::activate::activate(_frame, token);
        }
        self.tray_frame(ctx);
        // a picture shows the timer only when asked to (KATLENDAR_FOCUS)
        if self.shot.is_none() {
            self.focus_tick(ctx);
        }
        self.poll_ipc(ctx);
        self.sync_local_api();
        self.poll_sync(ctx);
        self.poll_reminders(ctx);
        self.raise_for_reminder(ctx);
        self.auto_update_check(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = &ui.ctx().clone();
        motion::ANIMATE.store(
            self.data.prefs.animations,
            std::sync::atomic::Ordering::Relaxed,
        );
        ctx.set_theme(match self.data.prefs.theme {
            Theme::System => egui::ThemePreference::System,
            Theme::Light => egui::ThemePreference::Light,
            Theme::Dark => egui::ThemePreference::Dark,
        });
        // the font and the size of everything follow the settings
        let want = (
            self.data.prefs.font.clone(),
            self.data.prefs.ui_scale.clamp(0.8, 2.0),
        );
        if self.font_applied.as_ref() != Some(&want) {
            if self.font_applied.as_ref().map(|a| &a.0) != Some(&want.0) {
                fonts::apply(ctx, &want.0);
            }
            ctx.set_zoom_factor(want.1);
            self.font_applied = Some(want);
        }
        self.pal = Palette::new(ctx.global_style().visuals.dark_mode);
        self.pal.accent = crate::rgb(self.data.main_color());
        let (bg, raised, text) = (self.pal.bg, self.pal.raised, self.pal.text);
        let (fill, fill_hover) = (self.pal.fill, self.pal.fill_hover);
        self.pal.accent_text = theme::accent_text(self.pal.accent, self.pal.dark);
        crate::controls::set_accent(ctx, self.pal.accent);
        ctx.global_style_mut(|s| {
            s.visuals.panel_fill = bg;
            // windows, menus and popups alike
            s.visuals.window_fill = raised;
            // egui draws a scroll bar's track in this
            s.visuals.extreme_bg_color = bg;
            s.visuals.override_text_color = Some(text);
            s.visuals.weak_text_color = Some(self.pal.muted);
            s.visuals.selection.bg_fill = self.pal.accent;
            s.visuals.selection.stroke.color = theme::on(self.pal.accent);
            s.spacing.item_spacing = egui::vec2(theme::space::ITEM, theme::space::SNUG);
            s.spacing.button_padding = egui::vec2(theme::space::ITEM, theme::space::TIGHT);
            s.animation_time = motion::NORMAL.secs();
            // controls get the control corner, what floats above the page the popup corner
            let cr = egui::CornerRadius::same(theme::radius::CONTROL as u8);
            let popup = egui::CornerRadius::same(theme::radius::POPUP as u8);
            s.visuals.window_corner_radius = popup;
            s.visuals.menu_corner_radius = popup;
            for w in [
                &mut s.visuals.widgets.noninteractive,
                &mut s.visuals.widgets.inactive,
                &mut s.visuals.widgets.hovered,
                &mut s.visuals.widgets.active,
                &mut s.visuals.widgets.open,
            ] {
                w.corner_radius = cr;
            }
            // buttons and combos sit on a quiet fill that darkens on hover,
            // with no edge; fields and checkboxes get theirs from
            // controls::FocusRing
            let w = &mut s.visuals.widgets;
            w.inactive.weak_bg_fill = fill;
            w.hovered.weak_bg_fill = fill_hover;
            w.active.weak_bg_fill = crate::mix(fill_hover, text, 0.06);
            w.open.weak_bg_fill = fill_hover;
            w.hovered.bg_stroke = egui::Stroke::NONE;
            w.active.bg_stroke = egui::Stroke::NONE;
            w.hovered.expansion = 0.0;
            w.active.expansion = 0.0;
            s.visuals.text_edit_bg_color = Some(fill);
        });

        if let Some(page) = &testaid::get().show_settings {
            // the settings fill the main window, so a picture can be taken
            use settings::Page;
            let aid = testaid::get();
            self.settings_page = match page.as_str() {
                "calendars" => Page::Calendars,
                "active" => Page::ActiveCalendars,
                "shortcuts" => Page::Shortcuts,
                "planner" => Page::Planner,
                "focus" => Page::Focus,
                "frames" => Page::Frames,
                "notifications" => Page::Notifications,
                "lists" => Page::Lists,
                "tags" => Page::Tags,
                "colours" | "colors" => Page::Colors,
                "appearance" => Page::Appearance,
                "info" => Page::Info,
                "maps" => Page::Maps,
                "mcp" => Page::Mcp,
                "quick" | "quickadd" => Page::QuickAdd,
                _ => Page::General,
            };
            if let Some(q) = &aid.settings_query {
                self.settings_query = q.clone();
            }
            if let Some(q) = &aid.shortcut_query {
                self.shortcut_query = q.clone();
            }
            if let Some(what) = &aid.ask_remove {
                self.confirm_remove = Some(if what == "feed" { 940 } else { 900 });
            }
            if let (Some(_), true) = (&aid.unsaved, self.sync.unsaved.is_empty()) {
                let report = crate::sync::Report::SignInKept {
                    account: 900,
                    unsaved: aid.unsaved.clone(),
                };
                self.take_report(ctx, report, 0.0);
            }
            if let (Some(text), None) = (&aid.say, &self.toast) {
                self.say(ctx, text.clone(), true);
            }
            if let Some(k) = aid.sub_kind {
                self.sub_kind = k;
            }
            if let Some(step) = &aid.github_step {
                self.sub_kind = 10;
                self.nextcloud_wait = Some(("https://github.com".into(), Default::default()));
                self.github_step = Some(match step.as_str() {
                    "code" => GitHubStep::Code("WDJB-MJHT".into()),
                    _ => GitHubStep::Choose,
                });
            }
            if let Some(u) = &aid.sub_url {
                self.sub_kind = 1;
                self.sub_url = u.clone();
            }
            egui::CentralPanel::default()
                .frame(egui::Frame::new().fill(self.pal.bg))
                .show(ui, |ui| self.settings_body(ui));
            self.dlg_toast_public(ctx);
            return self.screenshot(ctx);
        }
        self.show_reminded(ctx);
        self.keys(ctx);
        self.mouse_nav(ctx);
        // a narrow window shows one day and no task panel; widening it
        // brings back what was there
        let narrow = ctx.content_rect().width() < COMPACT_W
            || (self.shot.is_some() && testaid::get().narrow);
        match (narrow, self.compact) {
            (true, None) => {
                let open = self.data.prefs.sidebar_open || self.panel_folded;
                self.panel_folded = false;
                self.compact = Some((open, self.view));
                self.data.prefs.sidebar_open = false;
                if !matches!(self.view, View::Agenda) {
                    self.view = View::Days(1);
                }
            }
            (false, Some((open, view))) => {
                self.compact = None;
                self.data.prefs.sidebar_open = open;
                self.view = view;
            }
            _ => {}
        }
        self.fold_for_room(ctx.content_rect().width());
        self.ui_sidebar(ui);
        self.ui_toolbar(ui);
        self.ui_focus_row(ui);
        self.ui_examples_row(ui);
        // moving in time slides the old page out and the new one in, the way
        // the days run; another view fades in
        let time = ctx.input(|i| i.time);
        // the first day on screen, not the anchor: a week view keeps its
        // week while the anchor moves inside it, and that is no step
        let shown = (
            self.view,
            self.visible_days().first().copied().unwrap_or(self.anchor),
        );
        // a step in time, as the share of the columns it moved (a step
        // shorter than the days on screen moves just that many columns)
        let mut stepped: Option<f32> = None;
        if let Some(last) = self.last_shown {
            if last != shown {
                let moved = (shown.1 - last.1).num_days();
                if last.0 != shown.0 || moved == 0 {
                    self.slide.fade(time);
                } else {
                    let part = match shown.0 {
                        View::Days(n) => (moved.abs() as f32 / n.max(1) as f32).min(1.0),
                        _ => 1.0,
                    };
                    stepped = Some(moved.signum() as f32 * part);
                }
            }
        }
        self.last_shown = Some(shown);
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(self.pal.bg))
            .show(ui, |ui| {
                let full = ui.max_rect();
                ui.set_clip_rect(full);
                // the hour gutter of the time grid stays put; the day columns
                // slide past it, exactly as far as the days moved
                let gutter = if matches!(self.view, View::Month | View::Agenda) {
                    0.0
                } else {
                    GUTTER_W
                };
                let cols = full.with_min_x(full.left() + gutter);
                if let Some(share) = stepped {
                    self.slide.step(
                        time,
                        share * cols.width(),
                        std::mem::take(&mut self.page_shot),
                        cols.width(),
                    );
                }
                self.slide.settle(time);
                if self.slide.moving(time) {
                    ui.ctx().request_repaint();
                }
                let sliding = self.slide.sliding(time);
                let dx = self.slide.offset(time).round();
                let layer = ui.layer_id();
                let first = ctx.graphics(|g| g.get(layer).map_or(0, |l| l.next_idx().0));
                ui.scope_builder(
                    egui::UiBuilder::new().max_rect(full.translate(egui::vec2(dx, 0.0))),
                    |ui| {
                        ui.set_opacity(self.slide.opacity(time));
                        if self.view != View::Agenda {
                            // opened again, it starts at today
                            self.agenda_page = None;
                        }
                        self.ui_calendar(ui);
                    },
                );
                // keep what was painted, in its resting place, for the next slide
                let spread = dx.abs() + 1.0;
                self.page_shot = ctx.graphics(|g| {
                    g.get(layer).map_or(vec![], |l| {
                        l.all_entries()
                            .skip(first)
                            .map(|cs| {
                                let mut cs = cs.clone();
                                cs.shape.translate(egui::vec2(-dx, 0.0));
                                // what the edge of the view cut off while sliding
                                // is there again once the page is at rest
                                if sliding && cs.clip_rect.left() <= full.left() + 0.5 {
                                    cs.clip_rect.min.x -= spread;
                                }
                                if sliding && cs.clip_rect.right() >= full.right() - 0.5 {
                                    cs.clip_rect.max.x += spread;
                                }
                                cs.clip_rect = cs.clip_rect.translate(egui::vec2(-dx, 0.0));
                                cs
                            })
                            .collect()
                    })
                });
                if sliding && dx != 0.0 {
                    let p = ui.painter();
                    // the pages slid aside, as they were last painted, over the
                    // stretch the page on screen does not cover
                    let open = if dx > 0.0 {
                        cols.with_max_x(cols.left() + dx)
                    } else {
                        cols.with_min_x(cols.right() + dx)
                    };
                    p.rect_filled(open, 0.0, self.pal.bg);
                    for (shapes, rest) in &self.slide.pages {
                        let off = egui::vec2(dx + rest, 0.0);
                        for cs in shapes {
                            let mut shape = cs.shape.clone();
                            shape.translate(off);
                            p.with_clip_rect(cs.clip_rect.translate(off).intersect(open))
                                .add(shape);
                        }
                    }
                    // and the gutter of the page on screen, where it rests
                    if gutter > 0.0 {
                        let strip = full.with_max_x(cols.left());
                        p.rect_filled(strip, 0.0, self.pal.bg);
                        for cs in &self.page_shot {
                            p.with_clip_rect(cs.clip_rect.intersect(strip))
                                .add(cs.shape.clone());
                        }
                    }
                }
            });
        self.ui_dialogs(ctx);
        if self.demo_menu.as_deref() == Some("options") {
            egui::Window::new("menu")
                .id(ids::demo_menu())
                .title_bar(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| self.list_options(ui));
        } else if let Some(rail) = match self.demo_menu.as_deref() {
            Some("panel") => Some(false),
            Some("rail") => Some(true),
            _ => None,
        } {
            egui::Window::new("menu")
                .id(ids::demo_menu())
                .title_bar(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| self.panel_menu(ui, rail));
        } else if self.demo_menu.as_deref() == Some("help") {
            egui::Window::new("menu")
                .id(ids::demo_menu())
                .title_bar(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    self.help_menu(ui);
                });
        } else if self.demo_menu.as_deref() == Some("focus") {
            egui::Window::new("menu")
                .id(ids::demo_menu())
                .title_bar(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| self.focus_menu(ui, &self.focus_now()));
        } else if self.demo_menu.as_deref() == Some("move") {
            if let Some((id, list)) = self.data.tasks.first().map(|t| (t.id, t.list)) {
                egui::Window::new("menu")
                    .id(ids::demo_menu())
                    .title_bar(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                    .show(ctx, |ui| self.move_menu(ui, id, list));
            }
        } else if let Some(kind) = self.demo_menu.clone().filter(|k| k != "calendars") {
            let want_task = kind == "task";
            if let Some(id) = self
                .data
                .events
                .iter()
                .find(|e| e.task_id.is_some() == want_task && !e.all_day)
                .map(|e| e.id)
            {
                egui::Window::new("menu")
                    .id(ids::demo_menu())
                    .title_bar(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                    .show(ctx, |ui| {
                        self.block_menu(ui, id);
                    });
            }
        }
        self.ui_drag_ghost(ctx);
        let drag_aid_on = self.shot.is_some() && testaid::get().drag.is_some();
        if !ctx.input(|i| i.pointer.any_down()) && !drag_aid_on {
            self.drag_task = None;
            self.drag_due = None;
        }
        // keep the clock line moving
        ctx.request_repaint_after(std::time::Duration::from_secs(CLOCK_REFRESH_S));
        self.screenshot(ctx);
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::api::{Command, TaskRequest};
    use crate::ipc::{Request, Response, Server};
    use std::sync::mpsc;

    /// Keeps the tests that point XDG_RUNTIME_DIR at a socket of their own
    /// apart: `cargo test` runs them side by side in one process.
    pub(crate) static RUNTIME_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// A window that is never drawn (hidden on another workspace) still
    /// answers a CLI or MCP command: the listener wakes it, eframe then runs
    /// `logic` alone, and the toast waits for the window to be shown.
    #[test]
    fn a_hidden_window_answers_through_logic_alone() {
        let _lock = RUNTIME_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        // a socket of its own, never that of a Katlendar that is open
        let runtime =
            std::env::temp_dir().join(format!("katlendar-app-ipc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&runtime);
        std::fs::create_dir_all(&runtime).unwrap();
        let old = std::env::var_os("XDG_RUNTIME_DIR");
        std::env::set_var("XDG_RUNTIME_DIR", &runtime);

        // a picture's app saves nothing
        let mut app = App::new(Some(std::path::PathBuf::from("unused.png")));
        app.ipc = Some(Server::bind().unwrap());
        let ctx = egui::Context::default();
        let (woke, woken) = mpsc::channel();
        ctx.set_request_repaint_callback(move |info| {
            let _ = woke.send(info.delay);
        });
        app.wake_ipc_on(&ctx);
        let mut shell = crate::Shell {
            app: Some(app),
            back: std::rc::Rc::new(std::cell::RefCell::new(None)),
        };

        let mut frame = eframe::Frame::_new_kittest();
        // one command from a client, with the window never drawn
        let mut run_hidden = |shell: &mut crate::Shell, command: Command| {
            let client = std::thread::spawn(move || {
                crate::ipc::request(&Request::Run {
                    command,
                    now: App::now(),
                })
            });
            woken
                .recv_timeout(std::time::Duration::from_secs(2))
                .expect("the listener wakes the window");
            // what eframe does for a window whose frame callbacks are
            // withheld: a logic pass, and no ui pass
            let _ = ctx.run_logic(&egui::RawInput::default(), |ctx| {
                eframe::App::logic(shell, ctx, &mut frame)
            });
            // the change asks to be drawn at once, so it shows once the
            // window is
            assert!(woken.try_iter().any(|delay| delay.is_zero()));
            // eframe runs logic again for that. A background job the first
            // pass started may still finish and ask once; after that, with
            // nothing waiting, a hidden or idle window asks for no frame
            // soon (only the sync's push a while later): it does not spin
            let _ = ctx.run_logic(&egui::RawInput::default(), |ctx| {
                eframe::App::logic(shell, ctx, &mut frame)
            });
            let _ = woken.try_iter().count();
            let _ = ctx.run_logic(&egui::RawInput::default(), |ctx| {
                eframe::App::logic(shell, ctx, &mut frame)
            });
            assert!(woken
                .try_iter()
                .all(|delay| delay >= std::time::Duration::from_secs(1)));
            match client.join().unwrap().unwrap() {
                Response::Run { result } => result,
                other => panic!("{other:?}"),
            }
        };

        let title = "Asked for while hidden";
        let made = run_hidden(
            &mut shell,
            Command::CreateTask {
                request: TaskRequest {
                    title: title.into(),
                    ..Default::default()
                },
            },
        );
        assert!(made.is_ok(), "{made:?}");
        let id = shell
            .app
            .as_ref()
            .unwrap()
            .data
            .tasks
            .iter()
            .find(|t| t.title == title)
            .unwrap()
            .id;
        let gone = run_hidden(&mut shell, Command::DeleteTask { id });
        assert!(gone.is_ok(), "{gone:?}");
        let mut app = shell.app.take().unwrap();
        assert!(app.data.tasks.iter().all(|t| t.id != id));
        assert!(app.undo.len() >= 2, "each command can be undone");

        // shown much later than the time `logic` saw: the toast gets its
        // full time on screen from then
        let toast = app.toast.as_ref().expect("a toast waits");
        assert!(toast.born < 0.0);
        let shown_at = 10_000.0;
        let mut drawn = ctx.run_ui(
            egui::RawInput {
                time: Some(shown_at),
                ..Default::default()
            },
            |ui| app.dlg_toast_public(ui.ctx()),
        );
        drawn.textures_delta.clear();
        let toast = app.toast.as_ref().expect("still shown on first draw");
        assert_eq!(toast.born, shown_at);
        assert_eq!(toast.until, shown_at + toast.life);

        drop(app);
        match old {
            Some(old) => std::env::set_var("XDG_RUNTIME_DIR", old),
            None => std::env::remove_var("XDG_RUNTIME_DIR"),
        }
        let _ = std::fs::remove_dir_all(&runtime);
    }

    /// Katlendar opened again asks the copy that runs to make way. With
    /// something being edited it stays and comes forward; with nothing, it
    /// closes for the new copy, even while its window is hidden and only
    /// `logic` runs (Windows draws no hidden window).
    #[test]
    fn opening_again_takes_over_unless_something_is_edited() {
        use crate::ipc::Handover;
        let _lock = RUNTIME_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let runtime =
            std::env::temp_dir().join(format!("katlendar-handover-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&runtime);
        std::fs::create_dir_all(&runtime).unwrap();
        let old = std::env::var_os("XDG_RUNTIME_DIR");
        std::env::set_var("XDG_RUNTIME_DIR", &runtime);

        // a picture's app saves nothing
        let mut app = App::new(Some(std::path::PathBuf::from("unused.png")));
        app.ipc = Some(Server::bind().unwrap());
        let mut shell = crate::Shell {
            app: Some(app),
            back: std::rc::Rc::new(std::cell::RefCell::new(None)),
        };
        let ctx = egui::Context::default();
        let mut frame = eframe::Frame::_new_kittest();
        // a second copy asks; the hidden window runs logic passes alone
        let mut ask = |shell: &mut crate::Shell| {
            let client = std::thread::spawn(|| crate::ipc::handover(None));
            let until = std::time::Instant::now() + std::time::Duration::from_secs(2);
            let mut closes = false;
            while !client.is_finished() && std::time::Instant::now() < until {
                let out = ctx.run_logic(&egui::RawInput::default(), |ctx| {
                    eframe::App::logic(shell, ctx, &mut frame)
                });
                closes |= out
                    .viewport_commands
                    .get(&egui::ViewportId::ROOT)
                    .is_some_and(|c| c.contains(&egui::ViewportCommand::Close));
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            (client.join().unwrap(), closes)
        };

        // a task half typed: the window stays and comes forward
        shell.app.as_mut().unwrap().new_task_text = "Buy mil".into();
        assert_eq!(ask(&mut shell), (Handover::Refused, false));
        let app = shell.app.as_mut().unwrap();
        assert!(!app.quitting);
        assert_eq!(app.come_forward, Some(None));

        // nothing being edited: it closes, to quit
        app.new_task_text.clear();
        app.come_forward = None;
        assert_eq!(ask(&mut shell), (Handover::Granted, true));
        assert!(shell.app.as_ref().unwrap().quitting);

        drop(shell);
        match old {
            Some(old) => std::env::set_var("XDG_RUNTIME_DIR", old),
            None => std::env::remove_var("XDG_RUNTIME_DIR"),
        }
        let _ = std::fs::remove_dir_all(&runtime);
    }

    /// A bar asks to see a task: the window comes forward with its editor
    /// open, or, closed to the tray, `main` opens it again with the bar's
    /// leave. An id that is not there disturbs nobody.
    #[test]
    fn a_shown_item_brings_the_window_forward() {
        use crate::ipc::Shown;
        use katlendar_core::reminders::About;
        let _lock = RUNTIME_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let runtime = std::env::temp_dir().join(format!("katlendar-show-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&runtime);
        std::fs::create_dir_all(&runtime).unwrap();
        let old = std::env::var_os("XDG_RUNTIME_DIR");
        std::env::set_var("XDG_RUNTIME_DIR", &runtime);

        let mut app = App::new(Some(std::path::PathBuf::from("unused.png")));
        app.ipc = Some(Server::bind().unwrap());
        let task = app.data.tasks[0].id;
        // polled as `main` does while the window is closed to the tray
        let ask = |app: &mut App, item| {
            let client = std::thread::spawn(move || crate::ipc::show(item, Some("token".into())));
            let until = std::time::Instant::now() + std::time::Duration::from_secs(2);
            while !client.is_finished() && std::time::Instant::now() < until {
                app.poll_ipc(&egui::Context::default());
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            client.join().unwrap().unwrap()
        };
        assert_eq!(ask(&mut app, About::Task(u64::MAX)), Shown::NotFound);
        assert_eq!(app.come_forward, None);
        assert_eq!(ask(&mut app, About::Task(task)), Shown::Opened);
        assert_eq!(app.come_forward, Some(Some("token".into())));
        assert_eq!(app.task_editor.as_ref().unwrap().task.id, task);

        drop(app);
        match old {
            Some(old) => std::env::set_var("XDG_RUNTIME_DIR", old),
            None => std::env::remove_var("XDG_RUNTIME_DIR"),
        }
        let _ = std::fs::remove_dir_all(&runtime);
    }

    /// Linux closes the window to the tray and eframe stops, so nothing
    /// wakes `logic`. Polling the listener, as the tray wait does, still
    /// runs the command.
    #[test]
    fn a_parked_app_answers_without_a_frame_callback() {
        let _lock = RUNTIME_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let runtime =
            std::env::temp_dir().join(format!("katlendar-parked-ipc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&runtime);
        std::fs::create_dir_all(&runtime).unwrap();
        let old = std::env::var_os("XDG_RUNTIME_DIR");
        std::env::set_var("XDG_RUNTIME_DIR", &runtime);

        let mut app = App::new(Some(std::path::PathBuf::from("unused.png")));
        app.ipc = Some(Server::bind().unwrap());
        let title = "Asked for from the tray";
        let client = std::thread::spawn(|| {
            crate::ipc::request(&Request::Run {
                command: Command::CreateTask {
                    request: TaskRequest {
                        title: "Asked for from the tray".into(),
                        ..Default::default()
                    },
                },
                now: App::now(),
            })
        });
        let until = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while app.data.tasks.iter().all(|t| t.title != title) && std::time::Instant::now() < until {
            app.poll_ipc(&egui::Context::default());
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        match client.join().unwrap().unwrap() {
            Response::Run { result } => assert!(result.is_ok(), "{result:?}"),
            other => panic!("{other:?}"),
        }
        assert!(app.data.tasks.iter().any(|t| t.title == title));

        drop(app);
        match old {
            Some(old) => std::env::set_var("XDG_RUNTIME_DIR", old),
            None => std::env::remove_var("XDG_RUNTIME_DIR"),
        }
        let _ = std::fs::remove_dir_all(&runtime);
    }
}
