//! Noting what changed here, so it can be sent to the server.

use super::*;

impl App {
    /// Remembers synced events and tasks as they are now; what differs
    /// from this later was changed here.
    pub fn reshadow(&mut self) {
        self.shadow = crate::edits::Shadow::of(&self.data);
    }

    /// Marks what was changed here to be sent to the server. Runs on every
    /// save.
    pub fn note_edits(&mut self) {
        if self.shadow.note(&mut self.data) {
            self.outbox_changed = Some(f64::NAN);
        }
    }

    /// Takes in how the changes sent to a server fared.
    /// Something was written to the server while it was removed or
    /// replaced here: the server's copy has to go too, or it would come
    /// back as a second one.
    pub fn forget_on_server(&mut self, cal: u64, href: String, etag: Option<String>) {
        match self.data.outbox.iter_mut().find(|d| d.calendar == cal && d.href == href) {
            // already to be deleted, but the write gave it a new version
            Some(d) => d.etag = etag,
            None => self.data.outbox.push(PendingDelete { calendar: cal, href, etag }),
        }
        self.outbox_changed = Some(f64::NAN);
    }
}
