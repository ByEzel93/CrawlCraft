//! List mode: the Upload menu (a file, typed URLs, the clipboard, an XML sitemap), the URL list
//! window and the order-keeping export. The crawl itself runs through `crawl.list`,
//! `crawl.sitemap_list` and `export.list`.

use egui::{Align2, Color32, Response, Sense, Ui, pos2, vec2};

use crate::Shell;
use crate::i18n::tr;
use crate::theme::Theme;
use crate::widgets::{Glyph, glyph, triangle_down};
use crawlcraft_core::urls::read_url_list;
use crawlcraft_engine::{Command, CrawlMode, SpiderState};

/// What the last upload was, so Start can crawl it again.
#[derive(Clone, Debug)]
pub enum ListSource {
    Urls(String),
    Sitemap(String),
}

/// What the URL list window is asking for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DialogKind {
    Urls,
    Sitemap,
}

pub struct ListDialog {
    pub kind: DialogKind,
    pub text: String,
    /// Give the text box focus on the first frame.
    pub focus: bool,
}

impl ListDialog {
    pub fn new(kind: DialogKind) -> ListDialog {
        ListDialog { kind, text: String::new(), focus: true }
    }
}

/// Switches between spider and list mode. The crawl data belongs to one mode, so it is cleared
/// (a running crawl is stopped first).
pub fn set_mode(shell: &mut Shell, mode: CrawlMode) {
    if shell.mode == mode {
        return;
    }
    if shell.session.progress().total > 0 || shell.state() != SpiderState::Idle {
        shell.run(Command::Clear);
    }
    shell.mode = mode;
    shell.list_dialog = None;
    shell.message = Some((format!("{}: {}", tr("Mode"), tr(mode.label())), false));
}

/// Starts crawling the URLs in `text` and says what reading it found.
pub fn crawl_text(shell: &mut Shell, text: String) {
    let list = read_url_list(&text);
    if list.urls.is_empty() {
        shell.message = Some((tr("No valid URLs found"), true));
        return;
    }
    shell.run(Command::StartList(text.clone()));
    if shell.message.as_ref().is_some_and(|m| m.1) {
        return;
    }
    let max = shell.session.config().max_urls;
    let over = if max > 0 { list.urls.len().saturating_sub(max) } else { 0 };
    let mut parts = vec![tr(&format!("URLs to crawl: {}", list.urls.len() - over))];
    if list.duplicates > 0 {
        parts.push(tr(&format!("Repeats dropped: {}", list.duplicates)));
    }
    if !list.invalid.is_empty() {
        parts.push(tr(&format!("Lines without a URL: {}", list.invalid.len())));
    }
    if over > 0 {
        parts.push(tr(&format!("Over the crawl limit: {over}")));
    }
    shell.message = Some((parts.join(", "), false));
    shell.list_source = Some(ListSource::Urls(text));
}

fn crawl_sitemaps(shell: &mut Shell, text: String) {
    if read_url_list(&text).urls.is_empty() {
        shell.message = Some((tr("No valid URLs found"), true));
        return;
    }
    shell.run(Command::StartSitemapList(text.clone()));
    if !shell.message.as_ref().is_some_and(|m| m.1) {
        shell.message = Some((tr("Reading the XML sitemap"), false));
        shell.list_source = Some(ListSource::Sitemap(text));
    }
}

/// Start in list mode: crawls the last upload again.
pub fn restart(shell: &mut Shell) {
    match shell.list_source.clone() {
        Some(ListSource::Urls(t)) => crawl_text(shell, t),
        Some(ListSource::Sitemap(t)) => crawl_sitemaps(shell, t),
        None => shell.list_dialog = Some(ListDialog::new(DialogKind::Urls)),
    }
}

/// What the Upload file picker offers: only files [`read_file`] reads.
const LIST_FILE_EXTENSIONS: [&str; 4] = ["txt", "csv", "tsv", "xml"];

/// Reads a list file. Spreadsheet workbooks aren't read; a CSV export of one is.
fn read_file(path: &std::path::Path) -> Result<String, String> {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    if matches!(ext.as_str(), "xlsx" | "xls" | "ods") {
        return Err(tr("Spreadsheet workbooks can't be read yet: save the list as CSV or text."));
    }
    let bytes = std::fs::read(path).map_err(|e| format!("{} {e}", tr("The file couldn't be read:")))?;
    Ok(crawlcraft_core::urls::list_file_text(path, String::from_utf8_lossy(&bytes).into_owned()))
}

fn from_file(shell: &mut Shell) {
    let picked = rfd::FileDialog::new().set_title(tr("Upload URL List")).add_filter(tr("URL lists"), &LIST_FILE_EXTENSIONS).pick_file();
    let Some(path) = picked else { return };
    let is_xml = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("xml"));
    if is_xml {
        // A sitemap file on disk: its <loc> entries are the list.
        match read_file(&path) {
            Ok(t) => {
                let sm = crawlcraft_core::sitemap::parse(&t);
                if sm.locs.is_empty() {
                    shell.message = Some((tr("No valid URLs found"), true));
                } else {
                    crawl_text(shell, sm.locs.join("\n"));
                }
            }
            Err(e) => shell.message = Some((e, true)),
        }
        return;
    }
    match read_file(&path) {
        Ok(t) => crawl_text(shell, t),
        Err(e) => shell.message = Some((e, true)),
    }
}

fn paste(shell: &mut Shell) {
    match arboard::Clipboard::new().and_then(|mut c| c.get_text()) {
        Ok(t) => crawl_text(shell, t),
        Err(_) => shell.message = Some((tr("The clipboard holds no text"), true)),
    }
}

// Sizes measured on the original's list-mode bar (DESIGN.md).
pub const UPLOAD_W: f32 = 93.0;
pub const EXPORT_W: f32 = 102.0;

/// The dark Upload button with its menu.
pub fn upload_button(shell: &mut Shell, ui: &mut Ui) {
    let label = tr("Upload");
    let enabled = shell.state() == SpiderState::Idle;
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(vec2(UPLOAD_W, Theme::TOOLBAR_CONTROL_HEIGHT), sense);
    let fill = if enabled && resp.hovered() { Theme::c().toolbar_control_hover } else { Theme::c().toolbar_control };
    let text = if enabled { Color32::WHITE } else { Theme::c().toolbar_disabled_text };
    let p = ui.painter();
    p.rect_filled(rect, Theme::radius(), fill);
    glyph(p, Glyph::Cloud, pos2(rect.left() + 17.5, rect.center().y), text);
    p.text(pos2(rect.left() + 32.0, rect.center().y), Align2::LEFT_CENTER, &label, Theme::font(Theme::FONT_TOOLBAR), text);
    triangle_down(p, pos2(rect.right() - 14.0, rect.center().y), 6.0, text);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, enabled, &label));
    upload_menu(shell, &resp);
}

fn upload_menu(shell: &mut Shell, resp: &Response) {
    let mut chosen = None;
    egui::Popup::menu(resp).show(|ui| {
        for (i, l) in ["From a File...", "Enter Manually...", "Paste", "Download XML Sitemap..."].into_iter().enumerate() {
            if ui.button(tr(l)).clicked() {
                chosen = Some(i);
            }
        }
    });
    match chosen {
        Some(0) => from_file(shell),
        Some(1) => shell.list_dialog = Some(ListDialog::new(DialogKind::Urls)),
        Some(2) => paste(shell),
        Some(3) => shell.list_dialog = Some(ListDialog::new(DialogKind::Sitemap)),
        _ => {}
    }
}

/// Export in upload order (list mode only), next to Upload.
pub fn export_button(shell: &mut Shell, ui: &mut Ui) {
    let ok = shell.session.mode() == CrawlMode::List && shell.session.with_data(|d| !d.list_order.is_empty());
    let (fill, text) = if ok { (Theme::c().toolbar_control, Color32::WHITE) } else { (Theme::c().toolbar_disabled, Theme::c().toolbar_disabled_text) };
    let colors = crate::widgets::BarColors { fill, hover: Theme::c().toolbar_control_hover, text };
    let resp = crate::widgets::bar_button(ui, &tr("Export"), EXPORT_W, colors, Some(Glyph::Upload), ok)
        .on_hover_text(tr("Exports the list's URLs in the order they were uploaded"));
    if resp.clicked() {
        let path = rfd::FileDialog::new()
            .set_title(tr("Export"))
            .set_directory(crate::menu::downloads())
            .set_file_name("list_export.csv")
            .add_filter("CSV", &["csv"])
            .save_file();
        if let Some(path) = path {
            shell.run(Command::ExportList(path));
        }
    }
}

/// The URL list window (Enter Manually / Download XML Sitemap).
pub fn dialog(shell: &mut Shell, ctx: &egui::Context) {
    let Some(d) = shell.list_dialog.as_mut() else { return };
    let mut open = true;
    let (mut ok, mut cancel) = (false, false);
    let kind = d.kind;
    let title = if kind == DialogKind::Urls { tr("URL List") } else { tr("Download XML Sitemap") };
    let found = read_url_list(&d.text).urls.len();
    crate::widgets::dialog(title, ctx).open(&mut open).resizable(true).default_width(560.0).show(ctx, |ui| {
        match kind {
            DialogKind::Urls => {
                ui.label(tr("Enter one URL per line, or paste rows from a spreadsheet."));
                egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                    let edit = egui::TextEdit::multiline(&mut d.text).desired_rows(14).desired_width(f32::INFINITY).font(Theme::font(Theme::FONT));
                    let r = ui.add(edit);
                    if std::mem::take(&mut d.focus) {
                        r.request_focus();
                    }
                });
                ui.label(egui::RichText::new(tr(&format!("{found} URLs found"))).color(Theme::c().text_prompt));
            }
            DialogKind::Sitemap => {
                ui.label(tr("XML sitemap address (a sitemap index is read too)"));
                let edit = egui::TextEdit::singleline(&mut d.text).desired_width(f32::INFINITY).hint_text("https://example.com/sitemap.xml");
                let r = ui.add(edit);
                if std::mem::take(&mut d.focus) {
                    r.request_focus();
                }
                if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && found > 0 {
                    ok = true;
                }
            }
        }
        ui.add_space(6.0);
        match crate::widgets::ok_cancel(ui, found > 0) {
            Some(true) => ok = true,
            Some(false) => cancel = true,
            None => {}
        }
    });
    if ok {
        let text = std::mem::take(&mut d.text);
        shell.list_dialog = None;
        match kind {
            DialogKind::Urls => crawl_text(shell, text),
            DialogKind::Sitemap => crawl_sitemaps(shell, text),
        }
    } else if cancel || !open {
        shell.list_dialog = None;
    }
}

#[cfg(test)]
mod tests {
    use super::{LIST_FILE_EXTENSIONS, read_file};

    #[test]
    fn the_upload_picker_offers_only_files_that_can_be_read() {
        let dir = std::env::temp_dir().join(format!("crawlcraft-list-files-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for ext in LIST_FILE_EXTENSIONS {
            let path = dir.join(format!("list.{ext}"));
            std::fs::write(&path, "https://example.com/\n").unwrap();
            assert!(read_file(&path).is_ok(), "the picker offers .{ext}, but it is refused");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
