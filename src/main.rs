//! Katlendar: a calendar and task planner.

// a release build on Windows opens no console window beside the app
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

// the core: data, rules, planner and sync, with no egui; re-exported so
// `crate::model::Task` and the like read the same as before the split
pub use katlendar_core::{
    api, autostart, carry, checklist, edits, icons, ics, model, notes, platform, search, secrets,
    store, strings, sync, tz, worker,
};
pub use katlendar_core::{http, ipc, later, tr, trf, trn};
#[cfg(not(any(windows, target_os = "macos")))]
mod activate;
mod ids;
mod maps;
mod set_aside;
mod testaid;
mod theme;
mod tray;
pub use theme::{mix, rgb, Palette};
mod dialogs;
mod feedback;
mod first;
mod focus;
mod fonts;
mod guide;
mod motion;
mod notify;
mod panel;
mod reminding;
mod repeat_ui;
mod settings;
mod subtasks;
mod update;
mod views;

/// Window class (Wayland app_id). A debug build gets its own, so the window manager can tell
/// it from the installed app (Hyprland sends `katlendar` to the agenda overlay).
pub const APP_ID: &str = if cfg!(debug_assertions) {
    "katlendar-debug"
} else {
    "katlendar"
};

mod app;
mod choices;
mod commands;
mod controls;
mod frame;
mod markdown;
mod syncing;
pub use app::*;
pub use commands::*;
pub use syncing::*;
pub use theme::{fill_squircle, squircle_points, stroke_squircle};

use eframe::egui;
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use sync::caldav::CalDav;
use sync::Provider;

/// The window and taskbar icon, decoded from the PNG baked into the binary.
fn app_icon() -> Option<egui::IconData> {
    let img = image::load_from_memory_with_format(
        include_bytes!("../assets/icon.png"),
        image::ImageFormat::Png,
    )
    .ok()?
    .into_rgba8();
    let (width, height) = img.dimensions();
    Some(egui::IconData {
        rgba: img.into_raw(),
        width,
        height,
    })
}

/// Takes the lock on the data, or has the copy that holds it make way.
/// Opening Katlendar again while it runs (often hidden in the tray) asks
/// that copy to save and quit, and this one opens once it is gone. When
/// something is being edited there, its window comes forward instead, and
/// `None` says this copy is not needed.
fn lock_or_take_over() -> Option<Option<std::fs::File>> {
    if let Ok(lock) = model::lock_data() {
        return Some(lock);
    }
    let token = std::env::var("XDG_ACTIVATION_TOKEN").ok();
    let answer = ipc::handover(token);
    if matches!(answer, ipc::Handover::Granted | ipc::Handover::Unclear) {
        // it saves, closes and lets go of the lock as it exits
        let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while std::time::Instant::now() < until {
            match model::lock_data() {
                Ok(lock) => return Some(lock),
                Err(model::AlreadyOpen) => std::thread::sleep(std::time::Duration::from_millis(50)),
            }
        }
    }
    already_open(answer == ipc::Handover::Refused);
    None
}

/// A small window saying another copy is open, in place of the app.
/// `editing`: that copy kept its window because something is being edited
/// there, and brought it to the front.
fn already_open(editing: bool) {
    let vb = egui::ViewportBuilder::default()
        .with_title("Katlendar")
        .with_app_id(APP_ID)
        .with_inner_size([440.0, 150.0])
        .with_resizable(false);
    let options = eframe::NativeOptions {
        viewport: vb,
        ..Default::default()
    };
    let mut dressed = false;
    let _ = eframe::run_ui_native("Katlendar", options, move |ui, _| {
        // the app's fonts, which its titles and icons need, are there from
        // the next frame on
        if !dressed {
            dressed = true;
            fonts::apply(ui.ctx(), "");
            controls::set_accent(ui.ctx(), theme::ACCENT);
            ui.ctx().request_repaint();
            return;
        }
        egui::CentralPanel::default().show(ui, |ui| {
            ui.add_space(theme::space::SNUG);
            ui.label(
                egui::RichText::new(strings::tr("Katlendar is already open"))
                    .font(theme::bold(theme::size::TITLE)),
            );
            ui.add_space(theme::space::TIGHT);
            ui.add(
                egui::Label::new(if editing {
                    strings::tr("Something is being edited in the window that is open, so it stays. Finish there first.")
                } else {
                    strings::tr(
                        "Use the window that is open. Two copies would overwrite each other’s changes.",
                    )
                })
                .wrap(),
            );
            ui.add_space(theme::space::INSET);
            let close = controls::button(ui, controls::Btn::Primary, strings::tr("Close"));
            if ui.add(close).clicked() {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            }
        });
    });
}

fn main() {
    let mut shot = None;
    let mut hidden = false;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--screenshot" => match args.next() {
                Some(p) => shot = Some(PathBuf::from(p)),
                None => {
                    eprintln!("--screenshot needs a file name");
                    std::process::exit(2);
                }
            },
            // what the entry for starting at login runs (see `autostart`)
            autostart::HIDDEN => hidden = true,
            #[cfg(not(any(windows, target_os = "macos")))]
            autostart::AT_LOGIN => {
                if !autostart::is_on(APP_ID) {
                    return;
                }
                let has = |k| std::env::var_os(k).is_some_and(|v| !v.is_empty());
                if !has("WAYLAND_DISPLAY") && !has("DISPLAY") {
                    std::process::exit(autostart::TRY_AGAIN);
                }
                // a desktop that reads the entry too has its copy up by then,
                // and this one goes without its icon ever showing
                std::thread::sleep(std::time::Duration::from_secs(3));
                hidden = true;
            }
            // test aid: fetch a calendar link and say what was read
            "--check-feed" => {
                let Some(link) = args.next() else {
                    eprintln!("--check-feed needs a link");
                    std::process::exit(2);
                };
                let res = ics::normalize_url(&link).and_then(|u| ics::fetch(&u, App::now()));
                match res {
                    Ok(f) => {
                        println!(
                            "{}: {} events",
                            f.name.unwrap_or_else(|| "calendar".into()),
                            f.events.len()
                        );
                        for e in f.events.iter().filter(|e| e.start >= App::now()).take(5) {
                            println!(
                                "  {}  {}{}",
                                e.start.format("%Y-%m-%d %H:%M"),
                                e.title,
                                if e.all_day { "  (all day)" } else { "" }
                            );
                        }
                        return;
                    }
                    Err(e) => {
                        eprintln!("{e}");
                        std::process::exit(1);
                    }
                }
            }
            // test aid: sign in to a CalDAV server and say what it holds.
            // The password is read from KATLENDAR_PASS, so it stays out of
            // the command line; nothing is kept.
            "--check-caldav" => {
                let (Some(server), Some(user)) = (args.next(), args.next()) else {
                    eprintln!("--check-caldav needs a server address and a user name; the password is read from KATLENDAR_PASS");
                    std::process::exit(2);
                };
                let pass = std::env::var("KATLENDAR_PASS").unwrap_or_default();
                let mut dav = CalDav::new(&server, &user, &pass, None);
                let cals = dav.list_calendars().unwrap_or_else(|e| {
                    eprintln!("{}", e.text());
                    std::process::exit(1);
                });
                println!(
                    "{} calendars at {}",
                    cals.len(),
                    dav.home.clone().unwrap_or_default()
                );
                for c in &cals {
                    match dav.pull(c, None, App::now()) {
                        Ok(d) => {
                            let tokens = d.state.as_deref().is_some_and(|s| !s.ends_with('|'));
                            println!(
                                "  {}: {} events{}{}",
                                c.name,
                                d.upserts.len(),
                                if c.read_only { ", read-only" } else { "" },
                                if tokens { "" } else { ", no sync tokens" }
                            );
                        }
                        Err(e) => println!("  {}: {}", c.name, e.text()),
                    }
                }
                return;
            }
            // test aid: ask whether a newer release is out
            "--check-update" => {
                match update::newest(update::current()) {
                    Ok(Some(r)) => println!(
                        "{} is out (this is {}): {}",
                        r.version,
                        update::current(),
                        r.url
                    ),
                    Ok(None) => println!("{} is the newest", update::current()),
                    Err(e) => {
                        eprintln!("{e}");
                        std::process::exit(1);
                    }
                }
                return;
            }
            "--version" | "-V" => {
                println!("katlendar {}", update::current());
                return;
            }
            "--help" | "-h" => {
                println!(
                    "katlendar [--hidden] [--screenshot <file.png>] [--version] [--check-update]"
                );
                return;
            }
            other => {
                eprintln!("unknown option: {other}");
                std::process::exit(1);
            }
        }
    }
    hidden &= shot.is_none();
    let mut tray = None;
    // two copies would overwrite each other's changes; a picture saves nothing
    let _lock = if hidden && tray::CLOSES_TO_HIDE {
        let Some((lock, found)) = start_in_tray() else {
            return;
        };
        tray = found;
        lock
    } else if hidden {
        // one that runs already is not asked to make way for this
        match model::lock_data() {
            Ok(lock) => lock,
            Err(model::AlreadyOpen) => return,
        }
    } else if shot.is_none() {
        match lock_or_take_over() {
            Some(lock) => lock,
            None => return,
        }
    } else {
        None
    };
    // Linux puts its tray icon up before the window: the window may come and
    // go while the app runs (see `tray::CLOSES_TO_HIDE`)
    if shot.is_none() && !hidden && tray::CLOSES_TO_HIDE {
        tray = tray::Tray::start();
    }
    if shot.is_none() {
        if let Err(e) = autostart::refresh(APP_ID) {
            eprintln!("could not update the entry that starts Katlendar at login: {e}");
        }
    }
    let back: Rc<RefCell<Option<App>>> = Rc::new(RefCell::new(None));
    let mut app: Option<App> = None;
    if hidden {
        let mut a = App::new(None);
        if tray.is_some() {
            a.tray = tray.take();
            a.hidden = true;
            // the window's first frame does this otherwise
            a.sync_local_api();
            match wait_in_tray(a) {
                Some(back) => a = back,
                None => return,
            }
        } else {
            a.start_hidden = !tray::CLOSES_TO_HIDE;
        }
        app = Some(a);
    }
    loop {
        let options = window_options(shot.is_some(), app.as_ref().and_then(|a| a.window_size));
        let (prev, slot, shot, tray_in) = (app.take(), back.clone(), shot.clone(), tray.take());
        let first = prev.is_none();
        let res = eframe::run_native(
            "Katlendar",
            options,
            Box::new(move |cc| {
                // a picture holds one window, so editors are drawn inside it
                if shot.is_some() {
                    cc.egui_ctx.set_embed_viewports(true);
                }
                let mut app = prev.unwrap_or_else(|| App::new(shot));
                if tray_in.is_some() {
                    app.tray = tray_in;
                }
                app.fresh_window = true;
                app.wake_ipc_on(&cc.egui_ctx);
                Ok(Box::new(Shell {
                    app: Some(app),
                    back: slot,
                }))
            }),
        );
        if let Err(e) = res {
            eprintln!("could not open the window: {e}");
            if first {
                std::process::exit(127);
            }
            return;
        }
        let Some(a) = back.borrow_mut().take() else {
            return;
        };
        // the window closed to hide: wait for the tray to ask for it again
        if !tray::CLOSES_TO_HIDE || !a.hidden || a.quitting {
            return;
        }
        match wait_in_tray(a) {
            Some(a) => app = Some(a),
            None => return,
        }
    }
}

/// How long a start at login waits for the desktop to put up its tray.
const TRAY_WAIT: std::time::Duration = std::time::Duration::from_secs(30);

/// Started at login on Linux, possibly before the panel that holds the tray:
/// waits for it. The data stays free meanwhile, so Katlendar can be opened
/// by hand; `None` when it was, or ran already, and this copy is not needed.
/// With no tray after `TRAY_WAIT` the window opens, or nobody could reach it.
fn start_in_tray() -> Option<(Option<std::fs::File>, Option<tray::Tray>)> {
    let until = std::time::Instant::now() + TRAY_WAIT;
    let tray = loop {
        if model::lock_data().is_err() {
            return None;
        }
        match tray::Tray::try_start() {
            Ok(tray) => break Some(tray),
            Err(e) if std::time::Instant::now() >= until => {
                eprintln!("no tray icon: {e}");
                break None;
            }
            Err(_) => std::thread::sleep(std::time::Duration::from_millis(500)),
        }
    };
    Some((model::lock_data().ok()?, tray))
}

/// Keeps the app going without a window until the tray or something else
/// asks for one, and gives it back for the window to open; `None` to quit.
fn wait_in_tray(mut a: App) -> Option<App> {
    // with no window there is no `logic` to answer CLI and MCP requests
    // or to show reminders, so the listener, the clock and the
    // notifications wake this wait through the tray's channel instead
    let ctx = egui::Context::default();
    if let Some(t) = &a.tray {
        a.wake_ipc_with(t.ipc_waker());
    }
    let (msg, token) = loop {
        // what came in (first: while the window was closing)
        a.focus_tick(&ctx);
        a.poll_ipc(&ctx);
        // a request may have made room for a timer
        a.focus_tick(&ctx);
        a.poll_unseen(&ctx);
        // Katlendar was opened again: it made way, saved, for the new copy
        if a.quitting {
            return None;
        }
        // or, while something is being edited, it opens this one
        if let Some(token) = a.come_forward.take() {
            break (tray::Msg::Open, token);
        }
        // a notification was clicked: the window opens for it
        if let Some(token) = a.wants_window() {
            break (tray::Msg::Open, token);
        }
        let (msg, token) = a.tray.as_ref().and_then(|t| t.recv())?;
        if msg != tray::Msg::Ipc && !a.focus_from_tray(&ctx, msg) {
            break (msg, token);
        }
    };
    match msg {
        tray::Msg::Quit => return None,
        tray::Msg::NewEvent => a.after_open = Some(Cmd::NewEvent),
        tray::Msg::NewTask => a.after_open = Some(Cmd::NewTask),
        _ => {}
    }
    // Wayland lets the new window come to the front with the click's token
    if let Some(t) = token {
        std::env::set_var("XDG_ACTIVATION_TOKEN", t);
    }
    a.hidden = false;
    Some(a)
}

/// The main window, at `size` when it opens again.
fn window_options(shot: bool, size: Option<egui::Vec2>) -> eframe::NativeOptions {
    let mut vb = egui::ViewportBuilder::default()
        .with_title("Katlendar")
        .with_app_id(APP_ID)
        .with_inner_size(size.unwrap_or(egui::vec2(1400.0, 860.0)))
        .with_min_inner_size([360.0, 480.0]);
    if let Some(icon) = app_icon() {
        vb = vb.with_icon(icon);
    }
    if shot {
        vb = vb.with_active(false);
        if let Some(size) = testaid::get().window {
            vb = vb.with_inner_size(size);
        }
        #[cfg(target_os = "windows")]
        {
            vb = vb.with_window_level(egui::WindowLevel::AlwaysOnBottom);
        }
    }
    eframe::NativeOptions {
        viewport: vb,
        ..Default::default()
    }
}

/// Holds the app while a window shows it, and hands it back when the window
/// closes, so a window opened again from the tray finds everything as it was.
struct Shell {
    app: Option<App>,
    back: Rc<RefCell<Option<App>>>,
}

impl eframe::App for Shell {
    fn on_exit(&mut self, gl: Option<&eframe::glow::Context>) {
        if let Some(a) = &mut self.app {
            eframe::App::on_exit(a, gl);
        }
    }

    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        if let Some(a) = &mut self.app {
            a.raw_input_hook(ctx, raw_input);
        }
    }

    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        if let Some(a) = &mut self.app {
            a.logic(ctx, frame);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        if let Some(a) = &mut self.app {
            a.ui(ui, frame);
        }
    }
}

impl Drop for Shell {
    fn drop(&mut self) {
        *self.back.borrow_mut() = self.app.take();
    }
}
