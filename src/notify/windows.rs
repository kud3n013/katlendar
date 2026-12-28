//! Notifications on Windows: toasts of the notification centre.
//!
//! Windows shows a toast only for an app it knows by an id. An installer
//! would give one; Katlendar comes as a folder, so it writes the id with
//! its name and icon under the person's own registry key when it first
//! shows something. Answers come back while the app runs, which is the
//! only time it shows any.

use super::{Back, Note, Pressed};
use crate::strings::tr;
use std::collections::HashMap;
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use windows::core::{Interface, HSTRING, PCWSTR};
use windows::Data::Xml::Dom::XmlDocument;
use windows::Foundation::TypedEventHandler;
use windows::Win32::System::Registry::{RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ};
use windows::UI::Notifications::{
    NotificationSetting, ToastActivatedEventArgs, ToastDismissedEventArgs, ToastNotification,
    ToastNotificationManager,
};

/// What Windows knows the app by; a debug build is another app.
const ID: &str = if cfg!(debug_assertions) {
    "kud3n013.Katlendar.Debug"
} else {
    "kud3n013.Katlendar"
};
/// The group its toasts are in, needed to take one back.
const GROUP: &str = "katlendar";
/// What a click on the toast itself says.
const NOTE: &str = "note";

enum Ask {
    Show(Note),
    Withdraw(String),
}

/// The toasts that show, by key: one is told from its replacement by its
/// number.
type Live = Arc<Mutex<HashMap<String, (u64, ToastNotification)>>>;

pub struct Inner {
    ask: Option<Sender<Ask>>,
    over: std::sync::mpsc::Receiver<()>,
}

impl Inner {
    pub fn start(back: Back) -> Inner {
        let (ask, asked) = channel::<Ask>();
        let (done, over) = channel::<()>();
        crate::worker::spawn("notifications", move || {
            let live: Live = Default::default();
            let mut known = false;
            for (n, a) in asked.into_iter().enumerate() {
                match a {
                    Ask::Show(note) => {
                        if !known {
                            register();
                            known = true;
                        }
                        let res = show(&back, &live, &note, n as u64);
                        back.went(res.unwrap_or_else(|e| Err(e.message())));
                    }
                    Ask::Withdraw(key) => {
                        if live.lock().is_ok_and(|mut l| l.remove(&key).is_some()) {
                            let _ = remove(&key);
                        }
                    }
                }
            }
            // the app is going, and its buttons with it
            let keys: Vec<String> = live
                .lock()
                .map(|l| l.keys().cloned().collect())
                .unwrap_or_default();
            for key in keys {
                let _ = remove(&key);
            }
            drop(done);
        });
        Inner {
            ask: Some(ask),
            over,
        }
    }

    pub fn show(&self, note: Note) {
        self.send(Ask::Show(note));
    }

    pub fn withdraw(&self, key: &str) {
        self.send(Ask::Withdraw(key.to_string()));
    }

    fn send(&self, a: Ask) {
        if let Some(ask) = &self.ask {
            let _ = ask.send(a);
        }
    }
}

impl Drop for Inner {
    fn drop(&mut self) {
        self.ask = None;
        let _ = self.over.recv_timeout(Duration::from_secs(1));
    }
}

/// Tells Windows the name and icon that go with the id.
fn register() {
    let key = HSTRING::from(format!(r"Software\Classes\AppUserModelId\{ID}"));
    let set = |name: &str, value: &str| {
        let (name, value) = (HSTRING::from(name), HSTRING::from(value));
        // UTF-16 with the zero at its end
        let bytes = (value.len() as u32 + 1) * 2;
        // SAFETY: the three strings live through the call and end in a
        // zero, and `bytes` is the length of the last one
        let res = unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                PCWSTR(key.as_ptr()),
                PCWSTR(name.as_ptr()),
                REG_SZ.0,
                Some(value.as_ptr().cast()),
                bytes,
            )
        };
        if res.is_err() {
            eprintln!("could not register for notifications: {res:?}");
        }
    };
    set("DisplayName", "Katlendar");
    if let Some(icon) = super::icon_file() {
        set("IconUri", &icon.display().to_string());
    }
}

fn remove(key: &str) -> windows::core::Result<()> {
    ToastNotificationManager::History()?.RemoveGroupedTagWithId(
        &HSTRING::from(key),
        &HSTRING::from(GROUP),
        &HSTRING::from(ID),
    )
}

/// Shows a toast. The inner error is one for the person: notifications are
/// switched off for the app or altogether.
fn show(
    back: &Back,
    live: &Live,
    note: &Note,
    n: u64,
) -> windows::core::Result<Result<(), String>> {
    let xml = XmlDocument::new()?;
    xml.LoadXml(&HSTRING::from(xml_of(note)))?;
    let toast = ToastNotification::CreateToastNotification(&xml)?;
    // one with the same tag takes the place of the last
    toast.SetTag(&HSTRING::from(&note.key))?;
    toast.SetGroup(&HSTRING::from(GROUP))?;

    let gone = {
        let live = live.clone();
        move |key: &str| {
            live.lock().is_ok_and(|mut l| {
                let ours = l.get(key).is_some_and(|t| t.0 == n);
                if ours {
                    l.remove(key);
                }
                ours
            })
        }
    };
    let (b, key, took) = (back.clone(), note.key.clone(), gone.clone());
    toast.Activated(&TypedEventHandler::new(
        move |_, args: windows::core::Ref<windows::core::IInspectable>| {
            let said = args
                .as_ref()
                .and_then(|a| a.cast::<ToastActivatedEventArgs>().ok())
                .and_then(|a| a.Arguments().ok())
                .map(|a| a.to_string())
                .unwrap_or_default();
            took(&key);
            let pressed = match said.as_str() {
                "" | NOTE => Pressed::Note,
                _ => Pressed::Button(said),
            };
            b.answer(key.clone(), pressed, None);
            Ok(())
        },
    ))?;
    let (b, key) = (back.clone(), note.key.clone());
    toast.Dismissed(&TypedEventHandler::new(
        move |_, args: windows::core::Ref<ToastDismissedEventArgs>| {
            use windows::UI::Notifications::ToastDismissalReason as Why;
            let why = args.as_ref().and_then(|a| a.Reason().ok());
            // one whose time is up goes on in the notification centre, and
            // can still be answered there
            if why == Some(Why::UserCanceled) && gone(&key) {
                b.answer(key.clone(), Pressed::Closed, None);
            }
            Ok(())
        },
    ))?;

    let notifier = ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(ID))?;
    // not known before the first toast on some versions: then it is tried
    if let Ok(set) = notifier.Setting() {
        if set != NotificationSetting::Enabled {
            return Ok(Err(tr(
                "Windows holds Katlendar’s notifications back. Allow them in Windows Settings › System › Notifications.",
            )
            .into()));
        }
    }
    notifier.Show(&toast)?;
    if let Ok(mut l) = live.lock() {
        l.insert(note.key.clone(), (n, toast));
    }
    Ok(Ok(()))
}

fn xml_of(note: &Note) -> String {
    let audio = if note.quiet {
        "<audio silent=\"true\"/>"
    } else {
        ""
    };
    let buttons: String = note
        .buttons
        .iter()
        .map(|b| {
            format!(
                "<action content=\"{}\" arguments=\"{}\" activationType=\"foreground\"/>",
                escape(&b.label),
                escape(b.id)
            )
        })
        .collect();
    format!(
        "<toast launch=\"{NOTE}\"><visual><binding template=\"ToastGeneric\"><text>{}</text><text>{}</text></binding></visual><actions>{buttons}</actions>{audio}</toast>",
        escape(&note.title),
        escape(&note.body)
    )
}

/// The text as XML takes it, without the characters XML has no way to say.
fn escape(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_control() || "\n\t".contains(*c))
        .fold(String::new(), |mut out, c| {
            match c {
                '&' => out.push_str("&amp;"),
                '<' => out.push_str("&lt;"),
                '>' => out.push_str("&gt;"),
                '"' => out.push_str("&quot;"),
                c => out.push(c),
            }
            out
        })
}
