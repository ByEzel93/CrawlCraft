//! Two texts side by side, line by line: what rendering changed on a page.

use std::time::{Duration, Instant};

use similar::{Algorithm, DiffOp};

/// How long a comparison looks for the shortest list of changes; after it, a coarser one will do.
const PATIENCE: Duration = Duration::from_millis(500);
/// The unchanged lines kept around a change.
const AROUND: usize = 3;

/// A row of the comparison, with the numbers of its lines.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    Same(usize, usize),
    /// Either side may have no line here.
    Changed(Option<usize>, Option<usize>),
    /// Unchanged lines left out.
    Gap(usize),
}

/// The changes between two lists of lines, each with a few unchanged lines around it. Empty when
/// nothing differs.
pub fn rows(old: &[&str], new: &[&str]) -> Vec<Row> {
    let ops = similar::capture_diff_slices_deadline(Algorithm::Myers, old, new, Some(Instant::now() + PATIENCE));
    let mut out = Vec::new();
    let mut shown = 0;
    for group in similar::group_diff_ops(ops, AROUND) {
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
                let at = |r: &std::ops::Range<usize>, i: usize| (i < r.len()).then(|| r.start + i);
                out.extend((0..longest).map(|i| Row::Changed(at(&a, i), at(&b, i))));
            }
        }
    }
    if shown < old.len() && !out.is_empty() {
        out.push(Row::Gap(old.len() - shown));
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
        let got = rows(&a, &b);
        assert_eq!(got[0], Row::Gap(7));
        assert_eq!(got[1], Row::Same(7, 7));
        assert_eq!(got[4..6], [Row::Changed(Some(10), Some(10)), Row::Changed(None, Some(11))]);
        assert_eq!(got[6..], [Row::Same(11, 12), Row::Same(12, 13), Row::Same(13, 14), Row::Gap(6)]);
        assert!(rows(&a, &a).is_empty());
    }

    #[test]
    fn a_page_in_one_line_gets_a_line_for_each_element() {
        assert_eq!(tag_lines("<html><body><p>a < b</p>\n\n  <p>c</p></body>"), ["<html>", "<body>", "<p>a < b</p>", "<p>c</p></body>"]);
    }
}
