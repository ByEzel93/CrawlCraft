//! Rules written as one line of text, as the search field above the main table takes them:
//! `([Address] Contains 'shop' And [Word Count] Less Than '200') Or [Title 1] Is Empty`.

use crate::query::{Op, Rule};

/// Operators in words and as a sign.
const OPS: [(Op, &str, &str); 8] = [
    (Op::Contains, "Contains", "~"),
    (Op::Equals, "Equals", "="),
    (Op::StartsWith, "Starts With", "{"),
    (Op::EndsWith, "Ends With", "}"),
    (Op::MatchesRegex, "Matches Regex", ":"),
    (Op::GreaterThan, "Greater Than", ">"),
    (Op::LessThan, "Less Than", "<"),
    (Op::IsEmpty, "Is Empty", ""),
];

/// Writes rule groups as text, with fields called what `name` makes of them.
pub fn write(groups: &[Vec<Rule>], name: impl Fn(&str) -> String) -> String {
    let rule = |r: &Rule| {
        let field = escape(&name(&r.field), &['[', ']']);
        let not = if r.not { "Not " } else { "" };
        let op = OPS.iter().find(|o| o.0 == r.op).map_or("", |o| o.1);
        let case = if r.case_sensitive { "^" } else { "" };
        let value = if r.op == Op::IsEmpty { String::new() } else { format!(" {case}'{}'", escape(&r.value, &['\''])) };
        format!("[{field}] {not}{op}{value}")
    };
    let groups = groups.iter().filter(|g| !g.is_empty()).map(|g| {
        let all = g.iter().map(rule).collect::<Vec<_>>().join(" And ");
        if g.len() > 1 { format!("({all})") } else { all }
    });
    groups.collect::<Vec<_>>().join(" Or ")
}

/// Reads rule groups from text; `None` when it isn't written as rules at all. `field` finds the
/// field called by a name. A text that starts as rules and goes wrong is an error.
pub fn read(text: &str, field: impl Fn(&str) -> Option<String>) -> Result<Option<Vec<Vec<Rule>>>, String> {
    let mut r = Reader { rest: text, rules: 0 };
    let mut groups = Vec::new();
    let whole = loop {
        match r.group() {
            Some(g) => groups.push(g),
            None => break false,
        }
        if !r.joined("or", "|") {
            break r.rest.trim().is_empty();
        }
    };
    if !whole {
        return if r.rules == 0 { Ok(None) } else { Err("Join rules with And or Or, and put each text in quotes".into()) };
    }
    for rule in groups.iter_mut().flatten() {
        rule.field = field(&rule.field).ok_or_else(|| format!("There is no column or filter: {}", rule.field))?;
    }
    Ok(Some(groups))
}

fn escape(s: &str, special: &[char]) -> String {
    s.chars().flat_map(|c| (c == '\\' || special.contains(&c)).then_some('\\').into_iter().chain([c])).collect()
}

struct Reader<'a> {
    rest: &'a str,
    /// Whole rules read so far.
    rules: usize,
}

impl Reader<'_> {
    fn sign(&mut self, sign: &str) -> bool {
        match self.rest.trim_start().strip_prefix(sign) {
            Some(rest) if !sign.is_empty() => {
                self.rest = rest;
                true
            }
            _ => false,
        }
    }

    /// Takes `words` in any letter case, with any spaces between them.
    fn words(&mut self, words: &str) -> bool {
        let mut rest = self.rest;
        for word in words.split(' ') {
            rest = rest.trim_start();
            match rest.split_at_checked(word.len()) {
                Some((head, tail)) if head.eq_ignore_ascii_case(word) && !tail.starts_with(char::is_alphanumeric) => rest = tail,
                _ => return false,
            }
        }
        self.rest = rest;
        true
    }

    fn joined(&mut self, word: &str, sign: &str) -> bool {
        self.words(word) || self.sign(sign)
    }

    /// Text up to `end`; a backslash before `end`, `open` or another backslash keeps it as it is.
    /// With `open`, pairs of the two belong to the text.
    fn until(&mut self, open: Option<char>, end: char) -> Option<String> {
        let mut out = String::new();
        let mut depth = 0;
        let mut chars = self.rest.char_indices().peekable();
        while let Some((i, c)) = chars.next() {
            if c == '\\'
                && let Some((_, next)) = chars.next_if(|(_, n)| *n == '\\' || *n == end || Some(*n) == open)
            {
                out.push(next);
                continue;
            }
            if c == end && depth == 0 {
                self.rest = &self.rest[i + c.len_utf8()..];
                return Some(out);
            }
            if c == end {
                depth -= 1;
            } else if Some(c) == open {
                depth += 1;
            }
            out.push(c);
        }
        None
    }

    fn group(&mut self) -> Option<Vec<Rule>> {
        let open = self.sign("(");
        let mut rules = vec![self.rule()?];
        while self.joined("and", "&") {
            rules.push(self.rule()?);
        }
        (!open || self.sign(")")).then_some(rules)
    }

    /// One rule, its field still the name that was written.
    fn rule(&mut self) -> Option<Rule> {
        let before = self.joined("not", "!");
        let field = self.sign("[").then(|| self.until(Some('['), ']'))??.trim().to_string();
        let after = self.joined("not", "!");
        let op = OPS.iter().find(|(_, words, sign)| self.joined(words, sign)).map(|o| o.0).or_else(|| self.words("matches").then_some(Op::MatchesRegex))?;
        let mut rule = Rule { field, op, not: before != after, value: String::new(), case_sensitive: false };
        if op != Op::IsEmpty {
            rule.case_sensitive = self.sign("^");
            rule.value = self.sign("'").then(|| self.until(None, '\''))??;
        }
        self.rules += 1;
        Some(rule)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(field: &str, not: bool, op: Op, value: &str) -> Rule {
        Rule { field: field.into(), op, not, value: value.into(), case_sensitive: false }
    }

    fn known(text: &str) -> Result<Option<Vec<Vec<Rule>>>, String> {
        read(text, |name| (name != "Nothing").then(|| name.to_string()))
    }

    #[test]
    fn what_is_written_is_read_back() {
        let groups = vec![
            vec![rule("Address", false, Op::Contains, "it's \\d"), Rule { case_sensitive: true, ..rule("Title 1", true, Op::MatchesRegex, "^a\\'") }],
            vec![rule("Price [€] \\", true, Op::IsEmpty, "")],
            vec![rule("Word Count", false, Op::LessThan, "200"), rule("Word Count", false, Op::GreaterThan, "")],
        ];
        let text = write(&groups, str::to_string);
        assert!(text.starts_with(r"([Address] Contains 'it\'s \\d' And [Title 1] Not Matches Regex ^'"), "{text}");
        assert_eq!(known(&text), Ok(Some(groups)));
    }

    #[test]
    fn signs_and_any_letter_case_are_read_too() {
        let wanted = vec![vec![rule("A", false, Op::StartsWith, "x"), rule("B [1]", true, Op::Equals, "2")], vec![rule("C", true, Op::EndsWith, "y")]];
        assert_eq!(known("[A]{'x'&[B [1]]!='2'|![C]}'y'"), Ok(Some(wanted.clone())));
        assert_eq!(known("[A] starts  WITH 'x' and not [B [1]] equals '2' or ([C] not ends with 'y') "), Ok(Some(wanted)));
        assert_eq!(known(r"[A] matches '\d'"), Ok(Some(vec![vec![rule("A", false, Op::MatchesRegex, r"\d")]])));
    }

    #[test]
    fn other_texts_are_no_rules_and_broken_rules_an_error() {
        for plain in ["shop", "/[a-z]+/", "[Address]", "not here", "[Address] contains shop", "(é", "é"] {
            assert_eq!(known(plain), Ok(None), "{plain}");
        }
        for broken in ["[A] = 'x' And", "[A] = 'x' [B] = 'y'", "([A] = 'x'", "[A] = 'x' Or shop", "[Nothing] = 'x'"] {
            assert!(known(broken).is_err(), "{broken}");
        }
    }
}
