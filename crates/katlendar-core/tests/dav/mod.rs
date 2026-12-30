//! A stand-in CalDAV server, for the tests of the sync and, by its path, of
//! the window's undo (`src/syncing/undo_tests.rs`).
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

const NS: &str = r#"xmlns:d="DAV:" xmlns:cal="urn:ietf:params:xml:ns:caldav""#;

/// A CalDAV server as far as these tests need it: it has no change tags
/// unless `tag` is set, so each sync reads everything.
#[derive(Default)]
pub struct Dav {
    /// address, and whether it holds tasks rather than events
    pub collections: Vec<(&'static str, bool)>,
    /// what each address holds, as iCalendar text
    pub objects: BTreeMap<String, String>,
    /// the collection that answers every read with an error
    pub broken: Option<&'static str>,
    /// what it was asked to write or delete, as "PUT /address"
    pub writes: Vec<String>,
    /// the change tag of every collection; the same one means that nothing
    /// changed, and what they hold is not read
    pub tag: Option<&'static str>,
}

impl Dav {
    pub fn put_task(&mut self, list: &str, uid: &str) {
        self.objects.insert(
            format!("{list}{uid}.ics"),
            format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:x\r\nBEGIN:VTODO\r\nUID:{uid}\r\nDTSTAMP:20261101T000000Z\r\nSUMMARY:{uid}\r\nEND:VTODO\r\nEND:VCALENDAR\r\n"),
        );
    }

    pub fn put_event(&mut self, calendar: &str, uid: &str, title: &str) {
        self.objects.insert(
            format!("{calendar}{uid}.ics"),
            format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:x\r\nBEGIN:VEVENT\r\nUID:{uid}\r\nDTSTAMP:20261101T000000Z\r\nDTSTART:20261121T090000Z\r\nDTEND:20261121T100000Z\r\nSUMMARY:{title}\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"),
        );
    }

    /// A task moved to another list in another app.
    pub fn move_task(&mut self, uid: &str, from: &str, to: &str) {
        let task = self.objects.remove(&format!("{from}{uid}.ics")).unwrap();
        self.objects.insert(format!("{to}{uid}.ics"), task);
    }

    /// A collection deleted with all it holds.
    pub fn delete_collection(&mut self, address: &str) {
        self.collections.retain(|c| c.0 != address);
        self.objects.retain(|a, _| !a.starts_with(address));
    }

    /// How many events the server has under a name.
    pub fn events(&self, title: &str) -> usize {
        let name = format!("SUMMARY:{title}\r\n");
        self.objects
            .values()
            .filter(|o| o.contains("BEGIN:VEVENT") && o.contains(&name))
            .count()
    }

    pub fn answer(&mut self, method: &str, url: &str, body: &str) -> (u16, String) {
        let found = |address: &str, prop: String| {
            format!("<d:response><d:href>{address}</d:href><d:propstat><d:prop>{prop}</d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>")
        };
        let all = |parts: Vec<String>| {
            let parts = parts.concat();
            (
                207,
                format!("<?xml version=\"1.0\"?><d:multistatus {NS}>{parts}</d:multistatus>"),
            )
        };
        if self.broken == Some(url) {
            return (500, String::new());
        }
        if matches!(method, "PUT" | "DELETE") {
            self.writes.push(format!("{method} {url}"));
        }
        match method {
            "PROPFIND" if url == "/dav/" => {
                // the home itself is always there
                let mut parts = vec![found(
                    url,
                    "<d:resourcetype><d:collection/></d:resourcetype>".into(),
                )];
                parts.extend(self.collections.iter().map(|(address, tasks)| {
                    let kind = if *tasks { "VTODO" } else { "VEVENT" };
                    found(address, format!("<d:resourcetype><d:collection/><cal:calendar/></d:resourcetype><d:displayname>{address}</d:displayname><cal:supported-calendar-component-set><cal:comp name=\"{kind}\"/></cal:supported-calendar-component-set>"))
                }));
                all(parts)
            }
            "PROPFIND" => {
                let tag = |t| {
                    format!(
                        "<cs:getctag xmlns:cs=\"http://calendarserver.org/ns/\">{t}</cs:getctag>"
                    )
                };
                all(vec![found(url, self.tag.map(tag).unwrap_or_default())])
            }
            "REPORT" => {
                let kind = if body.contains("VTODO") {
                    "BEGIN:VTODO"
                } else {
                    "BEGIN:VEVENT"
                };
                all(self
                    .objects
                    .iter()
                    .filter(|(a, o)| a.starts_with(url) && o.contains(kind))
                    .map(|(a, o)| found(a, format!("<d:getetag>\"1\"</d:getetag><cal:calendar-data>{o}</cal:calendar-data>")))
                    .collect())
            }
            "GET" => match self.objects.get(url) {
                Some(o) => (200, o.clone()),
                None => (404, String::new()),
            },
            "PUT" => {
                self.objects.insert(url.into(), body.into());
                (201, String::new())
            }
            "DELETE" => match self.objects.remove(url) {
                Some(_) => (204, String::new()),
                None => (404, String::new()),
            },
            _ => (405, String::new()),
        }
    }
}

/// The stand-in, served on a free local port; returns its base address.
pub fn serve(dav: Arc<Mutex<Dav>>) -> String {
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let port = server.server_addr().to_ip().unwrap().port();
    std::thread::spawn(move || {
        for mut req in server.incoming_requests() {
            let mut body = String::new();
            req.as_reader().read_to_string(&mut body).unwrap();
            let (code, text) = dav
                .lock()
                .unwrap()
                .answer(req.method().as_str(), req.url(), &body);
            let etag = tiny_http::Header::from_bytes("ETag", "\"1\"").unwrap();
            let _ = req.respond(
                tiny_http::Response::from_string(text)
                    .with_status_code(code)
                    .with_header(etag),
            );
        }
    });
    format!("http://127.0.0.1:{port}/dav/")
}
