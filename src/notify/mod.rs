//! System notifications: showing one, taking one back, and hearing what
//! the person pressed.
//!
//! Nothing here knows of events or tasks: a [`Note`] is a title, a text
//! and some buttons under a key, and an [`Answer`] says which was pressed.
//! What is due when is decided in the core (`katlendar_core::reminders`)
//! and put together in `crate::reminding`.
//!
//! - Linux and the BSDs: the desktop's own service over D-Bus (`linux`)
//! - Windows: toast notifications (`windows`)
//! - macOS: the notification centre, from the app bundle only (`macos`)
//!
//! All of them hold notifications back while Do not disturb is on, and
//! none is marked urgent, which would break through it. Where the system
//! shows no buttons, a click on the notification still opens Katlendar.

mod clock;
#[cfg(not(any(windows, target_os = "macos")))]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

#[cfg(not(any(windows, target_os = "macos")))]
use self::linux as system;
#[cfg(target_os = "macos")]
use self::macos as system;
#[cfg(windows)]
use self::windows as system;
pub use clock::Clock;

use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};

/// A notification to show.
#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    /// what it is known by; one with the same key takes its place
    pub key: String,
    pub title: String,
    pub body: String,
    pub buttons: Vec<Button>,
    /// shown without a sound
    pub quiet: bool,
}

/// A button on a notification. At most three: more don't fit everywhere.
#[derive(Clone, Debug, PartialEq)]
pub struct Button {
    /// what an answer calls it
    pub id: &'static str,
    pub label: String,
}

/// The id of a button that brings Katlendar to the front, as a click on
/// the notification does.
pub const OPEN: &str = "open";

/// What was done with a notification.
#[derive(Clone, Debug, PartialEq)]
pub struct Answer {
    pub key: String,
    pub pressed: Pressed,
    /// Wayland's leave to bring a window to the front
    pub token: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Pressed {
    /// a click on the notification itself
    Note,
    /// a button, by its id
    Button(String),
    /// it was closed, or went by itself; not every system says so
    Closed,
}

/// Wakes whoever runs the app now: the window, or `main` waiting on the
/// tray while there is none. Threads hold it, the app points it.
#[derive(Clone, Default)]
pub struct Waker(Arc<Mutex<Option<Wake>>>);

type Wake = Arc<dyn Fn() + Send + Sync>;

impl Waker {
    pub fn set(&self, wake: impl Fn() + Send + Sync + 'static) {
        if let Ok(mut w) = self.0.lock() {
            *w = Some(Arc::new(wake));
        }
    }
    pub fn wake(&self) {
        let wake = self.0.lock().ok().and_then(|w| w.clone());
        if let Some(wake) = wake {
            wake();
        }
    }
}

/// What a system's part hands back to the app.
#[derive(Clone)]
struct Back {
    tx: Sender<Answer>,
    waker: Waker,
    /// why the last notification could not be shown
    trouble: Arc<Mutex<Option<String>>>,
}

impl Back {
    fn answer(&self, key: String, pressed: Pressed, token: Option<String>) {
        let _ = self.tx.send(Answer {
            key,
            pressed,
            token,
        });
        self.waker.wake();
    }
    /// Notes how showing one went, for the settings to say.
    fn went(&self, res: Result<(), String>) {
        let new = res.err();
        if let Ok(mut t) = self.trouble.lock() {
            if *t == new {
                return;
            }
            if let Some(why) = &new {
                eprintln!("no notification shown: {why}");
            }
            *t = new;
        }
        self.waker.wake();
    }
}

/// The way to the system's notifications. What still shows is taken back
/// when it goes, as its buttons would do nothing any more.
pub struct Notifier {
    inner: system::Inner,
    rx: Receiver<Answer>,
    back: Back,
}

impl Notifier {
    pub fn start(waker: Waker) -> Notifier {
        let (tx, rx) = channel();
        let back = Back {
            tx,
            waker,
            trouble: Default::default(),
        };
        Notifier {
            inner: system::Inner::start(back.clone()),
            rx,
            back,
        }
    }

    /// Shows a notification; the work is done on another thread.
    pub fn show(&self, note: Note) {
        self.inner.show(note);
    }

    /// Takes a notification back, if it still shows.
    pub fn withdraw(&self, key: &str) {
        self.inner.withdraw(key);
    }

    /// What was pressed since the last look, one at a time.
    pub fn answer(&self) -> Option<Answer> {
        self.rx.try_recv().ok()
    }

    /// Why the last notification could not be shown.
    pub fn trouble(&self) -> Option<String> {
        self.back.trouble.lock().ok()?.clone()
    }
}

/// The app's icon as a file, for a system that wants one: written beside
/// the data once.
#[cfg_attr(target_os = "macos", allow(dead_code))]
fn icon_file() -> Option<std::path::PathBuf> {
    const ICON: &[u8] = include_bytes!("../../assets/icon.png");
    let path = crate::model::data_path().with_file_name("icon.png");
    let there = std::fs::metadata(&path).is_ok_and(|m| m.len() == ICON.len() as u64);
    if !there {
        std::fs::create_dir_all(path.parent()?).ok()?;
        std::fs::write(&path, ICON).ok()?;
    }
    Some(path)
}
