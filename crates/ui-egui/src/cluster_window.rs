//! Visualisations › Content Cluster Diagram: the crawl's pages as points, near each other when they
//! are alike in meaning. The settings are kept in `visualisations.json` in the settings folder.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::Duration;

use crawlcraft_core::clusters::{self, ClusterSettings, Grouping, Halt, Point, Progress, Sampling, Step};
use crawlcraft_engine::links::LinkTable;
use egui::{Pos2, Rect, RichText, Sense, Stroke, Ui, Vec2, vec2};

use crate::Shell;
use crate::cluster_chart::{Chart, DOT_LARGE, Links, Look, SCHEMES, Scene};
use crate::custom_window::combo;
use crate::i18n::{tr, tr_args};
use crate::pages_dialog::spin;
use crate::picture::{Bounds, Rgb, View, paint};
use crate::segments_pane::bar;
use crate::theme::Theme;
use crate::visualisations::{
    self, Find, Kept, Open, Panel, Part, Sought, browser_button, check, explain, footer, line, panel, panel_button, pick_colour, save_button, section,
    theme_colours, travel, window,
};
use crate::widgets::{self, Glyph, icon_button, placeholder};

type Plotted = Result<Vec<Point>, Halt>;

/// The open window.
pub struct ClusterWindow {
    kept: Kept,
    /// What the kept file holds.
    saved: Kept,
    running: Option<(Arc<Progress>, Receiver<Plotted>)>,
    /// `None` until the first run is done.
    plotted: Option<Plotted>,
    /// The segments' names and colours when the points were grouped by them.
    segments: Vec<(String, Rgb)>,
    hidden: HashSet<usize>,
    links: HashMap<usize, Links>,
    view: View,
    panel: Open,
    find: Find,
    /// The point the right-click menu is about.
    menu: Option<usize>,
    /// The size the chart had last.
    size: Vec2,
    failed: Option<String>,
}

impl Drop for ClusterWindow {
    fn drop(&mut self) {
        self.stop();
    }
}

impl ClusterWindow {
    fn new() -> Self {
        let (kept, failed) = Kept::load();
        ClusterWindow {
            saved: kept.clone(),
            kept,
            running: None,
            plotted: None,
            segments: Vec::new(),
            hidden: HashSet::new(),
            links: HashMap::new(),
            view: View::default(),
            panel: None,
            find: Find::default(),
            menu: None,
            size: vec2(900.0, 600.0),
            failed,
        }
    }

    fn stop(&mut self) {
        if let Some((progress, _)) = self.running.take() {
            progress.stop.store(true, Ordering::Relaxed);
        }
    }

    /// Drops what was drawn: the crawl it was about isn't shown any more.
    pub fn forget(&mut self) {
        self.stop();
        self.plotted = None;
        self.clear();
    }

    fn clear(&mut self) {
        (self.hidden, self.links, self.view, self.menu) = Default::default();
        self.find.clear();
    }

    fn points(&self) -> &[Point] {
        match &self.plotted {
            Some(Ok(points)) => points,
            _ => &[],
        }
    }

    fn chart(&self) -> Chart<'_> {
        let found = self.find.current();
        Chart { points: self.points(), look: &self.kept.look, segments: &self.segments, hidden: &self.hidden, links: &self.links, found }
    }

    /// Takes in what a run came to.
    fn receive(&mut self, ctx: &egui::Context) {
        let Some((_, from)) = &self.running else { return };
        match from.try_recv() {
            Ok(plotted) => {
                (self.plotted, self.running) = (Some(plotted), None);
                self.search();
            }
            Err(TryRecvError::Empty) => ctx.request_repaint_after(Duration::from_millis(50)),
            Err(TryRecvError::Disconnected) => (self.plotted, self.running) = (Some(Err(Halt::Stopped)), None),
        }
    }

    /// Looks for the find text among the points shown.
    fn search(&mut self) {
        let mut find = std::mem::take(&mut self.find);
        let chart = self.chart();
        find.search(self.points().iter().enumerate().filter(|(_, p)| chart.shown(p)).map(|(i, p)| (i, p.address.as_str())));
        self.find = find;
    }

    /// Goes to the next point found, or the one before.
    fn step(&mut self, back: bool) {
        let place = self.find.step(back).and_then(|i| self.chart().places(self.size).get(i).copied());
        if let Some(place) = place.filter(|_| self.find.centre) {
            self.view.centre(place, Bounds::chart(self.size));
        }
    }

    fn save_settings(&mut self) {
        if self.kept != self.saved {
            let kept = self.kept.clone();
            self.failed = Kept::change(|file| (file.clusters, file.look) = (kept.clusters, kept.look)).err();
            self.saved = self.kept.clone();
        }
    }
}

pub fn open(shell: &mut Shell) {
    if shell.clusters.is_none() {
        shell.clusters = Some(ClusterWindow::new());
        run(shell);
    }
}

/// Works the points out again, when the settings name a prompt.
fn run(shell: &mut Shell) {
    let config = shell.session.config();
    let Some(mut w) = shell.clusters.take() else { return };
    w.stop();
    w.clear();
    if let Some(prompt) = config.embeddings.enabled.then(|| crate::semantic_pane::prompt(shell, &config)).flatten() {
        w.segments.clear();
        if w.kept.clusters.grouping == Grouping::Segments {
            w.segments.push((tr("Unsegmented"), w.kept.look.unsegmented));
            w.segments.extend(shell.analysis().segments.iter().map(|s| (s.name.clone(), s.colour)));
        }
        let progress = Arc::new(Progress::default());
        w.running = Some((progress.clone(), shell.session.plot_clusters(prompt, w.kept.clusters, progress)));
    }
    shell.clusters = Some(w);
}

/// What the window asks of the rest of the app.
#[derive(Default)]
struct Wanted {
    run: bool,
    /// Show or hide the links of a page: its point, which, and whether only those in its group.
    links: Option<(usize, LinksWanted)>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LinksWanted {
    Inlinks,
    Outlinks,
    Both,
    InlinksWithin,
    OutlinksWithin,
    BothWithin,
}

pub fn show(shell: &mut Shell, ctx: &egui::Context) {
    let Some(mut w) = shell.clusters.take() else { return };
    let config = shell.session.config();
    let missing = if !config.embeddings.enabled {
        Some("Turn on Configuration > Content > Embeddings")
    } else if crate::semantic_pane::prompt(shell, &config).is_none() {
        Some("Choose an embedding prompt")
    } else {
        None
    };
    w.receive(ctx);
    let (mut open, mut wanted) = (true, Wanted::default());
    let counts = counts(&w);
    window(ctx, egui::Id::unique("cluster_window"), tr("Content Cluster Diagram"), &mut open, |ui, part| match part {
        Part::Bar => toolbar(&mut w, ui, &mut wanted),
        Part::Body => chart(&mut w, ui, missing, &mut wanted),
        Part::Foot => footer(ui, if w.points().is_empty() { &[] } else { &counts }),
    });
    panels(&mut w, ctx, &mut wanted);
    if !ctx.input(|i| i.pointer.any_down()) {
        w.save_settings();
    }
    if let Some(why) = w.failed.take() {
        shell.message = Some((why, true));
    }
    if let Some((point, which)) = wanted.links {
        links(shell, &mut w, point, which);
    }
    if !open {
        return;
    }
    shell.clusters = Some(w);
    if wanted.run {
        run(shell);
    }
}

fn toolbar(w: &mut ClusterWindow, ui: &mut Ui, wanted: &mut Wanted) {
    let mut row = bar(ui);
    if icon_button(&mut row, Glyph::Reset, &tr("Redraw")).clicked() {
        wanted.run = true;
    }
    if panel_button(&mut row, &mut w.panel, Panel::Find) {
        w.find.fresh = true;
    }
    panel_button(&mut row, &mut w.panel, Panel::About);
    let any = !w.points().is_empty();
    let saved = save_button(&mut row, any, "content_cluster_diagram", |picture| w.chart().saved(w.size, &w.view, picture));
    panel_button(&mut row, &mut w.panel, Panel::Settings);
    let opened = browser_button(&mut row, any, "content_cluster_diagram", || w.chart().saved(w.size, &w.view, false));
    if let Err(why) = saved.and(opened) {
        w.failed = Some(why);
    }
}

/// Why no points are drawn, in English (for `tr`).
fn reason(w: &ClusterWindow, missing: Option<&'static str>) -> Option<&'static str> {
    match &w.plotted {
        _ if missing.is_some() => missing,
        None => Some("Press Redraw to draw the crawl's pages"),
        Some(Err(Halt::Empty)) => Some("No embeddings for this prompt"),
        Some(Err(Halt::Mixed)) => Some("The pages' embeddings aren't all the same length. Run the prompt again for all pages."),
        Some(Err(Halt::Stopped)) => Some("Stopped"),
        Some(Ok(points)) if points.is_empty() => Some("No embeddings for this prompt"),
        Some(Ok(_)) => None,
    }
}

fn chart(w: &mut ClusterWindow, ui: &mut Ui, missing: Option<&'static str>, wanted: &mut Wanted) {
    let rect = ui.max_rect();
    ui.painter().rect_filled(rect, 0.0, w.kept.look.background());
    if let Some((progress, _)) = w.running.as_ref().filter(|_| missing.is_none()) {
        let progress = progress.clone();
        if waiting(ui, rect, &progress) {
            w.stop();
            w.plotted = Some(Err(Halt::Stopped));
        }
        return;
    }
    if let Some(why) = reason(w, missing) {
        return placeholder(ui, &tr(why));
    }
    w.size = rect.size();
    let resp = ui.interact(rect, ui.scope_id().with("cluster_chart"), Sense::click_and_drag());
    let about = format!("{}: {}", tr("Content Cluster Diagram"), counts(w).join(", "));
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, &about));
    travel(&mut w.view, ui, &resp, Bounds::chart(rect.size()), true);
    let scene = w.chart().scene(rect.size(), &w.view);
    paint(&ui.painter_at(scene.plot.translate(rect.min.to_vec2())), rect.min, &scene.inside);
    paint(ui.painter(), rect.min, &scene.around);
    let pointer = resp.hover_pos().map(|p| p - rect.min.to_vec2());
    if resp.secondary_clicked() {
        w.menu = pointer.and_then(|p| near(w, &scene, p));
    }
    if let Some(group) = pointer.and_then(|p| scene.keys.iter().find(|k| k.0.contains(p))).map(|k| k.1) {
        resp.clone().on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text_at_pointer(w.chart().group_name(group));
        if resp.clicked() {
            if !w.hidden.remove(&group) {
                w.hidden.insert(group);
            }
            w.search();
        }
    } else if let Some(point) = pointer.filter(|_| !resp.context_menu_opened()).and_then(|p| near(w, &scene, p)) {
        hovered(w, ui, rect, point);
    }
    if let Some(point) = w.menu {
        resp.context_menu(|ui| point_menu(w, ui, point, wanted));
    }
}

/// The point at `at`, if there is one within reach.
fn near(w: &ClusterWindow, scene: &Scene, at: Pos2) -> Option<usize> {
    if !scene.plot.contains(at) {
        return None;
    }
    let places = w.chart().places(w.size);
    let there = |p: &Pos2| (p.to_vec2() * w.view.scale + w.view.shift).to_pos2().distance(at);
    let all = w.points().iter().zip(&places).enumerate().filter(|(_, (p, _))| !w.hidden.contains(&p.group));
    all.map(|(i, (_, place))| (i, there(place))).filter(|p| p.1 <= DOT_LARGE).min_by(|a, b| a.1.total_cmp(&b.1)).map(|p| p.0)
}

/// Enlarges the point under the pointer and names its page and group.
fn hovered(w: &ClusterWindow, ui: &Ui, rect: Rect, point: usize) {
    let chart = w.chart();
    let (Some(page), Some(place)) = (w.points().get(point), chart.places(w.size).get(point).copied()) else { return };
    let at = rect.min + place.to_vec2() * w.view.scale + w.view.shift;
    ui.painter().circle_filled(at, DOT_LARGE, w.kept.look.text());
    let (white, group) = (Theme::c().text_on_accent, page.group);
    egui::Area::new(egui::Id::unique("cluster_tip"))
        .order(egui::Order::Tooltip)
        .interactable(false)
        .pivot(egui::Align2::LEFT_BOTTOM)
        .fixed_pos(at + vec2(10.0, -8.0))
        .show(ui.ctx(), |ui| {
            egui::Frame::new().fill(Theme::accent()).corner_radius(3.0).inner_margin(6.0).show(ui, |ui| {
                ui.set_max_width(480.0);
                ui.label(RichText::new(&page.address).color(white));
                ui.horizontal(|ui| {
                    let square = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover()).0;
                    ui.painter().rect(square, 0.0, chart.group_colour(group), Stroke::new(1.0, white), egui::StrokeKind::Middle);
                    ui.label(RichText::new(chart.group_name(group)).color(white));
                });
            });
        });
}

fn point_menu(w: &ClusterWindow, ui: &mut Ui, point: usize, wanted: &mut Wanted) {
    let none = Links::default();
    let shown = w.links.get(&point).unwrap_or(&none);
    let (inlinks, outlinks) = (shown.inlinks.is_some(), shown.outlinks.is_some());
    let items = [
        (if inlinks { "Hide Inlinks" } else { "Show Inlinks" }, LinksWanted::Inlinks),
        (if outlinks { "Hide Outlinks" } else { "Show Outlinks" }, LinksWanted::Outlinks),
        (if inlinks && outlinks { "Hide Inlinks and Outlinks" } else { "Show Inlinks and Outlinks" }, LinksWanted::Both),
        ("Show Inlinks in the Same Cluster", LinksWanted::InlinksWithin),
        ("Show Outlinks in the Same Cluster", LinksWanted::OutlinksWithin),
        ("Show Both in the Same Cluster", LinksWanted::BothWithin),
    ];
    for (label, which) in items {
        if ui.button(tr(label)).clicked() {
            wanted.links = Some((point, which));
            ui.close();
        }
    }
    let Some(page) = w.points().get(point) else { return };
    if ui.button(tr("Copy")).clicked() {
        ui.ctx().copy_text(page.address.clone());
        ui.close();
    }
    if ui.button(tr("Open in Browser")).clicked() {
        widgets::open_in_browser(ui.ctx(), &[&page.address]);
        ui.close();
    }
}

/// Shows a page's links to the other points, or hides those shown.
fn links(shell: &Shell, w: &mut ClusterWindow, point: usize, which: LinksWanted) {
    use LinksWanted as L;
    let Some(page) = w.points().get(point).cloned() else { return };
    let find = |table: LinkTable, within: bool| {
        let ends = shell.session.linked_pages(&page.address, table);
        let wanted = |p: &Point| ends.contains(&p.address) && (!within || p.group == page.group);
        Some(w.points().iter().enumerate().filter(|(_, p)| wanted(p)).map(|p| p.0).collect::<Vec<usize>>())
    };
    let mut now = w.links.get(&point).cloned().unwrap_or_default();
    let both = now.inlinks.is_some() && now.outlinks.is_some();
    match which {
        L::Inlinks => now.inlinks = if now.inlinks.is_some() { None } else { find(LinkTable::Inlinks, false) },
        L::Outlinks => now.outlinks = if now.outlinks.is_some() { None } else { find(LinkTable::Outlinks, false) },
        L::Both if both => now = Links::default(),
        L::Both => now = Links { inlinks: find(LinkTable::Inlinks, false), outlinks: find(LinkTable::Outlinks, false) },
        L::InlinksWithin => now.inlinks = find(LinkTable::Inlinks, true),
        L::OutlinksWithin => now.outlinks = find(LinkTable::Outlinks, true),
        L::BothWithin => now = Links { inlinks: find(LinkTable::Inlinks, true), outlinks: find(LinkTable::Outlinks, true) },
    }
    w.links.insert(point, now);
}

/// How far the work is; returns whether it is to stop.
fn waiting(ui: &mut Ui, rect: Rect, progress: &Progress) -> bool {
    let (step, percent) = progress.now();
    let name = tr(match step {
        Step::Sampling => "Choosing the pages...",
        Step::Grouping => "Finding the clusters...",
        Step::Pca => "Reducing the embeddings (PCA)...",
        Step::Tsne => "Placing the pages (t-SNE)...",
    });
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_center_size(rect.center(), vec2(320.0, 90.0))));
    child
        .vertical_centered(|ui| {
            ui.label(name.as_str());
            ui.add_space(6.0);
            let c = Theme::c();
            widgets::progress_bar(ui, vec2(300.0, 20.0), percent as f32 / 100.0, &format!("{percent}%"), c.border_faint, Theme::accent(), c.text);
            ui.add_space(8.0);
            ui.button(tr("Cancel")).clicked()
        })
        .inner
}

fn counts(w: &ClusterWindow) -> [String; 2] {
    let groups: HashSet<usize> = w.points().iter().map(|p| p.group).collect();
    [tr_args("Total URLs: {0}", &[&w.points().len().to_string()]), tr_args("Clusters: {0}", &[&groups.len().to_string()])]
}

/// The panel open under a button.
fn panels(w: &mut ClusterWindow, ctx: &egui::Context, wanted: &mut Wanted) {
    let mut open = w.panel;
    panel(ctx, egui::Id::unique("cluster_panel"), &mut open, |ui, panel| match panel {
        Panel::Find => match w.find.show(ui, "cluster_find") {
            Some(Sought::Changed) => w.search(),
            Some(way) => w.step(way == Sought::Previous),
            None => {}
        },
        Panel::About => about(ui),
        Panel::Settings => settings(w, ui, wanted),
    });
    w.panel = open;
}

fn about(ui: &mut Ui) {
    let parts = [
        (
            "",
            "Every point is a page of the crawl. Pages that are alike in meaning lie near each other, so you can see which subjects the site is about and which pages stand apart.",
        ),
        ("Embeddings", "The meaning of a page is the embedding that the chosen AI prompt gave for it."),
        ("Sampling", "On a large crawl only some of the pages are drawn, to keep the diagram readable and quick."),
        (
            "Dimension Reduction",
            "An embedding has hundreds of numbers. They are brought down to two, which are a point's place; pages that were near stay near. The numbers on the axes have no meaning of their own.",
        ),
        ("Clustering", "Each page belongs to a cluster, which has a colour. Click a cluster in the legend to hide it."),
    ];
    explain(ui, &parts);
}

fn settings(w: &mut ClusterWindow, ui: &mut Ui, wanted: &mut Wanted) {
    visualisations::settings(ui, "cluster_settings", |ui| {
        points_settings(&mut w.kept.clusters, ui);
        let segments = w.kept.clusters.grouping == Grouping::Segments;
        look_settings(&mut w.kept.look, segments, ui);
    });
    ui.horizontal(|ui| {
        if ui.button(tr("Redraw")).on_hover_text(tr("Draws the diagram again with these settings")).clicked() {
            wanted.run = true;
        }
        if ui.button(tr("Reset to Defaults")).clicked() {
            w.kept = Kept::default();
        }
    });
}

/// The settings that count from the next refresh on.
fn points_settings(c: &mut ClusterSettings, ui: &mut Ui) {
    let d = ClusterSettings::default();
    section(ui, "Sampling", "Which pages are drawn when the crawl has more than the maximum.");
    let help = "First-n takes the first pages crawled. Reservoir takes a varied selection of the whole crawl. Most Representative takes the pages nearest the average of the site, Low Relevance those furthest from it.";
    line(ui, ("Sampling Strategy", help), &mut c.sampling, &d.sampling, true, |ui, v| combo(ui, "cluster_sampling", v, &Sampling::ALL, Sampling::label, 160.0));
    line(ui, ("Maximum URLs", "More pages take longer and make the diagram crowded."), &mut c.most, &d.most, true, |ui, v| {
        spin(ui, v, clusters::MOST_RANGE);
    });
    line(ui, ("Indexable Only", "Leaves out pages that can't be indexed"), &mut c.indexable_only, &d.indexable_only, true, check);
    section(ui, "Dimension Reduction", "How the embeddings are brought down to a place on the diagram.");
    let help = "Brings the embeddings down to this many numbers before t-SNE places the pages. That is quicker on a large crawl. With 2, t-SNE is left out.";
    line(ui, ("PCA", help), &mut (c.pca, c.pca_dimensions), &(d.pca, d.pca_dimensions), true, |ui, v| {
        ui.horizontal(|ui| {
            check(ui, &mut v.0);
            ui.add_enabled_ui(v.0, |ui| spin(ui, &mut v.1, clusters::PCA_RANGE));
        });
        (c.pca, c.pca_dimensions) = *v;
    });
    let help = "About how many neighbours each page is placed by. Low values show small groups, high values the whole site.";
    line(ui, ("t-SNE Perplexity", help), &mut c.perplexity, &d.perplexity, true, |ui, v| {
        spin(ui, v, clusters::PERPLEXITY_RANGE);
    });
    let help = "How far the points move in each step. Too high and they end up evenly spread in a ball; too low and they stay in one dense cloud.";
    line(ui, ("t-SNE Learning Rate", help), &mut c.learning_rate, &d.learning_rate, true, |ui, v| {
        spin(ui, v, clusters::LEARNING_RANGE);
    });
    line(ui, ("t-SNE Iterations", "How many steps the points are moved in."), &mut c.iterations, &d.iterations, true, |ui, v| {
        spin(ui, v, clusters::ITERATION_RANGE);
    });
    section(ui, "Clustering", "How the pages are put into clusters.");
    let help = "K-Means makes the number of clusters you choose. X-Means finds how many there are. Segments uses the segments of your configuration.";
    line(ui, ("Clustering Algorithm", help), &mut c.grouping, &d.grouping, true, |ui, v| {
        combo(ui, "cluster_grouping", v, &Grouping::ALL, Grouping::label, 160.0);
    });
    line(ui, ("Number of Clusters", "Only for K-Means."), &mut c.groups, &d.groups, c.grouping == Grouping::KMeans, |ui, v| {
        spin(ui, v, clusters::GROUP_RANGE);
    });
    let help = "Finds the clusters by the embeddings themselves. Off, it goes by where the pages are on the diagram.";
    line(ui, ("Cluster before Reduction", help), &mut c.group_first, &d.group_first, c.grouping != Grouping::Segments, check);
}

/// The settings that show at once.
fn look_settings(look: &mut Look, segments: bool, ui: &mut Ui) {
    let d = Look::default();
    line(ui, ("Show Legend", ""), &mut look.legend, &d.legend, true, check);
    section(ui, "Colours", "These change the diagram at once.");
    let mut scheme = (look.scheme.clone(), look.colours.clone());
    line(ui, ("Colour Scheme", "Segments have their own colours."), &mut scheme, &(d.scheme, d.colours), !segments, |ui, v| {
        ui.vertical(|ui| {
            egui::ComboBox::from_id_salt("cluster_scheme").width(160.0).selected_text(&v.0).show_ui(ui, |ui| {
                for s in &SCHEMES {
                    if widgets::dropdown_item(ui, s.name == v.0, s.name, None).clicked() {
                        *v = (s.name.to_string(), s.rgb());
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.set_max_width(170.0);
                ui.spacing_mut().item_spacing = vec2(3.0, 3.0);
                ui.spacing_mut().interact_size = vec2(22.0, 16.0);
                v.1.iter_mut().for_each(|c| pick_colour(ui, c));
            });
        });
    });
    (look.scheme, look.colours) = scheme;
    line(ui, ("Unsegmented Colour", ""), &mut look.unsegmented, &d.unsegmented, segments, pick_colour);
    line(ui, ("Inlink Colour", ""), &mut look.inlinks, &d.inlinks, true, pick_colour);
    line(ui, ("Outlink Colour", ""), &mut look.outlinks, &d.outlinks, true, pick_colour);
    theme_colours(ui, &mut look.background, &mut look.text);
}
