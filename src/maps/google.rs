//! Google Maps, for those who give the app an API key of their own:
//! places from Places Autocomplete (New).
//!
//! What Google's terms ask, and how it is kept:
//! - what Google knows of a place is shown on no other map, and where the
//!   key is billed in the European Economic Area beside no map at all. So
//!   the places found are a list, and one opens on Google Maps by its id;
//! - a place's id may be kept for good, so it is; its latitude and
//!   longitude may not, so they are not even asked for;
//! - "Google Maps" stands with the places found.
//!
//! The key is kept in the keyring and goes into the question only as it
//! is sent, so it is never part of what is kept in memory as a question.

use std::sync::RwLock;

use serde_json::{json, Value};

use super::osm::{unanswered, Answer, Ask, Found, Kind};

/// The name the key is kept under in the keyring.
pub const SECRET: &str = "maps:google";
/// Results a search brings back; Autocomplete gives at most five.
const LIMIT: usize = 5;
/// What Google asks to be shown with its places, as it is written.
pub const ATTRIBUTION: &str = "Google Maps";

static KEY: RwLock<Option<String>> = RwLock::new(None);

/// The API key, once it has been read from the keyring or given.
pub fn key() -> Option<String> {
    KEY.read().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Puts the key in use, or none.
pub fn set_key(key: Option<String>) {
    let key = key.map(|k| k.trim().to_string()).filter(|k| !k.is_empty());
    *KEY.write().unwrap_or_else(|e| e.into_inner()) = key;
}

/// Reads the key from the keyring, off the window's thread.
pub fn load_key(allow_file: bool) {
    crate::worker::spawn("maps-key", move || {
        if let Ok(k) = crate::secrets::get(SECRET, allow_file) {
            set_key(Some(k));
        }
    });
}

/// Keeps `key` in the keyring and puts it in use; an empty one is
/// forgotten. Says how keeping it went, off the window's thread.
pub fn save_key(
    key: String,
    allow_file: bool,
    done: impl FnOnce(Result<(), String>) + Send + 'static,
) {
    let key = key.trim().to_string();
    set_key(Some(key.clone()));
    crate::worker::spawn("maps-key", move || {
        if key.is_empty() {
            crate::secrets::delete(SECRET);
            done(Ok(()));
        } else {
            done(crate::secrets::set(SECRET, &key, allow_file));
        }
    });
}

/// The person's language and country, as Google takes them: "en-GB" and
/// "GB" from LANG=en_GB.UTF-8. Without a country, the language alone.
pub fn locale() -> (String, Option<String>) {
    let env = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty()))
        .unwrap_or_default();
    read_locale(&env)
}

fn read_locale(env: &str) -> (String, Option<String>) {
    let base = env.split(['.', '@']).next().unwrap_or("");
    let mut parts = base.split(['_', '-']);
    let lang = parts
        .next()
        .filter(|l| (2..=3).contains(&l.len()) && l.chars().all(|c| c.is_ascii_alphabetic()))
        .map(str::to_ascii_lowercase);
    let region = parts
        .next()
        .filter(|r| r.len() == 2 && r.chars().all(|c| c.is_ascii_alphabetic()))
        .map(str::to_ascii_uppercase);
    match (lang, region) {
        (Some(l), Some(r)) => (format!("{l}-{r}"), Some(r)),
        (Some(l), None) if l != "c" => (l, None),
        _ => ("en".into(), None),
    }
}

/// The search for `q`.
pub fn suggest(q: &str) -> Ask {
    let (lang, region) = locale();
    let mut body = json!({ "input": q.trim(), "languageCode": lang });
    if let Some(r) = region {
        body["regionCode"] = json!(r.to_ascii_lowercase());
    }
    Ask {
        url: "https://places.googleapis.com/v1/places:autocomplete".into(),
        body: Some(body.to_string()),
        kind: Kind::Google,
    }
}

/// Asks Google; the key goes in now.
pub fn fetch(agent: &ureq::Agent, ask: &Ask) -> Answer {
    let Some(key) = key() else {
        return Answer::Failed("no Google Maps API key is set".into());
    };
    let resp = agent
        .post(&ask.url)
        .header("X-Goog-Api-Key", &key)
        .header("Content-Type", "application/json")
        .send(ask.body.as_deref().unwrap_or("{}"));
    let mut resp = match resp {
        Ok(r) => r,
        Err(e) => return unanswered(e),
    };
    let status = resp.status();
    let body = match resp
        .body_mut()
        .with_config()
        .limit(2 << 20)
        .read_to_string()
    {
        Ok(b) => b,
        Err(e) => return unanswered(e),
    };
    if !status.is_success() {
        return Answer::Failed(
            error_of(&body).unwrap_or_else(|| format!("Google answered {status}")),
        );
    }
    parse_suggestions(&body).map_or_else(Answer::Failed, Answer::Found)
}

/// What a failed answer says went wrong.
pub fn error_of(body: &str) -> Option<String> {
    let v: Value = serde_json::from_str(body).ok()?;
    v["error"]["message"].as_str().map(str::to_string)
}

/// The places in an Autocomplete answer. They have an id, and no spot.
pub fn parse_suggestions(body: &str) -> Result<Vec<Found>, String> {
    let v: Value = serde_json::from_str(body).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    // no suggestions comes as an empty answer
    for s in v["suggestions"].as_array().into_iter().flatten() {
        let p = &s["placePrediction"];
        let Some(id) = p["placeId"].as_str().filter(|i| !i.is_empty()) else {
            continue;
        };
        let main = p["structuredFormat"]["mainText"]["text"]
            .as_str()
            .map(str::trim)
            .unwrap_or("");
        let rest = p["structuredFormat"]["secondaryText"]["text"]
            .as_str()
            .map(str::trim)
            .unwrap_or("");
        let whole = p["text"]["text"].as_str().map(str::trim).unwrap_or("");
        let (name, detail) = if main.is_empty() {
            (whole.to_string(), String::new())
        } else {
            (main.to_string(), rest.to_string())
        };
        let text = if !main.is_empty() && !rest.is_empty() {
            format!("{main}, {rest}")
        } else if whole.is_empty() {
            name.clone()
        } else {
            whole.to_string()
        };
        if text.is_empty() {
            continue;
        }
        out.push(Found {
            name,
            detail,
            text,
            geo: None,
            extent: None,
            place_id: Some(id.to_string()),
        });
        if out.len() == LIMIT {
            break;
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_locale_is_written_for_google() {
        assert_eq!(
            read_locale("en_GB.UTF-8"),
            ("en-GB".into(), Some("GB".into()))
        );
        assert_eq!(
            read_locale("de_DE@euro"),
            ("de-DE".into(), Some("DE".into()))
        );
        assert_eq!(read_locale("fr"), ("fr".into(), None));
        assert_eq!(read_locale("C.UTF-8"), ("en".into(), None));
        assert_eq!(read_locale(""), ("en".into(), None));
    }

    #[test]
    fn a_search_says_what_is_typed_and_never_the_key() {
        set_key(Some("test key".into()));
        let a = suggest(" café ");
        assert_eq!(
            a.url,
            "https://places.googleapis.com/v1/places:autocomplete"
        );
        let body = a.body.unwrap();
        assert!(!body.contains("test key"));
        let b: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(b["input"], "café");
        assert!(b["languageCode"].is_string());
    }

    #[test]
    fn suggestions_read_as_one_line() {
        let body = r#"{"suggestions":[
            {"placePrediction":{"place":"places/A","placeId":"A","text":{"text":"Café Lisboa, Rua Augusta, Lisbon, Portugal"},
             "structuredFormat":{"mainText":{"text":"Café Lisboa"},"secondaryText":{"text":"Rua Augusta, Lisbon, Portugal"}}}},
            {"placePrediction":{"placeId":"B","text":{"text":"Lisbon, Portugal"}}},
            {"queryPrediction":{"text":{"text":"cafés in Lisbon"}}}
        ]}"#;
        let got = parse_suggestions(body).unwrap();
        assert_eq!(got.len(), 2);
        assert_eq!(
            (got[0].name.as_str(), got[0].detail.as_str()),
            ("Café Lisboa", "Rua Augusta, Lisbon, Portugal")
        );
        assert_eq!(got[0].text, "Café Lisboa, Rua Augusta, Lisbon, Portugal");
        assert_eq!((got[0].geo, got[0].place_id.as_deref()), (None, Some("A")));
        assert_eq!(got[1].text, "Lisbon, Portugal");
        assert_eq!(parse_suggestions("{}").unwrap(), vec![]);
        assert!(parse_suggestions("nope").is_err());
    }

    #[test]
    fn failures_say_what_went_wrong() {
        assert_eq!(error_of(r#"{"error":{"code":403,"message":"API key not valid.","status":"PERMISSION_DENIED"}}"#).as_deref(), Some("API key not valid."));
        assert_eq!(error_of("<html>"), None);
    }
}
