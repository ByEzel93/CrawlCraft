//! Reads a page's bytes as text in the charset it names: its `Content-Type`'s, else a `<meta>` tag's
//! or the XML declaration's in the first kilobyte, else UTF-8. The labels are the WHATWG ones, read by `encoding_rs`.

use encoding_rs::{Encoding, UTF_8};

/// How much of a page the HTML standard's prescan reads for a `<meta>` charset.
const PRESCAN_BYTES: usize = 1024;

/// The text of a fetched answer, its charset read from the `Content-Type` among its headers.
pub fn decode_answer(headers: &[(String, String)], body: &[u8]) -> String {
    let content_type = headers.iter().find(|(k, _)| k.eq_ignore_ascii_case("content-type")).map_or("", |(_, v)| v.as_str());
    decode(content_type, body)
}

/// The text of `body`, in the charset `content_type` names, else the one a `<meta>` tag in its first
/// kilobyte names, else UTF-8. A byte-order mark decides first, and bytes the charset can't read become U+FFFD.
pub fn decode(content_type: &str, body: &[u8]) -> String {
    let encoding = header_charset(content_type).or_else(|| prescan(body)).unwrap_or(UTF_8);
    encoding.decode(body).0.into_owned()
}

/// The charset a `Content-Type` names, when it names one this knows.
fn header_charset(content_type: &str) -> Option<&'static Encoding> {
    let label = content_type.split(';').skip(1).find_map(|param| {
        let (key, value) = param.split_once('=')?;
        key.trim().eq_ignore_ascii_case("charset").then(|| value.trim().trim_matches(['"', '\'']))
    })?;
    Encoding::for_label(label.as_bytes())
}

/// The charset that the XML declaration or a `<meta>` tag in the first kilobyte names, when it names one this knows. UTF-16 doesn't
/// count: a `<meta>` tag can't be read in it.
fn prescan(body: &[u8]) -> Option<&'static Encoding> {
    let head = String::from_utf8_lossy(body.get(..body.len().min(PRESCAN_BYTES)).unwrap_or_default()).to_ascii_lowercase();
    let tag_at = |at: usize| head[at..].split('>').next().unwrap_or_default();
    let declared = head.trim_start().starts_with("<?xml").then(|| value_of(tag_at(0), "encoding")).flatten();
    let in_meta = head.match_indices("<meta").filter_map(|(at, _)| value_of(tag_at(at), "charset"));
    declared.into_iter().chain(in_meta).find_map(|label| Encoding::for_label(label.as_bytes()).filter(|e| e.is_ascii_compatible()))
}

/// The value after `name=` in a tag, bare or quoted.
fn value_of<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let rest = tag.split_once(name)?.1.trim_start().strip_prefix('=')?.trim_start();
    let (quote, value) = match rest.chars().next() {
        Some(q @ ('"' | '\'')) => (Some(q), &rest[1..]),
        _ => (None, rest),
    };
    let end = match quote {
        Some(q) => value.find(q),
        None => value.find(|c: char| c.is_ascii_whitespace() || matches!(c, ';' | '>' | '"' | '\'')),
    };
    Some(&value[..end.unwrap_or(value.len())])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_header_names_the_charset_before_a_meta_tag_does() {
        let page = b"<meta charset=\"shift_jis\"><title>Caf\xE9</title>";
        assert!(decode("text/html; charset=windows-1252", page).ends_with("<title>Café</title>"));
        assert!(decode("text/html; Charset=\"Windows-1252\"", page).ends_with("<title>Café</title>"), "labels are not case sensitive or quoted");
    }

    #[test]
    fn a_meta_tag_names_it_when_the_header_does_not() {
        let plain = b"<meta charset=windows-1252><title>Caf\xE9</title>";
        assert!(decode("", plain).ends_with("<title>Café</title>"));
        assert!(decode("text/html; charset=nonsense", plain).ends_with("<title>Café</title>"), "a label this doesn't know is no label");
        let equiv = b"<META HTTP-EQUIV='Content-Type' CONTENT='text/html; charset=windows-1252'><title>Caf\xE9</title>";
        assert!(decode("text/html", equiv).ends_with("<title>Café</title>"));
        let sjis = b"<meta http-equiv=\"Content-Type\" content=\"text/html; charset=Shift_JIS\"><title>\x93\xFA\x96\x7B</title>";
        assert!(decode("text/html", sjis).ends_with("<title>日本</title>"));
        let turkish = b"<?xml version=\"1.0\" encoding=\"windows-1254\"?><loc>\xFEi\xFE</loc>";
        assert!(decode("text/xml", turkish).ends_with("<loc>şiş</loc>"));
    }

    #[test]
    fn utf_8_is_the_fallback_and_what_it_cannot_read_becomes_a_replacement() {
        assert_eq!(decode("text/html", "Café".as_bytes()), "Café");
        assert_eq!(decode("", b"Caf\xE9"), "Caf\u{FFFD}");
    }
}
