//! Where an event or task happens: the text people read, and the spot
//! on a map when one is known.

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

/// Google lets the spot of a place it found be kept this many days; its
/// id may be kept for good, and the spot asked for again by it.
pub const GOOGLE_GEO_DAYS: i64 = 30;

#[derive(Clone, Serialize, Deserialize, Default, Debug, PartialEq)]
pub struct Place {
    /// what is shown, and sent as the event's location
    pub text: String,
    /// latitude and longitude in degrees, when known
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub geo: Option<(f64, f64)>,
    /// Google's id for the place, when it was found on Google Maps
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub google_id: Option<String>,
    /// the day the spot came from Google, which lets it be kept a while
    /// only; such a spot stays here and is not sent to calendar servers
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub geo_from_google: Option<NaiveDate>,
}

impl Place {
    /// A place with only a text; None when the text is empty.
    pub fn named(text: &str) -> Option<Place> {
        let text = text.trim();
        (!text.is_empty()).then(|| Place {
            text: text.to_string(),
            ..Default::default()
        })
    }
    /// A place from what a server sent; None when it sent nothing.
    pub fn of(text: &str, geo: Option<(f64, f64)>) -> Option<Place> {
        let text = text.trim();
        (!text.is_empty() || geo.is_some()).then(|| Place {
            text: text.to_string(),
            geo,
            ..Default::default()
        })
    }

    /// The spot calendar servers are told: not one that came from Google,
    /// which may only be kept here, and for a while.
    pub fn shared_geo(&self) -> Option<(f64, f64)> {
        self.geo.filter(|_| self.geo_from_google.is_none())
    }

    /// Lets go of a spot from Google once it has been kept as long as
    /// Google allows; the place keeps its id, so the spot can be asked
    /// for again. Whether anything changed.
    pub fn expire(&mut self, today: NaiveDate) -> bool {
        match self.geo_from_google {
            Some(from) if (today - from).num_days() >= GOOGLE_GEO_DAYS => {
                self.geo = None;
                self.geo_from_google = None;
                true
            }
            _ => false,
        }
    }
}

/// The place a server sent for one kept here. A server is not told a
/// spot from Google, so when it sends the same words back with no spot,
/// the place here, with its spot and id, stays.
pub fn from_server(ours: Option<Place>, theirs: Option<Place>) -> Option<Place> {
    match (&ours, &theirs) {
        (Some(o), Some(t))
            if t.geo.is_none()
                && o.text.trim() == t.text.trim()
                && (o.google_id.is_some() || o.geo_from_google.is_some()) =>
        {
            ours
        }
        _ => theirs,
    }
}

/// Which service finds places and draws the map.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug, Default)]
pub enum MapProvider {
    /// OpenStreetMap's map, and Photon's search; no account needed
    #[default]
    OpenStreetMap,
    /// Google's, with the person's own API key
    Google,
}

impl MapProvider {
    pub fn name(self) -> &'static str {
        match self {
            MapProvider::OpenStreetMap => "OpenStreetMap",
            MapProvider::Google => "Google Maps",
        }
    }
}

/// The maps one calendar's places use, in place of the app's own. None
/// follows the app's choice on the Maps page.
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Debug, Default)]
#[serde(default)]
pub struct CalMap {
    pub calendar: u64,
    pub provider: Option<MapProvider>,
    pub open_in: Option<OpenIn>,
}

impl super::Data {
    /// The maps a calendar starts out with: Google's for a calendar of a
    /// Google account, since its people use Google Maps already; else the
    /// app's own.
    pub fn cal_map_start(&self, cal: u64) -> CalMap {
        let google = self
            .calendar(cal)
            .and_then(|c| c.account)
            .is_some_and(|a| self.accounts.iter().any(|x| x.id == a && x.google));
        match google {
            true => CalMap {
                calendar: cal,
                provider: Some(MapProvider::Google),
                open_in: Some(OpenIn::Google),
            },
            false => CalMap {
                calendar: cal,
                ..Default::default()
            },
        }
    }

    /// The maps a calendar's places use, as set or as it starts out.
    pub fn cal_map(&self, cal: u64) -> CalMap {
        self.prefs
            .calendar_maps
            .iter()
            .find(|m| m.calendar == cal)
            .copied()
            .unwrap_or_else(|| self.cal_map_start(cal))
    }

    /// Keeps a calendar's maps; one the same as it starts out with need
    /// not be kept.
    pub fn set_cal_map(&mut self, m: CalMap) {
        let start = self.cal_map_start(m.calendar);
        let maps = &mut self.prefs.calendar_maps;
        maps.retain(|x| x.calendar != m.calendar);
        if m != start {
            maps.push(m);
        }
    }

    /// Where the places of calendar `cal` are found and their maps come from.
    pub fn map_provider_of(&self, cal: u64) -> MapProvider {
        self.cal_map(cal)
            .provider
            .unwrap_or(self.prefs.map_provider)
    }

    /// The map "Open in" shows the places of calendar `cal` on.
    pub fn open_in_of(&self, cal: u64) -> OpenIn {
        self.cal_map(cal)
            .open_in
            .unwrap_or(self.prefs.open_places_in)
    }
}

/// The text of a place, empty for none.
pub fn place_text(p: &Option<Place>) -> &str {
    p.as_ref().map(|p| p.text.as_str()).unwrap_or("")
}

/// Sets the text of a place as typed; it is kept as typed, so a space
/// being typed stays. A new text drops the spot on the map, which
/// belonged to the old one; an empty text drops the place.
pub fn set_place_text(p: &mut Option<Place>, text: &str) {
    if text.trim().is_empty() {
        *p = None;
    } else if let Some(old) = p.as_mut().filter(|o| o.text.trim() == text.trim()) {
        old.text = text.to_string();
    } else {
        *p = Some(Place {
            text: text.to_string(),
            ..Default::default()
        });
    }
}

/// Where "Open in" takes a place.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug)]
pub enum OpenIn {
    OpenStreetMap,
    Google,
    Apple,
    /// a `geo:` link, for the map app this computer has
    MapApp,
}

impl Default for OpenIn {
    /// Apple Maps on a Mac, which has it; OpenStreetMap elsewhere, which
    /// asks for no account.
    fn default() -> Self {
        if cfg!(target_os = "macos") {
            OpenIn::Apple
        } else {
            OpenIn::OpenStreetMap
        }
    }
}

impl OpenIn {
    /// The targets this system can open: a map app by `geo:` link only
    /// where the desktop hands such links to one.
    pub fn all() -> Vec<OpenIn> {
        let mut v = vec![OpenIn::OpenStreetMap, OpenIn::Google, OpenIn::Apple];
        if cfg!(not(any(windows, target_os = "macos"))) {
            v.push(OpenIn::MapApp);
        }
        v
    }
    pub fn name(self) -> &'static str {
        match self {
            OpenIn::OpenStreetMap => "OpenStreetMap",
            OpenIn::Google => "Google Maps",
            OpenIn::Apple => "Apple Maps",
            OpenIn::MapApp => crate::strings::tr("Map app"),
        }
    }
    /// The link that shows `p` there: its spot when known, else a search
    /// for its text. None for a place with neither.
    pub fn link(self, p: &Place) -> Option<String> {
        let enc = crate::sync::oauth::url_encode;
        let text = p.text.trim();
        let geo = p.geo.map(|(lat, lon)| (geo_number(lat), geo_number(lon)));
        if text.is_empty() && geo.is_none() {
            return None;
        }
        Some(match (self, geo) {
            (OpenIn::OpenStreetMap, Some((lat, lon))) => {
                format!("https://www.openstreetmap.org/?mlat={lat}&mlon={lon}#map=17/{lat}/{lon}")
            }
            (OpenIn::OpenStreetMap, None) => {
                format!("https://www.openstreetmap.org/search?query={}", enc(text))
            }
            // Google's own id finds the very place, the spot or not
            (OpenIn::Google, _) if p.google_id.is_some() => {
                let query = if text.is_empty() {
                    p.geo
                        .map(|(a, b)| format!("{},{}", geo_number(a), geo_number(b)))
                        .unwrap_or_default()
                } else {
                    text.to_string()
                };
                format!(
                    "https://www.google.com/maps/search/?api=1&query={}&query_place_id={}",
                    enc(&query),
                    enc(p.google_id.as_deref().unwrap_or(""))
                )
            }
            (OpenIn::Google, Some((lat, lon))) => {
                format!("https://www.google.com/maps/search/?api=1&query={lat}%2C{lon}")
            }
            (OpenIn::Google, None) => format!(
                "https://www.google.com/maps/search/?api=1&query={}",
                enc(text)
            ),
            // the text names the pin
            (OpenIn::Apple, Some((lat, lon))) => {
                let name = if text.is_empty() {
                    format!("{lat},{lon}")
                } else {
                    text.to_string()
                };
                format!("https://maps.apple.com/?ll={lat},{lon}&q={}", enc(&name))
            }
            (OpenIn::Apple, None) => format!("https://maps.apple.com/?q={}", enc(text)),
            (OpenIn::MapApp, Some((lat, lon))) => format!("geo:{lat},{lon}"),
            // the search form map apps take, from Android's
            (OpenIn::MapApp, None) => format!("geo:0,0?q={}", enc(text)),
        })
    }
}

/// A latitude and longitude in range.
fn in_range(lat: f64, lon: f64) -> Option<(f64, f64)> {
    ((-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lon)).then_some((lat, lon))
}

/// The value of an iCalendar GEO line, "lat;lon".
pub fn parse_geo(value: &str) -> Option<(f64, f64)> {
    let (a, b) = value.trim().split_once(';')?;
    in_range(a.trim().parse().ok()?, b.trim().parse().ok()?)
}

/// A geo URI (RFC 5870), "geo:lat,lon[,alt][;u=…]".
pub fn parse_geo_uri(value: &str) -> Option<(f64, f64)> {
    let v = value.trim();
    let rest = v
        .get(..4)
        .filter(|p| p.eq_ignore_ascii_case("geo:"))
        .map(|_| &v[4..])?;
    let coords = rest.split(';').next()?;
    let mut parts = coords.split(',');
    let lat = parts.next()?.trim().parse().ok()?;
    let lon = parts.next()?.trim().parse().ok()?;
    in_range(lat, lon)
}

/// Writes coordinates the way GEO and geo URIs take them: six decimals,
/// about ten centimetres, with no trailing zeros.
pub fn geo_number(x: f64) -> String {
    let s = format!("{x:.6}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" {
        "0".into()
    } else {
        s.to_string()
    }
}

/// Older versions kept the place as a first line "Where: …" in the
/// notes. Takes it out: the place, and the notes without it.
pub fn split_where(notes: &str) -> (Option<Place>, String) {
    let mut lines = notes.splitn(2, '\n');
    let first = lines.next().unwrap_or("");
    match first.trim_end_matches('\r').strip_prefix("Where: ") {
        Some(p) => (Place::named(p), lines.next().unwrap_or("").to_string()),
        None => (None, notes.to_string()),
    }
}

/// Two spots that write the same at six decimals.
pub fn same_geo(a: Option<(f64, f64)>, b: Option<(f64, f64)>) -> bool {
    match (a, b) {
        (Some((a1, a2)), Some((b1, b2))) => {
            geo_number(a1) == geo_number(b1) && geo_number(a2) == geo_number(b2)
        }
        (None, None) => true,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_coordinates() {
        assert_eq!(
            parse_geo("37.386013;-122.082932"),
            Some((37.386013, -122.082932))
        );
        assert_eq!(parse_geo(" 1 ; 2 "), Some((1.0, 2.0)));
        assert_eq!(parse_geo("91;0"), None, "out of range");
        assert_eq!(parse_geo("1,2"), None);
        assert_eq!(
            parse_geo_uri("geo:48.2010,16.3695,183;u=40"),
            Some((48.201, 16.3695))
        );
        assert_eq!(parse_geo_uri("GEO:-33.9,151.2"), Some((-33.9, 151.2)));
        assert_eq!(parse_geo_uri("geo:1;2"), None);
        assert_eq!(parse_geo_uri("http://x"), None);
        assert_eq!(parse_geo_uri("geo:1,181"), None);
    }

    #[test]
    fn writes_coordinates() {
        assert_eq!(geo_number(52.52), "52.52");
        assert_eq!(geo_number(13.0), "13");
        assert_eq!(geo_number(-0.0000001), "0");
        assert_eq!(geo_number(1.23456789), "1.234568");
        assert!(same_geo(Some((1.0000001, 2.0)), Some((1.0, 2.0))));
        assert!(!same_geo(Some((1.00001, 2.0)), Some((1.0, 2.0))));
        assert!(!same_geo(None, Some((1.0, 2.0))));
    }

    #[test]
    fn where_lines() {
        assert_eq!(
            split_where("Where: Room 4\nBring notes"),
            (Place::named("Room 4"), "Bring notes".to_string())
        );
        assert_eq!(
            split_where("Where: Room 4"),
            (Place::named("Room 4"), String::new())
        );
        assert_eq!(
            split_where("Notes\nWhere: later"),
            (None, "Notes\nWhere: later".to_string())
        );
        assert_eq!(split_where(""), (None, String::new()));
    }

    #[test]
    fn open_in_links() {
        let spot = Place {
            text: "Café Lisboa, Rua 1".into(),
            geo: Some((38.7, -9.140000)),
            ..Default::default()
        };
        let words = Place::named("Café Lisboa, Rua 1").unwrap();
        let links = |p: &Place| {
            [
                OpenIn::OpenStreetMap,
                OpenIn::Google,
                OpenIn::Apple,
                OpenIn::MapApp,
            ]
            .map(|o| o.link(p).unwrap())
        };
        assert_eq!(
            links(&spot),
            [
                "https://www.openstreetmap.org/?mlat=38.7&mlon=-9.14#map=17/38.7/-9.14",
                "https://www.google.com/maps/search/?api=1&query=38.7%2C-9.14",
                "https://maps.apple.com/?ll=38.7,-9.14&q=Caf%C3%A9%20Lisboa%2C%20Rua%201",
                "geo:38.7,-9.14",
            ]
        );
        assert_eq!(
            links(&words),
            [
                "https://www.openstreetmap.org/search?query=Caf%C3%A9%20Lisboa%2C%20Rua%201",
                "https://www.google.com/maps/search/?api=1&query=Caf%C3%A9%20Lisboa%2C%20Rua%201",
                "https://maps.apple.com/?q=Caf%C3%A9%20Lisboa%2C%20Rua%201",
                "geo:0,0?q=Caf%C3%A9%20Lisboa%2C%20Rua%201",
            ]
        );
        // a spot with no name still has a pin; nothing at all has no link
        assert_eq!(
            OpenIn::Apple
                .link(&Place {
                    text: " ".into(),
                    geo: Some((1.0, 2.0)),
                    ..Default::default()
                })
                .as_deref(),
            Some("https://maps.apple.com/?ll=1,2&q=1%2C2")
        );
        assert_eq!(OpenIn::Google.link(&Place::default()), None);
        // what is typed is sent whole: signs can't end the link early
        assert!(OpenIn::Google
            .link(&Place::named("A&B #2?x=1").unwrap())
            .unwrap()
            .ends_with("query=A%26B%20%232%3Fx%3D1"));
    }

    #[test]
    fn typing_keeps_the_spot_only_for_the_same_place() {
        let mut p = Place::of("Cafe", Some((1.0, 2.0)));
        set_place_text(&mut p, "Cafe ");
        assert_eq!(
            p,
            Some(Place {
                text: "Cafe ".into(),
                geo: Some((1.0, 2.0)),
                ..Default::default()
            })
        );
        set_place_text(&mut p, "Cafe B");
        assert_eq!(
            p,
            Some(Place {
                text: "Cafe B".into(),
                geo: None,
                ..Default::default()
            })
        );
        set_place_text(&mut p, "  ");
        assert_eq!(p, None);
        assert_eq!(
            Place::of("", Some((1.0, 2.0))),
            Some(Place {
                text: String::new(),
                geo: Some((1.0, 2.0)),
                ..Default::default()
            })
        );
        assert_eq!(Place::of(" ", None), None);
    }

    fn two_calendars() -> crate::model::Data {
        use crate::model::{Account, Calendar};
        let mut d = crate::model::Data::sample(NaiveDate::from_ymd_opt(2026, 11, 18).unwrap());
        d.accounts = vec![
            Account {
                id: 7,
                google: true,
                ..Default::default()
            },
            Account {
                id: 8,
                ..Default::default()
            },
        ];
        d.calendars = vec![
            Calendar {
                id: 1,
                account: Some(7),
                ..Default::default()
            },
            Calendar {
                id: 2,
                account: Some(8),
                ..Default::default()
            },
        ];
        d.prefs = Default::default();
        d.prefs.map_provider = MapProvider::OpenStreetMap;
        d.prefs.open_places_in = OpenIn::Apple;
        d
    }

    #[test]
    fn a_google_calendar_starts_out_on_google_maps() {
        let d = two_calendars();
        assert_eq!(
            (d.map_provider_of(1), d.open_in_of(1)),
            (MapProvider::Google, OpenIn::Google)
        );
        assert_eq!(
            (d.map_provider_of(2), d.open_in_of(2)),
            (MapProvider::OpenStreetMap, OpenIn::Apple),
            "others follow the app"
        );
        assert!(d.prefs.calendar_maps.is_empty(), "nothing is kept for that");
    }

    #[test]
    fn a_calendars_maps_are_kept_only_when_they_differ() {
        let mut d = two_calendars();
        d.set_cal_map(CalMap {
            calendar: 1,
            provider: None,
            open_in: Some(OpenIn::Google),
        });
        assert_eq!(
            (d.map_provider_of(1), d.open_in_of(1)),
            (MapProvider::OpenStreetMap, OpenIn::Google),
            "back to the app's provider"
        );
        d.set_cal_map(CalMap {
            calendar: 2,
            provider: Some(MapProvider::Google),
            open_in: None,
        });
        assert_eq!(d.prefs.calendar_maps.len(), 2);
        d.set_cal_map(d.cal_map_start(1));
        d.set_cal_map(CalMap {
            calendar: 2,
            ..Default::default()
        });
        assert!(d.prefs.calendar_maps.is_empty(), "back to how they started");
        d.prefs.open_places_in = OpenIn::OpenStreetMap;
        assert_eq!(
            d.open_in_of(2),
            OpenIn::OpenStreetMap,
            "a calendar left alone follows a later change"
        );
    }

    fn google_place(from: NaiveDate) -> Place {
        Place {
            text: "Café Lisboa, Rua 1".into(),
            geo: Some((38.7, -9.14)),
            google_id: Some("ChIJ1&2".into()),
            geo_from_google: Some(from),
        }
    }

    #[test]
    fn a_google_place_opens_by_its_id() {
        let d = NaiveDate::from_ymd_opt(2026, 11, 1).unwrap();
        let p = google_place(d);
        assert_eq!(OpenIn::Google.link(&p).unwrap(), "https://www.google.com/maps/search/?api=1&query=Caf%C3%A9%20Lisboa%2C%20Rua%201&query_place_id=ChIJ1%262");
        // the other maps go by the spot
        assert_eq!(OpenIn::MapApp.link(&p).unwrap(), "geo:38.7,-9.14");
    }

    #[test]
    fn a_spot_from_google_is_kept_thirty_days_and_never_shared() {
        let d = NaiveDate::from_ymd_opt(2026, 11, 1).unwrap();
        let mut p = google_place(d);
        assert_eq!(p.shared_geo(), None, "servers are not told it");
        assert!(!p.expire(d + chrono::Duration::days(29)));
        assert_eq!(p.geo, Some((38.7, -9.14)));
        assert!(p.expire(d + chrono::Duration::days(30)));
        assert_eq!(
            (p.geo, p.geo_from_google, p.google_id.as_deref()),
            (None, None, Some("ChIJ1&2")),
            "the id stays"
        );
        assert!(!p.expire(d + chrono::Duration::days(90)));
        // a spot of one's own is shared and kept
        let mut own = Place::of("Home", Some((1.0, 2.0))).unwrap();
        assert_eq!(own.shared_geo(), Some((1.0, 2.0)));
        assert!(!own.expire(d + chrono::Duration::days(900)));
    }

    #[test]
    fn a_server_sending_the_words_back_keeps_the_google_place() {
        let d = NaiveDate::from_ymd_opt(2026, 11, 1).unwrap();
        let ours = Some(google_place(d));
        assert_eq!(
            from_server(ours.clone(), Place::named("Café Lisboa, Rua 1 ")),
            ours
        );
        // changed on the server: theirs wins
        assert_eq!(
            from_server(ours.clone(), Place::named("Elsewhere")),
            Place::named("Elsewhere")
        );
        assert_eq!(
            from_server(
                ours.clone(),
                Place::of("Café Lisboa, Rua 1", Some((1.0, 2.0)))
            ),
            Place::of("Café Lisboa, Rua 1", Some((1.0, 2.0)))
        );
        assert_eq!(from_server(ours, None), None);
        // a place of one's own is the server's
        assert_eq!(
            from_server(Place::of("Home", Some((1.0, 2.0))), Place::named("Home")),
            Place::named("Home")
        );
    }
}
