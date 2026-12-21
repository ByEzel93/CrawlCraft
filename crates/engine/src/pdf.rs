//! Reads PDF files: their properties, links and text.
//!
//! A PDF is packed data from a stranger, and a few kilobytes can unpack to more than the computer
//! holds. So a program that called [`serve`] reads each one in a second process of its own, with a
//! limit on memory and time: what goes wrong there ends that process, never the crawl.

use std::alloc::System;
use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use cap::Cap;
use crawlcraft_core::config::PdfReading;
use crawlcraft_core::page::PdfDetails;
use hayro_interpret::font::{Glyph, GlyphRun};
use hayro_interpret::hayro_cmap::BfString;
use hayro_interpret::hayro_syntax::Pdf;
use hayro_interpret::hayro_syntax::object::{Array, DateTime, Dict, Rect, String as PdfString};
use hayro_interpret::hayro_syntax::page::Page;
use hayro_interpret::kurbo::{Affine, BezPath, Point, Rect as Area, Vec2};
use hayro_interpret::{
    BlendMode, ClipPath, Context, Device, DrawMode, DrawProps, Image, ImageDrawProps, InterpreterCache, InterpreterSettings, RenderContent, SoftMask,
    interpret_page,
};
use serde::{Deserialize, Serialize};

/// Counts the program's memory, so that the reading process can be given a limit.
#[global_allocator]
static MEMORY: Cap<System> = Cap::new(System, usize::MAX);

/// The argument that makes a program the reading process.
const ARGUMENT: &str = "--read-pdf-from-stdin";
const MAX_MEMORY: usize = 1024 * 1024 * 1024;
const MAX_TIME: Duration = Duration::from_secs(20);
/// The most text kept of a file, in characters.
const MAX_TEXT: usize = 5_000_000;
const TOO_LONG: i32 = 3;

/// Whether this program answers to [`ARGUMENT`].
static SERVES: AtomicBool = AtomicBool::new(false);

/// What was read from a file.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PdfRead {
    pub title: String,
    pub keywords: String,
    /// The properties; blank unless they were asked for.
    pub details: PdfDetails,
    pub links: Vec<PdfLink>,
    /// The text of all pages, when it was asked for.
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PdfLink {
    pub page: usize,
    pub url: String,
    pub text: String,
}

/// The first thing a program's `main` calls. True when it was started as the reading process: it
/// has then read its file, and has to end.
pub fn serve() -> bool {
    SERVES.store(true, Ordering::Relaxed);
    let mut args = std::env::args().skip(1);
    if args.next().as_deref() != Some(ARGUMENT) {
        return false;
    }
    let what = args.next().and_then(|a| serde_json::from_str(&a).ok()).unwrap_or_default();
    let _ = MEMORY.set_limit(MAX_MEMORY);
    std::thread::spawn(|| {
        std::thread::sleep(MAX_TIME);
        std::process::exit(TOO_LONG);
    });
    let mut file = Vec::new();
    let read = std::io::stdin().read_to_end(&mut file).map_err(|e| e.to_string()).and_then(|_| read_here(file, what));
    let _ = serde_json::to_writer(std::io::stdout().lock(), &read);
    true
}

/// Reads a file. An error says why it can't be read.
pub fn read(file: &[u8], what: PdfReading) -> Result<PdfRead, String> {
    const DAMAGED: &str = "The PDF is damaged or too large to read";
    if !SERVES.load(Ordering::Relaxed) {
        let file = file.to_vec();
        return std::thread::spawn(move || read_here(file, what)).join().unwrap_or_else(|_| Err(DAMAGED.into()));
    }
    let failed = |e: std::io::Error| format!("Couldn't start reading the PDF: {e}");
    let options = serde_json::to_string(&what).map_err(|e| e.to_string())?;
    let mut child = Command::new(std::env::current_exe().map_err(failed)?)
        .args([ARGUMENT, &options])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(failed)?;
    // It takes the whole file before it answers. Should it end sooner, its answer says why.
    if let Some(mut to) = child.stdin.take() {
        let _ = to.write_all(file);
    }
    let done = child.wait_with_output().map_err(failed)?;
    if done.status.code() == Some(TOO_LONG) {
        return Err("Reading the PDF took too long".into());
    }
    serde_json::from_slice(&done.stdout).unwrap_or_else(|_| Err(DAMAGED.into()))
}

fn read_here(file: Vec<u8>, what: PdfReading) -> Result<PdfRead, String> {
    let pdf = Pdf::new(file).map_err(|e| match e {
        hayro_interpret::hayro_syntax::LoadPdfError::Decryption(_) => "The PDF is protected with a password".to_string(),
        _ => "The PDF is damaged".to_string(),
    })?;
    let about = pdf.metadata();
    let said = |t: &Option<Box<[u8]>>| t.as_deref().map(text_string).unwrap_or_default();
    let mut out = PdfRead { title: said(&about.title), keywords: said(&about.keywords), ..PdfRead::default() };
    if what.properties {
        let date = |d: &Option<DateTime>| d.as_ref().map(local_time).unwrap_or_default();
        out.details = PdfDetails {
            pages: pdf.pages().len() as u32,
            subject: said(&about.subject),
            author: said(&about.author),
            created: date(&about.creation_date),
            modified: date(&about.modification_date),
            ..PdfDetails::default()
        };
    }
    let cache = InterpreterCache::new();
    for (i, page) in pdf.pages().iter().enumerate() {
        let marks = if what.links { link_areas(page) } else { Vec::new() };
        let mut text = PageText::default();
        if what.store || (what.link_text && !marks.is_empty()) {
            text.areas = marks.iter().map(|(_, area)| (*area, Run::default())).collect();
            let b = page.crop_box();
            let settings = InterpreterSettings { render_content: RenderContent::PAGE, ..InterpreterSettings::default() };
            let mut context = Context::new(Affine::IDENTITY, Area::new(b.x0, b.y0, b.x1, b.y1), &cache, page.xref(), settings);
            interpret_page(page, &mut context, &mut text);
        }
        let mut texts =
            text.areas.into_iter().map(|(_, run)| if what.link_text { run.text.split_whitespace().collect::<Vec<_>>().join(" ") } else { String::new() });
        let found = marks.into_iter().map(|(url, _)| PdfLink { page: i + 1, url, text: texts.next().unwrap_or_default() });
        out.links.extend(joined(found));
        if what.store && out.text.len() < MAX_TEXT {
            out.text.push_str(text.all.text.trim_end());
            out.text.push('\n');
        }
    }
    if out.text.trim().is_empty() {
        out.text.clear();
    }
    Ok(out)
}

/// A link that goes on in the next line is marked twice: neighbours that lead to the same place are
/// one link, unless they say the same.
fn joined(links: impl Iterator<Item = PdfLink>) -> Vec<PdfLink> {
    let mut out: Vec<PdfLink> = Vec::new();
    for l in links {
        match out.last_mut() {
            Some(last) if last.url == l.url && last.text.to_lowercase() != l.text.to_lowercase() => {
                last.text = format!("{} {}", last.text, l.text).trim().to_string();
            }
            _ => out.push(l),
        }
    }
    out
}

/// The web addresses a page links to, and where on the page.
fn link_areas(page: &Page<'_>) -> Vec<(String, Area)> {
    let marks = page.raw().get::<Array<'_>>("Annots").into_iter().flat_map(|a| a.filter_iter::<Dict<'_>>().collect::<Vec<_>>());
    marks
        .filter_map(|mark| {
            let to = mark.get::<Dict<'_>>("A")?.get::<PdfString<'_>>("URI")?;
            let url = text_string(to.as_bytes()).trim().to_string();
            let at = mark.get::<Rect>("Rect").unwrap_or(Rect::new(0.0, 0.0, 0.0, 0.0));
            // A letter that starts just before the mark still belongs to it.
            (!url.is_empty()).then(|| (url, Area::new(at.x0.min(at.x1) - 1.0, at.y0.min(at.y1), at.x0.max(at.x1) - 1.0, at.y0.max(at.y1))))
        })
        .collect()
}

/// Letters in the order they are drawn, with spaces and lines made from their places.
#[derive(Default)]
struct Run {
    text: String,
    /// Where the last letter ended, and its size.
    end: Option<(Point, f64)>,
}

impl Run {
    fn add(&mut self, letter: &str, from: Point, to: Point, size: f64) {
        if let Some((last, _)) = self.end {
            // Along the line of writing and across it, so turned text works too.
            let along = if (to - from).hypot() > 1e-6 { (to - from).normalize() } else { Vec2::new(1.0, 0.0) };
            let gap = from - last;
            if gap.cross(along).abs() > size * 0.5 {
                self.text.push('\n');
            } else if !(-size..=size * 0.17).contains(&gap.dot(along)) && !self.text.ends_with(' ') {
                self.text.push(' ');
            }
        }
        self.text.push_str(letter);
        self.end = Some((to, size));
    }
}

/// Takes a page's letters, and leaves its pictures and lines alone.
#[derive(Default)]
struct PageText {
    all: Run,
    /// The text inside each of these areas.
    areas: Vec<(Area, Run)>,
}

impl<'a> Device<'a> for PageText {
    fn draw_glyph_run(&mut self, run: &GlyphRun<'_, 'a>, props: DrawProps<'a>, _: &DrawMode) {
        for glyph in run.glyphs() {
            let place = props.transform * glyph.transform();
            let (letter, width) = match &**glyph {
                Glyph::Outline(g) => (g.as_unicode(), g.advance_width()),
                Glyph::Type3(g) => (g.as_unicode(), g.advance_width()),
            };
            let letter = match letter {
                Some(BfString::Char(c)) => c.to_string(),
                Some(BfString::String(s)) => s,
                None => continue,
            };
            let letter: String = letter.chars().filter(|c| !c.is_control()).collect();
            if self.all.text.len() >= MAX_TEXT || letter.is_empty() {
                continue;
            }
            // Letters are drawn on a square of 1,000 units.
            let from = place * Point::ZERO;
            let to = place * Point::new(f64::from(width.unwrap_or(500.0)), 0.0);
            let size = (place * Point::new(0.0, 1000.0) - from).hypot();
            self.all.add(&letter, from, to, size);
            for (_, text) in self.areas.iter_mut().filter(|(area, _)| area.contains(from)) {
                text.add(&letter, from, to, size);
            }
        }
    }

    fn draw_path(&mut self, _: &BezPath, _: DrawProps<'a>, _: &DrawMode) {}
    fn push_clip_path(&mut self, _: &ClipPath) {}
    fn push_transparency_group(&mut self, _: f32, _: Option<SoftMask<'a>>, _: BlendMode, _: bool, _: bool) {}
    fn draw_image(&mut self, _: Image<'a, '_>, _: ImageDrawProps<'a>) {}
    fn pop_clip(&mut self) {}
    fn pop_transparency_group(&mut self) {}
}

/// A text of the file's properties: UTF-16 or UTF-8 when it is marked so, else in PDF's own set,
/// whose letters are those of Windows-1252 but for a few signs.
fn text_string(bytes: &[u8]) -> String {
    let text = match bytes {
        [0xfe, 0xff, rest @ ..] => encoding_rs::UTF_16BE.decode_without_bom_handling(rest).0,
        [0xff, 0xfe, rest @ ..] => encoding_rs::UTF_16LE.decode_without_bom_handling(rest).0,
        [0xef, 0xbb, 0xbf, rest @ ..] => String::from_utf8_lossy(rest),
        _ => encoding_rs::WINDOWS_1252.decode_without_bom_handling(bytes).0,
    };
    text.chars().filter(|c| !c.is_control()).collect()
}

/// A date of the file on this computer's clock.
fn local_time(d: &DateTime) -> String {
    let offset = i32::from(d.utc_offset_hour) * 3600 + i32::from(d.utc_offset_hour).signum() * i32::from(d.utc_offset_minute) * 60;
    let at = chrono::NaiveDate::from_ymd_opt(d.year.into(), d.month.into(), d.day.into())
        .and_then(|day| day.and_hms_opt(d.hour.into(), d.minute.into(), d.second.into()))
        .and_then(|t| t.and_local_timezone(chrono::FixedOffset::east_opt(offset)?).single());
    at.map(|t| t.with_timezone(&chrono::Local).format("%Y-%m-%dT%H:%M:%S").to_string()).unwrap_or_default()
}

/// A small PDF for the tests: a page with "Hello world", and "Our prices" in two lines that link to
/// `/prices`, one to a closed port without a scheme and one inside the file.
#[doc(hidden)]
pub fn sample(base: &str) -> Vec<u8> {
    let drawn = "BT /F1 12 Tf 50 700 Td (Hello world.) Tj 0 -40 Td (Our) Tj 0 -14 Td (prices) Tj ET";
    let link = |y: u32, action: &str| format!("<</Type/Annot/Subtype/Link/Rect[50 {y} 200 {}]/A<<{action}>>>>", y + 12);
    let marks = [
        link(658, &format!("/S/URI/URI({base}/prices)")),
        link(644, &format!("/S/URI/URI({base}/prices)")),
        link(100, "/S/URI/URI(127.0.0.1:9/a)"),
        link(80, "/S/GoTo/D[3 0 R/Fit]"),
    ];
    let objects = [
        "<</Type/Catalog/Pages 2 0 R>>".to_string(),
        "<</Type/Pages/Kids[3 0 R]/Count 1>>".into(),
        format!("<</Type/Page/Parent 2 0 R/MediaBox[0 0 612 792]/Resources<</Font<</F1 5 0 R>>>>/Contents 4 0 R/Annots[{}]>>", marks.concat()),
        format!("<</Length {}>>stream\n{drawn}\nendstream", drawn.len()),
        "<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>".into(),
        "<</Title(Price list)/Author(\\376\\377\\001\\036\\000e)/Subject(Costs)/Keywords(a, b)/CreationDate(D:20240102030405Z)>>".into(),
    ];
    let (mut file, mut places) = ("%PDF-1.4\n".to_string(), String::new());
    for (i, o) in objects.iter().enumerate() {
        places += &format!("{:010} 00000 n \n", file.len());
        file += &format!("{} 0 obj\n{o}\nendobj\n", i + 1);
    }
    let table = file.len();
    file += &format!("xref\n0 7\n0000000000 65535 f \n{places}trailer\n<</Size 7/Root 1 0 R/Info 6 0 R>>\nstartxref\n{table}\n%%EOF\n");
    file.into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: PdfReading = PdfReading { store: true, properties: true, links: true, link_text: true };

    #[test]
    fn a_file_gives_its_properties_links_and_text() {
        let r = read(&sample("https://a.test"), ALL).expect("read");
        assert_eq!((r.title.as_str(), r.keywords.as_str()), ("Price list", "a, b"));
        let d = &r.details;
        assert_eq!((d.pages, d.author.as_str(), d.subject.as_str(), d.modified.as_str()), (1, "Ğe", "Costs", ""));
        assert_eq!((d.created.len(), d.created.get(..5)), (19, Some("2024-")));
        assert_eq!(r.text, "Hello world.\nOur\nprices\n");
        let link = |url: &str, text: &str| PdfLink { page: 1, url: url.into(), text: text.into() };
        assert_eq!(r.links, [link("https://a.test/prices", "Our prices"), link("127.0.0.1:9/a", "")]);
    }

    #[test]
    fn only_what_is_asked_for_is_read() {
        let r = read(&sample("https://a.test"), PdfReading::default()).expect("read");
        assert_eq!((r.title.as_str(), r.text.as_str(), &r.details), ("Price list", "", &PdfDetails::default()));
        // Without their text, two marks for one place can't be told apart from two links.
        assert_eq!(r.links.len(), 3);
    }

    #[test]
    fn what_is_no_pdf_is_an_error() {
        assert!(read(b"<html>not found</html>", ALL).is_err());
        assert!(read(b"%PDF-1.4\n", ALL).is_err());
    }
}
