//! Help › Usage Stats: how much this person crawled, counted on their computer only
//! (`usage.json` in the settings folder) and never sent.

use std::collections::BTreeMap;

use chrono::{Datelike, Local, NaiveDate};
use egui::{Align2, Rect, RichText, Sense, Ui, pos2, vec2};
use serde::{Deserialize, Serialize};

use crate::Shell;
use crate::i18n::{decimal, settings_file, tr};
use crate::theme::Theme;
use crawlcraft_core::TabId;
use crawlcraft_engine::site_structure::Sheet;
use crawlcraft_engine::{Command, LinkTable, issues};

/// What was done on one day, or over a period.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Counts {
    pub crawls: u64,
    pub urls: u64,
    pub seconds: u64,
    /// The URLs of the largest crawl.
    pub largest: u64,
    /// How often each tab was opened, by its title.
    pub tabs: BTreeMap<String, u64>,
    pub exports: BTreeMap<String, u64>,
    /// In how many crawls each issue was found.
    pub issues: BTreeMap<String, u64>,
}

impl Counts {
    fn add(&mut self, other: &Counts) {
        self.crawls += other.crawls;
        self.urls += other.urls;
        self.seconds += other.seconds;
        self.largest = self.largest.max(other.largest);
        for (mine, theirs) in [(&mut self.tabs, &other.tabs), (&mut self.exports, &other.exports), (&mut self.issues, &other.issues)] {
            for (k, n) in theirs {
                *mine.entry(k.clone()).or_default() += n;
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Period {
    ThisMonth,
    #[default]
    ThisYear,
    LastYear,
    AllTime,
}

impl Period {
    const ALL: [Period; 4] = [Period::ThisMonth, Period::ThisYear, Period::LastYear, Period::AllTime];

    fn label(self) -> &'static str {
        match self {
            Period::ThisMonth => "This Month",
            Period::ThisYear => "This Year",
            Period::LastYear => "Last Year",
            Period::AllTime => "All Time",
        }
    }

    /// The bar a day belongs to in this period's chart, none when it is outside the period.
    fn bar(self, day: NaiveDate, today: NaiveDate) -> Option<i32> {
        match self {
            Period::ThisMonth => ((day.year(), day.month()) == (today.year(), today.month())).then_some(day.day() as i32),
            Period::ThisYear => (day.year() == today.year()).then_some(day.month() as i32),
            Period::LastYear => (day.year() == today.year() - 1).then_some(day.month() as i32),
            Period::AllTime => Some(day.year()),
        }
    }
}

/// The counts of every day something was done on.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Days(BTreeMap<String, Counts>);

impl Days {
    /// The period's counts in all, and the URLs crawled for each bar of its chart.
    fn over(&self, period: Period, today: NaiveDate) -> (Counts, BTreeMap<i32, u64>) {
        let (mut all, mut bars) = (Counts::default(), BTreeMap::new());
        for (day, c) in &self.0 {
            let Some(bar) = day.parse().ok().and_then(|d| period.bar(d, today)) else { continue };
            all.add(c);
            *bars.entry(bar).or_default() += c.urls;
        }
        (all, bars)
    }
}

/// The counting, and the window that shows it.
#[derive(Default)]
pub struct Usage {
    pub open: bool,
    /// Read from disk when first needed.
    days: Option<Days>,
    period: Period,
    cumulative: bool,
    /// The second page: tabs, exports and issues.
    details: bool,
    /// Asking whether to delete the counts.
    deleting: bool,
    tab: Option<TabId>,
    /// The URLs and seconds of the crawl shown that are counted already.
    counted: (u64, u64),
}

impl Usage {
    fn days(&mut self) -> &mut Days {
        self.days.get_or_insert_with(|| {
            settings_file("usage.json").and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
        })
    }

    /// Counts something for today and writes it down. Failing to write it loses nothing that matters.
    fn count(&mut self, f: impl FnOnce(&mut Counts)) {
        f(self.days().0.entry(Local::now().date_naive().to_string()).or_default());
        self.save();
    }

    fn save(&mut self) {
        let text = serde_json::to_string(self.days());
        if let (Ok(text), Some(path)) = (text, settings_file("usage.json")) {
            let _ = crawlcraft_engine::session::write_whole(&path, text.as_bytes());
        }
    }
}

/// What a command counts as, taken before it runs.
pub enum Event {
    Crawl,
    /// Another crawl is shown, which wasn't crawled now.
    Opened,
    Export(String),
}

impl Event {
    pub fn of(cmd: &Command) -> Option<Event> {
        let name = match cmd {
            Command::Start(_) | Command::StartList(_) | Command::StartSitemapList(_) | Command::AskApis(_) | Command::AskApisSitemap(_) => {
                return Some(Event::Crawl);
            }
            Command::OpenCrawl(_) | Command::OpenSerp(_) | Command::LibraryOpen { .. } | Command::Clear => return Some(Event::Opened),
            Command::ExportCsv { tab, .. } | Command::ExportRows { tab, .. } => tab.title(),
            Command::ExportLinks { table, .. } => match table {
                LinkTable::Inlinks => "Inlinks",
                LinkTable::Outlinks => "Outlinks",
                LinkTable::Images => "Images",
                LinkTable::Resources => "Resources",
            },
            Command::ExportReport(r, _) => r.title(),
            Command::ExportLanguageErrors { .. } => "Spelling & Grammar",
            Command::ExportSitemap(_) => "XML Sitemap",
            Command::ExportImagesSitemap(_) => "Images Sitemap",
            Command::ExportList(_) => "List",
            Command::ExportIssues(_) => "Issues Overview",
            Command::ExportOverview(_) => "Crawl Overview",
            Command::ExportSegments(..) => "Segments",
            Command::ExportStructure(Sheet::Tree(_), _) => "Site Structure",
            Command::ExportStructure(Sheet::CrawlDepth, _) => "Crawl Depth",
            Command::ExportStructure(Sheet::ResponseTimes, _) => "Response Times",
            Command::ExportMeaning(..) => "Semantic Search",
            _ => return None,
        };
        Some(Event::Export(name.to_string()))
    }
}

/// Counts a command that worked.
pub fn after_command(shell: &mut Shell, event: Event) {
    match event {
        Event::Crawl => {
            shell.usage.counted = (0, 0);
            shell.usage.count(|c| c.crawls += 1);
        }
        Event::Opened => {
            let p = shell.session.progress();
            shell.usage.counted = (p.completed as u64, p.elapsed_secs);
        }
        Event::Export(name) => shell.usage.count(|c| *c.exports.entry(name).or_default() += 1),
    }
}

/// Counts what a crawl that just ended did since it was last counted.
pub fn crawl_ended(shell: &mut Shell) {
    let p = shell.session.progress();
    let (urls, seconds) = (p.completed as u64, p.elapsed_secs);
    let (before, spent) = std::mem::replace(&mut shell.usage.counted, (urls, seconds));
    let config = shell.session.config();
    let found: Vec<String> = if before == 0 { issues::list(&shell.counts(), &config).into_iter().map(|i| i.name).collect() } else { Vec::new() };
    shell.usage.count(|c| {
        c.urls += urls.saturating_sub(before);
        c.seconds += seconds.saturating_sub(spent);
        c.largest = c.largest.max(urls);
        for i in found {
            *c.issues.entry(i).or_default() += 1;
        }
    });
}

/// Counts the open tab when it changed. The one the window opens with doesn't count.
pub fn tab_shown(shell: &mut Shell) {
    let tab = shell.tab;
    if shell.usage.tab.replace(tab).is_some_and(|before| before != tab) {
        shell.usage.count(|c| *c.tabs.entry(tab.title().to_string()).or_default() += 1);
    }
}

pub fn show(shell: &mut Shell, ctx: &egui::Context) {
    if !shell.usage.open {
        return;
    }
    let mut open = true;
    let u = &mut shell.usage;
    crate::widgets::dialog(tr("Usage Stats"), ctx).open(&mut open).default_size([640.0, 480.0]).show(ctx, |ui| {
        ui.label(RichText::new(tr("Counted on this computer only and never sent.")).color(Theme::c().text_muted));
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.selectable_value(&mut u.details, false, tr("Summary"));
            ui.selectable_value(&mut u.details, true, tr("Usage"));
            ui.separator();
            for p in Period::ALL {
                ui.selectable_value(&mut u.period, p, tr(p.label()));
            }
        });
        ui.add_space(8.0);
        let today = Local::now().date_naive();
        let period = u.period;
        let (all, bars) = u.days().over(period, today);
        if u.details {
            egui::ScrollArea::vertical().max_height(340.0).auto_shrink([false, false]).show(ui, |ui| {
                for (title, counts) in [("Tabs", &all.tabs), ("Exports", &all.exports), ("Issues", &all.issues)] {
                    top(ui, title, counts);
                }
            });
        } else {
            summary(ui, &all);
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new(tr("URLs Crawled")).strong());
                ui.checkbox(&mut u.cumulative, tr("Cumulative"));
            });
            chart(ui, period, today, bars, u.cumulative);
        }
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            if u.deleting {
                ui.label(tr("Forget everything counted so far?"));
                if ui.button(tr("Delete All")).clicked() {
                    u.days = Some(Days::default());
                    u.save();
                    u.deleting = false;
                }
                if ui.button(tr("Cancel")).clicked() {
                    u.deleting = false;
                }
            } else if ui.add_enabled(!u.days().0.is_empty(), egui::Button::new(tr("Delete All..."))).clicked() {
                u.deleting = true;
            }
        });
    });
    shell.usage.open = open && !ctx.input(|i| i.key_pressed(egui::Key::Escape));
}

/// "3h 20m", "5m 12s" or "40s".
fn time(seconds: u64) -> String {
    let (h, m, s) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    match (h, m) {
        (0, 0) => format!("{s}s"),
        (0, _) => format!("{m}m {s}s"),
        _ => format!("{h}h {m}m"),
    }
}

fn summary(ui: &mut Ui, c: &Counts) {
    let per = |a: u64, b: u64| if b == 0 { 0.0 } else { a as f64 / b as f64 };
    let lines = [
        ("Crawls Started", c.crawls.to_string()),
        ("URLs Crawled", c.urls.to_string()),
        ("Total Crawl Time", time(c.seconds)),
        ("Largest Crawl", format!("{} URL", c.largest)),
        ("Average Crawl Size", format!("{} URL", decimal(per(c.urls, c.crawls), 0))),
        ("Average Crawl Speed", format!("{} URL/s", decimal(per(c.urls, c.seconds), 1))),
    ];
    egui::Grid::new("usage_summary").num_columns(4).spacing([28.0, 8.0]).show(ui, |ui| {
        for pair in lines.chunks(2) {
            for (name, value) in pair {
                ui.label(RichText::new(tr(name)).color(Theme::c().text_muted));
                ui.label(RichText::new(value).strong());
            }
            ui.end_row();
        }
    });
}

/// The URLs crawled per day, month or year.
fn chart(ui: &mut Ui, period: Period, today: NaiveDate, bars: BTreeMap<i32, u64>, cumulative: bool) {
    let (first, last) = match period {
        Period::ThisMonth => (1, today.day() as i32),
        Period::ThisYear | Period::LastYear => (1, 12),
        Period::AllTime => (bars.keys().next().copied().unwrap_or(today.year()), today.year()),
    };
    let mut sum = 0;
    let values: Vec<(i32, u64)> = (first..=last)
        .map(|b| {
            let n = bars.get(&b).copied().unwrap_or(0);
            sum += n;
            (b, if cumulative { sum } else { n })
        })
        .collect();
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 180.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, 4.0, Theme::c().surface);
    let max = values.iter().map(|v| v.1).max().unwrap_or(0);
    if max == 0 {
        p.text(rect.center(), Align2::CENTER_CENTER, tr("Nothing crawled in this period"), Theme::font(Theme::FONT), Theme::c().placeholder_text);
        return;
    }
    let area = Rect::from_min_max(rect.min + vec2(12.0, 14.0), rect.max - vec2(12.0, 22.0));
    let step = area.width() / values.len() as f32;
    for (i, (bar, n)) in values.iter().enumerate() {
        let x = area.left() + step * i as f32;
        let h = area.height() * (*n as f64 / max as f64) as f32;
        let column = Rect::from_min_max(pos2(x + step * 0.15, area.bottom() - h), pos2(x + step * 0.85, area.bottom()));
        p.rect_filled(column, 2.0, Theme::accent());
        // Every label while they fit, else every fifth.
        if step >= 18.0 || bar % 5 == 0 {
            p.text(pos2(x + step / 2.0, rect.bottom() - 11.0), Align2::CENTER_CENTER, bar, Theme::font(Theme::FONT_SMALL), Theme::c().text_muted);
        }
    }
    let under = resp.hover_pos().and_then(|at| values.get(((at.x - area.left()) / step).max(0.0) as usize));
    if let Some((bar, n)) = under {
        resp.on_hover_text_at_pointer(format!("{bar}: {n} URL"));
    }
}

/// A tab's or report's name, or an issue's: its tab's and its filter's.
fn translated(name: &str) -> String {
    name.split_once(": ").map_or_else(|| tr(name), |(tab, filter)| format!("{}: {}", tr(tab), tr(filter)))
}

/// The most frequent names of one kind, with bars.
fn top(ui: &mut Ui, title: &str, counts: &BTreeMap<String, u64>) {
    const SHOWN: usize = 8;
    ui.label(RichText::new(tr(title)).strong());
    let mut list: Vec<(&String, u64)> = counts.iter().map(|(k, n)| (k, *n)).collect();
    list.sort_by_key(|(k, n)| (std::cmp::Reverse(*n), *k));
    let max = list.first().map_or(1, |l| l.1.max(1));
    if list.is_empty() {
        ui.label(RichText::new(tr("Nothing yet")).color(Theme::c().text_muted));
    }
    for (name, n) in list.into_iter().take(SHOWN) {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::hover());
        let p = ui.painter();
        let split = rect.left() + rect.width() * 0.55;
        p.with_clip_rect(Rect::from_min_max(rect.min, pos2(split - 8.0, rect.max.y))).text(
            pos2(rect.left(), rect.center().y),
            Align2::LEFT_CENTER,
            translated(name),
            Theme::font(Theme::FONT),
            Theme::c().text,
        );
        let w = (rect.right() - 50.0 - split) * (n as f64 / max as f64) as f32;
        p.rect_filled(Rect::from_min_size(pos2(split, rect.center().y - 6.0), vec2(w.max(1.0), 12.0)), 2.0, Theme::accent());
        p.text(pos2(rect.right() - 4.0, rect.center().y), Align2::RIGHT_CENTER, n, Theme::font(Theme::FONT), Theme::c().text_muted);
    }
    ui.add_space(10.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_period_adds_up_its_own_days() {
        let day = |crawls, urls| Counts { crawls, urls, largest: urls, ..Counts::default() };
        let days = Days(
            [("2025-12-31", day(1, 10)), ("2026-11-30", day(1, 50)), ("2026-12-01", day(2, 7)), ("2026-12-19", day(1, 20)), ("not a day", day(9, 9))]
                .map(|(d, c)| (d.to_string(), c))
                .into(),
        );
        let today = NaiveDate::from_ymd_opt(2026, 12, 19).expect("a day");
        let of = |p| {
            let (c, bars) = days.over(p, today);
            (c.crawls, c.urls, c.largest, bars.into_iter().collect::<Vec<_>>())
        };
        assert_eq!(of(Period::ThisMonth), (3, 27, 20, vec![(1, 7), (19, 20)]));
        assert_eq!(of(Period::ThisYear), (4, 77, 50, vec![(11, 50), (12, 27)]));
        assert_eq!(of(Period::LastYear), (1, 10, 10, vec![(12, 10)]));
        assert_eq!(of(Period::AllTime), (5, 87, 50, vec![(2025, 10), (2026, 77)]));
    }

    #[test]
    fn what_takes_the_place_of_a_crawl_starts_the_counting_anew() {
        assert!(matches!(Event::of(&Command::OpenSerp("titles.csv".into())), Some(Event::Opened)), "a file isn't crawled");
        for cmd in [Command::StartList(String::new()), Command::AskApis(String::new()), Command::AskApisSitemap(String::new())] {
            assert!(matches!(Event::of(&cmd), Some(Event::Crawl)), "{}", cmd.id());
        }
    }
}
