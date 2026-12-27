//! The checklist in a Markdown text, as a tree of any depth.
//!
//! [`Checklist::read`] finds the `- [ ]` lines of any text: a task's notes,
//! or a whole file. An [`Item`] is under another when its line is indented
//! further, by spaces or tabs. The items come as one flat list in reading
//! order, each with its parent and the lines it spans, so nothing here
//! calls itself and no depth is too deep.
//!
//! The text is the only place the tree is kept. Every edit gives back the
//! whole text with only the lines changed that had to: other lines, their
//! ends (`\r\n` too) and what isn't understood stay as written. An edit
//! gives None when it would change nothing or can't be done.
//!
//! To point at an item in a text that may have changed since, take a
//! [`Pointer`] and [`Checklist::find`] it again.
//!
//! What counts as nested is a little wider than CommonMark: two columns
//! past the item above are enough, also under `1. `. Lines in a fenced
//! code block are never items.

use serde::{Deserialize, Serialize};

/// Which lines count as items, and how a first nested line is indented.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rules {
    /// Any one character may stand in the box. Else a space, `x` and `X`,
    /// and after a list marker a sign, as in Obsidian's `- [/]`: a digit
    /// or a letter there is more likely a source, `- [1] The book`.
    pub any_mark: bool,
    /// `[ ] text` is an item without a list marker before it.
    pub bare: bool,
    /// One step of indent, used while the text has no nested item to copy
    /// it from. Empty for as wide as the marker above, which is what
    /// CommonMark needs at least.
    pub unit: &'static str,
}

impl Default for Rules {
    /// The rules for notes in Katlendar.
    fn default() -> Self {
        Rules {
            any_mark: false,
            bare: true,
            unit: "",
        }
    }
}

/// One item of a checklist.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    /// the line it is on, from 0
    pub line: usize,
    /// the line after the last one that belongs to it: its own, and those
    /// indented under it
    pub end: usize,
    /// the item it is under
    pub parent: Option<usize>,
    /// how many items it is under, one inside the other
    pub depth: usize,
    /// the item after it and all those under it: `i + 1..next` are the
    /// ones under item `i`, at any depth
    pub next: usize,
    /// the character in its box
    pub mark: char,
    /// whether the box holds an `x`, or a `-` as Obsidian has it for one
    /// that is cancelled: nothing is left to do there
    pub done: bool,
    /// what follows the box, as written, without the space around it
    pub text: String,
    /// how many of the items under it, at any depth, are done
    pub done_under: usize,
    /// how many columns its line is indented
    cols: usize,
    /// byte offset of the mark in its line
    mark_at: usize,
}

impl Item {
    /// How many items are under it, at any depth; `index` is its own.
    pub fn total_under(&self, index: usize) -> usize {
        self.next - index - 1
    }
}

/// A place in the tree, by an item that is there now.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Spot {
    /// beside it, before it
    Before(usize),
    /// beside it, after it and all that is under it
    After(usize),
    /// under it, as the last one there
    Under(usize),
}

impl Spot {
    /// The item the place is told by.
    pub fn item(self) -> usize {
        match self {
            Spot::Before(i) | Spot::After(i) | Spot::Under(i) => i,
        }
    }
}

/// Points at an item by its words and those it is under, so it is found
/// again after other lines came, went or moved, or it was ticked.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pointer {
    pub text: String,
    /// the words of the items it is under, the outermost first
    pub under: Vec<String>,
    /// which one it is of `of` that read the same
    pub nth: usize,
    pub of: usize,
}

/// A text's checklist.
#[derive(Clone, Debug)]
pub struct Checklist<'a> {
    pub items: Vec<Item>,
    /// the lines of the text, a `\r` still at their ends
    lines: Vec<&'a str>,
    /// each list line outside code, checklist or not, and how many list
    /// lines it is nested in
    pub(crate) list_depths: Vec<(usize, usize)>,
    rules: Rules,
}

/// A fenced code block that is open.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Fence {
    with: char,
    len: usize,
}

impl Fence {
    /// The fence `line` opens. One of backticks has none after them, or it
    /// is code within a line.
    pub(crate) fn opened_by(line: &str) -> Option<Fence> {
        let t = line.trim();
        let with = t.chars().next().filter(|c| matches!(c, '`' | '~'))?;
        let len = t.chars().take_while(|c| *c == with).count();
        let info = &t[len..];
        (len >= 3 && !(with == '`' && info.contains('`'))).then_some(Fence { with, len })
    }

    /// Whether `line` ends it: the same marks, as many or more, alone.
    pub(crate) fn closed_by(self, line: &str) -> bool {
        let t = line.trim();
        t.chars().all(|c| c == self.with) && t.chars().count() >= self.len
    }
}

const BLANK: [char; 2] = [' ', '\t'];

/// The spaces and tabs a line starts with.
pub(crate) fn indent_of(line: &str) -> &str {
    &line[..line.len() - line.trim_start_matches(BLANK).len()]
}

/// How many columns an indent takes; a tab goes to the next multiple of 4.
pub(crate) fn cols(indent: &str) -> usize {
    indent
        .chars()
        .fold(0, |n, c| if c == '\t' { (n / 4 + 1) * 4 } else { n + 1 })
}

/// The list marker `t` (a line without its indent) starts with, `-`, `*`,
/// `+`, `1.` or `1)`, and the rest of the line after it.
pub(crate) fn list_marker(t: &str) -> Option<(&str, &str)> {
    let len = match t.chars().next()? {
        '-' | '*' | '+' => 1,
        c if c.is_ascii_digit() => {
            let digits = t.chars().take_while(|c| c.is_ascii_digit()).count();
            t[digits..].chars().next().filter(|c| ".)".contains(*c))?;
            (digits <= 9).then_some(digits + 1)?
        }
        _ => return None,
    };
    let rest = &t[len..];
    rest.starts_with(BLANK)
        .then(|| (&t[..len], rest.trim_start_matches(BLANK)))
}

/// Whether `t` is a line across the page: `---`, `* * *`, `___`.
pub(crate) fn is_rule(t: &str) -> bool {
    let mut marks = t.chars().filter(|c| !c.is_whitespace());
    let Some(first) = marks.next().filter(|c| "-*_".contains(*c)) else {
        return false;
    };
    let mut n = 1;
    marks.all(|c| {
        n += 1;
        c == first
    }) && n >= 3
}

/// A line's box: the byte offset of its mark, the mark, and the words
/// after it. An item needs some words.
fn box_of<'a>(line: &'a str, rules: &Rules) -> Option<(usize, char, &'a str)> {
    let line = line.strip_suffix('\r').unwrap_or(line);
    let t = line.trim_start_matches(BLANK);
    let (rest, bare) = match list_marker(t) {
        Some((_, rest)) => (rest, false),
        None if rules.bare => (t, true),
        None => return None,
    };
    let mut chars = rest.strip_prefix('[')?.chars();
    let mark = chars.next()?;
    let sign = !bare && mark.is_ascii_punctuation();
    if !(rules.any_mark || sign || matches!(mark, ' ' | 'x' | 'X')) {
        return None;
    }
    let after = chars.as_str().strip_prefix(']')?;
    let text = after.trim();
    (after.starts_with(BLANK) && !text.is_empty())
        .then(|| (line.len() - rest.len() + 1, mark, text))
}

impl<'a> Checklist<'a> {
    /// The checklist of a note.
    pub fn read(text: &'a str) -> Self {
        Self::read_with(text, Rules::default())
    }

    pub fn read_with(text: &'a str, rules: Rules) -> Self {
        /// A list line whose lines may still go on.
        struct Open {
            cols: usize,
            /// the item it is, or else the one it is under
            item: Option<usize>,
            is_item: bool,
        }
        let lines: Vec<&str> = text.split('\n').collect();
        let mut items: Vec<Item> = vec![];
        let mut list_depths = vec![];
        let mut open: Vec<Open> = vec![];
        let mut fence: Option<Fence> = None;
        // the line after the last one that wasn't blank
        let mut end = 0;
        let mut after_blank = false;
        for (n, line) in lines.iter().enumerate() {
            if let Some(f) = fence {
                if f.closed_by(line) {
                    fence = None;
                }
                end = n + 1;
                continue;
            }
            let indent = indent_of(line);
            let t = line[indent.len()..].trim_end();
            if t.is_empty() {
                after_blank = true;
                continue;
            }
            let cols = cols(indent);
            let marker = list_marker(t).filter(|_| !is_rule(t));
            let check = box_of(line, &rules);
            let listed = marker.is_some() || check.is_some();
            // words may follow an item with less of an indent than a list
            let need = if listed || after_blank { 2 } else { 1 };
            while let Some(o) = open.pop_if(|o| cols < o.cols + need) {
                if let Some(i) = o.item.filter(|_| o.is_item) {
                    items[i].end = end;
                    items[i].next = items.len();
                }
            }
            if listed {
                let parent = open.last().and_then(|o| o.item);
                list_depths.push((n, open.len()));
                let is_item = check.is_some();
                if let Some((mark_at, mark, text)) = check {
                    items.push(Item {
                        line: n,
                        end: 0,
                        parent,
                        depth: parent.map_or(0, |p| items[p].depth + 1),
                        next: 0,
                        mark,
                        done: matches!(mark, 'x' | 'X' | '-'),
                        text: text.to_string(),
                        done_under: 0,
                        cols,
                        mark_at,
                    });
                }
                open.push(Open {
                    cols,
                    item: if is_item {
                        Some(items.len() - 1)
                    } else {
                        parent
                    },
                    is_item,
                });
            }
            fence = Fence::opened_by(marker.map_or(t, |(_, rest)| rest));
            end = n + 1;
            after_blank = false;
        }
        for o in open.iter().filter(|o| o.is_item) {
            if let Some(i) = o.item {
                items[i].end = end;
                items[i].next = items.len();
            }
        }
        for i in (0..items.len()).rev() {
            if let Some(p) = items[i].parent {
                items[p].done_under += items[i].done_under + items[i].done as usize;
            }
        }
        Checklist {
            items,
            lines,
            list_depths,
            rules,
        }
    }

    /// How many items are done, of how many; None when there are none.
    pub fn progress(&self) -> Option<(usize, usize)> {
        let done = self.items.iter().filter(|i| i.done).count();
        (!self.items.is_empty()).then_some((done, self.items.len()))
    }

    /// The items right under `parent`, or the outermost ones.
    pub fn children(&self, parent: Option<usize>) -> impl Iterator<Item = usize> + '_ {
        let (mut i, end) = match parent {
            Some(p) => (p + 1, self.items.get(p).map_or(0, |x| x.next)),
            None => (0, self.items.len()),
        };
        std::iter::from_fn(move || {
            let at = i;
            (at < end).then(|| {
                i = self.items[at].next;
                at
            })
        })
    }

    /// A pointer to an item, to find it again later.
    pub fn pointer(&self, index: usize) -> Option<Pointer> {
        let text = self.items.get(index)?.text.clone();
        let under: Vec<String> = self
            .over(index)
            .iter()
            .map(|i| self.items[*i].text.clone())
            .collect();
        let same = self.reading(&text, &under);
        Some(Pointer {
            nth: same.iter().position(|i| *i == index)?,
            of: same.len(),
            text,
            under,
        })
    }

    /// The item a pointer was made for. Of several that read the same it
    /// is the one in the same place among them, while there are as many as
    /// there were. An item with its words nowhere else is found under other
    /// items too. None when it is gone or can't be told apart.
    pub fn find(&self, p: &Pointer) -> Option<usize> {
        let same = self.reading(&p.text, &p.under);
        if same.len() == p.of {
            return same.get(p.nth).copied();
        }
        let mut all = (0..self.items.len()).filter(|i| self.items[*i].text == p.text);
        let only = all.next().filter(|_| p.of == 1)?;
        all.next().is_none().then_some(only)
    }

    /// The items `index` is under, the outermost first.
    fn over(&self, index: usize) -> Vec<usize> {
        let mut over: Vec<usize> =
            std::iter::successors(self.items[index].parent, |p| self.items[*p].parent).collect();
        over.reverse();
        over
    }

    /// The items that read `text`, under items that read `under`.
    fn reading(&self, text: &str, under: &[String]) -> Vec<usize> {
        let reads = |i: usize| {
            let it = &self.items[i];
            it.text == text
                && it.depth == under.len()
                && self
                    .over(i)
                    .iter()
                    .zip(under)
                    .all(|(o, u)| self.items[*o].text == *u)
        };
        (0..self.items.len()).filter(|i| reads(*i)).collect()
    }

    /// The text with an item ticked or unticked. Only its own line changes:
    /// those under it and over it stay as they are.
    pub fn tick(&self, index: usize, done: bool) -> Option<String> {
        self.items.get(index).filter(|i| i.done != done)?;
        self.set_mark(index, if done { 'x' } else { ' ' })
    }

    /// The text with another character in an item's box.
    pub fn set_mark(&self, index: usize, mark: char) -> Option<String> {
        let i = self.items.get(index).filter(|i| i.mark != mark)?;
        let mut line = self.lines[i.line].to_string();
        line.replace_range(i.mark_at..i.mark_at + i.mark.len_utf8(), &mark.to_string());
        Some(self.with_line(i.line, &line))
    }

    /// The text with every item unticked.
    pub fn untick_all(&self) -> String {
        let mut lines: Vec<String> = self.lines.iter().map(|l| l.to_string()).collect();
        for i in self.items.iter().filter(|i| i.done) {
            lines[i.line].replace_range(i.mark_at..i.mark_at + i.mark.len_utf8(), " ");
        }
        lines.join("\n")
    }

    /// The text with an item's words changed, its marker, box and indent
    /// kept. They can't be blank or go over more than a line.
    pub fn rename(&self, index: usize, text: &str) -> Option<String> {
        let text = one_line(text)?;
        let i = self.items.get(index).filter(|i| i.text != text)?;
        let old = self.lines[i.line];
        let cr = if old.ends_with('\r') { "\r" } else { "" };
        // the box ends one past its mark
        let kept = &old[..i.mark_at + i.mark.len_utf8() + 1];
        Some(self.with_line(i.line, &format!("{kept} {text}{cr}")))
    }

    /// The text with a new, unticked item at `spot`, and which one it is.
    pub fn add(&self, spot: Spot, text: &str) -> Option<(String, usize)> {
        let text = one_line(text)?;
        let (at, indent) = self.landing(spot)?;
        let near = &self.items[spot.item()];
        let (like, next, index) = match spot {
            Spot::Before(i) => (Some(near), false, i),
            Spot::After(_) => (Some(near), true, near.next),
            Spot::Under(i) => (self.last_child(i), true, near.next),
        };
        let marker_of = |i: &Item| list_marker(self.lines[i.line].trim_start_matches(BLANK));
        let marker = match like {
            // the same marker as the one beside it, or the next number
            Some(i) => marker_of(i).map(|(m, _)| match m.trim_end_matches(['.', ')']).parse() {
                Ok(n) if next => format!("{}{}", u64::saturating_add(n, 1), &m[m.len() - 1..]),
                _ => m.to_string(),
            }),
            None => Some(
                marker_of(near)
                    .map(|(m, _)| m)
                    .filter(|m| m.len() == 1)
                    .unwrap_or("-")
                    .to_string(),
            ),
        };
        let marker = marker.map_or(String::new(), |m| m + " ");
        let line = format!("{indent}{marker}[ ] {text}");
        let mut lines = self.lines.clone();
        lines.insert(at, &line);
        Some((self.joined(lines), index))
    }

    /// The text without an item and all that is under it.
    pub fn remove(&self, index: usize) -> Option<String> {
        let i = self.items.get(index)?;
        let mut lines = self.lines.clone();
        lines.drain(i.line..i.end);
        Some(self.joined(lines))
    }

    /// The text with an item, and all that is under it, moved to `spot` and
    /// indented as it needs to be there. It can't go into itself.
    pub fn place(&self, index: usize, spot: Spot) -> Option<String> {
        let i = self.items.get(index)?;
        if (index..i.next).contains(&spot.item()) {
            return None;
        }
        let (at, indent) = self.landing(spot)?;
        let block: Vec<String> = self.lines[i.line..i.end]
            .iter()
            .map(|l| reindent(l, indent_of(self.lines[i.line]), &indent))
            .collect();
        let mut lines = self.lines.clone();
        lines.drain(i.line..i.end);
        let at = if at >= i.end { at - block.len() } else { at };
        lines.splice(at..at, block.iter().map(String::as_str));
        Some(self.joined(lines)).filter(|t| !t.split('\n').eq(self.lines.iter().copied()))
    }

    /// Where an item goes to be one level deeper: under the one before it,
    /// when nothing but blank lines stands between them.
    pub fn deeper(&self, index: usize) -> Option<Spot> {
        let i = self.items.get(index)?;
        let before = self
            .children(i.parent)
            .take_while(|s| *s < index)
            .last()
            .filter(|s| {
                self.lines[self.items[*s].end..i.line]
                    .iter()
                    .all(|l| l.trim().is_empty())
            })?;
        Some(Spot::Under(before))
    }

    /// Where an item goes to be one level less deep: after the one it is
    /// under. Those that came after it stay where they are.
    pub fn shallower(&self, index: usize) -> Option<Spot> {
        self.items.get(index)?.parent.map(Spot::After)
    }

    /// The line an item put at `spot` starts on.
    pub fn line_of(&self, spot: Spot) -> Option<usize> {
        self.landing(spot).map(|l| l.0)
    }

    /// The line a block put at `spot` starts on, and its indent.
    fn landing(&self, spot: Spot) -> Option<(usize, String)> {
        let i = self.items.get(spot.item())?;
        let indent = |i: &Item| indent_of(self.lines[i.line]).to_string();
        Some(match spot {
            Spot::Before(_) => (i.line, indent(i)),
            Spot::After(_) => (i.end, indent(i)),
            Spot::Under(index) => match self.last_child(index) {
                Some(c) => (c.end, indent(c)),
                None => (i.end, self.first_indent(i)),
            },
        })
    }

    fn last_child(&self, index: usize) -> Option<&Item> {
        self.children(Some(index)).last().map(|c| &self.items[c])
    }

    /// The indent of a first item under `over`: one step as the text has
    /// them already, but never less than Markdown needs to see it nested.
    fn first_indent(&self, over: &Item) -> String {
        let line = self.lines[over.line];
        let base = indent_of(line);
        let need = (over.mark_at - 1 - base.len()).clamp(2, 5);
        let step = self
            .items
            .iter()
            .find_map(|c| {
                let p = &self.items[c.parent?];
                let step = indent_of(self.lines[c.line])
                    .strip_prefix(indent_of(self.lines[p.line]))
                    .filter(|_| c.line == p.line + 1)?;
                Some(step)
            })
            .unwrap_or(self.rules.unit);
        let indent = format!("{base}{step}");
        if cols(&indent) >= over.cols + need {
            indent
        } else {
            format!("{base}{}", " ".repeat(need))
        }
    }

    fn with_line(&self, at: usize, line: &str) -> String {
        let mut lines = self.lines.clone();
        lines[at] = line;
        lines.join("\n")
    }

    /// `lines` as a text again. In one with `\r\n` line ends, each line but
    /// the last gets its `\r`, wherever a line without one went.
    fn joined(&self, lines: Vec<&str>) -> String {
        let windows = self.lines.len() > 1 && self.lines[0].ends_with('\r');
        if !windows {
            return lines.join("\n");
        }
        let was: std::collections::HashSet<&str> =
            self.lines[..self.lines.len() - 1].iter().copied().collect();
        let last = lines.len() - 1;
        let ended: Vec<String> = lines
            .iter()
            .enumerate()
            .map(|(n, l)| {
                if n == last {
                    l.strip_suffix('\r').unwrap_or(l).to_string()
                } else if l.ends_with('\r') || was.contains(l) {
                    l.to_string()
                } else {
                    format!("{l}\r")
                }
            })
            .collect();
        ended.join("\n")
    }
}

/// `text` as an item's words, None when it is blank or has a line break.
fn one_line(text: &str) -> Option<&str> {
    let t = text.trim();
    (!t.is_empty() && !t.contains(['\n', '\r'])).then_some(t)
}

/// A line of a block that moves from the indent `old` to `new`, as far
/// past it as it was.
fn reindent(line: &str, old: &str, new: &str) -> String {
    if old == new || line.trim().is_empty() {
        return line.to_string();
    }
    let indent = indent_of(line);
    let words = &line[indent.len()..];
    let past = cols(indent).saturating_sub(cols(old));
    if let Some(rest) = indent.strip_prefix(old) {
        let kept = format!("{new}{rest}");
        // a tab may reach less or more far from where it stands now
        if cols(&kept) == cols(new) + past {
            return format!("{kept}{words}");
        }
    }
    format!("{new}{}{words}", " ".repeat(past))
}

/// The text with the list line that char `at` is on, and the lines indented
/// under it, one step deeper, or less deep with `out`; and where `at` is
/// then. For Tab and Shift+Tab while typing: lines keep their order. None
/// when that line is no list line or has nowhere to go.
pub fn shift_line(text: &str, at: usize, out: bool) -> Option<(String, usize)> {
    let lines: Vec<&str> = text.split('\n').collect();
    // the line, and how far into it
    let (mut n, mut into) = (0, at);
    while into > lines.get(n)?.chars().count() {
        into -= lines[n].chars().count() + 1;
        n += 1;
    }
    let list = Checklist::read(text);
    let listed = |n: usize| list.list_depths.iter().any(|(l, _)| *l == n);
    let empty_box = |l: &str| l.trim_start_matches(BLANK).starts_with("[ ]");
    if !listed(n) && !empty_box(lines[n]) {
        return None;
    }
    let old = indent_of(lines[n]);
    let here = cols(old);
    let above = |far: usize| {
        list.list_depths
            .iter()
            .rev()
            .map(|(l, _)| *l)
            .filter(|l| *l < n)
            .find(|l| cols(indent_of(lines[*l])) < far)
    };
    let new = if out {
        let over = above((here + 1).saturating_sub(2))?;
        indent_of(lines[over]).to_string()
    } else {
        // under the one before it on its level, beside what is there already
        let over = above(here + 2)?;
        let base = indent_of(lines[over]);
        if cols(base) + 2 <= here {
            return None;
        }
        let there = list
            .list_depths
            .iter()
            .map(|(l, _)| indent_of(lines[*l]))
            .zip(list.list_depths.iter().map(|(l, _)| *l))
            .find(|(i, l)| *l > over && *l < n && cols(i) >= cols(base) + 2);
        match there {
            Some((i, _)) => i.to_string(),
            None => {
                let t = &lines[over][base.len()..];
                let wide = list_marker(t).map_or(2, |(_, rest)| (t.len() - rest.len()).clamp(2, 5));
                format!("{base}{}", " ".repeat(wide))
            }
        }
    };
    let mut end = n + 1;
    while lines
        .get(end)
        .is_some_and(|l| !l.trim().is_empty() && cols(indent_of(l)) >= here + 2)
    {
        end += 1;
    }
    let shifted: Vec<String> = lines[n..end]
        .iter()
        .map(|l| reindent(l, old, &new))
        .collect();
    let all: Vec<&str> = lines[..n]
        .iter()
        .copied()
        .chain(shifted.iter().map(String::as_str))
        .chain(lines[end..].iter().copied())
        .collect();
    let at = at - into + (into + new.len()).saturating_sub(old.len());
    Some((all.join("\n"), at))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The tree as lines, a dot for each level.
    fn drawn(text: &str) -> Vec<String> {
        Checklist::read(text)
            .items
            .iter()
            .map(|i| format!("{}{}", ".".repeat(i.depth), i.text))
            .collect()
    }

    #[test]
    fn indented_items_are_under_the_one_above() {
        // two and four spaces, tabs, every marker, bare boxes
        for text in [
            "- [ ] a\n  - [ ] b\n    - [ ] c\n  - [ ] d\n- [ ] e",
            "* [ ] a\n    * [ ] b\n        * [ ] c\n    * [ ] d\n* [ ] e",
            "+ [ ] a\n\t+ [ ] b\n\t\t+ [ ] c\n\t+ [ ] d\n+ [ ] e",
            "1. [ ] a\n   1. [ ] b\n      1) [ ] c\n   2. [ ] d\n2. [ ] e",
            "1. [ ] a\n  - [ ] b\n    - [ ] c\n  - [ ] d\n2. [ ] e",
            "[ ] a\n  [ ] b\n    [ ] c\n  [ ] d\n[ ] e",
            // steps of different widths, and a tab beside spaces
            "- [ ] a\n    - [ ] b\n      - [ ] c\n  - [ ] d\n- [ ] e",
            "- [ ] a\n\t- [ ] b\n      - [ ] c\n    - [ ] d\n- [ ] e",
            // blank lines between, as in a loose list, and Windows line ends
            "- [ ] a\r\n\r\n  - [ ] b\r\n    - [ ] c\r\n\r\n  - [ ] d\r\n\r\n- [ ] e",
        ] {
            assert_eq!(drawn(text), ["a", ".b", "..c", ".d", "e"], "{text}");
        }
        // one space more is no level
        assert_eq!(drawn("- [ ] a\n - [ ] b\n  - [ ] c"), ["a", "b", "c"]);
    }

    #[test]
    fn plain_bullets_words_and_code_have_their_part_in_it() {
        // under a bullet that is under an item; a bullet ends an item too
        assert_eq!(
            drawn("- [ ] a\n  - b\n    - [ ] c\n- d\n  - [ ] e"),
            ["a", ".c", "e"]
        );
        // words on their own end the list, indented ones don't
        assert_eq!(drawn("- [ ] a\n  more\n  - [ ] b"), ["a", ".b"]);
        assert_eq!(drawn("- [ ] a\n\nmore\n\n  - [ ] b"), ["a", "b"]);
        // code, also in an item, with other marks and shorter fences in it
        let code = "- [ ] a\n  ````md\n  - [ ] no\n  ```\n  - [ ] no\n  ~~~\n  ````\n  - [ ] b";
        assert_eq!(drawn(code), ["a", ".b"]);
        assert_eq!(drawn("- ```\n  - [ ] no\n  ```\n- [ ] a"), ["a"]);
        assert_eq!(drawn("```one line```\n- [ ] a"), ["a"]);
        assert_eq!(drawn("~~~\n- [ ] no"), [""; 0]);
        // a line across the page is no list line
        assert_eq!(drawn("- [ ] a\n* * *\n  - [ ] b"), ["a", "b"]);
    }

    #[test]
    fn an_item_knows_its_lines_and_what_is_done_under_it() {
        let text = "- [x] a\n  note\n\n  - [x] b\n    - [ ] c\n  - [x] d\n\nend\n- [ ] e\n";
        let c = Checklist::read(text);
        let of = |i: usize| {
            let x = &c.items[i];
            (x.line, x.end, x.next, x.done_under, x.total_under(i))
        };
        assert_eq!(of(0), (0, 6, 4, 2, 3));
        assert_eq!(of(1), (3, 5, 3, 0, 1));
        assert_eq!(of(4), (8, 9, 5, 0, 0));
        assert_eq!(c.progress(), Some((3, 5)));
        assert_eq!(c.children(None).collect::<Vec<_>>(), [0, 4]);
        assert_eq!(c.children(Some(0)).collect::<Vec<_>>(), [1, 3]);
    }

    #[test]
    fn ticking_and_renaming_change_one_line() {
        let text = "- [ ] a\r\n\t- [ ] b\r\n- [ ] c";
        let c = Checklist::read(text);
        assert_eq!(c.tick(0, true).unwrap(), "- [x] a\r\n\t- [ ] b\r\n- [ ] c");
        assert_eq!(
            c.rename(1, " B ").unwrap(),
            "- [ ] a\r\n\t- [ ] B\r\n- [ ] c"
        );
        assert_eq!(c.tick(0, false), None);
        assert_eq!(c.rename(1, "b"), None);
        assert_eq!(c.rename(1, "b\nc"), None);
        assert_eq!(c.tick(3, true), None);
        let done = "- [x] a\n  - [X] b\nx\n```\n- [x] c\n```";
        assert_eq!(
            Checklist::read(done).untick_all(),
            "- [ ] a\n  - [ ] b\nx\n```\n- [x] c\n```"
        );
    }

    #[test]
    fn signs_in_the_box_are_kept_until_it_is_ticked() {
        let text = "- [/] half\n  - [-] cancelled\n  - [ ] a\n- [1] a source\n[?] words";
        let c = Checklist::read(text);
        let got: Vec<_> = c.items.iter().map(|i| (i.mark, i.done, i.depth)).collect();
        assert_eq!(got, [('/', false, 0), ('-', true, 1), (' ', false, 1)]);
        assert_eq!(c.progress(), Some((1, 3)));
        assert_eq!(c.tick(0, false), None, "open already, so the / stays");
        assert_eq!(c.tick(0, true).unwrap(), text.replace("[/]", "[x]"));
        assert_eq!(c.tick(1, false).unwrap(), text.replace("[-]", "[ ]"));
        assert_eq!(c.rename(0, "b").unwrap(), text.replace("half", "b"));
    }

    #[test]
    fn any_mark_is_an_item_when_the_rules_say_so() {
        let text = "- [é] half\n  - [-] é\n[ ] bare";
        assert_eq!(drawn(text), ["é", "bare"]);
        let any = Rules {
            any_mark: true,
            bare: false,
            unit: "\t",
        };
        let c = Checklist::read_with(text, any);
        let got: Vec<_> = c.items.iter().map(|i| (i.mark, i.done, i.depth)).collect();
        assert_eq!(got, [('é', false, 0), ('-', true, 1)]);
        assert_eq!(
            c.set_mark(0, '✓').unwrap(),
            "- [✓] half\n  - [-] é\n[ ] bare"
        );
        let c = Checklist::read_with("- [✓] a", any);
        assert_eq!(c.tick(0, true).unwrap(), "- [x] a");
        assert_eq!(c.rename(0, "b").unwrap(), "- [✓] b");
        // the first nested item takes the rules' step
        assert_eq!(c.add(Spot::Under(0), "b").unwrap().0, "- [✓] a\n\t- [ ] b");
    }

    #[test]
    fn an_item_is_added_beside_or_under_another() {
        let add = |text: &str, spot| Checklist::read(text).add(spot, "new").unwrap();
        let text = "- [ ] a\n    - [ ] b\n- [ ] c\n";
        assert_eq!(
            add(text, Spot::Before(1)),
            ("- [ ] a\n    - [ ] new\n    - [ ] b\n- [ ] c\n".into(), 1)
        );
        assert_eq!(
            add(text, Spot::After(0)),
            ("- [ ] a\n    - [ ] b\n- [ ] new\n- [ ] c\n".into(), 2)
        );
        assert_eq!(
            add(text, Spot::Under(0)),
            ("- [ ] a\n    - [ ] b\n    - [ ] new\n- [ ] c\n".into(), 2)
        );
        // a first one is as far in as the others in the text
        assert_eq!(
            add(text, Spot::Under(1)).0,
            "- [ ] a\n    - [ ] b\n        - [ ] new\n- [ ] c\n"
        );
        // but far enough in to be nested, and with the marker beside it
        assert_eq!(add("1. [ ] a", Spot::Under(0)).0, "1. [ ] a\n   - [ ] new");
        assert_eq!(add("* [ ] a", Spot::Under(0)).0, "* [ ] a\n  * [ ] new");
        assert_eq!(add("9) [ ] a", Spot::After(0)).0, "9) [ ] a\n10) [ ] new");
        assert_eq!(add("[ ] a", Spot::After(0)).0, "[ ] a\n[ ] new");
        // the end of a file with Windows line ends
        assert_eq!(
            add("x\r\n- [ ] a", Spot::After(0)).0,
            "x\r\n- [ ] a\r\n- [ ] new"
        );
        assert_eq!(Checklist::read(text).add(Spot::Under(9), "x"), None);
        assert_eq!(Checklist::read(text).add(Spot::Under(0), " "), None);
    }

    #[test]
    fn an_item_moves_with_all_under_it_and_takes_the_new_level() {
        let text = "- [ ] a\n  - [ ] b\n    code\n    - [ ] c\n- [ ] d\nend";
        let c = Checklist::read(text);
        assert_eq!(
            c.place(1, Spot::After(3)).unwrap(),
            "- [ ] a\n- [ ] d\n- [ ] b\n  code\n  - [ ] c\nend"
        );
        assert_eq!(
            c.place(3, Spot::Under(2)).unwrap(),
            "- [ ] a\n  - [ ] b\n    code\n    - [ ] c\n      - [ ] d\nend"
        );
        assert_eq!(
            c.place(2, Spot::Before(0)).unwrap(),
            "- [ ] c\n- [ ] a\n  - [ ] b\n    code\n- [ ] d\nend"
        );
        // into itself, or where it is already
        assert_eq!(c.place(0, Spot::Under(2)), None);
        assert_eq!(c.place(0, Spot::Before(0)), None);
        assert_eq!(c.place(0, Spot::Before(3)), None);
        assert_eq!(c.place(2, Spot::Under(1)), None);
        assert_eq!(c.remove(1).unwrap(), "- [ ] a\n- [ ] d\nend");
        // the last line has no line end, and gets one
        let c = Checklist::read("- [ ] a\r\n- [ ] b");
        assert_eq!(c.place(1, Spot::Before(0)).unwrap(), "- [ ] b\r\n- [ ] a");
        // a tab that would reach less far becomes spaces
        let c = Checklist::read("1. [ ] a\n   - [ ] x\n- [ ] b\n\t- [ ] c");
        let moved = c.place(2, Spot::Under(0)).unwrap();
        assert_eq!(drawn(&moved), ["a", ".x", ".b", "..c"]);
    }

    #[test]
    fn deeper_goes_under_the_one_before_and_back_after_it() {
        let text = "- [ ] a\n- [ ] b\n  - [ ] c\n  - [ ] d\n\nwords\n- [ ] e";
        let c = Checklist::read(text);
        let step = |i, spot: Option<Spot>| drawn(&c.place(i, spot.unwrap()).unwrap());
        assert_eq!(step(1, c.deeper(1)), ["a", ".b", "..c", "..d", "e"]);
        assert_eq!(step(3, c.deeper(3)), ["a", "b", ".c", "..d", "e"]);
        // d stays under b
        assert_eq!(step(2, c.shallower(2)), ["a", "b", ".d", "c", "e"]);
        // the first, one after words, and one at the edge
        assert_eq!(c.deeper(0), None);
        assert_eq!(c.deeper(4), None);
        assert_eq!(c.shallower(1), None);
    }

    #[test]
    fn a_pointer_finds_its_item_again() {
        let text = "- [ ] a\n  - [ ] x\n- [ ] b\n  - [ ] x\n  - [ ] x";
        let c = Checklist::read(text);
        let last = c.pointer(4).unwrap();
        // lines came before it, it was ticked, another one alike is gone
        let now = "words\n- [ ] new\n- [x] b\n  - [ ] x\n  - [x] x";
        assert_eq!(Checklist::read(now).find(&last), Some(3));
        // one of the two is gone: which one can't be told
        assert_eq!(Checklist::read("- [ ] b\n  - [ ] x").find(&last), None);
        // the only one of its words is found where it went
        let b = c.pointer(2).unwrap();
        assert_eq!(Checklist::read("- [ ] a\n  - [ ] b").find(&b), Some(1));
        assert_eq!(Checklist::read("- [ ] a").find(&b), None);
    }

    #[test]
    fn a_line_shifts_while_typing() {
        let tab = |t: &str, at| shift_line(t, at, false);
        let back = |t: &str, at| shift_line(t, at, true);
        // an item left empty so far, the cursor after it
        assert_eq!(
            tab("- [ ] a\n- [ ] ", 14),
            Some(("- [ ] a\n  - [ ] ".into(), 16))
        );
        assert_eq!(
            back("- [ ] a\n  - [ ] ", 16),
            Some(("- [ ] a\n- [ ] ".into(), 14))
        );
        // as far in as the one before it, with what is under it
        assert_eq!(
            tab("- a\n\t- b\n- c\n  - d\ne", 10).unwrap().0,
            "- a\n\t- b\n\t- c\n\t  - d\ne"
        );
        assert_eq!(tab("1. a\n2. b", 8).unwrap().0, "1. a\n   2. b");
        // nothing before it, no deeper than one step, no list line
        assert_eq!(tab("- a", 2), None);
        assert_eq!(tab("- a\n  - b", 8), None);
        assert_eq!(back("- a", 2), None);
        assert_eq!(tab("- a\nb", 5), None);
        assert_eq!(tab("```\n- a\n- b", 11), None);
    }

    /// Any tree survives any move: the same items, under what they were
    /// told to go under, and every other line as it was.
    #[test]
    fn moves_keep_the_tree_whatever_its_indents() {
        let mut seed = 7u32;
        let mut roll = |n: usize| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (seed >> 16) as usize % n.max(1)
        };
        for _ in 0..2000 {
            let mut text = String::new();
            let mut indents: Vec<String> = vec![String::new()];
            for n in 0..2 + roll(9) {
                if n > 0 && roll(2) == 0 {
                    let step = ["  ", "\t", "    ", "   "][roll(4)];
                    let last = indents.last().unwrap().clone();
                    let next = format!("{last}{step}");
                    if cols(&next) >= cols(&last) + 2 {
                        indents.push(next);
                    }
                } else if n > 0 {
                    indents.truncate(1 + roll(indents.len()));
                }
                let marker = ["- ", "* ", "1. "][roll(3)];
                text += &format!("{}{marker}[ ] i{n}\n", indents.last().unwrap());
            }
            let c = Checklist::read(&text);
            let n = c.items.len();
            let (from, to) = (roll(n), roll(n));
            let spot = [Spot::Before(to), Spot::After(to), Spot::Under(to)][roll(3)];
            let Some(moved) = c.place(from, spot) else {
                continue;
            };
            let after = Checklist::read(&moved);
            let parent = |c: &Checklist, name: &str| {
                let i = c.items.iter().find(|i| i.text == name).unwrap();
                i.parent.map(|p| c.items[p].text.clone())
            };
            let told = match spot {
                Spot::Under(t) => Some(c.items[t].text.clone()),
                _ => parent(&c, &c.items[to].text),
            };
            for i in &c.items {
                let want = if i.text == c.items[from].text {
                    told.clone()
                } else {
                    parent(&c, &i.text)
                };
                assert_eq!(
                    parent(&after, &i.text),
                    want,
                    "{spot:?} {from}\n{text}\n{moved}"
                );
            }
            assert_eq!(after.items.len(), n);
        }
    }

    #[test]
    fn two_thousand_levels_are_no_trouble() {
        let text: String = (0..2_000)
            .map(|n| format!("{}- [ ] {n}\n", "\t".repeat(n)))
            .collect();
        let c = Checklist::read(&text);
        assert_eq!(c.items[1_999].depth, 1_999);
        assert_eq!(c.items[0].total_under(0), 1_999);
        let c2 = c.place(1, Spot::After(0)).unwrap();
        assert_eq!(Checklist::read(&c2).items[1_999].depth, 1_998);
    }
}
