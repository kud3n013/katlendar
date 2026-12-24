//! The tasks of one note, and which of them are the ones known before.

use super::line::{self, Kind, TaskLine};
use super::props::Props;
use crate::ics::{FeedTask, TaskExtra};
use crate::model::{VaultLines, VaultOptions};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::ops::Range;

/// Where a task stands in the vault, and which text it was. Kept as the
/// task's version (`Task::etag`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Place {
    pub path: String,
    /// the note itself is the task
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub note: bool,
    /// which of the note's tasks with this very line it is, and of how many
    #[serde(default)]
    pub nth: usize,
    #[serde(default)]
    pub of: usize,
    /// a fingerprint of its text, for deleting it: the text itself is gone
    /// from here by then
    pub sum: String,
}

impl Place {
    pub fn read(etag: Option<&str>) -> Option<Place> {
        serde_json::from_str(etag?).ok()
    }
    pub fn write(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }
}

/// A task found in a note.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub place: Place,
    /// its line and the lines that belong to it, or the whole note
    pub raw: String,
    /// bytes it takes up in the note
    pub range: Range<usize>,
}

/// A task as it was last known: what the pull compares with.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Known {
    pub uid: String,
    pub etag: String,
    pub raw: String,
}

pub fn sum(text: &str) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(text.as_bytes())
        .iter()
        .take(8)
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn bare(line: &str) -> &str {
    line.trim_end_matches(['\n', '\r'])
}

/// The first line of a task's text.
pub fn head(raw: &str) -> &str {
    bare(raw.split_inclusive('\n').next().unwrap_or(""))
}

/// Which lines of a text are code or a comment, where no task is.
fn hidden_lines(text: &str) -> impl Iterator<Item = (&str, bool)> {
    let mut fence: Option<(char, usize)> = None;
    let mut comment = false;
    text.split_inclusive('\n').map(move |l| {
        let t = l[line::quote_len(l)..].trim();
        // a fence may stand in a list item, after its marker or box
        let run = |c: char| t.chars().take_while(|x| *x == c).count();
        if let Some((c, n)) = fence {
            if run(c) >= n && t.chars().all(|x| x == c) {
                fence = None;
            }
            return (l, true);
        }
        if comment {
            comment = t.matches("%%").count() % 2 == 0;
            return (l, true);
        }
        for c in ['`', '~'] {
            if run(c) >= 3 && !(c == '`' && t[run(c)..].contains('`')) {
                fence = Some((c, run(c)));
                return (l, true);
            }
        }
        if t.matches("%%").count() % 2 == 1 {
            comment = true;
        }
        (l, false)
    })
}

/// Whether a note is a task: tagged in its properties, or in its text. A
/// tag on a checkbox line is that line's own.
pub fn note_is_task(text: &str, p: &Props, tag: &str) -> bool {
    let strip = |t: &String| line::is_tag(t.trim_start_matches('#'), tag);
    p.list("tags").iter().any(strip)
        || p.list("tag").iter().any(strip)
        || hidden_lines(&text[p.body..]).any(|(l, hidden)| {
            !hidden
                && line::parse(bare(l)).is_none()
                && line::tags_in(l).any(|t| line::is_tag(t, tag))
        })
}

/// The tasks in a note, as `opts` says to read them.
pub fn tasks_of(rel: &str, text: &str, opts: &VaultOptions) -> Vec<Found> {
    let p = Props::of(text);
    if opts.notes && note_is_task(text, &p, &opts.tag) {
        return vec![Found {
            place: Place {
                path: rel.to_string(),
                note: true,
                sum: sum(text),
                ..Default::default()
            },
            raw: text.to_string(),
            range: 0..text.len(),
        }];
    }
    if opts.lines == VaultLines::Off {
        return vec![];
    }
    let mut out: Vec<Found> = vec![];
    // the task the lines that follow may belong to: how far it is
    // indented, how deep in quotes it stands, and where it ends so far
    let mut open: Option<(usize, usize, Range<usize>)> = None;
    let mut push = |r: Range<usize>| {
        out.push(Found {
            place: Place {
                path: rel.to_string(),
                sum: sum(&text[r.clone()]),
                ..Default::default()
            },
            raw: text[r.clone()].to_string(),
            range: r,
        })
    };
    let quotes = |l: &str| l[..line::quote_len(l)].matches('>').count();
    let mut at = p.body;
    for (l, hidden) in hidden_lines(&text[p.body..]) {
        let r = at..at + l.len();
        at = r.end;
        let s = bare(l);
        let blank = s[line::quote_len(s)..].trim().is_empty();
        if let Some((indent, quote, range)) = &mut open {
            if blank {
                continue; // belongs to it if an indented line follows
            }
            if line::indent(s) > *indent && quotes(s) == *quote {
                range.end = r.end;
                continue;
            }
            push(range.clone());
            open = None;
        }
        if hidden || blank {
            continue;
        }
        let Some(t) = line::parse(s) else { continue };
        if t.title().is_empty() || (opts.lines == VaultLines::Tagged && !t.has_tag(&opts.tag)) {
            continue;
        }
        open = Some((line::indent(s), quotes(s), r));
    }
    if let Some((_, _, range)) = open {
        push(range);
    }
    // tasks with the very same line are told apart by their order
    let mut count: HashMap<String, usize> = HashMap::new();
    for f in &mut out {
        let n = count.entry(head(&f.raw).to_string()).or_default();
        f.place.nth = *n;
        *n += 1;
    }
    for f in &mut out {
        f.place.of = count[head(&f.raw)];
    }
    out
}

/// The lines under a task's own, without the indent they all share.
#[derive(Clone, Debug, PartialEq)]
pub struct Under<'a> {
    /// quote marks and indent in front of each line
    pub lead: String,
    pub lines: Vec<&'a str>,
}

pub fn under(raw: &str) -> Under<'_> {
    let quote = line::quote_len(head(raw));
    let strip = |l: &'_ str| -> usize {
        // a line of the same quote, however it is spaced
        if quote == 0 {
            0
        } else {
            line::quote_len(l)
        }
    };
    let rest: Vec<&str> = raw.split_inclusive('\n').skip(1).map(bare).collect();
    let mut lead: Option<&str> = None;
    for l in rest.iter().filter(|l| !l[strip(l)..].trim().is_empty()) {
        let ws = &l[..l.len() - l[strip(l)..].trim_start_matches([' ', '\t']).len()];
        lead = Some(match lead {
            None => ws,
            Some(x) => {
                let n = x
                    .bytes()
                    .zip(ws.bytes())
                    .take_while(|(a, b)| a == b)
                    .count();
                &x[..n]
            }
        });
    }
    let lead = lead.unwrap_or("").to_string();
    let lines = rest
        .into_iter()
        .map(|l| l.strip_prefix(lead.as_str()).unwrap_or(""))
        .collect();
    Under { lead, lines }
}

/// The lines of a note's body between the blank ones around it.
pub fn body_lines(text: &str) -> (Vec<&str>, Range<usize>) {
    let all: Vec<&str> = text.split_inclusive('\n').map(bare).collect();
    let used = |l: &&str| !l.trim().is_empty();
    let start = all.iter().position(|l| used(&l)).unwrap_or(all.len());
    let end = all.iter().rposition(|l| used(&l)).map_or(start, |i| i + 1);
    (all, start..end)
}

/// Words a note's `status` has when nothing is left to do.
const FINISHED: [&str; 7] = [
    "done",
    "completed",
    "complete",
    "finished",
    "closed",
    "cancelled",
    "canceled",
];

/// What a task says, in the fields Katlendar has.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fields {
    pub title: String,
    pub notes: String,
    pub done: bool,
    pub due: Option<NaiveDate>,
    pub earliest: Option<NaiveDate>,
    pub priority: u8,
    pub tags: Vec<String>,
    /// None where the task has no way to say it, as on a line
    pub minutes: Option<Option<i64>>,
}

/// The day a property names, with or without a time after it.
pub fn day_of(v: Option<String>) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(v?.trim().get(..10)?, "%Y-%m-%d").ok()
}

pub fn file_title(rel: &str) -> &str {
    let name = rel.rsplit('/').next().unwrap_or(rel);
    &name[..name.len().saturating_sub(3)]
}

/// The property that says whether a note is done: `status`, or a tick
/// named `done` or `completed`.
pub fn done_name(p: &Props) -> &'static str {
    let tick = |n: &str| {
        p.get(n)
            .is_some_and(|v| matches!(v.to_lowercase().as_str(), "true" | "false"))
    };
    if p.has("status") {
        "status"
    } else if tick("done") {
        "done"
    } else if tick("completed") {
        "completed"
    } else {
        "status"
    }
}

pub fn fields(path: &str, note: bool, raw: &str, opts: &VaultOptions) -> Fields {
    let own = |t: &str| !line::is_tag(t, &opts.tag) || t.contains('/');
    if note {
        let p = Props::of(raw);
        let done = p
            .get(done_name(&p))
            .map(|v| v.to_lowercase())
            .is_some_and(|v| v == "true" || FINISHED.contains(&v.as_str()));
        let priority = match p.get("priority").map(|v| v.to_lowercase()).as_deref() {
            Some("highest" | "urgent") => 1,
            Some("high") => 2,
            Some("normal" | "medium") => 5,
            Some("low") => 7,
            Some("lowest") => 9,
            _ => 0,
        };
        let (lines, r) = body_lines(&raw[p.body..]);
        return Fields {
            title: p
                .get("title")
                .unwrap_or_else(|| file_title(path).to_string()),
            notes: lines[r].join("\n"),
            done,
            due: day_of(p.get("due")),
            earliest: day_of(p.get("scheduled")),
            priority,
            tags: p
                .list("tags")
                .iter()
                .map(|t| t.trim_start_matches('#').to_string())
                .filter(|t| own(t))
                .collect(),
            minutes: Some(
                p.get("timeEstimate")
                    .and_then(|v| v.parse().ok())
                    .filter(|m| *m > 0),
            ),
        };
    }
    let Some(t) = line::parse(head(raw)) else {
        return Fields::default();
    };
    Fields {
        title: t.title().to_string(),
        notes: under(raw).lines.join("\n"),
        done: t.done(),
        due: t.date(Kind::Due),
        earliest: t.date(t.earliest_kind()),
        priority: t.priority(),
        tags: t
            .tags()
            .into_iter()
            .filter(|t| own(t))
            .map(str::to_string)
            .collect(),
        minutes: None,
    }
}

/// A task as the pull hands it on.
pub fn feed(uid: &str, f: &Found, opts: &VaultOptions) -> FeedTask {
    let x = fields(&f.place.path, f.place.note, &f.raw, opts);
    FeedTask {
        uid: uid.to_string(),
        title: x.title,
        notes: x.notes,
        // a note keeps no place in a settled way: the one here stays
        place: None,
        due: x.due,
        priority: x.priority,
        done: x.done,
        href: Some(uid.to_string()),
        etag: Some(f.place.write()),
        raw: Some(f.raw.clone()),
        extra: Some(TaskExtra {
            tags: x.tags,
            parent: None,
            duration_min: x.minutes,
            earliest: Some(x.earliest),
        }),
    }
}

/// How alike two titles are, from 0 to 1: the pairs of letters they share.
fn alike(a: &str, b: &str) -> f32 {
    let pairs = |s: &str| {
        let c: Vec<char> = s.to_lowercase().chars().collect();
        let mut m: HashMap<(char, char), usize> = HashMap::new();
        for w in c.windows(2) {
            *m.entry((w[0], w[1])).or_default() += 1;
        }
        m
    };
    let (a, b) = (pairs(a), pairs(b));
    let n: usize = a.values().sum::<usize>() + b.values().sum::<usize>();
    if n == 0 {
        return 0.0;
    }
    let both: usize = a
        .iter()
        .map(|(k, v)| (*v).min(b.get(k).copied().unwrap_or(0)))
        .sum();
    2.0 * both as f32 / n as f32
}

/// How alike two titles must be to count as one that was edited.
const ALIKE: f32 = 0.5;

/// Finds for each task known before the one it is now. Nothing is written
/// into the notes to tell tasks apart, so this goes by what they say, from
/// the surest sign to the weakest. A wrong guess hangs the blocks planned
/// here on another task; it never changes a note.
pub fn recognise(known: &[(Place, String)], found: &[Found]) -> Vec<Option<usize>> {
    let mut m = Match {
        of: vec![None; known.len()],
        taken: vec![false; found.len()],
    };
    let kl: Vec<Option<TaskLine>> = known
        .iter()
        .map(|(p, raw)| (!p.note).then(|| line::parse(head(raw))).flatten())
        .collect();
    let fl: Vec<Option<TaskLine>> = found
        .iter()
        .map(|f| (!f.place.note).then(|| line::parse(head(&f.raw))).flatten())
        .collect();
    let paths: HashSet<&str> = found.iter().map(|f| f.place.path.as_str()).collect();
    let was: HashSet<&str> = known.iter().map(|(p, _)| p.path.as_str()).collect();

    // a note that is a task is its file; one moved or renamed is the file
    // with the same text
    m.by(
        known.iter().map(|(p, _)| p.note.then_some(p.path.as_str())),
        found
            .iter()
            .map(|f| f.place.note.then_some(f.place.path.as_str())),
        false,
    );
    m.by(
        known.iter().map(|(p, raw)| p.note.then_some(raw.as_str())),
        found.iter().map(|f| f.place.note.then_some(f.raw.as_str())),
        true,
    );
    m.by(
        known
            .iter()
            .map(|(p, _)| p.note.then(|| file_title(&p.path))),
        found
            .iter()
            .map(|f| f.place.note.then(|| file_title(&f.place.path))),
        true,
    );

    // a name the line has of its own
    fn own_name<'a>(t: &Option<TaskLine<'a>>) -> Option<(bool, &'a str)> {
        let t = t.as_ref()?;
        t.value(Kind::Id)
            .map(|v| (true, v))
            .or_else(|| t.value(Kind::Block).map(|v| (false, v)))
    }
    m.by(kl.iter().map(own_name), fl.iter().map(own_name), true);

    // a renamed file: a new one that holds most of its lines
    let mut moved: HashMap<&str, &str> = HashMap::new();
    let mut heads: HashMap<&str, HashSet<&str>> = HashMap::new();
    for f in found.iter().filter(|f| !f.place.note) {
        if !was.contains(f.place.path.as_str()) {
            heads
                .entry(f.place.path.as_str())
                .or_default()
                .insert(head(&f.raw));
        }
    }
    if !heads.is_empty() {
        let mut old: HashMap<&str, HashSet<&str>> = HashMap::new();
        for (p, raw) in known.iter().filter(|(p, _)| !p.note) {
            if !paths.contains(p.path.as_str()) {
                old.entry(p.path.as_str()).or_default().insert(head(raw));
            }
        }
        for (from, lines) in &old {
            let best = heads
                .iter()
                .map(|(to, l)| (l.intersection(lines).count(), *to))
                .max();
            if let Some((n, to)) = best.filter(|(n, _)| n * 2 >= lines.len()) {
                if n > 0 {
                    moved.insert(from, to);
                }
            }
        }
    }
    let at = |p: &'_ Place| -> String {
        moved
            .get(p.path.as_str())
            .map_or_else(|| p.path.clone(), |t| t.to_string())
    };
    let kp: Vec<String> = known.iter().map(|(p, _)| at(p)).collect();

    // in the same file: the same line, then the same title
    m.by(
        known
            .iter()
            .enumerate()
            .map(|(i, (p, raw))| (!p.note).then(|| (kp[i].as_str(), head(raw)))),
        found
            .iter()
            .map(|f| (!f.place.note).then(|| (f.place.path.as_str(), head(&f.raw)))),
        false,
    );
    m.by(
        kl.iter()
            .enumerate()
            .map(|(i, t)| t.as_ref().map(|t| (kp[i].as_str(), t.title()))),
        fl.iter()
            .zip(found)
            .map(|(t, f)| t.as_ref().map(|t| (f.place.path.as_str(), t.title()))),
        false,
    );
    // moved to another file: the same line, if there is only one of it
    let full = |t: &Option<TaskLine>, raw: &str| t.as_ref().map(|_| head(raw).trim().to_string());
    m.by(
        kl.iter().zip(known).map(|(t, (_, raw))| full(t, raw)),
        fl.iter().zip(found).map(|(t, f)| full(t, &f.raw)),
        true,
    );
    // edited in place: the most alike title among what is left of the file
    let mut left: HashMap<&str, (Vec<usize>, Vec<usize>)> = HashMap::new();
    for (i, t) in kl.iter().enumerate() {
        if t.is_some() && m.of[i].is_none() {
            left.entry(kp[i].as_str()).or_default().0.push(i);
        }
    }
    for (j, t) in fl.iter().enumerate() {
        if t.is_some() && !m.taken[j] {
            if let Some(l) = left.get_mut(found[j].place.path.as_str()) {
                l.1.push(j);
            }
        }
    }
    for (old, new) in left.values() {
        if old.len() * new.len() > 100_000 {
            continue;
        }
        let mut pairs: Vec<(f32, usize, usize)> = vec![];
        for &i in old {
            for &j in new {
                if let (Some(a), Some(b)) = (&kl[i], &fl[j]) {
                    let s = alike(a.title(), b.title());
                    if s >= ALIKE {
                        pairs.push((s, i, j));
                    }
                }
            }
        }
        pairs.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        for (_, i, j) in pairs {
            m.pair(i, j);
        }
    }
    // edited and moved to another file: the same title, only once
    m.by(
        kl.iter().map(|t| t.as_ref().map(TaskLine::title)),
        fl.iter().map(|t| t.as_ref().map(TaskLine::title)),
        true,
    );
    m.of
}

struct Match {
    of: Vec<Option<usize>>,
    taken: Vec<bool>,
}

impl Match {
    fn pair(&mut self, i: usize, j: usize) {
        if self.of[i].is_none() && !self.taken[j] {
            self.of[i] = Some(j);
            self.taken[j] = true;
        }
    }
    /// Pairs what has the same key and is not paired yet, in the order it
    /// stands; with `once`, only where the key is there once on each side.
    fn by<K: std::hash::Hash + Eq>(
        &mut self,
        known: impl Iterator<Item = Option<K>>,
        found: impl Iterator<Item = Option<K>>,
        once: bool,
    ) {
        let mut at: HashMap<K, (Vec<usize>, Vec<usize>)> = HashMap::new();
        for (i, k) in known.enumerate() {
            if let Some(k) = k.filter(|_| self.of[i].is_none()) {
                at.entry(k).or_default().0.push(i);
            }
        }
        if at.is_empty() {
            return;
        }
        for (j, k) in found.enumerate() {
            if let Some(l) = k.filter(|_| !self.taken[j]).and_then(|k| at.get_mut(&k)) {
                l.1.push(j);
            }
        }
        for (old, new) in at.into_values() {
            if once && (old.len() != 1 || new.len() != 1) {
                continue;
            }
            for (i, j) in old.into_iter().zip(new) {
                self.pair(i, j);
            }
        }
    }
}

/// How a new line under a task is indented in this note: as its first
/// indented list line is, else by a tab, which is Obsidian's own default.
pub fn indent_unit(text: &str) -> String {
    text.lines()
        .find_map(|l| {
            let t = l.trim_start_matches([' ', '\t']);
            let ws = &l[..l.len() - t.len()];
            (!ws.is_empty() && t.starts_with(['-', '*', '+'])).then(|| {
                if ws.starts_with('\t') {
                    "\t".to_string()
                } else {
                    ws.to_string()
                }
            })
        })
        .unwrap_or_else(|| "\t".into())
}

/// Notes written here, whose lists are indented by spaces, with `unit` for
/// each step, as the note they go into has it. Notes with code are left as
/// they are.
pub fn reindent(notes: &str, unit: &str) -> String {
    let spaces = |l: &str| l.len() - l.trim_start_matches(' ').len();
    let step = notes
        .lines()
        .filter(|l| l.trim_start().starts_with(['-', '*', '+']))
        .map(spaces)
        .filter(|n| *n > 0)
        .min();
    let code = ["```", "~~~"].iter().any(|f| notes.contains(f));
    match step.filter(|_| !code) {
        None => notes.to_string(),
        Some(step) => notes
            .lines()
            .map(|l| {
                let steps = spaces(l) / step;
                format!("{}{}", unit.repeat(steps), &l[steps * step..])
            })
            .collect::<Vec<_>>()
            .join("\n"),
    }
}

/// A name a file can have on every system, for a title.
pub fn file_name(title: &str) -> String {
    let clean: String = title
        .chars()
        .map(|c| {
            if c.is_control() || "\\/:*?\"<>|#^[]".contains(c) {
                ' '
            } else {
                c
            }
        })
        .collect();
    let clean = clean.split_whitespace().collect::<Vec<_>>().join(" ");
    let clean: String = clean.trim_matches('.').chars().take(120).collect();
    let clean = clean.trim();
    // names Windows keeps for itself
    let taken = ["con", "prn", "aux", "nul", "com1", "lpt1"];
    if clean.is_empty() || taken.contains(&clean.to_lowercase().as_str()) {
        return format!("Task {clean}").trim().to_string();
    }
    clean.to_string()
}
