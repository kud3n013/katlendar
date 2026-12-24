//! The properties of a note: the YAML between the two `---` lines at its
//! start.
//!
//! Only what Obsidian itself writes is read: one name a line, with a value,
//! a list in brackets, or a list of `- ` lines under it. A change replaces
//! that one value or line in the text; nothing is written anew, so
//! comments, order and quotes stay. Where a property is written in a way
//! not known here, the change is refused rather than guessed.

use std::ops::Range;

#[derive(Clone, Debug, PartialEq, Eq)]
enum Shape {
    /// `name: value`, or nothing after the name
    Scalar,
    /// `name: [a, b]`
    Brackets,
    /// `- a` lines under the name
    Lines,
    /// written over several lines, or nested: read as nothing
    Other,
}

#[derive(Clone, Debug)]
struct Entry {
    name: String,
    /// all its lines, with their line ends
    lines: Range<usize>,
    /// its value on the line of its name, without a comment
    value: Range<usize>,
    /// where each item of a list is
    items: Vec<Range<usize>>,
    /// the whole line of each item, for a list of lines
    item_lines: Vec<Range<usize>>,
    shape: Shape,
}

/// A note split into its properties and its body.
#[derive(Clone, Debug)]
pub struct Props<'a> {
    text: &'a str,
    entries: Vec<Entry>,
    /// where the closing `---` is; None for a note without properties
    close: Option<usize>,
    /// where the body starts
    pub body: usize,
    /// JSON, which Obsidian also takes: nothing is read or written
    json: bool,
}

/// Why a property could not be changed: it is written in a way not known
/// here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unwritable;

const BOM: &str = "\u{feff}";

/// The lines of a text from `at` on, each with its line end.
fn lines(text: &str, at: usize) -> impl Iterator<Item = Range<usize>> + '_ {
    let mut from = at;
    text[at..].split_inclusive('\n').map(move |l| {
        let r = from..from + l.len();
        from = r.end;
        r
    })
}

fn is_rule(line: &str) -> bool {
    line.trim_end() == "---"
}

/// Where the value in `text[r]` is, without spaces and a comment after it.
fn value_range(text: &str, r: Range<usize>) -> Range<usize> {
    let s = &text[r.clone()];
    let start = r.start + (s.len() - s.trim_start().len());
    let s = text[start..r.end].trim_end();
    let end = match s.chars().next() {
        Some(q @ ('"' | '\'')) => {
            let mut skip = false;
            let mut end = s.len();
            for (i, c) in s.char_indices().skip(1) {
                if skip {
                    skip = false;
                } else if c == '\\' && q == '"' {
                    skip = true;
                } else if c == q {
                    if q == '\'' && s[i + 1..].starts_with('\'') {
                        skip = true;
                        continue;
                    }
                    end = i + 1;
                    break;
                }
            }
            end
        }
        Some('#') => 0,
        _ => s.find(" #").map_or(s.len(), |i| s[..i].trim_end().len()),
    };
    start..start + end
}

/// The word a YAML value stands for.
fn plain(v: &str) -> String {
    let v = v.trim();
    if let Some(s) = v.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
        let mut out = String::new();
        let mut chars = s.chars();
        while let Some(c) = chars.next() {
            match (c, c == '\\') {
                (_, true) => match chars.next() {
                    Some('n') => out.push('\n'),
                    Some('t') => out.push('\t'),
                    Some(c) => out.push(c),
                    None => {}
                },
                (c, _) => out.push(c),
            }
        }
        return out;
    }
    if let Some(s) = v.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')) {
        return s.replace("''", "'");
    }
    if matches!(v, "null" | "~") {
        return String::new();
    }
    v.to_string()
}

/// `word` as a YAML value: as it is when it can only be read as itself.
fn quoted(word: &str, always: bool) -> String {
    let first = word.chars().next();
    let safe = !always
        && word == word.trim()
        && first.is_some_and(|c| c.is_alphanumeric() || "/_(".contains(c))
        && !word.contains(": ")
        && !word.contains(" #")
        && !word.ends_with(':')
        && !word.contains(['\n', '\r', '\t', '"', '[', ']', '{', '}', ','])
        && !matches!(
            word.to_lowercase().as_str(),
            "true" | "false" | "yes" | "no" | "on" | "off" | "null"
        )
        // a title such as 2027 or 1e3 would become a number, 10:30 a time
        && !(word.contains(|c: char| c.is_ascii_digit())
            && word
                .chars()
                .all(|c| c.is_ascii_hexdigit() || ".:-+xoXO_".contains(c)));
    if safe {
        return word.to_string();
    }
    let mut out = String::from("\"");
    for c in word.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => {}
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The items of `[a, "b, c"]`, whose brackets are in `r`.
fn bracket_items(text: &str, r: Range<usize>) -> Option<Vec<Range<usize>>> {
    let inner = r.start + 1..r.end - 1;
    let mut out = vec![];
    let (mut from, mut quote) = (inner.start, None);
    let push = |from: usize, to: usize, out: &mut Vec<Range<usize>>| {
        let s = &text[from..to];
        let start = from + (s.len() - s.trim_start().len());
        let end = start + s.trim().len();
        if end > start {
            out.push(start..end);
        }
    };
    for (i, c) in text[inner.clone()].char_indices() {
        let i = inner.start + i;
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, '[' | ']' | '{' | '}') => return None,
            (None, ',') => {
                push(from, i, &mut out);
                from = i + 1;
            }
            _ => {}
        }
    }
    push(from, inner.end, &mut out);
    quote.is_none().then_some(out)
}

impl<'a> Props<'a> {
    pub fn of(text: &'a str) -> Props<'a> {
        let start = if text.starts_with(BOM) { BOM.len() } else { 0 };
        let none = Props {
            text,
            entries: vec![],
            close: None,
            body: start,
            json: false,
        };
        let mut all = lines(text, start);
        if !all.next().is_some_and(|l| is_rule(&text[l])) {
            return none;
        }
        let mut inside: Vec<Range<usize>> = vec![];
        let mut close = None;
        for l in all {
            if is_rule(&text[l.clone()]) {
                close = Some(l);
                break;
            }
            inside.push(l);
        }
        let Some(close) = close else { return none };
        let mut p = Props {
            text,
            entries: vec![],
            close: Some(close.start),
            body: close.end,
            json: false,
        };
        for l in inside {
            let line = &text[l.clone()];
            let t = line.trim();
            if p.entries.is_empty() && t.starts_with('{') {
                p.json = true;
                return p;
            }
            if t.is_empty() || t.starts_with('#') {
                continue;
            }
            let item = t == "-" || t.starts_with("- ");
            if line.starts_with([' ', '\t']) || item {
                // belongs to the property above
                let Some(e) = p.entries.last_mut() else {
                    continue;
                };
                e.lines.end = l.end;
                let list = e.value.is_empty() && matches!(e.shape, Shape::Scalar | Shape::Lines);
                if list && item {
                    let at = l.start + line.find('-').unwrap_or(0) + 1;
                    let v = value_range(text, at..l.end);
                    e.shape = Shape::Lines;
                    e.items.push(v);
                    e.item_lines.push(l);
                } else {
                    e.shape = Shape::Other;
                }
                continue;
            }
            // `name: value` or `name:`
            let colon = line.match_indices(':').map(|(i, _)| i).find(|i| {
                line[i + 1..].starts_with([' ', '\t', '\r', '\n']) || i + 1 == line.len()
            });
            let Some(colon) = colon else {
                continue;
            };
            let value = value_range(text, l.start + colon + 1..l.end);
            let v = &text[value.clone()];
            let (mut shape, mut items) = (Shape::Scalar, vec![]);
            if v.starts_with('[') {
                shape = Shape::Other;
                if v.len() > 1 && v.ends_with(']') {
                    if let Some(i) = bracket_items(text, value.clone()) {
                        (shape, items) = (Shape::Brackets, i);
                    }
                }
            } else if v.starts_with(['|', '>', '{', '&', '*', '!']) {
                shape = Shape::Other;
            }
            p.entries.push(Entry {
                name: plain(&line[..colon]),
                lines: l,
                value,
                items,
                item_lines: vec![],
                shape,
            });
        }
        p
    }

    fn entry(&self, name: &str) -> Option<&Entry> {
        self.entries
            .iter()
            .find(|e| e.name.eq_ignore_ascii_case(name))
    }

    /// The line end the properties use.
    fn eol(&self) -> &'static str {
        let first = self.text.split_inclusive('\n').next().unwrap_or("");
        if first.ends_with("\r\n") {
            "\r\n"
        } else {
            "\n"
        }
    }

    pub fn has(&self, name: &str) -> bool {
        self.entry(name).is_some()
    }

    /// The property's one value; None when it has none, or a list.
    pub fn get(&self, name: &str) -> Option<String> {
        let e = self.entry(name).filter(|e| e.shape == Shape::Scalar)?;
        Some(plain(&self.text[e.value.clone()])).filter(|v| !v.is_empty())
    }

    /// The property's values; one alone, or several between commas, count
    /// as a list too.
    pub fn list(&self, name: &str) -> Vec<String> {
        let Some(e) = self.entry(name) else {
            return vec![];
        };
        match e.shape {
            Shape::Other => vec![],
            Shape::Scalar => self
                .get(name)
                .map(|v| {
                    v.split(',')
                        .map(|x| x.trim().to_string())
                        .filter(|x| !x.is_empty())
                        .collect()
                })
                .unwrap_or_default(),
            _ => e
                .items
                .iter()
                .map(|r| plain(&self.text[r.clone()]))
                .filter(|v| !v.is_empty())
                .collect(),
        }
    }

    /// The property, if it can be changed; an error when it is written in
    /// a way not known here, or twice.
    fn writable(&self, name: &str) -> Result<Option<&Entry>, Unwritable> {
        let mut of_name = self
            .entries
            .iter()
            .filter(|e| e.name.eq_ignore_ascii_case(name));
        let first = of_name.next();
        if self.json || of_name.next().is_some() || first.is_some_and(|e| e.shape == Shape::Other) {
            return Err(Unwritable);
        }
        Ok(first)
    }

    fn splice(&self, r: Range<usize>, with: &str) -> String {
        format!("{}{with}{}", &self.text[..r.start], &self.text[r.end..])
    }

    /// The note with `line` as a new last property.
    fn with_line(&self, line: &str) -> String {
        let eol = self.eol();
        let line = line.replace('\n', eol);
        match self.close {
            Some(at) => self.splice(at..at, &format!("{line}{eol}")),
            None => self.splice(
                self.body..self.body,
                &format!("---{eol}{line}{eol}---{eol}"),
            ),
        }
    }

    /// The note with one property set to a word, or taken away.
    pub fn set(&self, name: &str, value: Option<&str>) -> Result<String, Unwritable> {
        self.write(name, value, true)
    }

    /// The same for a value that is no text, such as a date, a number or
    /// `true`: it goes in without quotes unless there were some.
    pub fn set_raw(&self, name: &str, value: &str) -> Result<String, Unwritable> {
        self.write(name, Some(value), false)
    }

    fn write(&self, name: &str, value: Option<&str>, text: bool) -> Result<String, Unwritable> {
        let e = self.writable(name)?;
        let Some(v) = value else {
            return Ok(match e {
                Some(e) => self.splice(e.lines.clone(), ""),
                None => self.text.to_string(),
            });
        };
        let word = |always: bool| {
            if text || always {
                quoted(v, always)
            } else {
                v.to_string()
            }
        };
        match e {
            None => Ok(self.with_line(&format!("{name}: {}", word(false)))),
            Some(e) if e.shape != Shape::Scalar => Err(Unwritable),
            Some(e) => {
                let old = &self.text[e.value.clone()];
                if plain(old) == v && !old.is_empty() {
                    return Ok(self.text.to_string());
                }
                let word = word(old.starts_with(['"', '\'']));
                if old.is_empty() {
                    // right after the colon, before a comment
                    let line = &self.text[e.lines.clone()];
                    let colon = e.lines.start + line.find(':').ok_or(Unwritable)? + 1;
                    return Ok(self.splice(colon..colon, &format!(" {word}")));
                }
                Ok(self.splice(e.value.clone(), &word))
            }
        }
    }

    /// Adds a word to a list, in the form the list has.
    pub fn add_item(&self, name: &str, item: &str) -> Result<String, Unwritable> {
        let word = quoted(item, false);
        let Some(e) = self.writable(name)? else {
            return Ok(self.with_line(&format!("{name}:\n  - {word}")));
        };
        if self.list(name).iter().any(|i| i == item) {
            return Ok(self.text.to_string());
        }
        Ok(match e.shape {
            Shape::Lines => {
                let last = e.item_lines.last().ok_or(Unwritable)?;
                let line = &self.text[last.clone()];
                let lead = &line[..line.find('-').ok_or(Unwritable)?];
                self.splice(last.end..last.end, &format!("{lead}- {word}{}", self.eol()))
            }
            Shape::Brackets => match e.items.last() {
                Some(l) => self.splice(l.end..l.end, &format!(", {word}")),
                None => self.splice(e.value.clone(), &format!("[{word}]")),
            },
            _ if e.value.is_empty() => self.splice(
                e.lines.end..e.lines.end,
                &format!("  - {word}{}", self.eol()),
            ),
            _ => {
                let old = &self.text[e.value.clone()];
                if old.starts_with(['"', '\'']) {
                    return Err(Unwritable);
                }
                self.splice(e.value.end..e.value.end, &format!(", {word}"))
            }
        })
    }

    /// Takes a word out of a list; the list itself stays.
    pub fn remove_item(&self, name: &str, item: &str) -> Result<String, Unwritable> {
        let Some(e) = self.writable(name)? else {
            return Ok(self.text.to_string());
        };
        let at = e
            .items
            .iter()
            .position(|r| plain(&self.text[r.clone()]) == item);
        Ok(match (&e.shape, at) {
            (Shape::Lines, Some(i)) => self.splice(e.item_lines[i].clone(), ""),
            (Shape::Brackets, Some(i)) => {
                // with the comma after it, or before it for the last one
                let r = match (e.items.get(i + 1), i) {
                    (Some(next), _) => e.items[i].start..next.start,
                    (None, 0) => e.items[i].clone(),
                    (None, _) => e.items[i - 1].end..e.items[i].end,
                };
                self.splice(r, "")
            }
            (Shape::Scalar, _) => {
                let left: Vec<String> = self.list(name).into_iter().filter(|v| v != item).collect();
                if left.len() == self.list(name).len() {
                    return Ok(self.text.to_string());
                }
                let mut r = e.value.clone();
                if left.is_empty() {
                    // nor the space after the colon
                    r.start = self.text[..r.start].trim_end_matches(' ').len();
                }
                self.splice(r, &left.join(", "))
            }
            _ => self.text.to_string(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOTE: &str = "---\n# mine\ntags:\n  - task\n  - home\ntitle: \"Call: Anna\" # keep\ndue: 2027-01-15\nstatus: in-progress\naliases: [a, \"b, c\"]\nempty:\nprojects:\n  - \"[[Q1]]\"\nnested:\n  x: 1\n---\n\nBody\n---\n";

    #[test]
    fn reads_what_obsidian_writes() {
        let p = Props::of(NOTE);
        assert_eq!(p.list("tags"), ["task", "home"]);
        assert_eq!(p.get("title").as_deref(), Some("Call: Anna"));
        assert_eq!(p.get("due").as_deref(), Some("2027-01-15"));
        assert_eq!(p.list("aliases"), ["a", "b, c"]);
        assert_eq!(p.get("empty"), None);
        assert!(p.has("empty"));
        assert_eq!(p.list("projects"), ["[[Q1]]"]);
        assert_eq!(&NOTE[p.body..], "\nBody\n---\n");
        assert_eq!(Props::of("---\ntags: a, b\n---\n").list("tags"), ["a", "b"]);
    }

    #[test]
    fn a_note_without_properties() {
        for t in ["Text\n", "---\nno end\n", "", " ---\na: b\n---\n"] {
            let p = Props::of(t);
            assert_eq!((p.body, p.list("a").len()), (0, 0), "{t}");
        }
        assert_eq!(
            Props::of("\u{feff}Text").set("due", Some("soon")).unwrap(),
            "\u{feff}---\ndue: soon\n---\nText"
        );
    }

    #[test]
    fn a_change_touches_one_value() {
        let p = Props::of(NOTE);
        assert_eq!(
            p.set_raw("due", "2027-02-01").unwrap(),
            NOTE.replace("2027-01-15", "2027-02-01")
        );
        assert_eq!(
            p.set("title", Some("Say \"hi\"")).unwrap(),
            NOTE.replace("\"Call: Anna\"", "\"Say \\\"hi\\\"\"")
        );
        assert_eq!(
            p.set("due", None).unwrap(),
            NOTE.replace("due: 2027-01-15\n", "")
        );
        assert_eq!(
            p.set_raw("empty", "3").unwrap(),
            NOTE.replace("empty:", "empty: 3")
        );
        assert_eq!(
            p.set("priority", Some("high")).unwrap(),
            NOTE.replacen("  x: 1\n---", "  x: 1\npriority: high\n---", 1)
        );
        assert_eq!(p.set("nested", Some("x")), Err(Unwritable));
        assert_eq!(p.set("tags", Some("x")), Err(Unwritable));
    }

    #[test]
    fn lists_keep_their_form() {
        let p = Props::of(NOTE);
        assert_eq!(
            p.add_item("tags", "new").unwrap(),
            NOTE.replace("  - home\n", "  - home\n  - new\n")
        );
        assert_eq!(
            p.remove_item("tags", "task").unwrap(),
            NOTE.replace("  - task\n", "")
        );
        assert_eq!(
            p.add_item("aliases", "d").unwrap(),
            NOTE.replace("c\"]", "c\", d]")
        );
        assert_eq!(
            p.remove_item("aliases", "b, c").unwrap(),
            NOTE.replace(", \"b, c\"", "")
        );
        assert_eq!(
            p.remove_item("aliases", "a").unwrap(),
            NOTE.replace("a, \"b", "\"b")
        );
        assert_eq!(
            p.add_item("empty", "x").unwrap(),
            NOTE.replace("empty:\n", "empty:\n  - x\n")
        );
        assert_eq!(
            Props::of("---\r\ntags: a, b\r\n---\r\n")
                .add_item("more", "x")
                .unwrap(),
            "---\r\ntags: a, b\r\nmore:\r\n  - x\r\n---\r\n"
        );
        assert_eq!(
            Props::of("---\ntags: a, b\n---\n")
                .remove_item("tags", "a")
                .unwrap(),
            "---\ntags: b\n---\n"
        );
    }

    #[test]
    fn json_and_doubled_names_are_left_alone() {
        let j = "---\n{ \"due\": \"2027-01-15\" }\n---\n";
        assert_eq!(Props::of(j).set("due", None), Err(Unwritable));
        let twice = "---\ndue: a\ndue: b\n---\n";
        assert_eq!(Props::of(twice).set("due", Some("c")), Err(Unwritable));
    }

    #[test]
    fn words_that_yaml_would_misread_are_quoted() {
        for (w, y) in [
            ("Call Anna", "Call Anna"),
            ("2027", "\"2027\""),
            ("yes", "\"yes\""),
            ("a: b", "\"a: b\""),
            ("#tag", "\"#tag\""),
            ("[[Link]]", "\"[[Link]]\""),
            ("", "\"\""),
        ] {
            assert_eq!(quoted(w, false), y);
            assert_eq!(plain(y), w);
        }
    }
}
