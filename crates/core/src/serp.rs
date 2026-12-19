//! A page as it could show in search results: what fits of its title, URL and description on each
//! kind of device. See MECHANICS.md ("SERP Snippet tab").

use std::ops::Range;

use crate::pixels;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Device {
    #[default]
    Desktop,
    Mobile,
    Tablet,
}

impl Device {
    pub const ALL: [Device; 3] = [Device::Desktop, Device::Mobile, Device::Tablet];

    pub fn label(self) -> &'static str {
        match self {
            Device::Desktop => "Desktop",
            Device::Mobile => "Mobile",
            Device::Tablet => "Tablet",
        }
    }

    /// The widest title shown, in pixels.
    pub fn title_limit(self) -> u32 {
        if self == Device::Desktop { 561 } else { 583 }
    }

    /// The widest URL shown, in pixels.
    pub fn url_limit(self) -> u32 {
        if self == Device::Desktop { 340 } else { 226 }
    }

    /// The widest description shown, in pixels.
    pub fn description_limit(self) -> u32 {
        if self == Device::Desktop { 985 } else { 1020 }
    }

    /// The URL's font size, in pixels.
    pub fn url_px(self) -> f32 {
        if self == Device::Desktop { 14.0 } else { 12.0 }
    }
}

/// A title or description and what is shown of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    /// Ends in " ..." when something was cut off.
    pub shown: String,
    /// Characters of the whole text, and of what is shown.
    pub chars: usize,
    pub displayed: usize,
    /// Width of the whole text, and the widest shown, in pixels.
    pub width: u32,
    pub limit: u32,
}

impl Line {
    pub fn truncated(&self) -> usize {
        self.chars.saturating_sub(self.displayed)
    }

    /// Pixels left; below zero when the text is too wide.
    pub fn remaining(&self) -> i64 {
        i64::from(self.limit) - i64::from(self.width)
    }
}

/// `before` takes room too, but isn't part of the text.
fn fit(before: &str, text: &str, limit: u32, font_px: f32) -> Line {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let whole = format!("{before}{text}");
    let kept = pixels::cut(&whole, limit, font_px, true);
    let cut = kept.len() < whole.len();
    let own = kept.get(before.len()..).unwrap_or_default().trim_end();
    Line {
        shown: if cut { format!("{own} ...") } else { own.to_string() },
        chars: text.chars().count(),
        displayed: own.chars().count(),
        width: pixels::width(&whole, font_px),
        limit,
    }
}

pub fn title(text: &str, device: Device) -> Line {
    fit("", text, device.title_limit(), pixels::TITLE_PX)
}

/// `prefix` is the text in front, such as a date.
pub fn description(prefix: &str, text: &str, device: Device) -> Line {
    let before = if prefix.trim().is_empty() { String::new() } else { format!("{} ", prefix.trim()) };
    fit(&before, text, device.description_limit(), pixels::DESCRIPTION_PX)
}

/// The address as a path of names: `https://example.com › blog › post`.
pub fn url(address: &str, device: Device) -> String {
    let address = address.split(['?', '#']).next().unwrap_or_default();
    let (scheme, rest) = address.split_once("://").map_or(("", address), |(s, r)| (s, r));
    let path = rest.split('/').filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" › ");
    let whole = if scheme.is_empty() { path } else { format!("{scheme}://{path}") };
    let kept = pixels::cut(&whole, device.url_limit(), device.url_px(), false);
    if kept.len() < whole.len() { format!("{} ...", kept.trim_end_matches([' ', '›'])) } else { whole }
}

/// Where the words of `keywords` stand in `text`: whole words, in any case.
pub fn keywords(text: &str, keywords: &str) -> Vec<Range<usize>> {
    fn words(text: &str) -> impl Iterator<Item = (usize, &str)> {
        text.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(move |w| (w.as_ptr() as usize - text.as_ptr() as usize, w))
    }
    let wanted: Vec<String> = words(keywords).map(|(_, w)| w.to_lowercase()).collect();
    words(text).filter(|(_, w)| wanted.contains(&w.to_lowercase())).map(|(at, w)| at..at + w.len()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_title_is_cut_between_words_and_counted() {
        let short = title("  A  short\ntitle ", Device::Desktop);
        assert_eq!((short.shown.as_str(), short.chars, short.truncated()), ("A short title", 13, 0));
        assert!(short.remaining() > 0);
        let text = "word ".repeat(40);
        let long = title(&text, Device::Desktop);
        assert!(long.shown.ends_with("word ...") && long.remaining() < 0);
        assert_eq!(long.displayed + long.truncated(), long.chars);
    }

    #[test]
    fn a_prefix_takes_room_from_the_description() {
        let text = "word ".repeat(60);
        let (plain, dated) = (description("", &text, Device::Desktop), description("19 Dec 2026 -", &text, Device::Desktop));
        assert!(dated.displayed < plain.displayed && dated.width > plain.width);
        assert_eq!(dated.chars, plain.chars, "the prefix isn't counted as text");
        assert!(dated.shown.starts_with("word"));
        assert!(description(&"w".repeat(300), &text, Device::Desktop).shown.starts_with(" ..."));
    }

    #[test]
    fn a_url_reads_as_a_path_of_names() {
        assert_eq!(url("https://a.test/blog/post/?p=1", Device::Desktop), "https://a.test › blog › post");
        assert_eq!(url("https://a.test/", Device::Desktop), "https://a.test");
        let long = format!("https://a.test/{}", "folder/".repeat(30));
        assert!(url(&long, Device::Mobile).len() < url(&long, Device::Desktop).len());
    }

    #[test]
    fn keywords_match_whole_words_in_any_case() {
        let text = "Çay ve çaydanlık: ÇAY";
        let found: Vec<&str> = keywords(text, "çay, ve").into_iter().map(|r| &text[r]).collect();
        assert_eq!(found, ["Çay", "ve", "ÇAY"]);
        assert!(keywords(text, " ").is_empty());
    }
}
