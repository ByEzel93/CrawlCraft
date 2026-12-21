//! The width and height of an image, from the first bytes of its file (PNG, GIF, JPEG and WebP),
//! and what its file would weigh at the size a page shows it.

use crate::page::{LinkRecord, PageRecord};

/// The pixels across and down; `None` for other formats, damaged files and an empty image.
pub fn read(file: &[u8]) -> Option<(u32, u32)> {
    let size = match media_type(file)? {
        "image/png" => (big(file, 16, 4)?, big(file, 20, 4)?),
        "image/gif" => (little(file, 6, 2)?, little(file, 8, 2)?),
        "image/jpeg" => jpeg(file)?,
        _ => webp(file)?,
    };
    (size.0 > 0 && size.1 > 0).then_some(size)
}

/// Which of the four formats a file is in, whatever its name or its server says.
pub fn media_type(file: &[u8]) -> Option<&'static str> {
    Some(if file.starts_with(b"\x89PNG") {
        "image/png"
    } else if file.starts_with(b"GIF") {
        "image/gif"
    } else if file.starts_with(&[0xff, 0xd8]) {
        "image/jpeg"
    } else if file.starts_with(b"RIFF") && file.get(8..12)? == b"WEBP" {
        "image/webp"
    } else {
        return None;
    })
}

fn big(file: &[u8], at: usize, bytes: usize) -> Option<u32> {
    Some(file.get(at..at.checked_add(bytes)?)?.iter().fold(0, |n, b| n << 8 | u32::from(*b)))
}

fn little(file: &[u8], at: usize, bytes: usize) -> Option<u32> {
    Some(file.get(at..at.checked_add(bytes)?)?.iter().rev().fold(0, |n, b| n << 8 | u32::from(*b)))
}

/// Goes from segment to segment up to the one that starts the picture (SOF), which names its size.
fn jpeg(file: &[u8]) -> Option<(u32, u32)> {
    let mut at = 2;
    loop {
        // A marker is 0xff and its kind; more 0xff may stand before it.
        at += file.get(at..)?.iter().position(|b| *b != 0xff)?;
        let kind = *file.get(at)?;
        match kind {
            0xc0..=0xcf if !matches!(kind, 0xc4 | 0xc8 | 0xcc) => return Some((big(file, at + 6, 2)?, big(file, at + 4, 2)?)),
            // Markers without a segment.
            0x01 | 0xd0..=0xd8 => at += 1,
            // The picture's data or the file's end, and no size so far.
            0xd9 | 0xda => return None,
            _ => at += 1 + usize::try_from(big(file, at + 1, 2)?).ok()?,
        }
        if *file.get(at)? != 0xff {
            return None;
        }
    }
}

fn webp(file: &[u8]) -> Option<(u32, u32)> {
    match file.get(12..16)? {
        b"VP8 " => Some((little(file, 26, 2)? & 0x3fff, little(file, 28, 2)? & 0x3fff)),
        b"VP8L" => {
            let bits = little(file, 21, 4)?;
            Some(((bits & 0x3fff) + 1, (bits >> 14 & 0x3fff) + 1))
        }
        b"VP8X" => Some((little(file, 24, 3)? + 1, little(file, 27, 3)? + 1)),
        _ => None,
    }
}

/// The smallest difference in bytes, larger or smaller, that makes an image's size wrong.
const WORTH: u64 = 4096;

/// The bytes the image `r` would lose at the size the link `l` shows it, if its file shrank as its area
/// does; negative when it is stretched. `None` when either size isn't known.
pub fn savings(r: &PageRecord, l: &LinkRecord) -> Option<i64> {
    let shown = l.shown.as_ref()?;
    let area = |(w, h): (u32, u32)| f64::from(w) * f64::from(h);
    let (real, display) = (area(r.image_size.or(shown.natural)?), area(shown.display?));
    (real > 0.0).then(|| r.size_bytes as i64 - (r.size_bytes as f64 * display / real).round() as i64)
}

/// Whether the image `r` has a good deal more or fewer pixels than the link `l` shows.
pub fn is_wrong(r: &PageRecord, l: &LinkRecord) -> bool {
    savings(r, l).is_some_and(|s| s.unsigned_abs() > WORTH)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The start of a file of each kind, 1200 by 630 pixels.
    fn files() -> Vec<Vec<u8>> {
        let webp = |kind: &[u8], rest: &[u8]| [b"RIFF\0\0\0\0WEBP", kind, b"\0\0\0\0", rest].concat();
        vec![
            [&b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR"[..], &[0, 0, 4, 0xb0, 0, 0, 2, 0x76]].concat(),
            [&b"GIF89a"[..], &[0xb0, 4, 0x76, 2]].concat(),
            // An APP0 segment, a filler byte, a table (0xc4 looks like a size but isn't) and a progressive SOF.
            [&[0xff, 0xd8, 0xff, 0xe0, 0, 4, 1, 2, 0xff, 0xff, 0xc4, 0, 3, 9][..], &[0xff, 0xc2, 0, 17, 8, 2, 0x76, 4, 0xb0]].concat(),
            webp(b"VP8 ", &[0, 0, 0, 0x9d, 1, 0x2a, 0xb0, 4, 0x76, 2]),
            webp(b"VP8L", &[&[0x2f][..], &(1199u32 | 629 << 14).to_le_bytes()].concat()),
            webp(b"VP8X", &[0, 0, 0, 0, 0xaf, 4, 0, 0x75, 2, 0]),
        ]
    }

    #[test]
    fn it_reads_the_size_of_each_format() {
        for file in files() {
            assert_eq!(read(&file), Some((1200, 630)), "{file:?}");
        }
    }

    #[test]
    fn damaged_files_have_no_size_and_do_no_harm() {
        for file in files() {
            for end in 0..file.len() {
                let _ = read(file.get(..end).unwrap_or_default());
            }
            for at in 0..file.len() {
                for b in [0, 0xff] {
                    let mut f = file.clone();
                    if let Some(x) = f.get_mut(at) {
                        *x = b;
                    }
                    let _ = read(&f);
                }
            }
        }
        // A segment of length zero must not keep it in place.
        assert_eq!(read(&[0xff, 0xd8, 0xff, 0xe0, 0, 0, 0xff, 0xe0, 0, 0]), None);
        assert_eq!(read(b"<svg width=\"1200\" height=\"630\"/>"), None);
    }
}
