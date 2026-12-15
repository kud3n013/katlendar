//! Google Calendar, reached over Google's CalDAV address with a sign-in
//! through the browser. katlendar signs in as its own Google Cloud client
//! ([`CLIENT_ID`]), or as one the person brings.

use super::caldav::CalDav;
use super::oauth::{url_decode, url_encode, OAuthApp};
use super::{Delta, Guard, LabelDelta, Provider, PushResult, RemoteCalendar, SyncError};
use crate::model::{label_key, parse_hex, Event, EventLabel, Task};
use chrono::NaiveDateTime;
use serde_json::{json, Value};

const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
/// Google Calendar's own API, for what its CalDAV address leaves out
pub const API: &str = "https://www.googleapis.com/calendar/v3";

/// katlendar's own OAuth client with Google, of the type "Desktop app".
/// Google gives such a client a secret but treats it as no secret, since
/// every copy of the program carries it. It is in the Google Cloud
/// project "katlendar", with the CalDAV API, the Google Calendar API (for
/// the labels events carry, see [`GoogleDav`]) and the calendar scope.
pub const CLIENT_ID: &str =
    "341104243855-o6g1it6l71i09ojc05bp3ae8g881dp9u.apps.googleusercontent.com";
const CLIENT_SECRET: &str = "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";

/// The client ID to sign in with: the person's own when they gave one,
/// otherwise katlendar's. `None` when there is neither.
pub fn client_id(own: &str) -> Option<String> {
    let own = own.trim();
    let id = if own.is_empty() { CLIENT_ID } else { own };
    (!id.is_empty()).then(|| id.to_string())
}

/// The registration to sign in with. `email` fills in the account on
/// Google's page. katlendar's own client takes its own secret, so that
/// is never kept with an account.
pub fn app(client_id: &str, client_secret: &str, email: &str) -> OAuthApp {
    let client_id = client_id.trim();
    let client_secret = if client_id == CLIENT_ID && !CLIENT_ID.is_empty() {
        CLIENT_SECRET
    } else {
        client_secret.trim()
    };
    OAuthApp {
        auth_url: "https://accounts.google.com/o/oauth2/v2/auth".into(),
        token_url: TOKEN_URL.into(),
        client_id: client_id.to_string(),
        client_secret: Some(client_secret.to_string()).filter(|s| !s.is_empty()),
        // Google's CalDAV address takes nothing narrower
        scope: "https://www.googleapis.com/auth/calendar".into(),
        // "offline" and "consent" make Google hand out a refresh token
        extra: vec![
            ("access_type".into(), "offline".into()),
            ("prompt".into(), "consent".into()),
            ("login_hint".into(), email.trim().to_string()),
        ],
        localhost_redirect: false,
    }
}

/// The client ID and secret out of the JSON file the Google Cloud console
/// offers for download, when that is pasted whole.
pub fn from_client_json(text: &str) -> Option<(String, String)> {
    let v: Value = serde_json::from_str(text.trim()).ok()?;
    let c = v.get("installed").or_else(|| v.get("web")).unwrap_or(&v);
    let id = c["client_id"].as_str()?.trim().to_string();
    Some((
        id,
        c["client_secret"].as_str().unwrap_or("").trim().to_string(),
    ))
}

/// Where a Google account's calendars are asked for.
pub fn server(email: &str) -> String {
    format!(
        "https://apidata.googleusercontent.com/caldav/v2/{}/user",
        url_encode(email.trim())
    )
}

/// What the keyring holds for a Google account, as one text.
pub fn pack(refresh_token: &str, client_secret: &str) -> String {
    json!({ "refresh_token": refresh_token, "client_secret": client_secret }).to_string()
}

/// The refresh token and client secret out of the keyring's text.
pub fn unpack(secret: &str) -> Option<(String, String)> {
    let v: Value = serde_json::from_str(secret).ok()?;
    Some((
        v["refresh_token"].as_str()?.to_string(),
        v["client_secret"].as_str().unwrap_or("").to_string(),
    ))
}

/// Tells Google to forget the sign-in, on signing out.
pub fn revoke(refresh_token: &str) {
    let _ = ureq::post("https://oauth2.googleapis.com/revoke")
        .config()
        .timeout_global(Some(std::time::Duration::from_secs(20)))
        .http_status_as_error(false)
        .build()
        .send_form([("token", refresh_token)]);
}

/// A Google account: its CalDAV address for the events and tasks, and
/// Google's own API for the labels events carry, which CalDAV drops. The
/// labels are read alone: when they can't be (the API is not switched on
/// for the sign-in's Google Cloud project), the events still come.
pub struct GoogleDav {
    pub dav: CalDav,
    /// where the API is reached; another address only in tests
    pub api: String,
    pub token: String,
}

impl GoogleDav {
    pub fn new(dav: CalDav, token: &str) -> GoogleDav {
        GoogleDav {
            dav,
            api: API.into(),
            token: token.to_string(),
        }
    }

    fn get(&self, url: &str) -> Result<Value, SyncError> {
        // the token only goes to the API itself
        let local = self.api.starts_with("http://127.0.0.1:");
        if !url.starts_with(&self.api) || !(self.api.starts_with("https://") || local) {
            return Err(SyncError::Other("not the API's address".into()));
        }
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(std::time::Duration::from_secs(30)))
            .http_status_as_error(false)
            .max_redirects(0)
            .build()
            .into();
        let req = ureq::http::Request::builder()
            .method("GET")
            .uri(url)
            .header("User-Agent", "katlendar")
            .header("Authorization", format!("Bearer {}", self.token))
            .body(String::new())
            .map_err(|e| SyncError::Other(e.to_string()))?;
        let mut resp = agent
            .run(req)
            .map_err(|e| SyncError::Network(e.to_string()))?;
        let status = resp.status().as_u16();
        let body = resp
            .body_mut()
            .with_config()
            .limit(64 * 1024 * 1024)
            .read_to_string()
            .unwrap_or_default();
        let body: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
        match status {
            200..=299 => Ok(body),
            401 => Err(SyncError::Auth),
            404 => Err(SyncError::Gone),
            410 => Err(SyncError::TokenExpired),
            429 | 503 | 504 => Err(SyncError::RateLimited),
            code => Err(SyncError::Other(format!(
                "{code}: {}",
                body["error"]["message"].as_str().unwrap_or("")
            ))),
        }
    }

    /// The labels of a calendar, and those of its events that changed since
    /// `state`, or all of them without one.
    pub fn labels(
        &self,
        cal: &RemoteCalendar,
        state: Option<&str>,
    ) -> Result<LabelDelta, SyncError> {
        let id = calendar_id(&cal.id).ok_or(SyncError::Gone)?;
        let base = format!("{}/calendars/{}", self.api, url_encode(&id));
        let c = self.get(&format!(
            "{base}?eventLabelVersion=1&fields=labelProperties"
        ))?;
        let labels = labels_of(&c);
        // the same asked each time, as Google wants with a sync token
        let first = format!("{base}/events?eventLabelVersion=1&showDeleted=true&maxResults=2500&fields=items(iCalUID,status,eventLabelId,originalStartTime),nextPageToken,nextSyncToken");
        let mut out = LabelDelta {
            labels,
            full: state.is_none(),
            ..Default::default()
        };
        let mut page: Option<String> = None;
        for _ in 0..200 {
            let mut url = first.clone();
            if let Some(s) = state {
                url += &format!("&syncToken={}", url_encode(s));
            }
            if let Some(p) = &page {
                url += &format!("&pageToken={}", url_encode(p));
            }
            let v = self.get(&url)?;
            for item in v["items"].as_array().into_iter().flatten() {
                if let Some((key, label)) = event_label_of(item) {
                    if label.is_some() || !out.full {
                        out.events.push((key, label));
                    }
                }
            }
            match v["nextPageToken"].as_str() {
                Some(p) => page = Some(p.to_string()),
                None => {
                    out.state = v["nextSyncToken"].as_str().map(str::to_string);
                    return Ok(out);
                }
            }
        }
        Err(SyncError::Other("the list did not end".into()))
    }
}

/// The calendar's id in Google's API, out of its CalDAV address, as in
/// `/caldav/v2/<id>/events/`.
pub fn calendar_id(href: &str) -> Option<String> {
    let rest = href.split_once("/caldav/v2/")?.1;
    let id = rest.split('/').next().filter(|s| !s.is_empty())?;
    // a "+" in a path is itself, not a space
    Some(url_decode(&id.replace('+', "%2B")))
}

/// A calendar's labels out of its JSON.
fn labels_of(c: &Value) -> Vec<EventLabel> {
    c["labelProperties"]["eventLabels"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|l| {
            Some(EventLabel {
                id: l["id"].as_str().filter(|s| !s.is_empty())?.to_string(),
                name: l["name"].as_str().unwrap_or("").trim().to_string(),
                color: l["backgroundColor"].as_str().and_then(parse_hex)?,
            })
        })
        .collect()
}

/// Which event an item of the event list is, as `label_key`, and the
/// label it carries now: none once it is deleted.
fn event_label_of(v: &Value) -> Option<(String, Option<String>)> {
    let uid = v["iCalUID"].as_str().filter(|s| !s.is_empty())?;
    let o = &v["originalStartTime"];
    // one changed occurrence: named as its start is in the iCalendar text
    let rid = if let Some(d) = o["date"].as_str() {
        Some(d.replace('-', ""))
    } else {
        o["dateTime"]
            .as_str()
            .and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok())
            .map(|t| t.naive_utc().format("%Y%m%dT%H%M%SZ").to_string())
    };
    let label = v["eventLabelId"]
        .as_str()
        .filter(|s| !s.is_empty() && v["status"].as_str() != Some("cancelled"))
        .map(str::to_string);
    Some((label_key(uid, rid.as_deref()), label))
}

impl Provider for GoogleDav {
    fn list_calendars(&mut self) -> Result<Vec<RemoteCalendar>, SyncError> {
        self.dav.list_calendars()
    }
    fn pull(
        &mut self,
        cal: &RemoteCalendar,
        state: Option<&str>,
        now: NaiveDateTime,
    ) -> Result<Delta, SyncError> {
        let mut d = self.dav.pull(cal, state, now)?;
        let r = match self.labels(cal, cal.labels_state.as_deref()) {
            Err(SyncError::TokenExpired) => self.labels(cal, None),
            r => r,
        };
        // a debug build says why labels were skipped; a release stays quiet
        #[cfg(debug_assertions)]
        match &r {
            Ok(l) => eprintln!(
                "google labels, {}: {} labels, {} events",
                cal.id,
                l.labels.len(),
                l.events.len()
            ),
            Err(e) => eprintln!("google labels, {}: skipped: {e:?}", cal.id),
        }
        d.labels = r.ok();
        Ok(d)
    }
    fn pull_tasks(
        &mut self,
        cal: &RemoteCalendar,
        state: Option<&str>,
        now: NaiveDateTime,
    ) -> Result<Delta, SyncError> {
        self.dav.pull_tasks(cal, state, now)
    }
    fn home(&self) -> Option<String> {
        self.dav.home()
    }
    fn forget_home(&mut self) {
        self.dav.forget_home()
    }
    fn save_native(&mut self, cal: &RemoteCalendar, e: &Event) -> Option<PushResult> {
        self.dav.save_native(cal, e)
    }
    fn save_task_native(&mut self, cal: &RemoteCalendar, t: &Task) -> Option<PushResult> {
        self.dav.save_task_native(cal, t)
    }
    fn get(&mut self, href: &str) -> Result<(String, Option<String>), SyncError> {
        Provider::get(&mut self.dav, href)
    }
    fn put(
        &mut self,
        cal: &RemoteCalendar,
        href: &str,
        ics: &str,
        guard: &Guard,
    ) -> Result<Option<String>, SyncError> {
        self.dav.put(cal, href, ics, guard)
    }
    fn delete(
        &mut self,
        cal: &RemoteCalendar,
        href: &str,
        etag: Option<&str>,
    ) -> Result<(), SyncError> {
        self.dav.delete(cal, href, etag)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn own_client_wins_over_katlendars() {
        assert_eq!(client_id("  mine  ").as_deref(), Some("mine"));
        assert_eq!(
            client_id(" ").as_deref(),
            (!CLIENT_ID.is_empty()).then_some(CLIENT_ID)
        );
        assert_eq!(app("mine", " s ", "").client_secret.as_deref(), Some("s"));
        if !CLIENT_ID.is_empty() {
            assert_eq!(
                app(CLIENT_ID, "", "").client_secret.as_deref(),
                Some(CLIENT_SECRET)
            );
        }
    }

    #[test]
    fn the_downloaded_client_file_fills_both_fields() {
        let file = r#"{"installed":{"client_id":"1-abc.apps.googleusercontent.com","project_id":"k","client_secret":"not-secret","redirect_uris":["http://localhost"]}}"#;
        assert_eq!(
            from_client_json(file),
            Some((
                "1-abc.apps.googleusercontent.com".into(),
                "not-secret".into()
            ))
        );
        assert_eq!(from_client_json("1-abc.apps.googleusercontent.com"), None);
    }

    #[test]
    fn addresses_and_keyring_text() {
        assert_eq!(
            server(" sam@example.com "),
            "https://apidata.googleusercontent.com/caldav/v2/sam%40example.com/user"
        );
        let a = app(" id.apps.googleusercontent.com ", "", "sam@example.com");
        assert_eq!(
            (a.client_id.as_str(), a.client_secret),
            ("id.apps.googleusercontent.com", None)
        );
        assert!(a
            .extra
            .contains(&("access_type".to_string(), "offline".to_string())));
        assert_eq!(
            unpack(&pack("r\"t", "s")),
            Some(("r\"t".to_string(), "s".to_string()))
        );
        assert_eq!(unpack("a plain app password"), None);
    }

    #[test]
    fn a_calendars_id_out_of_its_caldav_address() {
        assert_eq!(
            calendar_id("/caldav/v2/sam%40example.com/events/").as_deref(),
            Some("sam@example.com")
        );
        assert_eq!(calendar_id("https://apidata.googleusercontent.com/caldav/v2/a+b%40group.calendar.google.com/events").as_deref(), Some("a+b@group.calendar.google.com"));
        assert_eq!(calendar_id("https://dav.example.org/cal/"), None);
    }

    #[test]
    fn an_events_label_and_occurrence() {
        let v = json!({"iCalUID": "u1", "eventLabelId": "L1"});
        assert_eq!(event_label_of(&v), Some(("u1".into(), Some("L1".into()))));
        // one changed occurrence, named as katlendar names it: in UTC
        let v = json!({"iCalUID": "u2", "eventLabelId": "L2", "originalStartTime": {"dateTime": "2026-11-18T10:00:00+01:00"}});
        assert_eq!(
            event_label_of(&v),
            Some(("u2 20261118T090000Z".into(), Some("L2".into())))
        );
        let v = json!({"iCalUID": "u3", "originalStartTime": {"date": "2026-11-18"}});
        assert_eq!(event_label_of(&v), Some(("u3 20261118".into(), None)));
        // deleted: it carries none any more
        let v = json!({"iCalUID": "u1", "eventLabelId": "L1", "status": "cancelled"});
        assert_eq!(event_label_of(&v), Some(("u1".into(), None)));
        assert_eq!(event_label_of(&json!({"id": "x"})), None);
    }

    /// A stand-in for Google's API: answers in order, keeps the request lines.
    fn stand_in(
        replies: Vec<(&'static str, String)>,
    ) -> (String, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
        use std::io::Write;
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!(
            "http://127.0.0.1:{}/calendar/v3",
            listener.local_addr().unwrap().port()
        );
        let got = std::sync::Arc::new(std::sync::Mutex::new(vec![]));
        let seen = got.clone();
        std::thread::spawn(move || {
            for (status, reply) in replies {
                let (mut s, _) = listener.accept().unwrap();
                let (head, _) = super::super::read_request(&mut s);
                seen.lock()
                    .unwrap()
                    .push(head.lines().next().unwrap_or("").to_string());
                let _ = write!(s, "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}", reply.len());
            }
        });
        (base, got)
    }

    #[test]
    fn reads_a_calendars_labels_page_by_page_then_what_changed() {
        let cal_json = r##"{"labelProperties":{"eventLabels":[{"id":"L1","backgroundColor":"#9f7fa7","name":" Gym "},{"id":"L2","backgroundColor":"#039BE5"},{"id":"bad","backgroundColor":"blue"}]}}"##;
        let (api, got) = stand_in(vec![
            ("200 OK", cal_json.into()),
            ("200 OK", r#"{"items":[{"iCalUID":"a","eventLabelId":"L1"},{"iCalUID":"b"}],"nextPageToken":"p2"}"#.into()),
            ("200 OK", r#"{"items":[{"iCalUID":"c","eventLabelId":"L2"}],"nextSyncToken":"s1"}"#.into()),
            ("200 OK", cal_json.into()),
            ("200 OK", r#"{"items":[{"iCalUID":"a","status":"cancelled"},{"iCalUID":"b","eventLabelId":"L1"}],"nextSyncToken":"s2"}"#.into()),
        ]);
        let g = GoogleDav {
            dav: CalDav::with_bearer("https://dav.example.org", "sam", "t", None),
            api,
            token: "t".into(),
        };
        let cal = RemoteCalendar {
            id: "/caldav/v2/sam%40example.com/events/".into(),
            ..Default::default()
        };
        let d = g.labels(&cal, None).unwrap();
        assert_eq!(
            d.labels,
            vec![
                EventLabel {
                    id: "L1".into(),
                    name: "Gym".into(),
                    color: [0x9f, 0x7f, 0xa7]
                },
                EventLabel {
                    id: "L2".into(),
                    name: "".into(),
                    color: [0x03, 0x9b, 0xe5]
                }
            ]
        );
        // a full read names only the events that carry one
        assert_eq!(
            d.events,
            vec![
                ("a".to_string(), Some("L1".to_string())),
                ("c".to_string(), Some("L2".to_string()))
            ]
        );
        assert_eq!((d.full, d.state.as_deref()), (true, Some("s1")));
        let d = g.labels(&cal, Some("s1")).unwrap();
        assert_eq!(
            d.events,
            vec![
                ("a".to_string(), None),
                ("b".to_string(), Some("L1".to_string()))
            ]
        );
        assert_eq!((d.full, d.state.as_deref()), (false, Some("s2")));
        let got = got.lock().unwrap();
        assert!(
            got[0].starts_with("GET /calendar/v3/calendars/sam%40example.com?eventLabelVersion=1"),
            "{}",
            got[0]
        );
        assert!(got[1].contains("/events?eventLabelVersion=1") && !got[1].contains("pageToken"));
        assert!(got[2].contains("&pageToken=p2"));
        assert!(got[4].contains("&syncToken=s1"));
    }

    #[test]
    fn the_token_goes_only_to_the_api() {
        let g = GoogleDav {
            dav: CalDav::with_bearer("https://dav.example.org", "sam", "t", None),
            api: API.into(),
            token: "t".into(),
        };
        assert!(matches!(
            g.get("https://evil.example.org/calendar/v3/x"),
            Err(SyncError::Other(_))
        ));
    }
}
