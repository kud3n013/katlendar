//! Taking in what the background threads hand back.

use super::*;
use crate::strings::{tr, trf};

impl App {
    /// Takes in whatever the background work has finished.
    pub fn poll_sync(&mut self, ctx: &egui::Context) {
        let time = self.sync_time();
        // not in the middle of a drag: the block would be taken for the
        // server's where it is just then, and its move never be sent
        let dragging = self.drag.is_some() && ctx.input(|i| i.pointer.any_down());
        while let Some(done) = (!dragging).then(|| self.sync_rx.try_recv().ok()).flatten() {
            let before = self.data.clone();
            match done {
                SyncDone::Update { res } => self.take_update(res),
                SyncDone::Feedback(res) => {
                    if let Some(state) = &mut self.feedback {
                        state.sending = false;
                        state.result = Some(res);
                    }
                }
                SyncDone::Engine(report) => {
                    let quiet = self.found_nothing(&report);
                    if !self.take_report(ctx, report, time) || quiet {
                        continue;
                    }
                }
                SyncDone::NextcloudOpened { login } => {
                    if let Some(w) = &mut self.nextcloud_wait {
                        w.0 = login;
                    }
                }
                SyncDone::NextcloudDone { res } => {
                    if self.nextcloud_wait.take().is_none() {
                        continue; // called off meanwhile
                    }
                    match res {
                        Ok(g) => {
                            let (server, user) = (g.caldav(), g.username.clone());
                            if self
                                .data
                                .accounts
                                .iter()
                                .any(|a| a.server == server && a.username == user)
                            {
                                self.acct_error =
                                    Some(tr("This account is already connected.").into());
                            } else {
                                let id = self.data.new_id();
                                self.data.accounts.push(Account {
                                    id,
                                    server,
                                    username: user,
                                    nextcloud: true,
                                    ..Default::default()
                                });
                                self.sync_account(ctx, id, Some(g.app_password));
                            }
                        }
                        Err(e) => self.acct_error = Some(e.text()),
                    }
                }
                SyncDone::GoogleDone { res } => {
                    if self.nextcloud_wait.take().is_none() {
                        continue; // called off meanwhile
                    }
                    match res {
                        Ok(g) => {
                            let server = if g.microsoft {
                                format!("microsoft:{}", g.email.to_lowercase())
                            } else {
                                sync::google::server(&g.email)
                            };
                            if self.data.accounts.iter().any(|a| a.server == server) {
                                self.acct_error =
                                    Some(tr("This account is already connected.").into());
                            } else {
                                let id = self.data.new_id();
                                self.data.accounts.push(Account {
                                    id,
                                    server,
                                    username: g.email,
                                    google: !g.microsoft,
                                    microsoft: g.microsoft,
                                    client_id: Some(g.client_id),
                                    ..Default::default()
                                });
                                if let Ok(mut cache) = self.sync.tokens.lock() {
                                    cache.insert(
                                        id,
                                        (
                                            g.access,
                                            std::time::Instant::now()
                                                + std::time::Duration::from_secs(
                                                    g.expires_in.saturating_sub(60),
                                                ),
                                        ),
                                    );
                                }
                                self.g_secret.clear();
                                self.sub_kind = 0;
                                self.sync_account(ctx, id, Some(g.secret));
                            }
                        }
                        Err(e) => self.acct_error = Some(e.text()),
                    }
                }
                SyncDone::GitHubStep { step, page } => {
                    let Some(w) = &mut self.nextcloud_wait else {
                        continue; // called off meanwhile
                    };
                    if let GitHubStep::Code(code) = &step {
                        ctx.copy_text(code.clone());
                    }
                    crate::platform::open_url(&page);
                    w.0 = page;
                    self.github_step = Some(step);
                }
                SyncDone::GitHubDone { res } => {
                    self.github_step = None;
                    if self.nextcloud_wait.take().is_none() {
                        continue; // called off meanwhile
                    }
                    match res {
                        Ok(t) => self.keep_github(ctx, t),
                        Err(e) => self.acct_error = Some(e.text()),
                    }
                }
                SyncDone::ProtonDone { username, res } => {
                    self.pr_busy = false;
                    match res {
                        Ok(sync::proton::SignIn::Done(g)) => {
                            let server = format!("proton:{}", username.to_lowercase());
                            if self.data.accounts.iter().any(|a| a.server == server) {
                                self.acct_error =
                                    Some(tr("This account is already connected.").into());
                                crate::worker::spawn("sign-out", move || {
                                    sync::proton::sign_out(sync::proton::API, &g.uid, &g.access)
                                });
                            } else {
                                let id = self.data.new_id();
                                self.data.accounts.push(Account {
                                    id,
                                    server,
                                    username,
                                    proton: true,
                                    ..Default::default()
                                });
                                if let Ok(mut cache) = self.sync.tokens.lock() {
                                    cache.insert(id, (g.access, std::time::Instant::now()));
                                }
                                self.pr_pass.clear();
                                self.pr_code.clear();
                                self.pr_second.clear();
                                self.pr_human = None;
                                self.sub_kind = 0;
                                self.sync_account(
                                    ctx,
                                    id,
                                    Some(sync::proton::pack(&g.uid, &g.refresh, &g.key_pass)),
                                );
                            }
                        }
                        Ok(sync::proton::SignIn::Human { token, url }) => {
                            self.pr_human = Some(token);
                            crate::platform::open_url(&url);
                            self.acct_error = Some(tr("Proton asks for a check that you are human. Finish it on the page that opened in your browser, then press the sign-in button again.").into());
                        }
                        Err(e) => {
                            self.pr_human = None;
                            self.acct_error = Some(match e {
                                sync::SyncError::Auth => {
                                    tr("Proton refused the user name or password.").into()
                                }
                                e => e.text(),
                            });
                        }
                    }
                }
                SyncDone::Link { cal, res } => {
                    let Some(c) = self.data.calendar_mut(cal) else {
                        continue;
                    };
                    match res {
                        Ok(url) => {
                            c.url = Some(url);
                            self.sync_feed(ctx, cal);
                        }
                        Err(e) => {
                            c.error = Some(trf("Its private link could not be read. {}", &[&e]))
                        }
                    }
                }
                SyncDone::LinkKept { cal, res } => {
                    // without a keyring the link stays in data.json
                    if let Some(c) = self.data.calendar_mut(cal) {
                        c.url_secret = res.is_ok();
                    }
                }
                SyncDone::NotForgotten => {
                    self.say_later(
                        ctx,
                        tr("Its password or link may still be in secrets.json, which could not be changed"),
                    );
                    if let Some(t) = &mut self.toast {
                        (t.warn, t.life) = (true, 8.0);
                    }
                }
            }
            // what a server sent is not a change made here
            self.commit_synced(&before);
        }
        // a change made here goes out a moment later, so a burst of edits
        // travels together
        if let Some(at) = self.outbox_changed {
            // asked for on every frame until then: the next frame forgets what
            // this one asked for
            let wake = |s: f64| {
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(s.max(0.0) + 0.1))
            };
            if at.is_nan() {
                self.outbox_changed = Some(time + PUSH_AFTER_S);
                wake(PUSH_AFTER_S);
            } else if time < at {
                wake(at - time);
            } else {
                self.outbox_changed = None;
                let accounts: Vec<u64> = self.data.accounts.iter().map(|a| a.id).collect();
                for a in accounts {
                    self.pull_account(ctx, a);
                }
            }
        }
        // on start, every 15 minutes, and when the window is come back to;
        // while it is minimised or closed to the tray only for the reminders
        let (focused, minimized) =
            ctx.input(|i| (i.focused, i.viewport().minimized.unwrap_or(false)));
        let no_window = crate::tray::CLOSES_TO_HIDE && self.hidden;
        let came_back =
            focused && !self.was_focused && time - self.last_auto_sync > SYNC_ON_FOCUS_S;
        // a vault is on this computer: it is looked at far more often, and
        // whenever the window is come back to, as from Obsidian
        let vault_wait = if focused && !self.was_focused {
            VAULT_LOOK_ON_FOCUS_S
        } else {
            VAULT_LOOK_S
        };
        self.was_focused = focused;
        if !self.synced_on_start {
            self.reshadow();
            self.keep_private_links(ctx);
        }
        if (!self.synced_on_start || time - self.last_auto_sync > SYNC_EVERY_S || came_back)
            && (!(minimized || no_window) || self.data.prefs.notify.on)
        {
            self.synced_on_start = true;
            self.last_auto_sync = time;
            self.last_vault_look = time;
            self.sync_due(ctx, time);
        } else if time - self.last_vault_look > vault_wait && !minimized {
            self.last_vault_look = time;
            let vaults: Vec<u64> = (self.data.accounts.iter())
                .filter(|a| a.vault.is_some())
                .map(|a| a.id)
                .collect();
            for a in vaults {
                self.pull_account(ctx, a);
            }
        }
    }

    /// Whether a report is a look at a vault that found nothing new, so
    /// there is nothing to save. There is one every minute.
    fn found_nothing(&self, report: &sync::Report) -> bool {
        let sync::Report::PulledTasks { list, res: Ok(d) } = report else {
            return false;
        };
        !d.full
            && d.tasks.is_empty()
            && d.deletes.is_empty()
            && self.data.is_vault_list(*list)
            && (self.data.lists.iter()).any(|l| l.id == *list && l.error.is_none())
    }

    /// Takes in what a sync job reported, says what came of it, and starts
    /// what follows. False when what it was about is gone meanwhile.
    pub fn take_report(&mut self, ctx: &egui::Context, report: sync::Report, time: f64) -> bool {
        let read = match &report {
            sync::Report::Pulled { cal: id, res } | sync::Report::PulledTasks { list: id, res } => {
                res.is_ok().then_some(*id)
            }
            _ => None,
        };
        let taken = self.sync.take(&mut self.data, report, Self::now(), time);
        // it was being read when everything was asked for again
        if let Some(id) = read.filter(|&id| self.sync.waits_to_be_read_again(id)) {
            let lists = self.data.lists.iter().find(|l| l.id == id);
            let account = match self.data.calendar(id) {
                Some(c) => c.account,
                None => lists.and_then(|l| l.account),
            };
            if let Some(a) = account {
                self.pull_account(ctx, a);
            }
        }
        if let Some(text) = taken.message() {
            self.say_later(ctx, text);
        }
        match taken {
            sync::Taken::Gone => return false,
            sync::Taken::Listed { account, first, .. } => {
                if first {
                    self.sub_kind = 0;
                    self.vault_form = VaultOptions::default();
                    self.acct_server.clear();
                    self.acct_user.clear();
                }
                self.pull_account(ctx, account);
            }
            sync::Taken::SignInFailed {
                server,
                user,
                tasks,
                error,
            } => {
                // nothing was kept: the form shows what went wrong
                if !tasks {
                    (self.acct_server, self.acct_user) = (server, user);
                }
                self.acct_error = Some(error);
            }
            sync::Taken::Pushed {
                outbox_changed: true,
                ..
            } => self.outbox_changed = Some(f64::NAN),
            _ => {}
        }
        true
    }
}
