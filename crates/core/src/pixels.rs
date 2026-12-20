//! Rendered widths of titles and descriptions as a search results page shows them, and where
//! a too-wide text is cut. See MECHANICS.md ("Pixel widths and the snippet cut-off").
//!
//! Widths use the advance widths of Roboto Regular (Apache-2.0; 2048 units per em), the face the
//! modelled program measures with, at 20 px for titles and 14 px for descriptions. Each glyph's
//! advance is rounded to whole pixels and summed, as integer font metrics do.

/// Units per em of the advance table.
const UNITS_PER_EM: f32 = 2048.0;
/// First code point in [`ADVANCE`].
const FIRST: u32 = 0x20;
/// Advance widths for U+0020..=U+017F (Basic Latin, Latin-1 and Latin Extended-A).
const ADVANCE: [u16; 352] = [
    507, 527, 655, 1261, 1150, 1500, 1273, 357, 700, 712, 882, 1161, 402, 565, 539, 844, 1150, 1150, 1150, 1150, 1150, 1150, 1150, 1150, 1150, 1150, 496, 433,
    1041, 1124, 1070, 967, 1839, 1336, 1275, 1333, 1343, 1164, 1132, 1395, 1460, 557, 1130, 1284, 1102, 1788, 1460, 1408, 1292, 1408, 1261, 1215, 1222, 1328,
    1303, 1817, 1284, 1230, 1226, 543, 840, 543, 856, 924, 633, 1114, 1149, 1072, 1155, 1085, 711, 1149, 1128, 497, 489, 1038, 497, 1795, 1130, 1168, 1149,
    1164, 693, 1056, 669, 1129, 992, 1539, 1015, 969, 1015, 693, 499, 693, 1393, 908, 908, 908, 908, 908, 908, 908, 908, 908, 908, 908, 908, 908, 908, 908,
    908, 908, 908, 908, 908, 908, 908, 908, 908, 908, 908, 908, 908, 908, 908, 908, 908, 908, 507, 499, 1120, 1190, 1460, 1075, 491, 1256, 856, 1609, 915, 961,
    1134, 565, 1610, 938, 765, 1094, 751, 751, 642, 1160, 1001, 534, 507, 751, 931, 960, 1500, 1589, 1593, 969, 1336, 1336, 1336, 1336, 1336, 1336, 1914, 1333,
    1164, 1164, 1164, 1164, 557, 557, 557, 557, 1373, 1460, 1408, 1408, 1408, 1408, 1408, 1092, 1408, 1328, 1328, 1328, 1328, 1230, 1210, 1218, 1114, 1114,
    1114, 1114, 1114, 1114, 1729, 1072, 1085, 1085, 1085, 1085, 506, 506, 506, 506, 1200, 1130, 1168, 1168, 1168, 1168, 1168, 1169, 1160, 1129, 1129, 1129,
    1129, 969, 1180, 969, 1336, 1114, 1336, 1114, 1336, 1114, 1333, 1072, 1333, 1072, 1333, 1072, 1333, 1072, 1343, 1305, 1373, 1223, 1164, 1085, 1164, 1085,
    1164, 1085, 1164, 1085, 1164, 1085, 1395, 1149, 1395, 1149, 1395, 1149, 1395, 1149, 1460, 1128, 1434, 1158, 557, 506, 557, 506, 557, 506, 557, 497, 557,
    506, 1687, 986, 1130, 515, 1284, 1038, 1139, 1102, 497, 1102, 497, 1102, 647, 1102, 717, 1103, 553, 1460, 1130, 1460, 1130, 1460, 1130, 1130, 1419, 1160,
    1408, 1168, 1408, 1168, 1408, 1168, 1953, 1860, 1261, 693, 1261, 693, 1261, 693, 1215, 1056, 1215, 1056, 1215, 1056, 1215, 1056, 1222, 669, 1222, 709,
    1222, 669, 1328, 1129, 1328, 1129, 1328, 1129, 1328, 1129, 1328, 1129, 1328, 1129, 1817, 1539, 1230, 969, 1230, 1226, 1015, 1226, 1015, 1226, 1015, 508,
];
/// Advance used for characters outside the table (estimated: the width of a digit).
const FALLBACK_ADVANCE: u16 = 1150;

/// Title font size in pixels.
pub const TITLE_PX: f32 = 20.0;
/// Description font size in pixels.
pub const DESCRIPTION_PX: f32 = 14.0;

fn advance(c: char) -> u16 {
    let code = c as u32;
    code.checked_sub(FIRST).and_then(|i| ADVANCE.get(i as usize)).copied().unwrap_or(FALLBACK_ADVANCE)
}

/// Width in pixels of `text` at `font_px`: each glyph rounded to whole pixels, then summed.
pub fn width(text: &str, font_px: f32) -> u32 {
    let scale = font_px / UNITS_PER_EM;
    text.chars().map(|c| (f32::from(advance(c)) * scale).round() as u32).sum()
}

/// Title width (20 px font).
pub fn title_width(text: &str) -> u32 {
    width(text, TITLE_PX)
}

/// Meta description width (14 px font).
pub fn description_width(text: &str) -> u32 {
    width(text, DESCRIPTION_PX)
}

/// Scripts written without spaces between words: a cut there may fall anywhere.
fn unspaced_script(text: &str) -> bool {
    text.chars().any(|c| {
        matches!(c as u32,
            0x3040..=0x30FF // Hiragana, Katakana
            | 0x3400..=0x4DBF // CJK Extension A
            | 0x4E00..=0x9FFF // CJK Unified Ideographs
            | 0xAC00..=0xD7AF // Hangul syllables
            | 0x0E00..=0x0E7F // Thai
            | 0xF900..=0xFAFF) // CJK Compatibility Ideographs
    })
}

/// The longest start of `text` whose width at `font_px` is at most `max_px`, found by halving
/// the length; with `whole_words`, a cut that falls inside a word moves back to the last space
/// (unless the text is in a script written without spaces). Returns `text` when it fits.
pub fn cut(text: &str, max_px: u32, font_px: f32, whole_words: bool) -> &str {
    if width(text, font_px) <= max_px {
        return text;
    }
    let ends: Vec<usize> = text.char_indices().map(|(i, _)| i).chain(std::iter::once(text.len())).collect();
    // Number of characters kept: the largest n with width(text[..n]) <= max_px.
    let (mut lo, mut hi) = (0usize, ends.len() - 1);
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if ends.get(mid).is_some_and(|&end| width(&text[..end], font_px) <= max_px) {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    let kept = ends.get(lo).map_or("", |&end| &text[..end]);
    if !whole_words || unspaced_script(text) {
        return kept;
    }
    let mid_word = text[kept.len()..].chars().next().is_some_and(|c| c != ' ');
    if !mid_word {
        return kept;
    }
    match kept.rfind(' ') {
        Some(i) => &kept[..i],
        None => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cut_fits_and_ends_between_words() {
        let text = "A rather long page title that goes on and on well past what a results page shows";
        let kept = cut(text, 561, TITLE_PX, true);
        assert!(title_width(kept) <= 561);
        assert!(kept.len() < text.len());
        assert!(text[kept.len()..].starts_with(' '));
    }

    #[test]
    fn wider_letters_measure_wider() {
        assert!(title_width("WWWW") > title_width("iiii"));
    }
}
