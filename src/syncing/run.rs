//! Starting a sync: of a feed, of an account, of all that are due. The
//! core's `SyncEngine` makes the jobs; they run in the background.

use super::*;

impl App {
    /// Fetches one subscribed calendar in the background.
    pub fn sync_feed(&mut self, ctx: &egui::Context, cal: u64) {
        if self.shot.is_some() {
            return;
        }
        let job = self.sync.feed(&self.data, cal, Self::now());
        self.run_job(ctx, job);
    }

    /// Asks an account's server which calendars it has; their events are
    /// pulled once the answer is in. `password` is given on first sign-in,
    /// and kept in the keyring if the server takes it.
    pub fn sync_account(&mut self, ctx: &egui::Context, account: u64, password: Option<String>) {
        if self.shot.is_some() {
            return;
        }
        let job = self.sync.account(&self.data, account, password);
        self.run_job(ctx, job);
    }

    /// Sends what was changed here and pulls the shown calendars and task
    /// lists of an account, one after the other.
    pub fn pull_account(&mut self, ctx: &egui::Context, account: u64) {
        if self.shot.is_some() {
            return;
        }
        let job = self.sync.pull(&mut self.data, account, Self::now());
        self.run_job(ctx, job);
    }

    /// Refreshes everything now, whatever failed before.
    pub fn sync_all(&mut self, ctx: &egui::Context) -> usize {
        self.sync.backoff.clear();
        self.sync_due(ctx, f64::MAX)
    }

    /// Refreshes everything now, and reads all the accounts hold instead of
    /// only what changed there.
    pub fn sync_again(&mut self, ctx: &egui::Context) -> usize {
        self.sync.read_again(&self.data);
        self.sync_all(ctx)
    }

    /// Refreshes what is not waiting after a failure.
    pub fn sync_due(&mut self, ctx: &egui::Context, time: f64) -> usize {
        let (feeds, accounts) = self.sync.due(&self.data, time);
        for id in &feeds {
            self.sync_feed(ctx, *id);
        }
        for id in &accounts {
            self.sync_account(ctx, *id, None);
        }
        feeds.len() + accounts.len()
    }

    /// Brings the tasks kept in a synced calendar in as a task list, or
    /// takes that list away again. The server keeps its tasks either way.
    pub fn set_calendar_tasks(&mut self, ctx: &egui::Context, cal: u64, on: bool) {
        let Some(c) = self.data.calendar(cal).cloned() else {
            return;
        };
        let (Some(account), Some(remote_id)) = (c.account, c.remote_id.clone()) else {
            return;
        };
        if on && !self.data.calendar_tasks_on(cal) {
            self.data
                .add_synced_list(account, remote_id, &c.name, Some(c.color), c.read_only);
            self.reshadow();
            self.commit();
            self.pull_account(ctx, account);
        } else if !on {
            let lists: Vec<u64> = self
                .data
                .lists
                .iter()
                .filter(|l| l.account == Some(account) && l.remote_id.as_ref() == Some(&remote_id))
                .map(|l| l.id)
                .collect();
            for l in lists {
                self.data.remove_synced_list(l);
            }
            self.reshadow();
            self.commit();
        }
    }
}
