//! One task line of a Markdown note, as the Tasks plugin for Obsidian
//! writes it: `- [ ] #task Call Anna ⏫ 📅 2027-01-15 ^id`.
//!
//! A line is never written anew from what was read. Each change replaces,
//! adds or removes one part of it, so whatever Katlendar does not know
//! stays as it was. The formats are described in
//! `docs/research/obsidian-vaults.md`.

use chrono::NaiveDate;

/// What a mark at the end of a task line says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Due,
    Start,
    Scheduled,
    Created,
    Done,
    Cancelled,
    Priority,
    Repeat,
    OnCompletion,
    Id,
    DependsOn,
    /// `#tag`; its value has no `#`
    Tag,
    /// Obsidian's own name for the line, `^abc123`
    Block,
}

/// The signs of the emoji format; the first of a kind is the one written.
const SIGNS: [(Kind, &str); 13] = [
    (Kind::Due, "📅"),
    (Kind::Due, "📆"),
    (Kind::Due, "🗓"),
    (Kind::Start, "🛫"),
    (Kind::Scheduled, "⏳"),
    (Kind::Scheduled, "⌛"),
    (Kind::Created, "➕"),
    (Kind::Done, "✅"),
    (Kind::Cancelled, "❌"),
    (Kind::Repeat, "🔁"),
    (Kind::OnCompletion, "🏁"),
    (Kind::Id, "🆔"),
    (Kind::DependsOn, "⛔"),
];

/// The names of the Dataview format.
const FIELDS: [(Kind, &str); 11] = [
    (Kind::Due, "due"),
    (Kind::Start, "start"),
    (Kind::Scheduled, "scheduled"),
    (Kind::Created, "created"),
    (Kind::Done, "completion"),
    (Kind::Cancelled, "cancelled"),
    (Kind::Priority, "priority"),
    (Kind::Repeat, "repeat"),
    (Kind::OnCompletion, "onCompletion"),
    (Kind::Id, "id"),
    (Kind::DependsOn, "dependsOn"),
];

/// Priorities as both formats name them, with the number they stand for
/// here: 1 highest, 9 lowest.
const PRIORITIES: [(&str, &str, u8); 5] = [
    ("🔺", "highest", 1),
    ("⏫", "high", 2),
    ("🔼", "medium", 5),
    ("🔽", "low", 7),
    ("⏬", "lowest", 9),
];

/// An emoji may be followed by this invisible sign.
const VARIATION: char = '\u{fe0f}';

/// High, medium, low or none: what the priorities here are shown as.
pub fn band(priority: u8) -> u8 {
    match priority {
        0 => 0,
        1..=3 => 1,
        4..=5 => 2,
        _ => 3,
    }
}

/// A part of the line that says one thing about the task.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mark {
    pub kind: Kind,
    /// bytes of the whole mark in the line
    pub start: usize,
    pub end: usize,
    /// bytes of its value alone; for a priority's emoji the emoji itself
    pub value: (usize, usize),
    /// written `[name:: value]`
    pub field: bool,
}

/// A task line taken apart. Positions are bytes in the line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskLine<'a> {
    pub text: &'a str,
    /// where the character inside the box is
    pub box_at: usize,
    pub status: char,
    /// what the task is called, without marks and without the tags at its
    /// start and end
    pub title: (usize, usize),
    /// marks and tags, in the order they stand
    pub marks: Vec<Mark>,
}

/// How far the quote marks (`> `) in front of a line reach.
pub fn quote_len(line: &str) -> usize {
    let mut end = 0;
    for (i, c) in line.char_indices() {
        match c {
            '>' => end = i + 1,
            ' ' | '\t' => {}
            _ => break,
        }
    }
    if end > 0 && line[end..].starts_with(' ') {
        end += 1;
    }
    end
}

/// How far a line is indented after its quote marks, in columns; a tab
/// goes on to the next multiple of four, as in Markdown.
pub fn indent(line: &str) -> usize {
    let mut cols = 0;
    for c in line[quote_len(line)..].chars() {
        match c {
            ' ' => cols += 1,
            '\t' => cols += 4 - cols % 4,
            _ => break,
        }
    }
    cols
}

/// A character that can't be part of a tag.
fn ends_tag(c: char) -> bool {
    c.is_whitespace() || "!@#$%^&*(),.?\":{}|<>".contains(c)
}

/// A tag's name, if `word` is one whole tag. One of only digits is none.
fn tag_name(word: &str) -> Option<&str> {
    let name = word.strip_prefix('#')?;
    (!name.is_empty() && !name.contains(ends_tag) && !name.chars().all(|c| c.is_ascii_digit()))
        .then_some(name)
}

/// Whether `name` can be a tag, its `#` left out.
pub fn is_name(name: &str) -> bool {
    tag_name(&format!("#{name}")) == Some(name)
}

/// The tags in a text: `#` after a space or at the start of a line.
pub fn tags_in(text: &str) -> impl Iterator<Item = &str> {
    text.split_whitespace().filter_map(|w| {
        let rest = w.strip_prefix('#')?;
        tag_name(&w[..1 + rest.find(ends_tag).unwrap_or(rest.len())])
    })
}

/// Whether `tag` is `wanted` or lies inside it (`task/home` in `task`).
/// Upper and lower case are the same.
pub fn is_tag(tag: &str, wanted: &str) -> bool {
    let (tag, wanted) = (tag.to_lowercase(), wanted.to_lowercase());
    tag.strip_prefix(&wanted)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

fn is_date(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 10
        && b.iter().enumerate().all(|(i, c)| match i {
            4 | 7 => *c == b'-',
            _ => c.is_ascii_digit(),
        })
}

fn date_of(s: &str) -> Option<NaiveDate> {
    is_date(s)
        .then(|| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok())
        .flatten()
}

/// Whether `value` is one the sign of this kind can stand in front of.
fn fits(kind: Kind, value: &str) -> bool {
    let id = |s: &str| {
        !s.is_empty()
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    };
    match kind {
        Kind::Due
        | Kind::Start
        | Kind::Scheduled
        | Kind::Created
        | Kind::Done
        | Kind::Cancelled => is_date(value),
        Kind::Repeat => {
            !value.is_empty()
                && value
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, ',' | ' ' | '!'))
        }
        Kind::OnCompletion => !value.is_empty() && value.chars().all(|c| c.is_ascii_alphabetic()),
        Kind::Id => id(value),
        Kind::DependsOn => value.split(',').all(|v| id(v.trim())),
        Kind::Priority => PRIORITIES.iter().any(|p| p.1.eq_ignore_ascii_case(value)),
        Kind::Tag | Kind::Block => false,
    }
}

/// The mark that ends `line[..end]`, looking no further back than `from`.
fn last_mark(line: &str, from: usize, end: usize) -> Option<Mark> {
    let s = &line[from..end];
    // [due:: 2027-01-15] or (due:: 2027-01-15)
    if let Some((open, close)) = [('[', ']'), ('(', ')')]
        .into_iter()
        .find(|(_, close)| s.ends_with(*close))
    {
        let at = s.rfind(open)?;
        let inside = &s[at + 1..s.len() - close.len_utf8()];
        let (name, value) = inside.split_once("::")?;
        let kind = FIELDS.iter().find(|f| f.1 == name.trim())?.0;
        if !fits(kind, value.trim()) {
            return None;
        }
        let lead = value.len() - value.trim_start().len();
        let v = from + at + 1 + name.len() + 2 + lead;
        return Some(Mark {
            kind,
            start: from + at,
            end,
            value: (v, v + value.trim().len()),
            field: true,
        });
    }
    let bare = s.strip_suffix(VARIATION).unwrap_or(s);
    if let Some(p) = PRIORITIES.iter().find(|p| bare.ends_with(p.0)) {
        let start = from + bare.len() - p.0.len();
        return Some(Mark {
            kind: Kind::Priority,
            start,
            end,
            value: (start, end),
            field: false,
        });
    }
    // the last sign, when what follows it is a value it takes
    let sign = SIGNS
        .iter()
        .filter_map(|(kind, sign)| s.rfind(sign).map(|at| (at, *kind, *sign)))
        .max_by_key(|x| x.0);
    if let Some((at, kind, sign)) = sign {
        let after = &s[at + sign.len()..];
        let after = after.strip_prefix(VARIATION).unwrap_or(after);
        let value = after.trim_start_matches(' ');
        if fits(kind, value) {
            return Some(Mark {
                kind,
                start: from + at,
                end,
                value: (end - value.len(), end),
                field: false,
            });
        }
    }
    let word = s
        .rfind(char::is_whitespace)
        .map_or(0, |i| i + s[i..].chars().next().map_or(1, char::len_utf8));
    tag_name(&s[word..]).map(|_| Mark {
        kind: Kind::Tag,
        start: from + word,
        end,
        value: (from + word + 1, end),
        field: false,
    })
}

/// The line taken apart, if it is a list item with a box. `line` comes
/// without its line end.
pub fn parse(line: &str) -> Option<TaskLine<'_>> {
    let q = quote_len(line);
    let t = line[q..].trim_start_matches([' ', '\t']);
    let rest = match t.chars().next()? {
        '-' | '*' | '+' => &t[1..],
        c if c.is_ascii_digit() => {
            let n = t.bytes().take_while(u8::is_ascii_digit).count();
            t[n..].strip_prefix(['.', ')'])?
        }
        _ => return None,
    };
    let boxed = rest.trim_start_matches([' ', '\t']);
    if boxed.len() == rest.len() {
        return None;
    }
    let inside = boxed.strip_prefix('[')?;
    let status = inside.chars().next()?;
    let after = inside[status.len_utf8()..].strip_prefix(']')?;
    // `[x](address)` and `[x]word` are links and text, not boxes
    if !after.is_empty() && !after.starts_with([' ', '\t']) {
        return None;
    }
    let box_at = line.len() - inside.len();
    let trim_end = |from: usize, end: usize| from + line[from..end].trim_end().len();
    let trim_start =
        |from: usize, end: usize| end - line[from..end].trim_start_matches([' ', '\t']).len();

    let mut start = trim_start(line.len() - after.len(), line.len());
    let mut end = trim_end(start, line.len());
    let mut marks = vec![];
    // the block id is the very last thing
    let word = line[start..end]
        .rfind([' ', '\t'])
        .map_or(start, |i| start + i + 1);
    let id = line[word..end].strip_prefix('^');
    if id.is_some_and(|i| !i.is_empty() && i.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
    {
        marks.push(Mark {
            kind: Kind::Block,
            start: word,
            end,
            value: (word + 1, end),
            field: false,
        });
        end = trim_end(start, word);
    }
    while let Some(m) = last_mark(line, start, end) {
        end = trim_end(start, m.start);
        marks.push(m);
        if end == start {
            break;
        }
    }
    marks.reverse();
    // tags in front of the title, as in `- [ ] #task Call Anna`
    let mut lead = vec![];
    while start < end {
        let word = start + line[start..end].find([' ', '\t']).unwrap_or(end - start);
        if tag_name(&line[start..word]).is_none() {
            break;
        }
        lead.push(Mark {
            kind: Kind::Tag,
            start,
            end: word,
            value: (start + 1, word),
            field: false,
        });
        start = trim_start(word, end);
    }
    lead.append(&mut marks);
    Some(TaskLine {
        text: line,
        box_at,
        status,
        title: (start, end.max(start)),
        marks: lead,
    })
}

impl<'a> TaskLine<'a> {
    pub fn title(&self) -> &'a str {
        &self.text[self.title.0..self.title.1]
    }
    /// Done or cancelled: nothing is left to do.
    pub fn done(&self) -> bool {
        matches!(self.status, 'x' | 'X' | '-')
    }
    /// Of several marks of a kind the first one counts, as in the plugin.
    pub fn mark(&self, kind: Kind) -> Option<&Mark> {
        self.marks.iter().find(|m| m.kind == kind)
    }
    pub fn value(&self, kind: Kind) -> Option<&'a str> {
        self.mark(kind).map(|m| &self.text[m.value.0..m.value.1])
    }
    pub fn date(&self, kind: Kind) -> Option<NaiveDate> {
        self.value(kind).and_then(date_of)
    }
    pub fn priority(&self) -> u8 {
        let Some(v) = self.value(Kind::Priority) else {
            return 0;
        };
        PRIORITIES
            .iter()
            .find(|p| v.starts_with(p.0) || v.eq_ignore_ascii_case(p.1))
            .map_or(0, |p| p.2)
    }
    /// The tags at the start and the end; one in the middle of the title is
    /// part of it.
    pub fn tags(&self) -> Vec<&'a str> {
        self.marks
            .iter()
            .filter(|m| m.kind == Kind::Tag)
            .map(|m| &self.text[m.value.0..m.value.1])
            .collect()
    }
    /// Whether it carries `tag`, wherever in the line.
    pub fn has_tag(&self, tag: &str) -> bool {
        self.tags().into_iter().any(|t| is_tag(t, tag))
            || tags_in(self.title()).any(|t| is_tag(t, tag))
    }
    /// The day it is not to be planned before: its start, or else the day
    /// it is scheduled for.
    pub fn earliest_kind(&self) -> Kind {
        if self.mark(Kind::Start).is_none() && self.mark(Kind::Scheduled).is_some() {
            Kind::Scheduled
        } else {
            Kind::Start
        }
    }
    /// Uses any sign or field of the Tasks plugin.
    fn has_marks(&self) -> bool {
        self.marks
            .iter()
            .any(|m| !matches!(m.kind, Kind::Tag | Kind::Block))
    }
    /// Marks go in as `[due:: …]` when the line already has such fields and
    /// no emoji.
    fn writes_fields(&self) -> bool {
        self.marks.iter().any(|m| m.field)
            && !self
                .marks
                .iter()
                .any(|m| !m.field && !matches!(m.kind, Kind::Tag | Kind::Block))
    }
}

fn splice(line: &str, start: usize, end: usize, with: &str) -> String {
    format!("{}{with}{}", &line[..start], &line[end..])
}

/// The line without one of its marks, and without the space before it.
fn without(line: &str, m: &Mark) -> String {
    let before = line[..m.start].trim_end_matches([' ', '\t']).len();
    // a tag in front of the title: the box keeps its space
    if line[..before].ends_with(']') && m.kind == Kind::Tag {
        let after = line[m.end..].trim_start_matches([' ', '\t']);
        return format!("{}{after}", &line[..m.start]);
    }
    splice(line, before, m.end, "")
}

/// Puts `mark` at the end of the line, before its block id.
fn append(line: &str, mark: &str, gap: &str) -> String {
    let at = match parse(line).and_then(|t| t.mark(Kind::Block).cloned()) {
        Some(b) => line[..b.start].trim_end().len(),
        None => line.trim_end().len(),
    };
    splice(line, at, at, &format!("{gap}{mark}"))
}

/// Sets, changes or removes the date or word of one kind.
fn set_value(line: &str, kind: Kind, value: Option<&str>) -> String {
    let Some(t) = parse(line) else {
        return line.to_string();
    };
    match (t.mark(kind), value) {
        (Some(m), Some(v)) => splice(line, m.value.0, m.value.1, v),
        // every one of its kind, or the next would count
        (Some(_), None) => remove_mark(line, kind),
        (None, None) => line.to_string(),
        (None, Some(v)) if t.writes_fields() => {
            let name = FIELDS.iter().find(|f| f.0 == kind).map_or("", |f| f.1);
            append(line, &format!("[{name}:: {v}]"), "  ")
        }
        (None, Some(v)) => {
            let sign = SIGNS.iter().find(|f| f.0 == kind).map_or("", |f| f.1);
            append(line, &format!("{sign} {v}"), " ")
        }
    }
}

/// Takes every mark of one kind off the line.
pub fn remove_mark(line: &str, kind: Kind) -> String {
    let mut out = line.to_string();
    while let Some(m) = parse(&out).and_then(|t| t.mark(kind).cloned()) {
        out = without(&out, &m);
    }
    out
}

pub fn set_date(line: &str, kind: Kind, day: Option<NaiveDate>) -> String {
    let day = day.map(|d| d.format("%Y-%m-%d").to_string());
    set_value(line, kind, day.as_deref())
}

/// Sets the priority, unless the one there is shown the same here: highest
/// and high both are "high".
pub fn set_priority(line: &str, priority: u8) -> String {
    let Some(t) = parse(line) else {
        return line.to_string();
    };
    if band(t.priority()) == band(priority) {
        return line.to_string();
    }
    let p = match band(priority) {
        0 => return set_value(line, Kind::Priority, None),
        1 => PRIORITIES[1],
        2 => PRIORITIES[2],
        _ => PRIORITIES[3],
    };
    match t.mark(Kind::Priority) {
        Some(m) => {
            let with = if m.field { p.1 } else { p.0 };
            splice(line, m.value.0, m.value.1, with)
        }
        None if t.writes_fields() => append(line, &format!("[priority:: {}]", p.1), "  "),
        None => append(line, p.0, " "),
    }
}

/// Ticks or unticks it. Where the line uses the plugin's marks, the day it
/// was done goes with the tick, as the plugin does it.
pub fn set_done(line: &str, done: bool, today: NaiveDate) -> String {
    let Some(t) = parse(line) else {
        return line.to_string();
    };
    if t.done() == done {
        return line.to_string();
    }
    let dated = t.has_marks();
    let end = t.box_at + t.status.len_utf8();
    let out = splice(line, t.box_at, end, if done { "x" } else { " " });
    if !done {
        let out = set_value(&out, Kind::Done, None);
        return set_value(&out, Kind::Cancelled, None);
    }
    if dated {
        set_date(&out, Kind::Done, Some(today))
    } else {
        out
    }
}

/// Changes what the task is called; its marks and tags stay.
pub fn set_title(line: &str, title: &str) -> String {
    let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    match parse(line) {
        Some(t) if !title.is_empty() && t.title() != title => {
            splice(line, t.title.0, t.title.1, &title)
        }
        _ => line.to_string(),
    }
}

/// A tag as Obsidian takes it: no spaces or other signs that would end it.
pub fn as_tag(tag: &str) -> String {
    let t: String = tag
        .trim()
        .trim_start_matches('#')
        .chars()
        .map(|c| if ends_tag(c) { '-' } else { c })
        .collect();
    t.trim_matches('-').to_string()
}

/// Adds a tag after the last one at the end of the line, or at the end.
pub fn add_tag(line: &str, tag: &str) -> String {
    let tag = as_tag(tag);
    match parse(line) {
        Some(t) if tag_name(&format!("#{tag}")).is_some() => {
            // beside the title, so the marks stay together at the end
            let at = t
                .marks
                .iter()
                .filter(|m| m.kind == Kind::Tag && m.start >= t.title.1)
                .map(|m| m.end)
                .next_back()
                .unwrap_or(t.title.1);
            splice(line, at, at, &format!(" #{tag}"))
        }
        _ => line.to_string(),
    }
}

/// Removes a tag from the start or the end of the line.
pub fn remove_tag(line: &str, tag: &str) -> String {
    let mark = parse(line).and_then(|t| {
        t.marks
            .iter()
            .find(|m| m.kind == Kind::Tag && t.text[m.value.0..m.value.1] == *tag)
            .cloned()
    });
    mark.map_or_else(|| line.to_string(), |m| without(line, &m))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(s: &str) -> NaiveDate {
        date_of(s).unwrap()
    }

    #[test]
    fn reads_the_plugins_emoji_marks() {
        let t = parse("\t- [ ] #task Call Anna #home 🔼 🔁 every week when done 🛫 2027-01-02 ⏳ 2027-01-03 📅 2027-01-15 ^a1-b").unwrap();
        assert_eq!(t.title(), "Call Anna");
        assert_eq!(t.tags(), ["task", "home"]);
        assert_eq!(t.priority(), 5);
        assert_eq!(t.date(Kind::Due), Some(day("2027-01-15")));
        assert_eq!(t.date(Kind::Start), Some(day("2027-01-02")));
        assert_eq!(t.date(Kind::Scheduled), Some(day("2027-01-03")));
        assert_eq!(t.value(Kind::Repeat), Some("every week when done"));
        assert_eq!(t.value(Kind::Block), Some("a1-b"));
        assert!(!t.done());
        // tags between the marks, other signs for a due date, no spaces
        let t = parse("1) [X] Pay 📆2027-02-01 #money ⏫\u{fe0f} #x/y").unwrap();
        assert_eq!((t.title(), t.priority(), t.done()), ("Pay", 2, true));
        assert_eq!(t.tags(), ["money", "x/y"]);
        assert_eq!(t.date(Kind::Due), Some(day("2027-02-01")));
        let t = parse("- [ ] first 🆔 dcf64c ⛔ dcf64c, 0h17ye 🏁 delete").unwrap();
        assert_eq!(t.title(), "first");
        assert_eq!(t.value(Kind::DependsOn), Some("dcf64c, 0h17ye"));
    }

    #[test]
    fn reads_dataview_fields() {
        let t =
            parse("- [ ] Pay [link](https://a.b) [due:: 2027-02-01]  (priority:: high)").unwrap();
        assert_eq!(t.title(), "Pay [link](https://a.b)");
        assert_eq!(t.priority(), 2);
        assert_eq!(t.date(Kind::Due), Some(day("2027-02-01")));
    }

    #[test]
    fn a_mark_in_the_middle_is_text() {
        let t = parse("- [ ] Move 📅 2027-01-15 to later, ask #anna about it").unwrap();
        assert_eq!(t.title(), "Move 📅 2027-01-15 to later, ask #anna about it");
        assert_eq!(t.date(Kind::Due), None);
        assert!(t.tags().is_empty());
        assert!(t.has_tag("anna"));
    }

    #[test]
    fn what_is_no_task_line() {
        for l in [
            "- [x](https://a.b)",
            "-[ ] x",
            "[ ] x",
            "- text",
            "- [ab] x",
            "- [ ]x",
            "",
            "- ",
            "2027 [ ] x",
        ] {
            assert!(parse(l).is_none(), "{l}");
        }
        assert_eq!(parse("> > * [/] in a quote").unwrap().title(), "in a quote");
        assert_eq!(parse("- [ ]").unwrap().title(), "");
        assert_eq!(parse("- [ ] #task").unwrap().title(), "");
        assert_eq!(parse("- [ ] fix #1984").unwrap().title(), "fix #1984");
    }

    #[test]
    fn each_change_leaves_the_rest_of_the_line() {
        let l = "   -  [/]  #task  Call   Anna  #home ⏫ 📅 2027-01-15 🏁 keep ^id";
        assert_eq!(
            set_date(l, Kind::Due, Some(day("2027-03-04"))),
            l.replace("2027-01-15", "2027-03-04")
        );
        assert_eq!(
            set_date(l, Kind::Due, None),
            l.replace(" 📅 2027-01-15", "")
        );
        assert_eq!(
            set_title(l, "Ring Bob"),
            l.replace("Call   Anna", "Ring Bob")
        );
        assert_eq!(set_priority(l, 1), l);
        assert_eq!(set_priority(l, 5), l.replace('⏫', "🔼"));
        assert_eq!(set_priority(l, 0), l.replace(" ⏫", ""));
        assert_eq!(
            set_done(l, true, day("2027-01-10")),
            l.replace("[/]", "[x]")
                .replace(" ^id", " ✅ 2027-01-10 ^id")
        );
        assert_eq!(remove_tag(l, "home"), l.replace("  #home", ""));
        assert_eq!(remove_tag(l, "task"), l.replace("#task  ", ""));
        assert_eq!(
            add_tag(l, "big plan"),
            l.replace("#home", "#home #big-plan")
        );
    }

    #[test]
    fn a_plain_line_gets_only_its_tick() {
        let d = day("2027-01-10");
        assert_eq!(set_done("- [ ] milk", true, d), "- [x] milk");
        assert_eq!(set_done("- [x] milk", false, d), "- [ ] milk");
        let done = set_done("- [ ] milk 📅 2027-01-01", true, d);
        assert_eq!(done, "- [x] milk 📅 2027-01-01 ✅ 2027-01-10");
        assert_eq!(set_done(&done, false, d), "- [ ] milk 📅 2027-01-01");
    }

    #[test]
    fn new_marks_take_the_format_of_the_line() {
        let d = Some(day("2027-01-10"));
        assert_eq!(
            set_date("- [ ] milk ^z", Kind::Due, d),
            "- [ ] milk 📅 2027-01-10 ^z"
        );
        let f = "- [ ] milk [priority:: low]";
        assert_eq!(
            set_date(f, Kind::Due, d),
            "- [ ] milk [priority:: low]  [due:: 2027-01-10]"
        );
        assert_eq!(set_priority(f, 1), "- [ ] milk [priority:: high]");
        assert_eq!(
            add_tag("- [ ] milk 📅 2027-01-10", "a"),
            "- [ ] milk #a 📅 2027-01-10"
        );
    }

    #[test]
    fn a_tag_holds_the_ones_inside_it() {
        assert!(is_tag("Task", "task"));
        assert!(is_tag("task/home", "task"));
        assert!(!is_tag("tasks", "task"));
        assert_eq!(
            tags_in("a #one, b#two (#three) #12 #four").collect::<Vec<_>>(),
            ["one", "four"]
        );
    }

    #[test]
    fn indents_count_tabs_as_markdown_does() {
        assert_eq!(indent("\t- a"), 4);
        assert_eq!(indent("  \t- a"), 4);
        assert_eq!(indent("> \t- a"), 4);
        assert_eq!(quote_len("> > - a"), 4);
        assert_eq!(quote_len("  - a"), 0);
    }
}
