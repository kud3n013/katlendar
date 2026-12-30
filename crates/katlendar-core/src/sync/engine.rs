//! Keeping calendars, task lists and accounts in step with their servers:
//! which are due, the work that talks to a server, and taking in what that
//! work reports. The window runs each [`Job`] on a background thread and
//! shows what [`SyncEngine::take`] says came of it; a command line runs them
//! one after the other with [`SyncEngine::sync_now`].

use super::{
    self as sync,
    caldav::CalDav,
    sign_ins::SignIns,
    vault::{Vault, VaultCache},
    Provider,
};
use crate::model::*;
use crate::strings::{tr, trf, trn};
use chrono::NaiveDateTime;
use std::collections::{HashMap, HashSet};

/// Access tokens of signed-in accounts: in memory only, shared with the
/// background threads. Each is kept with the time it runs out.
pub type TokenCache = std::sync::Arc<std::sync::Mutex<HashMap<u64, (String, std::time::Instant)>>>;

/// A connection to an account's server. `secret` is what the keyring
/// holds for it: an app password, or for Google the refresh token, from
/// which an access token is had when the last one has run out.
pub fn open_account(
    a: &Account,
    secret: &str,
    tokens: &TokenCache,
    sign_ins: &SignIns,
    allow_file: bool,
) -> Result<Box<dyn Provider>, sync::SyncError> {
    if a.proton {
        let (uid, refresh, key_pass) = sync::proton::unpack(secret).ok_or(sync::SyncError::Auth)?;
        let access = tokens
            .lock()
            .ok()
            .and_then(|t| t.get(&a.id).map(|(t, _)| t.clone()))
            .unwrap_or_default();
        // Proton hands out a new refresh token with every access token;
        // the newest is the one to keep
        let (id, cache, kept_uid, kept_pass) =
            (a.id, tokens.clone(), uid.clone(), key_pass.clone());
        let sign_ins = sign_ins.clone();
        let renewed = move |access: &str, refresh: &str| {
            if let Ok(mut c) = cache.lock() {
                c.insert(id, (access.to_string(), std::time::Instant::now()));
            }
            let newer = sync::proton::pack(&kept_uid, refresh, &kept_pass);
            sign_ins.renewed(id, &newer, allow_file);
        };
        return Ok(Box::new(sync::proton::Proton::new(
            &uid,
            &access,
            &refresh,
            &key_pass,
            Some(Box::new(renewed)),
        )));
    }
    if a.todoist {
        return Ok(Box::new(sync::todoist::Todoist::new(secret)));
    }
    if a.github {
        // a sign-in to the app, or a token the person made
        if sync::google::unpack(secret).is_none() {
            return Ok(Box::new(sync::github::GitHub::new(secret)));
        }
        let app = sync::github::app();
        let access = signed_in(a.id, &app, secret, tokens, sign_ins, allow_file)?;
        return Ok(Box::new(sync::github::GitHub::new(&access).signed_in()));
    }
    if a.clickup {
        return Ok(Box::new(sync::clickup::ClickUp::new(secret.to_string())));
    }
    if !a.google && !a.microsoft {
        return Ok(Box::new(CalDav::new(
            &a.server,
            &a.username,
            secret,
            a.home.clone(),
        )));
    }
    let (_, client_secret) = sync::google::unpack(secret).ok_or(sync::SyncError::Auth)?;
    let client_id = a.client_id.as_deref().unwrap_or("");
    let app = if a.microsoft {
        sync::graph::app(client_id, &a.username)
    } else {
        sync::google::app(client_id, &client_secret, &a.username)
    };
    let access = signed_in(a.id, &app, secret, tokens, sign_ins, allow_file)?;
    if a.microsoft {
        return Ok(Box::new(sync::graph::Graph::new(&access)));
    }
    let dav = CalDav::with_bearer(&a.server, &a.username, &access, a.home.clone());
    Ok(Box::new(sync::google::GoogleDav::new(dav, &access)))
}

/// The access token for what the keyring holds, with a renewed sign-in put
/// back into it.
fn signed_in(
    account: u64,
    app: &sync::oauth::OAuthApp,
    secret: &str,
    tokens: &TokenCache,
    sign_ins: &SignIns,
    allow_file: bool,
) -> Result<String, sync::SyncError> {
    let (refresh, client_secret) = sync::google::unpack(secret).ok_or(sync::SyncError::Auth)?;
    access_token(account, app, &refresh, tokens, &|newer| {
        let newer = sync::google::pack(newer, &client_secret);
        sign_ins.renewed(account, &newer, allow_file);
    })
}

/// The access token of a signed-in account: the one had before while it
/// lasts, or a new one for the refresh token. Microsoft and GitHub hand out
/// a new refresh token each time, and `keep` is given the newest.
fn access_token(
    account: u64,
    app: &sync::oauth::OAuthApp,
    refresh: &str,
    tokens: &TokenCache,
    keep: &dyn Fn(&str),
) -> Result<String, sync::SyncError> {
    let now = std::time::Instant::now();
    let cached = tokens.lock().ok().and_then(|t| {
        t.get(&account)
            .filter(|(_, until)| *until > now)
            .map(|(t, _)| t.clone())
    });
    if let Some(t) = cached {
        return Ok(t);
    }
    let t = sync::oauth::refresh(app, refresh)?;
    if let Some(newer) = t.refresh.filter(|r| *r != refresh) {
        keep(&newer);
    }
    if let Ok(mut cache) = tokens.lock() {
        let lasts = std::time::Duration::from_secs(t.expires_in.saturating_sub(60));
        cache.insert(account, (t.access.clone(), now + lasts));
    }
    Ok(t.access)
}

/// Why an account's sync failed, in words that say what to do.
pub fn account_error(a: Option<&Account>, e: &sync::SyncError) -> String {
    match (a, e) {
        (Some(a), sync::SyncError::Auth) if a.todoist => "Todoist refused the API token; it may have been reset. Sign out of this account here, then connect again with the new token.".into(),
        (Some(a), sync::SyncError::Auth) if a.clickup => tr("ClickUp refused the API token; it may have been regenerated. Sign out of this account here, then connect again with the new token.").into(),
        (Some(a), sync::SyncError::Auth) if a.github => tr("GitHub wants you to sign in again, or the token you pasted has expired. Connect again under Settings › Calendars › GitHub; don’t sign out first, and your tasks keep what you planned.").into(),
        (Some(a), sync::SyncError::Auth) if a.proton => "Proton wants you to sign in again (the session ended or the password changed): sign out of this account here, then sign in once more.".into(),
        (Some(a), sync::SyncError::Auth) if a.microsoft => "Microsoft wants you to sign in again: sign out of this account here, then sign in once more.".into(),
        (Some(a), sync::SyncError::Auth) if a.google => "Google wants you to sign in again: sign out of this account here, then sign in once more. While a Google Cloud project is in Testing, a sign-in lasts 7 days.".into(),
        _ => e.text(),
    }
}

/// What a [`Job`] reports as it goes.
pub enum Report {
    /// a calendar's events were read
    Pulled {
        cal: u64,
        res: Result<sync::Delta, sync::SyncError>,
    },
    /// an account's calendars were listed; `first` on signing in
    Listed {
        account: u64,
        first: bool,
        home: Option<String>,
        res: Result<Vec<sync::RemoteCalendar>, sync::SyncError>,
    },
    /// a task list's tasks were read
    PulledTasks {
        list: u64,
        res: Result<sync::Delta, sync::SyncError>,
    },
    /// changes made here were sent to the server
    Pushed {
        cal: u64,
        results: Vec<sync::PushResult>,
    },
    /// why an account's renewed sign-in could not be saved, or None once it
    /// could
    SignInKept {
        account: u64,
        unsaved: Option<String>,
    },
}

/// Work that talks to a server, made from the data as it was when the job
/// was made, so it can run on another thread. It reports each thing it
/// finishes; [`SyncEngine::take`] takes the reports in.
pub struct Job(Box<dyn FnOnce(&dyn Fn(Report)) + Send>);

impl Job {
    pub fn run(self, report: &dyn Fn(Report)) {
        (self.0)(report)
    }
}

/// What was changed or made here and not sent yet when its calendar or task
/// list went from the server: `events` were kept in the calendar `own`, and
/// `tasks` in the Inbox.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Kept {
    pub events: usize,
    pub tasks: usize,
    pub own: String,
}

impl Kept {
    fn message(&self) -> Option<String> {
        let mut said = vec![];
        if self.events > 0 {
            said.push(trn(self.events, "A calendar is no longer on the server. 1 event with unsent changes was kept in {1}.", "A calendar is no longer on the server. {} events with unsent changes were kept in {}.", &[&self.events, &self.own]));
        }
        if self.tasks > 0 {
            said.push(trn(self.tasks, "A task list is no longer on the server. 1 task with unsent changes was kept in the Inbox.", "A task list is no longer on the server. {} tasks with unsent changes were kept in the Inbox.", &[&self.tasks]));
        }
        (!said.is_empty()).then(|| said.join(" "))
    }
}

/// What came of a report, for whoever runs the sync to show or act on.
#[derive(Debug, PartialEq)]
pub enum Taken {
    /// what it was about is gone meanwhile; nothing changed
    Gone,
    /// taken in, with nothing to say
    Quiet,
    /// a subscribed calendar was read
    FeedPulled { name: String, count: usize },
    /// a subscribed calendar could not be read
    FeedFailed { name: String, error: String },
    /// an account's calendars and task lists were brought in line with the
    /// server's; they are pulled next. `count` is how many the server has;
    /// `kept` is what was not sent yet from those that are gone.
    Listed {
        account: u64,
        first: bool,
        count: usize,
        /// a service of tasks alone (Todoist, ClickUp, GitHub): what came are
        /// task lists, not calendars
        tasks: bool,
        kept: Kept,
    },
    /// a first sign-in did not go through, and the account was not kept
    SignInFailed {
        server: String,
        user: String,
        /// a service of tasks alone, signed in to with a pasted token, so
        /// there is no server or user name to put back in the form
        tasks: bool,
        error: String,
    },
    /// an account's renewed sign-in could not be saved: it lasts only as
    /// long as the app runs
    SignInNotSaved { name: String },
    /// changes sent to a server were taken in. `own` is the calendar a
    /// conflicting event's copy went to; `outbox_changed` says something
    /// new waits to be deleted on the server.
    Pushed {
        conflicts: usize,
        task_conflicts: usize,
        failed: Option<String>,
        own: String,
        outbox_changed: bool,
        /// what came of it in words of its own, in place of the ones for a
        /// conflict or a failure
        said: Option<String>,
    },
}

impl Taken {
    /// What to tell the person, if anything.
    pub fn message(&self) -> Option<String> {
        match self {
            Taken::FeedPulled { name, count } => Some(trn(*count, "{}: 1 event", "{}: {} events", &[name, count])),
            Taken::FeedFailed { name, error } => Some(trf("{}: {}", &[name, &sync::plain(error)])),
            Taken::Listed { first: true, count, tasks, .. } => Some(if *tasks {
                trn(*count, "Connected: 1 task list", "Connected: {} task lists", &[count])
            } else {
                trn(*count, "Connected: 1 calendar", "Connected: {} calendars", &[count])
            }),
            Taken::Listed { kept, .. } => kept.message(),
            Taken::SignInNotSaved { name } => Some(trf("The sign-in for {} could not be saved. Settings › Calendars says why.", &[name])),
            Taken::Pushed { said: Some(s), .. } => Some(s.clone()),
            Taken::Pushed { conflicts, own, .. } if *conflicts > 0 => {
                Some(trf("Conflict: the event was changed on the server, whose copy was kept. Your edit was saved as a copy in {}.", &[own]))
            }
            Taken::Pushed { task_conflicts, .. } if *task_conflicts > 0 => {
                Some(tr("Conflict: the task was changed on the server, whose copy was kept. Your edit was saved as a copy in the Inbox.").into())
            }
            Taken::Pushed { failed: Some(e), .. } => Some(trf("A change could not be sent and will be tried again. {}", &[&sync::plain(e)])),
            _ => None,
        }
    }
}

/// How a job reaches an account's server in place of the keyring and the
/// real service: a stand-in server in tests.
pub type Connect =
    std::sync::Arc<dyn Fn(&Account) -> Result<Box<dyn Provider>, sync::SyncError> + Send + Sync>;

/// What is being synced, and what waits after a failure. One per window or
/// command line; the jobs it makes share its access tokens.
#[derive(Default)]
pub struct SyncEngine {
    /// ids of the calendars, task lists and accounts being synced right now
    pub syncing: HashSet<u64>,
    /// after failures: how many in a row, and when to try again
    pub backoff: HashMap<u64, (u32, f64)>,
    pub tokens: TokenCache,
    pub sign_ins: SignIns,
    /// the accounts whose renewed sign-in could not be saved, and why
    pub unsaved: HashMap<u64, String>,
    /// when set, accounts are reached through it and no secret is read or
    /// kept; for tests
    pub connect: Option<Connect>,
    /// what was seen of the Obsidian vaults, so only changed notes are read
    pub vaults: VaultCache,
    /// calendars and task lists to read whole, not only what changed (see
    /// [`SyncEngine::read_again`]); true while that read is under way
    pub whole: HashMap<u64, bool>,
}

impl SyncEngine {
    /// How to reach an account without the keyring: a vault is a folder on
    /// this computer, with no secret to it.
    fn reach(&self, a: &Account) -> Option<Connect> {
        if self.connect.is_some() || a.vault.is_none() {
            return self.connect.clone();
        }
        let cache = self.vaults.clone();
        Some(std::sync::Arc::new(move |a: &Account| {
            Ok(Box::new(Vault::open(a, cache.clone())?) as Box<dyn Provider>)
        }))
    }

    /// Has the next pull of every account read all its calendars and task
    /// lists hold, for when what is here and what is there have drifted
    /// apart. It stays so until that read has worked. Subscribed calendars
    /// are read whole every time.
    pub fn read_again(&mut self, data: &Data) {
        let calendars = data.calendars.iter().filter(|c| c.account.is_some());
        let lists = data.lists.iter().filter(|l| l.account.is_some());
        let ids = calendars.map(|c| c.id).chain(lists.map(|l| l.id));
        self.whole = ids.map(|id| (id, false)).collect();
        self.vaults.read_again();
    }

    /// Whether it is yet to be read whole, and is not being read so now.
    pub fn waits_to_be_read_again(&self, id: u64) -> bool {
        self.whole.get(&id) == Some(&false)
    }

    /// Whether to read it whole now that its pull begins.
    fn whole_now(&mut self, id: u64) -> bool {
        self.whole.get_mut(&id).map(|w| *w = true).is_some()
    }

    /// A pull ended. Asked for while that pull was under way, or after one
    /// that failed, the whole read is still to come.
    fn whole_done(&mut self, id: u64, worked: bool) {
        if self.whole.get(&id) == Some(&true) {
            if worked {
                self.whole.remove(&id);
            } else {
                self.whole.insert(id, false);
            }
        }
    }

    /// Reads one subscribed calendar, unless it is being read already.
    pub fn feed(&mut self, data: &Data, cal: u64, now: NaiveDateTime) -> Option<Job> {
        let url = data
            .calendar(cal)
            .and_then(|c| c.url.clone())
            .filter(|u| u != SECRET_URL)?;
        if !self.syncing.insert(cal) {
            return None;
        }
        Some(Job(Box::new(move |send| {
            let res = sync::IcsFeed { url }.pull(&sync::RemoteCalendar::default(), None, now);
            send(Report::Pulled { cal, res });
        })))
    }

    /// Asks an account's server which calendars it has; their events are
    /// pulled once the answer is in. `password` is given on first sign-in,
    /// and kept in the keyring if the server takes it.
    pub fn account(&mut self, data: &Data, account: u64, password: Option<String>) -> Option<Job> {
        let a = data.account(account).cloned()?;
        if !self.syncing.insert(account) {
            return None;
        }
        let allow_file = data.prefs.plaintext_secrets;
        // a new token for a connected GitHub account replaces the old one:
        // GitHub's run out, and signing out would take the plans along
        let first = password.is_some() && !(a.github && a.home.is_some());
        let (tokens, sign_ins) = (self.tokens.clone(), self.sign_ins.clone());
        if let Some(connect) = self.reach(&a) {
            return Some(Job(Box::new(move |send| {
                let (home, res) = match connect(&a) {
                    Ok(mut dav) => {
                        let res = dav.list_calendars();
                        (dav.home(), res)
                    }
                    Err(e) => (None, Err(e)),
                };
                send(Report::Listed {
                    account,
                    first,
                    home,
                    res,
                });
            })));
        }
        Some(Job(Box::new(move |send| {
            let given = password.is_some();
            let pass = match password {
                Some(p) => Ok(p),
                None => sign_ins.get(account, allow_file),
            };
            let (home, res) = match pass {
                Err(e) => (None, Err(sync::SyncError::Other(e))),
                Ok(p) => match open_account(&a, &p, &tokens, &sign_ins, allow_file) {
                    Err(e) => (None, Err(e)),
                    Ok(mut dav) => {
                        let mut res = dav.list_calendars();
                        // another copy of katlendar may have renewed this
                        // sign-in, which ends the access token had here
                        if a.github && !given && matches!(res, Err(sync::SyncError::Auth)) {
                            let had = tokens.lock().ok().and_then(|mut t| t.remove(&account));
                            let newest = sign_ins.get(account, allow_file);
                            if let (Some(_), Ok(p)) = (had, newest) {
                                match open_account(&a, &p, &tokens, &sign_ins, allow_file) {
                                    Ok(again) => {
                                        dav = again;
                                        res = dav.list_calendars();
                                    }
                                    Err(e) => res = Err(e),
                                }
                            }
                        }
                        // the calendars may have moved since they were found
                        if a.home.is_some() && matches!(res, Err(sync::SyncError::Other(_))) {
                            dav.forget_home();
                            res = dav.list_calendars();
                        }
                        if given && res.is_ok() {
                            if let Err(e) = sign_ins.set(account, &p, allow_file) {
                                res = Err(sync::SyncError::Other(e));
                            }
                        }
                        (dav.home(), res)
                    }
                },
            };
            send(Report::Listed {
                account,
                first,
                home,
                res,
            });
            if let Some(unsaved) = sign_ins.news(account) {
                send(Report::SignInKept { account, unsaved });
            }
        })))
    }

    /// Sends what was changed here and pulls the shown calendars and the
    /// task lists of an account, one after the other.
    pub fn pull(&mut self, data: &mut Data, account: u64, now: NaiveDateTime) -> Option<Job> {
        let a = data.account(account).cloned()?;
        // tasks about to be made on a server that names them itself: noted
        // once the job is built, so a reply that never came does not make
        // them twice. The first send goes with no note; only a later one
        // looks for what an earlier send may have made.
        let first_sends: Vec<u64> = if a.clickup || a.todoist || a.vault.is_some() {
            let lists: Vec<u64> = data
                .lists
                .iter()
                .filter(|l| l.account == Some(account) && l.is_synced_writable())
                .map(|l| l.id)
                .collect();
            data.tasks
                .iter()
                .filter(|t| {
                    t.dirty && t.href.is_none() && t.sending.is_none() && lists.contains(&t.list)
                })
                .map(|t| t.id)
                .collect()
        } else {
            vec![]
        };
        let marks = data;
        let data = &*marks;
        // the last part says whether it is a task list
        let mut jobs: Vec<(
            u64,
            sync::RemoteCalendar,
            Option<String>,
            Vec<sync::PushJob>,
            bool,
        )> = vec![];
        for c in data
            .calendars
            .iter()
            .filter(|c| c.account == Some(account) && c.visible)
        {
            let Some(id) = c.remote_id.clone() else {
                continue;
            };
            if !self.syncing.insert(c.id) {
                continue;
            }
            // what was changed here goes out first
            let mut out: Vec<sync::PushJob> = vec![];
            if c.is_synced_writable() {
                out.extend(
                    data.events
                        .iter()
                        .filter(|e| e.calendar == c.id && e.dirty)
                        .cloned()
                        .map(sync::PushJob::Save),
                );
                out.extend(data.outbox.iter().filter(|d| d.calendar == c.id).map(|d| {
                    sync::PushJob::Delete {
                        href: d.href.clone(),
                        etag: d.etag.clone(),
                    }
                }));
            }
            let whole = self.whole_now(c.id);
            let changes = c.alarms_read && !whole;
            jobs.push((
                c.id,
                sync::RemoteCalendar {
                    id,
                    // no version to compare: everything is read again
                    ctag: c.ctag.clone().filter(|_| changes),
                    labels_state: c.labels_state.clone().filter(|_| !whole),
                    ..Default::default()
                },
                c.sync_state.clone().filter(|_| changes),
                out,
                false,
            ));
        }
        for l in data.lists.iter().filter(|l| l.account == Some(account)) {
            let Some(id) = l.remote_id.clone() else {
                continue;
            };
            if !self.syncing.insert(l.id) {
                continue;
            }
            let mut out: Vec<sync::PushJob> = vec![];
            if l.is_synced_writable() {
                out.extend(
                    data.tasks
                        .iter()
                        .filter(|t| t.list == l.id && t.dirty)
                        .cloned()
                        .map(sync::PushJob::SaveTask),
                );
                if a.vault.is_some() {
                    // the order they were made in is the one they are
                    // written in
                    out.sort_by_key(|j| match j {
                        sync::PushJob::SaveTask(t) => t.id,
                        _ => 0,
                    });
                }
                out.extend(data.outbox.iter().filter(|d| d.calendar == l.id).map(|d| {
                    sync::PushJob::Delete {
                        href: d.href.clone(),
                        etag: d.etag.clone(),
                    }
                }));
            }
            let whole = self.whole_now(l.id);
            jobs.push((
                l.id,
                sync::RemoteCalendar {
                    id,
                    ctag: l.ctag.clone().filter(|_| !whole),
                    ..Default::default()
                },
                if a.github {
                    Some(sync::github::state(&data.mirrored_open(l.id)))
                } else if a.vault.is_some() {
                    // a vault has no state of its own: the tasks as they were
                    // last read are what its notes are compared with
                    Some(sync::vault::known(data, l.id))
                } else {
                    l.sync_state.clone().filter(|_| !whole)
                },
                out,
                true,
            ));
        }
        if jobs.is_empty() {
            return None;
        }
        let allow_file = data.prefs.plaintext_secrets;
        let (tokens, sign_ins) = (self.tokens.clone(), self.sign_ins.clone());
        let connect = self.reach(&a);
        for t in marks
            .tasks
            .iter_mut()
            .filter(|t| first_sends.contains(&t.id))
        {
            t.sending = Some(now);
        }
        Some(Job(Box::new(move |send| {
            // the keyring's answer and the sign-in both have to work out
            let opened = match connect {
                Some(connect) => connect(&a),
                None => sign_ins
                    .get(account, allow_file)
                    .map_err(sync::SyncError::Other)
                    .and_then(|p| open_account(&a, &p, &tokens, &sign_ins, allow_file)),
            };
            let (mut dav, pass) = match opened {
                Ok(d) => (Some(d), Ok(())),
                Err(e) => (None, Err(e)),
            };
            for (cal, remote, mut state, out, tasks) in jobs {
                if let (Some(dav), false) = (&mut dav, out.is_empty()) {
                    let results =
                        sync::push(dav.as_mut(), &remote, &out, chrono::Utc::now().naive_utc());
                    // after a conflict the server's copy is read afresh; a
                    // vault hands on again whatever was tried
                    if a.vault.is_none()
                        && results.iter().any(|r| {
                            matches!(
                                r,
                                sync::PushResult::Conflict { .. }
                                    | sync::PushResult::TaskConflict { .. }
                                    | sync::PushResult::DeleteConflict { .. }
                            )
                        })
                    {
                        state = None;
                    }
                    send(Report::Pushed { cal, results });
                }
                let res = match (&mut dav, &pass) {
                    (Some(dav), _) if tasks => dav.pull_tasks(&remote, state.as_deref(), now),
                    (Some(dav), _) => dav.pull(&remote, state.as_deref(), now),
                    (None, Err(e)) => Err(e.clone()),
                    (None, Ok(_)) => unreachable!(),
                };
                send(if tasks {
                    Report::PulledTasks { list: cal, res }
                } else {
                    Report::Pulled { cal, res }
                });
            }
            if let Some(unsaved) = sign_ins.news(account) {
                send(Report::SignInKept { account, unsaved });
            }
        })))
    }

    /// The subscribed calendars and the accounts not waiting after a
    /// failure at `time` (seconds on any clock that only goes forward).
    pub fn due(&self, data: &Data, time: f64) -> (Vec<u64>, Vec<u64>) {
        let ready = |id: u64| self.backoff.get(&id).is_none_or(|(_, next)| time >= *next);
        let feeds = data
            .calendars
            .iter()
            .filter(|c| c.url.is_some() && ready(c.id))
            .map(|c| c.id)
            .collect();
        let accounts = data
            .accounts
            .iter()
            // looking at a folder costs nobody anything
            .filter(|a| a.vault.is_some() || ready(a.id))
            .map(|a| a.id)
            .collect();
        (feeds, accounts)
    }

    /// After a failure the next automatic try waits twice as long each
    /// time, up to four hours.
    pub fn back_off(&mut self, id: u64, time: f64) {
        let fails = self.backoff.get(&id).map(|b| b.0).unwrap_or(0) + 1;
        let wait = SYNC_EVERY_S * 2f64.powi(fails.min(4) as i32);
        self.backoff.insert(id, (fails, time + wait));
    }

    /// Takes in what a job reported. `now` stamps the last sync; `time` is
    /// the clock `due` reads, for the wait after a failure.
    pub fn take(
        &mut self,
        data: &mut Data,
        report: Report,
        now: NaiveDateTime,
        time: f64,
    ) -> Taken {
        let stamp = || Some(now.format("%a, %b %-d, %H:%M").to_string());
        match report {
            Report::Pulled { cal, res } => {
                self.syncing.remove(&cal);
                self.whole_done(cal, res.is_ok());
                let Some(c) = data.calendar(cal) else {
                    return Taken::Gone;
                };
                let (feed_url, account, name) = (c.url.clone(), c.account, c.name.clone());
                match res {
                    Ok(delta) => {
                        let count = delta.upserts.len();
                        // a feed that names itself replaces the stand-in name
                        let own = delta.name.clone().filter(|_| {
                            feed_url.as_deref().map(crate::ics::default_name).as_deref()
                                == Some(name.as_str())
                        });
                        data.apply(cal, delta);
                        let Some(c) = data.calendar_mut(cal) else {
                            return Taken::Gone;
                        };
                        c.last_sync = stamp();
                        c.error = None;
                        if let Some(n) = own {
                            c.name = n;
                        }
                        let name = c.name.clone();
                        self.backoff.remove(&cal);
                        if feed_url.is_some() {
                            Taken::FeedPulled { name, count }
                        } else {
                            Taken::Quiet
                        }
                    }
                    Err(e) => {
                        let text = e.text();
                        if let Some(c) = data.calendar_mut(cal) {
                            c.error = Some(text.clone());
                        }
                        let why = account_error(account.and_then(|a| data.account(a)), &e);
                        if let Some(a) = account.and_then(|a| data.account_mut(a)) {
                            a.error = Some(why);
                        }
                        self.back_off(account.unwrap_or(cal), time);
                        if feed_url.is_some() {
                            Taken::FeedFailed { name, error: text }
                        } else {
                            Taken::Quiet
                        }
                    }
                }
            }
            Report::Listed {
                account,
                first,
                home,
                res,
            } => {
                self.syncing.remove(&account);
                let Some(a) = data.account(account) else {
                    return Taken::Gone;
                };
                let (tasks, todoist, clickup, github) =
                    (a.tasks_only(), a.todoist, a.clickup, a.github);
                match res {
                    Ok(list) => {
                        let kept = data.take_calendar_list(account, home, &list, now);
                        self.backoff.remove(&account);
                        Taken::Listed {
                            account,
                            first,
                            count: list.len(),
                            tasks,
                            kept,
                        }
                    }
                    Err(e) if first => {
                        // nothing is kept: the sign-in form shows what went wrong
                        let (server, user) = (a.server.clone(), a.username.clone());
                        data.remove_account(account);
                        let error = match e {
                            sync::SyncError::Auth if todoist => tr("Todoist refused the API token. Copy it again from Todoist’s settings and paste it here.").into(),
                            sync::SyncError::Auth if clickup => tr("ClickUp refused the API token. Copy your personal token, which starts with pk_, again from ClickUp’s Settings > Apps and paste it here.").into(),
                            sync::SyncError::Auth if github => tr("GitHub refused the token. It may have expired or been copied in part; make a new one in GitHub’s settings and paste it here.").into(),
                            e => e.text(),
                        };
                        Taken::SignInFailed {
                            server,
                            user,
                            tasks,
                            error,
                        }
                    }
                    Err(e) => {
                        let why = account_error(Some(a), &e);
                        if let Some(a) = data.account_mut(account) {
                            a.error = Some(why);
                        }
                        self.back_off(account, time);
                        Taken::Quiet
                    }
                }
            }
            Report::PulledTasks { list, res } => {
                self.syncing.remove(&list);
                self.whole_done(list, res.is_ok());
                let Some(account) = data
                    .lists
                    .iter()
                    .find(|l| l.id == list)
                    .and_then(|l| l.account)
                else {
                    return Taken::Gone;
                };
                match res {
                    Ok(mut delta) => {
                        let trouble = delta.trouble.take();
                        data.apply_tasks(list, delta);
                        // told, but the next sync comes as usual
                        if let Some(e) = trouble {
                            let why = account_error(data.account(account), &e);
                            if let Some(a) = data.account_mut(account) {
                                a.error = Some(why);
                            }
                        }
                    }
                    Err(e) => {
                        let why = account_error(data.account(account), &e);
                        if let Some(l) = data.lists.iter_mut().find(|l| l.id == list) {
                            l.error = Some(e.text());
                        }
                        if let Some(a) = data.account_mut(account) {
                            a.error = Some(why);
                        }
                        self.back_off(account, time);
                    }
                }
                // a task gone from one list may have moved to another, so
                // its blocks wait until every list was read
                let unread = data.lists.iter().any(|l| {
                    l.account == Some(account)
                        && (self.syncing.contains(&l.id) || l.error.is_some())
                });
                if !unread {
                    data.settle_dropped(account, now);
                }
                Taken::Quiet
            }
            Report::Pushed { cal, results } => data.take_push_results(cal, results),
            Report::SignInKept { account, unsaved } => {
                let before = self.unsaved.remove(&account);
                let Some(a) = data.account(account) else {
                    return Taken::Gone;
                };
                let Some(why) = unsaved else {
                    return Taken::Quiet;
                };
                self.unsaved.insert(account, trf("Its newest sign-in could not be saved. Katlendar keeps it while it is open and tries again at every sync; if you quit before that works, you may have to sign in again. {}", &[&why]));
                if before.is_some() {
                    return Taken::Quiet;
                }
                Taken::SignInNotSaved { name: a.label() }
            }
        }
    }

    /// Syncs everything now, whatever failed before, one job after the
    /// other on this thread: each subscribed calendar, then each account's
    /// list of calendars and, once that is in, what was changed here and
    /// what the server has. Returns what came of each step. The caller
    /// notes edits before and takes a new shadow after, as the window does.
    pub fn sync_now(&mut self, data: &mut Data, now: NaiveDateTime) -> Vec<Taken> {
        self.backoff.clear();
        let mut taken = vec![];
        let (feeds, accounts) = self.due(data, 0.0);
        for cal in feeds {
            if let Some(job) = self.feed(data, cal, now) {
                taken.extend(self.run_here(data, job, now));
            }
        }
        for account in accounts {
            let Some(job) = self.account(data, account, None) else {
                continue;
            };
            let listed = self.run_here(data, job, now);
            let pull = listed.iter().any(|t| matches!(t, Taken::Listed { .. }));
            taken.extend(listed);
            if let Some(job) = pull.then(|| self.pull(data, account, now)).flatten() {
                taken.extend(self.run_here(data, job, now));
            }
        }
        taken
    }

    fn run_here(&mut self, data: &mut Data, job: Job, now: NaiveDateTime) -> Vec<Taken> {
        let reports = std::cell::RefCell::new(vec![]);
        job.run(&|r| reports.borrow_mut().push(r));
        reports
            .into_inner()
            .into_iter()
            .map(|r| self.take(data, r, now, 0.0))
            .collect()
    }
}

impl Data {
    /// Whether a list's tasks are in an Obsidian vault.
    pub fn is_vault_list(&self, list: u64) -> bool {
        self.lists
            .iter()
            .find(|l| l.id == list)
            .and_then(|l| self.account(l.account?))
            .is_some_and(|a| a.vault.is_some())
    }

    /// Whether the tasks kept in a synced calendar are brought in as a list.
    pub fn calendar_tasks_on(&self, cal: u64) -> bool {
        let Some(c) = self.calendar(cal) else {
            return false;
        };
        self.lists
            .iter()
            .any(|l| l.account == c.account && l.account.is_some() && l.remote_id == c.remote_id)
    }

    /// Adds a task list kept on an account's server.
    pub fn add_synced_list(
        &mut self,
        account: u64,
        remote_id: String,
        name: &str,
        color: Option<[u8; 3]>,
        read_only: bool,
    ) -> u64 {
        let n = self.lists.len();
        let id = self.new_id();
        self.lists.push(TaskList {
            id,
            name: name.to_string(),
            color: color.unwrap_or(EVENT_COLORS[(n * 3 + 1) % EVENT_COLORS.len()].0),
            server_color: color,
            account: Some(account),
            remote_id: Some(remote_id),
            read_only,
            ..Default::default()
        });
        id
    }

    /// Brings the account's calendars in line with the server's list: new
    /// ones are added, ones that are gone leave with their events. The
    /// blocks of a gone task list's tasks stay until `settle_dropped`, and
    /// what was not sent yet is kept.
    pub fn take_calendar_list(
        &mut self,
        account: u64,
        home: Option<String>,
        list: &[sync::RemoteCalendar],
        now: NaiveDateTime,
    ) -> Kept {
        let mut kept = Kept::default();
        if let Some(a) = self.account_mut(account) {
            a.home = home;
            a.error = None;
            a.last_sync = Some(now.format("%a, %b %-d, %H:%M").to_string());
        }
        let gone: Vec<u64> = self
            .calendars
            .iter()
            .filter(|c| {
                c.account == Some(account)
                    && !list.iter().any(|r| Some(&r.id) == c.remote_id.as_ref())
            })
            .map(|c| c.id)
            .collect();
        for id in gone {
            kept.events += self.drop_synced_calendar(id);
        }
        // task lists: one for each collection that holds only tasks; one
        // for a calendar that holds both only where the person asked for it
        let gone: Vec<u64> = self
            .lists
            .iter()
            .filter(|l| {
                l.account == Some(account)
                    && !list
                        .iter()
                        .any(|r| r.tasks && Some(&r.id) == l.remote_id.as_ref())
            })
            .map(|l| l.id)
            .collect();
        for id in gone {
            self.fold_mirrored(account, id);
            kept.tasks += self.drop_synced_list(account, id);
        }
        for r in list.iter().filter(|r| r.tasks) {
            if let Some(l) = self
                .lists
                .iter_mut()
                .find(|l| l.account == Some(account) && l.remote_id.as_ref() == Some(&r.id))
            {
                l.read_only = r.read_only;
                follow_color(&mut l.color, &mut l.server_color, r.color);
            } else if !r.events {
                self.add_synced_list(account, r.id.clone(), &r.name, r.color, r.read_only);
            }
            // whether it can hold tasks is kept with the calendar, for settings
            if let Some(c) = self
                .calendars
                .iter_mut()
                .find(|c| c.account == Some(account) && c.remote_id.as_ref() == Some(&r.id))
            {
                c.holds_tasks = true;
            }
        }
        for r in list.iter().filter(|r| r.events) {
            if let Some(c) = self
                .calendars
                .iter_mut()
                .find(|c| c.account == Some(account) && c.remote_id.as_ref() == Some(&r.id))
            {
                c.read_only = r.read_only;
                follow_color(&mut c.color, &mut c.server_color, r.color);
                continue;
            }
            let n = self.calendars.len();
            let id = self.new_id();
            self.calendars.push(Calendar {
                id,
                name: r.name.clone(),
                color: r
                    .color
                    .unwrap_or(EVENT_COLORS[(n * 3 + 1) % EVENT_COLORS.len()].0),
                server_color: r.color,
                visible: true,
                account: Some(account),
                remote_id: Some(r.id.clone()),
                read_only: r.read_only,
                ..Default::default()
            });
        }
        // with no list left to read, no pull will settle what waits
        if !self.lists.iter().any(|l| l.account == Some(account)) {
            self.settle_dropped(account, now);
        }
        if kept.events > 0 {
            let own = self.calendar(self.first_own_calendar());
            kept.own = own.map(|c| c.name.clone()).unwrap_or_default();
        }
        kept
    }

    /// Takes in how the changes sent to a server fared.
    pub fn take_push_results(&mut self, cal: u64, results: Vec<sync::PushResult>) -> Taken {
        use sync::PushResult::*;
        let vault = self.is_vault_list(cal);
        let (mut conflicts, mut task_conflicts) = (0, 0);
        let mut failed: Option<String> = None;
        let mut said: Option<String> = None;
        let mut outbox_changed = false;
        for r in results {
            match r {
                Saved {
                    sent,
                    uid,
                    href,
                    etag,
                } => {
                    let Some(e) = self.event_mut(sent.id).filter(|e| e.calendar == cal) else {
                        self.forget_on_server(cal, href, etag);
                        outbox_changed = true;
                        continue;
                    };
                    // changed again while it was on its way: it goes out once more
                    e.dirty = !e.same_content(&sent);
                    e.remote = true;
                    (e.uid, e.href, e.etag) = (Some(uid), Some(href), etag);
                }
                Conflict { event } => {
                    // the server's copy wins and comes in with the pull that
                    // follows; the edit made here is kept beside it
                    let own = self.first_own_calendar();
                    let Some(e) = self.event_mut(event).filter(|e| e.calendar == cal) else {
                        continue;
                    };
                    e.dirty = false;
                    let mut copy = e.clone();
                    copy.detach();
                    copy.calendar = own;
                    copy.id = self.new_id();
                    self.events.push(copy);
                    conflicts += 1;
                }
                TaskSaved {
                    sent,
                    uid,
                    href,
                    etag,
                } => {
                    let Some(t) = self.task_mut(sent.id).filter(|t| t.list == cal) else {
                        self.forget_on_server(cal, href, etag);
                        outbox_changed = true;
                        continue;
                    };
                    t.dirty = !t.same_content(&sent) || vault && t.earliest != sent.earliest;
                    t.sending = None;
                    (t.uid, t.href, t.etag) = (Some(uid), Some(href), etag);
                    // the server's copy as the write left it, for services
                    // that diff and spot conflicts against it (ClickUp);
                    // the pull skips a task edited again meanwhile
                    if sent.raw.is_some() {
                        t.raw = sent.raw;
                    }
                }
                TaskConflict { task } => {
                    // the server's copy wins; the edit made here is kept in the Inbox
                    let Some(t) = self.task_mut(task).filter(|t| t.list == cal) else {
                        continue;
                    };
                    t.dirty = false;
                    let mut copy = t.clone();
                    copy.detach();
                    copy.list = 0;
                    copy.id = self.new_id();
                    self.tasks.push(copy);
                    task_conflicts += 1;
                }
                TaskRefused { task, why } => {
                    // the pull that follows puts back what the server says
                    if let Some(t) = self.task_mut(task).filter(|t| t.list == cal) {
                        t.dirty = false;
                    }
                    said = Some(why);
                }
                Deleted { href } => self.outbox.retain(|d| d.href != href),
                DeleteConflict { href } => {
                    // changed on the server since: it stays, and comes back
                    self.outbox.retain(|d| d.href != href);
                    conflicts += 1;
                }
                Failed { error } => failed = Some(error.text()),
            }
        }
        let own = self
            .calendar(self.first_own_calendar())
            .map(|c| c.name.clone())
            .unwrap_or_default();
        if vault {
            if task_conflicts > 0 {
                said = Some(tr("The note was changed too, and was left as it is. Your edit was saved as a copy in the Inbox.").into());
            } else if conflicts > 0 {
                said = Some(tr("The note was changed since, so the task stays in it.").into());
            }
        }
        if let Some(c) = self.calendar_mut(cal) {
            c.error = failed.clone();
        } else if let Some(l) = self.lists.iter_mut().find(|l| l.id == cal) {
            l.error = failed.clone();
        }
        Taken::Pushed {
            conflicts,
            task_conflicts,
            failed,
            own,
            outbox_changed,
            said,
        }
    }

    /// Something was written to the server while it was removed or
    /// replaced here: the server's copy has to go too, or it would come
    /// back as a second one.
    pub fn forget_on_server(&mut self, cal: u64, href: String, etag: Option<String>) {
        match self
            .outbox
            .iter_mut()
            .find(|d| d.calendar == cal && d.href == href)
        {
            // already to be deleted, but the write gave it a new version
            Some(d) => d.etag = etag,
            None => self.outbox.push(PendingDelete {
                calendar: cal,
                href,
                etag,
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_access_token_is_renewed_when_it_ran_out_and_the_newest_sign_in_kept() {
        let (url, sent) = sync::oauth::replies(vec![(
            "200 OK",
            r#"{"access_token":"a2","refresh_token":"r2","expires_in":28800}"#,
        )]);
        let mut app = sync::github::app();
        app.token_url = url;
        let tokens = TokenCache::default();
        let kept = std::cell::RefCell::new(vec![]);
        let keep = |r: &str| kept.borrow_mut().push(r.to_string());
        let ran_out = ("a1".to_string(), std::time::Instant::now());
        tokens.lock().unwrap().insert(5, ran_out);
        // the server answers once: the second time it is the one had before
        for _ in 0..2 {
            let t = access_token(5, &app, "r1", &tokens, &keep).unwrap();
            assert_eq!(t, "a2");
        }
        assert_eq!(*kept.borrow(), ["r2"]);
        assert!(sent.lock().unwrap().contains("refresh_token=r1"));
    }

    /// Each renewal ends the sign-in before it. With a keyring that saves
    /// nothing, the next renewal still goes out with the newest.
    #[test]
    fn a_sign_in_that_cannot_be_saved_is_renewed_from_the_newest() {
        let (url, sent) = sync::oauth::replies(vec![
            (
                "200 OK",
                r#"{"access_token":"a2","refresh_token":"r2","expires_in":0}"#,
            ),
            (
                "200 OK",
                r#"{"access_token":"a3","refresh_token":"r3","expires_in":0}"#,
            ),
        ]);
        let mut app = sync::github::app();
        app.token_url = url;
        let tokens = TokenCache::default();
        let (shelf, sign_ins) = sync::sign_ins::tests::shelf(&sync::google::pack("r1", ""));
        *shelf.no_saving.lock().unwrap() = true;
        for (used, access) in [("r1", "a2"), ("r2", "a3")] {
            let secret = sign_ins.get(5, false).unwrap();
            let got = signed_in(5, &app, &secret, &tokens, &sign_ins, false).unwrap();
            assert_eq!(got, access);
            let asked = sent.lock().unwrap().clone();
            assert!(asked.contains(&format!("refresh_token={used}")), "{asked}");
        }
    }

    #[test]
    fn a_sign_in_that_cannot_be_saved_is_told_once_and_forgotten_when_it_can() {
        let mut data = Data::blank();
        data.accounts.push(Account {
            id: 5,
            username: "GitHub".into(),
            github: true,
            ..Default::default()
        });
        let mut engine = SyncEngine::default();
        let mut take = |unsaved: Option<&str>| {
            let unsaved = unsaved.map(str::to_string);
            let report = Report::SignInKept {
                account: 5,
                unsaved,
            };
            let now = NaiveDateTime::default();
            let said = engine.take(&mut data, report, now, 0.0).message();
            (said, engine.unsaved.get(&5).cloned())
        };
        let (said, row) = take(Some("The disk is full."));
        assert!(said.unwrap().contains("GitHub"));
        assert!(row.unwrap().ends_with("The disk is full."));
        let (said, row) = take(Some("It is locked."));
        assert_eq!(said, None, "said once");
        assert!(row.unwrap().ends_with("It is locked."));
        assert_eq!(take(None), (None, None));
        assert!(data.account(5).unwrap().error.is_none(), "still connected");
    }
}
