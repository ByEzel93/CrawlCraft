//! The link tables of the lower window: which links they show, and the view that puts hyperlinks
//! together by their anchor text, with the links of the chosen text below.

use std::sync::Arc;

use crawlcraft_core::{LinkKind, LinkOrigin};
use crawlcraft_engine::{LinkGroup, LinkRow, LinkTable, LinkView, links};
use egui::{self, Rect, Ui, pos2};

use crate::compare_lower::{self, Seen};
use crate::details::{Rows, TextRows, arranged, link_table, table_of};
use crate::i18n::tr;
use crate::theme::Theme;
use crate::widgets::{self, RowSelection, TableState};
use crate::{DetailTab, Shell};

/// The most rows the lower table shows; Export writes them all.
const SHOWN: usize = 5000;

/// What the rows depend on: view generation, table, URLs, search, view, the chosen anchor text and
/// the sort; in Compare mode also which crawl's links.
type Key = (u64, LinkTable, Vec<String>, String, LinkView, Option<String>, Option<(usize, bool)>, Seen);

#[derive(Default)]
pub struct State {
    views: [LinkView; LinkTable::ALL.len()],
    rows: Option<(Key, Arc<Vec<LinkRow>>)>,
    anchors: Option<(Key, Arc<TextRows>)>,
    /// The table under the anchor texts.
    below: (TableState, RowSelection),
}

impl State {
    pub fn view(&self, table: LinkTable) -> LinkView {
        self.views.get(table as usize).copied().unwrap_or_default()
    }
}

pub fn has_anchors(table: LinkTable) -> bool {
    matches!(table, LinkTable::Inlinks | LinkTable::Outlinks)
}

/// Whether the tab lists anchor texts now.
pub fn by_anchor(shell: &Shell, tab: DetailTab) -> bool {
    !compare_lower::seen(shell, tab).moved() && link_table(tab).is_some_and(|t| has_anchors(t) && shell.links.view(t).by_anchor)
}

/// A cell in the interface language: the page's own texts stay as they are.
pub fn cell(l: &LinkRow, table: LinkTable, col: usize) -> String {
    let name = table.headers().get(col).copied().unwrap_or_default();
    let text = l.named(name);
    match name {
        "Type" | "Follow" | "Status" | "Link Crawlability" | "Path Type" | "Link Origin" if !text.is_empty() => tr(text),
        _ => text.to_string(),
    }
}

pub(crate) fn combo(ui: &mut Ui, name: &str, shown: &str, width: f32, add: impl FnOnce(&mut Ui)) {
    let resp = egui::ComboBox::from_id_salt(("links", name)).width(width).selected_text(shown).show_ui(ui, add).response;
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, format!("{}: {shown}", tr(name))));
    ui.add_space(4.0);
}

/// The choices beside Export: the view, the kind and origin of links, and the groups to show.
pub fn toolbar(shell: &mut Shell, ui: &mut Ui, table: LinkTable) {
    let before = shell.links.view(table);
    let mut v = before;
    let moved = compare_lower::seen(shell, shell.detail_tab).moved();
    ui.add_space(6.0);
    if has_anchors(table) && !moved {
        let name = |by_anchor: bool| tr(if by_anchor { "Anchors" } else { "All Links" });
        combo(ui, "View", &name(v.by_anchor), 84.0, |ui| {
            for by_anchor in [false, true] {
                if widgets::dropdown_item(ui, by_anchor == v.by_anchor, &name(by_anchor), None).clicked() {
                    v.by_anchor = by_anchor;
                }
            }
        });
    }
    // Anchor texts are those of hyperlinks, so there the kind has nothing to choose.
    if (moved || !v.by_anchor) && table != LinkTable::Images {
        let name = |k: Option<LinkKind>| k.map_or_else(|| tr("All Link Types"), kind_name);
        let kinds = if table.kinds().is_empty() { &INLINK_KINDS } else { table.kinds() };
        combo(ui, "Type", &name(v.kind), 112.0, |ui| {
            for k in std::iter::once(None).chain(kinds.iter().copied().map(Some)) {
                if widgets::dropdown_item(ui, k == v.kind, &name(k), None).clicked() {
                    v.kind = k;
                }
            }
        });
    }
    let name = |o: Option<LinkOrigin>| tr(o.map_or("All Origins", LinkOrigin::label));
    combo(ui, "Link Origin", &name(v.origin), 100.0, |ui| {
        for o in std::iter::once(None).chain(LinkOrigin::ALL.map(Some)) {
            if widgets::dropdown_item(ui, o == v.origin, &name(o), None).clicked() {
                v.origin = o;
            }
        }
    });
    let shown = v.hidden.iter().filter(|h| !**h).count();
    let label = format!("{} ({shown}/{})", tr("Show Links"), v.hidden.len());
    let button = ui.button(label);
    let items: Vec<(String, bool)> = LinkGroup::ALL.iter().zip(v.hidden).map(|(g, hidden)| (tr(g.label()), !hidden)).collect();
    if let Some(i) = widgets::check_menu(&button, &items)
        && let Some(hidden) = v.hidden.get_mut(i)
    {
        *hidden = !*hidden;
    }
    if v != before {
        if let Some(slot) = shell.links.views.get_mut(table as usize) {
            *slot = v;
        }
        shell.detail_selection.clear();
        shell.links.below.1.clear();
    }
}

/// The kinds of link that can lead to a page, with those most asked for first.
const INLINK_KINDS: [LinkKind; 20] = [
    LinkKind::Hyperlink,
    LinkKind::Uncrawlable,
    LinkKind::Image,
    LinkKind::JavaScript,
    LinkKind::Css,
    LinkKind::Font,
    LinkKind::Video,
    LinkKind::Audio,
    LinkKind::Swf,
    LinkKind::Misc,
    LinkKind::Iframe,
    LinkKind::Canonical,
    LinkKind::RelNext,
    LinkKind::RelPrev,
    LinkKind::Hreflang,
    LinkKind::Redirect,
    LinkKind::MetaRefresh,
    LinkKind::HttpRefresh,
    LinkKind::ScriptRedirect,
    LinkKind::Amp,
];

fn kind_name(k: LinkKind) -> String {
    if k == LinkKind::Uncrawlable { tr("Uncrawlable Link") } else { tr(k.label()) }
}

/// The rows of `table` for `urls`, worked out again only when something they depend on changes.
fn rows(shell: &mut Shell, table: LinkTable, urls: &[String], anchor: Option<&str>) -> Arc<Vec<LinkRow>> {
    let view = shell.links.view(table);
    let sort = if anchor.is_some() { shell.links.below.0.sort } else { shell.detail_table.sort };
    let place = shell.lower_place();
    let key: Key = (
        shell.session.view_generation(),
        table,
        urls.to_vec(),
        shell.lower_text(place),
        view,
        anchor.map(str::to_string),
        sort,
        compare_lower::seen(shell, shell.detail_tab),
    );
    if let Some((k, rows)) = &shell.links.rows
        && *k == key
    {
        return rows.clone();
    }
    let search = shell.lower_searched(place);
    // The search field is that of the anchor texts when these are the links of one.
    let searching = anchor.is_none() && search.on();
    // The first rows of the whole list in this order, not the first rows put in order.
    let limit = if sort.is_none() && !searching { SHOWN } else { usize::MAX };
    let moved = compare_lower::moved(shell, table, urls, &view, limit);
    let mut found = moved.unwrap_or_else(|| {
        shell.session.with_data(|d| match anchor {
            Some(text) => links::with_anchor(d, table, urls, &view, text, limit),
            None => links::rows(d, table, urls, &view, limit),
        })
    });
    if searching {
        found.retain(|l| search.wants(|c| cell(l, table, c)));
    }
    widgets::sort_by_column(&mut found, sort, |l, c| cell(l, table, c));
    found.truncate(SHOWN);
    let found = Arc::new(found);
    shell.links.rows = Some((key, found.clone()));
    found
}

fn anchors(shell: &mut Shell, table: LinkTable, urls: &[String]) -> Arc<TextRows> {
    let view = shell.links.view(table);
    let place = shell.lower_place();
    let key: Key = (shell.session.view_generation(), table, urls.to_vec(), shell.lower_text(place), view, None, shell.detail_table.sort, Seen::Auto);
    if let Some((k, rows)) = &shell.links.anchors
        && *k == key
    {
        return rows.clone();
    }
    let phrases = shell.session.config().non_descriptive_anchors;
    let found = shell.session.with_data(|d| links::anchors(d, table, urls, &view, &phrases));
    let text = |row: &links::AnchorRow| {
        let mut cells = row.cells();
        if let Some(share) = cells.get_mut(3) {
            *share = format!("{}%", crate::i18n::decimal(row.share, 2));
        }
        if let Some(kind) = cells.get_mut(7) {
            *kind = tr(kind.as_str());
        }
        cells
    };
    let rows = Arc::new(arranged(found.iter().map(text).collect(), &shell.lower_searched(place), key.6));
    shell.links.anchors = Some((key, rows.clone()));
    rows
}

/// Draws the link table of the open tab; returns how many rows it shows.
pub fn body(shell: &mut Shell, ui: &mut Ui, table: LinkTable) -> usize {
    let urls = shell.selected_urls();
    if !by_anchor(shell, shell.detail_tab) {
        let links = rows(shell, table, &urls, None);
        let rows = Rows::Links(links.clone(), table);
        if table != LinkTable::Images {
            return table_of(shell, ui, &rows, true);
        }
        let area = ui.available_rect_before_wrap();
        let (left, right) = widgets::split(ui, "picture_edge", area, &mut shell.picture.share, true);
        let n = table_of(shell, &mut ui.new_child(egui::UiBuilder::new().max_rect(left)), &rows, true);
        ui.painter().vline(right.left(), right.y_range(), egui::Stroke::new(1.0, Theme::c().border));
        let targets = shell.detail_selection.rows.iter().filter_map(|&r| links.get(r)).map(|l| l.link.to.clone()).collect();
        crate::picture_pane::show(shell, &mut ui.new_child(egui::UiBuilder::new().max_rect(right)), targets);
        return n;
    }
    let found = anchors(shell, table, &urls);
    let full = ui.available_rect_before_wrap();
    let middle = (full.top() + full.height() * 0.55).round();
    let part = |ui: &mut Ui, r: Rect| ui.new_child(egui::UiBuilder::new().max_rect(r));
    let mut top = part(ui, Rect::from_min_max(full.min, pos2(full.right(), middle)));
    let n = table_of(shell, &mut top, &Rows::Anchors(found.clone()), true);

    let bar = Rect::from_min_max(pos2(full.left(), middle), pos2(full.right(), middle + 24.0));
    let chosen = shell.detail_selection.focus.and_then(|i| found.get(i)).and_then(|r| r.first().cloned());
    let title = match &chosen {
        Some(text) if text.is_empty() => tr("Links without anchor text"),
        Some(text) => format!("{}: {text}", tr("Links with this anchor text")),
        None => tr("Choose an anchor text to see its links"),
    };
    ui.painter().rect_filled(bar, 0.0, Theme::c().surface);
    let shown = widgets::elide(ui.painter(), title, bar.width() - 16.0);
    ui.painter().text(pos2(bar.left() + 8.0, bar.center().y), egui::Align2::LEFT_CENTER, shown, Theme::bold(Theme::FONT), Theme::c().text);
    if let Some(text) = chosen {
        let rows = Rows::Links(rows(shell, table, &urls, Some(&text)), table);
        let mut below = part(ui, Rect::from_min_max(pos2(full.left(), bar.bottom()), full.max));
        // The table draws with the shell's lower state, so this one's takes its place meanwhile.
        swap(shell);
        table_of(shell, &mut below, &rows, true);
        swap(shell);
    }
    n
}

fn swap(shell: &mut Shell) {
    std::mem::swap(&mut shell.detail_table, &mut shell.links.below.0);
    std::mem::swap(&mut shell.detail_selection, &mut shell.links.below.1);
}
