//! The Custom Search and Custom Extraction pages of the configuration dialog.

use egui::{RichText, Stroke, TextEdit, Ui, vec2};

use crate::i18n::{tr, tr_args};
use crate::pages_dialog::NamedList;
use crate::theme::Theme;
use crate::visual_window::{self, VisualExtractor};
use crate::widgets::{Glyph, icon_button};
use crawlcraft_core::CrawlConfig;
use crawlcraft_core::custom::{CustomSearch, ExtractBy, ExtractWhat, Extractor, MAX_CUSTOM, SearchIn, SearchMode, extractors_problem, searches_problem};

/// The width of a name field.
const NAME: f32 = 130.0;

/// What is wrong with a list's entries: (the position, why).
pub type Problem = Option<(usize, &'static str)>;

/// A value worked out from a list, kept while the list is the same as when it was worked out, so
/// the regular expressions and XPaths in it are compiled again only after an edit.
#[derive(Default)]
pub struct Kept<T, V>(Option<(Vec<T>, V)>);

impl<T: Clone + PartialEq, V: Clone> Kept<T, V> {
    /// The value for `list`: the kept one when `list` is unchanged, else `work` run on it.
    pub fn get(&mut self, list: &[T], work: impl FnOnce(&[T]) -> V) -> V {
        if let Some((seen, value)) = &self.0
            && seen.as_slice() == list
        {
            return value.clone();
        }
        let value = work(list);
        self.0 = Some((list.to_vec(), value.clone()));
        value
    }
}

pub(crate) fn combo<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    value: &mut T,
    all: &[T],
    label: fn(T) -> &'static str,
    width: f32,
) {
    egui::ComboBox::from_id_salt(id).width(width).selected_text(tr(label(*value))).show_ui(ui, |ui| {
        for &v in all {
            if crate::widgets::dropdown_item(ui, *value == v, &tr(label(v)), None).clicked() {
                *value = v;
            }
        }
    });
}

/// The card of one search or extractor. A click in it picks it, for the buttons under the list, and
/// `problem` is what is wrong with it.
fn card(ui: &mut Ui, i: usize, row: &mut Option<usize>, problem: Option<(usize, &str)>, add: impl FnOnce(&mut Ui)) {
    let fill = if *row == Some(i) { Theme::selection_on(Theme::c().surface) } else { Theme::c().surface };
    let frame = egui::Frame::new().fill(fill).stroke(Stroke::new(1.0, Theme::c().border)).corner_radius(Theme::radius()).inner_margin(8.0);
    let shown = frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
        add(ui);
        if let Some((_, why)) = problem.filter(|(at, _)| *at == i) {
            ui.label(RichText::new(tr(why)).color(Theme::c().danger));
        }
    });
    if ui.input(|i| i.pointer.any_pressed()) && ui.rect_contains_pointer(shown.response.rect) {
        *row = Some(i);
    }
    ui.add_space(6.0);
}

/// A text field with a name for screen readers.
fn text(ui: &mut Ui, value: &mut String, hint: &str, width: f32) -> egui::Response {
    let edit = ui.add(TextEdit::singleline(value).hint_text(tr(hint)).desired_width(width));
    edit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, tr(hint)));
    edit
}

/// What a search looks for and where, without its name and text.
fn search_choices(ui: &mut Ui, id: usize, s: &mut CustomSearch) {
    ui.add_enabled(!s.regex, egui::Checkbox::new(&mut s.case_sensitive, tr("Case Sensitive")));
    combo(ui, ("in", id), &mut s.search_in, &SearchIn::ALL, SearchIn::label, 170.0);
    if s.search_in == SearchIn::XPath {
        text(ui, &mut s.xpath, "Enter XPath", f32::INFINITY);
    }
}

fn mode(ui: &mut Ui, id: usize, s: &mut CustomSearch) {
    combo(ui, ("mode", id), &mut s.mode, &SearchMode::ALL, SearchMode::label, 120.0);
}

fn kind(ui: &mut Ui, id: usize, s: &mut CustomSearch) {
    combo(ui, ("kind", id), &mut s.regex, &[false, true], |regex| if regex { "Regex" } else { "Text" }, 70.0);
}

const SEARCHES: NamedList<CustomSearch> = NamedList { max: MAX_CUSTOM, bad: None, name: |s| &mut s.name, indent: 0.0, delete_all: true };
pub(crate) const EXTRACTORS: NamedList<Extractor> = NamedList { max: MAX_CUSTOM, bad: None, name: |e| &mut e.name, indent: 0.0, delete_all: true };

/// Configuration › Custom › Custom Search.
pub fn searches(ui: &mut Ui, list: &mut Vec<CustomSearch>, row: &mut Option<usize>, bulk: &mut Option<Bulk>, kept: &mut Kept<CustomSearch, Problem>) {
    if list.is_empty() {
        crate::pages_dialog::empty(ui, crate::page_icons::Icon::Document, &tr("No Custom Searches Configured"));
    }
    let problem = kept.get(list.as_slice(), searches_problem);
    for (i, s) in list.iter_mut().enumerate() {
        card(ui, i, row, problem, |ui| {
            ui.horizontal(|ui| {
                text(ui, &mut s.name, "Enter name", NAME).on_hover_text(tr("The heading of its column, and the name of its filter."));
                mode(ui, i, s);
                kind(ui, i, s);
                text(ui, &mut s.query, "Enter search query", f32::INFINITY);
            });
            ui.horizontal(|ui| search_choices(ui, i, s));
        });
    }
    SEARCHES.buttons(ui, list, row, |ui, list| {
        let room = list.len() < MAX_CUSTOM;
        let new = crate::pages_dialog::add_button(ui, room, list.is_empty());
        if ui.add_enabled(room, egui::Button::new(tr("Bulk Add"))).clicked() {
            *bulk = Some(Bulk::default());
        }
        new.then(|| CustomSearch { name: format!("{} {}", tr("Search"), list.len() + 1), ..CustomSearch::default() })
    });
    bulk_add(ui.ctx(), list, bulk);
}

/// The Bulk Add form: a search for each line, all with the same choices.
#[derive(Default)]
pub struct Bulk {
    lines: String,
    /// The choices, and the name when `named`.
    like: CustomSearch,
    named: bool,
    /// Whether the searches it makes are usable, kept while they are the same as before.
    usable: Kept<CustomSearch, bool>,
}

impl Bulk {
    /// The searches it makes; `None` while something is missing or wrong.
    fn searches(&mut self) -> Option<Vec<CustomSearch>> {
        let terms: Vec<&str> = self.lines.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
        let base = self.like.name.trim();
        let named = |i: usize, term: &str| if self.named { format!("{base} {}", i + 1) } else { term.to_string() };
        let made: Vec<CustomSearch> =
            terms.iter().enumerate().map(|(i, t)| CustomSearch { name: named(i, t), query: (*t).to_string(), ..self.like.clone() }).collect();
        let usable = self.usable.get(&made, |list| list.iter().all(|s| searches_problem(std::slice::from_ref(s)).is_none()));
        (!made.is_empty() && usable && !(self.named && base.is_empty())).then_some(made)
    }
}

fn bulk_add(ctx: &egui::Context, list: &mut Vec<CustomSearch>, bulk: &mut Option<Bulk>) {
    let Some(b) = bulk else { return };
    let (mut open, mut answer) = (true, None);
    let room = MAX_CUSTOM.saturating_sub(list.len());
    crate::widgets::dialog(tr("Bulk Add"), ctx).open(&mut open).show(ctx, |ui| {
        ui.set_width(480.0);
        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
        ui.horizontal(|ui| {
            ui.checkbox(&mut b.named, tr("Name the searches"));
            ui.add_enabled_ui(b.named, |ui| text(ui, &mut b.like.name, "Enter name", NAME));
        });
        ui.horizontal(|ui| {
            mode(ui, usize::MAX, &mut b.like);
            kind(ui, usize::MAX, &mut b.like);
        });
        let hint = tr("One search a line");
        let lines = ui.add(TextEdit::multiline(&mut b.lines).hint_text(&hint).desired_rows(10).desired_width(f32::INFINITY));
        lines.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, &hint));
        ui.horizontal(|ui| search_choices(ui, usize::MAX, &mut b.like));
        let made = b.searches();
        let count = made.as_ref().map_or(0, Vec::len);
        if count > room {
            ui.label(RichText::new(tr_args("There is room for {0} more", &[&room.to_string()])).color(Theme::c().danger));
        }
        answer = crate::widgets::ok_cancel(ui, count > 0 && count <= room).map(|ok| made.filter(|_| ok).unwrap_or_default());
    });
    if let Some(made) = answer {
        for mut s in made {
            SEARCHES.rename(list, &mut s);
            list.push(s);
        }
        open = false;
    }
    if !open {
        *bulk = None;
    }
}

/// Configuration › Custom › Custom Extraction.
pub fn extractors(ui: &mut Ui, c: &mut CrawlConfig, row: &mut Option<usize>, kept: &mut Kept<Extractor, Problem>, visual: &mut Option<Box<VisualExtractor>>) {
    let list = &mut c.extractors;
    if list.is_empty() {
        crate::pages_dialog::empty(ui, crate::page_icons::Icon::Sliders, &tr("No Custom Extractors Configured"));
    }
    let problem = kept.get(list.as_slice(), extractors_problem);
    let mut pointed = None;
    for (i, e) in list.iter_mut().enumerate() {
        card(ui, i, row, problem, |ui| {
            ui.horizontal(|ui| {
                ui.set_min_height(Theme::CONTROL_HEIGHT);
                text(ui, &mut e.name, "Enter name", NAME).on_hover_text(tr("The heading of its column, and the name of its filter."));
                combo(ui, ("by", i), &mut e.by, &ExtractBy::ALL, ExtractBy::label, 90.0);
                let (hint, example) = match e.by {
                    ExtractBy::XPath => ("Enter XPath", "//h1, //a/@href"),
                    ExtractBy::Css => ("Enter CSS Path", "div.price > span"),
                    ExtractBy::Regex => ("Enter Regular Expression", "\"price\":\"(.*?)\""),
                };
                text(ui, &mut e.expr, hint, ui.available_width() - 40.0).on_hover_text(example);
                let button = ui.add_enabled_ui(visual_window::can_edit(e), |ui| icon_button(ui, Glyph::Globe, &tr("Choose it on a page"))).inner;
                if button.clicked() {
                    pointed = Some(i);
                }
            });
            if e.by != ExtractBy::Regex {
                ui.horizontal(|ui| {
                    combo(ui, ("what", i), &mut e.what, &ExtractWhat::ALL, ExtractWhat::label, 170.0);
                    if e.by == ExtractBy::Css {
                        text(ui, &mut e.attribute, "Attribute (optional)", 150.0).on_hover_text("href");
                    }
                });
            }
        });
    }
    EXTRACTORS.buttons(ui, list, row, |ui, list| {
        let new = crate::pages_dialog::add_button(ui, list.len() < MAX_CUSTOM, list.is_empty());
        new.then(|| new_extractor(list.len()))
    });
    if let Some(at) = pointed {
        *visual = Some(Box::new(VisualExtractor::new(list, at)));
    }
    if visual.is_some() {
        let config = c.clone();
        visual_window::show(ui.ctx(), &config, visual, &mut c.extractors, row);
    }
}

/// An empty extractor to add after `count` others.
pub(crate) fn new_extractor(count: usize) -> Extractor {
    Extractor { name: format!("{} {}", tr("Extractor"), count + 1), ..Extractor::default() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bulk_add_makes_a_search_for_each_line() {
        let names = |b: &mut Bulk| b.searches().map(|l| l.into_iter().map(|s| (s.name, s.query)).collect::<Vec<_>>());
        let pair = |a: &str, b: &str| (a.to_string(), b.to_string());
        let mut b = Bulk { lines: "red shoes\n\n blue \n".into(), ..Bulk::default() };
        assert_eq!(names(&mut b), Some(vec![pair("red shoes", "red shoes"), pair("blue", "blue")]));
        b.named = true;
        assert_eq!(names(&mut b), None, "no name yet");
        b.like.name = "Colour".into();
        assert_eq!(names(&mut b), Some(vec![pair("Colour 1", "red shoes"), pair("Colour 2", "blue")]));
        b.like.regex = true;
        b.lines = "(".into();
        assert_eq!(names(&mut b), None, "not a regular expression");
    }

    #[test]
    fn a_list_is_checked_again_only_when_it_changes() {
        let search = |query: &str| CustomSearch { name: "a".into(), query: query.into(), ..CustomSearch::default() };
        let mut kept: Kept<CustomSearch, Problem> = Kept::default();
        let runs = std::cell::Cell::new(0);
        let check = |kept: &mut Kept<CustomSearch, Problem>, list: &[CustomSearch]| {
            kept.get(list, |l| {
                runs.set(runs.get() + 1);
                searches_problem(l)
            })
        };
        let list = [search("x")];
        assert_eq!(check(&mut kept, &list[..]), None);
        assert_eq!(check(&mut kept, &list[..]), None);
        assert_eq!(runs.get(), 1, "an unchanged list is not checked again");
        let broken = [CustomSearch { regex: true, ..search("(") }];
        assert!(check(&mut kept, &broken[..]).is_some(), "an edit is checked at once");
        assert_eq!(runs.get(), 2);
    }
}
