//! CrawlCraft desktop app.
//!
//! `--screenshot <file.png>` opens the window without taking focus, draws about 120 frames,
//! saves the window as a PNG and exits. `--url <address>` fills the address field.

// Release builds on Windows open no console window beside the app.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(target_os = "macos")]
mod mac_window;
#[cfg(target_os = "macos")]
mod native_menu;
#[cfg(target_os = "macos")]
mod opened_files;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use clap::Parser;
use crawlcraft_core::TabId;
use crawlcraft_ui_egui::Shell;
use crawlcraft_ui_egui::config_window::Page;

#[derive(Parser)]
#[command(name = "crawlcraft", version, about = "CrawlCraft: crawl a website and audit its pages")]
struct Args {
    /// Save a picture of the window to this PNG after about 120 frames, then exit.
    #[arg(long)]
    screenshot: Option<PathBuf>,
    /// Put this address in the URL field.
    #[arg(long)]
    url: Option<String>,
    /// Start crawling the `--url` address as soon as the window opens.
    #[arg(long, requires = "url")]
    crawl: bool,
    /// Open in list mode and crawl the URLs in this file (one a line, or a CSV export).
    #[arg(long, conflicts_with = "crawl")]
    list: Option<PathBuf>,
    /// Open in SERP mode with the titles and descriptions in this CSV or Excel file.
    #[arg(long, conflicts_with_all = ["crawl", "list", "open", "file", "compare", "library_crawl", "task", "resume_crawl"])]
    serp: Option<PathBuf>,
    /// Open a saved crawl (.crawlcraft), as File › Import... does. Also taken as the only plain
    /// argument, so the system can open a file with the app.
    #[arg(long, conflicts_with_all = ["crawl", "list"])]
    open: Option<PathBuf>,
    /// A saved crawl to open, given without `--open`.
    #[arg(conflicts_with_all = ["crawl", "list", "open"])]
    file: Option<PathBuf>,
    /// Compare two saved crawls (.crawlcraft), the current one and then the previous one, as Mode › Compare does.
    #[arg(long, num_args = 2, value_names = ["CURRENT", "PREVIOUS"], conflicts_with_all = ["crawl", "list", "open", "file", "library_crawl", "task", "resume_crawl"])]
    compare: Option<Vec<PathBuf>>,
    /// Open this crawl of the crawl library, by its id.
    #[arg(long, value_name = "ID", conflicts_with_all = ["crawl", "list", "open", "file"])]
    library_crawl: Option<String>,
    /// Run this scheduled task (a file of File › Scheduling), as the system's scheduler does: a
    /// headless one without a window, then exit; another in the window.
    #[arg(long, value_name = "FILE", conflicts_with_all = ["crawl", "list", "open", "file", "library_crawl"])]
    task: Option<PathBuf>,
    /// Go on with this paused crawl of the crawl library in `--library`, by its id, without a window, then exit.
    #[arg(long, value_name = "ID", requires = "library", conflicts_with_all = ["crawl", "list", "open", "file", "library_crawl", "task"])]
    resume_crawl: Option<String>,
    /// The folder of the crawl library, for `--resume-crawl`.
    #[arg(long, value_name = "FOLDER", requires = "resume_crawl")]
    library: Option<PathBuf>,
    /// Interface language for this run (`en`, `tr`), without changing the saved choice.
    #[arg(long)]
    lang: Option<String>,
    /// Draw the picture in dark colours.
    #[arg(long, requires = "screenshot")]
    dark: bool,
    /// Open on this tab, by its command id (`dashboard`, `response_codes`, `social`...).
    #[arg(long)]
    tab: Option<String>,
    /// Show the main table as a tree of sites and folders.
    #[arg(long)]
    tree: bool,
    /// Open the right-hand panel on this tab, by its English title (`Issues`, `Site Structure`...).
    #[arg(long)]
    right_tab: Option<String>,
    /// Open the lower panel on this tab, by its English title (`Inlinks`, `Structured Data Details`...).
    #[arg(long)]
    lower_tab: Option<String>,
    /// Select this URL of the crawl opened with `--open`.
    #[arg(long, requires = "open")]
    select: Option<String>,
    /// Show only this segment of the crawl opened with `--open`, by its name.
    #[arg(long, requires = "open")]
    segment: Option<String>,
    /// Open the configuration dialog at this page (`crawl`, `rendering`, `include`, `useragent`...).
    #[arg(long)]
    config_page: Option<String>,
    /// Open the Settings dialog at this page (`language`, `licence`...).
    #[arg(long)]
    settings_page: Option<String>,
    /// With `--compare`: open its settings at this page (`change-detection`, `url-mapping`).
    #[arg(long, requires = "compare")]
    compare_page: Option<String>,
    /// With `--menu sitemaps.xml` or `sitemaps.images`: the window's page (`pages`, `images`...).
    #[arg(long, requires = "menu")]
    sitemap_page: Option<String>,
    /// Check for updates at once and show the result (also in debug builds).
    #[arg(long)]
    check_updates: bool,
    /// Run this menu item once the window opens, by its id (`file.crawls`, `file.rename`,
    /// `reports.redirect_chains`...).
    #[arg(long, value_name = "ID")]
    menu: Option<String>,
}

const SCREENSHOT_FRAME: u32 = 120;
/// With `--crawl`, wait for the crawl to settle before the picture (frames at about 60 a second).
const CRAWL_SCREENSHOT_FRAME: u32 = 900;

struct App {
    shell: Shell,
    screenshot: Option<PathBuf>,
    frame: u32,
    captured: Arc<Mutex<Option<Arc<egui::ColorImage>>>>,
    requested: bool,
    crawling: bool,
    #[cfg(target_os = "macos")]
    native: Option<native_menu::NativeMenu>,
    /// The language generation the native menu was built in.
    #[cfg(target_os = "macos")]
    menu_generation: u64,
    /// Whether the window's title bar has been styled (it's done once the window exists).
    #[cfg(target_os = "macos")]
    title_bar_styled: bool,
    #[cfg(target_os = "macos")]
    opened_files: Option<opened_files::OpenedFiles>,
}

impl App {
    fn save_and_close(&mut self, ctx: &egui::Context) {
        let Some(path) = self.screenshot.clone() else { return };
        let image = self.captured.lock().ok().and_then(|mut g| g.take());
        let Some(image) = image else { return };
        let [w, h] = image.resolution();
        let bytes: Vec<u8> = image.pixels().iter().flat_map(|p| p.to_array()).collect();
        if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            let _ = std::fs::create_dir_all(dir);
        }
        match image::RgbaImage::from_raw(w as u32, h as u32, bytes) {
            Some(img) => {
                if let Err(e) = img.save(&path) {
                    eprintln!("Couldn't save {}: {e}", path.display());
                }
            }
            None => eprintln!("The screenshot had an unexpected size."),
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }
}

impl eframe::App for App {
    /// Runs for a hidden window too, so a file opened then brings it back.
    #[cfg(target_os = "macos")]
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if let Some(file) = self.opened_files.as_ref().and_then(opened_files::OpenedFiles::take) {
            crawlcraft_ui_egui::menu::open_file(&mut self.shell, file);
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        #[cfg(target_os = "macos")]
        {
            // A language change or a new recently used entry rebuilds the menu bar.
            let generation = crawlcraft_ui_egui::menu::generation(&self.shell);
            if self.native.is_some() && generation != self.menu_generation {
                self.native = native_menu::NativeMenu::install(&self.shell, ui.ctx());
                self.menu_generation = generation;
                self.shell.native_menu = self.native.is_some();
            }
            if let Some(n) = self.native.as_mut() {
                n.update(&mut self.shell, ui.ctx());
            }
            if !self.title_bar_styled {
                self.title_bar_styled = mac_window::style_title_bar();
            }
        }
        self.shell.ui(ui);
        if self.screenshot.is_some() {
            self.frame += 1;
            let ctx = ui.ctx().clone();
            let due = if self.crawling { CRAWL_SCREENSHOT_FRAME } else { SCREENSHOT_FRAME };
            if self.frame >= due && !self.requested {
                self.requested = true;
                let slot = self.captured.clone();
                let waker = ctx.clone();
                ctx.request_screenshot(move |img| {
                    if let Ok(mut g) = slot.lock() {
                        *g = Some(img);
                    }
                    waker.request_repaint();
                });
            }
            self.save_and_close(&ctx);
            ctx.request_repaint();
        }
    }
}

/// Exits with how a run without a window went.
fn exit_after(run: &crawlcraft_engine::schedule::Run) -> ! {
    let failed = run.outcome == crawlcraft_engine::schedule::Outcome::Error;
    if !run.message.is_empty() {
        eprintln!("{}", run.message);
    }
    std::process::exit(i32::from(failed));
}

fn use_language(code: &str) {
    match crawlcraft_ui_egui::i18n::Lang::from_code(code) {
        Some(l) => crawlcraft_ui_egui::i18n::set_language(l),
        None => eprintln!("Unknown language {code}; using the saved or system language."),
    }
}

fn main() -> eframe::Result<()> {
    if crawlcraft_engine::pdf::serve() {
        return Ok(());
    }
    let args = Args::parse();
    if let (Some(id), Some(library)) = (&args.resume_crawl, &args.library) {
        exit_after(&crawlcraft_engine::schedule::resume_headless(library, id));
    }
    let task = match args.task.as_deref().map(crawlcraft_engine::schedule::read) {
        Some(Ok(t)) if t.headless => exit_after(&crawlcraft_engine::schedule::run_headless(args.task.as_deref().unwrap_or(std::path::Path::new("")))),
        Some(Ok(t)) => Some(t),
        Some(Err(why)) => {
            eprintln!("{why}");
            std::process::exit(1);
        }
        None => None,
    };
    // Screenshot mode keeps its settings, recent lists, usage counts and crawl library in a folder
    // of its own, so the picture never reads or changes the person's files. The folder is removed at exit.
    let scratch = if args.screenshot.is_some() {
        match crawlcraft_engine::private_temp::folder("screenshot") {
            Ok(dir) => {
                crawlcraft_engine::library::set_app_folder(dir.clone());
                Some(dir)
            }
            Err(e) => {
                eprintln!("Couldn't make a folder for the screenshot: {e}");
                std::process::exit(1);
            }
        }
    } else {
        None
    };
    crawlcraft_ui_egui::debug_window::note_crashes();
    let quiet = args.screenshot.is_some();
    // The app id names the window to Linux desktops (Wayland app id, X11 class), so it matches
    // packaging/linux/io.github.byezel93.crawlcraft.desktop and shows its icon.
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("CrawlCraft")
        .with_app_id("io.github.byezel93.crawlcraft")
        .with_inner_size([1470.0, 846.0])
        .with_min_inner_size([960.0, 600.0]);
    if let Some(icon) = app_icon() {
        viewport = viewport.with_icon(icon);
    }
    if quiet {
        viewport = viewport.with_active(false);
        #[cfg(target_os = "windows")]
        {
            viewport = viewport.with_window_level(egui::WindowLevel::AlwaysOnBottom);
        }
    }
    let mut options = eframe::NativeOptions { viewport, ..Default::default() };
    if quiet {
        options.run_and_return = true;
        #[cfg(target_os = "macos")]
        {
            options.event_loop_builder = Some(Box::new(|b| {
                use winit::platform::macos::EventLoopBuilderExtMacOS;
                b.with_activate_ignoring_other_apps(false);
            }));
        }
    }
    crawlcraft_ui_egui::i18n::set_language(crawlcraft_ui_egui::i18n::initial_language());
    let lang = args.lang.clone();
    let dark = args.dark;
    let url = args.url.clone();
    let list = args.list.clone();
    let serp = args.serp.clone();
    let tab =
        match args.tab.as_deref().map(|t| (t, TabId::from_id(t).or_else(|| args.compare.as_ref().and(Some(TabId::ChangeDetection)).filter(|c| c.id() == t)))) {
            Some((t, None)) => {
                eprintln!("Unknown tab {t}; opening on the default tab.");
                None
            }
            Some((_, found)) => found,
            None => None,
        };
    let crawl = args.crawl || list.is_some();
    let open = args.open.clone().or_else(|| args.file.clone());
    let library_crawl = args.library_crawl.clone();
    let compare = args.compare.clone();
    let screenshot = args.screenshot.clone();
    // Screenshot mode makes no update check, not even when asked for.
    let check_updates = args.check_updates && !quiet;
    let right_tab = args.right_tab.as_deref().and_then(|t| crawlcraft_ui_egui::OverviewTab::ALL.into_iter().find(|o| o.title().eq_ignore_ascii_case(t)));
    let lower_tab = args.lower_tab.as_deref().and_then(|t| crawlcraft_ui_egui::DetailTab::ALL.into_iter().find(|o| o.title().eq_ignore_ascii_case(t)));
    let select = args.select.clone();
    let segment = args.segment.clone();
    let menu_action = match args.menu.as_deref() {
        Some(id) => match crawlcraft_ui_egui::menu::MenuAction::from_id(id) {
            Some(a) => Some(a),
            None => {
                eprintln!("Unknown menu item {id}");
                None
            }
        },
        None => None,
    };
    let tree = args.tree;
    let compare_page = args.compare_page.as_deref().and_then(|id| crawlcraft_ui_egui::compare_window::ComparePage::ALL.into_iter().find(|p| p.id() == id));
    let sitemap_page = args.sitemap_page.as_deref().and_then(|id| crawlcraft_ui_egui::sitemap_window::SitemapPage::ALL.into_iter().find(|p| p.id() == id));
    let settings_page = args.settings_page.as_deref().and_then(|id| crawlcraft_ui_egui::settings_window::SettingsPage::ALL.into_iter().find(|p| p.id() == id));
    let config_page = match args.config_page.as_deref().map(|id| (id, Page::all().into_iter().find(|p| p.id() == id))) {
        Some((id, None)) => {
            eprintln!("Unknown configuration page {id}; the pages are: {}", Page::all().iter().map(|p| p.id()).collect::<Vec<_>>().join(", "));
            None
        }
        Some((_, found)) => found,
        None => None,
    };
    // A picture's run takes no files: it shows what its command line asks for.
    #[cfg(target_os = "macos")]
    let opened_files = (!quiet).then(opened_files::OpenedFiles::listen);
    let result = eframe::run_native(
        "CrawlCraft",
        options,
        Box::new(move |cc| {
            if let Some(code) = lang {
                use_language(&code);
            }
            let mut shell = Shell::default();
            if quiet {
                // No check at start: a picture's run looks for no update.
                shell.updates.prefs.auto = false;
            }
            if dark {
                shell.app.theme = crawlcraft_ui_egui::app_settings::ThemeChoice::Dark;
            }
            // After the shell: it holds the saved theme and accent the visuals are made from.
            shell.apply_theme(&cc.egui_ctx, true);
            if let Some(t) = tab {
                shell.tab = t;
            }
            shell.tree_view = tree;
            if let Some(t) = right_tab {
                shell.overview_tab = t;
            }
            if check_updates {
                shell.updates.check(true, &cc.egui_ctx);
            }
            if shell.app.mcp_auto_start && !quiet {
                let settings = shell.app.clone();
                crawlcraft_ui_egui::mcp_server::start(&mut shell, &settings, &cc.egui_ctx);
            }
            if let Some(p) = settings_page {
                crawlcraft_ui_egui::settings_window::open(&mut shell, Some(p));
            }
            if let Some(p) = config_page {
                crawlcraft_ui_egui::config_window::open(&mut shell, p);
            }
            if let Some(u) = url {
                shell.url_input = u.clone();
                if crawl && list.is_none() {
                    shell.run(crawlcraft_engine::Command::Start(u));
                }
            }
            if let Some(file) = open {
                shell.run(crawlcraft_engine::Command::OpenCrawl(file));
            }
            if let Some([current, previous]) = compare.as_deref() {
                crawlcraft_ui_egui::compare::open(&mut shell, current.clone(), previous.clone(), compare_page, &cc.egui_ctx);
            }
            if let Some(id) = library_crawl {
                crawlcraft_ui_egui::crawls::open(&mut shell, id, &cc.egui_ctx);
            }
            if let Some(t) = &task {
                crawlcraft_ui_egui::scheduling::start(&mut shell, t);
            }
            if let Some(t) = lower_tab {
                shell.detail_tab = t;
            }
            if select.is_some() {
                shell.selected_url = select;
            }
            if let Some(name) = segment {
                let choices = crawlcraft_core::segments::Pick::choices(&shell.session.config().segments);
                match choices.iter().find(|(_, n)| n.eq_ignore_ascii_case(&name)) {
                    Some((pick, _)) => shell.run(crawlcraft_engine::Command::ShowSegment(*pick)),
                    None => shell.message = Some((crawlcraft_ui_egui::i18n::tr_args("There is no segment {0}", &[&name]), true)),
                }
            }
            if let Some(a) = menu_action {
                crawlcraft_ui_egui::menu::apply(&mut shell, a, &cc.egui_ctx);
            }
            if let (Some(p), Some(w)) = (sitemap_page, shell.sitemap.as_mut()) {
                w.page = p;
            }
            if let Some(file) = serp {
                crawlcraft_ui_egui::list_mode::set_mode(&mut shell, crawlcraft_engine::CrawlMode::Serp);
                crawlcraft_ui_egui::serp_mode::open(&mut shell, &file);
            }
            if let Some(file) = list {
                crawlcraft_ui_egui::list_mode::set_mode(&mut shell, crawlcraft_engine::CrawlMode::List);
                crawlcraft_ui_egui::list_mode::crawl_file(&mut shell, &file);
            }
            // On macOS the menus go in the system menu bar at the top of the screen.
            #[cfg(target_os = "macos")]
            let menu_generation = crawlcraft_ui_egui::menu::generation(&shell);
            #[cfg(target_os = "macos")]
            let native = native_menu::NativeMenu::install(&shell, &cc.egui_ctx);
            #[cfg(target_os = "macos")]
            {
                shell.native_menu = native.is_some();
            }
            #[cfg(target_os = "macos")]
            if let Some(o) = &opened_files {
                o.wake(&cc.egui_ctx);
            }
            Ok(Box::new(App {
                shell,
                screenshot,
                frame: 0,
                captured: Arc::new(Mutex::new(None)),
                requested: false,
                crawling: crawl,
                #[cfg(target_os = "macos")]
                native,
                #[cfg(target_os = "macos")]
                menu_generation,
                #[cfg(target_os = "macos")]
                title_bar_styled: false,
                #[cfg(target_os = "macos")]
                opened_files,
            }))
        }),
    );
    if let Some(dir) = scratch {
        let _ = std::fs::remove_dir_all(dir);
    }
    result
}

/// The app icon (window, Dock and taskbar). macOS gets the render padded onto Apple's icon grid
/// (the tile is 824/1024 of the canvas), so it sits the same size as other Dock icons; elsewhere
/// the tile fills the icon.
fn app_icon() -> Option<egui::IconData> {
    #[cfg(target_os = "macos")]
    let bytes = include_bytes!("../../../assets/app-icon/macos/crawlcraft-mac-512.png");
    #[cfg(not(target_os = "macos"))]
    let bytes = include_bytes!("../../../assets/app-icon/hicolor/256x256/apps/crawlcraft.png");
    let img = image::load_from_memory_with_format(bytes, image::ImageFormat::Png).ok()?.into_rgba8();
    let (width, height) = img.dimensions();
    Some(egui::IconData { rgba: img.into_raw(), width, height })
}

#[cfg(test)]
mod tests {
    // The packaging sources, as text. A release build can't run in a unit test, so these guard
    // what the scripts and the workflow ship: NOTICE travels with every licence text.
    const MACOS_BUNDLE: &str = include_str!("../../../scripts/macos-bundle.sh");
    const DMG_SETTINGS: &str = include_str!("../../../packaging/macos/dmg/settings.py");
    const LINUX_PACKAGE: &str = include_str!("../../../scripts/linux-package.sh");
    const RELEASE: &str = include_str!("../../../.github/workflows/release.yml");

    #[test]
    fn every_archive_ships_notice_with_the_licences() {
        let sources = [("macos-bundle.sh", MACOS_BUNDLE), ("settings.py", DMG_SETTINGS), ("linux-package.sh", LINUX_PACKAGE), ("release.yml", RELEASE)];
        for (name, source) in sources {
            let licence_lines: Vec<&str> = source.lines().filter(|line| line.contains("LICENSE-APACHE")).collect();
            assert!(!licence_lines.is_empty(), "{name} ships no licence text");
            for line in licence_lines {
                assert!(line.contains("NOTICE") && line.contains("LICENSE-MIT"), "{name} ships a licence without NOTICE: {line}");
            }
        }
    }

    #[test]
    fn deb_installs_a_copyright_file() {
        assert!(LINUX_PACKAGE.contains("usr/share/doc/crawlcraft/copyright"));
    }

    /// Release builds take these from the file, so a missing one is found here rather than in Finder.
    #[test]
    fn info_plist_declares_its_versions() {
        let plist = include_str!("../macos/Info.plist");
        for key in ["CFBundleShortVersionString", "CFBundleVersion", "LSMinimumSystemVersion", "CFBundleDocumentTypes", "UTExportedTypeDeclarations"] {
            assert!(plist.contains(&format!("<key>{key}</key>")), "Info.plist lacks {key}");
        }
    }
}
