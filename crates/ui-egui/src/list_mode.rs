//! List mode: the Upload menu (a file, typed URLs, the clipboard, an XML sitemap), the URL list
//! window and the order-keeping export. The crawl itself runs through `crawl.list`,
//! `crawl.sitemap_list` and `export.list`.

use egui::{Align2, Color32, Response, Sense, Ui, pos2, vec2};

use crate::Shell;
use crate::i18n::{tr, tr_args};
use crate::theme::Theme;
use crate::widgets::{Glyph, glyph, triangle_down};
use crawlcraft_core::urls::read_url_list;
use crawlcraft_engine::{Command, CrawlMode, SpiderState, google_sheets, list_file};

/// What the last upload was, so Start can crawl it again.
#[derive(Clone, Debug)]
pub enum ListSource {
    Urls(String),
    Sitemap(String),
    /// The address of a Google Sheet, read again each time.
    Sheet(String),
}

/// What the URL list window is asking for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DialogKind {
    Urls,
    Sitemap,
    Sheet,
}

/// A Google Sheet being read.
pub struct Reading {
    address: String,
    answer: std::sync::mpsc::Receiver<Result<String, String>>,
    /// A scheduled task crawls it.
    by_task: bool,
}

/// What the address of a Google Sheet looks like.
pub const SHEET_HINT: &str = "https://docs.google.com/spreadsheets/d/…/edit#gid=0";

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

/// Switches between the modes, but for Compare. The crawl data belongs to one mode, so it is cleared
/// (a running crawl is stopped first).
pub fn set_mode(shell: &mut Shell, mode: CrawlMode) {
    let keywords = crate::keyword_mode::leave(shell);
    if shell.compare.on {
        crate::compare::leave(shell);
    } else if shell.mode == mode {
        // The crawl that stood behind Keywords mode is there again.
        if keywords {
            shell.message = None;
        }
        return;
    }
    if shell.session.progress().total > 0 || shell.state() != SpiderState::Idle {
        shell.run(Command::Clear);
    }
    shell.mode = mode;
    shell.list_dialog = None;
    shell.leave_unused_tabs();
    shell.message = Some((format!("{}: {}", tr("Mode"), tr(mode.label())), false));
}

/// Starts crawling the URLs in `text` and says what reading it found.
pub fn crawl_text(shell: &mut Shell, text: String) {
    let list = read_url_list(&text);
    if list.urls.is_empty() {
        shell.message = Some((tr("No valid URLs found"), true));
        return;
    }
    let apis = shell.mode == CrawlMode::Apis;
    shell.run(if apis { Command::AskApis(text.clone()) } else { Command::StartList(text.clone()) });
    if shell.message.as_ref().is_some_and(|m| m.1) {
        return;
    }
    let max = shell.session.config().max_urls;
    let over = if max > 0 { list.urls.len().saturating_sub(max) } else { 0 };
    let mut parts = vec![tr(&format!("{}: {}", if apis { "URLs to ask about" } else { "URLs to crawl" }, list.urls.len() - over))];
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
    shell.run(if shell.mode == CrawlMode::Apis { Command::AskApisSitemap(text.clone()) } else { Command::StartSitemapList(text.clone()) });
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
        Some(ListSource::Sheet(address)) => crawl_sheet(shell, address, false),
        None => shell.list_dialog = Some(ListDialog::new(DialogKind::Urls)),
    }
}

/// Reads the Google Sheet at `address` in the background; [`tick`] crawls its URLs.
pub fn crawl_sheet(shell: &mut Shell, address: String, by_task: bool) {
    let (config, from) = (shell.session.config(), address.clone());
    let answer = crawlcraft_engine::in_background(move || google_sheets::read_list(&config, &from));
    shell.message = Some((tr("Reading the Google Sheet"), false));
    shell.sheet_reading = Some(Reading { address, answer, by_task });
}

/// Once a frame: crawls a Google Sheet that has been read, unless something else was started meanwhile.
pub fn tick(shell: &mut Shell, ctx: &egui::Context) {
    let Some(r) = &shell.sheet_reading else { return };
    let read = match r.answer.try_recv() {
        Err(std::sync::mpsc::TryRecvError::Empty) => return ctx.request_repaint_after(std::time::Duration::from_millis(200)),
        Err(std::sync::mpsc::TryRecvError::Disconnected) => Err("Google gave no answer".into()),
        Ok(read) => read,
    };
    let Some(r) = shell.sheet_reading.take() else { return };
    if !shell.mode.lists() || shell.state() != SpiderState::Idle {
        return;
    }
    match read {
        Err(why) => shell.message = Some((format!("Google Sheets: {}", crate::i18n::problem(&why)), true)),
        Ok(text) => {
            crawl_text(shell, text);
            if !shell.message.as_ref().is_some_and(|m| m.1) {
                shell.list_source = Some(ListSource::Sheet(r.address));
                if r.by_task {
                    shell.session.started_by_task();
                }
            }
        }
    }
}

/// Crawls the URLs in the list file at `path`.
pub fn crawl_file(shell: &mut Shell, path: &std::path::Path) {
    match list_file::read(path) {
        Ok(text) => crawl_text(shell, text),
        Err(e) => shell.message = Some((tr_args("Couldn't read {0}: {1}", &[&path.display().to_string(), &e]), true)),
    }
}

fn from_file(shell: &mut Shell) {
    let picked = rfd::FileDialog::new().set_title(tr("Upload URL List")).add_filter(tr("URL lists"), &list_file::EXTENSIONS).pick_file();
    if let Some(path) = picked {
        crawl_file(shell, &path);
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
        for (i, l) in ["From a File...", "Enter Manually...", "Paste", "Download XML Sitemap...", "From Google Sheets..."].into_iter().enumerate() {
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
        Some(4) => shell.list_dialog = Some(ListDialog::new(DialogKind::Sheet)),
        _ => {}
    }
}

/// Export in upload order (list mode only), next to Upload.
pub fn export_button(shell: &mut Shell, ui: &mut Ui) {
    let ok = shell.session.mode().lists() && shell.session.with_data(|d| !d.list_order.is_empty());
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
    let title = match kind {
        DialogKind::Urls => tr("URL List"),
        DialogKind::Sitemap => tr("Download XML Sitemap"),
        DialogKind::Sheet => tr("Download from Google Sheets"),
    };
    let found = if kind == DialogKind::Sheet { usize::from(google_sheets::is_address(&d.text)) } else { read_url_list(&d.text).urls.len() };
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
            DialogKind::Sitemap | DialogKind::Sheet => {
                let (label, hint) = if kind == DialogKind::Sheet {
                    ("The address of a Google Sheet that anyone with the link can view, or that CrawlCraft made", SHEET_HINT)
                } else {
                    ("XML sitemap address (a sitemap index is read too)", "https://example.com/sitemap.xml")
                };
                ui.label(tr(label));
                let edit = egui::TextEdit::singleline(&mut d.text).desired_width(f32::INFINITY).hint_text(hint);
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
            DialogKind::Sheet => crawl_sheet(shell, text, false),
        }
    } else if cancel || !open {
        shell.list_dialog = None;
    }
}
