//! Shows one element of a page: in a browser window of its own, or in the View Source tab.

use std::sync::mpsc::Receiver;

use crawlcraft_core::dom::Sought;
use crawlcraft_engine::locate::ShownPage;
use egui::Ui;

use crate::i18n::tr;
use crate::{DetailTab, Shell};

#[derive(Default)]
pub struct State {
    opening: Option<Receiver<Result<ShownPage, String>>>,
    /// The browser window opened last.
    shown: Option<ShownPage>,
}

/// Where to show an element, chosen from a menu: the page's address and what to look for on it.
pub enum Show {
    InBrowser(String, Sought),
    InHtml(String, Sought),
}

/// The two menu entries, called `labels`.
pub fn buttons(ui: &mut Ui, labels: [&str; 2], page: &str, sought: impl Fn() -> Sought) -> Option<Show> {
    let [browser, html] = labels.map(|l| ui.button(tr(l)).clicked());
    if browser {
        Some(Show::InBrowser(page.into(), sought()))
    } else if html {
        Some(Show::InHtml(page.into(), sought()))
    } else {
        None
    }
}

pub fn act(shell: &mut Shell, ctx: &egui::Context, chosen: Show) {
    match chosen {
        Show::InBrowser(url, sought) => {
            let config = shell.session.config();
            shell.shown_element.shown = None;
            shell.shown_element.opening = Some(crate::login_panes::start(ctx, move || ShownPage::open(&url, &sought, &config)));
            shell.message = Some(("Opening the page in a browser...".into(), false));
        }
        Show::InHtml(url, sought) => {
            shell.select_url(&url);
            shell.source.point_at(url, sought);
            // The page of the crawl it was chosen in.
            let seen = crate::compare_lower::seen(shell, shell.detail_tab);
            shell.compare.lower.insert(DetailTab::ViewSource, seen);
            shell.detail_tab = DetailTab::ViewSource;
        }
    }
}

/// Takes the browser window that was being opened, whichever tab is shown.
pub fn arrive(shell: &mut Shell, ctx: &egui::Context) {
    let Some(result) = shell.shown_element.opening.as_ref().and_then(|from| crate::login_panes::arrived(from, ctx)) else { return };
    shell.shown_element.opening = None;
    shell.message = Some(match &result {
        Ok(page) if page.found => ("The element has a frame around it in the browser".into(), false),
        Ok(_) => ("The element can't be seen on the page as it is now".into(), true),
        Err(e) => (e.clone(), true),
    });
    shell.shown_element.shown = result.ok();
}
