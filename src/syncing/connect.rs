//! Adding and removing calendars and accounts: links, sign-ins and sign-outs.

use super::*;
use crate::api::{Command, Outcome};
use crate::strings::{tr, trf};

impl App {
    /// Starts subscribing to the link typed in preferences.
    pub fn subscribe(&mut self, ctx: &egui::Context) {
        let url = match ics::normalize_url(&self.sub_url) {
            Ok(u) => u,
            Err(e) => return self.say(ctx, e, false),
        };
        if self
            .data
            .calendars
            .iter()
            .any(|c| c.url.as_deref() == Some(url.as_str()))
        {
            return self.say(
                ctx,
                tr("You are already subscribed to this calendar"),
                false,
            );
        }
        let name = self.sub_name.trim();
        let n = self
            .data
            .calendars
            .iter()
            .filter(|c| c.url.is_some())
            .count();
        let id = self.data.new_id();
        self.data.calendars.push(Calendar {
            id,
            read_only: true,
            name: if name.is_empty() {
                ics::default_name(&url)
            } else {
                name.to_string()
            },
            color: EVENT_COLORS[(6 + n) % EVENT_COLORS.len()].0,
            visible: true,
            url: Some(url.clone()),
            ..Default::default()
        });
        self.sub_url.clear();
        self.sub_name.clear();
        self.commit();
        self.keep_private_links(ctx);
        self.sync_feed(ctx, id);
    }

    /// A Proton link holds the keys to its calendar: it is moved into the
    /// keyring, and links already there are read back.
    pub fn keep_private_links(&mut self, ctx: &egui::Context) {
        if self.shot.is_some() {
            return;
        }
        let allow_file = self.data.prefs.plaintext_secrets;
        for c in &self.data.calendars {
            let (id, Some(url)) = (c.id, c.url.clone()) else {
                continue;
            };
            if c.url_secret && url == SECRET_URL {
                self.in_background(ctx, move |send| {
                    send(SyncDone::Link {
                        cal: id,
                        res: secrets::get(&secrets::feed_key(id), allow_file),
                    })
                });
            } else if !c.url_secret && ics::is_proton(&url) {
                self.in_background(ctx, move |send| {
                    send(SyncDone::LinkKept {
                        cal: id,
                        res: secrets::set(&secrets::feed_key(id), &url, allow_file),
                    })
                });
            }
        }
    }

    /// Puts the private links of these calendars into the keyring again.
    pub fn keep_links_of(&mut self, ctx: &egui::Context, cals: &[u64]) {
        if self.shot.is_some() {
            return;
        }
        let allow_file = self.data.prefs.plaintext_secrets;
        for c in self.data.calendars.iter().filter(|c| cals.contains(&c.id)) {
            let (id, Some(url)) = (c.id, c.url.clone().filter(|u| u != SECRET_URL)) else {
                continue;
            };
            self.in_background(ctx, move |send| {
                send(SyncDone::LinkKept {
                    cal: id,
                    res: secrets::set(&secrets::feed_key(id), &url, allow_file),
                })
            });
        }
    }

    /// Removes a calendar, as one undo step, forgets its private link, and
    /// says so.
    pub fn drop_calendar(&mut self, ctx: &egui::Context, id: u64) {
        let r = self.act(Command::RemoveCalendar { id });
        if matches!(
            r,
            Ok(Outcome::CalendarRemoved {
                forget_link: true,
                ..
            })
        ) && self.shot.is_none()
        {
            self.in_background(ctx, move |send| {
                if secrets::delete(&secrets::feed_key(id)).is_err() {
                    send(SyncDone::NotForgotten);
                }
            });
        }
        self.close_removed();
        self.tell(ctx, &r);
    }

    /// Nothing stays open or selected of what went with a calendar or an
    /// account.
    fn close_removed(&mut self) {
        self.confirm_remove = None;
        self.selected = None;
        self.editor = None;
        let lists = &self.data.lists;
        let gone =
            |t: &crate::TaskEdit| t.task.list != 0 && lists.iter().all(|l| l.id != t.task.list);
        if self.task_editor.as_ref().is_some_and(gone) {
            self.task_editor = None;
        }
    }

    /// Signs in to the server typed in preferences.
    pub fn connect_account(&mut self, ctx: &egui::Context) {
        let (server, user) = (
            self.acct_server.trim().to_string(),
            self.acct_user.trim().to_string(),
        );
        if server.is_empty() || user.is_empty() || self.acct_pass.is_empty() {
            self.acct_error =
                Some(tr("Fill in the server address, the user name and the app password.").into());
            return;
        }
        if self
            .data
            .accounts
            .iter()
            .any(|a| a.server == server && a.username == user)
        {
            self.acct_error = Some(tr("This account is already connected.").into());
            return;
        }
        self.acct_error = None;
        let id = self.data.new_id();
        self.data.accounts.push(Account {
            id,
            server,
            username: user,
            ..Default::default()
        });
        // the password leaves the form at once; it is kept only once it worked
        let pass = std::mem::take(&mut self.acct_pass);
        self.sync_account(ctx, id, Some(pass));
    }

    /// Connects Todoist with the API token pasted in preferences. The
    /// token leaves the form at once, and is kept in the keyring only once
    /// Todoist took it.
    pub fn connect_todoist(&mut self, ctx: &egui::Context) {
        if self.acct_pass.trim().is_empty() {
            self.acct_error = Some(tr("Paste your Todoist API token first.").into());
            return;
        }
        if self.data.accounts.iter().any(|a| a.todoist) {
            self.acct_error = Some(tr("A Todoist account is already connected.").into());
            return;
        }
        if self.shot.is_some() {
            return;
        }
        self.acct_error = None;
        let id = self.data.new_id();
        self.data.accounts.push(Account {
            id,
            server: sync::todoist::API.into(),
            username: "Todoist".into(),
            todoist: true,
            ..Default::default()
        });
        let token = std::mem::take(&mut self.acct_pass).trim().to_string();
        self.sync_account(ctx, id, Some(token));
    }

    /// Connects ClickUp with the personal API token pasted in preferences,
    /// as Todoist is: the token leaves the form at once, and is kept in the
    /// keyring only once ClickUp took it. A token that does not start with
    /// `pk_` is tried all the same; if ClickUp refuses it, the form says
    /// where the personal one is.
    pub fn connect_clickup(&mut self, ctx: &egui::Context) {
        if self.acct_pass.trim().is_empty() {
            self.acct_error = Some(tr("Paste your ClickUp API token first.").into());
            return;
        }
        if self.data.accounts.iter().any(|a| a.clickup) {
            self.acct_error = Some(tr("A ClickUp account is already connected.").into());
            return;
        }
        if self.shot.is_some() {
            return;
        }
        self.acct_error = None;
        let id = self.data.new_id();
        self.data.accounts.push(Account {
            id,
            server: sync::clickup::API.into(),
            username: "ClickUp".into(),
            clickup: true,
            ..Default::default()
        });
        let token = std::mem::take(&mut self.acct_pass).trim().to_string();
        self.sync_account(ctx, id, Some(token));
    }

    /// Signs in to GitHub with a code typed on its page in the browser, and
    /// waits until katlendar's app may see a repository: with none there is
    /// nothing to show. An account connected already keeps its tasks.
    pub fn sign_in_github(&mut self, ctx: &egui::Context) {
        if self.shot.is_some() || self.nextcloud_wait.is_some() {
            return;
        }
        self.acct_error = None;
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.nextcloud_wait = Some((String::new(), stop.clone()));
        self.in_background(ctx, move |send| {
            let shown = |code: &str, page: &str| {
                send(SyncDone::GitHubStep {
                    step: GitHubStep::Code(code.into()),
                    page: page.into(),
                });
            };
            let app = sync::github::app();
            let res = sync::oauth::device(&app, &shown, &stop).and_then(|t| {
                if t.refresh.is_none() {
                    return Err(sync::SyncError::Other(
                        tr("GitHub signed you in but gave nothing to stay signed in with. Try again.").into(),
                    ));
                }
                let choose = || {
                    send(SyncDone::GitHubStep {
                        step: GitHubStep::Choose,
                        page: sync::github::INSTALL_PAGE.into(),
                    });
                };
                let github = sync::github::GitHub::new(&t.access);
                github.wait_installed(&choose, &stop, NEXTCLOUD_WAIT_S)?;
                Ok(t)
            });
            send(SyncDone::GitHubDone { res });
        });
    }

    /// Keeps a sign-in to GitHub: for the account connected already, or for
    /// a new one.
    pub(super) fn keep_github(&mut self, ctx: &egui::Context, t: sync::oauth::Tokens) {
        let old = self.data.accounts.iter().find(|a| a.github).map(|a| a.id);
        if old.is_some_and(|id| self.sync.syncing.contains(&id)) {
            self.acct_error =
                Some(tr("GitHub is syncing right now. Try again in a moment.").into());
            return;
        }
        let id = old.unwrap_or_else(|| self.new_github());
        let lasts = std::time::Duration::from_secs(t.expires_in.saturating_sub(60));
        if let Ok(mut cache) = self.sync.tokens.lock() {
            cache.insert(id, (t.access, std::time::Instant::now() + lasts));
        }
        self.sync.backoff.remove(&id);
        self.sub_kind = 0;
        let secret = sync::google::pack(&t.refresh.unwrap_or_default(), "");
        self.sync_account(ctx, id, Some(secret));
    }

    fn new_github(&mut self) -> u64 {
        let id = self.data.new_id();
        self.data.accounts.push(Account {
            id,
            server: sync::github::API.into(),
            username: "GitHub".into(),
            github: true,
            ..Default::default()
        });
        id
    }

    /// Connects GitHub with the access token pasted in preferences, as
    /// Todoist is: the token leaves the form at once, and is kept in the
    /// keyring only once GitHub took it. With an account connected already,
    /// the token takes the place of its old one, and the tasks stay.
    pub fn connect_github(&mut self, ctx: &egui::Context) {
        if self.acct_pass.trim().is_empty() {
            self.acct_error = Some(tr("Paste your GitHub access token first.").into());
            return;
        }
        let old = self.data.accounts.iter().find(|a| a.github).map(|a| a.id);
        if old.is_some_and(|id| self.sync.syncing.contains(&id)) {
            self.acct_error =
                Some(tr("GitHub is syncing right now. Try again in a moment.").into());
            return;
        }
        if self.shot.is_some() {
            return;
        }
        self.acct_error = None;
        if let Some(id) = old {
            let token = std::mem::take(&mut self.acct_pass).trim().to_string();
            self.sync.backoff.remove(&id);
            self.sync_account(ctx, id, Some(token));
            return;
        }
        let id = self.new_github();
        let token = std::mem::take(&mut self.acct_pass).trim().to_string();
        self.sync_account(ctx, id, Some(token));
    }

    /// Connects the folder of Obsidian notes chosen in preferences. Nothing
    /// is signed in to; an empty password only says it is the first time.
    pub fn connect_vault(&mut self, ctx: &egui::Context) {
        match sync::vault::new_account(&self.data, self.vault_form.clone()) {
            Ok(account) if self.shot.is_none() => {
                self.acct_error = None;
                let id = self.data.new_id();
                self.data.accounts.push(Account { id, ..account });
                self.sync_account(ctx, id, Some(String::new()));
            }
            Ok(_) => {}
            Err(why) => self.acct_error = Some(why),
        }
    }

    /// Reads a connected folder another way from now on: which of its notes
    /// and lines are tasks. The notes stay as they are; tasks that are none
    /// any more leave the list.
    pub fn set_vault_options(&mut self, ctx: &egui::Context, id: u64, mut opts: VaultOptions) {
        opts.tidy();
        let Some(old) = self.data.account_mut(id).and_then(|a| a.vault.as_mut()) else {
            return;
        };
        if *old != opts {
            *old = opts;
            self.commit();
            self.pull_account(ctx, id);
        }
    }

    /// Signs out: the calendars go, and the password leaves the keyring. No
    /// undo step, as the password is gone for good.
    pub fn remove_account(&mut self, ctx: &egui::Context, id: u64) {
        let gone = self.data.account(id).cloned();
        let name = gone.as_ref().map(|a| a.label());
        self.data.remove_account(id);
        let allow_file = self.data.prefs.plaintext_secrets;
        // a vault has nothing in the keyring
        let vault = gone.as_ref().is_some_and(|a| a.vault.is_some());
        self.sync.unsaved.remove(&id);
        if self.shot.is_none() && !vault {
            let sign_ins = self.sync.sign_ins.clone();
            self.in_background(ctx, move |send| {
                // the newest, which may not be in the keyring
                let kept = sign_ins.take(id, allow_file);
                // a Nextcloud app password is taken back at the server too
                // a Google sign-in likewise
                // a Proton session is ended there as well
                if let Some((uid, refresh, _)) = gone
                    .as_ref()
                    .filter(|a| a.proton)
                    .and_then(|_| sync::proton::unpack(kept.as_ref().ok()?))
                {
                    if let Ok((access, _)) =
                        sync::proton::refresh(sync::proton::API, &uid, &refresh)
                    {
                        sync::proton::sign_out(sync::proton::API, &uid, &access);
                    }
                }
                if let Some(a) = gone.filter(|a| a.nextcloud || a.google) {
                    if let Ok(pass) = &kept {
                        match sync::google::unpack(pass).filter(|_| a.google) {
                            Some((refresh, _)) => sync::google::revoke(&refresh),
                            None => sync::nextcloud::revoke(&a.server, &a.username, pass),
                        }
                    }
                }
                if secrets::delete(&secrets::account_key(id)).is_err() {
                    send(SyncDone::NotForgotten);
                }
            });
        }
        self.commit();
        self.close_removed();
        if let Some(name) = name {
            let text = if vault {
                trf("Disconnected {}", &[&name])
            } else {
                trf("Signed out of {}", &[&name])
            };
            self.say(ctx, text, false);
        }
    }

    /// Signs in to a Nextcloud server through its own page in the
    /// browser. The page is opened, and the server is asked every two
    /// seconds whether the person is through, for up to five minutes.
    pub fn connect_nextcloud(&mut self, ctx: &egui::Context) {
        let server = self.acct_server.trim().to_string();
        if server.is_empty() {
            self.acct_error = Some(tr("Fill in the server address first.").into());
            return;
        }
        if self.shot.is_some() || self.nextcloud_wait.is_some() {
            return;
        }
        self.acct_error = None;
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.nextcloud_wait = Some((String::new(), stop.clone()));
        self.in_background(ctx, move |send| {
            use std::sync::atomic::Ordering;
            let res = sync::nextcloud::start(&server).and_then(|pending| {
                crate::platform::open_url(&pending.login);
                send(SyncDone::NextcloudOpened {
                    login: pending.login.clone(),
                });
                let began = std::time::Instant::now();
                loop {
                    std::thread::sleep(std::time::Duration::from_secs(2));
                    if stop.load(Ordering::Relaxed) {
                        return Err(sync::SyncError::Other(tr("Sign-in was called off.").into()));
                    }
                    if began.elapsed().as_secs() > NEXTCLOUD_WAIT_S {
                        return Err(sync::SyncError::Other(
                            tr("Nobody signed in within five minutes. Try again.").into(),
                        ));
                    }
                    if let Some(g) = sync::nextcloud::poll(&pending)? {
                        return Ok(g);
                    }
                }
            });
            send(SyncDone::NextcloudDone { res });
        });
    }

    /// Signs in to Google through its page in the browser, as katlendar's
    /// own client or the one the person brought.
    pub fn connect_google(&mut self, ctx: &egui::Context) {
        let email = self.g_email.trim().to_string();
        let secret = if self.g_client_id.trim().is_empty() {
            String::new()
        } else {
            self.g_secret.trim().to_string()
        };
        let client_id = sync::google::client_id(&self.g_client_id);
        let Some(client_id) = client_id.filter(|_| email.contains('@')) else {
            self.acct_error = Some(if sync::google::CLIENT_ID.is_empty() {
                tr("Fill in your Google address and the client ID of your Google Cloud project.")
            } else {
                tr("Fill in your Google address.")
            }.into());
            return;
        };
        if self.shot.is_some() || self.nextcloud_wait.is_some() {
            return;
        }
        self.acct_error = None;
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.nextcloud_wait = Some((String::new(), stop.clone()));
        self.in_background(ctx, move |send| {
            let app = sync::google::app(&client_id, &secret, &email);
            let opened = |url: &str| {
                crate::platform::open_url(url);
                send(SyncDone::NextcloudOpened { login: url.to_string() });
            };
            let res = sync::oauth::authorize(&app, &opened, &stop, NEXTCLOUD_WAIT_S).and_then(|t| match t.refresh {
                Some(r) => Ok(GoogleGrant { microsoft: false, email, client_id, secret: sync::google::pack(&r, &secret), access: t.access, expires_in: t.expires_in }),
                None => Err(sync::SyncError::Other(tr("Google signed you in but gave nothing to stay signed in with. Remove Katlendar under your Google account’s third-party access, then try again.").into())),
            });
            send(SyncDone::GoogleDone { res });
        });
    }

    /// Signs in to Microsoft through its page in the browser, as
    /// katlendar's app registration or the one the person brought.
    pub fn connect_microsoft(&mut self, ctx: &egui::Context) {
        let email = self.ms_email.trim().to_string();
        let client_id = sync::graph::client_id(&self.ms_client_id);
        let Some(client_id) = client_id.filter(|_| email.contains('@')) else {
            self.acct_error = Some(
                if sync::graph::CLIENT_ID.is_empty() {
                    tr("Fill in your Microsoft address and the client ID of your app registration.")
                } else {
                    tr("Fill in your Microsoft address.")
                }
                .into(),
            );
            return;
        };
        if self.shot.is_some() || self.nextcloud_wait.is_some() {
            return;
        }
        self.acct_error = None;
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.nextcloud_wait = Some((String::new(), stop.clone()));
        self.in_background(ctx, move |send| {
            let app = sync::graph::app(&client_id, &email);
            let opened = |url: &str| {
                crate::platform::open_url(url);
                send(SyncDone::NextcloudOpened { login: url.to_string() });
            };
            let res = sync::oauth::authorize(&app, &opened, &stop, NEXTCLOUD_WAIT_S).and_then(|t| match t.refresh {
                Some(r) => Ok(GoogleGrant { microsoft: true, email, client_id, secret: sync::google::pack(&r, ""), access: t.access, expires_in: t.expires_in }),
                None => Err(sync::SyncError::Other(tr("Microsoft signed you in but gave nothing to stay signed in with. Check that the app registration allows the offline_access permission.").into())),
            });
            send(SyncDone::GoogleDone { res });
        });
    }

    /// Signs in to Proton with what the form holds. The password is used
    /// for this one sign-in and not kept.
    pub fn connect_proton(&mut self, ctx: &egui::Context) {
        let username = self.pr_user.trim().to_string();
        if username.is_empty() || self.pr_pass.is_empty() {
            self.acct_error = Some(tr("Fill in your Proton address and password.").into());
            return;
        }
        if self.shot.is_some() || self.pr_busy {
            return;
        }
        self.acct_error = None;
        self.pr_busy = true;
        let (pass, code, second, human) = (
            self.pr_pass.clone(),
            self.pr_code.clone(),
            self.pr_second.clone(),
            self.pr_human.clone(),
        );
        self.in_background(ctx, move |send| {
            let res = sync::proton::sign_in(
                sync::proton::API,
                &username,
                &pass,
                &code,
                &second,
                human.as_deref(),
            );
            send(SyncDone::ProtonDone { username, res });
        });
    }

    pub fn cancel_nextcloud(&mut self) {
        self.github_step = None;
        if let Some((_, stop)) = self.nextcloud_wait.take() {
            stop.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }
}
