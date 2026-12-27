//! Notes are Markdown, and a task's checklist lives in them.
//!
//! The window reads a note as a list of [`Block`]s, one per line, and each
//! line's text as [`Span`]s. A line written `- [ ] call Anna` (or `[ ]`,
//! `* [x]`, `1. [ ]` …) is a checklist item; in a task's notes those are
//! its subtasks. They stay plain text in the notes, so every service a
//! task syncs with keeps them, and ticking one changes one character. One
//! indented under another is under it, to any depth: [`Checklist`] is the
//! tree, and the edits here go through it.
//!
//! Lines inside a fenced code block (```` ``` ````) are never items.

use crate::checklist::{is_rule, list_marker, Checklist, Fence, Spot};

/// How a span of text is set.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub code: bool,
}

/// A run of text set one way; `link` when it opens an address.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Span {
    pub text: String,
    pub style: Style,
    pub link: Option<String>,
}

/// What starts a list item.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mark {
    Bullet,
    /// "1." or "1)" as written
    Number(String),
    /// a checklist item; `index` counts the items of the note from 0
    Check {
        done: bool,
        index: usize,
    },
}

/// One line of a note, as it is shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
    /// `#` to `######`
    Heading {
        level: u8,
        spans: Vec<Span>,
    },
    /// a line of text
    Line(Vec<Span>),
    Blank,
    /// `depth` counts the list items it is nested in
    Item {
        depth: usize,
        mark: Mark,
        spans: Vec<Span>,
    },
    /// `> …`
    Quote(Vec<Span>),
    /// the lines of a fenced code block, as written
    Code(Vec<String>),
    /// `---`, `***` or `___`
    Rule,
}

/// How many of a note's checklist items are done, of how many; None when
/// it has none.
pub fn progress(notes: &str) -> Option<(usize, usize)> {
    Checklist::read(notes).progress()
}

/// The note with its `index`th checklist item ticked or unticked; None when
/// it has no such item or it is already so.
pub fn tick(notes: &str, index: usize, done: bool) -> Option<String> {
    Checklist::read(notes).tick(index, done)
}

/// The note with every checklist item unticked: for the next time of a
/// repeating task.
pub fn untick_all(notes: &str) -> String {
    Checklist::read(notes).untick_all()
}

/// The note with the words of its `index`th checklist item changed to
/// `text`, its box and indent kept. None when there is no such item, the
/// words are the same, or `text` is blank (an item needs words).
pub fn rename_subtask(notes: &str, index: usize, text: &str) -> Option<String> {
    Checklist::read(notes).rename(index, text)
}

/// The note with its `from`th checklist item, and all that is under it,
/// moved to stand before the item that is `to`th now, on its level; a `to`
/// past the last puts it at the end of the checklist, under nothing. None
/// when nothing moves, or `to` is inside the item moved.
pub fn move_subtask(notes: &str, from: usize, to: usize) -> Option<String> {
    let list = Checklist::read(notes);
    let spot = if to < list.items.len() {
        Spot::Before(to)
    } else {
        Spot::After(list.children(None).last()?)
    };
    list.place(from, spot)
}

/// The note with a new, unticked checklist item at its end, or after its
/// last item when the checklist is at the end already.
pub fn add_subtask(notes: &str, text: &str) -> String {
    let item = format!("- [ ] {}", text.trim());
    let body = notes.trim_end();
    if body.is_empty() {
        return item;
    }
    let last = body.rsplit('\n').next().unwrap_or("");
    // a new item joins a list that ends the notes; else it starts its own
    let t = last.trim_start();
    let gap = if has_box(t) || list_marker(t).is_some() {
        "\n"
    } else {
        "\n\n"
    };
    format!("{body}{gap}{item}")
}

/// The note with a new, unticked checklist item at `spot`, or at its end
/// without one, and which item it is. None when `text` is blank or has a
/// line break, or there is no such spot.
pub fn add_subtask_at(notes: &str, spot: Option<Spot>, text: &str) -> Option<(String, usize)> {
    let Some(spot) = spot else {
        let text = text.trim();
        if text.is_empty() || text.contains(['\n', '\r']) {
            return None;
        }
        let added = add_subtask(notes, text);
        // none when the notes end in a code block left open
        let index = Checklist::read(&added).items.len().checked_sub(1)?;
        return Some((added, index));
    };
    Checklist::read(notes).add(spot, text)
}

/// Whether `t`, a line after its indent and marker, starts with a box.
fn has_box(t: &str) -> bool {
    ["[ ]", "[x]", "[X]"].iter().any(|b| t.starts_with(b))
}

/// Whether a fenced code block is still open after `text`.
fn in_code(text: &str) -> bool {
    let mut fence: Option<Fence> = None;
    for line in text.split('\n') {
        fence = match fence {
            Some(f) => Some(f).filter(|f| !f.closed_by(line)),
            None => Fence::opened_by(line),
        };
    }
    fence.is_some()
}

/// What the text box does when Enter was just pressed, leaving the cursor
/// at char `at` on a new line: a list goes on, so the new line gets the
/// marker of the one before (an unticked box for a checklist, the next
/// number for a numbered list). On an item left empty, Enter ends the list
/// instead: the marker goes and no new line stays. Gives the new text and
/// where the cursor goes, or None to leave it as typed.
pub fn continue_list(text: &str, at: usize) -> Option<(String, usize)> {
    let chars: Vec<char> = text.chars().collect();
    if at == 0 || at > chars.len() || chars[at - 1] != '\n' {
        return None;
    }
    // the line Enter was pressed at the end of
    let start = chars[..at - 1]
        .iter()
        .rposition(|c| *c == '\n')
        .map_or(0, |i| i + 1);
    let prev: String = chars[start..at - 1].iter().collect();
    let prev = prev.strip_suffix('\r').unwrap_or(&prev);
    // inside a code block a line is only a line
    let before: String = chars[..start].iter().collect();
    if in_code(&before) {
        return None;
    }
    let t = prev.trim_start_matches([' ', '\t']);
    let indent = &prev[..prev.len() - t.len()];
    let (marker, rest) = match list_marker(t) {
        Some((m, rest)) => (m, rest),
        None if has_box(t) => ("", t),
        None => return None,
    };
    let is_check = has_box(rest);
    let body = if is_check {
        rest[3..].trim()
    } else {
        rest.trim()
    };
    if body.is_empty() {
        // an empty item: Enter ends the list
        let mut out: String = chars[..start].iter().collect();
        out.extend(chars[at..].iter());
        return Some((out, start));
    }
    let bullet = match marker.trim_end_matches(['.', ')']).parse::<u64>() {
        Ok(n) => format!("{}{} ", n + 1, &marker[marker.len() - 1..]),
        Err(_) if marker.is_empty() => String::new(),
        Err(_) => format!("{marker} "),
    };
    let prefix = format!("{indent}{bullet}{}", if is_check { "[ ] " } else { "" });
    let mut out: String = chars[..at].iter().collect();
    out.push_str(&prefix);
    out.extend(chars[at..].iter());
    Some((out, at + prefix.chars().count()))
}

/// A note as the lines to show.
pub fn blocks(text: &str) -> Vec<Block> {
    blocks_of(text, &Checklist::read(text))
        .into_iter()
        .map(|(_, b)| b)
        .collect()
}

/// A note as the lines to show, each with the line of `text` it starts on;
/// `list` is the checklist of `text`.
pub fn blocks_of(text: &str, list: &Checklist) -> Vec<(usize, Block)> {
    let mut out = vec![];
    let mut code: Option<(usize, Fence, Vec<String>)> = None;
    let mut items = list.items.iter().enumerate().peekable();
    let mut depths = list.list_depths.iter().peekable();
    for (n, line) in text.split('\n').enumerate() {
        let line = line.strip_suffix('\r').unwrap_or(line);
        if let Some((_, f, lines)) = code.as_mut() {
            if !f.closed_by(line) {
                lines.push(line.to_string());
            } else if let Some((at, _, lines)) = code.take() {
                out.push((at, Block::Code(lines)));
            }
            continue;
        }
        if let Some(f) = Fence::opened_by(line) {
            code = Some((n, f, vec![]));
            continue;
        }
        let t = line.trim_start_matches([' ', '\t']);
        if t.trim().is_empty() {
            out.push((n, Block::Blank));
            continue;
        }
        let depth = depths.next_if(|(l, _)| *l == n).map_or(0, |(_, d)| *d);
        if let Some((index, i)) = items.next_if(|(_, i)| i.line == n) {
            out.push((
                n,
                Block::Item {
                    depth,
                    mark: Mark::Check {
                        done: i.done,
                        index,
                    },
                    spans: inline(&i.text),
                },
            ));
            continue;
        }
        if is_rule(t) {
            out.push((n, Block::Rule));
            continue;
        }
        let hashes = t.chars().take_while(|c| *c == '#').count();
        if (1..=6).contains(&hashes) && t[hashes..].starts_with(' ') {
            out.push((
                n,
                Block::Heading {
                    level: hashes as u8,
                    spans: inline(t[hashes..].trim()),
                },
            ));
            continue;
        }
        if let Some(q) = t.strip_prefix('>') {
            out.push((n, Block::Quote(inline(q.trim()))));
            continue;
        }
        if let Some((marker, rest)) = list_marker(t) {
            // code may start on the item's own line
            let fence = Fence::opened_by(rest);
            out.push((
                n,
                Block::Item {
                    depth,
                    mark: if marker.len() > 1 {
                        Mark::Number(marker.to_string())
                    } else {
                        Mark::Bullet
                    },
                    spans: inline(if fence.is_some() { "" } else { rest.trim_end() }),
                },
            ));
            code = fence.map(|f| (n, f, vec![]));
            continue;
        }
        out.push((n, Block::Line(inline(line.trim_end()))));
    }
    // a fence left open shows what came after it as code
    if let Some((at, _, lines)) = code {
        out.push((at, Block::Code(lines)));
    }
    out
}

/// A line's text as runs of one style: `**bold**`, `*italic*`, `_italic_`,
/// `~~struck~~`, `` `code` ``, `[text](address)` and bare web addresses.
/// A `\` keeps the character after it as written.
pub fn inline(text: &str) -> Vec<Span> {
    let chars: Vec<char> = text.chars().collect();
    let mut out: Vec<Span> = vec![];
    let mut style = Style::default();
    let mut buf = String::new();
    let flush = |out: &mut Vec<Span>, buf: &mut String, style: Style| {
        if !buf.is_empty() {
            out.push(Span {
                text: std::mem::take(buf),
                style,
                link: None,
            });
        }
    };
    // whether `pat` comes again after char `from`
    let closes = |from: usize, pat: &[char]| -> bool {
        (from..chars.len().saturating_sub(pat.len() - 1)).any(|j| chars[j..].starts_with(pat))
    };
    let word = |c: Option<&char>| c.is_some_and(|c| c.is_alphanumeric());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let rest = &chars[i..];
        if c == '\\' && i + 1 < chars.len() && chars[i + 1].is_ascii_punctuation() {
            buf.push(chars[i + 1]);
            i += 2;
            continue;
        }
        if c == '`' {
            if let Some(end) = (i + 1..chars.len()).find(|j| chars[*j] == '`') {
                flush(&mut out, &mut buf, style);
                out.push(Span {
                    text: chars[i + 1..end].iter().collect(),
                    style: Style {
                        code: true,
                        ..style
                    },
                    link: None,
                });
                i = end + 1;
                continue;
            }
        }
        if c == '[' {
            if let Some(link) = link_at(&chars, i) {
                flush(&mut out, &mut buf, style);
                out.push(Span {
                    text: link.0,
                    style,
                    link: Some(link.1),
                });
                i = link.2;
                continue;
            }
        }
        if (rest.starts_with(&['h', 't', 't', 'p', ':', '/', '/'])
            || rest.starts_with(&['h', 't', 't', 'p', 's', ':', '/', '/']))
            && !word(i.checked_sub(1).and_then(|j| chars.get(j)))
        {
            let mut end = (i..chars.len())
                .find(|j| chars[*j].is_whitespace())
                .unwrap_or(chars.len());
            while end > i
                && matches!(
                    chars[end - 1],
                    '.' | ',' | ';' | ':' | '!' | '?' | ')' | '>'
                )
            {
                end -= 1;
            }
            let url: String = chars[i..end].iter().collect();
            flush(&mut out, &mut buf, style);
            out.push(Span {
                text: url.clone(),
                style,
                link: Some(url),
            });
            i = end;
            continue;
        }
        let pairs: [(&[char], fn(&mut Style) -> &mut bool); 4] = [
            (&['*', '*'], |s| &mut s.bold),
            (&['_', '_'], |s| &mut s.bold),
            (&['~', '~'], |s| &mut s.strike),
            (&['*'], |s| &mut s.italic),
        ];
        let mut took = false;
        for (pat, flag) in pairs {
            if rest.starts_with(pat) {
                let mut next = style;
                let on = flag(&mut next);
                // one opens when it closes later on, and is not set apart
                let opens = !*on
                    && chars.get(i + pat.len()).is_some_and(|c| !c.is_whitespace())
                    && closes(i + pat.len() + 1, pat);
                if *on || opens {
                    *on = !*on;
                    flush(&mut out, &mut buf, style);
                    style = next;
                    i += pat.len();
                    took = true;
                    break;
                }
            }
        }
        if took {
            continue;
        }
        // `_` sets italic only at a word's edge, so snake_case stays
        if c == '_' {
            let before = word(i.checked_sub(1).and_then(|j| chars.get(j)));
            let after = word(chars.get(i + 1));
            let opens = !style.italic && !before && after && closes(i + 2, &['_']);
            let shuts = style.italic && before && !after;
            if opens || shuts {
                flush(&mut out, &mut buf, style);
                style.italic = !style.italic;
                i += 1;
                continue;
            }
        }
        buf.push(c);
        i += 1;
    }
    flush(&mut out, &mut buf, style);
    out
}

/// A `[text](address)` starting at char `i`: its text, its address and the
/// char after it.
fn link_at(chars: &[char], i: usize) -> Option<(String, String, usize)> {
    let close = (i + 1..chars.len()).find(|j| chars[*j] == ']')?;
    if chars.get(close + 1) != Some(&'(') {
        return None;
    }
    let end = (close + 2..chars.len()).find(|j| chars[*j] == ')')?;
    let url: String = chars[close + 2..end].iter().collect();
    let url = url.trim();
    if url.is_empty() || url.contains(char::is_whitespace) {
        return None;
    }
    Some((
        chars[i + 1..close].iter().collect(),
        url.to_string(),
        end + 1,
    ))
}

/// A line's text without its Markdown marks.
pub fn plain(spans: &[Span]) -> String {
    spans.iter().map(|s| s.text.as_str()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOTE: &str = "Use the **new rate**.\n\n- [x] Count the hours\n- [ ] Fill in the template\n  * [ ] Check the VAT\n[ ] Bare box\n- [ ]\n```\n- [ ] not an item\n```\n1. [X] Numbered";

    #[test]
    fn checklist_lines_are_subtasks() {
        let s = Checklist::read(NOTE).items;
        let texts: Vec<&str> = s.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(
            texts,
            [
                "Count the hours",
                "Fill in the template",
                "Check the VAT",
                "Bare box",
                "Numbered"
            ]
        );
        assert_eq!(
            s.iter().map(|s| s.done).collect::<Vec<_>>(),
            [true, false, false, false, true]
        );
        assert_eq!(progress(NOTE), Some((2, 5)));
        assert_eq!(progress("no list\n- a bullet"), None);
        // a box needs a space after it and some text
        assert_eq!(progress("- [ ]x\n- [ ]   \n- [y] no"), None);
    }

    #[test]
    fn ticking_changes_one_character() {
        let ticked = tick(NOTE, 1, true).unwrap();
        assert!(ticked.contains("- [x] Fill in the template"));
        assert_eq!(ticked.len(), NOTE.len());
        assert_eq!(progress(&ticked), Some((3, 5)));
        let ticked = tick(&ticked, 3, true).unwrap();
        assert!(ticked.contains("\n[x] Bare box"));
        // unticking, an upper-case X too
        let unticked = tick(NOTE, 4, false).unwrap();
        assert!(unticked.ends_with("1. [ ] Numbered"));
        // already so, or no such item
        assert_eq!(tick(NOTE, 0, true), None);
        assert_eq!(tick(NOTE, 9, true), None);
        // the item in the code block is left alone
        assert!(tick(NOTE, 2, true)
            .unwrap()
            .contains("```\n- [ ] not an item"));
        // Windows line ends stay
        assert_eq!(
            tick("- [ ] a\r\n- [ ] b\r\n", 1, true).unwrap(),
            "- [ ] a\r\n- [x] b\r\n"
        );
    }

    #[test]
    fn a_subtask_is_renamed_in_its_line() {
        let n = "Plan\n  - [x] Old words\r\n1. [ ] two\n```\n- [ ] code\n```";
        assert_eq!(
            rename_subtask(n, 0, "  New words ").unwrap(),
            "Plan\n  - [x] New words\r\n1. [ ] two\n```\n- [ ] code\n```"
        );
        assert!(rename_subtask(n, 1, "deux")
            .unwrap()
            .contains("\n1. [ ] deux\n"));
        assert_eq!(rename_subtask("[ ] a", 0, "b").unwrap(), "[ ] b");
        // the same words, none, a line break, or no such item
        assert_eq!(rename_subtask(n, 1, "two"), None);
        assert_eq!(rename_subtask(n, 1, "  "), None);
        assert_eq!(rename_subtask(n, 1, "a\nb"), None);
        assert_eq!(rename_subtask(n, 2, "x"), None);
    }

    #[test]
    fn a_subtask_moves_with_what_is_under_it() {
        let n = "Plan\n- [ ] a\n  - [ ] a1\n  note\n- [x] b\n- [ ] c\nend";
        // c before a
        assert_eq!(
            move_subtask(n, 3, 0).unwrap(),
            "Plan\n- [ ] c\n- [ ] a\n  - [ ] a1\n  note\n- [x] b\nend"
        );
        // a, with a1 and its note, to the end of the checklist
        assert_eq!(
            move_subtask(n, 0, 9).unwrap(),
            "Plan\n- [x] b\n- [ ] c\n- [ ] a\n  - [ ] a1\n  note\nend"
        );
        // a before c
        assert_eq!(
            move_subtask(n, 0, 3).unwrap(),
            "Plan\n- [x] b\n- [ ] a\n  - [ ] a1\n  note\n- [ ] c\nend"
        );
        // nowhere new, or into itself
        assert_eq!(move_subtask(n, 0, 0), None);
        assert_eq!(move_subtask(n, 2, 3), None);
        assert_eq!(move_subtask(n, 0, 1), None);
        assert_eq!(move_subtask(n, 7, 0), None);
    }

    #[test]
    fn a_subtask_is_added_to_the_list_at_the_end() {
        // beside the outermost ones, whatever the last line is under
        assert_eq!(
            add_subtask_at("- [ ] a\n  - [ ] b", None, " c "),
            Some(("- [ ] a\n  - [ ] b\n- [ ] c".into(), 2))
        );
        assert_eq!(add_subtask_at("", None, " "), None);
        assert_eq!(add_subtask("", "Call"), "- [ ] Call");
        assert_eq!(add_subtask("- [ ] One\n", "Two"), "- [ ] One\n- [ ] Two");
        assert_eq!(add_subtask("Some words", "Two"), "Some words\n\n- [ ] Two");
    }

    #[test]
    fn enter_goes_on_with_a_list() {
        let at = |s: &str| s.chars().count();
        // a checklist item: the next one, unticked
        let t = "- [x] Milk\n";
        assert_eq!(
            continue_list(t, at(t)),
            Some(("- [x] Milk\n- [ ] ".into(), 17))
        );
        // indent and a bare box stay
        let t = "  [ ] Eggs\n";
        assert_eq!(continue_list(t, at(t)).unwrap().0, "  [ ] Eggs\n  [ ] ");
        // bullets and numbers
        let t = "* one\n";
        assert_eq!(continue_list(t, at(t)).unwrap().0, "* one\n* ");
        let t = "9) nine\n";
        assert_eq!(continue_list(t, at(t)).unwrap().0, "9) nine\n10) ");
        // in the middle of the text
        let t = "- [ ] a\nrest";
        assert_eq!(
            continue_list(t, 8),
            Some(("- [ ] a\n- [ ] rest".into(), 14))
        );
        // an empty item ends the list
        let t = "- [ ] a\n- [ ] \n";
        assert_eq!(continue_list(t, at(t)), Some(("- [ ] a\n".into(), 8)));
        // not after a list, nor in code
        assert_eq!(continue_list("words\n", 6), None);
        assert_eq!(continue_list("```\n- a\n", 8), None);
        assert_eq!(continue_list("- a", 3), None);
    }

    #[test]
    fn a_note_reads_as_blocks() {
        // a list as deep as it is written, and code from an item's own line
        let deep: String = (0..40)
            .map(|n| format!("{}- [ ] x\n", " ".repeat(n * 2)))
            .collect();
        assert!(matches!(blocks(&deep)[39], Block::Item { depth: 39, .. }));
        let b = blocks("- ```\n  a\n  ```\n1. b");
        assert_eq!(b[1], Block::Code(vec!["  a".into()]));
        assert!(matches!(&b[2], Block::Item { depth: 0, .. }));
        let b = blocks("# Plan\n- [ ] a\n  - b\n2. c\n> said\n---\n\n```\nx = 1\n```\nplain");
        assert!(matches!(&b[0], Block::Heading { level: 1, .. }));
        assert!(matches!(
            &b[1],
            Block::Item {
                depth: 0,
                mark: Mark::Check {
                    done: false,
                    index: 0
                },
                ..
            }
        ));
        assert!(matches!(
            &b[2],
            Block::Item {
                depth: 1,
                mark: Mark::Bullet,
                ..
            }
        ));
        assert!(matches!(&b[3], Block::Item { mark: Mark::Number(n), .. } if n == "2."));
        assert!(matches!(&b[4], Block::Quote(_)));
        assert_eq!(b[5], Block::Rule);
        assert_eq!(b[6], Block::Blank);
        assert_eq!(b[7], Block::Code(vec!["x = 1".into()]));
        assert!(matches!(&b[8], Block::Line(s) if plain(s) == "plain"));
    }

    #[test]
    fn inline_marks_set_the_style() {
        let s =
            inline("a **b** *c* ~~d~~ `e*f` snake_case _g_ [h](https://x.y) see https://k.l/m.");
        let styled = |t: &str| s.iter().find(|s| s.text == t).cloned().unwrap();
        assert!(styled("b").style.bold);
        assert!(styled("c").style.italic);
        assert!(styled("d").style.strike);
        assert!(styled("e*f").style.code);
        assert!(styled("g").style.italic);
        assert_eq!(styled("h").link.as_deref(), Some("https://x.y"));
        assert_eq!(
            styled("https://k.l/m").link.as_deref(),
            Some("https://k.l/m")
        );
        assert_eq!(plain(&s), "a b c d e*f snake_case g h see https://k.l/m.");
        // a lone star, and an escaped one, stay as written
        assert_eq!(plain(&inline("2 * 3 and \\*4\\*")), "2 * 3 and *4*");
    }
}
