//! Two texts side by side, line by line: what rendering changed on a page, or where two pages differ.

use std::ops::Range;
use std::time::{Duration, Instant};

use similar::{Algorithm, DiffOp};

/// How long a comparison looks for the shortest list of changes; after it, a coarser one will do.
const PATIENCE: Duration = Duration::from_millis(500);
/// The unchanged lines kept around a change.
pub const AROUND: usize = 3;
/// A longer line isn't compared word by word, in bytes.
const LONGEST: usize = 100_000;

/// A row of the comparison, with the numbers of its lines.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    Same(usize, usize),
    /// Either side may have no line here.
    Changed(Option<usize>, Option<usize>),
    /// Unchanged lines left out.
    Gap(usize),
}

/// The changes between two lists of lines, each with `around` unchanged lines on either side, and
/// empty when nothing differs; or all lines, when `around` is `None`.
pub fn rows(old: &[&str], new: &[&str], around: Option<usize>) -> Vec<Row> {
    let ops = similar::capture_diff_slices_deadline(Algorithm::Myers, old, new, Some(Instant::now() + PATIENCE));
    let mut out = Vec::new();
    let mut shown = 0;
    let groups = match around {
        Some(n) => similar::group_diff_ops(ops, n),
        None => vec![ops],
    };
    for group in groups {
        let start = group.first().map_or(0, |op| op.old_range().start);
        if start > shown {
            out.push(Row::Gap(start - shown));
        }
        for op in &group {
            let (a, b) = (op.old_range(), op.new_range());
            shown = a.end;
            if matches!(op, DiffOp::Equal { .. }) {
                out.extend(a.zip(b).map(|(i, j)| Row::Same(i, j)));
            } else {
                let longest = a.len().max(b.len());
                let at = |r: &Range<usize>, i: usize| (i < r.len()).then(|| r.start + i);
                out.extend((0..longest).map(|i| Row::Changed(at(&a, i), at(&b, i))));
            }
        }
    }
    if shown < old.len() && !out.is_empty() {
        out.push(Row::Gap(old.len() - shown));
    }
    out
}

/// The parts of two lines that differ, by word; white space makes no difference.
pub fn words(old: &str, new: &str) -> [Vec<Range<usize>>; 2] {
    if old.len().max(new.len()) > LONGEST {
        return [old, new].map(|line| std::iter::once(0..line.len()).collect());
    }
    let at = [old, new].map(|line| line.split_whitespace().map(|w| w.as_ptr() as usize - line.as_ptr() as usize).collect::<Vec<_>>());
    let list = [old, new].map(|line| line.split_whitespace().collect::<Vec<_>>());
    let ops = similar::capture_diff_slices_deadline(Algorithm::Myers, &list[0], &list[1], Some(Instant::now() + PATIENCE));
    let changed = ops.iter().filter(|op| !matches!(op, DiffOp::Equal { .. }));
    let mut out = [Vec::new(), Vec::new()];
    for op in changed {
        for (side, r) in [op.old_range(), op.new_range()].into_iter().enumerate().filter(|(_, r)| !r.is_empty()) {
            let last = r.end - 1;
            let (Some(starts), Some(words), Some(kept)) = (at.get(side), list.get(side), out.get_mut(side)) else { continue };
            let (Some(&from), Some(&to), Some(word)) = (starts.get(r.start), starts.get(last), words.get(last)) else { continue };
            kept.push(from..to + word.len());
        }
    }
    out
}

/// HTML with a line for each element, so a page written in one line can be compared too.
pub fn tag_lines(html: &str) -> Vec<&str> {
    let mut out = Vec::new();
    for line in html.lines() {
        let mut from = 0;
        for (at, _) in line.match_indices('<') {
            let opens = line[at + 1..].starts_with(|c: char| c.is_ascii_alphabetic() || c == '!');
            if opens && at > from {
                out.push(line[from..at].trim());
                from = at;
            }
        }
        out.push(line[from..].trim());
    }
    out.retain(|l| !l.is_empty());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_stand_beside_each_other_with_a_few_lines_around() {
        let old: Vec<String> = (0..20).map(|i| format!("line {i}")).collect();
        let mut new = old.clone();
        new[10] = "other".into();
        new.insert(11, "more".into());
        let of = |v: &[String]| v.iter().map(String::as_str).collect::<Vec<_>>().join("\n");
        let (a, b) = (of(&old), of(&new));
        let (a, b): (Vec<&str>, Vec<&str>) = (a.lines().collect(), b.lines().collect());
        let got = rows(&a, &b, Some(AROUND));
        assert_eq!(got[0], Row::Gap(7));
        assert_eq!(got[1], Row::Same(7, 7));
        assert_eq!(got[4..6], [Row::Changed(Some(10), Some(10)), Row::Changed(None, Some(11))]);
        assert_eq!(got[6..], [Row::Same(11, 12), Row::Same(12, 13), Row::Same(13, 14), Row::Gap(6)]);
        assert!(rows(&a, &a, Some(AROUND)).is_empty());
        assert_eq!((rows(&a, &b, None).len(), rows(&a, &a, None).len()), (21, 20), "or all lines");
    }

    #[test]
    fn the_words_that_differ_are_found_in_a_line() {
        let (a, b) = ("Kırmızı  ayakkabı, 120 TL", "Mavi ayakkabı, 120 TL şimdi indirimde");
        let [old, new] = words(a, b);
        assert_eq!(old.iter().map(|r| &a[r.clone()]).collect::<Vec<_>>(), ["Kırmızı"]);
        assert_eq!(new.iter().map(|r| &b[r.clone()]).collect::<Vec<_>>(), ["Mavi", "şimdi indirimde"]);
        assert!(words("a  b", "a b").iter().all(Vec::is_empty));
    }

    #[test]
    fn a_page_in_one_line_gets_a_line_for_each_element() {
        assert_eq!(tag_lines("<html><body><p>a < b</p>\n\n  <p>c</p></body>"), ["<html>", "<body>", "<p>a < b</p>", "<p>c</p></body>"]);
    }
}
