//! Notifications on Linux and the BSDs: `org.freedesktop.Notifications`,
//! spec 1.3, spoken over D-Bus directly.
//!
//! Buttons are optional in the spec, and a server may take them and not
//! show them; the one named "default" stands for a click on the
//! notification. A desktop may have no server at all.

use super::{Answer, Back, Note, Pressed};
use crate::strings::tr;
use std::collections::HashMap;
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use zbus::blocking::{Connection, MessageIterator};
use zbus::zvariant::Value;

const NAME: &str = "org.freedesktop.Notifications";
const PATH: &str = "/org/freedesktop/Notifications";
/// Numbers remembered for answers that come after a notification closed.
const REMEMBERED: usize = 200;

enum Ask {
    Show(Note),
    Withdraw(String),
}

/// The server's numbers for what was shown.
#[derive(Default)]
struct Shown {
    /// what shows now
    now: HashMap<String, u32>,
    /// all of late, the oldest first
    keys: Vec<(u32, String)>,
    /// leave to come to the front, sent just before what was pressed
    tokens: HashMap<u32, String>,
}

impl Shown {
    fn key(&self, id: u32) -> Option<String> {
        self.keys
            .iter()
            .rev()
            .find(|k| k.0 == id)
            .map(|k| k.1.clone())
    }
}

pub struct Inner {
    ask: Option<Sender<Ask>>,
    thread: Option<std::sync::mpsc::Receiver<()>>,
}

impl Inner {
    pub fn start(back: Back) -> Inner {
        let (ask, asked) = channel::<Ask>();
        let (over, thread) = channel::<()>();
        crate::worker::spawn("notifications", move || {
            let shown = Arc::new(Mutex::new(Shown::default()));
            let mut bus: Option<Connection> = None;
            for a in asked {
                if bus.is_none() && matches!(a, Ask::Show(_)) {
                    bus = connect(&back, &shown);
                }
                let Some(on) = &bus else { continue };
                match a {
                    Ask::Show(note) => {
                        let res = show(on, &shown, &note);
                        // the session bus went away: the next one connects anew
                        let lost = matches!(res, Err(zbus::Error::InputOutput(_)));
                        back.went(res.map_err(|e| said(&e)));
                        if lost {
                            bus = None;
                        }
                    }
                    Ask::Withdraw(key) => {
                        let id = shown.lock().ok().and_then(|mut s| s.now.remove(&key));
                        if let Some(id) = id {
                            close(on, id);
                        }
                    }
                }
            }
            // the app is going, and its buttons with it
            if let (Some(bus), Ok(s)) = (&bus, shown.lock()) {
                for id in s.now.values() {
                    close(bus, *id);
                }
            }
            drop(over);
        });
        Inner {
            ask: Some(ask),
            thread: Some(thread),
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
        // the thread takes back what shows; a server that hangs is not
        // waited for
        self.ask = None;
        if let Some(t) = self.thread.take() {
            let _ = t.recv_timeout(Duration::from_secs(1));
        }
    }
}

/// Connects, and listens on a thread of its own for what is pressed.
fn connect(back: &Back, shown: &Arc<Mutex<Shown>>) -> Option<Connection> {
    let res = (|| {
        let bus = zbus::blocking::connection::Builder::session()?
            .method_timeout(Duration::from_secs(10))
            .build()?;
        let rule = zbus::MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .sender(NAME)?
            .interface(NAME)?
            .path(PATH)?
            .build();
        let signals = MessageIterator::for_match_rule(rule, &bus, None)?;
        Ok::<_, zbus::Error>((bus, signals))
    })();
    let (bus, signals) = match res {
        Ok(r) => r,
        Err(e) => {
            back.went(Err(e.to_string()));
            return None;
        }
    };
    let (back, shown) = (back.clone(), shown.clone());
    crate::worker::spawn("notification answers", move || {
        for m in signals.flatten() {
            if let Some(a) = heard(&m, &shown) {
                back.answer(a.key, a.pressed, a.token);
            }
        }
    });
    Some(bus)
}

/// What a signal of the server says about one of ours.
fn heard(m: &zbus::Message, shown: &Mutex<Shown>) -> Option<Answer> {
    let header = m.header();
    let member = header.member()?.to_string();
    let body = m.body();
    let mut s = shown.lock().ok()?;
    let (id, pressed) = match member.as_str() {
        "ActivationToken" => {
            let (id, token): (u32, String) = body.deserialize().ok()?;
            if s.key(id).is_some() {
                s.tokens.insert(id, token);
            }
            return None;
        }
        "ActionInvoked" => {
            let (id, action): (u32, String) = body.deserialize().ok()?;
            let pressed = match action.as_str() {
                "default" => Pressed::Note,
                _ => Pressed::Button(action),
            };
            (id, pressed)
        }
        "NotificationClosed" => {
            let (id, _reason): (u32, u32) = body.deserialize().ok()?;
            (id, Pressed::Closed)
        }
        _ => return None,
    };
    let key = s.key(id)?;
    if pressed == Pressed::Closed {
        // one that was replaced or taken back closed on our word
        if s.now.get(&key) != Some(&id) {
            return None;
        }
        s.now.remove(&key);
    }
    let token = s.tokens.remove(&id);
    Some(Answer {
        key,
        pressed,
        token,
    })
}

fn show(bus: &Connection, shown: &Mutex<Shown>, note: &Note) -> zbus::Result<()> {
    let can: Vec<String> = bus
        .call_method(Some(NAME), PATH, Some(NAME), "GetCapabilities", &())
        .and_then(|r| r.body().deserialize())?;
    let can = |what: &str| can.iter().any(|c| c == what);
    let body = if can("body-markup") {
        escape(&note.body)
    } else {
        note.body.clone()
    };
    // an id and a label for each, one after the other
    let mut actions: Vec<&str> = vec![];
    if can("actions") {
        actions.extend(["default", tr("Open")]);
        for b in &note.buttons {
            actions.extend([b.id, &b.label]);
        }
    }
    let icon = super::icon_file().map(|p| file_uri(&p)).unwrap_or_default();
    let hints: HashMap<&str, Value> = HashMap::from([
        // the desktop finds the app's own settings by it
        ("desktop-entry", Value::from(crate::APP_ID)),
        // normal: Do not disturb holds it back
        ("urgency", Value::U8(1)),
        ("suppress-sound", Value::Bool(note.quiet)),
    ]);
    // held until the number is noted, so an answer finds it
    let mut s = shown.lock().unwrap_or_else(|e| e.into_inner());
    let old = s.now.get(&note.key).copied().unwrap_or(0);
    let id: u32 = bus
        .call_method(
            Some(NAME),
            PATH,
            Some(NAME),
            "Notify",
            &(
                "Katlendar",
                old,
                icon.as_str(),
                note.title.as_str(),
                body.as_str(),
                actions,
                hints,
                // the server's own time
                -1i32,
            ),
        )
        .and_then(|r| r.body().deserialize())?;
    s.now.insert(note.key.clone(), id);
    s.keys.retain(|k| k.0 != id);
    s.keys.push((id, note.key.clone()));
    if s.keys.len() > REMEMBERED {
        s.keys.remove(0);
    }
    Ok(())
}

fn close(bus: &Connection, id: u32) {
    let _ = bus.call_method(Some(NAME), PATH, Some(NAME), "CloseNotification", &(id,));
}

/// An error in words: usually nothing on this desktop shows notifications.
fn said(e: &zbus::Error) -> String {
    match e {
        zbus::Error::MethodError(name, _, _)
            if name.ends_with(".ServiceUnknown") || name.ends_with(".NameHasNoOwner") =>
        {
            tr("Nothing on this desktop shows notifications.").into()
        }
        e => e.to_string(),
    }
}

/// The address of a file.
fn file_uri(path: &std::path::Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    let mut uri = String::from("file://");
    for b in path.as_os_str().as_bytes() {
        match b {
            b'/' | b'-' | b'_' | b'.' | b'~' => uri.push(*b as char),
            b if b.is_ascii_alphanumeric() => uri.push(*b as char),
            b => uri.push_str(&format!("%{b:02X}")),
        }
    }
    uri
}

/// The text with what markup would read as its own written out.
fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn signal(
        member: &str,
        body: impl serde::Serialize + zbus::zvariant::DynamicType,
    ) -> zbus::Message {
        zbus::Message::signal(PATH, NAME, member)
            .unwrap()
            .build(&body)
            .unwrap()
    }

    #[test]
    fn answers_are_told_apart_and_carry_their_token() {
        let shown = Mutex::new(Shown {
            now: HashMap::from([("a".into(), 7)]),
            keys: vec![(5, "a".into()), (7, "a".into())],
            tokens: HashMap::new(),
        });
        // another program's
        assert!(heard(&signal("ActionInvoked", (99u32, "default")), &shown).is_none());
        assert!(heard(&signal("ActivationToken", (7u32, "tok")), &shown).is_none());
        let a = heard(&signal("ActionInvoked", (7u32, "snooze")), &shown).unwrap();
        assert_eq!(a.key, "a");
        assert_eq!(a.pressed, Pressed::Button("snooze".into()));
        assert_eq!(a.token.as_deref(), Some("tok"));
        // the one it took the place of closing says nothing
        assert!(heard(&signal("NotificationClosed", (5u32, 3u32)), &shown).is_none());
        let a = heard(&signal("NotificationClosed", (7u32, 2u32)), &shown).unwrap();
        assert_eq!(a.pressed, Pressed::Closed);
        assert!(heard(&signal("NotificationClosed", (7u32, 2u32)), &shown).is_none());
        // a list of old ones can still be clicked in
        let a = heard(&signal("ActionInvoked", (7u32, "default")), &shown).unwrap();
        assert_eq!(a.pressed, Pressed::Note);
    }

    #[test]
    fn text_and_paths_are_written_out() {
        assert_eq!(escape("a <b> & c"), "a &lt;b&gt; &amp; c");
        assert_eq!(
            file_uri(std::path::Path::new("/a b/ü.png")),
            "file:///a%20b/%C3%BC.png"
        );
    }
}
