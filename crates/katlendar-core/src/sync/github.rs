//! GitHub, through its REST API: the open issues and pull requests assigned
//! to the person, as one task list. GitHub is only read, never written to.
//!
//! The person signs in to katlendar's GitHub App ([`CLIENT_ID`]) and
//! installs it where it may look, or pastes a token they made. The app sees
//! nothing outside the places it is installed on, so with none left an
//! empty answer means "not allowed to look", not "nothing there".
//!
//! One list names everything assigned and open. It says nothing of what
//! left it, so each issue known here and missing there is asked for by
//! itself: it was closed, given to someone else, moved to another
//! repository, or deleted. An answer that can't be understood fails the
//! whole read and changes nothing, because a gap taken for an answer would
//! drop a task, and its return would make it a second time.
//!
//! An issue is known by GitHub's numeric id, which a renamed repository
//! does not change. A moved issue is found through the redirect at its old
//! address, whether or not it kept its id.
//!
//! katlendar is not created by, affiliated with, or supported by GitHub.

use super::oauth::OAuthApp;
use super::{Delta, Provider, RemoteCalendar, SyncError};
use crate::ics::FeedTask;
use crate::model::{RemoteKey, Seen};
use crate::strings::{tr, trf};
use chrono::{DateTime, NaiveDate, NaiveDateTime, Utc};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const API: &str = "https://api.github.com";
/// Where a person makes a token, with the name and the two permissions
/// filled in.
pub const TOKEN_PAGE: &str = "https://github.com/settings/personal-access-tokens/new?name=Katlendar&description=Reads+what+is+assigned+to+me&issues=read&pull_requests=read";

/// katlendar's own GitHub App. Its ID is no secret, and the sign-in with a
/// code needs none. It may read issues and pull requests, nothing else.
pub const CLIENT_ID: &str = "Iv23lirBrYdKmHGKp7Se";
/// Where the app is installed, and where the repositories it sees are
/// chosen later.
pub const INSTALL_PAGE: &str = "https://github.com/apps/katlendar/installations/new";

/// The app as a service to sign in to with [`super::oauth::device`].
pub fn app() -> OAuthApp {
    OAuthApp {
        auth_url: "https://github.com/login/device/code".into(),
        token_url: "https://github.com/login/oauth/access_token".into(),
        client_id: CLIENT_ID.into(),
        client_secret: None,
        // a token that runs out and is renewed; the app's permissions are
        // set where it is registered
        scope: "offline_access".into(),
        extra: vec![],
        localhost_redirect: false,
    }
}

/// The one list there is. Review requests could be a second.
pub const ASSIGNED: &str = "assigned";

const API_VERSION: &str = "2026-03-10";
/// Pages of 100 read before giving up.
const MAX_PAGES: usize = 50;
/// Redirects followed for one issue: a renamed repository, then a move.
const MAX_HOPS: usize = 5;

/// Until when GitHub asked not to be called, by the address of its API.
/// Kept for the whole process, because each sync makes a new `GitHub`.
static WAIT: Mutex<Option<HashMap<String, Instant>>> = Mutex::new(None);

/// What `pull_tasks` is handed: the open tasks here, as (uid, address).
pub fn state(known: &[(String, String)]) -> String {
    json!(known).to_string()
}

pub struct GitHub {
    /// where the API is reached; another address only in tests
    base: String,
    token: String,
    /// the token is from a sign-in to the app, not one the person made
    app: bool,
}

struct Reply {
    status: u16,
    body: Value,
    /// the address a redirect names
    location: Option<String>,
    /// the address of the next page
    next: Option<String>,
    /// organisations were left out, because the token is not authorised for
    /// their single sign-on
    partial: bool,
}

/// What became of an issue that is no longer listed.
enum Fate {
    /// as it is now, perhaps under another id
    Is(Value),
    Gone,
    /// GitHub would not say; it stays as it is
    Unknown,
}

fn unread() -> SyncError {
    SyncError::Other(tr("GitHub’s answer could not be read.").into())
}

/// The address `rel="next"` names in a Link header.
fn next_page(link: &str) -> Option<String> {
    link.split(',').find_map(|part| {
        let (url, rest) = part.trim().strip_prefix('<')?.split_once('>')?;
        rest.contains("rel=\"next\"").then(|| url.to_string())
    })
}

/// "owner/repo#12" out of an issue's page, with a link to it.
fn link_of(page: &str) -> String {
    let path: Vec<&str> = page
        .split("://")
        .last()
        .unwrap_or("")
        .split('/')
        .skip(1)
        .collect();
    match path[..] {
        [owner, repo, _, number] => format!("[{owner}/{repo}#{number}]({page})"),
        _ => page.to_string(),
    }
}

/// A label as a tag, which is one word.
fn tag_of(label: &str) -> String {
    label
        .split_whitespace()
        .collect::<Vec<_>>()
        .join("-")
        .trim_start_matches('#')
        .to_string()
}

/// The date of the milestone `v` is in, if it has one. GitHub writes it as
/// a point in time, midnight in UTC, or a few hours later for old ones. The
/// day it shows is the one in UTC, wherever the reader is. A milestone that
/// was closed is over, and so is its date.
fn due_of(v: &Value) -> Result<Option<NaiveDate>, SyncError> {
    let m = &v["milestone"];
    match m["due_on"].as_str() {
        Some(at) if m["state"].as_str() != Some("closed") => {
            let at: DateTime<Utc> = at.parse().map_err(|_| unread())?;
            Ok(Some(at.date_naive()))
        }
        _ => Ok(None),
    }
}

fn uid_of(v: &Value) -> Option<String> {
    v["id"].as_u64().map(|n| n.to_string())
}

/// A task out of an issue or pull request.
fn task_of(v: &Value) -> Result<FeedTask, SyncError> {
    let text = |key: &str| v[key].as_str().map(str::to_string).ok_or_else(unread);
    let mut labels: Vec<String> = vec![];
    for l in v["labels"].as_array().map(Vec::as_slice).unwrap_or(&[]) {
        // GitHub writes a label as an object or as its bare name
        let tag = tag_of(l.as_str().or(l["name"].as_str()).unwrap_or(""));
        if !tag.is_empty() && !labels.contains(&tag) {
            labels.push(tag);
        }
    }
    let seen = Seen {
        due: due_of(v)?,
        own_due: false,
        title: text("title")?,
        labels,
        closed: match text("state")?.as_str() {
            "open" => false,
            "closed" => true,
            _ => return Err(unread()),
        },
        link: link_of(&text("html_url")?),
    };
    Ok(FeedTask {
        uid: uid_of(v).ok_or_else(unread)?,
        title: seen.title.clone(),
        done: seen.closed,
        href: Some(text("url")?),
        raw: Some(json!(seen).to_string()),
        ..Default::default()
    })
}

fn assigned_to(v: &Value, me: u64) -> Result<bool, SyncError> {
    let who = v["assignees"].as_array().ok_or_else(unread)?;
    Ok(who.iter().any(|a| a["id"].as_u64() == Some(me)))
}

impl GitHub {
    pub fn new(token: &str) -> GitHub {
        GitHub::at(API, token)
    }

    /// The same, reached at `base`. Only GitHub's own address and, for
    /// tests, `http://127.0.0.1:` are ever sent the token.
    pub fn at(base: &str, token: &str) -> GitHub {
        GitHub {
            base: base.trim_end_matches('/').to_string(),
            token: token.trim().to_string(),
            app: false,
        }
    }

    /// The same with the access token of a sign-in to the app.
    pub fn signed_in(mut self) -> GitHub {
        self.app = true;
        self
    }

    /// Whether the app is installed anywhere the person can reach.
    pub fn installed(&self) -> Result<bool, SyncError> {
        let r = self.must(&format!("{}/user/installations?per_page=100", self.base))?;
        let all = r.body["installations"].as_array().ok_or_else(unread)?;
        Ok(all.iter().any(|i| i["suspended_at"].is_null()))
    }

    /// Waits until the app is installed somewhere, for at most `wait_s`
    /// seconds or until `stop` is set. `choose` is called once when it is
    /// not yet, to send the person to [`INSTALL_PAGE`].
    pub fn wait_installed(
        &self,
        choose: &dyn Fn(),
        stop: &AtomicBool,
        wait_s: u64,
    ) -> Result<(), SyncError> {
        if self.installed()? {
            return Ok(());
        }
        choose();
        let began = Instant::now();
        loop {
            for _ in 0..30 {
                std::thread::sleep(Duration::from_millis(100));
                if stop.load(Ordering::Relaxed) {
                    return Err(SyncError::Other(tr("Sign-in was called off.").into()));
                }
            }
            match self.installed() {
                Ok(true) => return Ok(()),
                // a blip of the network does not end the sign-in
                Ok(false) | Err(SyncError::Network(_) | SyncError::RateLimited) => {}
                Err(e) => return Err(e),
            }
            if began.elapsed().as_secs() > wait_s {
                return Err(SyncError::Other(
                    tr("No repository was chosen on GitHub, so there is nothing to show. Sign in again and install Katlendar there, or use a token.").into(),
                ));
            }
        }
    }

    /// Whether an address is on the API itself. Addresses come from
    /// answers, and the token goes along with each request.
    fn own(&self, url: &str) -> bool {
        (self.base == API || self.base.starts_with("http://127.0.0.1:"))
            && url
                .strip_prefix(&self.base)
                .is_some_and(|rest| rest.starts_with('/'))
    }

    fn get(&self, url: &str) -> Result<Reply, SyncError> {
        if !self.own(url) {
            return Err(SyncError::Other(
                tr("The server sent an address that is not its own.").into(),
            ));
        }
        if self.waiting() {
            return Err(SyncError::RateLimited);
        }
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(30)))
            .http_status_as_error(false)
            .max_redirects(0)
            .build()
            .into();
        let mut resp = agent
            .get(url)
            .header("User-Agent", "katlendar")
            .header("Accept", "application/vnd.github+json")
            .header("X-GitHub-Api-Version", API_VERSION)
            .header("Authorization", format!("Bearer {}", self.token))
            .call()
            .map_err(|e| SyncError::Network(e.to_string()))?;
        let status = resp.status().as_u16();
        let head = |name: &str| {
            resp.headers()
                .get(name)
                .and_then(|v| v.to_str().ok())
                .map(str::to_string)
        };
        let number = |name: &str| head(name).and_then(|v| v.trim().parse::<i64>().ok());
        let (location, next) = (head("location"), head("link").and_then(|l| next_page(&l)));
        let partial = head("x-github-sso").is_some_and(|v| v.contains("partial-results"));
        let retry_after = number("retry-after");
        let spent = number("x-ratelimit-remaining") == Some(0);
        let reset = number("x-ratelimit-reset");
        let text = resp
            .body_mut()
            .with_config()
            .limit(64 * 1024 * 1024)
            .read_to_string()
            .map_err(|e| SyncError::Network(e.to_string()))?;
        let body = match serde_json::from_str(&text) {
            Ok(v) => v,
            Err(_) if status != 200 => Value::Null,
            Err(_) => return Err(unread()),
        };
        let why = body["message"].as_str().unwrap_or("");
        match status {
            200 | 301 | 302 | 307 | 308 | 404 | 410 => Ok(Reply {
                status,
                body,
                location,
                next,
                partial,
            }),
            401 => Err(SyncError::Auth),
            // 403 is also how GitHub says "too many requests"
            403 | 429
                if status == 429
                    || spent
                    || retry_after.is_some()
                    || why.to_lowercase().contains("rate limit") =>
            {
                let secs = match (retry_after, reset) {
                    (Some(s), _) => s,
                    (None, Some(at)) if spent => at - chrono::Utc::now().timestamp(),
                    _ => 60,
                };
                self.wait(secs);
                Err(SyncError::RateLimited)
            }
            403 => Ok(Reply {
                status,
                body,
                location: None,
                next: None,
                partial,
            }),
            502..=504 => Err(SyncError::RateLimited),
            code => Err(SyncError::Other(trf(
                "GitHub answered with error {}: {}",
                &[&code, &why],
            ))),
        }
    }

    fn waiting(&self) -> bool {
        let wait = WAIT.lock().unwrap_or_else(|e| e.into_inner());
        wait.as_ref()
            .and_then(|w| w.get(&self.base))
            .is_some_and(|until| Instant::now() < *until)
    }

    /// Sends nothing for `secs` seconds; GitHub's longest wait is an hour.
    fn wait(&self, secs: i64) {
        let until = Instant::now() + Duration::from_secs(secs.clamp(1, 3600) as u64);
        let mut wait = WAIT.lock().unwrap_or_else(|e| e.into_inner());
        wait.get_or_insert_with(HashMap::new)
            .insert(self.base.clone(), until);
    }

    /// A read that has to work, or the sync says why it did not.
    fn must(&self, url: &str) -> Result<Reply, SyncError> {
        let r = self.get(url)?;
        match r.status {
            200 => Ok(r),
            403 => Err(SyncError::Other(trf(
                "GitHub did not let Katlendar read your issues ({}). It needs read access to Issues and Pull requests.",
                &[&r.body["message"].as_str().unwrap_or("403")],
            ))),
            404 | 410 => Err(SyncError::Gone),
            _ => Err(unread()),
        }
    }

    /// The person the token belongs to.
    fn me(&self) -> Result<u64, SyncError> {
        let r = self.must(&format!("{}/user", self.base))?;
        r.body["id"].as_u64().ok_or_else(unread)
    }

    /// Everything open and assigned, and whether organisations were left
    /// out of it.
    fn assigned(&self) -> Result<(Vec<Value>, bool), SyncError> {
        // the oldest first: what is assigned while the pages are read goes
        // to the end and moves nothing to a page already read
        let mut url = format!(
            "{}/issues?filter=assigned&state=open&sort=created&direction=asc&per_page=100",
            self.base
        );
        let (mut all, mut partial) = (vec![], false);
        for _ in 0..MAX_PAGES {
            let r = self.must(&url)?;
            partial |= r.partial;
            let Value::Array(page) = r.body else {
                return Err(unread());
            };
            all.extend(page);
            match r.next {
                Some(next) => url = next,
                None => return Ok((all, partial)),
            }
        }
        Err(SyncError::Other(
            tr("The server’s list did not end.").into(),
        ))
    }

    /// What became of the issue `uid`, last seen at `address`.
    fn fate(&self, uid: &str, address: &str, partial: bool) -> Result<Fate, SyncError> {
        let mut url = address.to_string();
        for hop in 0..MAX_HOPS {
            if !self.own(&url) {
                return Ok(Fate::Unknown);
            }
            let r = self.get(&url)?;
            match r.status {
                200 => {
                    let id = uid_of(&r.body).ok_or_else(unread)?;
                    // another issue at the very same address: the
                    // repository was deleted and one of its name made
                    return Ok(if hop == 0 && id != uid {
                        Fate::Gone
                    } else {
                        Fate::Is(r.body)
                    });
                }
                410 => return Ok(Fate::Gone),
                404 if !partial => return Ok(Fate::Gone),
                403 | 404 => return Ok(Fate::Unknown),
                _ => url = r.location.ok_or_else(unread)?,
            }
        }
        Err(unread())
    }
}

impl Provider for GitHub {
    /// The account is listed once it has somewhere it was found.
    fn home(&self) -> Option<String> {
        Some(self.base.clone())
    }

    fn list_calendars(&mut self) -> Result<Vec<RemoteCalendar>, SyncError> {
        // says whether the token is good; the list itself is always there
        self.me()?;
        Ok(vec![RemoteCalendar {
            id: ASSIGNED.into(),
            name: "GitHub".into(),
            tasks: true,
            events: false,
            read_only: true,
            ..Default::default()
        }])
    }

    fn pull(
        &mut self,
        _cal: &RemoteCalendar,
        _state: Option<&str>,
        _now: NaiveDateTime,
    ) -> Result<Delta, SyncError> {
        Err(SyncError::Other(
            tr("GitHub holds tasks, not events.").into(),
        ))
    }

    /// `state` is what [`state`] wrote: the tasks here that were open.
    fn pull_tasks(
        &mut self,
        _cal: &RemoteCalendar,
        state: Option<&str>,
        _now: NaiveDateTime,
    ) -> Result<Delta, SyncError> {
        let known: Vec<(String, String)> = match state {
            Some(s) => serde_json::from_str(s).map_err(|e| SyncError::Other(e.to_string()))?,
            None => vec![],
        };
        let mut d = Delta {
            mirror: true,
            ..Default::default()
        };
        let mut named: HashSet<String> = HashSet::new();
        let (open, partial) = self.assigned()?;
        for v in &open {
            let t = task_of(v)?;
            // a page can repeat what the one before it had
            if named.insert(t.uid.clone()) {
                d.tasks.push(t);
            }
        }
        let missing: Vec<&(String, String)> =
            known.iter().filter(|(u, _)| !named.contains(u)).collect();
        // an app installed nowhere is shown nothing: no reason to drop tasks
        if self.app && open.is_empty() && !self.installed()? {
            return Err(SyncError::Other(
                tr("Katlendar can’t see any repository on GitHub. Choose some under Settings › Calendars › GitHub.").into(),
            ));
        }
        if missing.is_empty() {
            return Ok(d);
        }
        let me = self.me()?;
        for (uid, address) in missing {
            let now = match self.fate(uid, address, partial)? {
                Fate::Is(v) => v,
                Fate::Gone => {
                    d.deletes.push(RemoteKey::Uid(uid.clone(), None));
                    continue;
                }
                Fate::Unknown => continue,
            };
            let t = task_of(&now)?;
            if !t.done && !assigned_to(&now, me)? {
                d.deletes.push(RemoteKey::Uid(uid.clone(), None));
                continue;
            }
            if t.uid != *uid {
                d.renamed.push((uid.clone(), t.uid.clone()));
            }
            if named.insert(t.uid.clone()) {
                d.tasks.push(t);
            }
        }
        Ok(d)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_next_page_is_read_off_the_link_header() {
        let l = r#"<https://api.github.com/issues?page=1>; rel="prev", <https://api.github.com/issues?page=3>; rel="next""#;
        assert_eq!(
            next_page(l).as_deref(),
            Some("https://api.github.com/issues?page=3")
        );
        assert_eq!(next_page(r#"<https://x/1>; rel="first""#), None);
    }

    #[test]
    fn links_and_labels_read_well() {
        assert_eq!(
            link_of("https://github.com/o/r/pull/12"),
            "[o/r#12](https://github.com/o/r/pull/12)"
        );
        assert_eq!(link_of("https://odd"), "https://odd");
        assert_eq!(tag_of("good first  issue"), "good-first-issue");
        assert_eq!(tag_of("#urgent"), "urgent");
    }

    #[test]
    fn the_token_goes_to_github_alone() {
        let g = GitHub::new("t");
        assert!(g.own("https://api.github.com/issues"));
        assert!(!g.own("https://api.github.com.evil.example/issues"));
        assert!(!g.own("https://github.com/o/r/issues/1"));
        assert!(!GitHub::at("https://evil.example", "t").own("https://evil.example/user"));
    }
}
