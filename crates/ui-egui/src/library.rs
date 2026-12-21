//! The library of presets: those the program comes with ("System") and those the person saved
//! ("User"), kept in a file in the settings folder. One window serves every kind of preset.

use crawlcraft_core::presets::{MAX_PRESETS, Preset, free_name, read};
use egui::{RichText, Ui};
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::i18n::{tr, tr_args};
use crate::theme::Theme;

/// A row of the list: a system preset or one of the person's, by its position.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pick {
    System(usize),
    User(usize),
}

/// What the window was closed with.
pub enum Done<T> {
    /// The preset to put into the settings.
    Insert(T),
    Close,
}

/// How a kind of preset is shown.
pub struct Kind<'a, T> {
    pub title: &'a str,
    /// The presets the program comes with, by their English names.
    pub system: &'a [Preset<T>],
    /// Which of the person's presets belong in this list.
    pub fits: &'a dyn Fn(&T) -> bool,
    /// A third column: its heading and its text.
    pub column: (&'a str, &'a dyn Fn(&T) -> String),
    /// Whether a preset can be inserted now; the reason when not.
    pub full: Option<String>,
}

pub struct Library<T> {
    file: &'static str,
    /// `Err` when the file can't be read: it is then left alone.
    user: Result<Vec<Preset<T>>, String>,
    search: String,
    picked: Option<Pick>,
    /// The person's preset being changed: its position, name and comments.
    editing: Option<(usize, String, String)>,
    deleting: Option<usize>,
    message: Option<(String, bool)>,
}

fn load<T: DeserializeOwned + Default>(file: &str) -> Result<Vec<Preset<T>>, String> {
    let Some(path) = crate::i18n::settings_file(file) else { return Ok(Vec::new()) };
    match std::fs::read_to_string(&path) {
        Ok(text) => read(&text).map(|(list, _)| list),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e.to_string()),
    }
}

fn save<T: Serialize>(file: &str, list: &[Preset<T>]) -> Result<(), String> {
    let path = crate::i18n::settings_file(file).ok_or("No home folder to save the settings in.")?;
    let text = serde_json::to_string_pretty(list).map_err(|e| e.to_string())?;
    crawlcraft_engine::session::write_whole(&path, text.as_bytes())
}

/// Adds a preset to the person's library in `file`, with a number after its name when it is taken.
pub fn add<T: Serialize + DeserializeOwned + Default>(file: &str, mut preset: Preset<T>) -> Result<String, String> {
    let mut list = load::<T>(file)?;
    if list.len() >= MAX_PRESETS {
        return Err(tr_args("At most {0} presets", &[&MAX_PRESETS.to_string()]));
    }
    preset.name = free_name(&preset.name, list.iter().map(|p| p.name.as_str()));
    let name = preset.name.clone();
    list.push(preset);
    save(file, &list).map(|()| name)
}

impl<T: Clone + Serialize + DeserializeOwned + Default> Library<T> {
    pub fn open(file: &'static str) -> Library<T> {
        Library { file, user: load(file), search: String::new(), picked: None, editing: None, deleting: None, message: None }
    }

    /// Writes the person's presets; says so when that fails.
    fn keep(&mut self) {
        if let Ok(list) = &self.user
            && let Err(e) = save(self.file, list)
        {
            self.message = Some((e, true));
        }
    }

    /// Draws the window. Returns what it was closed with, once it is.
    pub fn show(&mut self, ctx: &egui::Context, kind: &Kind<'_, T>) -> Option<Done<T>> {
        let mut done = None;
        let modal = egui::Modal::new(egui::Id::unique(("library", self.file))).show(ctx, |ui| {
            ui.set_width(620.0);
            ui.label(RichText::new(kind.title).strong());
            crate::pages_dialog::search(ui, &mut self.search);
            egui::ScrollArea::vertical().max_height(400.0).auto_shrink([false, true]).show(ui, |ui| self.rows(ui, kind, &mut done));
            ui.add_space(6.0);
            self.buttons(ui, kind);
            self.edit(ui);
            if let Some((text, bad)) = &self.message {
                let color = if *bad { Theme::c().danger } else { Theme::c().text_muted };
                crate::widgets::announce(&ui.label(RichText::new(text).color(color)), *bad);
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let size = egui::vec2(Theme::DIALOG_BUTTON, 0.0);
                    let chosen = self.chosen(kind);
                    let insert = crate::widgets::primary_button(ui, &tr("Insert"), chosen.is_some() && kind.full.is_none());
                    let insert = match &kind.full {
                        Some(why) => insert.on_disabled_hover_text(why),
                        None => insert,
                    };
                    if insert.clicked()
                        && let Some(item) = chosen
                    {
                        done = Some(Done::Insert(item));
                    }
                    if ui.add(egui::Button::new(tr("Close")).min_size(size)).clicked() {
                        done = Some(Done::Close);
                    }
                });
            });
        });
        if self.deleting.is_some() {
            self.confirm_delete(ctx);
        } else if done.is_none() && modal.should_close() {
            done = Some(Done::Close);
        }
        done
    }

    /// The picked preset's settings.
    fn chosen(&self, kind: &Kind<'_, T>) -> Option<T> {
        match self.picked? {
            Pick::System(i) => kind.system.get(i).map(|p| p.item.clone()),
            Pick::User(i) => self.user.as_ref().ok()?.get(i).map(|p| p.item.clone()),
        }
    }

    fn rows(&mut self, ui: &mut Ui, kind: &Kind<'_, T>, done: &mut Option<Done<T>>) {
        let width = ui.available_width();
        let (name_w, extra_w) = (width * 0.34, width * 0.18);
        let heads = [(tr("Name"), name_w), (tr("Comments"), width - name_w - extra_w), (tr(kind.column.0), extra_w)];
        ui.horizontal(|ui| {
            for (head, w) in &heads {
                let (r, _) = ui.allocate_exact_size(egui::vec2(*w - 8.0, 18.0), egui::Sense::hover());
                ui.painter().text(
                    r.left_center() + egui::vec2(6.0, 0.0),
                    egui::Align2::LEFT_CENTER,
                    head,
                    Theme::bold(Theme::FONT_SMALL),
                    Theme::c().text_muted,
                );
            }
        });
        let needle = self.search.trim().to_lowercase();
        let found = |name: &str, comments: &str| needle.is_empty() || name.to_lowercase().contains(&needle) || comments.to_lowercase().contains(&needle);
        let system: Vec<(Pick, String, String, String)> = kind
            .system
            .iter()
            .enumerate()
            .map(|(i, p)| (Pick::System(i), tr(&p.name), tr(&p.comments), (kind.column.1)(&p.item)))
            .filter(|(_, n, c, _)| found(n, c))
            .collect();
        let user: Vec<(Pick, String, String, String)> = match &self.user {
            Ok(list) => list
                .iter()
                .enumerate()
                .filter(|(_, p)| (kind.fits)(&p.item))
                .map(|(i, p)| (Pick::User(i), p.name.clone(), p.comments.clone(), (kind.column.1)(&p.item)))
                .filter(|(_, n, c, _)| found(n, c))
                .collect(),
            Err(_) => Vec::new(),
        };
        for (group, rows) in [(tr("System"), system), (tr("User"), user)] {
            ui.add_space(4.0);
            ui.label(RichText::new(group).strong().color(Theme::c().text_muted));
            if rows.is_empty() {
                let none = if needle.is_empty() { tr("No presets") } else { tr("No presets match the search.") };
                ui.label(RichText::new(none).color(Theme::c().text_muted));
            }
            for (pick, name, comments, extra) in rows {
                let on = self.picked == Some(pick);
                let (r, resp) = ui.allocate_exact_size(egui::vec2(width, Theme::CONTROL_HEIGHT), egui::Sense::click());
                let fill = if on { Some(Theme::selection_on(Theme::c().surface)) } else { resp.hovered().then(|| Theme::row_hover(Theme::c().surface)) };
                if let Some(fill) = fill {
                    ui.painter().rect_filled(r, Theme::radius(), fill);
                }
                if resp.has_focus() {
                    ui.painter().rect_stroke(r, Theme::radius(), ui.visuals().selection.stroke, egui::StrokeKind::Inside);
                }
                let mut x = r.left() + 6.0;
                for (text, (_, w)) in [&name, &comments, &extra].into_iter().zip(&heads) {
                    let fits = crate::widgets::elide(ui.painter(), text.clone(), *w - 14.0);
                    ui.painter().text(egui::pos2(x, r.center().y), egui::Align2::LEFT_CENTER, fits, Theme::font(Theme::FONT), Theme::c().text);
                    x += w;
                }
                let label = format!("{name}, {comments}, {extra}");
                resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::ListBoxOption, true, on, &label));
                if resp.clicked() {
                    self.picked = Some(pick);
                    self.editing = None;
                }
                if resp.double_clicked() && kind.full.is_none() {
                    *done = self.chosen(kind).map(Done::Insert);
                }
            }
        }
        if let Err(e) = &self.user {
            let text = tr_args("The presets can't be read, so they are left as they are: {0}", &[e]);
            ui.label(RichText::new(text).color(Theme::c().danger));
        }
    }

    fn buttons(&mut self, ui: &mut Ui, kind: &Kind<'_, T>) {
        let readable = self.user.is_ok();
        let users = self.user.as_ref().map(Vec::len).unwrap_or_default();
        let mine = match self.picked {
            Some(Pick::User(i)) => Some(i),
            _ => None,
        };
        ui.horizontal(|ui| {
            let copy = ui.add_enabled(readable && self.picked.is_some() && users < MAX_PRESETS, egui::Button::new(tr("Duplicate Preset")));
            if copy.on_hover_text(tr("Copy the selected preset into your own")).clicked() {
                self.duplicate(kind);
            }
            if ui.add_enabled(mine.is_some(), egui::Button::new(tr("Edit"))).on_hover_text(tr("Change the name and comments of the selected preset")).clicked()
                && let (Some(i), Ok(list)) = (mine, &self.user)
                && let Some(p) = list.get(i)
            {
                self.editing = Some((i, p.name.clone(), p.comments.clone()));
            }
            if ui.add_enabled(mine.is_some(), egui::Button::new(tr("Delete"))).clicked() {
                self.deleting = mine;
            }
            ui.separator();
            if ui.add_enabled(readable, egui::Button::new(tr("Import..."))).on_hover_text(tr("Import Presets")).clicked() {
                self.import();
            }
            let own = self.user.as_ref().map(|l| l.iter().filter(|p| (kind.fits)(&p.item)).count()).unwrap_or_default();
            let export = ui.add_enabled(self.picked.is_some() || own > 0, egui::Button::new(tr("Export...")));
            if export.on_hover_text(tr("Export the selected preset, or all of yours when none is selected")).clicked() {
                self.export(kind);
            }
        });
    }

    fn duplicate(&mut self, kind: &Kind<'_, T>) {
        let copy = match self.picked {
            Some(Pick::System(i)) => kind.system.get(i).map(|p| Preset { name: tr(&p.name), comments: tr(&p.comments), item: p.item.clone() }),
            Some(Pick::User(i)) => self.user.as_ref().ok().and_then(|l| l.get(i)).cloned(),
            None => None,
        };
        let (Some(mut copy), Ok(list)) = (copy, &mut self.user) else { return };
        copy.name = free_name(&copy.name, list.iter().map(|p| p.name.as_str()));
        list.push(copy);
        self.picked = Some(Pick::User(list.len() - 1));
        self.keep();
    }

    fn edit(&mut self, ui: &mut Ui) {
        let Some((i, name, comments)) = &mut self.editing else { return };
        let i = *i;
        let mut done = None;
        crate::pages_dialog::card(ui, "", None, |ui| {
            for (label, value, hint) in [("Name", &mut *name, "New prompt"), ("Comments", &mut *comments, "Enter Comments")] {
                let label = tr(label);
                crate::pages_dialog::field(ui, &label, "", |ui| {
                    let edit = ui.add(egui::TextEdit::singleline(value).hint_text(tr(hint)).desired_width(360.0));
                    edit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, &label));
                });
            }
            done = crate::widgets::ok_cancel(ui, !name.trim().is_empty());
        });
        match done {
            Some(true) => {
                let (name, comments) = (name.trim().to_string(), comments.trim().to_string());
                if let Ok(list) = &mut self.user {
                    let others = list.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, p)| p.name.as_str());
                    let name = free_name(&name, others);
                    if let Some(p) = list.get_mut(i) {
                        (p.name, p.comments) = (name, comments);
                    }
                }
                self.editing = None;
                self.keep();
            }
            Some(false) => self.editing = None,
            None => {}
        }
    }

    fn confirm_delete(&mut self, ctx: &egui::Context) {
        let Some(i) = self.deleting else { return };
        let name = self.user.as_ref().ok().and_then(|l| l.get(i)).map(|p| p.name.clone()).unwrap_or_default();
        let text = tr_args("Delete the preset named '{0}'?", &[&name]);
        match crate::widgets::confirm(ctx, Some(&tr("Confirm Delete")), &text) {
            Some(true) => {
                if let Ok(list) = &mut self.user
                    && i < list.len()
                {
                    list.remove(i);
                }
                (self.deleting, self.picked, self.editing) = (None, None, None);
                self.keep();
            }
            Some(false) => self.deleting = None,
            None => {}
        }
    }

    fn import(&mut self) {
        let Some(path) = rfd::FileDialog::new().add_filter(tr("JSON Presets"), &["json"]).pick_file() else { return };
        let Ok(list) = &mut self.user else { return };
        let read = std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|t| read::<T>(&t));
        self.message = Some(match read {
            Ok((found, attempted)) => {
                let room = MAX_PRESETS.saturating_sub(list.len());
                let taken = found.len().min(room);
                for mut p in found.into_iter().take(room) {
                    p.name = free_name(&p.name, list.iter().map(|q| q.name.as_str()));
                    list.push(p);
                }
                let text = tr_args("Imported {0} of {1} presets.", &[&taken.to_string(), &attempted.to_string()]);
                (text, taken < attempted)
            }
            Err(e) => (tr_args("Import Presets Failed: {0}", &[&tr(&e)]), true),
        });
        self.keep();
    }

    fn export(&mut self, kind: &Kind<'_, T>) {
        let list: Vec<Preset<T>> = match self.picked {
            Some(Pick::System(i)) => {
                kind.system.get(i).map(|p| Preset { name: tr(&p.name), comments: tr(&p.comments), item: p.item.clone() }).into_iter().collect()
            }
            Some(Pick::User(i)) => self.user.as_ref().ok().and_then(|l| l.get(i)).cloned().into_iter().collect(),
            None => self.user.as_ref().map(|l| l.iter().filter(|p| (kind.fits)(&p.item)).cloned().collect()).unwrap_or_default(),
        };
        let name = match list.as_slice() {
            [one] => format!("{}.json", one.name.trim()),
            _ => "presets.json".into(),
        };
        let Some(path) = rfd::FileDialog::new().add_filter(tr("JSON Presets"), &["json"]).set_file_name(name).save_file() else { return };
        let written = serde_json::to_string_pretty(&list).map_err(|e| e.to_string()).and_then(|t| std::fs::write(&path, t).map_err(|e| e.to_string()));
        self.message = Some(match written {
            Ok(()) => (tr_args("Saved to {0}", &[&path.display().to_string()]), false),
            Err(e) => (tr_args("Export Presets Failed: {0}", &[&e]), true),
        });
    }
}
