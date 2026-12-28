//! Subscribed calendars: fetching a calendar feed (.ics) and reading it.

use crate::model::{geo_number, parse_geo, parse_geo_uri, same_geo, Place};
use crate::strings::{tr, trf};
use chrono::{
    DateTime, Datelike, Duration, Local, NaiveDate, NaiveDateTime, TimeZone, Utc, Weekday,
};
use std::collections::HashSet;

/// One event read from a feed, already in this computer's local time.
#[derive(Clone, Debug, PartialEq)]
pub struct FeedEvent {
    pub title: String,
    pub start: NaiveDateTime,
    pub end: NaiveDateTime,
    pub all_day: bool,
    pub notes: String,
    pub place: Option<Place>,
    /// the event's UID; never empty
    pub uid: String,
    /// names one occurrence of a repeating event: its original start, in
    /// UTC when the feed gives a zone
    pub recurrence_id: Option<String>,
    /// address and version on a server; None for a plain feed
    pub href: Option<String>,
    pub etag: Option<String>,
    /// the reminders set on it, in minutes before its start
    pub alarms: Vec<i64>,
}

pub struct Feed {
    pub name: Option<String>,
    pub events: Vec<FeedEvent>,
}

/// How far repeating events are written out.
pub const PAST_DAYS: i64 = 60;
pub const AHEAD_DAYS: i64 = 400;

/// The range a pull actually reads. Anything outside it was not fetched, so
/// a refresh must not treat it as deleted.
pub fn sync_window(now: NaiveDateTime) -> (NaiveDateTime, NaiveDateTime) {
    (
        now - Duration::days(PAST_DAYS),
        now + Duration::days(AHEAD_DAYS),
    )
}

/// Turns what the person pasted into an address that can be fetched.
/// `webcal://` links are https links under another name.
pub fn normalize_url(input: &str) -> Result<String, String> {
    let u = input.trim();
    if u.is_empty() {
        return Err(tr("Paste the calendar’s link first").into());
    }
    let u = if let Some(rest) = u.strip_prefix("webcal://") {
        format!("https://{rest}")
    } else if let Some(rest) = u.strip_prefix("webcals://") {
        format!("https://{rest}")
    } else if u.starts_with("https://") || u.starts_with("http://") {
        u.to_string()
    } else if u.contains("://") {
        return Err(tr("This kind of link is not supported; use an https or webcal link").into());
    } else {
        format!("https://{u}")
    };
    Ok(u)
}

/// True for a Proton Calendar "share with anyone" link.
pub fn is_proton(url: &str) -> bool {
    let host = url
        .split("://")
        .nth(1)
        .unwrap_or("")
        .split('/')
        .next()
        .unwrap_or("")
        .to_lowercase();
    host == "calendar.proton.me"
        || host.ends_with(".proton.me")
        || host == "calendar.protonmail.com"
}

/// A name to show before the feed has told us its own.
pub fn default_name(url: &str) -> String {
    if is_proton(url) {
        return "Proton Calendar".into();
    }
    url.split("://")
        .nth(1)
        .unwrap_or(url)
        .split('/')
        .next()
        .unwrap_or("Calendar")
        .to_string()
}

/// Downloads a feed and reads it. Runs on a background thread.
pub fn fetch(url: &str, now: NaiveDateTime) -> Result<Feed, String> {
    let mut resp = ureq::get(url)
        .config()
        .timeout_global(Some(std::time::Duration::from_secs(25)))
        .build()
        .header("User-Agent", "katlendar")
        .header("Accept", "text/calendar, text/plain, */*")
        .call()
        .map_err(|e| match e {
            ureq::Error::StatusCode(401 | 403) => {
                tr("The link was refused. Check that sharing is still on and the whole link was pasted.").to_string()
            }
            ureq::Error::StatusCode(404) => tr("Nothing was found at this link.").to_string(),
            ureq::Error::StatusCode(code) => trf("The server answered with error {}.", &[&code]),
            other => trf("Could not reach the server ({}).", &[&other]),
        })?;
    let text = resp
        .body_mut()
        .with_config()
        .limit(20 * 1024 * 1024)
        .read_to_string()
        .map_err(|_| tr("The answer could not be read.").to_string())?;
    parse(&text, now)
}

#[derive(Default, Clone)]
struct Raw {
    uid: String,
    summary: String,
    description: String,
    location: String,
    geo: Geo,
    start: Option<(When, bool)>,
    end: Option<(When, bool)>,
    duration: Option<Duration>,
    rrule: Option<String>,
    exdates: Vec<When>,
    recurrence_id: Option<When>,
    cancelled: bool,
    alarms: Vec<Trigger>,
}

/// The spot on a map an event gives, from the lines that can hold it.
#[derive(Default, Clone)]
struct Geo {
    /// GEO:lat;lon, the standard one
    geo: Option<(f64, f64)>,
    /// X-APPLE-STRUCTURED-LOCATION, a geo: link, as Apple writes it
    apple: Option<(f64, f64)>,
    /// COORDINATES, a geo: link, from a newer draft
    coordinates: Option<(f64, f64)>,
}

impl Geo {
    /// Reads one line; false when it holds no spot.
    fn read(&mut self, key: &str, value: &str) -> bool {
        match key {
            "GEO" => self.geo = self.geo.or(parse_geo(value)),
            "X-APPLE-STRUCTURED-LOCATION" => self.apple = self.apple.or(parse_geo_uri(value)),
            "COORDINATES" => self.coordinates = self.coordinates.or(parse_geo_uri(value)),
            _ => return false,
        }
        true
    }
    fn get(&self) -> Option<(f64, f64)> {
        self.geo.or(self.apple).or(self.coordinates)
    }
}

/// A moment as written in the feed: wall time plus the zone it is in.
#[derive(Clone, Debug)]
struct When {
    wall: NaiveDateTime,
    zone: Zone,
}

#[derive(Clone, Debug)]
enum Zone {
    Utc,
    Named(chrono_tz::Tz),
    Floating,
}

impl When {
    /// The same moment on this computer's clock.
    fn local(&self) -> NaiveDateTime {
        self.at(self.wall)
    }
    /// The moment as text that does not depend on this computer's zone.
    fn key(&self, all_day: bool) -> String {
        if all_day {
            return self.wall.format("%Y%m%d").to_string();
        }
        match &self.zone {
            Zone::Utc => self.wall.format("%Y%m%dT%H%M%SZ").to_string(),
            Zone::Named(tz) => match tz.from_local_datetime(&self.wall).earliest() {
                Some(t) => t.with_timezone(&Utc).format("%Y%m%dT%H%M%SZ").to_string(),
                None => self.wall.format("%Y%m%dT%H%M%S").to_string(),
            },
            Zone::Floating => self.wall.format("%Y%m%dT%H%M%S").to_string(),
        }
    }
    /// A wall time in this value's zone, shown on this computer's clock.
    fn at(&self, wall: NaiveDateTime) -> NaiveDateTime {
        match &self.zone {
            Zone::Utc => Utc
                .from_utc_datetime(&wall)
                .with_timezone(&Local)
                .naive_local(),
            Zone::Named(tz) => match tz.from_local_datetime(&wall).earliest() {
                Some(t) => t.with_timezone(&Local).naive_local(),
                // a time skipped by the clocks going forward
                None => tz
                    .from_utc_datetime(&wall)
                    .with_timezone(&Local)
                    .naive_local(),
            },
            Zone::Floating => wall,
        }
    }
}

fn unescape(v: &str) -> String {
    let mut out = String::new();
    let mut it = v.chars();
    while let Some(c) = it.next() {
        if c == '\\' {
            match it.next() {
                Some('n') | Some('N') => out.push('\n'),
                Some(o) => out.push(o),
                None => {}
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Splits "NAME;PARAM=x:value" into name, parameters and value.
fn split_line(line: &str) -> Option<(String, Vec<(String, String)>, &str)> {
    // the first colon outside quotes ends the name part
    let mut in_q = false;
    let mut cut = None;
    for (i, c) in line.char_indices() {
        match c {
            '"' => in_q = !in_q,
            ':' if !in_q => {
                cut = Some(i);
                break;
            }
            _ => {}
        }
    }
    let cut = cut?;
    let (head, value) = (&line[..cut], &line[cut + 1..]);
    let mut parts = head.split(';');
    let name = parts.next()?.to_uppercase();
    let params = parts
        .filter_map(|p| p.split_once('='))
        .map(|(k, v)| (k.to_uppercase(), v.trim_matches('"').to_string()))
        .collect();
    Some((name, params, value))
}

/// Reads a date or date-time value. Returns the moment and whether it is a whole day.
fn parse_when(value: &str, params: &[(String, String)]) -> Option<(When, bool)> {
    let v = value.trim();
    if v.len() == 8 && !v.contains('T') {
        let d = NaiveDate::parse_from_str(v, "%Y%m%d").ok()?;
        return Some((
            When {
                wall: d.and_hms_opt(0, 0, 0)?,
                zone: Zone::Floating,
            },
            true,
        ));
    }
    let (body, utc) = match v.strip_suffix('Z') {
        Some(b) => (b, true),
        None => (v, false),
    };
    let wall = NaiveDateTime::parse_from_str(body, "%Y%m%dT%H%M%S")
        .or_else(|_| NaiveDateTime::parse_from_str(body, "%Y%m%dT%H%M"))
        .ok()?;
    let zone = if utc {
        Zone::Utc
    } else {
        match params.iter().find(|(k, _)| k == "TZID") {
            Some((_, id)) => crate::tz::resolve(id)
                .map(Zone::Named)
                .unwrap_or(Zone::Floating),
            None => Zone::Floating,
        }
    };
    Some((When { wall, zone }, false))
}

/// "P1DT2H30M", "PT45M", "P1W".
fn parse_duration(v: &str) -> Option<Duration> {
    let v = v.trim();
    let (neg, v) = match v.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, v.strip_prefix('+').unwrap_or(v)),
    };
    let v = v.strip_prefix('P')?;
    let (mut total, mut num, mut time) = (Duration::zero(), String::new(), false);
    for c in v.chars() {
        match c {
            'T' => time = true,
            '0'..='9' => num.push(c),
            _ => {
                let n: i64 = num.parse().ok()?;
                num.clear();
                total += match (c, time) {
                    ('W', _) => Duration::weeks(n),
                    ('D', _) => Duration::days(n),
                    ('H', true) => Duration::hours(n),
                    ('M', true) => Duration::minutes(n),
                    ('S', true) => Duration::seconds(n),
                    _ => return None,
                };
            }
        }
    }
    Some(if neg { -total } else { total })
}

/// When a reminder in an event comes: a `TRIGGER` of a `VALARM`.
#[derive(Clone)]
enum Trigger {
    /// this long after the start, or before it when negative
    Start(Duration),
    /// the same from the end
    End(Duration),
    At(When),
}

/// A `VALARM` while it is read.
#[derive(Default)]
struct Alarm {
    action: String,
    trigger: Option<Trigger>,
}

impl Alarm {
    fn read(&mut self, key: &str, params: &[(String, String)], value: &str) {
        let param = |name: &str, is: &str| {
            params
                .iter()
                .any(|(k, v)| k == name && v.eq_ignore_ascii_case(is))
        };
        match key {
            "ACTION" => self.action = value.trim().to_uppercase(),
            "TRIGGER" if param("VALUE", "DATE-TIME") => {
                self.trigger = parse_when(value, params).map(|w| Trigger::At(w.0));
            }
            "TRIGGER" => {
                self.trigger = parse_duration(value).map(if param("RELATED", "END") {
                    Trigger::End
                } else {
                    Trigger::Start
                });
            }
            _ => {}
        }
    }
    /// What it says, when it is one to show here: not an e-mail the service
    /// sends itself, nor Google's `NONE`, which stands for no reminder.
    fn shown(self) -> Option<Trigger> {
        matches!(self.action.as_str(), "" | "DISPLAY" | "AUDIO")
            .then_some(self.trigger)
            .flatten()
    }
}

/// Reminders further from the start than this are not kept.
const ALARM_MAX_MIN: i64 = 60 * 24 * 28;

/// Reminders in minutes before the start, the earliest first, once each.
pub fn tidy_alarms(mut min: Vec<i64>) -> Vec<i64> {
    min.retain(|m| m.abs() <= ALARM_MAX_MIN);
    min.sort_unstable_by(|a, b| b.cmp(a));
    min.dedup();
    min
}

fn weekday(code: &str) -> Option<Weekday> {
    Some(match code {
        "MO" => Weekday::Mon,
        "TU" => Weekday::Tue,
        "WE" => Weekday::Wed,
        "TH" => Weekday::Thu,
        "FR" => Weekday::Fri,
        "SA" => Weekday::Sat,
        "SU" => Weekday::Sun,
        _ => return None,
    })
}

/// The n-th (or, for negative n, n-th from the end) given weekday of a month.
fn nth_weekday(year: i32, month: u32, wd: Weekday, n: i32) -> Option<NaiveDate> {
    let first = NaiveDate::from_ymd_opt(year, month, 1)?;
    let next = if month == 12 {
        NaiveDate::from_ymd_opt(year + 1, 1, 1)?
    } else {
        NaiveDate::from_ymd_opt(year, month + 1, 1)?
    };
    let days: Vec<NaiveDate> = first
        .iter_days()
        .take_while(|d| *d < next)
        .filter(|d| d.weekday() == wd)
        .collect();
    if n > 0 {
        days.get(n as usize - 1).copied()
    } else {
        days.len()
            .checked_sub((-n) as usize)
            .and_then(|i| days.get(i).copied())
    }
}

/// Writes out the start times (as written in the feed's own zone) of a
/// repeating event, up to `until_wall`.
fn expand(
    start: NaiveDateTime,
    rule: &str,
    until_wall: NaiveDateTime,
    until_is_utc_hint: impl Fn(NaiveDateTime) -> NaiveDateTime,
) -> Vec<NaiveDateTime> {
    let mut freq = "";
    let mut interval = 1i64;
    let mut count: Option<usize> = None;
    let mut until: Option<NaiveDateTime> = None;
    let mut byday: Vec<(i32, Weekday)> = vec![];
    let mut bymonthday: Vec<i32> = vec![];
    let mut bymonth: Vec<u32> = vec![];
    let mut bysetpos: Vec<i32> = vec![];
    let mut wkst = Weekday::Mon;
    for part in rule.split(';') {
        let Some((k, v)) = part.split_once('=') else {
            continue;
        };
        match k.to_uppercase().as_str() {
            "FREQ" => freq = v,
            "INTERVAL" => interval = v.parse().unwrap_or(1).max(1),
            "COUNT" => count = v.parse().ok(),
            "UNTIL" => {
                until = parse_when(v, &[]).map(|(w, all_day)| {
                    if all_day {
                        w.wall + Duration::days(1) - Duration::seconds(1)
                    } else if matches!(w.zone, Zone::Utc) {
                        until_is_utc_hint(w.wall)
                    } else {
                        w.wall
                    }
                })
            }
            "BYDAY" => {
                byday = v
                    .split(',')
                    .filter_map(|d| {
                        let d = d.trim();
                        let split = d.len().checked_sub(2)?;
                        let wd = weekday(&d[split..].to_uppercase())?;
                        Some((d[..split].parse().unwrap_or(0), wd))
                    })
                    .collect()
            }
            "BYMONTHDAY" => {
                bymonthday = v.split(',').filter_map(|d| d.trim().parse().ok()).collect()
            }
            "BYMONTH" => {
                bymonth = v
                    .split(',')
                    .filter_map(|d| d.trim().parse().ok())
                    .filter(|m| (1..=12).contains(m))
                    .collect()
            }
            "BYSETPOS" => bysetpos = v.split(',').filter_map(|d| d.trim().parse().ok()).collect(),
            "WKST" => wkst = weekday(&v.trim().to_uppercase()).unwrap_or(Weekday::Mon),
            _ => {}
        }
    }
    let limit = until.map(|u| u.min(until_wall)).unwrap_or(until_wall);
    let time = start.time();
    let mut out: Vec<NaiveDateTime> = vec![];
    let push = |d: NaiveDate, out: &mut Vec<NaiveDateTime>| -> bool {
        let t = d.and_time(time);
        if t < start {
            return true;
        }
        if t > limit || count.map(|c| out.len() >= c).unwrap_or(false) {
            return false;
        }
        out.push(t);
        true
    };
    let d0 = start.date();
    let in_months = |d: NaiveDate| bymonth.is_empty() || bymonth.contains(&d.month());
    match freq.to_uppercase().as_str() {
        "DAILY" => {
            let mut d = d0;
            for _ in 0..5000 {
                let ok = (byday.is_empty() || byday.iter().any(|(_, w)| *w == d.weekday()))
                    && in_months(d);
                if ok && !push(d, &mut out) {
                    break;
                }
                d += Duration::days(interval);
                if d.and_time(time) > limit {
                    break;
                }
            }
        }
        "WEEKLY" => {
            let days: Vec<Weekday> = if byday.is_empty() {
                vec![d0.weekday()]
            } else {
                byday.iter().map(|x| x.1).collect()
            };
            // weeks are counted from the day the rule names as their first
            let into_week =
                (d0.weekday().num_days_from_monday() + 7 - wkst.num_days_from_monday()) % 7;
            let mut week = d0 - Duration::days(into_week as i64);
            'w: for _ in 0..3000 {
                for i in 0..7 {
                    let d = week + Duration::days(i);
                    if days.contains(&d.weekday()) && in_months(d) && !push(d, &mut out) {
                        break 'w;
                    }
                }
                week += Duration::weeks(interval);
                if week.and_time(time) > limit {
                    break;
                }
            }
        }
        "MONTHLY" | "YEARLY" => {
            let yearly = freq.eq_ignore_ascii_case("YEARLY");
            // the days of one month the rule picks
            let in_month = |y: i32, m: u32| -> Vec<NaiveDate> {
                let Some(first) = NaiveDate::from_ymd_opt(y, m, 1) else {
                    return vec![];
                };
                let next = if m == 12 {
                    NaiveDate::from_ymd_opt(y + 1, 1, 1)
                } else {
                    NaiveDate::from_ymd_opt(y, m + 1, 1)
                };
                let len = next.map(|n| (n - first).num_days()).unwrap_or(31) as i32;
                // a negative day counts from the end of the month
                let by_md = |d: &NaiveDate| {
                    bymonthday.is_empty()
                        || bymonthday
                            .iter()
                            .any(|md| d.day() as i32 == if *md > 0 { *md } else { len + 1 + *md })
                };
                let days = || first.iter_days().take(len as usize);
                let mut c: Vec<NaiveDate> = vec![];
                if !byday.is_empty() {
                    for (n, w) in &byday {
                        if *n != 0 {
                            c.extend(nth_weekday(y, m, *w, *n));
                        } else {
                            c.extend(days().filter(|d| d.weekday() == *w));
                        }
                    }
                    c.retain(by_md);
                } else if !bymonthday.is_empty() {
                    c.extend(days().filter(by_md));
                } else {
                    c.extend(NaiveDate::from_ymd_opt(y, m, d0.day()));
                }
                c
            };
            'm: for k in 0..2000i64 {
                // one round is a month, or the chosen months of a year
                let (y, months, first_m) = if yearly {
                    let y = d0.year() + (k * interval) as i32;
                    (
                        y,
                        if bymonth.is_empty() {
                            vec![d0.month()]
                        } else {
                            bymonth.clone()
                        },
                        1,
                    )
                } else {
                    let m0 = d0.year() as i64 * 12 + d0.month0() as i64 + k * interval;
                    let (y, m) = (m0.div_euclid(12) as i32, m0.rem_euclid(12) as u32 + 1);
                    (
                        y,
                        if bymonth.is_empty() || bymonth.contains(&m) {
                            vec![m]
                        } else {
                            vec![]
                        },
                        m,
                    )
                };
                let mut cands: Vec<NaiveDate> =
                    months.iter().flat_map(|m| in_month(y, *m)).collect();
                cands.sort();
                cands.dedup();
                if !bysetpos.is_empty() {
                    // "the n-th of those", counted from the end when negative
                    let n = cands.len() as i32;
                    let mut picked: Vec<NaiveDate> = bysetpos
                        .iter()
                        .filter_map(|p| if *p > 0 { Some(*p - 1) } else { Some(n + *p) })
                        .filter(|i| (0..n).contains(i))
                        .map(|i| cands[i as usize])
                        .collect();
                    picked.sort();
                    picked.dedup();
                    cands = picked;
                }
                for d in cands {
                    if !push(d, &mut out) {
                        break 'm;
                    }
                }
                if NaiveDate::from_ymd_opt(y, first_m, 1)
                    .map(|d| d.and_time(time) > limit)
                    .unwrap_or(true)
                {
                    break;
                }
            }
        }
        _ => {
            push(d0, &mut out);
        }
    }
    out
}

/// Reads the text of a calendar feed. Occurrences outside [`sync_window`]
/// are left out: a full pull never asked for them.
pub fn parse(text: &str, now: NaiveDateTime) -> Result<Feed, String> {
    parse_in(text, now, false)
}

/// Like [`parse`], and also keeps a single event or a moved occurrence
/// that sits outside the window. A repeating rule still expands only
/// inside the window. A changed object is fetched whole, so dropping
/// those would look like a deletion.
pub fn parse_keeping_outliers(text: &str, now: NaiveDateTime) -> Result<Feed, String> {
    parse_in(text, now, true)
}

fn parse_in(text: &str, now: NaiveDateTime, keep_outliers: bool) -> Result<Feed, String> {
    if !text.to_uppercase().contains("BEGIN:VCALENDAR") {
        let hint = if text.trim_start().starts_with('<') || text.trim_start().starts_with('{') {
            " It looks like a web page: use the calendar’s sharing link (it usually ends in .ics)."
        } else {
            ""
        };
        return Err(trf("This link does not lead to a calendar.{}", &[&hint]));
    }
    // long lines are folded; a line starting with a space continues the last
    let mut lines: Vec<String> = vec![];
    for l in text.split('\n') {
        let l = l.strip_suffix('\r').unwrap_or(l);
        if (l.starts_with(' ') || l.starts_with('\t')) && !lines.is_empty() {
            lines.last_mut().unwrap().push_str(&l[1..]);
        } else {
            lines.push(l.to_string());
        }
    }
    let mut name = None;
    let mut raws: Vec<Raw> = vec![];
    let mut cur: Option<Raw> = None;
    let mut depth_other = 0; // inside VALARM and the like
    let mut alarm: Option<Alarm> = None;
    for line in &lines {
        let Some((key, params, value)) = split_line(line) else {
            continue;
        };
        match (key.as_str(), value.trim().to_uppercase().as_str()) {
            ("BEGIN", "VEVENT") => cur = Some(Raw::default()),
            ("END", "VEVENT") => {
                if let Some(r) = cur.take() {
                    raws.push(r);
                }
                depth_other = 0;
                alarm = None;
            }
            ("BEGIN", what) if cur.is_some() => {
                if what == "VALARM" && depth_other == 0 {
                    alarm = Some(Alarm::default());
                }
                depth_other += 1;
            }
            ("END", _) if cur.is_some() => {
                depth_other = (depth_other - 1).max(0);
                if depth_other == 0 {
                    let set = alarm.take().and_then(Alarm::shown);
                    if let Some(r) = cur.as_mut() {
                        r.alarms.extend(set);
                    }
                }
            }
            _ => {}
        }
        if key == "X-WR-CALNAME" && cur.is_none() {
            name = Some(unescape(value).trim().to_string()).filter(|n| !n.is_empty());
        }
        let Some(r) = cur.as_mut() else { continue };
        if depth_other > 0 {
            if let Some(a) = alarm.as_mut().filter(|_| depth_other == 1) {
                a.read(&key, &params, value);
            }
            continue;
        }
        match key.as_str() {
            "UID" => r.uid = value.trim().to_string(),
            "SUMMARY" => r.summary = unescape(value),
            "DESCRIPTION" => r.description = unescape(value),
            "LOCATION" => r.location = unescape(value),
            k if r.geo.read(k, value) => {}
            "DTSTART" => r.start = parse_when(value, &params),
            "DTEND" => r.end = parse_when(value, &params),
            "DURATION" => r.duration = parse_duration(value),
            "RRULE" => r.rrule = Some(value.trim().to_string()),
            "EXDATE" => r.exdates.extend(
                value
                    .split(',')
                    .filter_map(|v| parse_when(v, &params))
                    .map(|x| x.0),
            ),
            "RECURRENCE-ID" => r.recurrence_id = parse_when(value, &params).map(|x| x.0),
            "STATUS" => r.cancelled = value.trim().eq_ignore_ascii_case("CANCELLED"),
            _ => {}
        }
    }
    // occurrences that were moved or changed replace the repeating one
    let overridden: HashSet<(String, NaiveDateTime)> = raws
        .iter()
        .filter_map(|r| r.recurrence_id.as_ref().map(|w| (r.uid.clone(), w.local())))
        .collect();
    let (from, to) = sync_window(now);
    let mut events = vec![];
    for r in &raws {
        let Some((start, all_day)) = r.start.clone() else {
            continue;
        };
        if r.cancelled {
            continue;
        }
        let len = match (&r.end, r.duration) {
            (Some((e, _)), _) => e.local() - start.local(),
            (None, Some(d)) => d,
            (None, None) if all_day => Duration::days(1),
            (None, None) => Duration::zero(),
        };
        let len = if all_day {
            len.max(Duration::days(1))
        } else {
            len.max(Duration::minutes(15))
        };
        let notes = r.description.trim().to_string();
        let place = Place::of(&r.location, r.geo.get());
        let title = if r.summary.trim().is_empty() {
            "Busy".to_string()
        } else {
            r.summary.trim().to_string()
        };
        // a feed that leaves the UID out still needs a steady name
        let uid = if r.uid.is_empty() {
            format!("no-uid:{}:{}", start.key(all_day), title)
        } else {
            r.uid.clone()
        };
        // a reminder at a fixed time belongs to one event, not to a repeat
        let alarms = tidy_alarms(
            r.alarms
                .iter()
                .filter_map(|t| match t {
                    Trigger::Start(d) => Some(-d.num_minutes()),
                    Trigger::End(d) => Some(-(len + *d).num_minutes()),
                    Trigger::At(w) => r
                        .rrule
                        .is_none()
                        .then(|| (start.local() - w.local()).num_minutes()),
                })
                .collect(),
        );
        // each start with the name of its occurrence
        let starts: Vec<(NaiveDateTime, Option<String>)> = match (&r.rrule, &r.recurrence_id) {
            (Some(rule), None) => {
                let excluded: HashSet<NaiveDateTime> =
                    r.exdates.iter().map(|w| w.local()).collect();
                let s = start.clone();
                expand(start.wall, rule, to + Duration::days(2), |utc_wall| {
                    // an UNTIL given in UTC, compared in the event's own zone
                    match &s.zone {
                        Zone::Named(tz) => Utc
                            .from_utc_datetime(&utc_wall)
                            .with_timezone(tz)
                            .naive_local(),
                        Zone::Utc => utc_wall,
                        Zone::Floating => DateTime::<Utc>::from_naive_utc_and_offset(utc_wall, Utc)
                            .with_timezone(&Local)
                            .naive_local(),
                    }
                })
                .into_iter()
                .map(|w| {
                    (
                        start.at(w),
                        Some(
                            When {
                                wall: w,
                                zone: start.zone.clone(),
                            }
                            .key(all_day),
                        ),
                    )
                })
                .filter(|(l, _)| {
                    !excluded.contains(l) && !overridden.contains(&(r.uid.clone(), *l))
                })
                .collect()
            }
            (_, rid) => vec![(start.local(), rid.as_ref().map(|w| w.key(all_day)))],
        };
        for (s, recurrence_id) in starts {
            let e = s + len;
            // a repeating rule is expanded only inside the window; one
            // event, or one moved occurrence, is kept wherever it sits
            if e < from || s > to {
                if !(keep_outliers && r.rrule.is_none()) {
                    continue;
                }
            }
            events.push(FeedEvent {
                title: title.clone(),
                start: s,
                end: e,
                all_day,
                notes: notes.clone(),
                place: place.clone(),
                uid: uid.clone(),
                recurrence_id,
                href: None,
                etag: None,
                alarms: alarms.clone(),
            });
        }
    }
    events.sort_by(|a, b| a.start.cmp(&b.start).then(a.title.cmp(&b.title)));
    Ok(Feed { name, events })
}

/// The parts of an event that can be changed here.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct EventFields {
    pub summary: String,
    /// on this computer's clock
    pub start: NaiveDateTime,
    pub end: NaiveDateTime,
    pub all_day: bool,
    pub description: String,
    pub location: String,
    /// latitude and longitude of the location, when known
    pub geo: Option<(f64, f64)>,
    pub rrule: Option<String>,
}

fn unfold(text: &str) -> Vec<String> {
    let mut lines: Vec<String> = vec![];
    for l in text.split('\n') {
        let l = l.strip_suffix('\r').unwrap_or(l);
        if (l.starts_with(' ') || l.starts_with('\t')) && !lines.is_empty() {
            lines.last_mut().unwrap().push_str(&l[1..]);
        } else if !l.is_empty() {
            lines.push(l.to_string());
        }
    }
    lines
}

/// Lines longer than 75 bytes go on with a space on the next line.
fn fold(lines: &[String]) -> String {
    let mut out = String::new();
    for l in lines {
        let mut used = 0;
        for c in l.chars() {
            if used + c.len_utf8() > 75 {
                out.push_str("\r\n ");
                used = 1;
            }
            out.push(c);
            used += c.len_utf8();
        }
        out.push_str("\r\n");
    }
    out
}

fn escape(v: &str) -> String {
    let mut out = String::new();
    for c in v.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            ';' => out.push_str(r"\;"),
            ',' => out.push_str("\\,"),
            '\n' => out.push_str("\\n"),
            '\r' => {}
            c => out.push(c),
        }
    }
    out
}

/// Where the event to read or change sits among the lines: the main one
/// of a repeating event rather than a changed occurrence.
fn main_event(lines: &[String]) -> Option<(usize, usize)> {
    main_part(lines, "VEVENT")
}

/// The same for any kind of component: "VEVENT" or "VTODO".
fn main_part(lines: &[String], kind: &str) -> Option<(usize, usize)> {
    let (begin_line, end_line) = (format!("BEGIN:{kind}"), format!("END:{kind}"));
    let is = |l: &String, what: &str| l.trim().eq_ignore_ascii_case(what);
    let mut found: Option<(usize, usize)> = None;
    let mut begin = None;
    for (i, l) in lines.iter().enumerate() {
        if is(l, &begin_line) {
            begin = Some(i);
        } else if is(l, &end_line) {
            let Some(b) = begin.take() else { continue };
            let occurrence = lines[b..i]
                .iter()
                .any(|l| l.to_uppercase().starts_with("RECURRENCE-ID"));
            if !occurrence {
                return Some((b, i));
            }
            found = found.or(Some((b, i)));
        }
    }
    found
}

/// The event's own lines with how deep each sits: 0 for the event's own
/// properties, more inside an alarm.
fn own_lines(lines: &[String]) -> Vec<(usize, &String)> {
    let mut depth = 0usize;
    lines
        .iter()
        .map(|l| {
            let up = l.to_uppercase();
            if up.starts_with("END:") {
                depth = depth.saturating_sub(1);
                (depth, l)
            } else if up.starts_with("BEGIN:") {
                depth += 1;
                (depth - 1, l)
            } else {
                (depth, l)
            }
        })
        .collect()
}

/// Text fit for a quoted parameter value, which can hold no quotes and
/// no line breaks.
fn param_text(v: &str) -> String {
    v.trim().replace('"', "'").replace(['\r', '\n'], " ")
}

/// The name in Apple's line: the first line of the location, as Apple
/// puts the address on the lines after it.
fn apple_title(location: &str) -> String {
    param_text(location.trim().lines().next().unwrap_or(""))
}

/// Apple's line for a place on the map, which Apple Calendar and iOS
/// read to show it.
fn apple_location(text: &str, (lat, lon): (f64, f64)) -> String {
    format!(
        "X-APPLE-STRUCTURED-LOCATION;VALUE=URI;X-TITLE=\"{}\":geo:{},{}",
        apple_title(text),
        geo_number(lat),
        geo_number(lon)
    )
}

/// The lines that hold a place, each with its new line; None leaves it
/// out. Without a spot on the map, the spot lines a server had go: they
/// belonged to the place before.
fn place_lines(location: &str, geo: Option<(f64, f64)>) -> Vec<(&'static str, Option<String>)> {
    vec![
        (
            "LOCATION",
            (!location.trim().is_empty()).then(|| format!("LOCATION:{}", escape(location))),
        ),
        (
            "GEO",
            geo.map(|(lat, lon)| format!("GEO:{};{}", geo_number(lat), geo_number(lon))),
        ),
        (
            "X-APPLE-STRUCTURED-LOCATION",
            geo.map(|g| apple_location(location, g)),
        ),
        // read, never written: kept only while it still says the same
        ("COORDINATES", None),
    ]
}

/// A place line of [`place_lines`] already says what it should.
fn same_place_line(
    key: &str,
    params: &[(String, String)],
    value: &str,
    location: &str,
    geo: Option<(f64, f64)>,
) -> bool {
    match key {
        "LOCATION" => unescape(value) == location,
        "GEO" => same_geo(parse_geo(value), geo),
        "COORDINATES" => same_geo(parse_geo_uri(value), geo),
        // Apple's line also names the place
        _ => {
            let title = params
                .iter()
                .find(|(k, _)| k == "X-TITLE")
                .map(|(_, v)| v.as_str())
                .unwrap_or("");
            // the name alone, as Apple writes it, or the whole location
            same_geo(parse_geo_uri(value), geo)
                && (title.trim() == apple_title(location) || title.trim() == param_text(location))
        }
    }
}

/// Reads the changeable parts and the UID of an event as a server sent it.
pub fn read_event(raw: &str) -> Option<(String, EventFields)> {
    let lines = unfold(raw);
    let (b, e) = main_event(&lines)?;
    let mut f = EventFields::default();
    let (mut uid, mut start, mut end, mut dur) = (String::new(), None, None, None);
    let mut geo = Geo::default();
    for (depth, line) in own_lines(&lines[b + 1..e]) {
        let Some((key, params, value)) = split_line(line) else {
            continue;
        };
        if depth > 0 {
            continue;
        }
        match key.as_str() {
            "UID" => uid = value.trim().to_string(),
            "SUMMARY" => f.summary = unescape(value),
            "DESCRIPTION" => f.description = unescape(value),
            "LOCATION" => f.location = unescape(value),
            k if geo.read(k, value) => {}
            "RRULE" => f.rrule = Some(value.trim().to_string()),
            "DTSTART" => start = parse_when(value, &params),
            "DTEND" => end = parse_when(value, &params),
            "DURATION" => dur = parse_duration(value),
            _ => {}
        }
    }
    let (start, all_day) = start?;
    f.geo = geo.get();
    f.all_day = all_day;
    f.start = start.local();
    f.end = match (end, dur) {
        (Some((e, _)), _) => e.local(),
        (None, Some(d)) => f.start + d,
        (None, None) if all_day => f.start + Duration::days(1),
        (None, None) => f.start,
    };
    Some((uid, f))
}

/// Writes an event for a server. With `raw`, the event as the server sent
/// it, only the title, times, notes, place and repeat rule are changed,
/// and only where they differ: alarms, guests and everything this program
/// does not know stay as they were. A place with no spot on the map drops
/// the spot the server had, which belonged to the place before.
/// `stamp` is the time now, in UTC.
pub fn write_event(raw: Option<&str>, uid: &str, f: &EventFields, stamp: NaiveDateTime) -> String {
    let fresh = || -> Vec<String> {
        [
            "BEGIN:VCALENDAR",
            "VERSION:2.0",
            "PRODID:-//katlendar//EN",
            "BEGIN:VEVENT",
            &format!("UID:{uid}"),
            "END:VEVENT",
            "END:VCALENDAR",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect()
    };
    let mut lines = raw.map(unfold).unwrap_or_else(fresh);
    let mut is_new = raw.is_none();
    let (b, e) = match main_event(&lines) {
        Some(x) => x,
        None => {
            // nothing usable was kept: start over
            lines = fresh();
            is_new = true;
            (3, 5)
        }
    };

    // what the event holds now
    let (mut old_start, mut old_end, mut old_dur) = (None, None, None);
    for (depth, line) in own_lines(&lines[b + 1..e]) {
        let Some((key, params, value)) = split_line(line) else {
            continue;
        };
        if depth > 0 {
            continue;
        }
        match key.as_str() {
            "DTSTART" => old_start = parse_when(value, &params).map(|w| (w, params.clone())),
            "DTEND" => old_end = parse_when(value, &params),
            "DURATION" => old_dur = parse_duration(value),
            _ => {}
        }
    }
    // times are written in the zone the event already uses, else in UTC
    let zone: Option<(String, chrono_tz::Tz)> =
        old_start
            .as_ref()
            .and_then(|((w, _), params)| match &w.zone {
                Zone::Named(tz) => params
                    .iter()
                    .find(|(k, _)| k == "TZID")
                    .map(|(_, id)| (id.clone(), *tz)),
                _ => None,
            });
    let when = |name: &str, t: NaiveDateTime| -> String {
        if f.all_day {
            return format!("{name};VALUE=DATE:{}", t.format("%Y%m%d"));
        }
        let here = Local.from_local_datetime(&t).earliest();
        match (&zone, here) {
            (Some((id, tz)), Some(h)) => format!(
                "{name};TZID={id}:{}",
                h.with_timezone(tz).naive_local().format("%Y%m%dT%H%M%S")
            ),
            (_, Some(h)) => format!("{name}:{}Z", h.naive_utc().format("%Y%m%dT%H%M%S")),
            (_, None) => format!("{name}:{}", t.format("%Y%m%dT%H%M%S")),
        }
    };
    let same_when = |old: &Option<(When, bool)>, t: NaiveDateTime| {
        old.as_ref()
            .is_some_and(|(w, all_day)| *all_day == f.all_day && w.local() == t)
    };
    let start_same = same_when(&old_start.as_ref().map(|(w, _)| w.clone()), f.start);
    // an event given as start and length keeps that form while both hold
    let keep_duration = old_end.is_none()
        && start_same
        && old_dur
            .is_some_and(|d| old_start.as_ref().map(|((w, _), _)| w.local() + d) == Some(f.end));
    let text =
        |name: &str, v: &str| (!v.trim().is_empty()).then(|| format!("{name}:{}", escape(v)));
    // the new line of each changeable property; None leaves it out
    let wanted: Vec<(&str, Option<String>)> = vec![
        ("DTSTART", Some(when("DTSTART", f.start))),
        ("DTEND", (!keep_duration).then(|| when("DTEND", f.end))),
        ("SUMMARY", text("SUMMARY", &f.summary)),
        ("DESCRIPTION", text("DESCRIPTION", &f.description)),
        (
            "RRULE",
            f.rrule
                .as_ref()
                .filter(|r| !r.trim().is_empty())
                .map(|r| format!("RRULE:{}", r.trim())),
        ),
    ]
    .into_iter()
    .chain(place_lines(&f.location, f.geo))
    .collect();
    let stamp_text = stamp.format("%Y%m%dT%H%M%SZ").to_string();

    let mut out: Vec<String> = lines[..=b].to_vec();
    let mut seen: HashSet<String> = HashSet::new();
    for (depth, line) in own_lines(&lines[b + 1..e]) {
        let parts = split_line(line).filter(|_| depth == 0);
        let Some((key, params, value)) = parts else {
            out.push(line.clone());
            continue;
        };
        if let Some((_, new)) = wanted.iter().find(|(n, _)| *n == key) {
            if !seen.insert(key.clone()) {
                continue; // a second copy of a property that may appear once
            }
            let same = match key.as_str() {
                "DTSTART" => start_same,
                "DTEND" => new.is_some() && same_when(&parse_when(value, &params), f.end),
                "RRULE" => f.rrule.as_deref().map(str::trim) == Some(value.trim()),
                "SUMMARY" => unescape(value) == f.summary,
                "DESCRIPTION" => unescape(value) == f.description,
                _ => same_place_line(&key, &params, value, &f.location, f.geo),
            };
            if same {
                out.push(line.clone());
            } else if let Some(n) = new {
                out.push(n.clone());
            }
            continue;
        }
        match key.as_str() {
            "DURATION" if !keep_duration => {}
            "SEQUENCE" => {
                seen.insert(key);
                out.push(format!(
                    "SEQUENCE:{}",
                    value.trim().parse::<i64>().unwrap_or(0) + 1
                ));
            }
            "DTSTAMP" | "LAST-MODIFIED" => {
                seen.insert(key.clone());
                out.push(format!("{key}:{stamp_text}"));
            }
            _ => out.push(line.clone()),
        }
    }
    for (name, new) in &wanted {
        if let Some(n) = new.as_ref().filter(|_| !seen.contains(*name)) {
            out.push(n.clone());
        }
    }
    if !seen.contains("SEQUENCE") {
        out.push(format!("SEQUENCE:{}", if is_new { 0 } else { 1 }));
    }
    for name in ["DTSTAMP", "LAST-MODIFIED"] {
        if !seen.contains(name) {
            out.push(format!("{name}:{stamp_text}"));
        }
    }
    out.extend_from_slice(&lines[e..]);
    fold(&out)
}

/// One task read from a server.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct FeedTask {
    pub uid: String,
    pub title: String,
    pub notes: String,
    /// None when the service keeps no place: the one here stays
    pub place: Option<Option<Place>>,
    pub due: Option<NaiveDate>,
    /// as iCalendar counts it: 0 none, 1 highest, 9 lowest
    pub priority: u8,
    pub done: bool,
    pub href: Option<String>,
    pub etag: Option<String>,
    /// the server's own copy, for services that are not iCalendar
    pub raw: Option<String>,
    /// fields only some services keep; None leaves them as they are here
    pub extra: Option<TaskExtra>,
}

/// What a task service keeps beyond what iCalendar tasks carry here.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct TaskExtra {
    pub tags: Vec<String>,
    /// None where the service keeps no length: the one here stays
    pub duration_min: Option<Option<i64>>,
    /// not to be planned before this day; None as for the length
    pub earliest: Option<Option<NaiveDate>>,
    /// the service's id of the task it is a subtask of
    pub parent: Option<String>,
}

/// The tasks (VTODO) in a calendar text. Repeating tasks are left out:
/// ticking one off means something else on every server.
pub fn parse_todos(text: &str) -> Vec<FeedTask> {
    let lines = unfold(text);
    let mut out = vec![];
    let mut rest: &[String] = &lines;
    while let Some((b, e)) = main_part(rest, "VTODO") {
        let mut t = FeedTask::default();
        let (mut repeats, mut cancelled, mut completed) = (false, false, false);
        let (mut location, mut geo) = (String::new(), Geo::default());
        for (depth, line) in own_lines(&rest[b + 1..e]) {
            let Some((key, params, value)) = split_line(line) else {
                continue;
            };
            if depth > 0 {
                continue;
            }
            match key.as_str() {
                "UID" => t.uid = value.trim().to_string(),
                "SUMMARY" => t.title = unescape(value).trim().to_string(),
                "DESCRIPTION" => t.notes = unescape(value).trim().to_string(),
                "LOCATION" => location = unescape(value),
                k if geo.read(k, value) => {}
                "DUE" => {
                    t.due = parse_when(value, &params).map(|(w, all_day)| {
                        if all_day {
                            w.wall.date()
                        } else {
                            w.local().date()
                        }
                    })
                }
                "PRIORITY" => t.priority = value.trim().parse::<u8>().unwrap_or(0).min(9),
                "STATUS" => {
                    t.done |= value.trim().eq_ignore_ascii_case("COMPLETED");
                    cancelled = value.trim().eq_ignore_ascii_case("CANCELLED");
                }
                "COMPLETED" => completed = true,
                "RRULE" | "RECURRENCE-ID" => repeats = true,
                _ => {}
            }
        }
        t.done |= completed;
        t.place = Some(Place::of(&location, geo.get()));
        if !repeats && !cancelled && !t.uid.is_empty() {
            if t.title.is_empty() {
                t.title = "Task".into();
            }
            out.push(t);
        }
        rest = &rest[e + 1..];
    }
    out
}

/// The parts of a task that travel to a server.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct TaskFields {
    pub title: String,
    pub notes: String,
    pub location: String,
    pub geo: Option<(f64, f64)>,
    pub due: Option<NaiveDate>,
    pub priority: u8,
    pub done: bool,
}

/// Writes a task for a server. With `raw`, the task as the server sent
/// it, only the title, notes, place, due date, priority and done state are
/// changed, and only where they differ; the rest stays as it was.
/// `stamp` is the time now, in UTC.
pub fn write_todo(raw: Option<&str>, uid: &str, f: &TaskFields, stamp: NaiveDateTime) -> String {
    let fresh = || -> Vec<String> {
        [
            "BEGIN:VCALENDAR",
            "VERSION:2.0",
            "PRODID:-//katlendar//EN",
            "BEGIN:VTODO",
            &format!("UID:{uid}"),
            "END:VTODO",
            "END:VCALENDAR",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect()
    };
    let mut lines = raw.map(unfold).unwrap_or_else(fresh);
    let mut is_new = raw.is_none();
    let (b, e) = match main_part(&lines, "VTODO") {
        Some(x) => x,
        None => {
            lines = fresh();
            is_new = true;
            (3, 5)
        }
    };
    let stamp_text = stamp.format("%Y%m%dT%H%M%SZ").to_string();
    let text =
        |name: &str, v: &str| (!v.trim().is_empty()).then(|| format!("{name}:{}", escape(v)));
    // the new line of each property; None leaves it out
    let wanted: Vec<(&str, Option<String>)> = vec![
        ("SUMMARY", text("SUMMARY", &f.title)),
        ("DESCRIPTION", text("DESCRIPTION", &f.notes)),
        (
            "DUE",
            f.due
                .map(|d| format!("DUE;VALUE=DATE:{}", d.format("%Y%m%d"))),
        ),
        (
            "PRIORITY",
            (f.priority > 0).then(|| format!("PRIORITY:{}", f.priority)),
        ),
        (
            "STATUS",
            Some(format!(
                "STATUS:{}",
                if f.done { "COMPLETED" } else { "NEEDS-ACTION" }
            )),
        ),
        (
            "COMPLETED",
            f.done.then(|| format!("COMPLETED:{stamp_text}")),
        ),
        (
            "PERCENT-COMPLETE",
            f.done.then(|| "PERCENT-COMPLETE:100".to_string()),
        ),
    ]
    .into_iter()
    .chain(place_lines(&f.location, f.geo))
    .collect();
    let mut out: Vec<String> = lines[..=b].to_vec();
    let mut seen: HashSet<String> = HashSet::new();
    for (depth, line) in own_lines(&lines[b + 1..e]) {
        let parts = split_line(line).filter(|_| depth == 0);
        let Some((key, params, value)) = parts else {
            out.push(line.clone());
            continue;
        };
        if let Some((_, new)) = wanted.iter().find(|(n, _)| *n == key) {
            if !seen.insert(key.clone()) {
                continue;
            }
            let v = value.trim();
            let same = match key.as_str() {
                "SUMMARY" => unescape(value).trim() == f.title.trim(),
                "DESCRIPTION" => unescape(value).trim() == f.notes.trim(),
                // a due time on the same day stays as the server has it
                "DUE" => {
                    parse_when(value, &params).map(|(w, all_day)| {
                        if all_day {
                            w.wall.date()
                        } else {
                            w.local().date()
                        }
                    }) == f.due
                }
                "PRIORITY" => v.parse::<u8>().unwrap_or(0) == f.priority,
                "STATUS" => {
                    v.eq_ignore_ascii_case("COMPLETED") == f.done
                        && !v.eq_ignore_ascii_case("CANCELLED")
                }
                // when it was ticked off stays; a task in progress keeps its share done
                "COMPLETED" => f.done,
                "PERCENT-COMPLETE" => f.done == (v == "100"),
                _ => same_place_line(&key, &params, value, &f.location, f.geo),
            };
            if same {
                out.push(line.clone());
            } else if let Some(n) = new {
                out.push(n.clone());
            }
            continue;
        }
        match key.as_str() {
            "SEQUENCE" => {
                seen.insert(key);
                out.push(format!(
                    "SEQUENCE:{}",
                    value.trim().parse::<i64>().unwrap_or(0) + 1
                ));
            }
            "DTSTAMP" | "LAST-MODIFIED" => {
                seen.insert(key.clone());
                out.push(format!("{key}:{stamp_text}"));
            }
            _ => out.push(line.clone()),
        }
    }
    for (name, new) in &wanted {
        if let Some(n) = new.as_ref().filter(|_| !seen.contains(*name)) {
            out.push(n.clone());
        }
    }
    if !seen.contains("SEQUENCE") {
        out.push(format!("SEQUENCE:{}", if is_new { 0 } else { 1 }));
    }
    for name in ["DTSTAMP", "LAST-MODIFIED"] {
        if !seen.contains(name) {
            out.push(format!("{name}:{stamp_text}"));
        }
    }
    out.extend_from_slice(&lines[e..]);
    fold(&out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_moved_event_past_the_window_is_kept_on_a_change() {
        let now = NaiveDate::from_ymd_opt(2026, 11, 16)
            .unwrap()
            .and_hms_opt(12, 0, 0)
            .unwrap();
        let day = now + Duration::days(PAST_DAYS + AHEAD_DAYS + 30);
        let text = format!(
            "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:soon\r\nSUMMARY:Later\r\nDTSTART:{start}\r\nDTEND:{end}\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n",
            start = day.format("%Y%m%dT100000Z"),
            end = day.format("%Y%m%dT110000Z"),
        );
        assert!(
            parse(&text, now).unwrap().events.is_empty(),
            "a full pull does not read that far"
        );
        let kept = parse_keeping_outliers(&text, now).unwrap().events;
        assert_eq!(kept.len(), 1);
        assert_eq!(
            (kept[0].uid.as_str(), kept[0].title.as_str()),
            ("soon", "Later")
        );
    }

    #[test]
    fn reminders_are_read_as_minutes_before_the_start() {
        let now = NaiveDate::from_ymd_opt(2026, 11, 16)
            .unwrap()
            .and_hms_opt(12, 0, 0)
            .unwrap();
        let read = |head: &str, alarms: &[&str]| {
            let alarms: String = alarms
                .iter()
                .map(|a| format!("BEGIN:VALARM\r\n{a}\r\nEND:VALARM\r\n"))
                .collect();
            let text = format!("BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:a\r\nSUMMARY:A\r\n{head}\r\n{alarms}LOCATION:Here\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n");
            let e = parse(&text, now).unwrap().events.remove(0);
            assert_eq!(e.title, "A");
            assert_eq!(e.place.unwrap().text, "Here");
            e.alarms
        };
        let at = "DTSTART:20261120T100000\r\nDTEND:20261120T110000";
        assert!(read(at, &[]).is_empty());
        // the earliest first, once each
        assert_eq!(
            read(
                at,
                &[
                    "ACTION:DISPLAY\r\nTRIGGER:-PT15M\r\nSUMMARY:Not the title",
                    "ACTION:AUDIO\r\nTRIGGER:-P1D",
                    "TRIGGER;RELATED=START:-P0DT0H15M0S",
                    "ACTION:DISPLAY\r\nTRIGGER;RELATED=END:-PT10M",
                    "ACTION:DISPLAY\r\nTRIGGER;VALUE=DATE-TIME:20261120T080000",
                ]
            ),
            [1440, 120, 15, -50]
        );
        // an e-mail, Google's "no reminder", and what can't be read
        assert!(read(
            at,
            &[
                "ACTION:EMAIL\r\nTRIGGER:-PT15M",
                "ACTION:NONE\r\nTRIGGER;VALUE=DATE-TIME:19760401T005545Z",
                "ACTION:DISPLAY\r\nTRIGGER:soon",
                "ACTION:DISPLAY",
                "ACTION:DISPLAY\r\nTRIGGER:-P400D",
            ]
        )
        .is_empty());
        // a fixed time says nothing about the days of a repeat
        let weekly = format!("{at}\r\nRRULE:FREQ=WEEKLY;COUNT=2");
        assert_eq!(
            read(
                &weekly,
                &[
                    "ACTION:DISPLAY\r\nTRIGGER;VALUE=DATE-TIME:20261120T080000",
                    "ACTION:DISPLAY\r\nTRIGGER:-PT5M",
                ]
            ),
            [5]
        );
        // whole days are reckoned from midnight
        assert_eq!(
            read(
                "DTSTART;VALUE=DATE:20261120",
                &["ACTION:DISPLAY\r\nTRIGGER:PT9H"]
            ),
            [-540]
        );
        let google = include_str!("sync/fixtures/google-caldav.ics");
        assert_eq!(parse(google, now).unwrap().events[0].alarms, [10]);
    }

    /// Places as real servers send them: Google over CalDAV, iCloud from an
    /// iPhone, Nextcloud's web app and Thunderbird.
    #[test]
    fn places_from_real_servers() {
        let now = NaiveDate::from_ymd_opt(2026, 11, 21)
            .unwrap()
            .and_hms_opt(12, 0, 0)
            .unwrap();
        let place = |text: &str| parse(text, now).unwrap().events.remove(0).place.unwrap();
        let g = place(include_str!("sync/fixtures/google-caldav.ics"));
        assert_eq!(
            g.text,
            "Dishoom Covent Garden, 12 Upper St Martin's Ln, London WC2H 9FB, UK"
        );
        assert_eq!(g.geo, None);
        let a = place(include_str!("sync/fixtures/icloud.ics"));
        assert!(a.text.starts_with("Berliner Philharmonie"), "{}", a.text);
        let (lat, lon) = a.geo.unwrap();
        assert!((lat - 52.509722).abs() < 1e-6 && (lon - 13.369722).abs() < 1e-6);
        assert_eq!(
            place(include_str!("sync/fixtures/nextcloud.ics")).text,
            "Praxis Dr. Weber, Kastanienallee 12, Berlin"
        );
        let t = place(include_str!("sync/fixtures/thunderbird.ics"));
        assert_eq!((t.text.as_str(), t.geo), ("Café Einstein Stammhaus", None));
    }

    /// What other apps wrote stays when a spot is added or nothing changes.
    #[test]
    fn real_events_written_back() {
        let stamp = NaiveDate::from_ymd_opt(2026, 11, 21)
            .unwrap()
            .and_hms_opt(12, 0, 0)
            .unwrap();
        let reread = |text: &str| read_event(text).unwrap().1;

        // Google: a spot added to its words; the reminder and its own lines stay
        let raw = include_str!("sync/fixtures/google-caldav.ics");
        let (uid, mut f) = read_event(raw).unwrap();
        assert_eq!(uid, "5k2f8l3n9q0r1s4t6u7v8w9x0y@google.com");
        let unchanged = unfold(&write_event(Some(raw), &uid, &f, stamp)).join("\n");
        assert!(unchanged.contains("LOCATION:Dishoom Covent Garden\\, 12 Upper St Martin's Ln\\, London WC2H 9FB\\, UK"), "{unchanged}");
        assert!(
            !unchanged.contains("GEO") && !unchanged.contains("X-APPLE"),
            "{unchanged}"
        );
        f.geo = Some((51.51243, -0.12699));
        let out = write_event(Some(raw), &uid, &f, stamp);
        for kept in [
            "UID:5k2f8l3n9q0r1s4t6u7v8w9x0y@google.com",
            "BEGIN:VALARM",
            "TRIGGER:-P0DT0H10M0S",
            "X-WR-CALNAME:Personal",
            "BEGIN:VTIMEZONE",
            "TZID=Europe/London",
        ] {
            assert!(out.contains(kept), "{kept} went: {out}");
        }
        assert_eq!(reread(&out).geo, Some((51.51243, -0.12699)));
        assert_eq!(reread(&out).location, f.location);

        // iCloud: an unchanged write keeps Apple's line whole
        let raw = include_str!("sync/fixtures/icloud.ics");
        let (uid, f) = read_event(raw).unwrap();
        assert_eq!(
            f.location,
            "Berliner Philharmonie\nHerbert-von-Karajan-Straße 1, 10785 Berlin, Germany"
        );
        let out = write_event(Some(raw), &uid, &f, stamp);
        let joined = unfold(&out).join("\n");
        assert!(
            joined.contains("X-APPLE-MAPKIT-HANDLE=CAESvAEa")
                && joined.contains("X-APPLE-RADIUS=141.1750694966316"),
            "{out}"
        );
        assert!(
            joined.contains("X-APPLE-TRAVEL-ADVISORY-BEHAVIOR:AUTOMATIC")
                && joined.contains("X-WR-ALARMUID"),
            "{out}"
        );
        assert_eq!(reread(&out), f);
        // the standard spot line is added for apps that read only that
        assert!(joined.contains("GEO:52.509722;13.369722"), "{out}");
        assert!(out.lines().all(|l| l.len() <= 76), "lines are folded");
        // a spot moved: Apple's line is new, named as Apple names it
        let moved = EventFields {
            geo: Some((52.51, 13.37)),
            ..f.clone()
        };
        let out = unfold(&write_event(Some(raw), &uid, &moved, stamp)).join("\n");
        assert!(
            out.contains("X-TITLE=\"Berliner Philharmonie\":geo:52.51,13.37")
                && !out.contains("MAPKIT"),
            "{out}"
        );

        // Nextcloud and Thunderbird: a spot added reads back, their lines stay
        for (raw, kept) in [
            (include_str!("sync/fixtures/nextcloud.ics"), "SEQUENCE:"),
            (
                include_str!("sync/fixtures/thunderbird.ics"),
                "X-MOZ-GENERATION:2",
            ),
        ] {
            let (uid, mut f) = read_event(raw).unwrap();
            f.geo = Some((52.53, 13.41));
            let out = write_event(Some(raw), &uid, &f, stamp);
            assert!(out.contains(kept), "{out}");
            assert_eq!(reread(&out).geo, Some((52.53, 13.41)));
        }
    }

    fn at(y: i32, m: u32, d: u32, h: u32, mi: u32) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(y, m, d)
            .unwrap()
            .and_hms_opt(h, mi, 0)
            .unwrap()
    }
    fn now() -> NaiveDateTime {
        at(2026, 11, 13, 12, 0)
    }
    fn wrap(body: &str) -> String {
        format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nX-WR-CALNAME:My Cal\r\n{body}END:VCALENDAR\r\n")
    }

    #[test]
    fn links() {
        assert_eq!(
            normalize_url(" webcal://example.org/a.ics ").unwrap(),
            "https://example.org/a.ics"
        );
        assert_eq!(
            normalize_url("example.org/a.ics").unwrap(),
            "https://example.org/a.ics"
        );
        assert!(normalize_url("ftp://x").is_err());
        assert!(normalize_url("  ").is_err());
        assert!(is_proton("https://calendar.proton.me/api/calendar/v1/url/abc/calendar.ics?CacheKey=1&PassphraseKey=2"));
        assert!(!is_proton("https://example.org/proton.me/a.ics"));
        assert_eq!(
            default_name("https://calendar.proton.me/api/x"),
            "Proton Calendar"
        );
    }

    #[test]
    fn simple_floating_and_all_day() {
        let f = parse(
            &wrap("BEGIN:VEVENT\r\nUID:1\r\nSUMMARY:Lunch\\, long\r\n  title\r\nDTSTART:20261114T120000\r\nDTEND:20261114T130000\r\nLOCATION:Cafe\r\nBEGIN:VALARM\r\nDESCRIPTION:ring\r\nEND:VALARM\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:2\r\nSUMMARY:Trip\r\nDTSTART;VALUE=DATE:20261120\r\nDTEND;VALUE=DATE:20261123\r\nEND:VEVENT\r\n"),
            now(),
        )
        .unwrap();
        assert_eq!(f.name.as_deref(), Some("My Cal"));
        assert_eq!(f.events.len(), 2);
        assert_eq!(f.events[0].title, "Lunch, long title");
        assert_eq!(f.events[0].start, at(2026, 11, 14, 12, 0));
        assert_eq!(f.events[0].end, at(2026, 11, 14, 13, 0));
        assert_eq!(f.events[0].notes, "");
        assert_eq!(f.events[0].place, Place::named("Cafe"));
        assert!(f.events[1].all_day);
        assert_eq!(f.events[1].end, at(2026, 11, 23, 0, 0));
    }

    #[test]
    fn utc_and_zone_agree() {
        // 15:00 UTC is 16:00 in Zurich in winter: both must land on the same local time
        let f = parse(
            &wrap("BEGIN:VEVENT\r\nUID:a\r\nSUMMARY:A\r\nDTSTART:20261116T150000Z\r\nDURATION:PT45M\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:b\r\nSUMMARY:B\r\nDTSTART;TZID=Europe/Zurich:20261116T160000\r\nDTEND;TZID=Europe/Zurich:20261116T164500\r\nEND:VEVENT\r\n"),
            now(),
        )
        .unwrap();
        assert_eq!(f.events.len(), 2);
        assert_eq!(f.events[0].start, f.events[1].start);
        assert_eq!(f.events[0].end, f.events[1].end);
        assert_eq!((f.events[0].end - f.events[0].start).num_minutes(), 45);
    }

    #[test]
    fn weekly_with_exception_and_moved_one() {
        let f = parse(
            &wrap("BEGIN:VEVENT\r\nUID:w\r\nSUMMARY:Standup\r\nDTSTART:20261102T090000\r\nDTEND:20261102T091500\r\nRRULE:FREQ=WEEKLY;BYDAY=MO,WE;COUNT=6\r\nEXDATE:20261104T090000\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:w\r\nRECURRENCE-ID:20261109T090000\r\nSUMMARY:Standup (moved)\r\nDTSTART:20261109T110000\r\nDTEND:20261109T111500\r\nEND:VEVENT\r\n"),
            now(),
        )
        .unwrap();
        let starts: Vec<NaiveDateTime> = f.events.iter().map(|e| e.start).collect();
        // six in the series: Nov 2, 4, 9, 11, 16, 18; the 4th is removed, the 9th moved to 11:00
        assert_eq!(
            starts,
            vec![
                at(2026, 11, 2, 9, 0),
                at(2026, 11, 9, 11, 0),
                at(2026, 11, 11, 9, 0),
                at(2026, 11, 16, 9, 0),
                at(2026, 11, 18, 9, 0)
            ]
        );
        assert_eq!(f.events[1].title, "Standup (moved)");
    }

    #[test]
    fn daily_until_and_monthly_nth() {
        let f = parse(
            &wrap("BEGIN:VEVENT\r\nUID:d\r\nSUMMARY:D\r\nDTSTART:20261110T080000\r\nRRULE:FREQ=DAILY;INTERVAL=2;UNTIL=20261116\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:m\r\nSUMMARY:M\r\nDTSTART:20261112T100000\r\nRRULE:FREQ=MONTHLY;BYDAY=2TH;COUNT=3\r\nEND:VEVENT\r\n"),
            now(),
        )
        .unwrap();
        let d: Vec<u32> = f
            .events
            .iter()
            .filter(|e| e.title == "D")
            .map(|e| e.start.day())
            .collect();
        assert_eq!(d, vec![10, 12, 14, 16]);
        let m: Vec<NaiveDate> = f
            .events
            .iter()
            .filter(|e| e.title == "M")
            .map(|e| e.start.date())
            .collect();
        assert_eq!(
            m,
            vec![
                NaiveDate::from_ymd_opt(2026, 11, 12).unwrap(),
                NaiveDate::from_ymd_opt(2026, 12, 10).unwrap(),
                NaiveDate::from_ymd_opt(2027, 1, 14).unwrap()
            ]
        );
    }

    #[test]
    fn uid_and_occurrence_are_kept() {
        let text = wrap("BEGIN:VEVENT\r\nUID:w\r\nSUMMARY:Standup\r\nDTSTART;TZID=Europe/Zurich:20261102T090000\r\nRRULE:FREQ=WEEKLY;COUNT=3\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:w\r\nRECURRENCE-ID;TZID=Europe/Zurich:20261109T090000\r\nSUMMARY:Moved\r\nDTSTART;TZID=Europe/Zurich:20261109T110000\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nSUMMARY:No uid\r\nDTSTART;VALUE=DATE:20261120\r\nEND:VEVENT\r\n");
        let f = parse(&text, now()).unwrap();
        let keys: Vec<(&str, Option<&str>, &str)> = f
            .events
            .iter()
            .map(|e| (e.uid.as_str(), e.recurrence_id.as_deref(), e.title.as_str()))
            .collect();
        // 09:00 in Zurich is 08:00 UTC in winter; the moved one keeps the name of the one it replaces
        assert_eq!(
            keys,
            vec![
                ("w", Some("20261102T080000Z"), "Standup"),
                ("w", Some("20261109T080000Z"), "Moved"),
                ("w", Some("20261116T080000Z"), "Standup"),
                ("no-uid:20261120:No uid", None, "No uid"),
            ]
        );
        // read again, every event has the same name
        let again = parse(&text, now()).unwrap();
        assert_eq!(f.events, again.events);
    }

    fn starts(rule: &str, dtstart: &str) -> Vec<String> {
        let text = wrap(&format!("BEGIN:VEVENT\r\nUID:x\r\nSUMMARY:X\r\nDTSTART:{dtstart}\r\nRRULE:{rule}\r\nEND:VEVENT\r\n"));
        parse(&text, now())
            .unwrap()
            .events
            .iter()
            .map(|e| e.start.format("%Y-%m-%d").to_string())
            .collect()
    }

    #[test]
    fn last_weekday_of_the_month() {
        // Oct 30 is a Friday, Nov 30 a Monday, Dec 31 a Thursday, Jan 29 a Friday
        assert_eq!(
            starts(
                "FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1;COUNT=4",
                "20261030T170000"
            ),
            ["2026-10-30", "2026-11-30", "2026-12-31", "2027-01-29"]
        );
        // first and last working day of each month
        assert_eq!(
            starts(
                "FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=1,-1;COUNT=4",
                "20261102T090000"
            ),
            ["2026-11-02", "2026-11-30", "2026-12-01", "2026-12-31"]
        );
        // the last day of the month, whatever its length
        assert_eq!(
            starts("FREQ=MONTHLY;BYMONTHDAY=-1;COUNT=4", "20261130T090000"),
            ["2026-11-30", "2026-12-31", "2027-01-31", "2027-02-28"]
        );
        // every Tuesday of the month, without a number before the day
        assert_eq!(
            starts("FREQ=MONTHLY;BYDAY=TU;COUNT=5", "20261103T090000"),
            [
                "2026-11-03",
                "2026-11-10",
                "2026-11-17",
                "2026-11-24",
                "2026-12-01"
            ]
        );
    }

    #[test]
    fn yearly_by_month() {
        // the fourth Thursday of November
        assert_eq!(
            starts(
                "FREQ=YEARLY;BYMONTH=11;BYDAY=4TH;COUNT=2",
                "20261126T120000"
            ),
            ["2026-11-26", "2027-11-25"]
        );
        // twice a year, on the day of the month it started on
        assert_eq!(
            starts("FREQ=YEARLY;BYMONTH=6,12;COUNT=3", "20261210T120000"),
            ["2026-12-10", "2027-06-10", "2027-12-10"]
        );
        // the 15th of the given months
        assert_eq!(
            starts(
                "FREQ=YEARLY;BYMONTH=1,12;BYMONTHDAY=15;COUNT=3",
                "20261215T120000"
            ),
            ["2026-12-15", "2027-01-15", "2027-12-15"]
        );
        // monthly, but only in some months
        assert_eq!(
            starts("FREQ=MONTHLY;BYMONTH=11,1;COUNT=3", "20261105T120000"),
            ["2026-11-05", "2027-01-05", "2027-11-05"]
        );
        // daily in December only
        assert_eq!(
            starts("FREQ=DAILY;BYMONTH=12;COUNT=2", "20261129T120000"),
            ["2026-12-01", "2026-12-02"]
        );
    }

    #[test]
    fn week_start_changes_every_other_week() {
        // the example of RFC 5545, moved to 2026: Tuesday Nov 3 is the start
        assert_eq!(
            starts(
                "FREQ=WEEKLY;INTERVAL=2;COUNT=4;BYDAY=TU,SU;WKST=MO",
                "20261103T090000"
            ),
            ["2026-11-03", "2026-11-08", "2026-11-17", "2026-11-22"]
        );
        assert_eq!(
            starts(
                "FREQ=WEEKLY;INTERVAL=2;COUNT=4;BYDAY=TU,SU;WKST=SU",
                "20261103T090000"
            ),
            ["2026-11-03", "2026-11-15", "2026-11-17", "2026-11-29"]
        );
    }

    #[test]
    fn windows_and_prefixed_zones() {
        let f = parse(
            &wrap("BEGIN:VEVENT\r\nUID:a\r\nSUMMARY:A\r\nDTSTART;TZID=Europe/Berlin:20261116T160000\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:b\r\nSUMMARY:B\r\nDTSTART;TZID=\"W. Europe Standard Time\":20261116T160000\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:c\r\nSUMMARY:C\r\nDTSTART;TZID=/mozilla.org/20050126_1/Europe/Berlin:20261116T160000\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:d\r\nSUMMARY:D\r\nDTSTART:20261116T150000Z\r\nEND:VEVENT\r\n"),
            now(),
        )
        .unwrap();
        assert_eq!(f.events.len(), 4);
        for e in &f.events {
            assert_eq!(e.start, f.events[3].start, "{} is at another time", e.title);
        }
    }

    const FULL: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Other//EN\r\nBEGIN:VTIMEZONE\r\nTZID:Europe/Zurich\r\nEND:VTIMEZONE\r\nBEGIN:VEVENT\r\nUID:abc@example.org\r\nDTSTAMP:20260101T000000Z\r\nSEQUENCE:3\r\nSUMMARY;LANGUAGE=en:Review\r\nDTSTART;TZID=Europe/Zurich:20261116T160000\r\nDTEND;TZID=Europe/Zurich:20261116T170000\r\nLOCATION:Room 4\r\nORGANIZER;CN=Sam:mailto:sam@example.org\r\nATTENDEE;PARTSTAT=ACCEPTED;CN=A very long name that makes this line run past the limit:mailto:alex@example.org\r\nX-CUSTOM-THING:keep me\r\nBEGIN:VALARM\r\nACTION:DISPLAY\r\nDESCRIPTION:Reminder\r\nTRIGGER:-PT10M\r\nEND:VALARM\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

    fn stamp() -> NaiveDateTime {
        at(2026, 11, 14, 20, 0)
    }

    #[test]
    fn writing_back_keeps_what_is_not_known() {
        let (uid, mut f) = read_event(FULL).unwrap();
        assert_eq!(
            (uid.as_str(), f.summary.as_str(), f.location.as_str()),
            ("abc@example.org", "Review", "Room 4")
        );
        // nothing changed: only the stamp and the sequence number move
        let same = unfold(&write_event(Some(FULL), &uid, &f, stamp()));
        let before = unfold(FULL);
        assert_eq!(same.len(), before.len() + 1, "only LAST-MODIFIED is added");
        for l in &before {
            if l.starts_with("DTSTAMP") || l.starts_with("SEQUENCE") {
                continue;
            }
            assert!(same.contains(l), "lost: {l}");
        }
        assert!(
            same.contains(&"SEQUENCE:4".to_string())
                && same.contains(&"DTSTAMP:20261114T200000Z".to_string())
        );

        // title, time and notes changed
        f.summary = "Review, part 2".into();
        f.start += Duration::hours(1);
        f.end += Duration::hours(2);
        f.description = "Bring\nnotes".into();
        f.location.clear();
        let text = write_event(Some(FULL), &uid, &f, stamp());
        assert!(text.lines().all(|l| l.len() <= 75), "a line is too long");
        let out = unfold(&text);
        for keep in [
            "X-CUSTOM-THING:keep me",
            "ORGANIZER;CN=Sam:mailto:sam@example.org",
            "TRIGGER:-PT10M",
            "DESCRIPTION:Reminder",
            "TZID:Europe/Zurich",
            "PRODID:-//Other//EN",
        ] {
            assert!(out.contains(&keep.to_string()), "lost: {keep}");
        }
        assert!(out.iter().any(|l| l
            .starts_with("ATTENDEE;PARTSTAT=ACCEPTED;CN=A very long name")
            && l.ends_with("mailto:alex@example.org")));
        assert!(out.contains(&"SUMMARY:Review\\, part 2".to_string()));
        assert!(
            out.contains(&"DTSTART;TZID=Europe/Zurich:20261116T170000".to_string()),
            "the event's own zone is kept"
        );
        assert!(out.contains(&"DTEND;TZID=Europe/Zurich:20261116T190000".to_string()));
        assert!(out.contains(&"DESCRIPTION:Bring\\nnotes".to_string()));
        assert!(!out.iter().any(|l| l.starts_with("LOCATION")));
        // and it reads back as what was written
        let (uid2, back) = read_event(&text).unwrap();
        assert_eq!((uid2, back), (uid, f));
    }

    #[test]
    fn writing_a_new_event() {
        let f = EventFields {
            summary: "Lunch; with Sam".into(),
            start: at(2026, 11, 20, 0, 0),
            end: at(2026, 11, 22, 0, 0),
            all_day: true,
            ..Default::default()
        };
        let text = write_event(None, "new-1", &f, stamp());
        let out = unfold(&text);
        assert_eq!(out.first().map(String::as_str), Some("BEGIN:VCALENDAR"));
        for want in [
            "UID:new-1",
            "DTSTART;VALUE=DATE:20261120",
            "DTEND;VALUE=DATE:20261122",
            r"SUMMARY:Lunch\; with Sam",
            "SEQUENCE:0",
            "DTSTAMP:20261114T200000Z",
        ] {
            assert!(out.contains(&want.to_string()), "missing: {want}");
        }
        assert_eq!(read_event(&text).unwrap(), ("new-1".to_string(), f));
        // a timed one goes out in UTC and comes back at the same local time
        let t = EventFields {
            summary: "Call".into(),
            start: at(2026, 11, 20, 9, 0),
            end: at(2026, 11, 20, 9, 30),
            ..Default::default()
        };
        let text = write_event(None, "new-2", &t, stamp());
        assert!(unfold(&text)
            .iter()
            .any(|l| l.starts_with("DTSTART:2026") && l.ends_with('Z')));
        assert_eq!(read_event(&text).unwrap().1, t);
        // an event given as start and length keeps that form until its length changes
        let dur =
            "BEGIN:VEVENT\r\nUID:d\r\nDTSTART:20261120T090000\r\nDURATION:PT30M\r\nEND:VEVENT\r\n";
        let (_, mut d) = read_event(dur).unwrap();
        assert!(write_event(Some(dur), "d", &d, stamp()).contains("DURATION:PT30M"));
        d.end += Duration::minutes(15);
        let longer = write_event(Some(dur), "d", &d, stamp());
        assert!(!longer.contains("DURATION") && longer.contains("DTEND:"));
    }

    const TODOS: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VTODO\r\nUID:t1\r\nDTSTAMP:20260101T000000Z\r\nSUMMARY:Buy milk\\, bread\r\nDESCRIPTION:Two of each\r\nDUE:20261120T120000Z\r\nPRIORITY:1\r\nPERCENT-COMPLETE:40\r\nCATEGORIES:home\r\nX-APPLE-SORT-ORDER:7\r\nBEGIN:VALARM\r\nACTION:DISPLAY\r\nDESCRIPTION:Reminder\r\nTRIGGER:-PT1H\r\nEND:VALARM\r\nEND:VTODO\r\nBEGIN:VTODO\r\nUID:t2\r\nSUMMARY:Done one\r\nDUE;VALUE=DATE:20261101\r\nSTATUS:COMPLETED\r\nCOMPLETED:20261102T100000Z\r\nEND:VTODO\r\nBEGIN:VTODO\r\nUID:t3\r\nSUMMARY:Every week\r\nRRULE:FREQ=WEEKLY\r\nEND:VTODO\r\nBEGIN:VTODO\r\nUID:t4\r\nSUMMARY:Dropped\r\nSTATUS:CANCELLED\r\nEND:VTODO\r\nBEGIN:VEVENT\r\nUID:e\r\nSUMMARY:An event\r\nDTSTART:20261120T100000\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

    #[test]
    fn reads_tasks() {
        let t = parse_todos(TODOS);
        assert_eq!(t.len(), 2, "repeating and cancelled tasks are left out");
        assert_eq!(
            (
                t[0].uid.as_str(),
                t[0].title.as_str(),
                t[0].notes.as_str(),
                t[0].priority,
                t[0].done
            ),
            ("t1", "Buy milk, bread", "Two of each", 1, false)
        );
        // noon in UTC is the 20th on almost every clock
        assert_eq!(t[0].due, NaiveDate::from_ymd_opt(2026, 11, 20));
        assert_eq!(
            (t[1].title.as_str(), t[1].done, t[1].due),
            ("Done one", true, NaiveDate::from_ymd_opt(2026, 11, 1))
        );
        // the event beside them is still read as an event
        assert_eq!(parse(TODOS, now()).unwrap().events.len(), 1);
        assert!(parse_todos("BEGIN:VCALENDAR\r\nEND:VCALENDAR\r\n").is_empty());
    }

    #[test]
    fn writes_tasks_back() {
        let one = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VTODO\r\nUID:t1\r\nDTSTAMP:20260101T000000Z\r\nSUMMARY:Buy milk\\, bread\r\nDESCRIPTION:Two of each\r\nDUE:20261120T120000Z\r\nPRIORITY:1\r\nPERCENT-COMPLETE:40\r\nCATEGORIES:home\r\nX-APPLE-SORT-ORDER:7\r\nBEGIN:VALARM\r\nACTION:DISPLAY\r\nDESCRIPTION:Reminder\r\nTRIGGER:-PT1H\r\nEND:VALARM\r\nEND:VTODO\r\nEND:VCALENDAR\r\n";
        let read = parse_todos(one).remove(0);
        let mut f = TaskFields {
            title: read.title,
            notes: read.notes,
            due: read.due,
            priority: read.priority,
            done: read.done,
            ..Default::default()
        };
        // unchanged: everything stays, the due time and the share done included
        let same = unfold(&write_todo(Some(one), "t1", &f, stamp()));
        for l in unfold(one) {
            if l.starts_with("DTSTAMP") {
                continue;
            }
            assert!(same.contains(&l), "lost: {l}");
        }
        assert!(same.contains(&"STATUS:NEEDS-ACTION".to_string()));

        // ticked off, renamed, moved to another day, priority dropped
        f.done = true;
        f.title = "Buy milk".into();
        f.due = NaiveDate::from_ymd_opt(2026, 11, 23);
        f.priority = 0;
        let text = write_todo(Some(one), "t1", &f, stamp());
        let out = unfold(&text);
        for want in [
            "SUMMARY:Buy milk",
            "DUE;VALUE=DATE:20261123",
            "STATUS:COMPLETED",
            "COMPLETED:20261114T200000Z",
            "PERCENT-COMPLETE:100",
            "CATEGORIES:home",
            "X-APPLE-SORT-ORDER:7",
            "TRIGGER:-PT1H",
            "DESCRIPTION:Reminder",
            "SEQUENCE:1",
        ] {
            assert!(out.contains(&want.to_string()), "missing: {want}\n{text}");
        }
        assert!(!out.iter().any(|l| l.starts_with("PRIORITY")));
        let back = parse_todos(&text).remove(0);
        assert_eq!(
            (back.title.as_str(), back.due, back.priority, back.done),
            ("Buy milk", f.due, 0, true)
        );

        // unticked again: the marks of being done go
        f.done = false;
        let again = unfold(&write_todo(Some(&text), "t1", &f, stamp()));
        assert!(again.contains(&"STATUS:NEEDS-ACTION".to_string()));
        assert!(!again
            .iter()
            .any(|l| l.starts_with("COMPLETED") || l.starts_with("PERCENT-COMPLETE")));

        // a new one
        let new = write_todo(
            None,
            "n1",
            &TaskFields {
                title: "New; task".into(),
                priority: 5,
                ..Default::default()
            },
            stamp(),
        );
        let t = parse_todos(&new).remove(0);
        assert_eq!(
            (t.uid.as_str(), t.title.as_str(), t.priority, t.done, t.due),
            ("n1", "New; task", 5, false, None)
        );
        assert!(unfold(&new).contains(&"SEQUENCE:0".to_string()));
    }

    #[test]
    fn not_a_calendar() {
        assert!(parse("<html>hello</html>", now()).is_err());
    }

    #[test]
    fn reads_a_spot_on_the_map() {
        let one = |lines: &str| {
            parse(&wrap(&format!("BEGIN:VEVENT\r\nUID:1\r\nSUMMARY:X\r\nDTSTART:20261114T120000\r\n{lines}END:VEVENT\r\n")), now()).unwrap().events.remove(0).place
        };
        assert_eq!(
            one("LOCATION:Cafe\r\nGEO:52.52;13.405\r\n"),
            Place::of("Cafe", Some((52.52, 13.405)))
        );
        // Apple's line alone, folded as Apple writes it
        assert_eq!(
            one("LOCATION:Apple Park\r\nX-APPLE-STRUCTURED-LOCATION;VALUE=URI;X-APPLE-RADIUS=70;X-TITLE=\"Apple Park\":geo:37.3349,-122.0\r\n 0902\r\n"),
            Place::of("Apple Park", Some((37.3349, -122.00902)))
        );
        // GEO wins over the others
        assert_eq!(one("GEO:1;2\r\nX-APPLE-STRUCTURED-LOCATION;VALUE=URI:geo:3,4\r\nCOORDINATES:geo:5,6\r\n"), Place::of("", Some((1.0, 2.0))));
        assert_eq!(
            one("COORDINATES:geo:5,6\r\n"),
            Place::of("", Some((5.0, 6.0)))
        );
        // a spot out of range is no spot
        assert_eq!(
            one("LOCATION:Nowhere\r\nGEO:100;0\r\n"),
            Place::named("Nowhere")
        );
        assert_eq!(one(""), None);
    }

    #[test]
    fn writes_a_spot_on_the_map() {
        let f = EventFields {
            summary: "Lunch".into(),
            start: at(2026, 11, 14, 12, 0),
            end: at(2026, 11, 14, 13, 0),
            location: "Café \"Zum Ochsen\", Berlin".into(),
            geo: Some((52.52, 13.405)),
            ..Default::default()
        };
        let text = write_event(None, "p1", &f, stamp());
        let lines = unfold(&text);
        assert!(
            lines.contains(&"LOCATION:Café \"Zum Ochsen\"\\, Berlin".to_string()),
            "{text}"
        );
        assert!(lines.contains(&"GEO:52.52;13.405".to_string()), "{text}");
        assert!(lines.contains(&"X-APPLE-STRUCTURED-LOCATION;VALUE=URI;X-TITLE=\"Café 'Zum Ochsen', Berlin\":geo:52.52,13.405".to_string()), "{text}");
        // and read back the same
        assert_eq!(read_event(&text).unwrap().1, f);
        let feed = parse(&text, now()).unwrap();
        assert_eq!(
            feed.events[0].place,
            Place::of("Café \"Zum Ochsen\", Berlin", Some((52.52, 13.405)))
        );
    }

    #[test]
    fn a_new_place_drops_the_old_spot() {
        let theirs = wrap("BEGIN:VEVENT\r\nUID:s\r\nDTSTAMP:20260101T000000Z\r\nSUMMARY:Meet\r\nDTSTART:20261114T120000\r\nDTEND:20261114T130000\r\nLOCATION:Apple Park\r\nGEO:37.3349;-122.0090\r\nX-APPLE-STRUCTURED-LOCATION;VALUE=URI;X-APPLE-RADIUS=70;X-ADDRESS=\"1 Apple Park Way\";X-TITLE=\"Apple Park\":geo:37.3349,-122.009\r\nCOORDINATES:geo:37.3349,-122.009\r\nEND:VEVENT\r\n");
        let (_, mut f) = read_event(&theirs).unwrap();
        // unchanged: Apple's own line stays with all its parameters
        let same = unfold(&write_event(Some(&theirs), "s", &f, stamp())).join("\n");
        assert!(
            same.contains("X-APPLE-RADIUS=70;X-ADDRESS=\"1 Apple Park Way\""),
            "{same}"
        );
        assert!(
            same.contains("COORDINATES:geo:37.3349,-122.009")
                && same.contains("GEO:37.3349;-122.0090"),
            "{same}"
        );
        // a new spot: the lines say the new one, the old address goes
        f.geo = Some((37.33, -122.03));
        let moved = unfold(&write_event(Some(&theirs), "s", &f, stamp())).join("\n");
        assert!(
            moved.contains("GEO:37.33;-122.03")
                && !moved.contains("X-ADDRESS")
                && !moved.contains("COORDINATES"),
            "{moved}"
        );
        // a new name with no spot: every spot goes
        f.location = "Cafe".into();
        f.geo = None;
        let text = write_event(Some(&theirs), "s", &f, stamp());
        assert!(text.contains("LOCATION:Cafe"), "{text}");
        for gone in [
            "GEO",
            "X-APPLE-STRUCTURED-LOCATION",
            "COORDINATES",
            "37.3349",
        ] {
            assert!(!text.contains(gone), "kept {gone}: {text}");
        }
        assert_eq!(
            parse(&text, now()).unwrap().events[0].place,
            Place::named("Cafe")
        );
        // no place at all
        f.location.clear();
        assert!(!write_event(Some(&theirs), "s", &f, stamp()).contains("LOCATION"));
    }

    #[test]
    fn tasks_keep_a_place() {
        let f = TaskFields {
            title: "Pick up parcel".into(),
            location: "Post office".into(),
            geo: Some((51.5, -0.12)),
            ..Default::default()
        };
        let text = write_todo(None, "t9", &f, stamp());
        let t = parse_todos(&text).remove(0);
        assert_eq!(t.place, Some(Place::of("Post office", Some((51.5, -0.12)))));
        // the place moved and lost its spot
        let g = TaskFields {
            location: "Home".into(),
            geo: None,
            ..f
        };
        let again = write_todo(Some(&text), "t9", &g, stamp());
        assert!(
            !again.contains("GEO") && !again.contains("X-APPLE-STRUCTURED-LOCATION"),
            "{again}"
        );
        assert_eq!(
            parse_todos(&again).remove(0).place,
            Some(Place::named("Home"))
        );
        // a task with no place says so: the one here is cleared
        assert_eq!(
            parse_todos(&write_todo(
                None,
                "t0",
                &TaskFields {
                    title: "x".into(),
                    ..Default::default()
                },
                stamp()
            ))
            .remove(0)
            .place,
            Some(None)
        );
    }
}
