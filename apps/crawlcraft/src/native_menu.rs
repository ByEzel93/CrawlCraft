//! The macOS menu bar: the same menus as the in-window bar ([`menu::model`]), shown at the top of
//! the screen as Mac apps do, plus the usual application menu (About, Services, Hide, Quit).

use std::sync::mpsc;

use crawlcraft_ui_egui::Shell;
use crawlcraft_ui_egui::i18n::tr;
use crawlcraft_ui_egui::menu::{self, Entry, MenuAction};
use muda::accelerator::Accelerator;
use muda::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};

enum Handle {
    Item(MenuItem),
    Check(CheckMenuItem),
}

pub struct NativeMenu {
    /// Kept alive: dropping it would empty the menu bar.
    _menu: Menu,
    items: Vec<(MenuAction, Handle)>,
    /// Last enabled/ticked state pushed to each item.
    shown: Vec<Option<(bool, bool)>>,
    events: mpsc::Receiver<MenuEvent>,
}

impl NativeMenu {
    /// Builds the menu bar and makes it the application's. Call on the main thread once the
    /// application exists (in eframe's app creator).
    pub fn install(shell: &Shell, ctx: &egui::Context) -> Option<NativeMenu> {
        let menu = Menu::new();
        let mut items = Vec::new();
        let app = Submenu::new("CrawlCraft", true);
        let about = MenuItem::with_id(MenuAction::About.id(), tr("About CrawlCraft"), true, None);
        let quit = MenuItem::with_id(MenuAction::Exit.id(), tr("Quit CrawlCraft"), true, "CmdOrCtrl+Q".parse::<Accelerator>().ok());
        let settings = Submenu::new(tr("Settings..."), true);
        add(&settings, &menu::settings_menu(), &mut items).ok()?;
        app.append_items(&[
            &about,
            &PredefinedMenuItem::separator(),
            &settings,
            &PredefinedMenuItem::hide(None),
            &PredefinedMenuItem::hide_others(None),
            &PredefinedMenuItem::show_all(None),
            &PredefinedMenuItem::separator(),
            &quit,
        ])
        .ok()?;
        items.push((MenuAction::About, Handle::Item(about)));
        items.push((MenuAction::Exit, Handle::Item(quit)));
        menu.append(&app).ok()?;
        for (title, entries) in menu::model(shell) {
            let sub = Submenu::new(title, true);
            add(&sub, &entries, &mut items).ok()?;
            menu.append(&sub).ok()?;
        }
        menu.init_for_nsapp();
        let (tx, rx) = mpsc::channel();
        let waker = ctx.clone();
        MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |e: MenuEvent| {
            let _ = tx.send(e);
            waker.request_repaint();
        })));
        let shown = vec![None; items.len()];
        Some(NativeMenu { _menu: menu, items, shown, events: rx })
    }

    /// Runs the items chosen since the last frame and keeps enabled and ticked states current.
    pub fn update(&mut self, shell: &mut Shell, ctx: &egui::Context) {
        let mut chosen = false;
        while let Ok(e) = self.events.try_recv() {
            chosen = true;
            if let Some(a) = MenuAction::from_id(&e.id.0) {
                menu::apply(shell, a, ctx);
            }
        }
        for ((action, handle), shown) in self.items.iter().zip(self.shown.iter_mut()) {
            let now = (menu::enabled(shell, *action), menu::checked(shell, *action));
            // The system flips a tick itself when it's clicked, so re-push after any choice.
            if *shown == Some(now) && !chosen {
                continue;
            }
            *shown = Some(now);
            match handle {
                Handle::Item(i) => i.set_enabled(now.0),
                Handle::Check(c) => {
                    c.set_enabled(now.0);
                    c.set_checked(now.1);
                }
            }
        }
    }
}

fn add(sub: &Submenu, entries: &[Entry], items: &mut Vec<(MenuAction, Handle)>) -> muda::Result<()> {
    for e in entries {
        match e {
            Entry::Action(label, a, key) => {
                let i = MenuItem::with_id(a.id(), label, true, key.and_then(|k| k.parse::<Accelerator>().ok()));
                sub.append(&i)?;
                items.push((*a, Handle::Item(i)));
            }
            Entry::Check(label, a) => {
                let c = CheckMenuItem::with_id(a.id(), label, true, false, None);
                sub.append(&c)?;
                items.push((*a, Handle::Check(c)));
            }
            Entry::Disabled(label, key) => sub.append(&MenuItem::new(label, false, key.and_then(|k| k.parse::<Accelerator>().ok())))?,
            Entry::Separator => sub.append(&PredefinedMenuItem::separator())?,
            Entry::Sub(label, children) => {
                let child = Submenu::new(label, true);
                add(&child, children, items)?;
                sub.append(&child)?;
            }
        }
    }
    Ok(())
}
