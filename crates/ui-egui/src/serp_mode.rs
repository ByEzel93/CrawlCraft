//! SERP mode: the Upload File button. The file itself is read through `crawl.serp`.

use std::path::Path;

use egui::Ui;

use crate::i18n::tr;
use crate::list_mode::UPLOAD_W;
use crate::theme::Theme;
use crate::widgets::{BarColors, Glyph, bar_button};
use crate::{DetailTab, ModeTabs, OverviewTab, Shell};
use crawlcraft_core::TabId;
use crawlcraft_engine::{Command, CrawlMode, serp_file};

/// The tabs of the mode; the file says nothing of what the others show.
pub(crate) const TABS: ModeTabs =
    ModeTabs { main: &[TabId::PageTitles, TabId::MetaDescription], lower: &[DetailTab::SerpSnippet], right: &[OverviewTab::Overview] };

/// Whether the window is in SERP mode.
pub fn on(shell: &Shell) -> bool {
    shell.mode == CrawlMode::Serp && !shell.compare.on
}

/// Shows the titles and descriptions in the file at `path`.
pub fn open(shell: &mut Shell, path: &Path) {
    shell.run(Command::OpenSerp(path.to_path_buf()));
    let Some((said, failed)) = &mut shell.message else { return };
    if *failed {
        *said = tr(said);
    } else {
        *said = said.split(", ").map(tr).collect::<Vec<_>>().join(", ");
        shell.serp_source = Some(path.to_path_buf());
        // Nothing is crawled here, so there is no end of a crawl to save it at.
        crate::crawls::save_if_changed(shell);
    }
}

/// Start in SERP mode: reads the last file again.
pub fn restart(shell: &mut Shell) {
    match shell.serp_source.clone() {
        Some(path) => open(shell, &path),
        None => upload(shell),
    }
}

fn upload(shell: &mut Shell) {
    let picked = rfd::FileDialog::new().set_title(tr("Upload File")).add_filter(tr("Titles and descriptions"), &serp_file::EXTENSIONS).pick_file();
    if let Some(path) = picked {
        open(shell, &path);
    }
}

pub fn upload_button(shell: &mut Shell, ui: &mut Ui) {
    let colors = BarColors { fill: Theme::c().toolbar_control, hover: Theme::c().toolbar_control_hover, text: egui::Color32::WHITE };
    let hint = tr("A CSV or Excel file with the columns URL, Title and Description");
    if bar_button(ui, &tr("Upload File"), UPLOAD_W, colors, Some(Glyph::Cloud), true).on_hover_text(hint).clicked() {
        upload(shell);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mode_shows_only_what_a_file_of_titles_fills() {
        let path = std::env::temp_dir().join(format!("crawlcraft-serp-mode-{}.csv", std::process::id()));
        std::fs::write(&path, "URL,Title,Description\nhttps://a.test/,Shoes,Red ones\n").expect("write");
        let mut shell = Shell::default();
        let all = shell.main_tabs().len();
        crate::list_mode::set_mode(&mut shell, CrawlMode::Serp);
        open(&mut shell, &path);
        assert_eq!(shell.session.with_data(|d| d.records.len()), 1, "{:?}", shell.message);
        assert_eq!(shell.main_tabs(), TABS.main);
        assert_eq!((shell.tab, shell.detail_tab, shell.overview_tab), (TABS.main[0], DetailTab::SerpSnippet, OverviewTab::Overview));
        assert_eq!((shell.detail_tabs().len(), shell.overview_tabs().len()), (1, 1));
        crate::list_mode::set_mode(&mut shell, CrawlMode::Spider);
        assert_eq!(shell.main_tabs().len(), all, "the tabs are back");
        crate::list_mode::set_mode(&mut shell, CrawlMode::Apis);
        assert_eq!((shell.main_tabs().len(), shell.tab, shell.detail_tab), (4, TabId::Internal, DetailTab::UrlDetails));
        crate::list_mode::crawl_text(&mut shell, "https://a.test/".into());
        assert!(shell.message.as_ref().is_some_and(|m| m.1), "no service is on: {:?}", shell.message);
        assert!(shell.session.with_data(|d| d.records.is_empty()), "the data belongs to one mode");
        let _ = std::fs::remove_file(path);
    }
}
