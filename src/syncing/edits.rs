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
}
