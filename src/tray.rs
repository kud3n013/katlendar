//! The icon in the system tray: a click shows or hides the window, and its
//! menu opens the window, starts a new event or task, or quits.
//!
//! On Linux it is a StatusNotifierItem over D-Bus (`ksni`), which KDE shows
//! and GNOME shows with its AppIndicator extension; it needs no GTK. On
//! Windows and macOS it is `tray-icon`. Where there is no tray, [`Tray::start`]
//! gives none and closing the window quits, as it did before.

use eframe::egui;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};

use crate::strings::tr;
use katlendar_core::focus::FocusAction;

/// What the person asked of the tray icon.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Msg {
    /// a click on the icon: show the window, or hide it when it shows
    Toggle,
    Open,
    NewEvent,
    NewTask,
    /// what the focus timer's rows of the menu ask for
    Focus(FocusAction),
    Quit,
    /// the tray went away: a hidden window comes back, or it could not be found
    Lost,
    /// a CLI or MCP request waits while the window is closed to the tray;
    /// sent by the IPC listener, not by the icon (see [`Tray::ipc_waker`])
    Ipc,
}

/// The focus timer as the tray shows it, while it is on.
#[derive(Clone, Debug, PartialEq)]
pub struct TrayFocus {
    /// what it is doing, for the tooltip and the head of its part of the menu
    pub line: String,
    pub paused: bool,
    pub on_break: bool,
}

/// What the tray's own thread or callbacks share with the window.
struct Shared {
    tx: Mutex<Sender<(Msg, Option<String>)>>,
    /// the window's context, woken when a message arrives
    ctx: Mutex<Option<egui::Context>>,
    /// whether a tray is showing the icon now
    alive: AtomicBool,
    focus: Mutex<Option<TrayFocus>>,
    /// the menu's rows by their ids, as it was last made
    #[cfg(any(windows, target_os = "macos"))]
    rows: Mutex<Vec<(tray_icon::menu::MenuId, Msg)>>,
}

impl Shared {
    fn send(&self, msg: Msg, token: Option<String>) {
        if let Ok(tx) = self.tx.lock() {
            let _ = tx.send((msg, token));
        }
        if let Some(ctx) = self.ctx.lock().ok().and_then(|c| c.clone()) {
            ctx.request_repaint();
        }
    }
}

pub struct Tray {
    shared: Arc<Shared>,
    rx: Receiver<(Msg, Option<String>)>,
    #[cfg(not(any(windows, target_os = "macos")))]
    handle: ksni::blocking::Handle<Sni>,
    #[cfg(any(windows, target_os = "macos"))]
    icon: tray_icon::TrayIcon,
}

impl Tray {
    /// Puts the icon in the tray, or gives `None` where there is no tray.
    /// On Windows and macOS this is called on the main thread once the
    /// window's event loop runs.
    pub fn start() -> Option<Tray> {
        Tray::try_start()
            .map_err(|e| eprintln!("no tray icon: {e}"))
            .ok()
    }

    /// The same, saying why there is none.
    pub fn try_start() -> Result<Tray, String> {
        let (tx, rx) = channel();
        let shared = Arc::new(Shared {
            tx: Mutex::new(tx),
            ctx: Mutex::new(None),
            alive: AtomicBool::new(true),
            focus: Mutex::new(None),
            #[cfg(any(windows, target_os = "macos"))]
            rows: Mutex::new(vec![]),
        });
        let inner = platform_start(shared.clone())?;
        Ok(Tray {
            shared,
            rx,
            #[cfg(not(any(windows, target_os = "macos")))]
            handle: inner,
            #[cfg(any(windows, target_os = "macos"))]
            icon: inner,
        })
    }

    /// The window to wake when the tray has something for it.
    pub fn wake(&self, ctx: &egui::Context) {
        if let Ok(mut c) = self.shared.ctx.lock() {
            *c = Some(ctx.clone());
        }
    }

    /// Shows the focus timer in the menu and the tooltip, or takes it away.
    pub fn show_focus(&self, focus: Option<TrayFocus>) {
        {
            let mut kept = self.shared.focus.lock().unwrap_or_else(|e| e.into_inner());
            if *kept == focus {
                return;
            }
            *kept = focus;
        }
        // the panel is told that the menu and the tooltip changed
        #[cfg(not(any(windows, target_os = "macos")))]
        self.handle.update(|_| {});
        #[cfg(any(windows, target_os = "macos"))]
        {
            let _ = self.icon.set_tooltip(Some(self.shared.tooltip()));
            match build_menu(&self.shared) {
                Ok(menu) => self.icon.set_menu(Some(Box::new(menu))),
                Err(e) => eprintln!("the tray menu could not be changed: {e}"),
            }
        }
    }

    /// Whether a tray shows the icon now, so the window can be hidden into it.
    pub fn alive(&self) -> bool {
        self.shared.alive.load(Ordering::Relaxed)
    }

    /// The next message, if one came, with the activation token that came
    /// with it (Wayland's leave to bring a window to the front).
    pub fn try_recv(&self) -> Option<(Msg, Option<String>)> {
        self.rx.try_recv().ok()
    }

    /// Waits for the next message; `None` once the tray is gone for good.
    #[cfg_attr(any(windows, target_os = "macos"), allow(dead_code))]
    pub fn recv(&self) -> Option<(Msg, Option<String>)> {
        self.rx.recv().ok()
    }

    /// Wakes whoever waits in [`Tray::recv`] with [`Msg::Ipc`]: while the
    /// window is closed to the tray there is no context to wake, and main
    /// waits on the tray's channel instead.
    pub fn ipc_waker(&self) -> impl Fn() + Send + Sync + 'static {
        let shared = self.shared.clone();
        move || shared.send(Msg::Ipc, None)
    }
}

/// The app icon at `size` pixels square, as RGBA.
fn icon_rgba(size: u32) -> Option<image::RgbaImage> {
    let img = image::load_from_memory_with_format(
        include_bytes!("../assets/icon.png"),
        image::ImageFormat::Png,
    )
    .ok()?
    .into_rgba8();
    Some(image::imageops::resize(
        &img,
        size,
        size,
        image::imageops::FilterType::Lanczos3,
    ))
}

/// One entry of the menu.
#[derive(Debug, PartialEq)]
enum Entry {
    Line,
    /// words that can't be clicked
    Words(String),
    Item(Msg, &'static str),
}

/// The menu's entries, in order: the focus timer's while it is on, then the
/// rest.
fn menu_items(focus: Option<&TrayFocus>) -> Vec<Entry> {
    let mut out = vec![];
    if let Some(f) = focus {
        out.push(Entry::Words(f.line.clone()));
        let mut item = |action, label| out.push(Entry::Item(Msg::Focus(action), label));
        if f.paused {
            item(FocusAction::Continue, tr("Continue"));
        } else {
            item(FocusAction::Pause, tr("Pause"));
        }
        if f.on_break {
            item(FocusAction::SkipBreak, tr("Skip the break"));
        }
        item(FocusAction::Stop, tr("Stop the timer"));
        out.push(Entry::Line);
    }
    out.extend([
        Entry::Item(Msg::Open, tr("Open Katlendar")),
        Entry::Item(Msg::NewEvent, tr("New event")),
        Entry::Item(Msg::NewTask, tr("New task")),
        Entry::Line,
        Entry::Item(Msg::Quit, tr("Quit")),
    ]);
    out
}

impl Shared {
    fn focus(&self) -> Option<TrayFocus> {
        self.focus.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn tooltip(&self) -> String {
        self.focus().map_or("Katlendar".into(), |f| f.line)
    }
}

// ---- Linux and the BSDs: StatusNotifierItem ----

#[cfg(not(any(windows, target_os = "macos")))]
struct Sni {
    shared: Arc<Shared>,
    icons: Vec<ksni::Icon>,
}

#[cfg(not(any(windows, target_os = "macos")))]
impl Sni {
    /// Sends `msg` with the activation token of the click, which can come
    /// a moment after it (KDE).
    fn send(&self, msg: Msg) {
        let mut token = ksni::current_xdg_activation_token();
        for _ in 0..20 {
            if token.is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
            token = ksni::current_xdg_activation_token();
        }
        self.shared.send(msg, token);
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
impl ksni::Tray for Sni {
    fn id(&self) -> String {
        crate::APP_ID.into()
    }
    fn title(&self) -> String {
        "Katlendar".into()
    }
    fn category(&self) -> ksni::Category {
        ksni::Category::ApplicationStatus
    }
    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        self.icons.clone()
    }
    fn tool_tip(&self) -> ksni::ToolTip {
        ksni::ToolTip {
            title: self.shared.tooltip(),
            ..Default::default()
        }
    }
    fn activate(&mut self, _x: i32, _y: i32) {
        self.send(Msg::Toggle);
    }
    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        // an underscore would be read as an access key
        let plain = |label: &str| label.replace('_', "__");
        menu_items(self.shared.focus().as_ref())
            .into_iter()
            .map(|item| match item {
                Entry::Line => ksni::MenuItem::Separator,
                Entry::Words(words) => ksni::menu::StandardItem {
                    label: plain(&words),
                    enabled: false,
                    ..Default::default()
                }
                .into(),
                Entry::Item(msg, label) => ksni::menu::StandardItem {
                    label: plain(label),
                    activate: Box::new(move |me: &mut Self| me.send(msg)),
                    ..Default::default()
                }
                .into(),
            })
            .collect()
    }
    fn watcher_online(&self) {
        self.shared.alive.store(true, Ordering::Relaxed);
    }
    fn watcher_offline(&self, _reason: ksni::OfflineReason) -> bool {
        // the panel went away (or restarts): a hidden window must not be
        // left where nobody can reach it
        self.shared.alive.store(false, Ordering::Relaxed);
        self.shared.send(Msg::Lost, None);
        true
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
fn platform_start(shared: Arc<Shared>) -> Result<ksni::blocking::Handle<Sni>, String> {
    use ksni::blocking::TrayMethods;
    // several sizes, ARGB in network byte order, for the panel to pick from
    let icons = [16, 22, 24, 32, 48, 64]
        .into_iter()
        .filter_map(|s| {
            let img = icon_rgba(s)?;
            let data = img
                .pixels()
                .flat_map(|p| [p[3], p[0], p[1], p[2]])
                .collect();
            Some(ksni::Icon {
                width: s as i32,
                height: s as i32,
                data,
            })
        })
        .collect();
    Sni { shared, icons }.spawn().map_err(|e| e.to_string())
}

// ---- Windows and macOS: tray-icon ----

/// The menu as it is now; its rows' ids are kept for the clicks.
#[cfg(any(windows, target_os = "macos"))]
fn build_menu(shared: &Shared) -> Result<tray_icon::menu::Menu, String> {
    use tray_icon::menu::{Menu, MenuItem, PredefinedMenuItem};

    let menu = Menu::new();
    let mut rows = vec![];
    for item in menu_items(shared.focus().as_ref()) {
        // an ampersand would be read as an access key
        let plain = |label: &str| label.replace('&', "&&");
        match item {
            Entry::Line => menu.append(&PredefinedMenuItem::separator()),
            Entry::Words(words) => menu.append(&MenuItem::new(plain(&words), false, None)),
            Entry::Item(msg, label) => {
                let it = MenuItem::new(plain(label), true, None);
                rows.push((it.id().clone(), msg));
                menu.append(&it)
            }
        }
        .map_err(|e| e.to_string())?;
    }
    *shared.rows.lock().unwrap_or_else(|e| e.into_inner()) = rows;
    Ok(menu)
}

#[cfg(any(windows, target_os = "macos"))]
fn platform_start(shared: Arc<Shared>) -> Result<tray_icon::TrayIcon, String> {
    use tray_icon::menu::MenuEvent;
    use tray_icon::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};

    let menu = build_menu(&shared)?;
    let img = icon_rgba(64).ok_or("the icon could not be read")?;
    let icon = tray_icon::Icon::from_rgba(img.into_raw(), 64, 64).map_err(|e| e.to_string())?;
    let tray = TrayIconBuilder::new()
        .with_icon(icon)
        .with_tooltip("Katlendar")
        .with_menu(Box::new(menu))
        // a left click shows or hides the window; the menu is on the right
        .with_menu_on_left_click(false)
        .build()
        .map_err(|e| e.to_string())?;
    let s = shared.clone();
    TrayIconEvent::set_event_handler(Some(move |e: TrayIconEvent| {
        if let TrayIconEvent::Click {
            button: MouseButton::Left,
            button_state: MouseButtonState::Up,
            ..
        } = e
        {
            s.send(Msg::Toggle, None);
        }
    }));
    MenuEvent::set_event_handler(Some(Arc::new(move |e: MenuEvent| {
        let rows = shared.rows.lock().unwrap_or_else(|e| e.into_inner());
        let msg = rows.iter().find(|(id, _)| *id == e.id).map(|r| r.1);
        drop(rows);
        if let Some(msg) = msg {
            shared.send(msg, None);
        }
    })));
    Ok(tray)
}

// ---- the window's side ----

/// Linux closes the window to hide it: Wayland lets no app hide its own
/// window, so the app keeps running without one and opens a new one.
pub const CLOSES_TO_HIDE: bool = cfg!(not(any(windows, target_os = "macos")));

impl crate::App {
    /// Each frame, first: takes in what the tray asked, and a close that
    /// should hide the window rather than quit. Called from `logic`, which
    /// also runs while the window is hidden: on Windows and macOS a hidden
    /// window is not drawn, so a click on the icon or its Quit would
    /// otherwise wait for a frame that never comes.
    pub fn tray_frame(&mut self, ctx: &egui::Context) {
        if self.shot.is_some() {
            return;
        }
        if std::mem::take(&mut self.fresh_window) {
            self.window_opened(ctx);
        }
        // Windows and macOS want the tray made on the thread of the window's
        // event loop, once it runs
        if !CLOSES_TO_HIDE && !self.tray_tried {
            self.tray_tried = true;
            self.tray = Tray::start();
            if let Some(t) = &self.tray {
                t.wake(ctx);
            }
            // started at login: eframe shows the window with its first
            // frame, and it goes as soon as the tray is there
            if std::mem::take(&mut self.start_hidden) {
                self.hide_window(ctx);
            }
        }
        if let Some(r) = ctx.input(|i| i.viewport().inner_rect) {
            self.window_size = Some(r.size());
        }
        while let Some((msg, _)) = self.tray.as_ref().and_then(|t| t.try_recv()) {
            match msg {
                Msg::Toggle if self.hidden => self.show_window(ctx),
                Msg::Toggle => self.hide_window(ctx),
                Msg::Open => self.show_window(ctx),
                Msg::NewEvent | Msg::NewTask => {
                    self.show_window(ctx);
                    self.run(
                        ctx,
                        if msg == Msg::NewEvent {
                            crate::Cmd::NewEvent
                        } else {
                            crate::Cmd::NewTask
                        },
                    );
                }
                Msg::Quit => self.quit(ctx),
                Msg::Lost if self.hidden => self.show_window(ctx),
                Msg::Lost => {}
                Msg::Focus(action) => self.focus_do(ctx, action),
                // the window's own `logic` answers requests while it exists
                Msg::Ipc => {}
            }
        }
        // Katlendar was opened again while something here is being edited, or
        // another program asked to see an event or a task. `logic` has used
        // the leave to come forward; where the desktop still does not let
        // the window take the front, it is marked
        if self.come_forward.take().is_some() {
            self.show_window(ctx);
            ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(
                egui::UserAttentionType::Informational,
            ));
        }
        if ctx.input(|i| i.viewport().close_requested())
            && !self.quitting
            && self.data.prefs.close_to_tray
            && self.tray_alive()
        {
            self.hide_window(ctx);
        }
    }

    /// Does what the menu asked of the focus timer while no window is open;
    /// false when `msg` is something else.
    #[cfg_attr(any(windows, target_os = "macos"), allow(dead_code))]
    pub fn focus_from_tray(&mut self, ctx: &egui::Context, msg: Msg) -> bool {
        let Msg::Focus(action) = msg else {
            return false;
        };
        self.focus_do(ctx, action);
        true
    }

    /// Whether there is a tray to hide the window into.
    pub fn tray_alive(&self) -> bool {
        self.tray.as_ref().is_some_and(|t| t.alive())
    }

    /// Hides the window to the tray; the app keeps running.
    pub fn hide_window(&mut self, ctx: &egui::Context) {
        if !self.tray_alive() {
            return;
        }
        self.hidden = true;
        self.save();
        if CLOSES_TO_HIDE {
            // the close goes ahead; main opens a new window when asked
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        } else {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
        }
    }

    /// Sets up what a window opened again from the tray has lost, as it
    /// comes with a new context: the font, the maps' textures, and how far
    /// the hours were scrolled.
    fn window_opened(&mut self, ctx: &egui::Context) {
        self.font_applied = None;
        crate::maps::rebind(ctx);
        // the first window of all has a place to start at already
        self.scroll_to.get_or_insert(self.grid_scroll.0);
        if let Some(t) = &self.tray {
            t.wake(ctx);
        }
        if let Some(cmd) = self.after_open.take() {
            self.run(ctx, cmd);
        }
    }

    /// Brings the window back from the tray, or to the front.
    pub fn show_window(&mut self, ctx: &egui::Context) {
        self.hidden = false;
        if !CLOSES_TO_HIDE {
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
    }

    /// Quits for real: the window closes and the data is saved on the way out.
    pub fn quit(&mut self, ctx: &egui::Context) {
        self.quitting = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        // a hidden window runs no pass of its own to see the close
        ctx.request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use crate::App;
    use eframe::egui;

    fn draw(app: &mut App, ctx: &egui::Context) {
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1200.0, 700.0),
            )),
            ..Default::default()
        };
        for _ in 0..3 {
            let mut out = ctx.run_ui(raw.clone(), |ui| app.ui_time_grid(ui));
            out.textures_delta.clear();
        }
    }

    /// Closed to the tray, a window goes with its context, which knew how
    /// far the hours were scrolled.
    #[test]
    fn a_window_opened_again_shows_the_same_hours_and_day() {
        let mut app = App::new(Some(std::path::PathBuf::from("unused.png")));
        let first = egui::Context::default();
        // a first window goes where the app starts
        app.scroll_to = Some(90.0);
        app.window_opened(&first);
        draw(&mut app, &first);
        assert_eq!(app.grid_scroll.0, 90.0);

        // scrolled by the person, and on another week
        app.scroll_to = Some(210.0);
        app.anchor += chrono::Duration::days(14);
        draw(&mut app, &first);
        assert_eq!(app.grid_scroll.0, 210.0);
        let day = app.anchor;

        let again = egui::Context::default();
        app.window_opened(&again);
        draw(&mut app, &again);
        assert_eq!(app.grid_scroll.0, 210.0);
        assert_eq!(app.anchor, day);
    }
}
