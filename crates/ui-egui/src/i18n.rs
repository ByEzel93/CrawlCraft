//! Interface text goes through [`tr`] with English as the key. Each other language has a catalog in
//! `assets/i18n/<code>.tsv` (one `English<TAB>translation` pair a line, `#` for comments).
//!
//! Keys with numbers in them ("Over 60 Characters") are looked up a second time with every run of
//! digits replaced by `{}` ("Over {} Characters"), and the numbers are put back in order, so a
//! threshold change needs no new catalog line. A missing translation shows in English.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};

/// An interface language.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    English,
    Turkish,
}

impl Lang {
    pub const ALL: [Lang; 2] = [Lang::English, Lang::Turkish];

    /// The language's name in that language (shown as is in every language).
    pub fn native_name(self) -> &'static str {
        match self {
            Lang::English => "English",
            Lang::Turkish => "Türkçe",
        }
    }

    /// The BCP 47 code: `en`, `tr`.
    pub fn code(self) -> &'static str {
        match self {
            Lang::English => "en",
            Lang::Turkish => "tr",
        }
    }

    pub fn from_code(code: &str) -> Option<Lang> {
        let primary = code.split(['-', '_', '.']).next().unwrap_or("").to_ascii_lowercase();
        Lang::ALL.into_iter().find(|l| l.code() == primary)
    }

    fn index(self) -> u8 {
        match self {
            Lang::English => 0,
            Lang::Turkish => 1,
        }
    }

    fn from_index(i: u8) -> Lang {
        if i == 1 { Lang::Turkish } else { Lang::English }
    }
}

static LANG: AtomicU8 = AtomicU8::new(0);
/// Goes up on every language change, so menus built from text know to rebuild.
static GENERATION: AtomicU64 = AtomicU64::new(0);

pub fn language() -> Lang {
    Lang::from_index(LANG.load(Ordering::Relaxed))
}

pub fn set_language(lang: Lang) {
    if language() != lang {
        LANG.store(lang.index(), Ordering::Relaxed);
        GENERATION.fetch_add(1, Ordering::Relaxed);
    }
}

pub fn generation() -> u64 {
    GENERATION.load(Ordering::Relaxed)
}

/// The language to start in: the saved choice, else the system's if we have it, else English.
pub fn initial_language() -> Lang {
    if let Some(l) = settings_path().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|s| Lang::from_code(s.trim())) {
        return l;
    }
    system_language()
}

/// The system's language, if we have it, else English.
fn system_language() -> Lang {
    sys_locale::get_locales().find_map(|l| Lang::from_code(&l)).unwrap_or(Lang::English)
}

/// Whether no language was chosen, so the app follows the system's.
pub fn follows_system() -> bool {
    settings_path().is_none_or(|p| !p.exists())
}

/// Follows the system's language from now on: forgets the saved choice.
pub fn choose_system_language() -> Result<(), String> {
    set_language(system_language());
    match settings_path() {
        Some(p) if p.exists() => std::fs::remove_file(p).map_err(|e| e.to_string()),
        _ => Ok(()),
    }
}

/// Switches the language and remembers the choice for the next start.
pub fn choose_language(lang: Lang) -> Result<(), String> {
    set_language(lang);
    let path = settings_path().ok_or_else(|| "No home folder to save the language in.".to_string())?;
    crawlcraft_engine::session::write_whole(&path, lang.code().as_bytes())
}

fn settings_path() -> Option<PathBuf> {
    settings_file("language")
}

/// A file in the app's settings folder.
pub fn settings_file(name: &str) -> Option<PathBuf> {
    app_folder().map(|d| d.join(name))
}

/// The app's own folder. Tests have one of their own, so that they leave the person's files alone.
pub(crate) fn app_folder() -> Option<PathBuf> {
    #[cfg(test)]
    crawlcraft_engine::library::set_app_folder(std::env::temp_dir().join(format!("crawlcraft-app-{}", std::process::id())));
    crawlcraft_engine::library::app_folder()
}

type Catalog = HashMap<&'static str, &'static str>;

fn parse(text: &'static str) -> Catalog {
    text.lines().filter(|l| !l.trim_start().starts_with('#')).filter_map(|l| l.split_once('\t')).filter(|(k, v)| !k.is_empty() && !v.is_empty()).collect()
}

fn catalog(lang: Lang) -> Option<&'static Catalog> {
    static TR: OnceLock<Catalog> = OnceLock::new();
    match lang {
        Lang::English => None,
        Lang::Turkish => Some(TR.get_or_init(|| parse(include_str!("../assets/i18n/tr.tsv")))),
    }
}

/// Splits `s` into a template (digit runs replaced by `{}`) and the numbers taken out.
fn template(s: &str) -> (String, Vec<String>) {
    let mut t = String::with_capacity(s.len());
    let mut nums = Vec::new();
    let mut cur = String::new();
    for c in s.chars() {
        if c.is_ascii_digit() {
            cur.push(c);
        } else {
            if !cur.is_empty() {
                nums.push(std::mem::take(&mut cur));
                t.push_str("{}");
            }
            t.push(c);
        }
    }
    if !cur.is_empty() {
        nums.push(cur);
        t.push_str("{}");
    }
    (t, nums)
}

fn fill(t: &str, nums: &[String]) -> String {
    // "{}" takes the next number in order; "{N}" takes number N, for languages that put
    // the numbers in another order. Every placeholder moves the "next" count on.
    let mut out = String::with_capacity(t.len() + 8);
    let mut rest = t;
    let mut next = 0;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let Some(close) = after.find('}') else {
            out.push_str(&rest[open..]);
            return out;
        };
        let inner = &after[..close];
        let index = if inner.is_empty() { Some(next) } else { inner.parse::<usize>().ok() };
        match index.and_then(|i| nums.get(i)) {
            Some(n) => out.push_str(n),
            None => out.push_str(&rest[open..open + close + 2]),
        }
        next += 1;
        rest = &after[close + 1..];
    }
    out.push_str(rest);
    out
}

/// The text for `english` in `lang`.
pub fn tr_in(lang: Lang, english: &str) -> String {
    let Some(cat) = catalog(lang) else { return english.to_string() };
    if let Some(t) = cat.get(english) {
        return (*t).to_string();
    }
    let (t, nums) = template(english);
    if !nums.is_empty()
        && let Some(found) = cat.get(t.as_str())
    {
        return fill(found, &nums);
    }
    // The link providers': "<provider> <metric> - <level>".
    for provider in [crawlcraft_core::majestic::HEADING, crawlcraft_core::ahrefs::HEADING] {
        if let Some((what, level)) = english.strip_prefix(provider).and_then(|rest| rest.rsplit_once(" - ")) {
            return format!("{provider}{} - {}", tr_in(lang, what), tr_in(lang, level));
        }
    }
    // Moz's: "Moz <metric>".
    if let Some(what) = english.strip_prefix(crawlcraft_core::moz::HEADING).filter(|w| crawlcraft_core::moz::Metric::ALL.iter().any(|m| m.label() == *w)) {
        return format!("{}{}", crawlcraft_core::moz::HEADING, tr_in(lang, what));
    }
    // Google Analytics' columns are named after its metrics.
    english
        .strip_prefix(crawlcraft_core::analytics::HEADING)
        .map_or_else(|| english.to_string(), |metric| format!("{}{}", crawlcraft_core::analytics::HEADING, tr_in(lang, metric)))
}

/// A table cell in the interface language: columns whose values are fixed words (indexability,
/// status) are translated; addresses, titles and other page text are shown as they are.
pub fn cell(col: crawlcraft_core::Column, value: String) -> String {
    use crawlcraft_core::Column as C;
    use crawlcraft_core::url_inspection::Detail;
    match col {
        C::Compared(_, c) => cell(*c, value),
        C::IndexabilityStatus => value.split(',').map(tr).collect::<Vec<_>>().join(", "),
        C::Indexability | C::Status | C::Readability | C::RedirectType if !value.is_empty() => tr(&value),
        C::PageSpeedStatus => message(&value),
        C::Majestic(crawlcraft_core::majestic::Cell::Status)
        | C::Ahrefs(crawlcraft_core::ahrefs::Cell::Status)
        | C::Moz(crawlcraft_core::moz::Cell::Status) => message(&value),
        C::Inspection(Detail::MobileIssues) => value.split(", ").map(tr).collect::<Vec<_>>().join(", "),
        C::Inspection(Detail::Error) => problem(&value),
        C::Inspection(d) if d.fixed() && !value.is_empty() => tr(&value),
        // "Success", or each failed prompt's name with the reason.
        C::AiStatus => value
            .split("; ")
            .map(|one| one.split_once(": ").map_or_else(|| tr(one), |(name, why)| format!("{name}: {}", problem(why))))
            .collect::<Vec<_>>()
            .join("; "),
        C::CheckedLanguage => match value.strip_suffix(" (no dictionary)") {
            Some(tag) => tr_args("{0} (no dictionary)", &[tag]),
            None => value,
        },
        C::PageSpeed(m) if !m.numeric() => tr(&value),
        _ => value,
    }
}

/// The text for `english` in the interface language.
pub fn tr(english: &str) -> String {
    tr_in(language(), english)
}

/// A problem's explanation followed by what it is about: "Invalid regular expression: (".
pub fn problem(msg: &str) -> String {
    let whole = tr(msg);
    match msg.split_once(": ") {
        Some((why, what)) if whole == msg => format!("{}: {what}", tr(why)),
        _ => whole,
    }
}

/// A status message from the engine: the words before the first address or path are translated
/// (numbers kept), the address or path is shown as it is.
pub fn message(msg: &str) -> String {
    let cut = msg.find(" http").or_else(|| msg.find(" /")).or_else(|| msg.find(" ~"));
    match cut {
        Some(i) => format!("{} {}", tr(&msg[..i]), &msg[i + 1..]),
        None => tr(msg),
    }
}

/// [`tr`], with `{0}`, `{1}`... in the translation filled in from `args`. Each argument is put in
/// during one pass over the translation, so a value that contains a placeholder is shown as it is.
pub fn tr_args(english: &str, args: &[&str]) -> String {
    let t = tr(english);
    let mut out = String::with_capacity(t.len());
    let mut rest = t.as_str();
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let Some(close) = after.find('}') else {
            out.push_str(&rest[open..]);
            return out;
        };
        match after[..close].parse::<usize>().ok().and_then(|i| args.get(i)) {
            Some(a) => out.push_str(a),
            None => out.push_str(&rest[open..open + close + 2]),
        }
        rest = &after[close + 1..];
    }
    out.push_str(rest);
    out
}

/// A number with `places` decimals, written with the interface language's decimal mark
/// ("99.43" in English, "99,43" in Turkish).
pub fn decimal(v: f64, places: usize) -> String {
    let s = format!("{v:.places$}");
    match language() {
        Lang::Turkish => s.replace('.', ","),
        Lang::English => s,
    }
}

/// `text` folded for a search in `lang`: lowercased, with Turkish's dotted and dotless I kept apart
/// (`İ` is `i`, `I` is `ı`), so that "içerik" finds "İçerik".
fn fold_in(lang: Lang, text: &str) -> String {
    match lang {
        Lang::English => text.to_lowercase(),
        Lang::Turkish => text.replace('İ', "i").replace('I', "ı").to_lowercase(),
    }
}

/// Whether `text` matches the search `query` in `lang`. The plain lowercase match counts too, so a
/// word the catalog leaves in English still matches the letters typed for it.
pub fn search_matches_in(lang: Lang, text: &str, query: &str) -> bool {
    text.to_lowercase().contains(&query.to_lowercase()) || fold_in(lang, text).contains(&fold_in(lang, query))
}

/// [`search_matches_in`] in the interface language.
pub fn search_matches(text: &str, query: &str) -> bool {
    search_matches_in(language(), text, query)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tests_keep_out_of_the_persons_own_files() {
        let shell = crate::Shell::default();
        for folder in [settings_file("recent.json"), shell.app.library_folder()] {
            assert!(folder.as_ref().is_some_and(|f| f.starts_with(std::env::temp_dir())), "{folder:?}");
        }
    }

    #[test]
    fn a_translation_can_reorder_the_numbers() {
        // Turkish names the total before the completed count.
        let out = tr_in(Lang::Turkish, "Completed 120 of 500 (24%) 380 Remaining");
        let (total, done) = (out.find("500"), out.find("120"));
        assert!(total.is_some() && done.is_some() && total < done, "{out}");
        assert!(out.contains("380"), "{out}");
    }

    #[test]
    fn startup_messages_are_in_the_catalogue() {
        // The messages shown when `--segment` or `--list` cannot be used at startup.
        for english in ["There is no segment {0}", "Couldn't read {0}: {1}"] {
            let out = tr_in(Lang::Turkish, english);
            assert_ne!(out, english);
            assert!(out.contains("{0}"), "{out}");
        }
    }

    #[test]
    fn numbers_move_into_the_translated_template() {
        // A threshold the catalog has no line for still translates, with its number kept.
        let out = tr_in(Lang::Turkish, "Over 61 Characters");
        assert_ne!(out, "Over 61 Characters");
        assert!(out.contains("61"));
    }

    #[test]
    fn an_argument_is_not_filled_in_again() {
        // The first argument looks like the second placeholder; it must be shown as it is.
        assert_eq!(tr_args("{0} of {1}", &["{1}", "x"]), "{1} of x");
    }

    #[test]
    fn unknown_text_stays_english() {
        assert_eq!(tr_in(Lang::Turkish, "zz no such key zz"), "zz no such key zz");
    }

    #[test]
    fn a_turkish_search_folds_the_capital_dotted_i() {
        assert_eq!(fold_in(Lang::Turkish, "İstanbul"), "istanbul");
        assert!(search_matches_in(Lang::Turkish, "İçerik", "içerik"));
    }

    #[test]
    fn an_english_word_still_matches_its_letters_in_turkish() {
        assert!(search_matches_in(Lang::Turkish, "Indexability", "index"));
        assert!(search_matches_in(Lang::English, "Content", "CONT"));
    }
}
