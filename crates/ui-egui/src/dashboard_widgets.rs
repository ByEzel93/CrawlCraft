//! What each Dashboard widget draws, its title, and its settings form.

use std::sync::Arc;

use egui::{Align2, Color32, Rect, Sense, Stroke, Ui, pos2, vec2};

use crate::Shell;
use crate::dashboard_model::{AuditItem, IssueCount, Kind, ProgressItem, Reach, Stats, Summary, Widget};
use crate::i18n::{decimal, tr};
use crate::overview::{donut, donut_with};
use crate::theme::Theme;
use crawlcraft_core::tabs::NON_INDEXABLE_REASONS;
use crawlcraft_core::{Analysis, FilterId, Indexability, TabId, Thresholds};
use crawlcraft_engine::crawl_overview::clock;
use crawlcraft_engine::issues::{self, Issue, IssueChanges, IssueKind, Priority};
use crawlcraft_engine::segments::View;

/// The issue list, kept with the view generation and the person's issue changes it was worked out from.
struct IssueSnap {
    generation: u64,
    changes: IssueChanges,
    list: Arc<Vec<Issue>>,
}

/// What the widgets keep between frames. Each value is kept while the data it was worked out
/// from stays the same: the view generation, and for issues also the person's issue changes.
#[derive(Default)]
pub struct Cache {
    issues: Option<IssueSnap>,
    non_indexable: Option<(u64, Vec<usize>)>,
}

/// The issue list kept in `slot`, when it was worked out for this generation and these changes.
fn kept_issues(slot: &Option<IssueSnap>, generation: u64, changes: &IssueChanges) -> Option<Arc<Vec<Issue>>> {
    slot.as_ref().filter(|s| s.generation == generation && s.changes == *changes).map(|s| Arc::clone(&s.list))
}

/// The value kept for `key`, or `work` done again when the key has changed since.
fn memo<K: PartialEq, V: Clone>(slot: &mut Option<(K, V)>, key: K, work: impl FnOnce() -> V) -> V {
    if let Some((k, v)) = slot.as_ref()
        && *k == key
    {
        return v.clone();
    }
    let v = work();
    *slot = Some((key, v.clone()));
    v
}

/// The issues found, as the Issues list shows them; worked out again only when the view or the
/// issue changes differ from the last time.
fn found_issues(shell: &mut Shell) -> Arc<Vec<Issue>> {
    let generation = shell.session.view_generation();
    // Compared in place: the issue changes are copied only when the list is worked out again.
    let kept = shell.session.with_config(|c| kept_issues(&shell.dash_cache.issues, generation, &c.issue_changes));
    if let Some(list) = kept {
        return list;
    }
    let counts = shell.counts();
    let (changes, list) = shell.session.with_config(|c| (c.issue_changes.clone(), Arc::new(issues::list(&counts, c))));
    shell.dash_cache.issues = Some(IssueSnap { generation, changes, list: Arc::clone(&list) });
    list
}

/// Where the open button of a widget leads.
pub enum Open {
    Tab(TabId, FilterId),
    Issues,
}

pub fn can_open(k: &Kind) -> Option<Open> {
    match k {
        Kind::Chart { tab, .. } => Some(Open::Tab(*tab, FilterId::All)),
        Kind::Counter { tab, filter } | Kind::Percentage { tab, filter, .. } => Some(Open::Tab(*tab, *filter)),
        Kind::IssueList { .. } | Kind::IssueCount(_) => Some(Open::Issues),
        _ => None,
    }
}

/// The title made from a widget's settings (translated).
pub fn title(k: &Kind, th: &Thresholds) -> String {
    let filter = |tab: TabId, f: FilterId| if f == FilterId::All { tr(tab.title()) } else { format!("{}: {}", tr(tab.title()), tr(&f.label(tab, th))) };
    match k {
        Kind::Chart { tab, .. } => tr(tab.title()),
        Kind::Counter { tab, filter: f } | Kind::Percentage { tab, filter: f, .. } => filter(*tab, *f),
        Kind::Overview { stats, .. } => tr(stats.label()),
        Kind::CrawlTotal(s) => tr(s.label()),
        Kind::Progress(p) => tr(p.label()),
        Kind::IssueCount(c) => tr(c.label()),
        Kind::IssueList { .. } => tr("Issues"),
        Kind::Audit(_) => tr("Crawl Audit"),
        Kind::Segments(view) => format!("{}: {}", tr("Segments"), tr(view.label())),
        Kind::NonIndexable { .. } => tr("Non-Indexable Status"),
    }
}

/// Draws the widget's content in `body`.
pub fn body(shell: &mut Shell, ui: &mut Ui, body: Rect, w: &Widget) {
    match &w.kind {
        Kind::CrawlTotal(s) => number(ui, body, &summary_value(shell, *s).to_string()),
        Kind::Progress(p) => number(ui, body, &progress_value(shell, *p)),
        Kind::IssueCount(c) => number(ui, body, &issue_count(shell, *c).to_string()),
        Kind::Counter { tab, filter } => number(ui, body, &shell.counts().get(*tab, *filter).to_string()),
        Kind::Percentage { tab, filter, of_tab, of } => {
            let c = shell.counts();
            let (n, d) = (c.get(*tab, *filter), c.get(*of_tab, *of));
            let text = if d == 0 { "-".to_string() } else { format!("{}%", decimal(n as f64 * 100.0 / d as f64, 1)) };
            number(ui, body, &text);
        }
        Kind::Chart { tab, reach } => chart(shell, ui, body, *tab, *reach),
        Kind::Overview { stats, table } => overview(shell, ui, body, *stats, *table),
        Kind::IssueList { kinds, priorities, top } => issue_list(shell, ui, body, *kinds, *priorities, *top),
        Kind::Audit(items) => audit(shell, ui, body, items),
        Kind::Segments(view) => {
            let rows = crate::segments_pane::rows(shell);
            if rows.is_empty() {
                note(ui, body, &tr("No segments yet."));
            } else {
                crate::segments_pane::graph(ui, body.shrink(8.0), &rows, *view);
            }
        }
        Kind::NonIndexable { reasons, bar } => non_indexable(shell, ui, body, *reasons, *bar),
    }
}

/// A big number centred in the widget, sized to fit it.
fn number(ui: &Ui, body: Rect, text: &str) {
    let chars = text.chars().count().max(1) as f32;
    let size = (body.height() * 0.5).min(body.width() * 0.9 / (chars * 0.6)).clamp(12.0, 56.0);
    ui.painter().text(body.center(), Align2::CENTER_CENTER, text, Theme::font(size), Theme::c().text);
}

/// A centred italic line (a widget that can't show anything).
fn note(ui: &Ui, body: Rect, text: &str) {
    let job = egui::text::LayoutJob::simple(text.to_string(), Theme::font(Theme::FONT), Theme::c().placeholder_text, body.width() - 16.0);
    let mut job = job;
    for s in &mut job.sections {
        s.format.italics = true;
    }
    job.halign = egui::Align::Center;
    let galley = ui.painter().layout_job(job);
    ui.painter().galley(pos2(body.center().x, body.center().y - galley.size().y / 2.0), galley, Theme::c().placeholder_text);
}

fn summary_value(shell: &mut Shell, s: Summary) -> usize {
    let c = shell.counts();
    match s {
        Summary::Encountered => shell.session.progress().total,
        Summary::Crawled => c.crawled,
        Summary::Internal => c.internal,
        Summary::External => c.external,
        Summary::Indexable => c.internal_indexable,
        Summary::NonIndexable => c.internal_non_indexable,
        Summary::BlockedInternal => c.blocked_internal,
        Summary::BlockedExternal => c.blocked_external,
    }
}

fn progress_value(shell: &Shell, p: ProgressItem) -> String {
    let g = shell.session.progress();
    match p {
        ProgressItem::Discovered => g.total.to_string(),
        ProgressItem::Completed => g.completed.to_string(),
        ProgressItem::Remaining => g.remaining().to_string(),
        ProgressItem::Percent => format!("{}%", decimal(f64::from(g.percent()), 1)),
        ProgressItem::Elapsed => clock(g.elapsed_secs),
        ProgressItem::EstRemaining if g.average_rate > 0.0 && g.remaining() > 0 => clock((g.remaining() as f64 / g.average_rate).round() as u64),
        ProgressItem::EstRemaining => "-".into(),
    }
}

fn issue_count(shell: &mut Shell, c: IssueCount) -> usize {
    let list = found_issues(shell);
    let n = |k: IssueKind| list.iter().filter(|i| i.kind == k).count();
    match c {
        IssueCount::Issues => n(IssueKind::Issue),
        IssueCount::Warnings => n(IssueKind::Warning),
        IssueCount::Opportunities => n(IssueKind::Opportunity),
        IssueCount::Total => list.len(),
    }
}

fn empty(ui: &Ui, body: Rect) {
    ui.painter().text(body.center(), Align2::CENTER_CENTER, tr("No data for graph."), Theme::font(Theme::FONT), Theme::c().placeholder_text);
}

/// A doughnut of a tab's filters; Response Codes counts each class from the records, so it can
/// keep to internal or external URLs. A click on a slice or legend line opens that filter.
fn chart(shell: &mut Shell, ui: &mut Ui, body: Rect, tab: TabId, reach: Reach) {
    let th = shell.session.config().thresholds;
    let classes = [FilterId::BlockedByRobots, FilterId::NoResponse, FilterId::Success, FilterId::Redirection, FilterId::ClientError, FilterId::ServerError];
    // The filter each slice stands for: on Response Codes, the class on the chart's side.
    let side = match reach {
        Reach::Both => None,
        Reach::Internal => Some(crawlcraft_core::tabs::Side::Internal),
        Reach::External => Some(crawlcraft_core::tabs::Side::External),
    };
    let filters: Vec<FilterId> = if tab == TabId::ResponseCodes {
        classes.iter().map(|f| f.response_parts().map_or(*f, |(_, k)| FilterId::response(side, k))).collect()
    } else {
        tab.filters_in(&shell.analysis()).into_iter().filter(|f| *f != FilterId::All).collect()
    };
    let parts: Vec<(String, usize)> = if tab == TabId::ResponseCodes {
        let a = shell.analysis();
        shell.session.with_data(|d| {
            classes
                .iter()
                .map(|f| {
                    let n = d
                        .records
                        .iter()
                        .filter(|r| match reach {
                            Reach::Both => true,
                            Reach::Internal => r.internal,
                            Reach::External => !r.internal,
                        })
                        .filter(|r| crawlcraft_core::tabs::matches(tab, *f, r, &a, &th))
                        .count();
                    (format!("{} ({n})", tr(&f.label(tab, &th))), n)
                })
                .collect()
        })
    } else {
        let c = shell.counts();
        let a = shell.analysis();
        tab.filters_in(&a)
            .into_iter()
            .filter(|f| *f != FilterId::All)
            .map(|f| (format!("{} ({})", tr(&f.label_in(tab, &th, &a)), c.get(tab, f)), c.get(tab, f)))
            .collect()
    };
    if parts.iter().all(|p| p.1 == 0) {
        empty(ui, body);
        return;
    }
    let clicked = if tab == TabId::ResponseCodes {
        donut_with(ui, body, &parts, &|i| Theme::RESPONSE_COLOURS.get(i % Theme::RESPONSE_COLOURS.len()).copied().unwrap_or(Color32::TRANSPARENT))
    } else {
        donut(ui, body, &parts)
    };
    if let Some(&f) = clicked.and_then(|i| filters.get(i)) {
        shell.overview_selected = Some((tab, f));
        shell.select(tab, f);
    }
}

fn overview(shell: &mut Shell, ui: &mut Ui, body: Rect, stats: Stats, table: bool) {
    let rows = match stats {
        Stats::Summary => Summary::ALL.iter().map(|s| (tr(s.label()), summary_value(shell, *s))).collect(),
        Stats::CrawlDepth if !table => {
            let rows = crate::site_pane::depth_rows(shell);
            return columns(ui, body, &rows, &crate::site_pane::RESPONSE_COLOURS, &[]);
        }
        Stats::CrawlDepth => crate::site_pane::depth_rows(shell).into_iter().map(|(name, n)| (name, n.iter().sum())).collect(),
        Stats::ResponseTimes => crate::site_pane::time_rows(shell).0,
    };
    // The summary is a table only.
    if table || stats == Stats::Summary {
        let total = if stats == Stats::Summary { summary_value(shell, Summary::Encountered) } else { rows.iter().map(|r| r.1).sum() };
        value_table(ui, body, &[String::new(), tr("URLs"), tr("% of Total")], &shares(&rows, total));
    } else {
        let rows: Vec<_> = rows.into_iter().map(|(name, n)| (name, vec![n])).collect();
        columns(ui, body, &rows, &[Theme::c().dash_accent], &[]);
    }
}

/// Upright bars with the count over each and the label under it. A bar is made of its counts, one
/// on the other in `colours`; `names` says what the colours mean, where there's room for it.
pub(crate) fn columns(ui: &Ui, body: Rect, rows: &[(String, Vec<usize>)], colours: &[Color32], names: &[String]) {
    let sum = |r: &(String, Vec<usize>)| r.1.iter().sum::<usize>();
    let max = rows.iter().map(sum).max().unwrap_or(0) as f32;
    if max == 0.0 {
        return empty(ui, body);
    }
    let p = ui.painter().with_clip_rect(body);
    let label_h = 20.0;
    let mut plot = Rect::from_min_max(pos2(body.left() + 4.0, body.top() + 18.0), pos2(body.right() - 4.0, body.bottom() - label_h));
    let mut x = plot.left();
    // Only the colours the chart has.
    for (i, name) in names.iter().enumerate().filter(|(i, _)| rows.iter().any(|r| r.1.get(*i).is_some_and(|n| *n > 0))) {
        let text = p.layout_no_wrap(name.clone(), Theme::font(Theme::FONT_SMALL), Theme::c().text);
        if x + text.size().x + 14.0 > plot.right() && x > plot.left() {
            x = plot.left();
            plot.min.y += 16.0;
        }
        let at = pos2(x, plot.top() - 18.0);
        p.rect_filled(
            Rect::from_min_size(at + vec2(0.0, 2.0), vec2(10.0, 10.0)),
            2.0,
            colours.get(i.checked_rem(colours.len()).unwrap_or(0)).copied().unwrap_or(Color32::TRANSPARENT),
        );
        x += text.size().x + 26.0;
        p.galley(at + vec2(14.0, 0.0), text, Theme::c().text);
    }
    if !names.is_empty() {
        plot.min.y += 18.0;
    }
    p.line_segment([plot.left_bottom(), plot.right_bottom()], Stroke::new(1.0, Theme::c().dash_border));
    let slot = plot.width() / rows.len().max(1) as f32;
    for (i, row) in rows.iter().enumerate() {
        let x = plot.left() + slot * (i as f32 + 0.5);
        let mut top = plot.bottom();
        for (n, colour) in row.1.iter().zip(colours.iter().cycle()).filter(|(n, _)| **n > 0) {
            let h = plot.height() * *n as f32 / max;
            p.rect_filled(Rect::from_min_max(pos2(x - slot * 0.35, top - h), pos2(x + slot * 0.35, top)), 0.0, *colour);
            top -= h;
        }
        p.text(pos2(x, top - 2.0), Align2::CENTER_BOTTOM, sum(row).to_string(), Theme::font(11.0), Theme::c().text);
        let short = crate::widgets::elide(&p, row.0.clone(), slot - 2.0);
        p.text(pos2(x, plot.bottom() + 4.0), Align2::CENTER_TOP, short, Theme::font(11.0), Theme::c().text);
    }
}

/// The height of a row of [`value_table`].
pub(crate) const VALUE_ROW: f32 = 22.0;

/// Each name's count and its share of `total`, as rows of [`value_table`].
pub(crate) fn shares(rows: &[(String, usize)], total: usize) -> Vec<Vec<String>> {
    let share = |n: usize| if total == 0 { 0.0 } else { n as f64 * 100.0 / total as f64 };
    rows.iter().map(|(name, n)| vec![name.clone(), n.to_string(), format!("{}%", decimal(share(*n), 2))]).collect()
}

/// A name and its numbers, one row each, striped. The numbers sit at the right.
pub(crate) fn value_table(ui: &Ui, body: Rect, heads: &[String], rows: &[Vec<String>]) {
    let p = ui.painter().with_clip_rect(body.intersect(ui.clip_rect()));
    let row_h = VALUE_ROW;
    let numbers = heads.len().saturating_sub(1);
    let right = |c: usize| body.right() - 4.0 - 86.0 * (numbers - c.min(numbers)) as f32;
    let row = |r: Rect, cells: &[String], font: egui::FontId| {
        for (c, text) in cells.iter().enumerate() {
            let (x, align, text) = if c == 0 {
                (r.left() + 4.0, Align2::LEFT_CENTER, crate::widgets::elide_in(&p, text.clone(), right(1) - r.left() - 70.0, &font))
            } else {
                (right(c), Align2::RIGHT_CENTER, text.clone())
            };
            p.text(pos2(x, r.center().y), align, text, font.clone(), Theme::c().text);
        }
    };
    let line = |i: usize| Rect::from_min_size(pos2(body.left(), body.top() + row_h * i as f32), vec2(body.width(), row_h));
    row(line(0), heads, Theme::bold(Theme::FONT));
    for (i, cells) in rows.iter().enumerate() {
        if i % 2 == 1 {
            p.rect_filled(line(i + 1), 0.0, Theme::c().table_row_alt);
        }
        row(line(i + 1), cells, Theme::font(Theme::FONT));
    }
}

/// The issue type's mark: a red circle with "!", an amber triangle, a blue circle with "i".
fn kind_mark(p: &egui::Painter, c: egui::Pos2, k: IssueKind) {
    match k {
        IssueKind::Issue => {
            p.circle_filled(c, 6.0, Theme::c().danger);
            p.text(c, Align2::CENTER_CENTER, "!", Theme::bold(10.0), Color32::WHITE);
        }
        IssueKind::Warning => {
            let pts = vec![c + vec2(0.0, -6.0), c + vec2(6.5, 5.0), c + vec2(-6.5, 5.0)];
            p.add(egui::Shape::convex_polygon(pts, Theme::c().orange, Stroke::NONE));
            p.text(c + vec2(0.0, 1.0), Align2::CENTER_CENTER, "!", Theme::bold(9.0), Color32::WHITE);
        }
        IssueKind::Opportunity => {
            p.circle_filled(c, 6.0, Theme::c().info_blue);
            p.text(c, Align2::CENTER_CENTER, "i", Theme::bold(10.0), Color32::WHITE);
        }
    }
}

fn issue_list(shell: &mut Shell, ui: &mut Ui, body: Rect, kinds: [bool; 3], priorities: [bool; 3], top: usize) {
    let found = found_issues(shell);
    let th = shell.session.with_config(|c| c.thresholds);
    let kind_on = |k: IssueKind| kinds.get(k as usize).copied().unwrap_or(false);
    let prio_on = |p: Priority| priorities.get(p as usize).copied().unwrap_or(false);
    let list: Vec<&Issue> = found.iter().filter(|i| kind_on(i.kind) && prio_on(i.priority)).take(top).collect();
    if list.is_empty() {
        note(ui, body, &tr("No issues found"));
        return;
    }
    let row_h = 22.0;
    let heads = ["Issue Name", "Issue Type", "Issue Priority", "URLs", "% of Total"].map(tr);
    // Each column fits its head; the name gets the rest.
    let mut cols = [0.0_f32, 90.0, 80.0, 55.0, 75.0];
    for (w, h) in cols.iter_mut().zip(&heads).skip(1) {
        *w = w.max(crate::widgets::text_width(ui.painter(), h, &Theme::bold(Theme::FONT)) + 12.0);
    }
    cols[0] = (body.width() - cols.iter().sum::<f32>()).max(60.0);
    let x = |i: usize| body.left() + cols.iter().take(i).sum::<f32>();
    let p = ui.painter().with_clip_rect(body);
    for (i, h) in heads.iter().enumerate() {
        let (pos, align) = if i >= 3 {
            (pos2(x(i + 1) - 4.0, body.top() + row_h / 2.0), Align2::RIGHT_CENTER)
        } else {
            (pos2(x(i) + 4.0, body.top() + row_h / 2.0), Align2::LEFT_CENTER)
        };
        p.text(pos, align, h, Theme::bold(Theme::FONT), Theme::c().text);
    }
    let rows = Rect::from_min_max(pos2(body.left(), body.top() + row_h), body.max);
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rows));
    egui::ScrollArea::vertical().id_salt(("dash_issues", body.min.x as i32, body.min.y as i32)).auto_shrink([false, false]).show(&mut child, |ui| {
        for (k, i) in list.iter().enumerate() {
            let (r, resp) = ui.allocate_exact_size(vec2(rows.width(), row_h), Sense::click());
            let p = ui.painter();
            if k % 2 == 1 {
                p.rect_filled(r, 0.0, Theme::c().table_row_alt);
            }
            if resp.hovered() {
                p.rect_filled(r, 0.0, Theme::accent_alpha());
            }
            let name = format!("{}: {}", tr(i.tab.title()), tr(&i.filter.label(i.tab, &th)));
            kind_mark(p, pos2(r.left() + 10.0, r.center().y), i.kind);
            p.text(
                pos2(r.left() + 22.0, r.center().y),
                Align2::LEFT_CENTER,
                crate::widgets::elide(p, name.clone(), cols[0] - 26.0),
                Theme::font(Theme::FONT),
                Theme::c().text,
            );
            let at = |c: usize| r.left() + cols.iter().take(c).sum::<f32>();
            p.text(pos2(at(1) + 4.0, r.center().y), Align2::LEFT_CENTER, tr(i.kind.label()), Theme::font(Theme::FONT), Theme::c().text);
            p.text(pos2(at(2) + 4.0, r.center().y), Align2::LEFT_CENTER, tr(i.priority.label()), Theme::font(Theme::FONT), Theme::c().text);
            p.text(pos2(at(4) - 4.0, r.center().y), Align2::RIGHT_CENTER, i.urls.to_string(), Theme::font(Theme::FONT), Theme::c().text);
            p.text(
                pos2(at(5) - 4.0, r.center().y),
                Align2::RIGHT_CENTER,
                format!("{}%", decimal(f64::from(i.percent), 2)),
                Theme::font(Theme::FONT),
                Theme::c().text,
            );
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, true, format!("{name}, {}", i.urls)));
            if resp.clicked() {
                shell.overview_selected = Some((i.tab, i.filter));
                shell.select(i.tab, i.filter);
            }
        }
    });
}

fn audit(shell: &Shell, ui: &Ui, body: Rect, items: &[AuditItem]) {
    let config = shell.session.config();
    let started = shell.session.started_at();
    let (date, time) = started.as_deref().and_then(|s| s.split_once(' ')).map_or(("-".to_string(), "-".to_string()), |(d, t)| (d.to_string(), t.to_string()));
    let value = |i: AuditItem| -> String {
        match i {
            AuditItem::CrawlName | AuditItem::Apis => "-".into(),
            AuditItem::StartUrl => shell.session.start_url().unwrap_or_else(|| "-".into()),
            AuditItem::StartDate => date.clone(),
            AuditItem::StartTime => time.clone(),
            AuditItem::Elapsed if started.is_some() => clock(shell.session.progress().elapsed_secs),
            AuditItem::Elapsed => "-".into(),
            AuditItem::Rendering => tr(config.render.mode.label()),
            AuditItem::UserAgent => config.user_agent.clone(),
        }
    };
    let p = ui.painter().with_clip_rect(body);
    let row_h = 22.0;
    let name_w = (body.width() * 0.38).min(130.0);
    for (k, i) in items.iter().enumerate() {
        let y = body.top() + row_h * (k as f32 + 0.5);
        p.text(pos2(body.left() + 4.0, y), Align2::LEFT_CENTER, tr(i.label()), Theme::font(Theme::FONT), Theme::c().text_muted);
        let v = crate::widgets::elide(&p, value(*i), body.width() - name_w - 8.0);
        p.text(pos2(body.left() + name_w, y), Align2::LEFT_CENTER, v, Theme::font(Theme::FONT), Theme::c().text);
    }
}

/// The colour of each reason, as the modelled program draws them.
fn reason_colour(i: usize) -> Color32 {
    let palette = [1, 0, 13, 9, 8, 10, 11, 2, 3, 4];
    palette.get(i % palette.len()).and_then(|&p| Theme::DASH_PALETTE.get(p)).copied().unwrap_or(Color32::TRANSPARENT)
}

fn non_indexable(shell: &mut Shell, ui: &mut Ui, body: Rect, reasons: [bool; NON_INDEXABLE_REASONS.len()], bar: bool) {
    let key = shell.session.view_generation();
    let a = shell.analysis();
    let counts: Vec<usize> = memo(&mut shell.dash_cache.non_indexable, key, || {
        shell.session.with_data(|d| {
            NON_INDEXABLE_REASONS
                .iter()
                .map(|reason| {
                    d.records
                        .iter()
                        .filter(|r| {
                            r.internal && a.picked(r) && r.indexability == Indexability::NonIndexable && r.indexability_status.split(',').any(|s| s == *reason)
                        })
                        .count()
                })
                .collect()
        })
    });
    let parts: Vec<(String, usize)> =
        NON_INDEXABLE_REASONS.iter().zip(&counts).zip(reasons).map(|((r, n), on)| (format!("{} ({n})", tr(r)), if on { *n } else { 0 })).collect();
    let note_h = 30.0;
    let area = Rect::from_min_max(body.min, pos2(body.right(), body.bottom() - note_h));
    if parts.iter().all(|p| p.1 == 0) {
        empty(ui, area);
    } else if bar {
        bars(ui, area, &parts);
    } else {
        donut_with(ui, area, &parts, &reason_colour);
    }
    let mut job = egui::text::LayoutJob::simple(
        tr("Indexability reasons can overlap; counts are not a total of unique URLs."),
        Theme::font(11.0),
        Theme::c().text_muted,
        body.width(),
    );
    if let Some(s) = job.sections.first_mut() {
        s.format.italics = true;
    }
    let galley = ui.painter().layout_job(job);
    ui.painter().galley(pos2(body.left(), body.bottom() - galley.size().y), galley, Theme::c().text_muted);
}

/// Level bars, one per non-empty part, in the part's colour.
fn bars(ui: &Ui, body: Rect, parts: &[(String, usize)]) {
    let p = ui.painter().with_clip_rect(body);
    let shown: Vec<(usize, &(String, usize))> = parts.iter().enumerate().filter(|(_, x)| x.1 > 0).collect();
    let max = shown.iter().map(|(_, x)| x.1).max().unwrap_or(1).max(1) as f32;
    let row_h = (body.height() / shown.len().max(1) as f32).min(26.0);
    let widest = shown.iter().map(|(_, x)| crate::widgets::text_width(&p, &x.0, &Theme::font(Theme::FONT))).fold(0.0, f32::max);
    let label_w = (widest + 12.0).clamp(body.width() * 0.4, body.width() * 0.6);
    for (k, (i, (label, n))) in shown.iter().enumerate() {
        let y = body.top() + row_h * (k as f32 + 0.5);
        p.text(
            pos2(body.left() + 4.0, y),
            Align2::LEFT_CENTER,
            crate::widgets::elide(&p, label.clone(), label_w - 8.0),
            Theme::font(Theme::FONT),
            Theme::c().text,
        );
        let w = (body.width() - label_w - 8.0) * *n as f32 / max;
        p.rect_filled(Rect::from_min_size(pos2(body.left() + label_w, y - row_h * 0.3), vec2(w.max(1.0), row_h * 0.6)), 0.0, reason_colour(*i));
    }
}

fn combo<T: Copy + PartialEq>(ui: &mut Ui, id: &str, value: &mut T, options: &[(T, String)]) -> bool {
    let current = options.iter().find(|o| o.0 == *value).map(|o| o.1.clone()).unwrap_or_default();
    let mut changed = false;
    egui::ComboBox::from_id_salt(id).selected_text(current).width(220.0).show_ui(ui, |ui| {
        for (v, label) in options {
            if crate::widgets::dropdown_item(ui, *value == *v, label, None).clicked() && *value != *v {
                *value = *v;
                changed = true;
            }
        }
    });
    changed
}

fn tabs() -> Vec<(TabId, String)> {
    TabId::ALL.into_iter().filter(|t| t.supported() && *t != TabId::Dashboard).map(|t| (t, tr(t.title()))).collect()
}

fn filters(tab: TabId, th: &Thresholds, a: &Analysis) -> Vec<(FilterId, String)> {
    tab.filters_in(a).into_iter().map(|f| (f, tr(&f.label_in(tab, th, a)))).collect()
}

/// A tab and one of its filters; picking another tab goes back to its first filter.
fn tab_filter(ui: &mut Ui, id: &str, label: &str, tab: &mut TabId, filter: &mut FilterId, th: &Thresholds, a: &Analysis) {
    ui.label(tr("Tab"));
    if combo(ui, &format!("{id}_tab"), tab, &tabs()) {
        *filter = FilterId::All;
    }
    ui.end_row();
    ui.label(tr(label));
    combo(ui, &format!("{id}_filter"), filter, &filters(*tab, th, a));
    ui.end_row();
}

fn ticks<const N: usize>(ui: &mut Ui, label: &str, on: &mut [bool; N], names: [&str; N]) {
    ui.label(tr(label));
    ui.vertical(|ui| {
        for (v, n) in on.iter_mut().zip(names) {
            ui.checkbox(v, tr(n));
        }
    });
    ui.end_row();
}

/// The widget's settings: its title, then what the kind needs.
pub fn settings(ui: &mut Ui, w: &mut Widget, th: &Thresholds, a: &Analysis) {
    egui::Grid::new(("dash_settings", w.id)).num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
        ui.label(tr("Title"));
        ui.add(egui::TextEdit::singleline(&mut w.title).hint_text(title(&w.kind, th)).desired_width(220.0));
        ui.end_row();
        kind_settings(ui, &mut w.kind, th, a);
    });
}

fn named<T: Copy>(all: &[T], label: impl Fn(T) -> &'static str) -> Vec<(T, String)> {
    all.iter().map(|v| (*v, tr(label(*v)))).collect()
}

fn kind_settings(ui: &mut Ui, kind: &mut Kind, th: &Thresholds, a: &Analysis) {
    match kind {
        Kind::Chart { tab, reach } => {
            ui.label(tr("Tab"));
            combo(ui, "dash_chart_tab", tab, &tabs());
            ui.end_row();
            if *tab == TabId::ResponseCodes {
                ui.label(tr("Show"));
                combo(ui, "dash_reach", reach, &named(Reach::ALL, Reach::label));
                ui.end_row();
            }
        }
        Kind::Counter { tab, filter } => tab_filter(ui, "dash_counter", "Filter", tab, filter, th, a),
        Kind::Percentage { tab, filter, of_tab, of } => {
            tab_filter(ui, "dash_pc", "Filter", tab, filter, th, a);
            tab_filter(ui, "dash_pc_of", "As a Percentage Of", of_tab, of, th, a);
        }
        Kind::Overview { stats, table } => {
            ui.label(tr("Overview"));
            combo(ui, "dash_stats", stats, &named(Stats::ALL, Stats::label));
            ui.end_row();
            ui.label(tr("View"));
            if *stats == Stats::Summary {
                ui.label(tr("The crawl summary is not drawn as a chart"));
            } else {
                combo(ui, "dash_view", table, &[(false, tr("Chart")), (true, tr("Table"))]);
            }
            ui.end_row();
        }
        Kind::CrawlTotal(s) => {
            ui.label(tr("Summary Item"));
            combo(ui, "dash_summary", s, &named(Summary::ALL, Summary::label));
            ui.end_row();
        }
        Kind::Progress(p) => {
            ui.label(tr("Progress Item"));
            combo(ui, "dash_progress", p, &named(ProgressItem::ALL, ProgressItem::label));
            ui.end_row();
        }
        Kind::IssueCount(c) => {
            ui.label(tr("Issue Count"));
            combo(ui, "dash_issue_count", c, &named(IssueCount::ALL, IssueCount::label));
            ui.end_row();
        }
        Kind::IssueList { kinds, priorities, top } => {
            ticks(ui, "Issue Type", kinds, ["Issue", "Warning", "Opportunity"]);
            ticks(ui, "Issue Priority", priorities, ["High", "Medium", "Low"]);
            ui.label(tr("Show Top"));
            ui.add(egui::DragValue::new(top).range(1..=500));
            ui.end_row();
        }
        Kind::Audit(items) => {
            ui.label(tr("Details"));
            ui.vertical(|ui| {
                for i in AuditItem::ALL {
                    let mut on = items.contains(i);
                    if ui.checkbox(&mut on, tr(i.label())).changed() {
                        // Keep the fixed order whatever order they are ticked in.
                        let mut next: Vec<AuditItem> = AuditItem::ALL.iter().copied().filter(|x| if x == i { on } else { items.contains(x) }).collect();
                        std::mem::swap(items, &mut next);
                    }
                }
            });
            ui.end_row();
        }
        Kind::Segments(view) => {
            ui.label(tr("View"));
            let views: Vec<_> = View::ALL.into_iter().map(|v| (v, tr(v.label()))).collect();
            combo(ui, "dash_segments", view, &views);
            ui.end_row();
        }
        Kind::NonIndexable { reasons, bar } => {
            ticks(ui, "Reasons", reasons, NON_INDEXABLE_REASONS);
            ui.label(tr("Graph Type"));
            combo(ui, "dash_shape", bar, &[(false, tr("Doughnut")), (true, tr("Bar"))]);
            ui.end_row();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{IssueSnap, kept_issues, memo};
    use crawlcraft_engine::issues::IssueChanges;
    use std::sync::Arc;

    #[test]
    fn the_issue_list_is_kept_only_while_its_generation_and_changes_hold() {
        let mut changes = IssueChanges::default();
        let list = Arc::new(Vec::new());
        let slot = Some(IssueSnap { generation: 7, changes: changes.clone(), list: Arc::clone(&list) });
        let kept = kept_issues(&slot, 7, &changes).expect("same generation and changes: kept");
        assert!(Arc::ptr_eq(&kept, &list), "the kept list is the one worked out before, not a new one");
        assert!(kept_issues(&slot, 8, &changes).is_none(), "a new view generation works the list out again");
        changes.change("page_titles:Missing", |c| c.disabled = true);
        assert!(kept_issues(&slot, 7, &changes).is_none(), "a changed issue setting works the list out again");
        assert!(kept_issues(&None, 7, &changes).is_none(), "nothing kept yet");
    }

    #[test]
    fn a_kept_value_is_worked_out_again_only_when_its_key_changes() {
        let mut slot: Option<(u64, usize)> = None;
        let mut runs = 0;
        let first = memo(&mut slot, 1, || {
            runs += 1;
            runs
        });
        let again = memo(&mut slot, 1, || {
            runs += 1;
            runs
        });
        assert_eq!((first, again, runs), (1, 1, 1), "an unchanged key reuses the value");
        let changed = memo(&mut slot, 2, || {
            runs += 1;
            runs
        });
        assert_eq!((changed, runs), (2, 2), "a changed key works the value out again");
    }
}
