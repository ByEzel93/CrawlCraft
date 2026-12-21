//! Spelling & Grammar: checks a page's text, downloads the languages for it and keeps the person's
//! own dictionary. The rules and the dictionary reader are craft-proof's.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, Once, OnceLock, PoisonError, mpsc};

use craft_font_store::{Caller, Cancel, FontStore, Network, PackIndex};
use craft_proof::{IssueKind, Options, ProofLang};
use crawlcraft_core::config::ContentArea;
use crawlcraft_core::spelling::{
    Accepted, ErrorKind, LanguageError, MAX_ERRORS, PageErrors, Paragraph, Section, SpellingConfig, paragraphs, pdf_paragraphs, primary, rule_of,
};
use crawlcraft_core::{CrawlConfig, PageRecord};

use crate::library::app_folder;

/// The languages that can be downloaded: the index of craft-i18n's release `language-packs-2`, with
/// each file's address and SHA-256.
const LANGUAGES: &str = include_str!("../data/language-packs.json");
/// The kinds of English checked without downloading anything.
const BUILT_IN: [(&str, &str); 4] =
    [("en-us", "English (United States)"), ("en-gb", "English (United Kingdom)"), ("en-au", "English (Australia)"), ("en-ca", "English (Canada)")];
/// The person's own words, in the app's folder.
const DICTIONARY: &str = "dictionary.json";
/// Corrections offered for a misspelt word.
const SUGGESTIONS: usize = 5;

/// A language pages can be checked in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Language {
    /// `en-us`, `tr`.
    pub tag: String,
    /// Its own name for itself.
    pub name: String,
    pub installed: bool,
    /// What it takes to download, in bytes; 0 for one that comes with the app.
    pub bytes: u64,
    /// The licence of its dictionary; empty for one that comes with the app.
    pub licence: String,
}

fn index() -> Option<&'static PackIndex> {
    static INDEX: OnceLock<Option<PackIndex>> = OnceLock::new();
    INDEX.get_or_init(|| PackIndex::from_json(LANGUAGES.as_bytes()).ok()).as_ref()
}

/// The downloaded languages. Choosing one to download is the person's consent to the request.
fn store(folder: &Path) -> FontStore {
    FontStore::new(folder.join("languages"), Caller::User).with_default_network(Network::On)
}

/// Points the checker at the downloaded languages, once.
fn ready() {
    static READY: Once = Once::new();
    READY.call_once(|| craft_proof::packs::set_packs_dir(app_folder().map(|f| store(&f).language_packs_dir())));
}

/// Every language, those that are here first.
pub fn languages() -> Vec<Language> {
    let here: Vec<String> = app_folder().map(|f| store(&f).installed_language_packs().into_iter().map(|p| p.locale).collect()).unwrap_or_default();
    let built_in = BUILT_IN.iter().map(|(tag, name)| Language { tag: (*tag).into(), name: (*name).into(), installed: true, bytes: 0, licence: String::new() });
    let packs = index().into_iter().flat_map(|i| &i.packs).filter(|p| p.spelling).map(|p| Language {
        tag: p.locale.clone(),
        name: p.name.clone(),
        installed: here.contains(&p.locale),
        bytes: p.size,
        licence: p.licence.clone(),
    });
    let mut all: Vec<Language> = built_in.chain(packs).collect();
    all.sort_by_key(|l| !l.installed);
    all
}

/// Downloads a language's dictionary into the app's folder. Blocks until it's there.
pub fn install(tag: &str) -> Result<(), String> {
    let folder = app_folder().ok_or("There is no folder for the app's files")?;
    let index = index().ok_or("The list of languages can't be read")?;
    let pack = index.pack(tag).ok_or_else(|| format!("There is no language \"{tag}\" to download"))?;
    store(&folder).install_language_pack(index, pack, &Cancel::new(), &mut |_| {}).map_err(|e| e.to_string())?;
    ready();
    craft_proof::packs::reload();
    Ok(())
}

/// [`install`] on a thread of its own; the result arrives on the channel.
pub fn install_in_background(tag: String) -> mpsc::Receiver<Result<(), String>> {
    crate::in_background(move || install(&tag))
}

/// Deletes a downloaded language.
pub fn uninstall(tag: &str) -> Result<(), String> {
    let folder = app_folder().ok_or("There is no folder for the app's files")?;
    store(&folder).remove_language_pack(tag).map_err(|e| e.to_string())?;
    craft_proof::packs::reload();
    Ok(())
}

/// Words accepted in every crawl, by language (`en`).
pub type Dictionary = BTreeMap<String, Vec<String>>;

/// The person's dictionary. No file yet is an empty one; a file that can't be read or parsed is an error,
/// so that saving can't write over it.
pub fn dictionary() -> Result<Dictionary, String> {
    let path = app_folder().ok_or("There is no folder for the app's files")?.join(DICTIONARY);
    read_dictionary(&path)
}

/// The dictionary in `path`, as [`dictionary`] reads it.
fn read_dictionary(path: &Path) -> Result<Dictionary, String> {
    match std::fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text).map_err(|e| format!("{} can't be read: {e}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Dictionary::new()),
        Err(e) => Err(format!("{} can't be read: {e}", path.display())),
    }
}

pub fn save_dictionary(words: &Dictionary) -> Result<(), String> {
    let path: PathBuf = app_folder().ok_or("There is no folder for the app's files")?.join(DICTIONARY);
    let text = serde_json::to_string_pretty(words).map_err(|e| e.to_string())?;
    crate::session::write_whole(&path, text.as_bytes())
}

/// Corrections for a word misspelt in `language`, the best first.
pub fn suggestions(language: &str, word: &str) -> Vec<String> {
    type Known = HashMap<(String, String), Vec<String>>;
    static KNOWN: OnceLock<Mutex<Known>> = OnceLock::new();
    ready();
    let key = (language.to_string(), word.to_string());
    let known = KNOWN.get_or_init(Mutex::default);
    if let Some(found) = known.lock().unwrap_or_else(PoisonError::into_inner).get(&key) {
        return found.clone();
    }
    let found = craft_proof::suggest_in(word, SUGGESTIONS, ProofLang::from_tag(Some(language)));
    known.lock().unwrap_or_else(PoisonError::into_inner).insert(key, found.clone());
    found
}

/// Whether words in `lang` can be checked here: without its dictionary, craft-proof accepts any word,
/// also these that are none (one for each script).
fn has_dictionary(lang: ProofLang) -> bool {
    ["qxzvqj", "щцъщьъ", "ξψζξψ", "ظضثظض", "ץךםץך", "ճձղճձ", "ჭჟღჭჟ", "뷁쀍뷁", "ऱऴऱऴ", "ઑઑઑ", "ஞஙஞஙஞ"].iter().any(|w| !craft_proof::is_correct_in(w, lang))
}

/// Checks pages with the settings a crawl started with.
#[derive(Clone, Default)]
pub struct Checker {
    config: SpellingConfig,
    area: ContentArea,
    /// The accepted words of each language (`en`).
    accepted: HashMap<String, Accepted>,
}

impl Checker {
    pub fn new(crawl: &CrawlConfig) -> Checker {
        let config = &crawl.spelling;
        if !config.on() {
            return Checker::default();
        }
        ready();
        // A dictionary that can't be read only means fewer words accepted here; nothing is written.
        let dictionary = dictionary().unwrap_or_default();
        let accepted = config
            .ignored
            .keys()
            .chain(dictionary.keys())
            .map(|l| {
                let of = |words: &'_ Dictionary| words.get(l).cloned().unwrap_or_default();
                let words = [of(&config.ignored), of(&dictionary)].concat();
                (l.clone(), Accepted::new(words.iter().map(String::as_str)))
            })
            .collect();
        Checker { config: config.clone(), area: crawl.content_area.cleaned(), accepted }
    }

    /// Accepts another word in `language` (`en`).
    pub(crate) fn accept(&mut self, language: &str, word: &str) {
        self.accepted.entry(language.to_string()).or_default().add(word);
    }

    /// Switches a grammar rule off in `language` (`en`).
    pub(crate) fn switch_off(&mut self, language: &str, rule: &str) {
        self.config.rules_off.entry(language.to_string()).or_default().push(rule.to_string());
    }

    /// What's wrong with the text of a page, whose HTML is `html`; `None` when checking is off.
    pub fn check(&self, page: &PageRecord, html: &str) -> Option<PageErrors> {
        self.check_body(page, |language| paragraphs(html, &self.area, language))
    }

    /// As [`Checker::check`], of a PDF with the text `text`. It names no language, so it is checked
    /// in the chosen one.
    pub fn check_pdf(&self, page: &PageRecord, text: &str) -> Option<PageErrors> {
        self.check_body(page, |_| pdf_paragraphs(text))
    }

    fn check_body(&self, page: &PageRecord, body: impl FnOnce(&str) -> Vec<Paragraph>) -> Option<PageErrors> {
        if !self.config.on() {
            return None;
        }
        let language = self.config.language_for(page.language.as_deref());
        let lang = ProofLang::from_tag(Some(&language));
        let known = !self.config.spelling || has_dictionary(lang);
        let first = |texts: &[String]| vec![Paragraph::plain(texts.first().map(String::as_str).unwrap_or_default())];
        let mut errors = Vec::new();
        for (section, text) in
            [(Section::Body, body(&language)), (Section::Title, first(&page.titles)), (Section::MetaDescription, first(&page.meta_descriptions))]
        {
            errors.extend(text.iter().flat_map(|p| self.paragraph(p, section, lang, &language, known)).take(MAX_ERRORS));
        }
        Some(PageErrors { language, no_dictionary: !known, errors })
    }

    fn paragraph(&self, p: &Paragraph, section: Section, lang: ProofLang, language: &str, known: bool) -> Vec<LanguageError> {
        let text = p.text.as_str();
        let found = if self.config.spelling && known {
            craft_proof::check_text_with(text, &[(0..text.len(), lang)], &Options::default(), self.config.grammar, true)
        } else if self.config.grammar {
            craft_proof::check_grammar_in(text, lang)
        } else {
            return Vec::new();
        };
        let accepted = self.accepted.get(primary(language)).map(|a| a.spans(text)).unwrap_or_default();
        let off = self.config.rules_off.get(primary(language));
        let within = |spans: &[std::ops::Range<usize>], at: &std::ops::Range<usize>| spans.iter().any(|s| s.start < at.end && at.start < s.end);
        let mut errors = Vec::new();
        for i in found {
            let at = i.start..i.end;
            if within(&p.skip, &at) {
                continue;
            }
            let (kind, detail) = match i.kind {
                IssueKind::Spelling if within(&accepted, &at) || is_name(text, &at) || other_script(text, &at, language) => continue,
                IssueKind::Spelling => (ErrorKind::Spelling, String::new()),
                IssueKind::Grammar if asks_for_a_capital(text, &at, &i.suggestions) => continue,
                IssueKind::Grammar if off.is_some_and(|o| o.contains(&rule_of(&i.message))) => continue,
                IssueKind::Grammar => (ErrorKind::Grammar, i.message),
            };
            errors.push(LanguageError::new(kind, section, text, at, detail, i.suggestions));
        }
        errors
    }
}

/// Whether the word at `at` is part of a name that isn't prose: `crates.io`, `snake_case`, `std::io`, `@someone`.
fn is_name(text: &str, at: &std::ops::Range<usize>) -> bool {
    let start = text[..at.start].rfind(char::is_whitespace).map_or(0, |i| i + 1);
    let end = text[at.end..].find(char::is_whitespace).map_or(text.len(), |i| at.end + i);
    let token = text.get(start..end).unwrap_or_default().trim_matches(|c: char| !c.is_alphanumeric() && !matches!(c, '@' | '#' | '_'));
    let dotted = |(i, _): (usize, &str)| token[i + 1..].starts_with(|c: char| c.is_lowercase() || c.is_ascii_digit());
    token.starts_with(['@', '#']) || token.contains('_') || token.contains("::") || token.match_indices('.').any(dotted)
}

/// A heading, a list item or a caption may start without a capital.
fn asks_for_a_capital(text: &str, at: &std::ops::Range<usize>, suggestions: &[String]) -> bool {
    let word = text.get(at.clone()).unwrap_or_default();
    !text[..at.start].contains(char::is_alphanumeric) && suggestions.iter().any(|s| s != word && s.to_lowercase() == word.to_lowercase())
}

/// Languages not written in Latin letters.
const OTHER_SCRIPTS: [&str; 24] =
    ["ar", "as", "be", "bg", "bn", "el", "fa", "gu", "he", "hi", "hy", "ka", "kn", "ko", "mk", "ml", "mr", "ne", "ru", "sa", "sr", "ta", "te", "uk"];

/// Whether the word at `at` is in letters the language isn't written in: an Arabic word quoted in a
/// Turkish text, or a Latin brand name in a Greek one, isn't in any dictionary of it.
fn other_script(text: &str, at: &std::ops::Range<usize>, language: &str) -> bool {
    let latin = language == "sr-latn" || !OTHER_SCRIPTS.contains(&primary(language));
    let is_latin = |c: char| c.is_ascii_alphabetic() || matches!(c, '\u{c0}'..='\u{24f}' | '\u{1e00}'..='\u{1eff}');
    text.get(at.clone()).unwrap_or_default().chars().filter(|c| c.is_alphabetic()).all(|c| is_latin(c) != latin)
}

/// The languages whose spelling couldn't be checked for want of a dictionary, with how many pages
/// each has, and the language to download for it.
pub fn missing(records: &[PageRecord]) -> Vec<(String, usize, Option<&'static str>)> {
    let mut pages: BTreeMap<&str, usize> = BTreeMap::new();
    for l in records.iter().filter_map(|r| r.audit.language.as_deref()).filter(|l| l.no_dictionary) {
        *pages.entry(&l.language).or_default() += 1;
    }
    let download =
        |tag: &str| index().and_then(|i| i.pack(tag).or_else(|| i.packs.iter().find(|p| primary(&p.locale) == primary(tag)))).map(|p| p.locale.as_str());
    pages.into_iter().map(|(tag, n)| (tag.to_string(), n, download(tag))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pdf_is_checked_in_the_chosen_language_across_its_lines() {
        let spelling = SpellingConfig { spelling: true, language: "en-us".into(), ..SpellingConfig::default() };
        let checker = Checker::new(&CrawlConfig { spelling, ..CrawlConfig::default() });
        let page = PageRecord::new("https://a.test/a.pdf".into(), true, 0);
        let found = checker.check_pdf(&page, "Our inter-\nnational prices\nare qadresz here.\n").expect("checked");
        let words: Vec<&str> = found.errors.iter().map(|e| e.text.as_str()).collect();
        assert_eq!((found.language.as_str(), words), ("en-us", vec!["qadresz"]));
        assert_eq!(found.errors[0].in_context(), "Our international prices are qadresz here.");
    }

    #[test]
    fn a_damaged_dictionary_is_an_error_not_an_empty_one() {
        let dir = std::env::temp_dir().join(format!("crawlcraft-dictionary-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let path = dir.join(DICTIONARY);
        assert_eq!(read_dictionary(&path), Ok(Dictionary::new()));
        std::fs::write(&path, b"{\"en\": [\"crawlcraft\"").expect("write");
        assert!(read_dictionary(&path).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
