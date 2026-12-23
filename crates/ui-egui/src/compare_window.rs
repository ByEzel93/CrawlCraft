//! The settings of Mode › Compare: what to look for on the pages both crawls have, and how to find a page of the
//! previous crawl in the current one.

use crawlcraft_core::CrawlConfig;
use crawlcraft_core::changes::{Check, CompareOptions};
use crawlcraft_core::rules::UrlRules;
use egui::Ui;

use crate::Shell;
use crate::i18n::tr;
use crate::page_icons::Icon;
use crate::pages_dialog::{self, PageRow, card, card_about, page_row, row, setting_with, spin, switch};
use crate::theme::Theme;
use crate::tick_rows::{Fold, Tick, TickRow, tick_columns};

/// A page of the window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ComparePage {
    #[default]
    ChangeDetection,
    UrlMapping,
}

impl ComparePage {
    pub const ALL: [ComparePage; 2] = [ComparePage::ChangeDetection, ComparePage::UrlMapping];

    fn label(self) -> &'static str {
        match self {
            ComparePage::ChangeDetection => "Change Detection",
            ComparePage::UrlMapping => "URL Mapping",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            ComparePage::ChangeDetection => "change-detection",
            ComparePage::UrlMapping => "url-mapping",
        }
    }

    fn description(self) -> &'static str {
        match self {
            ComparePage::ChangeDetection => {
                "What to look for on the internal HTML pages that are in both crawls. The Change Detection tab lists the pages where it changed."
            }
            ComparePage::UrlMapping => "Compares a site with one whose URLs are different, such as a live site with its test copy.",
        }
    }

    fn icon(self) -> Icon {
        match self {
            ComparePage::ChangeDetection => Icon::Lines,
            ComparePage::UrlMapping => Icon::Rewrite,
        }
    }

    fn changed(self, o: &CompareOptions) -> bool {
        let d = CompareOptions::default();
        match self {
            ComparePage::ChangeDetection => CompareOptions { mapping: d.mapping.clone(), ..o.clone() } != d,
            ComparePage::UrlMapping => o.mapping != d.mapping,
        }
    }

    /// Why this page's settings can't be used.
    fn error(self, o: &CompareOptions) -> Option<String> {
        match self {
            ComparePage::ChangeDetection => None,
            ComparePage::UrlMapping => UrlRules::compile(&CrawlConfig { rewrite: o.mapping.clone(), ..CrawlConfig::default() }).err(),
        }
    }
}

/// The open window: the page shown and what is being edited.
pub struct CompareWindow {
    page: ComparePage,
    draft: CompareOptions,
    /// The URL to try the mapping on.
    test: String,
}

pub fn open(shell: &mut Shell, page: ComparePage) {
    shell.compare_window = Some(CompareWindow { page, draft: shell.app.compare.clone(), test: String::new() });
}

pub fn show(shell: &mut Shell, ctx: &egui::Context) {
    let Some(w) = shell.compare_window.as_mut() else { return };
    let (mut open, mut apply, mut cancel) = (true, false, false);
    let errors: Vec<String> = ComparePage::ALL.iter().filter_map(|p| p.error(&w.draft)).collect();
    let messages: Vec<&str> = errors.iter().map(String::as_str).collect();
    pages_dialog::window(tr("Compare Settings"), ctx)
        .id(egui::Id::unique("compare_settings"))
        .open(&mut open)
        .default_size([860.0, 660.0])
        .min_size([680.0, 440.0])
        .show(ctx, |ui| {
            pages_dialog::panes(
                ui,
                "compare_settings",
                w,
                |ui, _| (apply, cancel) = pages_dialog::footer(ui, &messages),
                list,
                |ui, w| {
                    egui::ScrollArea::vertical().id_salt(w.page).auto_shrink([false, false]).show(ui, |ui| page(ui, w));
                },
            );
        });
    cancel |= !open || ctx.input(|i| i.key_pressed(egui::Key::Escape));
    if (apply && errors.is_empty()) || cancel {
        let done = shell.compare_window.take();
        if let Some(w) = done.filter(|_| !cancel) {
            crate::compare::set_options(shell, w.draft, ctx);
        }
    }
}

fn list(ui: &mut Ui, w: &mut CompareWindow) {
    ui.add_space(12.0);
    for p in ComparePage::ALL {
        let label = tr(p.label());
        let (error, changed) = (p.error(&w.draft).is_some(), p.changed(&w.draft));
        let row = PageRow { label: &label, icon: Some(p.icon()), depth: 0, chosen: w.page == p, error, changed, group: None };
        if page_row(ui, &row).chosen {
            w.page = p;
        }
    }
}

fn page(ui: &mut Ui, w: &mut CompareWindow) {
    pages_dialog::header(ui, None, &tr(w.page.label()), &tr(w.page.description()));
    match w.page {
        ComparePage::ChangeDetection => changes(ui, &mut w.draft),
        ComparePage::UrlMapping => crate::config_more::rewriting(ui, &mut w.draft.mapping, true, &mut w.test),
    }
    ui.add_space(8.0);
}

fn changes(ui: &mut Ui, o: &mut CompareOptions) {
    card(ui, "", None, |ui| {
        let all = tr("Select All");
        let row = TickRow { label: &all, chosen: o.checks.len(), total: Check::ALL.len(), strong: true, fold: Fold::Never };
        if let Some(on) = row.show(ui).set {
            o.checks = if on { Check::ALL.into() } else { Default::default() };
        }
        ui.add_space(Theme::ROW_PAD);
        let ticks = Check::ALL.map(|c| Tick { label: tr(c.label()), on: o.checks.contains(&c), enabled: true });
        if let Some((i, on)) = tick_columns(ui, ticks.into())
            && let Some(&check) = Check::ALL.get(i)
        {
            _ = if on { o.checks.insert(check) } else { o.checks.remove(&check) };
        }
    });
    if o.checks.contains(&Check::Content) {
        card_about(ui, "Content", "", None, |ui| {
            row(ui, |ui| {
                let help = tr("A page counts as changed when at least this much of its text is different.");
                setting_with(ui, &tr("Similarity Change %"), &help, Theme::NUMBER_FIELD, |ui| _ = spin(ui, &mut o.content_change, 0..=100));
            });
            let mut own = o.content_area.is_some();
            let help = tr("Reads the HTML both crawls kept again. Pages without it (Store HTML) are compared as they were crawled.");
            switch(ui, &mut own, &tr("Use Another Content Area"), &help);
            if own != o.content_area.is_some() {
                o.content_area = own.then(Default::default);
            }
        });
        if let Some(area) = &mut o.content_area {
            crate::config_more::content_area(ui, area);
        }
    }
    card(ui, "", None, |ui| {
        switch(ui, &mut o.ignore_non_indexable, &tr("Ignore Non-Indexable URLs"), &tr("Only pages that are indexable in both crawls are looked at."));
    });
}
