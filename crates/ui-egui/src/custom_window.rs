//! The Custom Search and Custom Extraction pages of the configuration dialog.

use egui::{RichText, TextEdit, Ui, vec2};

use crate::config_pages::section;
use crate::i18n::{tr, tr_args};
use crate::pages_dialog::{NamedList, detail, field, switch};
use crate::row_list;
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

/// What is wrong with the picked entry, under its settings.
fn wrong(ui: &mut Ui, problem: Problem, row: Option<usize>) {
    if let Some((_, why)) = problem.filter(|(at, _)| Some(*at) == row) {
        ui.add_space(4.0);
        ui.label(RichText::new(tr(why)).color(Theme::c().danger));
    }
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
    combo(ui, ("kind", id), &mut s.regex, &[false, true], kind_name, 70.0);
}

const SEARCHES: NamedList<CustomSearch> = NamedList { max: MAX_CUSTOM, bad: None, name: |s| &mut s.name, indent: 10.0, delete_all: true, taken: Vec::new() };
pub(crate) const EXTRACTORS: NamedList<Extractor> =
    NamedList { max: MAX_CUSTOM, bad: None, name: |e| &mut e.name, indent: 10.0, delete_all: true, taken: Vec::new() };

/// The help of a name, of a search or an extractor.
const NAMED: &str = "The heading of its column, and the name of its filter.";

/// Configuration › Custom › Custom Search.
pub fn searches(ui: &mut Ui, list: &mut Vec<CustomSearch>, row: &mut Option<usize>, bulk: &mut Option<Bulk>, kept: &mut Kept<CustomSearch, Problem>) {
    let problem = kept.get(list.as_slice(), searches_problem);
    section(ui, "", None, |ui| {
        if list.is_empty() {
            crate::pages_dialog::empty(ui, crate::page_icons::Icon::Document, &tr("No Custom Searches Configured"));
        }
        NamedList { bad: problem.map(|p| p.0), ..SEARCHES }.show(
            ui,
            list,
            row,
            |painter, r, s| detail(painter, r, &format!("{} · {}", tr(s.mode.label()), s.query)),
            |ui, list| {
                let room = list.len() < MAX_CUSTOM;
                let new = crate::pages_dialog::add_button(ui, room, list.is_empty());
                if ui.add_enabled(room, egui::Button::new(tr("Bulk Add"))).clicked() {
                    *bulk = Some(Bulk::default());
                }
                new.then(|| CustomSearch { name: format!("{} {}", tr("Search"), list.len() + 1), ..CustomSearch::default() })
            },
        );
    });
    if let Some(i) = *row
        && let Some(s) = list.get_mut(i)
    {
        section(ui, "", None, |ui| {
            ui.push_id(i, |ui| search(ui, s));
            wrong(ui, problem, *row);
        });
    }
    bulk_add(ui.ctx(), list, bulk);
}

/// The settings of the picked search.
fn search(ui: &mut Ui, s: &mut CustomSearch) {
    field(ui, &tr("Name"), &tr(NAMED), |ui| _ = row_list::text(ui, &mut s.name, "Name", "Enter name"));
    field(ui, &tr("Condition"), "", |ui| combo(ui, "mode", &mut s.mode, &SearchMode::ALL, SearchMode::label, Theme::FIELD));
    field(ui, &tr("Type"), "", |ui| combo(ui, "kind", &mut s.regex, &[false, true], kind_name, Theme::FIELD));
    field(ui, &tr("Search"), "", |ui| _ = row_list::text(ui, &mut s.query, "Search", "Enter search query"));
    field(ui, &tr("Search in"), "", |ui| combo(ui, "in", &mut s.search_in, &SearchIn::ALL, SearchIn::label, Theme::FIELD));
    if s.search_in == SearchIn::XPath {
        field(ui, "XPath", "", |ui| _ = row_list::text(ui, &mut s.xpath, "Enter XPath", "Enter XPath"));
    }
    ui.add_enabled_ui(!s.regex, |ui| switch(ui, &mut s.case_sensitive, &tr("Case Sensitive"), ""));
}

fn kind_name(regex: bool) -> &'static str {
    if regex { "Regex" } else { "Text" }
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
    let problem = kept.get(list.as_slice(), extractors_problem);
    section(ui, "", None, |ui| {
        if list.is_empty() {
            crate::pages_dialog::empty(ui, crate::page_icons::Icon::Sliders, &tr("No Custom Extractors Configured"));
        }
        NamedList { bad: problem.map(|p| p.0), ..EXTRACTORS }.show(
            ui,
            list,
            row,
            |painter, r, e| detail(painter, r, &format!("{} · {}", tr(e.by.label()), e.expr)),
            |ui, list| {
                let new = crate::pages_dialog::add_button(ui, list.len() < MAX_CUSTOM, list.is_empty());
                new.then(|| new_extractor(list.len()))
            },
        );
    });
    let mut pointed = None;
    if let Some(i) = *row
        && let Some(e) = list.get_mut(i)
    {
        section(ui, "", None, |ui| {
            if ui.push_id(i, |ui| extractor(ui, e)).inner {
                pointed = Some(i);
            }
            wrong(ui, problem, *row);
        });
    }
    if let Some(at) = pointed {
        *visual = Some(Box::new(VisualExtractor::new(list, at)));
    }
    if visual.is_some() {
        let config = c.clone();
        visual_window::show(ui.ctx(), &config, visual, &mut c.extractors, row);
    }
}

/// The settings of the picked extractor; returns whether to choose what it reads on a page.
fn extractor(ui: &mut Ui, e: &mut Extractor) -> bool {
    let mut point = false;
    field(ui, &tr("Name"), &tr(NAMED), |ui| _ = row_list::text(ui, &mut e.name, "Name", "Enter name"));
    field(ui, &tr("Type"), "", |ui| combo(ui, "by", &mut e.by, &ExtractBy::ALL, ExtractBy::label, Theme::FIELD));
    let (hint, example) = match e.by {
        ExtractBy::XPath => ("Enter XPath", "//h1, //a/@href"),
        ExtractBy::Css => ("Enter CSS Path", "div.price > span"),
        ExtractBy::Regex => ("Enter Regular Expression", "\"price\":\"(.*?)\""),
    };
    field(ui, &tr("Expression"), &tr_args("Such as {0}", &[example]), |ui| {
        let button = ui.add_enabled_ui(visual_window::can_edit(e), |ui| icon_button(ui, Glyph::Globe, &tr("Choose it on a page"))).inner;
        point = button.clicked();
        row_list::text(ui, &mut e.expr, hint, hint);
    });
    if e.by != ExtractBy::Regex {
        field(ui, &tr("Result"), "", |ui| combo(ui, "what", &mut e.what, &ExtractWhat::ALL, ExtractWhat::label, Theme::FIELD));
        if e.by == ExtractBy::Css {
            field(ui, &tr("Attribute (optional)"), &tr_args("Such as {0}", &["href"]), |ui| {
                row_list::text(ui, &mut e.attribute, "Attribute (optional)", "");
            });
        }
    }
    point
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
