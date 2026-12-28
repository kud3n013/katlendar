//! The window's side of syncing: signing in, running the core's sync jobs
//! on background threads, and showing what came of them.

use crate::model::*;
use crate::sync;
use crate::*;
use eframe::egui;

mod connect;
mod edits;
#[cfg(test)]
mod live;
mod run;
mod take;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod undo_tests;

/// What a background thread hands back to the window.
pub enum SyncDone {
    /// a sync job got somewhere; `SyncEngine::take` takes it in
    Engine(sync::Report),
    /// a private link was read from the keyring
    Link {
        cal: u64,
        res: Result<String, String>,
    },
    /// a private link was put into the keyring
    LinkKept { cal: u64, res: Result<(), String> },
    /// Nextcloud's sign-in page is open in the browser
    NextcloudOpened { login: String },
    /// the person signed in on Nextcloud's page, or it failed
    NextcloudDone {
        res: Result<sync::nextcloud::Granted, sync::SyncError>,
    },
    /// the person signed in on Google's page, or it failed
    GoogleDone {
        res: Result<GoogleGrant, sync::SyncError>,
    },
    /// GitHub wants the code typed on this page, or a repository chosen
    GitHubStep { step: GitHubStep, page: String },
    /// the person signed in to GitHub, or it failed
    GitHubDone {
        res: Result<sync::oauth::Tokens, sync::SyncError>,
    },
    /// a sign-in to Proton went through, wants a check first, or failed
    ProtonDone {
        username: String,
        res: Result<sync::proton::SignIn, sync::SyncError>,
    },
    /// GitHub was asked for a newer release
    Update {
        res: Result<Option<crate::update::Release>, String>,
    },
    /// the private feedback report was sent, or could not be sent
    Feedback(Result<String, String>),
}

/// What the person is to do on GitHub's page.
#[derive(Clone, PartialEq)]
pub enum GitHubStep {
    /// type this code
    Code(String),
    /// choose what katlendar may see
    Choose,
}

pub struct GoogleGrant {
    microsoft: bool,
    email: String,
    client_id: String,
    /// what goes into the keyring: refresh token and client secret
    secret: String,
    access: String,
    expires_in: u64,
}

impl App {
    /// Runs `work` on a background thread and hands its result to the
    /// window, which is woken to take it in.
    pub fn in_background(
        &self,
        ctx: &egui::Context,
        work: impl FnOnce(&dyn Fn(SyncDone)) + Send + 'static,
    ) {
        let (tx, ctx) = (self.sync_tx.clone(), ctx.clone());
        crate::worker::spawn("sync", move || {
            work(&|done| {
                let _ = tx.send(done);
                ctx.request_repaint();
            });
        });
    }

    /// Runs a sync job in the background.
    pub fn run_job(&self, ctx: &egui::Context, job: Option<sync::Job>) {
        if let Some(job) = job {
            self.in_background(ctx, move |send| job.run(&|r| send(SyncDone::Engine(r))));
        }
    }
}
