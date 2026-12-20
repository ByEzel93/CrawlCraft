//! The Dashboard's model: widget kinds, a widget's place on the grid, layouts, the default board,
//! packing and the JSON a layout is exported as. The kinds, their settings and the default board
//! follow the modelled program (see MECHANICS.md).

use std::sync::Arc;

use crawlcraft_core::tabs::NON_INDEXABLE_REASONS;
use crawlcraft_core::{FilterId, TabId};
use crawlcraft_engine::segments::View;
use serde_json::{Value, json};

/// Rows a board can grow to.
pub const MAX_ROWS: i32 = 120;
/// Columns a board always has, however narrow the window.
pub const MIN_COLUMNS: i32 = 20;

macro_rules! choice {
    ($name:ident { $($v:ident => $l:literal),* $(,)? }) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum $name { $($v),* }
        impl $name {
            pub const ALL: &'static [$name] = &[$($name::$v),*];
            pub fn label(self) -> &'static str {
                match self { $($name::$v => $l),* }
            }
            pub fn index(self) -> usize {
                Self::ALL.iter().position(|x| *x == self).unwrap_or(0)
            }
            pub fn at(i: u64) -> Option<$name> {
                usize::try_from(i).ok().and_then(|i| Self::ALL.get(i)).copied()
            }
        }
    };
}

choice!(Summary {
    Encountered => "Total URLs Encountered",
    Crawled => "Total URLs Crawled",
    Internal => "Total Internal URLs",
    External => "Total External URLs",
    Indexable => "Total Internal Indexable URLs",
    NonIndexable => "Total Internal Non-Indexable URLs",
    BlockedInternal => "Total Internal Blocked by robots.txt",
    BlockedExternal => "Total External Blocked by robots.txt",
});

choice!(ProgressItem {
    Discovered => "URLs Discovered",
    Completed => "URLs Completed",
    Remaining => "URLs Remaining",
    Percent => "% Complete",
    Elapsed => "Elapsed Time",
    EstRemaining => "Est. Time Remaining",
});

choice!(IssueCount {
    Issues => "Issues",
    Warnings => "Warnings",
    Opportunities => "Opportunities",
    Total => "Total Issues",
});

choice!(Stats {
    Summary => "Summary",
    CrawlDepth => "Crawl Depth",
    ResponseTimes => "Response Times",
});

choice!(Reach {
    Both => "Internal & External",
    Internal => "Internal",
    External => "External",
});

choice!(AuditItem {
    CrawlName => "Crawl Name",
    StartUrl => "Start URL",
    StartDate => "Start Date",
    StartTime => "Start Time",
    Elapsed => "Elapsed",
    Rendering => "Rendering",
    UserAgent => "User-Agent",
    Apis => "APIs",
});

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// A doughnut of one tab's filters (the Response Codes tab by response class).
    Chart {
        tab: TabId,
        reach: Reach,
    },
    Counter {
        tab: TabId,
        filter: FilterId,
    },
    Percentage {
        tab: TabId,
        filter: FilterId,
        of_tab: TabId,
        of: FilterId,
    },
    Overview {
        stats: Stats,
        table: bool,
    },
    CrawlTotal(Summary),
    Progress(ProgressItem),
    IssueCount(IssueCount),
    /// Issue kinds and priorities shown (in order Issue/Warning/Opportunity, High/Medium/Low).
    IssueList {
        kinds: [bool; 3],
        priorities: [bool; 3],
        top: usize,
    },
    Audit(Vec<AuditItem>),
    Segments(View),
    NonIndexable {
        reasons: [bool; NON_INDEXABLE_REASONS.len()],
        bar: bool,
    },
}

impl Kind {
    /// The add menu, in the modelled program's order: label, a new widget, its size in cells.
    pub fn catalogue() -> Vec<(&'static str, Kind, (i32, i32))> {
        vec![
            ("Chart", Kind::Chart { tab: TabId::Internal, reach: Reach::Both }, (8, 8)),
            ("Counter", Kind::Counter { tab: TabId::Internal, filter: FilterId::All }, (5, 4)),
            ("Percentage", Kind::Percentage { tab: TabId::Internal, filter: FilterId::Html, of_tab: TabId::Internal, of: FilterId::All }, (5, 4)),
            ("Overview Tables", Kind::Overview { stats: Stats::ResponseTimes, table: false }, (8, 7)),
            ("Crawl Total", Kind::CrawlTotal(Summary::Crawled), (5, 4)),
            ("Crawl Progress", Kind::Progress(ProgressItem::Percent), (5, 4)),
            ("Issue Count", Kind::IssueCount(IssueCount::Issues), (5, 4)),
            ("Issue List", Kind::IssueList { kinds: [true; 3], priorities: [true; 3], top: 50 }, (17, 16)),
            ("Crawl Audit", Kind::Audit(AuditItem::ALL.to_vec()), (8, 7)),
            ("Segments Chart", Kind::Segments(View::Overview), (8, 8)),
            ("Non-Indexable Status", Kind::NonIndexable { reasons: [true; NON_INDEXABLE_REASONS.len()], bar: false }, (8, 8)),
        ]
    }

    fn type_id(&self) -> &'static str {
        match self {
            Kind::Chart { .. } => "chart",
            Kind::Counter { .. } => "counter",
            Kind::Percentage { .. } => "percentage",
            Kind::Overview { .. } => "overview",
            Kind::CrawlTotal(_) => "crawl_total",
            Kind::Progress(_) => "progress",
            Kind::IssueCount(_) => "issue_count",
            Kind::IssueList { .. } => "issue_list",
            Kind::Audit(_) => "audit",
            Kind::Segments(_) => "segments",
            Kind::NonIndexable { .. } => "non_indexable",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Widget {
    pub id: u64,
    pub kind: Kind,
    /// Replaces the title made from the settings when not empty.
    pub title: String,
    pub col: i32,
    pub row: i32,
    pub cols: i32,
    pub rows: i32,
    pub locked: bool,
}

impl Widget {
    pub fn overlaps(&self, col: i32, row: i32, cols: i32, rows: i32) -> bool {
        self.col < col + cols && col < self.col + self.cols && self.row < row + rows && row < self.row + self.rows
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    pub name: String,
    /// Shared, so the board can draw from a copy of the list (a cheap count bump) while a frame
    /// changes it; the list is copied only when such a change happens.
    pub widgets: Arc<Vec<Widget>>,
}

/// The board the modelled program ships with: six numbers across the top; Crawl Audit,
/// Response Times and two doughnuts at the left; the issue list at the right; crawl depth below.
pub fn default_widgets() -> Vec<Widget> {
    let w = |id: u64, kind: Kind, col: i32, row: i32, cols: i32, rows: i32| Widget { id, kind, title: String::new(), col, row, cols, rows, locked: false };
    vec![
        w(1, Kind::CrawlTotal(Summary::Crawled), 1, 0, 5, 4),
        w(2, Kind::CrawlTotal(Summary::Internal), 7, 0, 5, 4),
        w(3, Kind::CrawlTotal(Summary::External), 13, 0, 5, 4),
        w(4, Kind::IssueCount(IssueCount::Issues), 19, 0, 5, 4),
        w(5, Kind::IssueCount(IssueCount::Warnings), 25, 0, 5, 4),
        w(6, Kind::IssueCount(IssueCount::Opportunities), 31, 0, 5, 4),
        w(7, Kind::Audit(AuditItem::ALL.to_vec()), 1, 5, 8, 7),
        w(8, Kind::Overview { stats: Stats::ResponseTimes, table: false }, 10, 5, 8, 7),
        w(9, Kind::Chart { tab: TabId::Internal, reach: Reach::Both }, 1, 13, 8, 8),
        w(10, Kind::Chart { tab: TabId::ResponseCodes, reach: Reach::Both }, 10, 13, 8, 8),
        w(11, Kind::IssueList { kinds: [true; 3], priorities: [true; 3], top: 50 }, 19, 5, 17, 16),
        w(12, Kind::Overview { stats: Stats::CrawlDepth, table: false }, 1, 22, 35, 10),
    ]
}

pub fn default_layout() -> Layout {
    Layout { name: "Default".into(), widgets: Arc::new(default_widgets()) }
}

/// The first free place for a widget of this size, scanning rows then columns, keeping a one-cell
/// gap to the others (as the default board does).
pub fn free_spot(widgets: &[Widget], cols: i32, rows: i32, columns: i32) -> Option<(i32, i32)> {
    for row in 0..=(MAX_ROWS - rows) {
        for col in 0..=(columns - cols).max(0) {
            if !widgets.iter().any(|w| w.overlaps(col - 1, row - 1, cols + 2, rows + 2)) {
                return Some((col, row));
            }
        }
    }
    None
}

/// Auto Arrange: every widget again from the top left, in reading order.
pub fn arrange(widgets: &mut [Widget], columns: i32) {
    widgets.sort_by_key(|w| (w.row, w.col));
    let mut placed: Vec<Widget> = Vec::new();
    for w in widgets.iter_mut() {
        if let Some((col, row)) = free_spot(&placed, w.cols, w.rows, columns.max(w.cols)) {
            (w.col, w.row) = (col, row);
        }
        placed.push(w.clone());
    }
}

fn filter_index(tab: TabId, f: FilterId) -> usize {
    tab.filters().iter().position(|x| *x == f).unwrap_or(0)
}

fn filter_at(tab: TabId, v: &Value) -> FilterId {
    v.as_u64().and_then(|i| tab.filters().get(usize::try_from(i).ok()?).copied()).unwrap_or(FilterId::All)
}

fn bools<const N: usize>(v: &Value) -> [bool; N] {
    let mut out = [true; N];
    for (i, o) in out.iter_mut().enumerate() {
        *o = v.get(i).and_then(Value::as_bool).unwrap_or(true);
    }
    out
}

fn kind_json(k: &Kind) -> Value {
    let mut v = match k {
        Kind::Chart { tab, reach } => json!({"tab": tab.id(), "show": reach.index()}),
        Kind::Counter { tab, filter } => json!({"tab": tab.id(), "filter": filter_index(*tab, *filter)}),
        Kind::Percentage { tab, filter, of_tab, of } => {
            json!({"tab": tab.id(), "filter": filter_index(*tab, *filter), "of_tab": of_tab.id(), "of": filter_index(*of_tab, *of)})
        }
        Kind::Overview { stats, table } => json!({"overview": stats.index(), "table": table}),
        Kind::CrawlTotal(s) => json!({"item": s.index()}),
        Kind::Progress(p) => json!({"item": p.index()}),
        Kind::IssueCount(c) => json!({"item": c.index()}),
        Kind::IssueList { kinds, priorities, top } => json!({"kinds": kinds, "priorities": priorities, "top": top}),
        Kind::Audit(items) => json!({"details": items.iter().map(|i| i.index()).collect::<Vec<_>>()}),
        Kind::Segments(view) => json!({"view": view.id()}),
        Kind::NonIndexable { reasons, bar } => json!({"reasons": reasons, "bar": bar}),
    };
    if let Some(map) = v.as_object_mut() {
        map.insert("type".into(), json!(k.type_id()));
    }
    v
}

fn kind_from(v: &Value) -> Option<Kind> {
    let tab = |key: &str| v.get(key).and_then(Value::as_str).and_then(TabId::from_id).unwrap_or(TabId::Internal);
    let item = v.get("item").and_then(Value::as_u64).unwrap_or(0);
    Some(match v.get("type")?.as_str()? {
        "chart" => Kind::Chart { tab: tab("tab"), reach: v.get("show").and_then(Value::as_u64).and_then(Reach::at).unwrap_or(Reach::Both) },
        "counter" => Kind::Counter { tab: tab("tab"), filter: filter_at(tab("tab"), &v["filter"]) },
        "percentage" => {
            Kind::Percentage { tab: tab("tab"), filter: filter_at(tab("tab"), &v["filter"]), of_tab: tab("of_tab"), of: filter_at(tab("of_tab"), &v["of"]) }
        }
        "overview" => Kind::Overview {
            stats: v.get("overview").and_then(Value::as_u64).and_then(Stats::at).unwrap_or(Stats::Summary),
            table: v.get("table").and_then(Value::as_bool).unwrap_or(false),
        },
        "crawl_total" => Kind::CrawlTotal(Summary::at(item)?),
        "progress" => Kind::Progress(ProgressItem::at(item)?),
        "issue_count" => Kind::IssueCount(IssueCount::at(item)?),
        "issue_list" => Kind::IssueList {
            kinds: bools(&v["kinds"]),
            priorities: bools(&v["priorities"]),
            top: v.get("top").and_then(Value::as_u64).map_or(50, |n| usize::try_from(n).unwrap_or(50)),
        },
        "audit" => Kind::Audit(v.get("details")?.as_array()?.iter().filter_map(|i| AuditItem::at(i.as_u64()?)).collect()),
        "segments" => Kind::Segments(v.get("view").and_then(Value::as_str).and_then(View::from_id).unwrap_or_default()),
        "non_indexable" => Kind::NonIndexable { reasons: bools(&v["reasons"]), bar: v.get("bar").and_then(Value::as_bool).unwrap_or(false) },
        _ => return None,
    })
}

pub fn layout_json(l: &Layout) -> Value {
    let widgets: Vec<Value> = l
        .widgets
        .iter()
        .map(|w| json!({"widget": kind_json(&w.kind), "title": w.title, "col": w.col, "row": w.row, "cols": w.cols, "rows": w.rows, "locked": w.locked}))
        .collect();
    json!({"schema": 1, "name": l.name, "widgets": widgets})
}

/// A layout read back; widget ids are given from `next_id` on.
pub fn layout_from(v: &Value, next_id: &mut u64) -> Option<Layout> {
    let int = |w: &Value, k: &str| w.get(k).and_then(Value::as_i64).and_then(|n| i32::try_from(n).ok());
    let mut widgets = Vec::new();
    for w in v.get("widgets")?.as_array()? {
        let (col, row, cols, rows) = (int(w, "col")?, int(w, "row")?, int(w, "cols")?.max(1), int(w, "rows")?.max(1));
        *next_id += 1;
        widgets.push(Widget {
            id: *next_id,
            kind: kind_from(w.get("widget")?)?,
            title: w.get("title").and_then(Value::as_str).unwrap_or_default().to_string(),
            col: col.max(0),
            row: row.clamp(0, MAX_ROWS - rows),
            cols,
            rows,
            locked: w.get("locked").and_then(Value::as_bool).unwrap_or(false),
        });
    }
    Some(Layout { name: v.get("name")?.as_str()?.to_string(), widgets: Arc::new(widgets) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_layout_survives_export_and_import() {
        let mut l = default_layout();
        Arc::make_mut(&mut l.widgets).push(Widget {
            id: 99,
            kind: Kind::Percentage { tab: TabId::Internal, filter: FilterId::Html, of_tab: TabId::Internal, of: FilterId::All },
            title: "Share".into(),
            col: 0,
            row: 40,
            cols: 5,
            rows: 4,
            locked: true,
        });
        let mut next = 0;
        let back = layout_from(&layout_json(&l), &mut next).expect("reads back");
        let strip = |l: &Layout| l.widgets.iter().map(|w| (w.kind.clone(), w.title.clone(), w.col, w.row, w.cols, w.rows, w.locked)).collect::<Vec<_>>();
        assert_eq!(strip(&back), strip(&l));
    }

    #[test]
    fn packing_never_overlaps_and_keeps_inside_the_board() {
        let mut ws = default_widgets();
        for w in &mut ws {
            w.col = 0;
            w.row = 0;
        }
        arrange(&mut ws, 36);
        for (i, a) in ws.iter().enumerate() {
            assert!(a.col >= 0 && a.col + a.cols <= 36 && a.row + a.rows <= MAX_ROWS);
            for b in &ws[i + 1..] {
                assert!(!a.overlaps(b.col, b.row, b.cols, b.rows), "{a:?} overlaps {b:?}");
            }
        }
    }
}
