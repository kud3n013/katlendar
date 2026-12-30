//! Calendars, the accounts they come from, and their events.

use super::{EventBuffer, Place};
use chrono::NaiveDateTime;
use serde::{Deserialize, Serialize};

#[derive(Clone, Serialize, Deserialize, Default, PartialEq)]
pub struct Calendar {
    /// stable identity; events and frames point at it. 0 only in data
    /// files written before ids existed, until `Data::migrate` runs
    #[serde(default)]
    pub id: u64,
    pub name: String,
    pub color: [u8; 3],
    /// the colour its server gave it last; while `color` is still that
    /// one, a new colour on the server comes in (see `follow_color`)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_color: Option<[u8; 3]>,
    pub visible: bool,
    /// link of a subscribed calendar; its events are read-only
    #[serde(default)]
    pub url: Option<String>,
    /// when it was last fetched, as text
    #[serde(default)]
    pub last_sync: Option<String>,
    #[serde(default)]
    pub error: Option<String>,
    /// the synced account it belongs to; None for own and subscribed ones
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<u64>,
    /// its address or id on the server
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_id: Option<String>,
    /// the server's sync token, to ask only for what changed
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sync_state: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ctag: Option<String>,
    /// its events cannot be changed here
    #[serde(default)]
    pub read_only: bool,
    /// on its server it can hold tasks as well as events
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub holds_tasks: bool,
    /// its link is private and kept in the keyring; data.json holds
    /// `SECRET_URL` in its place
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub url_secret: bool,
    /// the labels its server lets events carry (Google's): named colours
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub labels: Vec<EventLabel>,
    /// which label each event carries, by [`label_key`]
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub event_labels: std::collections::BTreeMap<String, String>,
    /// the server's sync token for the labels, read apart from the events
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub labels_state: Option<String>,
    /// its events were read whole since their reminders are read. Until
    /// then the next pull asks for everything, as the events kept from
    /// before came without theirs
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub alarms_read: bool,
}

/// A named colour an event can carry, defined on its calendar, as Google
/// Calendar's labels are. Read from the server; not changed here.
#[derive(Clone, Serialize, Deserialize, Default, Debug, PartialEq)]
pub struct EventLabel {
    /// the server's id for it
    pub id: String,
    /// may be empty: a label can be a colour alone
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    pub color: [u8; 3],
}

/// What [`Calendar::event_labels`] is keyed by: an event's UID, and for
/// one changed occurrence of a repeating event, its UID and occurrence.
pub fn label_key(uid: &str, recurrence_id: Option<&str>) -> String {
    match recurrence_id {
        Some(r) => format!("{uid} {r}"),
        None => uid.to_string(),
    }
}

/// What data.json holds for a link that is kept in the keyring.
pub const SECRET_URL: &str = "keyring:";

/// A calendar server the person signed in to. Its password is in the
/// keyring, under the account's id.
#[derive(Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(default)]
pub struct Account {
    pub id: u64,
    /// the address as typed
    pub server: String,
    pub username: String,
    /// where the calendars were found
    pub home: Option<String>,
    pub last_sync: Option<String>,
    pub error: Option<String>,
    /// a Google account, signed in through the browser; the keyring holds
    /// its refresh token and client secret
    pub google: bool,
    /// a Microsoft account, reached through Microsoft Graph; the keyring
    /// holds its refresh token
    pub microsoft: bool,
    /// the client ID the person brought, for Google or Microsoft
    pub client_id: Option<String>,
    /// signed in through Nextcloud's own page; its app password can be
    /// taken back on signing out
    pub nextcloud: bool,
    /// a Proton account, read-only; the keyring holds its session and
    /// what opens its keys, never the password
    pub proton: bool,
    /// a Todoist account, its projects task lists; the keyring holds the
    /// API token the person pasted
    pub todoist: bool,
    /// a ClickUp account, its Lists task lists; the keyring holds the
    /// personal API token the person pasted
    pub clickup: bool,
    /// a GitHub account, what is assigned to the person there a task list;
    /// the keyring holds the token the person pasted
    pub github: bool,
    /// a folder of an Obsidian vault on this computer, one task list; the
    /// keyring holds nothing for it
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vault: Option<VaultOptions>,
}

/// Which checkbox lines of a vault's notes are tasks.
#[derive(Clone, Copy, Serialize, Deserialize, Default, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum VaultLines {
    Off,
    /// the ones with the task tag
    #[default]
    Tagged,
    All,
}

/// A folder of an Obsidian vault, and what in it is a task.
#[derive(Clone, Serialize, Deserialize, Debug, PartialEq, Eq)]
#[serde(default)]
pub struct VaultOptions {
    pub folder: String,
    /// a note with the task tag is a task, and its checkbox lines are its
    /// subtasks
    pub notes: bool,
    pub lines: VaultLines,
    /// without its `#`
    pub tag: String,
    /// the note new tasks are written into, as a path in the folder without
    /// its ending; not used when only notes are tasks
    pub new_note: String,
}

impl Default for VaultOptions {
    fn default() -> Self {
        VaultOptions {
            folder: String::new(),
            notes: true,
            lines: VaultLines::Tagged,
            tag: "task".into(),
            new_note: "Tasks".into(),
        }
    }
}

impl VaultOptions {
    /// Puts right what was typed: the tag without its `#` and never empty,
    /// the note without its ending. When neither notes nor lines would be
    /// tasks, lines with the tag are.
    pub fn tidy(&mut self) {
        let tag: String = (self.tag.trim().trim_matches(['#', '/']))
            .chars()
            .map(|c| if c.is_whitespace() { '-' } else { c })
            .collect();
        self.tag = if crate::sync::vault::line::is_name(&tag) {
            tag
        } else {
            VaultOptions::default().tag
        };
        self.new_note = self.new_note().to_string();
        if !self.notes && self.lines == VaultLines::Off {
            self.lines = VaultLines::Tagged;
        }
    }

    pub fn new_note(&self) -> &str {
        let n = self.new_note.trim().trim_matches('/');
        let n = n.strip_suffix(".md").unwrap_or(n);
        if n.is_empty() {
            "Tasks"
        } else {
            n
        }
    }
}

/// An event deleted here that the server still has.
#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
pub struct PendingDelete {
    pub calendar: u64,
    pub href: String,
    pub etag: Option<String>,
}

impl Account {
    /// The service's name, as a synced list's title starts with it.
    pub fn service(&self) -> &'static str {
        if self.vault.is_some() {
            "Obsidian"
        } else if self.todoist {
            "Todoist"
        } else if self.clickup {
            "ClickUp"
        } else if self.github {
            "GitHub"
        } else if self.nextcloud {
            "Nextcloud"
        } else if self.google {
            "Google"
        } else if self.microsoft {
            "Microsoft"
        } else if self.proton {
            "Proton"
        } else {
            "CalDAV"
        }
    }
    /// The glyph its task lists show unless one is picked: the service's
    /// logo, or a server for one reached by its address.
    pub fn icon(&self) -> &'static str {
        use crate::icons;
        if self.vault.is_some() {
            icons::OBSIDIAN
        } else if self.todoist {
            icons::TODOIST
        } else if self.clickup {
            icons::CLICKUP
        } else if self.github {
            icons::GITHUB
        } else if self.nextcloud {
            icons::NEXTCLOUD
        } else {
            icons::SERVER
        }
    }

    /// A service of tasks alone, whose collections are all task lists:
    /// Todoist, ClickUp, GitHub or a vault.
    pub fn tasks_only(&self) -> bool {
        self.todoist || self.clickup || self.github || self.vault.is_some()
    }

    /// "name @ server" for lists.
    pub fn label(&self) -> String {
        if self.google || self.microsoft || self.proton || self.tasks_only() {
            return self.username.clone();
        }
        let host = self
            .server
            .split("://")
            .last()
            .unwrap_or("")
            .split('/')
            .next()
            .unwrap_or("");
        format!("{} @ {}", self.username, host)
    }
}

impl Calendar {
    /// Kept on this computer only: not subscribed and not synced.
    pub fn is_local(&self) -> bool {
        self.url.is_none() && self.account.is_none()
    }
    /// A synced calendar whose server takes changes.
    pub fn is_synced_writable(&self) -> bool {
        self.account.is_some() && !self.read_only
    }
    /// Events can be made and changed in it.
    pub fn writable(&self) -> bool {
        self.is_local() || self.is_synced_writable()
    }
}

/// Something whose last sync failed.
#[derive(Clone, Debug, PartialEq)]
pub struct SyncTrouble {
    pub name: String,
    pub why: String,
    /// when it was last read, as shown
    pub last: Option<String>,
}

#[derive(Clone, Serialize, Deserialize, Default, Debug, PartialEq)]
pub struct Event {
    pub id: u64,
    pub title: String,
    pub start: NaiveDateTime,
    pub end: NaiveDateTime,
    pub all_day: bool,
    /// id of its calendar
    pub calendar: u64,
    pub notes: String,
    /// where it happens; sent to the server with the event
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<Place>,
    pub task_id: Option<u64>,
    /// own colour, chosen from the right-click menu
    #[serde(default)]
    pub color: Option<[u8; 3]>,
    /// came from a subscribed calendar
    #[serde(default)]
    pub remote: bool,
    /// UID of the event on the server
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uid: Option<String>,
    /// which occurrence of a repeating event this is
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recurrence_id: Option<String>,
    /// where it lives on the server
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub href: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub etag: Option<String>,
    /// the event as the server sent it, so nothing is lost when writing back
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw: Option<String>,
    /// changed here and not yet sent to the server
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub dirty: bool,
    /// set aside here: still shown, greyed, and other blocks may sit on it.
    /// Kept in this app only, never sent to a server.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub skipped: bool,
    /// notes of one's own, kept in this app only: the way to write on an
    /// event whose own notes can't be changed here
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub side_notes: String,
    /// its own buffer time, in place of its calendar's; kept in this app only
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub buffer: Option<EventBuffer>,
    /// the reminders set on it where it comes from, in minutes before its
    /// start. Read only: they are never changed there
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub alarms: Vec<i64>,
    /// the repeat it was laid out from: the copies one repeat made share
    /// it, so an edit can reach the rest of them. Kept in this app only
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub series: Option<u64>,
}

/// Which events of a repeat an edit reaches.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SeriesScope {
    /// the one being edited
    This,
    /// it and the ones after it, which become a repeat of their own
    Following,
    /// every one of them
    All,
}

impl Event {
    /// Takes what the event window edits from `n`. What came in from the
    /// server while the window was open (its version) and whether it is
    /// skipped stay.
    pub fn take_edits(&mut self, n: Event) {
        self.title = n.title;
        self.color = n.color;
        self.start = n.start;
        self.end = n.end;
        self.all_day = n.all_day;
        self.calendar = n.calendar;
        self.notes = n.notes;
        self.place = n.place;
        self.side_notes = n.side_notes;
        self.buffer = n.buffer;
    }
    /// Takes what was changed from `base` to `new` into another event of
    /// the same repeat: the fields that changed, and for a change of time
    /// the new clock time and length, on its own day moved by as many days
    /// as the edited one moved. What it had of its own otherwise stays.
    pub fn take_series_edits(&mut self, base: &Event, new: &Event) {
        macro_rules! take {
            ($($f:ident),*) => { $( if new.$f != base.$f { self.$f = new.$f.clone(); } )* };
        }
        take!(title, color, calendar, notes, place, side_notes, buffer);
        if (new.start, new.end, new.all_day) != (base.start, base.end, base.all_day) {
            let day = self.start.date() + (new.start.date() - base.start.date());
            self.all_day = new.all_day;
            self.start = day.and_time(new.start.time());
            self.end = self.start + (new.end - new.start);
        }
    }
    /// Forgets where the event lives on a server: it becomes a new event
    /// of one's own.
    pub fn detach(&mut self) {
        self.remote = false;
        self.dirty = false;
        (self.uid, self.recurrence_id, self.href, self.etag, self.raw) =
            (None, None, None, None, None);
    }
    /// The parts a server keeps are the same in both.
    pub fn same_content(&self, o: &Event) -> bool {
        self.title == o.title
            && self.start == o.start
            && self.end == o.end
            && self.all_day == o.all_day
            && self.notes == o.notes
            && self.place == o.place
    }
    pub fn minutes(&self) -> i64 {
        (self.end - self.start).num_minutes()
    }
}

/// Names an event on a server.
#[derive(Clone, Debug, PartialEq)]
pub enum RemoteKey {
    /// UID and, for one occurrence of a repeating event, which one
    Uid(String, Option<String>),
    /// address of the whole event, with all its occurrences
    Href(String),
}

impl RemoteKey {
    pub fn matches(&self, e: &Event) -> bool {
        match self {
            RemoteKey::Uid(uid, rid) => e.uid.as_ref() == Some(uid) && &e.recurrence_id == rid,
            RemoteKey::Href(h) => e.href.as_ref() == Some(h),
        }
    }
}
