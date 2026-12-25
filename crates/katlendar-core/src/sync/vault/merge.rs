//! Bringing changes of two sides together, line by line.

/// For each line of `a`, the line of `b` it stayed as, in order.
fn kept(a: &[&str], b: &[&str]) -> Vec<Option<usize>> {
    let mut out = vec![None; a.len()];
    let head = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let tail = a[head..]
        .iter()
        .rev()
        .zip(b[head..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    for (i, o) in out.iter_mut().enumerate().take(head) {
        *o = Some(i);
    }
    for i in 0..tail {
        out[a.len() - 1 - i] = Some(b.len() - 1 - i);
    }
    // the longest common run of lines between the two, where it is not too
    // much work; otherwise the middle counts as changed as a whole
    let (ma, mb) = (&a[head..a.len() - tail], &b[head..b.len() - tail]);
    if ma.is_empty() || mb.is_empty() || ma.len() * mb.len() > 4_000_000 {
        return out;
    }
    let w = mb.len() + 1;
    let mut len = vec![0u32; (ma.len() + 1) * w];
    for i in (0..ma.len()).rev() {
        for j in (0..mb.len()).rev() {
            len[i * w + j] = if ma[i] == mb[j] {
                len[(i + 1) * w + j + 1] + 1
            } else {
                len[(i + 1) * w + j].max(len[i * w + j + 1])
            };
        }
    }
    let (mut i, mut j) = (0, 0);
    while i < ma.len() && j < mb.len() {
        if ma[i] == mb[j] {
            out[head + i] = Some(head + j);
            i += 1;
            j += 1;
        } else if len[(i + 1) * w + j] >= len[i * w + j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    out
}

/// One line of the merged text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Merged {
    /// line `n` of theirs, to be left as it is
    Theirs(usize),
    /// a line changed or added on our side, and the line of theirs it
    /// stands in place of, if there is just one
    Ours(String, Option<usize>),
}

/// `base` as both sides knew it, with what `ours` and `theirs` changed
/// since. None when both changed the same place in different ways.
pub fn merge(base: &[&str], ours: &[&str], theirs: &[&str]) -> Option<Vec<Merged>> {
    let (in_ours, in_theirs) = (kept(base, ours), kept(base, theirs));
    let mut out = vec![];
    let (mut b, mut o, mut t) = (0, 0, 0);
    loop {
        // the next line both sides still have ends this stretch
        let next = (b..base.len()).find(|i| in_ours[*i].is_some() && in_theirs[*i].is_some());
        let (be, oe, te) = match next {
            Some(i) => (i, in_ours[i]?, in_theirs[i]?),
            None => (base.len(), ours.len(), theirs.len()),
        };
        let (sb, so, st) = (&base[b..be], &ours[o..oe], &theirs[t..te]);
        if so == sb || so == st {
            out.extend((t..te).map(Merged::Theirs));
        } else if st == sb {
            // only ours changed: lines that stayed are taken from theirs
            let stay = kept(so, st);
            for (i, line) in so.iter().enumerate() {
                out.push(match stay[i] {
                    Some(n) => Merged::Theirs(t + n),
                    None => {
                        let one = (so.len() == st.len()).then_some(t + i);
                        Merged::Ours(line.to_string(), one)
                    }
                });
            }
        } else if so.len() == sb.len() && st.len() == sb.len() {
            // neighbouring lines, each changed on one side at most
            for (i, line) in so.iter().enumerate() {
                out.push(if *line == sb[i] || *line == st[i] {
                    Merged::Theirs(t + i)
                } else if st[i] == sb[i] {
                    Merged::Ours(line.to_string(), Some(t + i))
                } else {
                    return None;
                });
            }
        } else {
            return None;
        }
        if next.is_none() {
            return Some(out);
        }
        out.push(Merged::Theirs(te));
        (b, o, t) = (be + 1, oe + 1, te + 1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ours in capitals, to tell the sides apart.
    fn merged(base: &'static str, ours: &'static str, theirs: &'static str) -> Option<String> {
        let l = |s: &'static str| s.split(' ').collect::<Vec<_>>();
        let t = l(theirs);
        let m = merge(&l(base), &l(ours), &t)?;
        Some(
            m.iter()
                .map(|x| match x {
                    Merged::Theirs(n) => t[*n].to_string(),
                    Merged::Ours(s, _) => s.to_uppercase(),
                })
                .collect::<Vec<_>>()
                .join(" "),
        )
    }

    #[test]
    fn changes_in_different_places_come_together() {
        assert_eq!(merged("a b c", "a x c", "a b c").unwrap(), "a X c");
        assert_eq!(merged("a b c", "a b c", "a y c d").unwrap(), "a y c d");
        assert_eq!(merged("a b c d", "a x c d", "a b c y").unwrap(), "a X c y");
        // neighbours
        assert_eq!(merged("a b c d", "a x c d", "a b y d").unwrap(), "a X y d");
        // added here, removed there
        assert_eq!(merged("a b c d", "n a b c d", "a b d").unwrap(), "N a b d");
        assert_eq!(merged("a b c", "c a b", "a b c").unwrap(), "C a b");
    }

    #[test]
    fn the_same_change_twice_is_one() {
        assert_eq!(merged("a b", "a x", "a x").unwrap(), "a x");
    }

    #[test]
    fn different_changes_in_one_place_do_not_merge() {
        assert_eq!(merged("a b c", "a x c", "a y c"), None);
        assert_eq!(merged("a b c", "a c", "a y c"), None);
    }
}
