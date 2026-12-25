//! ClickUp, through its API v2 with the person's own personal token. Each
//! List is a task list, named "Space / List". Tasks are read a list at a
//! time, by pages, and only those changed since the last read once a list
//! was read whole; they are written field by field, sending only what
//! changed since the server's copy kept in `Task.raw`.
//!
//! ClickUp tells nothing of deleted tasks to a read that asks what changed,
//! so a list is read whole again once a day: that is what drops a task
//! deleted in ClickUp. The state kept for a list is
//! `"{date_updated}/{read_whole_at}"`: the newest `date_updated` seen (Unix
//! milliseconds, ClickUp's clock), and when the list was last read whole
//! (seconds, from the `now` the engine hands in). Any other state starts
//! with a whole read.
//!
//! katlendar is not created by, affiliated with, or supported by ClickUp.

use super::oauth::url_encode;
use super::{Delta, Provider, PushResult, RemoteCalendar, SyncError};
use crate::ics::{FeedTask, TaskExtra};
use crate::model::{RemoteKey, Task};
use crate::strings::{tr, trf};
use chrono::{Local, NaiveDate, NaiveDateTime, TimeZone, Utc};
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};

pub const API: &str = "https://api.clickup.com/api/v2";
/// Where a person makes their personal token.
pub const TOKEN_PAGE: &str = "https://app.clickup.com/settings/apps";

/// How long an incremental read may go on before a list is read whole.
const WHOLE_EVERY_SECS: i64 = 24 * 60 * 60;
/// Pages of 100 tasks read from one list before giving up.
const MAX_PAGES: usize = 200;
/// Requests the search for lists may make before giving up; ClickUp
/// allows 100 a minute on most plans.
const MAX_LISTING_CALLS: usize = 300;

pub struct ClickUp {
    /// where the API is reached; another address only in tests
    base: String,
    token: String,
    /// each list's statuses, once asked for in this sync
    statuses: HashMap<String, Vec<Value>>,
}

/// An id or a time that ClickUp writes as a string or as a number.
fn text_of(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

/// Unix milliseconds, as a string or a number.
fn millis(v: &Value) -> Option<i64> {
    match v {
        Value::String(s) => s.trim().parse().ok(),
        Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)),
        _ => None,
    }
}

/// The day, here, of a ClickUp time. A date with no time is 04:00 where
/// whoever set it was.
fn day_of(ms: i64) -> Option<NaiveDate> {
    Utc.timestamp_millis_opt(ms)
        .single()
        .map(|t| t.with_timezone(&Local).date_naive())
}

/// A day as ClickUp keeps a date with no time: 04:00 here.
fn millis_of(d: NaiveDate) -> i64 {
    let at = d.and_hms_opt(4, 0, 0).unwrap_or_default();
    Local
        .from_local_datetime(&at)
        .earliest()
        .map(|t| t.timestamp_millis())
        .unwrap_or_else(|| at.and_utc().timestamp_millis())
}

fn due_of(v: &Value) -> Option<NaiveDate> {
    millis(&v["due_date"]).and_then(day_of)
}

/// ClickUp's priority, 1 urgent to 4 low, or None.
fn level(p: &Value) -> Option<i64> {
    if let Some(n) = millis(&p["id"]).filter(|n| (1..=4).contains(n)) {
        return Some(n);
    }
    match p["priority"].as_str()? {
        "urgent" => Some(1),
        "high" => Some(2),
        "normal" => Some(3),
        "low" => Some(4),
        _ => None,
    }
}

/// ClickUp's priority as katlendar counts it: 0 none, 1 highest, 9 lowest.
fn priority_in(level: Option<i64>) -> u8 {
    match level {
        Some(1) => 1,
        Some(2) => 3,
        Some(3) => 5,
        Some(4) => 9,
        _ => 0,
    }
}

fn priority_out(p: u8) -> Option<i64> {
    match p {
        0 => None,
        1..=2 => Some(1),
        3..=4 => Some(2),
        5 => Some(3),
        _ => Some(4),
    }
}

fn notes_of(v: &Value) -> String {
    ["markdown_description", "text_content", "description"]
        .iter()
        .find_map(|k| v[*k].as_str())
        .unwrap_or("")
        .to_string()
}

fn tags_of(v: &Value) -> Vec<String> {
    v["tags"]
        .as_array()
        .map(|l| {
            l.iter()
                .filter_map(|x| x["name"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// The time estimate in minutes; ClickUp keeps milliseconds.
fn minutes(v: &Value) -> Option<i64> {
    millis(&v["time_estimate"])
        .map(|ms| ms / 60_000)
        .filter(|m| *m > 0)
}

/// Done: a status of the Closed kind, or of the Done group ClickUp's
/// newer lists have between the active ones and Closed.
fn is_done(v: &Value) -> bool {
    matches!(v["status"]["type"].as_str(), Some("closed" | "done"))
}

/// A reply that is not ClickUp's JSON, or JSON that left out the list
/// asked for. Treating that as empty would drop every local list or task.
fn unread() -> SyncError {
    SyncError::Other(tr("ClickUp’s answer could not be read.").into())
}

fn array<'a>(v: &'a Value, key: &str) -> Result<&'a [Value], SyncError> {
    v.get(key)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .ok_or_else(unread)
}

/// A task out of ClickUp's JSON, with the JSON kept to write back from.
/// None for an archived task.
fn task_of(v: &Value) -> Option<FeedTask> {
    let id = text_of(&v["id"])?;
    if v["archived"].as_bool() == Some(true) {
        return None;
    }
    Some(FeedTask {
        uid: id.clone(),
        title: v["name"].as_str().unwrap_or("").to_string(),
        notes: notes_of(v),
        // ClickUp keeps no place: the one here stays
        place: None,
        due: due_of(v),
        priority: priority_in(level(&v["priority"])),
        done: is_done(v),
        href: Some(id),
        etag: None,
        raw: Some(v.to_string()),
        extra: Some(TaskExtra {
            tags: tags_of(v),
            duration_min: Some(minutes(v)),
            earliest: None,
            parent: text_of(&v["parent"]),
        }),
    })
}

/// The fields of the server's copy `old` that the task here changed. A
/// due whose day did not change is left out, so its time stays. Tags and
/// the status go their own ways.
fn changes(t: &Task, old: &Value) -> Map<String, Value> {
    let mut a = Map::new();
    if old["name"].as_str() != Some(t.title.as_str()) {
        a.insert("name".into(), json!(t.title));
    }
    if notes_of(old) != t.notes {
        if t.notes.trim().is_empty() {
            // the way ClickUp's docs give to clear a description
            a.insert("description".into(), json!(" "));
        } else {
            a.insert("markdown_content".into(), json!(t.notes));
        }
    }
    let p = priority_out(t.priority);
    if level(&old["priority"]) != p {
        a.insert("priority".into(), json!(p));
    }
    if due_of(old) != t.due {
        match t.due {
            Some(d) => {
                a.insert("due_date".into(), json!(millis_of(d)));
                a.insert("due_date_time".into(), json!(false));
            }
            None => {
                a.insert("due_date".into(), Value::Null);
            }
        }
    }
    let m = t.duration_min.filter(|m| *m > 0);
    if minutes(old) != m {
        a.insert("time_estimate".into(), json!(m.map(|m| m * 60_000)));
    }
    a
}

/// The state after a read: the newest change seen, and when the list was
/// last read whole.
fn state_of(updated: i64, whole_at: i64) -> String {
    format!("{updated}/{whole_at}")
}

fn read_state(state: Option<&str>) -> Option<(i64, i64)> {
    let (u, w) = state?.split_once('/')?;
    Some((u.parse().ok()?, w.parse().ok()?))
}

impl ClickUp {
    pub fn new(token: String) -> ClickUp {
        ClickUp::at(API, token)
    }

    /// The same, reached at `base`. Only ClickUp's own address and, for
    /// tests, `http://127.0.0.1:` are ever sent the token.
    pub fn at(base: &str, token: String) -> ClickUp {
        ClickUp {
            base: base.trim_end_matches('/').to_string(),
            token: token.trim().to_string(),
            statuses: HashMap::new(),
        }
    }

    fn call(&self, method: &str, path: &str, body: Option<&Value>) -> Result<Value, SyncError> {
        // the token only goes to ClickUp itself
        if !(self.base == API || self.base.starts_with("http://127.0.0.1:")) {
            return Err(SyncError::Other(
                tr("The server sent an address that is not its own.").into(),
            ));
        }
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(std::time::Duration::from_secs(30)))
            .http_status_as_error(false)
            .max_redirects(0)
            .build()
            .into();
        // a personal token goes as it is, with no "Bearer"
        let mut req = ureq::http::Request::builder()
            .method(method)
            .uri(format!("{}{path}", self.base))
            .header("User-Agent", "katlendar")
            .header("Authorization", self.token.as_str());
        if body.is_some() {
            req = req.header("Content-Type", "application/json");
        }
        let req = req
            .body(body.map(Value::to_string).unwrap_or_default())
            .map_err(|e| SyncError::Other(e.to_string()))?;
        let mut resp = agent
            .run(req)
            .map_err(|e| SyncError::Network(e.to_string()))?;
        let status = resp.status().as_u16();
        let text = resp
            .body_mut()
            .with_config()
            .limit(64 * 1024 * 1024)
            .read_to_string()
            .map_err(|e| SyncError::Network(e.to_string()))?;
        // an empty 2xx (some deletes) is fine; a 2xx that is not JSON is not
        let body: Value = if text.trim().is_empty() {
            Value::Null
        } else {
            match serde_json::from_str(&text) {
                Ok(v) => v,
                Err(_) if !(200..300).contains(&status) => Value::Null,
                Err(_) => return Err(unread()),
            }
        };
        let code = body["ECODE"].as_str().unwrap_or("");
        match status {
            200..=299 => Ok(body),
            401 => Err(SyncError::Auth),
            _ if code.starts_with("OAUTH_") => Err(SyncError::Auth),
            404 => Err(SyncError::Gone),
            429 | 502..=504 => Err(SyncError::RateLimited),
            _ if code == TYPE_CAP_CODE => Err(SyncError::Other(type_cap())),
            n => {
                let why = body["err"]
                    .as_str()
                    .map(str::to_string)
                    .unwrap_or_else(|| text.chars().take(200).collect());
                Err(SyncError::Other(trf(
                    "ClickUp answered with error {}: {}",
                    &[&n, &why],
                )))
            }
        }
    }

    fn fetch(&self, path: &str) -> Result<Value, SyncError> {
        self.call("GET", path, None)
    }

    fn task(&self, id: &str) -> Result<Value, SyncError> {
        self.fetch(&format!(
            "/task/{}?include_markdown_description=true",
            url_encode(id)
        ))
    }

    /// The status a task of the list takes when it is done (`done`), or
    /// when it is opened again. ClickUp has no status of that kind for
    /// every list: then the change is refused.
    fn status_for(&mut self, list: &str, done: bool) -> Result<String, SyncError> {
        if !self.statuses.contains_key(list) {
            let l = self.fetch(&format!("/list/{}", url_encode(list)))?;
            let s = l["statuses"].as_array().cloned().unwrap_or_default();
            self.statuses.insert(list.to_string(), s);
        }
        let mut statuses: Vec<&Value> = self.statuses[list].iter().collect();
        statuses.sort_by_key(|s| millis(&s["orderindex"]).unwrap_or(i64::MAX));
        let kind = if done { "closed" } else { "open" };
        statuses
            .iter()
            .find(|s| s["type"].as_str() == Some(kind))
            .and_then(|s| s["status"].as_str())
            .map(str::to_string)
            .ok_or_else(|| {
                SyncError::Other(if done {
                    tr("This ClickUp list has no closed status, so its tasks can’t be ticked off here.").into()
                } else {
                    tr("This ClickUp list has no open status, so its tasks can’t be opened again here.").into()
                })
            })
    }

    /// The task an earlier send made, if its reply was lost: one of the
    /// same name, made on the list since that send began. ClickUp's clock
    /// and this one may differ by a little, so it looks a few minutes back.
    fn made_before(&mut self, list: &str, t: &Task) -> Result<Option<Value>, SyncError> {
        let Some(at) = t.sending else {
            return Ok(None);
        };
        let since = Local
            .from_local_datetime(&at)
            .earliest()
            .map(|x| x.timestamp_millis())
            .unwrap_or_else(|| at.and_utc().timestamp_millis())
            - 10 * 60_000;
        let page = self.call(
            "GET",
            &format!(
                "/list/{}/task?include_closed=true&subtasks=true&include_markdown_description=true\
                 &order_by=created&date_created_gt={since}",
                url_encode(list)
            ),
            None,
        )?;
        Ok(page["tasks"]
            .as_array()
            .and_then(|all| {
                all.iter()
                    .find(|x| x["name"].as_str() == Some(t.title.as_str()))
            })
            .cloned())
    }

    fn create(&mut self, cal: &RemoteCalendar, t: &Task) -> Result<PushResult, SyncError> {
        if let Some(made) = self.made_before(&cal.id, t)? {
            if let Some(id) = text_of(&made["id"]) {
                // already there: brought up to date rather than made again
                let found = Task {
                    raw: Some(made.to_string()),
                    ..t.clone()
                };
                return self.update(cal, &found, &id);
            }
        }
        let mut a = Map::new();
        a.insert("name".into(), json!(t.title));
        if !t.notes.trim().is_empty() {
            a.insert("markdown_content".into(), json!(t.notes));
        }
        if let Some(p) = priority_out(t.priority) {
            a.insert("priority".into(), json!(p));
        }
        if let Some(d) = t.due {
            a.insert("due_date".into(), json!(millis_of(d)));
            a.insert("due_date_time".into(), json!(false));
        }
        if let Some(m) = t.duration_min.filter(|m| *m > 0) {
            a.insert("time_estimate".into(), json!(m * 60_000));
        }
        if !t.tags.is_empty() {
            a.insert("tags".into(), json!(t.tags));
        }
        if t.done {
            a.insert("status".into(), json!(self.status_for(&cal.id, true)?));
        }
        let path = format!("/list/{}/task", url_encode(&cal.id));
        let mut made = match self.call("POST", &path, Some(&Value::Object(a.clone()))) {
            // the List makes tasks of a custom type and the plan has used
            // up that type: an ordinary task is still allowed
            Err(SyncError::Other(why)) if why == type_cap() => {
                a.insert("custom_item_id".into(), json!(0));
                self.call("POST", &path, Some(&Value::Object(a)))?
            }
            r => r?,
        };
        let Some(id) = text_of(&made["id"]) else {
            return Err(SyncError::Other(
                tr("ClickUp did not say which task it made.").into(),
            ));
        };
        made["markdown_description"] = json!(t.notes);
        Ok(PushResult::TaskSaved {
            sent: Task {
                raw: Some(made.to_string()),
                ..t.clone()
            },
            uid: id.clone(),
            href: id,
            etag: None,
        })
    }

    fn update(
        &mut self,
        cal: &RemoteCalendar,
        t: &Task,
        id: &str,
    ) -> Result<PushResult, SyncError> {
        let old: Value = t
            .raw
            .as_deref()
            .and_then(|r| serde_json::from_str(r).ok())
            .unwrap_or(Value::Null);
        // ClickUp keeps no versions: a task changed there since it was read
        // here has a newer date_updated, and the server's copy wins
        let server = self.task(id)?;
        let seen = millis(&old["date_updated"]);
        if seen.is_some() && seen != millis(&server["date_updated"]) {
            return Ok(PushResult::TaskConflict { task: t.id });
        }
        let base = if old.is_null() { &server } else { &old };
        let mut a = changes(t, base);
        if t.done != is_done(base) {
            a.insert("status".into(), json!(self.status_for(&cal.id, t.done)?));
        }
        let had: Vec<String> = tags_of(base);
        let has = |l: &[String], n: &str| l.iter().any(|x| x.eq_ignore_ascii_case(n));
        let add: Vec<&String> = t.tags.iter().filter(|n| !has(&had, n)).collect();
        let remove: Vec<&String> = had.iter().filter(|n| !has(&t.tags, n)).collect();

        let path = format!("/task/{}", url_encode(id));
        let mut fresh = server.clone();
        if !a.is_empty() {
            let notes_sent = a.contains_key("markdown_content") || a.contains_key("description");
            fresh = self.call("PUT", &path, Some(&Value::Object(a)))?;
            if notes_sent || fresh["markdown_description"].as_str().is_none() {
                fresh["markdown_description"] = if notes_sent {
                    json!(t.notes)
                } else {
                    server["markdown_description"].clone()
                };
            }
        }
        // an update cannot set tags: each has its own call
        for name in &add {
            self.call(
                "POST",
                &format!("{path}/tag/{}", url_encode(name)),
                Some(&json!({})),
            )?;
        }
        for name in &remove {
            match self.call("DELETE", &format!("{path}/tag/{}", url_encode(name)), None) {
                Ok(_) | Err(SyncError::Gone) => {}
                Err(e) => return Err(e),
            }
        }
        if !add.is_empty() || !remove.is_empty() {
            fresh = self.task(id)?;
        }
        Ok(PushResult::TaskSaved {
            sent: Task {
                raw: Some(fresh.to_string()),
                ..t.clone()
            },
            uid: id.to_string(),
            href: id.to_string(),
            etag: None,
        })
    }
}

impl Provider for ClickUp {
    /// The account is listed once it has somewhere it was found.
    fn home(&self) -> Option<String> {
        Some(self.base.clone())
    }

    /// Each List of every Space the token reaches, in folders or not,
    /// but for archived ones, is a task list.
    fn list_calendars(&mut self) -> Result<Vec<RemoteCalendar>, SyncError> {
        let mut out = vec![];
        let mut seen = HashSet::new();
        let mut calls = 0;
        let mut get = |path: String| {
            calls += 1;
            if calls > MAX_LISTING_CALLS {
                return Err(SyncError::Other(
                    tr("The server’s list did not end.").into(),
                ));
            }
            self.fetch(&path)
        };
        let teams = get("/team".into())?;
        for team in array(&teams, "teams")? {
            let Some(team) = text_of(&team["id"]) else {
                continue;
            };
            let spaces = get(format!("/team/{}/space?archived=false", url_encode(&team)))?;
            for space in array(&spaces, "spaces")? {
                let Some(sid) = text_of(&space["id"]) else {
                    continue;
                };
                if space["archived"].as_bool() == Some(true) {
                    continue;
                }
                let sname = space["name"].as_str().unwrap_or("ClickUp");
                let scolor = space["color"].as_str().and_then(crate::model::parse_hex);
                let sid = url_encode(&sid);
                let folders = get(format!("/space/{sid}/folder?archived=false"))?;
                let loose = get(format!("/space/{sid}/list?archived=false"))?;
                let lists = array(&folders, "folders")?
                    .iter()
                    .filter(|f| f["archived"].as_bool() != Some(true))
                    .map(|f| array(f, "lists"))
                    .collect::<Result<Vec<_>, _>>()?
                    .into_iter()
                    .flatten()
                    .chain(array(&loose, "lists")?.iter());
                for l in lists {
                    let Some(id) = text_of(&l["id"]) else {
                        continue;
                    };
                    if l["archived"].as_bool() == Some(true) || !seen.insert(id.clone()) {
                        continue;
                    }
                    let name = l["name"].as_str().unwrap_or("");
                    out.push(RemoteCalendar {
                        id,
                        name: format!("{sname} / {name}"),
                        color: l["color"]
                            .as_str()
                            .and_then(crate::model::parse_hex)
                            .or(scolor),
                        tasks: true,
                        events: false,
                        // someone who may only look or comment
                        read_only: matches!(
                            l["permission_level"].as_str(),
                            Some("read" | "comment")
                        ),
                        ..Default::default()
                    });
                }
            }
        }
        Ok(out)
    }

    fn pull(
        &mut self,
        _cal: &RemoteCalendar,
        _state: Option<&str>,
        _now: NaiveDateTime,
    ) -> Result<Delta, SyncError> {
        Err(SyncError::Other(
            tr("ClickUp holds tasks, not events.").into(),
        ))
    }

    /// The list's tasks, closed ones and subtasks too, by pages of 100.
    /// See the module's notes for `state`.
    fn pull_tasks(
        &mut self,
        cal: &RemoteCalendar,
        state: Option<&str>,
        now: NaiveDateTime,
    ) -> Result<Delta, SyncError> {
        let now_s = now.and_utc().timestamp();
        let since = read_state(state).filter(|(_, whole_at)| {
            let age = now_s - whole_at;
            (-3600..WHOLE_EVERY_SECS).contains(&age)
        });
        let full = since.is_none();
        let mut d = Delta {
            full,
            ..Default::default()
        };
        let mut newest = since.map(|(u, _)| u).unwrap_or(0);
        let list = url_encode(&cal.id);
        let mut ended = false;
        for page in 0..MAX_PAGES {
            let mut path = format!(
                "/list/{list}/task?include_closed=true&subtasks=true\
                 &include_markdown_description=true&order_by=updated&page={page}"
            );
            if let Some((u, _)) = since {
                path.push_str(&format!("&date_updated_gt={u}"));
            }
            let reply = self.fetch(&path)?;
            let tasks = array(&reply, "tasks")?.to_vec();
            for v in &tasks {
                let Some(id) = text_of(&v["id"]) else {
                    continue;
                };
                if let Some(u) = millis(&v["date_updated"]) {
                    newest = newest.max(u);
                }
                // a task moved to another list has gone from this one
                let here = text_of(&v["list"]["id"]).is_none_or(|l| l == cal.id);
                match task_of(v).filter(|_| here) {
                    Some(t) => d.tasks.push(t),
                    None if !full => d.deletes.push(RemoteKey::Href(id)),
                    None => {}
                }
            }
            let last = reply["last_page"].as_bool();
            if tasks.is_empty() || last == Some(true) || (last.is_none() && tasks.len() < 100) {
                ended = true;
                break;
            }
        }
        if !ended {
            return Err(SyncError::Other(
                tr("The server’s list did not end.").into(),
            ));
        }
        let whole_at = match since {
            Some((_, w)) => w,
            None => now_s,
        };
        d.state = Some(state_of(newest, whole_at));
        Ok(d)
    }

    fn save_task_native(&mut self, cal: &RemoteCalendar, t: &Task) -> Option<PushResult> {
        Some(match &t.href {
            Some(id) => match self.update(cal, t, id) {
                Ok(r) => r,
                // deleted in ClickUp meanwhile
                Err(SyncError::Gone) => PushResult::TaskConflict { task: t.id },
                Err(error) => PushResult::Failed { error },
            },
            None => self
                .create(cal, t)
                .unwrap_or_else(|error| PushResult::Failed { error }),
        })
    }

    fn delete(
        &mut self,
        _cal: &RemoteCalendar,
        href: &str,
        _etag: Option<&str>,
    ) -> Result<(), SyncError> {
        match self.call("DELETE", &format!("/task/{}", url_encode(href)), None) {
            // already gone is as good as deleted
            Ok(_) | Err(SyncError::Gone) => Ok(()),
            Err(e) => Err(e),
        }
    }
}

/// ClickUp's code for "Max usage for custom task types reached": the
/// workspace's plan allows no more tasks of a custom type.
const TYPE_CAP_CODE: &str = "ITEM_246";

fn type_cap() -> String {
    tr("ClickUp’s plan allows no more tasks of this List’s custom type.").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::sync::{Arc, Mutex};

    /// How the stand-in answers one request, from the body it was sent.
    type Reply = fn(&str) -> (&'static str, String);

    /// A stand-in for ClickUp: answers requests in order, and keeps what
    /// it was sent ("METHOD path\nheaders\n\nbody").
    fn stand_in(replies: Vec<Reply>) -> (ClickUp, Arc<Mutex<Vec<String>>>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!(
            "http://127.0.0.1:{}/api/v2",
            listener.local_addr().unwrap().port()
        );
        let got = Arc::new(Mutex::new(vec![]));
        let seen = got.clone();
        std::thread::spawn(move || {
            for answer in replies {
                let (mut s, _) = listener.accept().unwrap();
                let (head, body) = super::super::read_request(&mut s);
                let (status, reply) = answer(&body);
                seen.lock().unwrap().push(format!("{head}\n\n{body}"));
                let _ = write!(s, "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}", reply.len());
            }
        });
        (ClickUp::at(&base, "pk_test_token".into()), got)
    }

    fn sent_body(sent: &str) -> Value {
        serde_json::from_str(sent.split("\n\n").nth(1).unwrap()).unwrap()
    }

    fn line(sent: &str) -> &str {
        sent.lines().next().unwrap()
    }

    /// Noon UTC on a day, in ClickUp's milliseconds: the same day in any
    /// time zone the tests run in.
    fn noon(y: i32, m: u32, d: u32) -> i64 {
        Utc.with_ymd_and_hms(y, m, d, 12, 0, 0)
            .unwrap()
            .timestamp_millis()
    }

    fn now() -> NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, 11, 20)
            .unwrap()
            .and_hms_opt(12, 0, 0)
            .unwrap()
    }

    fn list(id: &str) -> RemoteCalendar {
        RemoteCalendar {
            id: id.into(),
            tasks: true,
            ..Default::default()
        }
    }

    const STATUSES: &str = r#"{"id":"L1","statuses":[
        {"status":"shipped","type":"closed","orderindex":2},
        {"status":"to do","type":"open","orderindex":0},
        {"status":"in review","type":"custom","orderindex":1}]}"#;

    /// The server's copy of a task: open, due on Nov 25 at 09:00 UTC, an
    /// hour's estimate, tagged "keep" and "old".
    fn server_task() -> Value {
        json!({"id":"T1","name":"Water plants","markdown_description":"in the hall",
            "status":{"status":"to do","type":"open"},"priority":{"id":"3","priority":"normal"},
            "due_date": (noon(2026, 11, 25) - 3 * 3_600_000).to_string(),
            "time_estimate": 3_600_000,"date_updated":"1795000000000",
            "tags":[{"name":"keep"},{"name":"old"}],"list":{"id":"L1"}})
    }

    fn same_task(_: &str) -> (&'static str, String) {
        ("200 OK", server_task().to_string())
    }

    fn ok(_: &str) -> (&'static str, String) {
        ("200 OK", "{}".into())
    }

    /// The task here as it came in, before any change.
    fn here() -> Task {
        let v = server_task();
        let f = task_of(&v).unwrap();
        let x = f.extra.unwrap();
        Task {
            id: 5,
            title: f.title,
            notes: f.notes,
            due: f.due,
            priority: f.priority,
            done: f.done,
            tags: x.tags,
            duration_min: x.duration_min.flatten(),
            uid: Some("T1".into()),
            href: Some("T1".into()),
            raw: Some(v.to_string()),
            list: 1,
            ..Default::default()
        }
    }

    #[test]
    fn priorities_go_both_ways() {
        for p in 1..=4 {
            assert_eq!(priority_out(priority_in(Some(p))), Some(p));
        }
        assert_eq!(priority_out(0), None);
        assert_eq!(priority_in(None), 0);
        assert_eq!(level(&json!({"priority":"high"})), Some(2));
        assert_eq!(level(&Value::Null), None);
    }

    #[test]
    fn lists_are_found_in_folders_and_out_of_them() {
        let (mut c, got) = stand_in(vec![
            |_| {
                (
                    "200 OK",
                    r#"{"teams":[{"id":"9001","name":"Home team"}]}"#.into(),
                )
            },
            |_| {
                (
                    "200 OK",
                    r##"{"spaces":[{"id":"S1","name":"Home","color":"#ff0000"}]}"##.into(),
                )
            },
            |_| {
                ("200 OK", r##"{"folders":[{"id":"F1","name":"Chores","lists":[{"id":"L1","name":"Errands"}]},
                    {"id":"F2","name":"Old","archived":true,"lists":[{"id":"L9","name":"Gone"}]}]}"##.into())
            },
            |_| {
                ("200 OK", r##"{"lists":[{"id":"L2","name":"Inbox","color":"#00ff00","permission_level":"read"},
                    {"id":"L3","name":"Archived","archived":true}]}"##.into())
            },
        ]);
        let lists = c.list_calendars().unwrap();
        assert_eq!(
            lists
                .iter()
                .map(|l| (l.id.as_str(), l.name.as_str()))
                .collect::<Vec<_>>(),
            [("L1", "Home / Errands"), ("L2", "Home / Inbox")]
        );
        assert!(lists.iter().all(|l| l.tasks && !l.events));
        assert_eq!(lists[0].color, Some([0xff, 0, 0]));
        assert_eq!(lists[1].color, Some([0, 0xff, 0]));
        assert!(!lists[0].read_only && lists[1].read_only);
        let got = got.lock().unwrap();
        assert_eq!(
            got.iter().map(|s| line(s)).collect::<Vec<_>>(),
            [
                "GET /api/v2/team HTTP/1.1",
                "GET /api/v2/team/9001/space?archived=false HTTP/1.1",
                "GET /api/v2/space/S1/folder?archived=false HTTP/1.1",
                "GET /api/v2/space/S1/list?archived=false HTTP/1.1",
            ]
        );
        // a personal token goes as it is, with no "Bearer"
        let head = got[0].to_lowercase();
        assert!(
            head.lines()
                .any(|l| l.trim_end() == "authorization: pk_test_token"),
            "{head}"
        );
        assert!(!head.contains("bearer"));
    }

    #[test]
    fn a_whole_read_maps_every_field_across_pages() {
        let (mut c, got) = stand_in(vec![
            |_| {
                let v = json!({"last_page": false, "tasks": [
                    {"id":"T1","name":"Write report","markdown_description":"**two** pages\n- [ ] intro",
                     "text_content":"two pages","status":{"status":"shipped","type":"closed"},
                     "priority":{"id":"1","priority":"urgent"},"due_date": noon(2026, 11, 25).to_string(),
                     "time_estimate": 5_400_000,"tags":[{"name":"work"},{"name":"home"}],
                     "date_updated":"1795000000002","list":{"id":"L1"}},
                    {"id":"T2","name":"Plain","text_content":"no markdown","status":{"status":"to do","type":"open"},
                     "priority":null,"due_date":null,"time_estimate":null,"tags":[],
                     "date_updated":"1795000000001","list":{"id":"L1"}},
                    {"id":"T3","name":"Put away","archived":true,"date_updated":"1795000000000","list":{"id":"L1"}},
                ]});
                ("200 OK", v.to_string())
            },
            |_| {
                let v = json!({"last_page": true, "tasks": [
                    {"id":"T4","name":"Low one","status":{"status":"in review","type":"custom"},
                     "priority":{"id":"4","priority":"low"},"due_date": noon(2026, 12, 1),
                     "date_updated": 1_795_000_000_009_i64,"list":{"id":"L1"}},
                    {"id":"T5","name":"Lives elsewhere","date_updated":"1795000000000","list":{"id":"L7"}},
                ]});
                ("200 OK", v.to_string())
            },
        ]);
        let d = c.pull_tasks(&list("L1"), None, now()).unwrap();
        assert!(d.full);
        assert!(d.deletes.is_empty());
        assert_eq!(
            d.state.as_deref(),
            Some(format!("1795000000009/{}", now().and_utc().timestamp()).as_str())
        );
        assert_eq!(
            d.tasks.iter().map(|t| t.uid.as_str()).collect::<Vec<_>>(),
            ["T1", "T2", "T4"]
        );
        let f = &d.tasks[0];
        assert_eq!(
            (
                f.title.as_str(),
                f.notes.as_str(),
                f.priority,
                f.done,
                f.href.as_deref()
            ),
            (
                "Write report",
                "**two** pages\n- [ ] intro",
                1,
                true,
                Some("T1")
            )
        );
        assert_eq!(f.due, NaiveDate::from_ymd_opt(2026, 11, 25));
        assert_eq!(
            f.extra,
            Some(TaskExtra {
                tags: vec!["work".into(), "home".into()],
                duration_min: Some(Some(90)),
                earliest: None,
                parent: None,
            })
        );
        let raw: Value = serde_json::from_str(f.raw.as_deref().unwrap()).unwrap();
        assert_eq!(raw["date_updated"], "1795000000002");
        let f = &d.tasks[1];
        assert_eq!(
            (f.notes.as_str(), f.priority, f.done, f.due),
            ("no markdown", 0, false, None)
        );
        assert_eq!(f.extra.as_ref().unwrap().duration_min, Some(None));
        let f = &d.tasks[2];
        assert_eq!(
            (f.priority, f.done, f.due),
            (9, false, NaiveDate::from_ymd_opt(2026, 12, 1))
        );
        let got = got.lock().unwrap();
        assert_eq!(
            line(&got[0]),
            "GET /api/v2/list/L1/task?include_closed=true&subtasks=true&include_markdown_description=true&order_by=updated&page=0 HTTP/1.1"
        );
        assert!(line(&got[1]).contains("&page=1 "));
        assert!(!got[0].contains("date_updated_gt"));
    }

    #[test]
    fn a_later_read_asks_only_for_what_changed() {
        let (mut c, got) = stand_in(vec![
            |_| {
                let v = json!({"last_page": false, "tasks": [
                    {"id":"T1","name":"Changed","status":{"type":"open"},"date_updated":"1795000000050","list":{"id":"L1"}},
                    {"id":"T2","name":"Moved","status":{"type":"open"},"date_updated":"1795000000060","list":{"id":"L2"}},
                    {"id":"T3","name":"Archived","archived":true,"date_updated":"1795000000040","list":{"id":"L1"}},
                ]});
                ("200 OK", v.to_string())
            },
            |_| ("200 OK", r#"{"tasks":[]}"#.into()),
        ]);
        let whole_at = now().and_utc().timestamp() - 3600;
        let state = state_of(1_795_000_000_000, whole_at);
        let d = c.pull_tasks(&list("L1"), Some(&state), now()).unwrap();
        assert!(!d.full);
        assert_eq!(
            d.tasks.iter().map(|t| t.uid.as_str()).collect::<Vec<_>>(),
            ["T1"]
        );
        assert_eq!(
            d.deletes,
            vec![RemoteKey::Href("T2".into()), RemoteKey::Href("T3".into())]
        );
        // the newest change is kept; the time of the whole read stays
        assert_eq!(d.state, Some(state_of(1_795_000_000_060, whole_at)));
        let got = got.lock().unwrap();
        // an empty page ends the read
        assert_eq!(got.len(), 2);
        assert!(line(&got[0]).contains("&page=0&date_updated_gt=1795000000000 "));
        assert!(line(&got[1]).contains("&page=1&date_updated_gt=1795000000000 "));
    }

    #[test]
    fn a_list_is_read_whole_again_after_a_day() {
        let (mut c, got) = stand_in(vec![
            |_| ("200 OK", r#"{"last_page":true,"tasks":[]}"#.into()),
            |_| ("200 OK", r#"{"last_page":true,"tasks":[]}"#.into()),
        ]);
        let old = state_of(1_795_000_000_000, now().and_utc().timestamp() - 25 * 3600);
        let d = c.pull_tasks(&list("L1"), Some(&old), now()).unwrap();
        assert!(d.full);
        assert_eq!(d.state, Some(state_of(0, now().and_utc().timestamp())));
        // a state in some other shape is a whole read too
        assert!(c.pull_tasks(&list("L1"), Some("x"), now()).unwrap().full);
        let got = got.lock().unwrap();
        assert!(got.iter().all(|s| !s.contains("date_updated_gt")));
    }

    #[test]
    fn a_change_sends_only_what_changed() {
        let (mut c, got) = stand_in(vec![same_task, |b| {
            let mut v = server_task();
            v["name"] = serde_json::from_str::<Value>(b).unwrap()["name"].clone();
            v["date_updated"] = json!("1795000000500");
            v.as_object_mut().unwrap().remove("markdown_description");
            ("200 OK", v.to_string())
        }]);
        let task = Task {
            title: "Water the plants".into(),
            ..here()
        };
        let Some(PushResult::TaskSaved {
            sent, uid, href, ..
        }) = c.save_task_native(&list("L1"), &task)
        else {
            panic!()
        };
        assert_eq!((uid.as_str(), href.as_str(), sent.id), ("T1", "T1", 5));
        let raw: Value = serde_json::from_str(sent.raw.as_deref().unwrap()).unwrap();
        assert_eq!(raw["date_updated"], "1795000000500");
        assert_eq!(raw["markdown_description"], "in the hall");
        let got = got.lock().unwrap();
        assert_eq!(
            line(&got[0]),
            "GET /api/v2/task/T1?include_markdown_description=true HTTP/1.1"
        );
        assert_eq!(line(&got[1]), "PUT /api/v2/task/T1 HTTP/1.1");
        // the same day keeps ClickUp's time: no due_date goes out
        assert_eq!(sent_body(&got[1]), json!({"name": "Water the plants"}));
        assert!(got[1]
            .to_lowercase()
            .contains("content-type: application/json"));

        // a new day, a cleared estimate, a new priority and cleared notes
        let task = Task {
            due: NaiveDate::from_ymd_opt(2026, 11, 26),
            duration_min: None,
            priority: 1,
            notes: String::new(),
            ..here()
        };
        let a = Value::Object(changes(&task, &server_task()));
        assert_eq!(
            a,
            json!({"due_date": millis_of(NaiveDate::from_ymd_opt(2026, 11, 26).unwrap()),
                "due_date_time": false, "time_estimate": null, "priority": 1, "description": " "})
        );
        assert_eq!(
            day_of(millis_of(NaiveDate::from_ymd_opt(2026, 11, 26).unwrap())),
            NaiveDate::from_ymd_opt(2026, 11, 26)
        );
        let task = Task {
            due: None,
            priority: 0,
            notes: "by the window".into(),
            ..here()
        };
        let a = Value::Object(changes(&task, &server_task()));
        assert_eq!(
            a,
            json!({"due_date": null, "priority": null, "markdown_content": "by the window"})
        );
        assert!(changes(&here(), &server_task()).is_empty());
    }

    #[test]
    fn ticking_off_sends_the_lists_closed_status() {
        let (mut c, got) = stand_in(vec![same_task, |_| ("200 OK", STATUSES.into()), same_task]);
        let task = Task {
            done: true,
            ..here()
        };
        assert!(matches!(
            c.save_task_native(&list("L1"), &task),
            Some(PushResult::TaskSaved { .. })
        ));
        let got = got.lock().unwrap();
        assert_eq!(line(&got[1]), "GET /api/v2/list/L1 HTTP/1.1");
        assert_eq!(line(&got[2]), "PUT /api/v2/task/T1 HTTP/1.1");
        assert_eq!(sent_body(&got[2]), json!({"status": "shipped"}));

        // and opening it again sends the first open status
        let (mut c, got) = stand_in(vec![
            |_| {
                let mut v = server_task();
                v["status"] = json!({"status":"shipped","type":"closed"});
                ("200 OK", v.to_string())
            },
            |_| ("200 OK", STATUSES.into()),
            same_task,
        ]);
        let mut old = server_task();
        old["status"] = json!({"status":"shipped","type":"closed"});
        let task = Task {
            raw: Some(old.to_string()),
            ..here()
        };
        assert!(matches!(
            c.save_task_native(&list("L1"), &task),
            Some(PushResult::TaskSaved { .. })
        ));
        assert_eq!(
            sent_body(&got.lock().unwrap()[2]),
            json!({"status": "to do"})
        );
    }

    #[test]
    fn a_list_with_no_closed_status_refuses_the_tick() {
        let (mut c, got) = stand_in(vec![same_task, |_| {
            (
                "200 OK",
                r#"{"statuses":[{"status":"to do","type":"open","orderindex":0}]}"#.into(),
            )
        }]);
        let task = Task {
            done: true,
            ..here()
        };
        match c.save_task_native(&list("L1"), &task) {
            Some(PushResult::Failed {
                error: SyncError::Other(why),
            }) => assert!(why.contains("no closed status"), "{why}"),
            other => panic!("{other:?}"),
        }
        // nothing was written, and no guessed "complete" went out
        let got = got.lock().unwrap();
        assert_eq!(got.len(), 2);
        assert!(got.iter().all(|s| !s.starts_with("PUT")));
    }

    #[test]
    fn tags_are_added_and_taken_off_one_by_one() {
        let (mut c, got) = stand_in(vec![same_task, ok, ok, same_task]);
        let task = Task {
            tags: vec!["Keep".into(), "new tag".into()],
            ..here()
        };
        assert!(matches!(
            c.save_task_native(&list("L1"), &task),
            Some(PushResult::TaskSaved { .. })
        ));
        let got = got.lock().unwrap();
        assert_eq!(
            got.iter().map(|s| line(s)).collect::<Vec<_>>(),
            [
                "GET /api/v2/task/T1?include_markdown_description=true HTTP/1.1",
                "POST /api/v2/task/T1/tag/new%20tag HTTP/1.1",
                "DELETE /api/v2/task/T1/tag/old HTTP/1.1",
                "GET /api/v2/task/T1?include_markdown_description=true HTTP/1.1",
            ]
        );
    }

    #[test]
    fn a_task_changed_or_deleted_in_clickup_is_a_conflict() {
        let (mut c, got) = stand_in(vec![
            |_| {
                let mut v = server_task();
                v["date_updated"] = json!("1795000000999");
                ("200 OK", v.to_string())
            },
            |_| {
                (
                    "404 Not Found",
                    r#"{"err":"Task not found, deleted","ECODE":"ITEM_013"}"#.into(),
                )
            },
        ]);
        let task = Task {
            title: "Mine".into(),
            ..here()
        };
        assert!(matches!(
            c.save_task_native(&list("L1"), &task),
            Some(PushResult::TaskConflict { task: 5 })
        ));
        assert!(matches!(
            c.save_task_native(&list("L1"), &task),
            Some(PushResult::TaskConflict { task: 5 })
        ));
        assert!(got.lock().unwrap().iter().all(|s| s.starts_with("GET")));
    }

    #[test]
    fn a_list_whose_custom_type_is_used_up_gets_an_ordinary_task() {
        let (mut c, got) = stand_in(vec![
            |_| {
                (
                    "400 Bad Request",
                    r#"{"err":"Max usage for custom task types reached","ECODE":"ITEM_246"}"#
                        .into(),
                )
            },
            |b| {
                let mut v: Value = serde_json::from_str(b).unwrap();
                v["id"] = json!("NEW2");
                ("200 OK", v.to_string())
            },
        ]);
        let task = Task {
            id: 8,
            title: "Send the draft".into(),
            ..Default::default()
        };
        match c.save_task_native(&list("L1"), &task) {
            Some(PushResult::TaskSaved { href, .. }) => assert_eq!(href, "NEW2"),
            other => panic!("{other:?}"),
        }
        let got = got.lock().unwrap();
        assert_eq!(
            got.len(),
            2,
            "asked once as the List's type, once as a task"
        );
        assert!(sent_body(&got[0]).get("custom_item_id").is_none());
        assert_eq!(sent_body(&got[1])["custom_item_id"], json!(0));
        assert_eq!(sent_body(&got[1])["name"], json!("Send the draft"));
    }

    #[test]
    fn another_refusal_is_not_tried_again_as_a_task() {
        let (mut c, got) = stand_in(vec![|_| {
            (
                "400 Bad Request",
                r#"{"err":"Bad name","ECODE":"ITEM_015"}"#.into(),
            )
        }]);
        let task = Task {
            id: 9,
            title: "x".into(),
            ..Default::default()
        };
        assert!(matches!(
            c.save_task_native(&list("L1"), &task),
            Some(PushResult::Failed { .. })
        ));
        assert_eq!(got.lock().unwrap().len(), 1);
    }

    #[test]
    fn a_new_task_is_made_with_its_fields() {
        let (mut c, got) = stand_in(vec![|_| ("200 OK", STATUSES.into()), |b| {
            let mut v: Value = serde_json::from_str(b).unwrap();
            v["id"] = json!("NEW1");
            ("200 OK", v.to_string())
        }]);
        let task = Task {
            id: 7,
            title: "Call Sam".into(),
            notes: "about **the trip**".into(),
            priority: 3,
            due: NaiveDate::from_ymd_opt(2026, 12, 1),
            duration_min: Some(30),
            done: true,
            tags: vec!["phone".into()],
            ..Default::default()
        };
        match c.save_task_native(&list("L1"), &task) {
            Some(PushResult::TaskSaved {
                uid, href, sent, ..
            }) => assert_eq!((uid.as_str(), href.as_str(), sent.id), ("NEW1", "NEW1", 7)),
            other => panic!("{other:?}"),
        }
        let got = got.lock().unwrap();
        assert_eq!(line(&got[1]), "POST /api/v2/list/L1/task HTTP/1.1");
        assert_eq!(
            sent_body(&got[1]),
            json!({"name": "Call Sam", "markdown_content": "about **the trip**", "priority": 2,
                "due_date": millis_of(NaiveDate::from_ymd_opt(2026, 12, 1).unwrap()),
                "due_date_time": false, "time_estimate": 1_800_000, "tags": ["phone"],
                "status": "shipped"})
        );
    }

    #[test]
    fn a_task_is_deleted_and_one_already_gone_is_fine() {
        let (mut c, got) = stand_in(vec![ok, |_| {
            (
                "404 Not Found",
                r#"{"err":"Task not found","ECODE":"ITEM_013"}"#.into(),
            )
        }]);
        c.delete(&list("L1"), "T9", None).unwrap();
        c.delete(&list("L1"), "T9", None).unwrap();
        assert_eq!(
            line(&got.lock().unwrap()[0]),
            "DELETE /api/v2/task/T9 HTTP/1.1"
        );
    }

    #[test]
    fn failures_are_told_apart() {
        let (mut c, _) = stand_in(vec![
            |_| {
                (
                    "401 Unauthorized",
                    r#"{"err":"Token invalid","ECODE":"OAUTH_025"}"#.into(),
                )
            },
            |_| {
                (
                    "400 Bad Request",
                    r#"{"err":"Authorization header required","ECODE":"OAUTH_017"}"#.into(),
                )
            },
            |_| ("429 Too Many Requests", "{}".into()),
            |_| {
                (
                    "400 Bad Request",
                    r#"{"err":"Priority invalid","ECODE":"INPUT_001"}"#.into(),
                )
            },
        ]);
        assert_eq!(c.list_calendars().unwrap_err(), SyncError::Auth);
        assert_eq!(c.list_calendars().unwrap_err(), SyncError::Auth);
        assert_eq!(
            c.pull_tasks(&list("L1"), None, now()).unwrap_err(),
            SyncError::RateLimited
        );
        match c.delete(&list("L1"), "T1", None) {
            Err(SyncError::Other(why)) => assert!(why.contains("Priority invalid"), "{why}"),
            other => panic!("{other:?}"),
        }
        assert!(matches!(
            c.pull(&list("L1"), None, now()),
            Err(SyncError::Other(_))
        ));
    }

    #[test]
    fn an_unreadable_answer_is_not_an_empty_account() {
        // a 200 that is not ClickUp's JSON, or JSON without the list, used
        // to look like "no teams" / "no tasks" and the next take-in dropped
        // every local ClickUp list or every task on the list
        let (mut c, _) = stand_in(vec![
            |_| ("200 OK", "<html>sign in</html>".into()),
            |_| ("200 OK", "{}".into()),
            |_| ("200 OK", "{}".into()),
        ]);
        assert!(c.list_calendars().is_err(), "HTML is not an empty account");
        assert!(
            c.list_calendars().is_err(),
            "JSON with no teams is not an empty account"
        );
        assert!(
            c.pull_tasks(&list("L1"), None, now()).is_err(),
            "JSON with no tasks is not an empty list"
        );
        // a real empty account, or a list with no tasks, is still empty
        let (mut c, _) = stand_in(vec![|_| ("200 OK", r#"{"teams":[]}"#.into()), |_| {
            ("200 OK", r#"{"last_page":true,"tasks":[]}"#.into())
        }]);
        assert!(c.list_calendars().unwrap().is_empty());
        let d = c.pull_tasks(&list("L1"), None, now()).unwrap();
        assert!(d.full && d.tasks.is_empty());
    }

    #[test]
    fn the_token_goes_only_to_clickup() {
        assert_eq!(ClickUp::new(" pk_1 ".into()).base, API);
        assert_eq!(ClickUp::new(" pk_1 ".into()).token, "pk_1");
        for base in [
            "https://evil.example/api/v2",
            "http://api.clickup.com/api/v2",
            "http://localhost:8080/api/v2",
        ] {
            let mut c = ClickUp::at(base, "pk_1".into());
            assert!(
                matches!(c.list_calendars(), Err(SyncError::Other(_))),
                "{base}"
            );
        }
    }
}
