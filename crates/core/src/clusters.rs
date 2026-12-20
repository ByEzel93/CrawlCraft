//! The Content Cluster Diagram: pages as points on a plane, near each other when they are alike in
//! meaning, in groups. From the numbers an AI prompt gave for each page (see [`crate::embeddings`]).

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use serde::{Deserialize, Serialize};

use crate::embeddings::{self, dot};
use crate::page::PageRecord;

/// Which pages are drawn when there are more than the most allowed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Sampling {
    #[default]
    First,
    Reservoir,
    Representative,
    LowRelevance,
}

impl Sampling {
    pub const ALL: [Sampling; 4] = [Sampling::First, Sampling::Reservoir, Sampling::Representative, Sampling::LowRelevance];

    pub fn label(self) -> &'static str {
        match self {
            Sampling::First => "First-n",
            Sampling::Reservoir => "Reservoir",
            Sampling::Representative => "Most Representative",
            Sampling::LowRelevance => "Low Relevance",
        }
    }
}

/// How pages are put into groups.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Grouping {
    #[default]
    KMeans,
    XMeans,
    Segments,
}

impl Grouping {
    pub const ALL: [Grouping; 3] = [Grouping::KMeans, Grouping::XMeans, Grouping::Segments];

    pub fn label(self) -> &'static str {
        match self {
            Grouping::KMeans => "K-Means",
            Grouping::XMeans => "X-Means",
            Grouping::Segments => "Segments",
        }
    }
}

/// What the points are worked out from.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ClusterSettings {
    pub sampling: Sampling,
    /// The most pages drawn, [`MOST_RANGE`].
    pub most: usize,
    pub indexable_only: bool,
    /// Brings the numbers down to `pca_dimensions` before t-SNE does the rest.
    pub pca: bool,
    pub pca_dimensions: usize,
    pub perplexity: f64,
    pub learning_rate: f64,
    pub iterations: usize,
    pub grouping: Grouping,
    /// How many groups K-Means makes.
    pub groups: usize,
    /// Groups by the numbers themselves, not by the places on the plane.
    pub group_first: bool,
}

pub const MOST_RANGE: std::ops::RangeInclusive<usize> = 500..=10_000;
pub const PCA_RANGE: std::ops::RangeInclusive<usize> = 2..=1000;
pub const PERPLEXITY_RANGE: std::ops::RangeInclusive<f64> = 5.0..=50.0;
pub const LEARNING_RANGE: std::ops::RangeInclusive<f64> = 10.0..=1000.0;
pub const ITERATION_RANGE: std::ops::RangeInclusive<usize> = 100..=2000;
pub const GROUP_RANGE: std::ops::RangeInclusive<usize> = 2..=20;

impl Default for ClusterSettings {
    fn default() -> Self {
        ClusterSettings {
            sampling: Sampling::First,
            most: 1000,
            indexable_only: false,
            pca: false,
            pca_dimensions: 50,
            perplexity: 20.0,
            learning_rate: 200.0,
            iterations: 1000,
            grouping: Grouping::KMeans,
            groups: 5,
            group_first: true,
        }
    }
}

impl ClusterSettings {
    /// The settings with every number inside its range, whatever a file held.
    pub fn in_range(mut self) -> Self {
        fn fit<T: PartialOrd + Copy>(v: &mut T, range: &std::ops::RangeInclusive<T>) {
            if !range.contains(v) {
                *v = if *v > *range.end() { *range.end() } else { *range.start() };
            }
        }
        fit(&mut self.most, &MOST_RANGE);
        fit(&mut self.pca_dimensions, &PCA_RANGE);
        fit(&mut self.perplexity, &PERPLEXITY_RANGE);
        fit(&mut self.learning_rate, &LEARNING_RANGE);
        fit(&mut self.iterations, &ITERATION_RANGE);
        fit(&mut self.groups, &GROUP_RANGE);
        self
    }
}

/// A page on the plane.
#[derive(Clone, Debug, PartialEq)]
pub struct Point {
    pub address: String,
    pub x: f64,
    pub y: f64,
    /// Its group from 0. By segments, 0 is for pages in none and the others follow the settings' order.
    pub group: usize,
}

/// Why there is nothing to draw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Halt {
    Stopped,
    /// No page has numbers from the prompt.
    Empty,
    /// The pages' numbers aren't all as many.
    Mixed,
}

/// What is being worked on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Sampling,
    Grouping,
    Pca,
    Tsne,
}

/// How far the work is, and the way to stop it.
#[derive(Debug, Default)]
pub struct Progress {
    pub stop: AtomicBool,
    step: AtomicUsize,
    percent: AtomicUsize,
}

impl Progress {
    /// The step under way and how much of it is done, of 100.
    pub fn now(&self) -> (Step, usize) {
        let step = match self.step.load(Ordering::Relaxed) {
            0 => Step::Sampling,
            1 => Step::Grouping,
            2 => Step::Pca,
            _ => Step::Tsne,
        };
        (step, self.percent.load(Ordering::Relaxed))
    }

    fn at(&self, step: Step, done: usize, of: usize) -> Result<(), Halt> {
        self.step.store(step as usize, Ordering::Relaxed);
        self.percent.store(done * 100 / of.max(1), Ordering::Relaxed);
        if self.stop.load(Ordering::Relaxed) { Err(Halt::Stopped) } else { Ok(()) }
    }
}

/// Puts the pages `keep` lets through on the plane. `segment_of` says which group a page is in by
/// segments. The same pages and settings always give the same picture.
pub fn plot(
    records: &[PageRecord],
    prompt: &str,
    c: &ClusterSettings,
    keep: impl Fn(&PageRecord) -> bool,
    segment_of: impl Fn(&str) -> usize,
    progress: &Progress,
) -> Result<Vec<Point>, Halt> {
    let c = c.in_range();
    let mut chance = Chance(0x9E37_79B9_7F4A_7C15);
    progress.at(Step::Sampling, 0, 1)?;
    let pages = embeddings::pages(records, prompt, c.indexable_only, false, keep);
    let pages = sample(pages, &c, &mut chance)?;
    let wide = pages.first().ok_or(Halt::Empty)?.numbers.len();
    if pages.iter().any(|p| p.numbers.len() != wide) {
        return Err(Halt::Mixed);
    }
    let mut data = Grid { wide, cells: pages.iter().flat_map(|p| p.numbers.iter().copied()).collect() };
    let mut group = |data: &Grid| match c.grouping {
        Grouping::Segments => Ok(pages.iter().map(|p| segment_of(&p.record.address)).collect()),
        Grouping::KMeans => k_means(data, c.groups, ROUNDS, &mut chance, progress).map(|g| g.largest_first()),
        Grouping::XMeans => x_means(data, &mut chance, progress).map(|g| g.largest_first()),
    };
    let early: Option<Vec<usize>> = if c.group_first { Some(group(&data)?) } else { None };
    if c.pca {
        data = pca(data, c.pca_dimensions, progress)?;
    }
    if data.wide != 2 {
        data = t_sne(&data, &c, progress)?;
    }
    let groups = match early {
        Some(groups) => groups,
        None => group(&data)?,
    };
    let place = |row: &[f32]| (f64::from(row.first().copied().unwrap_or_default()), f64::from(row.get(1).copied().unwrap_or_default()));
    let points = pages.iter().zip(data.rows()).zip(groups);
    Ok(points
        .map(|((page, row), group)| {
            let (x, y) = place(row);
            Point { address: page.record.address.clone(), x, y, group }
        })
        .collect())
}

/// At most as many pages as the settings allow, chosen their way.
fn sample<'a>(mut pages: Vec<embeddings::Page<'a>>, c: &ClusterSettings, chance: &mut Chance) -> Result<Vec<embeddings::Page<'a>>, Halt> {
    match c.sampling {
        Sampling::First => {}
        Sampling::Reservoir => return Ok(reservoir(pages, c.most, chance)),
        Sampling::Representative | Sampling::LowRelevance => {
            if pages.is_empty() {
                return Err(Halt::Empty);
            }
            let centre = embeddings::average(&pages).ok_or(Halt::Mixed)?;
            pages.sort_by_cached_key(|p| {
                let score = (p.score_to(&centre) * 1e12) as i64;
                if c.sampling == Sampling::Representative { -score } else { score }
            });
        }
    }
    pages.truncate(c.most);
    Ok(pages)
}

/// Fills a list, then lets later pages in in place of earlier ones: the less alike a page is to its
/// group and the smaller the group, the sooner. The first ten pages each start a group.
fn reservoir<'a>(pages: Vec<embeddings::Page<'a>>, most: usize, chance: &mut Chance) -> Vec<embeddings::Page<'a>> {
    const GROUPS: usize = 10;
    let nearest = |page: &embeddings::Page<'a>, kept: &[embeddings::Page<'a>]| {
        let scores = kept.iter().take(GROUPS).enumerate().map(|(i, k)| (i, page.quick_score(k)));
        scores.max_by(|a, b| a.1.total_cmp(&b.1)).unwrap_or((0, 0.0))
    };
    let mut starts: Vec<embeddings::Page<'a>> = Vec::new();
    let mut kept: Vec<(usize, embeddings::Page<'a>)> = Vec::new();
    let mut sizes = [0usize; GROUPS];
    for page in pages {
        let (group, score) = if starts.len() < GROUPS {
            starts.push(embeddings::Page::new(page.record, page.numbers));
            (starts.len() - 1, 1.0)
        } else {
            nearest(&page, &starts)
        };
        if kept.len() < most {
            if let Some(n) = sizes.get_mut(group) {
                *n += 1;
            }
            kept.push((group, page));
            continue;
        }
        let share = sizes.get(group).copied().unwrap_or_default() as f64 / most as f64;
        if chance.unit() < (1.0 - f64::from(score)) * (1.0 - share) {
            // Any of its group, not always the first: then later pages would only replace each other.
            let own: Vec<usize> = kept.iter().enumerate().filter(|k| k.1.0 == group).map(|k| k.0).collect();
            let at = own.get(chance.below(own.len())).copied().unwrap_or_else(|| chance.below(kept.len()));
            if let Some(place) = kept.get_mut(at) {
                if let Some(n) = sizes.get_mut(place.0) {
                    *n -= 1;
                }
                if let Some(n) = sizes.get_mut(group) {
                    *n += 1;
                }
                *place = (group, page);
            }
        }
    }
    kept.into_iter().map(|k| k.1).collect()
}

/// Numbers that look random but are the same every time (SplitMix64).
struct Chance(u64);

impl Chance {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// From 0 up to but not 1.
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }

    fn below(&mut self, n: usize) -> usize {
        ((self.unit() * n as f64) as usize).min(n.saturating_sub(1))
    }

    /// From the normal distribution around 0 with a deviation of 1.
    fn normal(&mut self) -> f64 {
        (-2.0 * (1.0 - self.unit()).ln()).sqrt() * (std::f64::consts::TAU * self.unit()).cos()
    }
}

/// Rows of numbers, all as many.
#[derive(Clone, Debug)]
struct Grid {
    wide: usize,
    cells: Vec<f32>,
}

impl Grid {
    fn blank(rows: usize, wide: usize) -> Grid {
        Grid { wide, cells: vec![0.0; rows * wide] }
    }

    fn rows(&self) -> std::slice::ChunksExact<'_, f32> {
        self.cells.chunks_exact(self.wide.max(1))
    }

    fn len(&self) -> usize {
        self.cells.len() / self.wide.max(1)
    }

    fn row(&self, i: usize) -> &[f32] {
        self.cells.get(i * self.wide..(i + 1) * self.wide).unwrap_or_default()
    }

    /// Writes every row with `work`, on all but one processor when a row costs `cost` steps.
    fn fill(&mut self, cost: usize, work: impl Fn(usize, &mut [f32]) + Sync) {
        let (n, wide) = (self.len(), self.wide.max(1));
        let each = n.div_ceil(threads(n, cost));
        std::thread::scope(|s| {
            for (part, cells) in self.cells.chunks_mut((each * wide).max(1)).enumerate() {
                let work = &work;
                let mut run = move || cells.chunks_mut(wide).enumerate().for_each(|(i, row)| work(part * each + i, row));
                if each >= n {
                    run();
                } else {
                    s.spawn(run);
                }
            }
        });
    }
}

/// How many threads are worth starting for `n` pieces of work of `cost` steps each.
fn threads(n: usize, cost: usize) -> usize {
    const WORTH: usize = 100_000;
    let most = std::thread::available_parallelism().map_or(1, |n| n.get().saturating_sub(1)).max(1);
    (n.saturating_mul(cost) / WORTH).clamp(1, most).min(n.max(1))
}

/// The square of the distance between two rows.
fn gap(a: &[f32], b: &[f32]) -> f32 {
    const WIDE: usize = 32;
    let (a, a_rest) = a.as_chunks::<WIDE>();
    let (b, b_rest) = b.as_chunks::<WIDE>();
    let mut sums = [0.0f32; WIDE];
    for (x, y) in a.iter().zip(b) {
        for ((s, x), y) in sums.iter_mut().zip(x).zip(y) {
            *s += (x - y) * (x - y);
        }
    }
    sums.iter().sum::<f32>() + a_rest.iter().zip(b_rest).map(|(x, y)| (x - y) * (x - y)).sum::<f32>()
}

/// The most rounds K-Means takes.
const ROUNDS: usize = 100;
/// K-Means is done once a round makes the groups tighter by less than this.
const SETTLED: f64 = 1e-4;

/// Rows in groups around their centres.
struct Groups {
    centres: Grid,
    of: Vec<usize>,
    /// The sum of the squared distances to the centres.
    error: f64,
}

impl Groups {
    /// Each row's nearest centre.
    fn assign(data: &Grid, centres: Grid) -> Groups {
        let mut found = Grid::blank(data.len(), 2);
        found.fill(centres.cells.len(), |i, out| {
            let row = data.row(i);
            let near = centres.rows().enumerate().map(|(c, centre)| (c, gap(row, centre))).min_by(|a, b| a.1.total_cmp(&b.1));
            let (c, far) = near.unwrap_or((0, 0.0));
            out.copy_from_slice(&[c as f32, far]);
        });
        let pair = |r: &[f32]| (r.first().copied().unwrap_or_default() as usize, f64::from(r.get(1).copied().unwrap_or_default()));
        let error = found.rows().map(|r| pair(r).1).sum();
        Groups { centres, of: found.rows().map(|r| pair(r).0).collect(), error }
    }

    /// The middle of each group's rows. An empty group stays where it is.
    fn middles(&self, data: &Grid) -> Grid {
        let wide = data.wide.max(1);
        let mut sums = vec![0.0f64; self.centres.cells.len()];
        let mut counts = vec![0usize; self.centres.len()];
        for (row, &g) in data.rows().zip(&self.of) {
            if let (Some(sum), Some(n)) = (sums.get_mut(g * wide..(g + 1) * wide), counts.get_mut(g)) {
                *n += 1;
                sum.iter_mut().zip(row).for_each(|(s, x)| *s += f64::from(*x));
            }
        }
        let mut out = self.centres.clone();
        for ((centre, sum), &n) in out.cells.chunks_mut(wide).zip(sums.chunks(wide)).zip(&counts) {
            if n > 0 {
                centre.iter_mut().zip(sum).for_each(|(c, s)| *c = (s / n as f64) as f32);
            }
        }
        out
    }

    /// Moves the centres to the middles until that changes next to nothing.
    fn settle(mut self, data: &Grid, rounds: usize, progress: &Progress) -> Result<Groups, Halt> {
        for _ in 0..rounds {
            stopped(progress)?;
            let next = Groups::assign(data, self.middles(data));
            let better = self.error - next.error;
            self = next;
            if better <= SETTLED {
                break;
            }
        }
        Ok(self)
    }

    fn sizes(&self) -> Vec<usize> {
        let mut sizes = vec![0; self.centres.len()];
        for &g in &self.of {
            if let Some(n) = sizes.get_mut(g) {
                *n += 1;
            }
        }
        sizes
    }

    /// Each row's group, numbered from the largest; the empty ones have no number.
    fn largest_first(&self) -> Vec<usize> {
        let sizes = self.sizes();
        let mut order: Vec<usize> = (0..sizes.len()).collect();
        order.sort_by_key(|&g| std::cmp::Reverse(sizes.get(g).copied()));
        let mut place = vec![0; sizes.len()];
        for (i, g) in order.into_iter().enumerate() {
            if let Some(p) = place.get_mut(g) {
                *p = i;
            }
        }
        self.of.iter().map(|&g| place.get(g).copied().unwrap_or_default()).collect()
    }
}

fn stopped(progress: &Progress) -> Result<(), Halt> {
    if progress.stop.load(Ordering::Relaxed) { Err(Halt::Stopped) } else { Ok(()) }
}

/// `k` groups. The first centres are rows far from each other (k-means++).
fn k_means(data: &Grid, k: usize, rounds: usize, chance: &mut Chance, progress: &Progress) -> Result<Groups, Halt> {
    progress.at(Step::Grouping, 0, 1)?;
    let mut centres = Grid { wide: data.wide, cells: data.row(chance.below(data.len())).to_vec() };
    let mut far: Vec<f64> = vec![f64::INFINITY; data.len()];
    while centres.len() < k {
        let last = centres.row(centres.len() - 1);
        far.iter_mut().zip(data.rows()).for_each(|(f, row)| *f = f.min(f64::from(gap(row, last))));
        let mut cut = chance.unit() * far.iter().sum::<f64>();
        let next = far.iter().position(|f| {
            cut -= f;
            cut < 0.0
        });
        let row = data.row(next.unwrap_or_else(|| data.len() - 1)).to_vec();
        centres.cells.extend(row);
    }
    Groups::assign(data, centres).settle(data, rounds, progress)
}

/// As many groups as the rows fall into, up to fifty: a group is split in two for as long as that
/// describes its rows better by the Bayesian information criterion (Pelleg and Moore, 2000).
fn x_means(data: &Grid, chance: &mut Chance, progress: &Progress) -> Result<Groups, Halt> {
    const MOST: usize = 50;
    /// A smaller group isn't split.
    const SMALLEST: usize = 25;
    progress.at(Step::Grouping, 0, 1)?;
    let wide = data.wide.max(1);
    let one = Groups { centres: Grid::blank(1, data.wide), of: vec![0; data.len()], error: 0.0 };
    let mut groups = Groups::assign(data, one.middles(data));
    while groups.centres.len() < MOST {
        let sizes = groups.sizes();
        // Each group's gain from a split, and the two centres it would have.
        let mut splits: Vec<(f64, usize, Grid)> = Vec::new();
        for (g, &size) in sizes.iter().enumerate().filter(|s| *s.1 >= SMALLEST) {
            let own = data.rows().zip(&groups.of).filter(|r| *r.1 == g).flat_map(|r| r.0.iter().copied()).collect();
            let own = Grid { wide: data.wide, cells: own };
            let error: f64 = own.rows().map(|r| f64::from(gap(r, groups.centres.row(g)))).sum();
            let halves = k_means(&own, 2, ROUNDS, chance, progress)?;
            let gain = criterion(&halves.sizes(), size, wide, halves.error) - criterion(&[size], size, wide, error);
            if gain.is_finite() && gain > 0.0 {
                splits.push((gain, g, halves.centres));
            }
        }
        splits.sort_by(|a, b| b.0.total_cmp(&a.0));
        splits.truncate(MOST - groups.centres.len());
        if splits.is_empty() {
            break;
        }
        let whole = |g: &usize| !splits.iter().any(|s| s.1 == *g);
        let mut centres: Vec<f32> = (0..sizes.len()).filter(whole).flat_map(|g| groups.centres.row(g).to_vec()).collect();
        centres.extend(splits.iter().flat_map(|s| s.2.cells.iter().copied()));
        groups = Groups::assign(data, Grid { wide: data.wide, cells: centres }).settle(data, ROUNDS, progress)?;
    }
    Ok(groups)
}

/// The Bayesian information criterion of `n` rows in groups of these sizes, `error` from their centres.
fn criterion(sizes: &[usize], n: usize, wide: usize, error: f64) -> f64 {
    let (k, n, wide) = (sizes.len() as f64, n as f64, wide as f64);
    let spread = error / (n - k);
    let likely = |&size: &usize| {
        let size = size as f64;
        let shape = -size * std::f64::consts::TAU.ln() - size * wide * spread.ln() - (size - k);
        shape / 2.0 + size * size.ln() - size * n.ln()
    };
    sizes.iter().map(likely).sum::<f64>() - 0.5 * k * (wide + 1.0) * n.ln()
}

/// The rows along the directions they differ most in (principal component analysis), as many as
/// `keep`. Found by multiplying a guess by the rows over and over, which turns it towards them.
fn pca(mut data: Grid, keep: usize, progress: &Progress) -> Result<Grid, Halt> {
    const TURNS: usize = 60;
    /// Directions tried besides those kept; with them the kept ones settle sooner.
    const SPARE: usize = 8;
    progress.at(Step::Pca, 0, TURNS)?;
    let (n, wide) = (data.len(), data.wide);
    let middle = Groups { centres: Grid::blank(1, wide), of: vec![0; n], error: 0.0 }.middles(&data);
    data.cells.chunks_mut(wide.max(1)).for_each(|row| row.iter_mut().zip(&middle.cells).for_each(|(x, m)| *x -= m));
    // There are no more directions than rows or numbers, and turning the rows keeps their distances.
    if keep > 2 && keep >= n.min(wide) {
        return Ok(data);
    }
    let tried = (keep + SPARE).min(wide).max(keep);
    let mut chance = Chance(1);
    let mut ways = Grid { wide, cells: (0..tried * wide).map(|_| chance.normal() as f32).collect() };
    let mut along = Grid::blank(tried, n);
    let mut spread = 0.0f64;
    for turn in 0..TURNS {
        progress.at(Step::Pca, turn, TURNS)?;
        upright(&mut ways);
        along.fill(n * wide, |w, out| out.iter_mut().zip(data.rows()).for_each(|(o, row)| *o = dot(row, ways.row(w))));
        let now: f64 = along.rows().take(keep).map(|r| f64::from(dot(r, r))).sum();
        if now - spread <= now * 1e-6 {
            break;
        }
        spread = now;
        if turn + 1 < TURNS {
            ways.fill(n * wide, |w, out| {
                out.fill(0.0);
                for (row, &by) in data.rows().zip(along.row(w)) {
                    out.iter_mut().zip(row).for_each(|(o, x)| *o += x * by);
                }
            });
        }
    }
    let mut out = Grid::blank(n, keep);
    out.fill(keep, |i, row| row.iter_mut().zip(along.rows()).for_each(|(o, a)| *o = a.get(i).copied().unwrap_or_default()));
    Ok(out)
}

/// Makes the rows one long and at right angles to each other, the first unturned (Gram-Schmidt).
fn upright(ways: &mut Grid) {
    let wide = ways.wide.max(1);
    for i in 0..ways.len() {
        let (done, rest) = ways.cells.split_at_mut(i * wide);
        let Some(row) = rest.get_mut(..wide) else { return };
        // Twice, as rounding leaves a little the first time.
        for _ in 0..2 {
            for other in done.chunks(wide) {
                let shared = dot(row, other);
                row.iter_mut().zip(other).for_each(|(x, o)| *x -= shared * o);
            }
        }
        let long = dot(row, row).sqrt();
        row.iter_mut().for_each(|x| *x = if long > 1e-12 { *x / long } else { 0.0 });
    }
}

/// Puts the rows on a plane so that near rows stay near (t-SNE, van der Maaten and Hinton, 2008).
fn t_sne(data: &Grid, c: &ClusterSettings, progress: &Progress) -> Result<Grid, Halt> {
    /// For this many rounds near rows pull this much harder, which lets groups form.
    const EARLY: usize = 250;
    const HARDER: f32 = 12.0;
    let n = data.len();
    progress.at(Step::Tsne, 0, c.iterations)?;
    let near = nearness(data, c.perplexity, progress)?;
    let mut chance = Chance(2);
    let mut place = || -> Vec<f32> { (0..n).map(|_| (chance.normal() * 1e-4) as f32).collect() };
    let (mut xs, mut ys) = (place(), place());
    // Each point's speed and how fast it may change, on both axes.
    let mut motion = vec![[(0.0f32, 1.0f32); 2]; n];
    let mut pulls = Grid::blank(n, 5);
    for round in 0..c.iterations {
        progress.at(Step::Tsne, round, c.iterations)?;
        let (harder, keep) = if round < EARLY { (HARDER, 0.5) } else { (1.0, 0.8) };
        pulls.fill(n, |i, out| {
            if let (Some(&x), Some(&y)) = (xs.get(i), ys.get(i)) {
                out.copy_from_slice(&pull(near.row(i), &xs, &ys, (x, y)));
            }
        });
        let total: f64 = pulls.rows().filter_map(|p| p.last()).map(|t| f64::from(*t)).sum();
        // A page alone has none.
        let total = (total as f32).max(f32::MIN_POSITIVE);
        for ((p, m), (x, y)) in pulls.rows().zip(&mut motion).zip(xs.iter_mut().zip(ys.iter_mut())) {
            let &[ax, ay, rx, ry, _] = p else { continue };
            for ((speed, gain), (at, (a, r))) in m.iter_mut().zip([(x, (ax, rx)), (y, (ay, ry))]) {
                let slope = 4.0 * (harder * a - r / total);
                *gain = if (slope > 0.0) == (*speed > 0.0) { *gain * 0.8 } else { *gain + 0.2 }.max(0.01);
                *speed = keep * *speed - c.learning_rate as f32 * *gain * slope;
                *at += *speed;
            }
        }
        for axis in [&mut xs, &mut ys] {
            let middle = axis.iter().sum::<f32>() / n.max(1) as f32;
            axis.iter_mut().for_each(|v| *v -= middle);
        }
    }
    Ok(Grid { wide: 2, cells: xs.into_iter().zip(ys).flat_map(|(x, y)| [x, y]).collect() })
}

/// How a point is pulled to those `near` it and pushed from all, on both axes, and the sum of its
/// nearness on the plane.
fn pull(near: &[f32], xs: &[f32], ys: &[f32], (x, y): (f32, f32)) -> [f32; 5] {
    const WIDE: usize = 16;
    let mut sums = [[0.0f32; WIDE]; 5];
    let mut add = |near: &[f32], xs: &[f32], ys: &[f32]| {
        let [ax, ay, rx, ry, t] = &mut sums;
        let into = ax.iter_mut().zip(ay).zip(rx).zip(ry).zip(t);
        for (((((ax, ay), rx), ry), t), ((p, ox), oy)) in into.zip(near.iter().zip(xs).zip(ys)) {
            let (dx, dy) = (x - ox, y - oy);
            let close = 1.0 / (1.0 + dx * dx + dy * dy);
            let (a, r) = (p * close, close * close);
            *ax += a * dx;
            *ay += a * dy;
            *rx += r * dx;
            *ry += r * dy;
            *t += close;
        }
    };
    let ((n, n_rest), (x_all, x_rest), (y_all, y_rest)) = (near.as_chunks::<WIDE>(), xs.as_chunks::<WIDE>(), ys.as_chunks::<WIDE>());
    for ((n, xs), ys) in n.iter().zip(x_all).zip(y_all) {
        add(n, xs, ys);
    }
    add(n_rest, x_rest, y_rest);
    let mut out = sums.map(|s| s.iter().sum::<f32>());
    // The point itself was counted, as near as can be.
    if let Some(t) = out.last_mut() {
        *t -= 1.0;
    }
    out
}

/// How near every two rows are, all adding up to 1. Around each row the reach is set so that about
/// `perplexity` others count as near.
fn nearness(data: &Grid, perplexity: f64, progress: &Progress) -> Result<Grid, Halt> {
    let n = data.len();
    let wanted = perplexity.min((n.saturating_sub(1)).max(1) as f64).ln();
    let mut out = Grid::blank(n, n);
    out.fill(n * (data.wide + 50), |i, row| {
        if progress.stop.load(Ordering::Relaxed) {
            return;
        }
        let own = data.row(i);
        row.iter_mut().zip(data.rows()).for_each(|(o, other)| *o = gap(own, other));
        reach(i, row, wanted);
    });
    stopped(progress)?;
    // As near one way as the other.
    let share = 1.0 / (2.0 * n.max(1) as f32);
    for i in 0..n {
        let (head, tail) = out.cells.split_at_mut((i + 1) * n);
        let Some(row) = head.get_mut(i * n..) else { break };
        for (j, other) in tail.chunks_mut(n).enumerate() {
            if let (Some(a), Some(b)) = (row.get_mut(i + 1 + j), other.get_mut(i)) {
                let both = ((*a + *b) * share).max(1e-12);
                (*a, *b) = (both, both);
            }
        }
    }
    Ok(out)
}

/// Turns row `i`'s distances into nearness, adding up to 1, with an entropy of `wanted`.
fn reach(i: usize, row: &mut [f32], wanted: f64) {
    const TRIES: usize = 50;
    const CLOSE: f64 = 1e-3;
    let least = row.iter().enumerate().filter(|r| r.0 != i).map(|r| *r.1).fold(f32::INFINITY, f32::min);
    let others = || row.iter().enumerate().filter(|r| r.0 != i).map(|r| f64::from(*r.1 - least));
    let (mut tight, mut low, mut high) = (1.0f64, 0.0f64, f64::INFINITY);
    let mut sum = 0.0;
    for _ in 0..TRIES {
        let weighed = others().map(|far| (far, (-far * tight).exp())).fold((0.0, 0.0), |(s, f), (far, w)| (s + w, f + far * w));
        sum = weighed.0;
        let entropy = sum.ln() + tight * weighed.1 / sum;
        if (entropy - wanted).abs() < CLOSE {
            break;
        }
        if entropy > wanted {
            low = tight;
            tight = if high.is_finite() { (tight + high) / 2.0 } else { tight * 2.0 };
        } else {
            high = tight;
            tight = (tight + low) / 2.0;
        }
    }
    for (j, x) in row.iter_mut().enumerate() {
        *x = if j == i || sum <= 0.0 { 0.0 } else { ((-f64::from(*x - least) * tight).exp() / sum) as f32 };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::Answer;

    /// `each` pages about each of `about` subjects, whose numbers lie close together.
    fn site(about: usize, each: usize, wide: usize) -> Vec<PageRecord> {
        let mut chance = Chance(7);
        let subjects: Vec<Vec<f64>> = (0..about).map(|_| (0..wide).map(|_| chance.normal()).collect()).collect();
        let pages = (0..about * each).map(|i| {
            let numbers = subjects[i % about].iter().map(|x| (x + chance.normal() * 0.05) as f32).collect();
            let mut r = PageRecord { address: format!("https://a.example/{}/{i}", i % about), ..Default::default() };
            r.ai.insert("Meaning".into(), Answer::Embedding(numbers));
            r
        });
        pages.collect()
    }

    fn draw(records: &[PageRecord], c: ClusterSettings) -> Result<Vec<Point>, Halt> {
        plot(records, "Meaning", &c, |_| true, |_| 0, &Progress::default())
    }

    fn subject(p: &Point) -> &str {
        p.address.split('/').nth(3).unwrap()
    }

    /// Whether two pages share a group just when they share a subject.
    fn grouped_by_subject(points: &[Point]) -> bool {
        points.iter().all(|a| points.iter().all(|b| (a.group == b.group) == (subject(a) == subject(b))))
    }

    /// Whether every page's nearest neighbour on the plane is about the same.
    fn near_their_own(points: &[Point]) -> bool {
        points.iter().all(|a| {
            let others = points.iter().filter(|b| b.address != a.address);
            let far = |b: &Point| (a.x - b.x).powi(2) + (a.y - b.y).powi(2);
            others.min_by(|b, c| far(b).total_cmp(&far(c))).is_some_and(|b| subject(a) == subject(b))
        })
    }

    #[test]
    fn pages_about_the_same_come_together() {
        let records = site(4, 40, 64);
        let c = ClusterSettings { groups: 4, ..Default::default() };
        for c in [c, ClusterSettings { pca: true, ..c }, ClusterSettings { pca: true, pca_dimensions: 2, ..c }, ClusterSettings { group_first: false, ..c }] {
            let points = draw(&records, c).unwrap();
            assert_eq!(points.len(), 160);
            assert!(near_their_own(&points), "{c:?}");
            assert!(grouped_by_subject(&points), "{c:?}");
        }
    }

    #[test]
    fn x_means_finds_how_many_groups_there_are() {
        for about in [1, 3, 6] {
            let points = draw(&site(about, 40, 32), ClusterSettings { grouping: Grouping::XMeans, ..Default::default() }).unwrap();
            assert!(grouped_by_subject(&points), "{about} subjects");
        }
    }

    #[test]
    fn the_picture_is_the_same_every_time() {
        let records = site(3, 10, 16);
        assert_eq!(draw(&records, ClusterSettings::default()), draw(&records, ClusterSettings::default()));
    }

    #[test]
    fn a_few_pages_or_equal_ones_still_get_places() {
        for n in 1..12 {
            for pca in [None, Some(2), Some(50)] {
                let c = ClusterSettings { pca: pca.is_some(), pca_dimensions: pca.unwrap_or(50), ..Default::default() };
                let mut records = site(1, n, 16);
                let points = draw(&records, c).unwrap();
                assert!(points.len() == n && points.iter().all(|p| p.x.is_finite() && p.y.is_finite()), "{n} pages, {pca:?}");
                let same = records[0].ai.clone();
                records.iter_mut().for_each(|r| r.ai = same.clone());
                let points = draw(&records, c).unwrap();
                assert!(points.iter().all(|p| p.x.is_finite() && p.y.is_finite()), "{n} equal pages, {pca:?}");
            }
        }
    }

    #[test]
    fn says_why_there_is_nothing_to_draw() {
        assert_eq!(draw(&[], ClusterSettings::default()), Err(Halt::Empty));
        let mut records = site(1, 5, 16);
        records[3].ai.insert("Meaning".into(), Answer::Embedding(vec![1.0; 8]));
        for sampling in Sampling::ALL {
            assert_eq!(draw(&records, ClusterSettings { sampling, ..Default::default() }), Err(Halt::Mixed));
        }
        let stopped = Progress::default();
        stopped.stop.store(true, Ordering::Relaxed);
        assert_eq!(plot(&records, "Meaning", &ClusterSettings::default(), |_| true, |_| 0, &stopped), Err(Halt::Stopped));
    }

    #[test]
    fn samples_the_way_chosen() {
        // 300 pages about each of two subjects, and then 20 about a third.
        let mut records = site(2, 300, 16);
        let odd = site(3, 20, 16).into_iter().filter(|r| r.address.contains("/2/"));
        records.extend(odd.map(|r| PageRecord { address: r.address.replace("/2/", "/odd/"), ..r }));
        let chosen = |sampling| {
            let c = ClusterSettings { sampling, most: 500, grouping: Grouping::Segments, iterations: 100, ..Default::default() };
            let points = draw(&records, c).unwrap();
            assert_eq!(points.len(), 500);
            points.iter().filter(|p| subject(p) == "odd").count()
        };
        assert_eq!(chosen(Sampling::First), 0);
        assert!(chosen(Sampling::Reservoir) >= 3, "pages unlike the others get in");
        assert_eq!(chosen(Sampling::Representative), 0);
        assert_eq!(chosen(Sampling::LowRelevance), 20);
    }

    #[test]
    fn pages_go_by_their_segments() {
        let c = ClusterSettings { grouping: Grouping::Segments, ..Default::default() };
        let points = plot(&site(3, 5, 8), "Meaning", &c, |_| true, |url| usize::from(url.contains("/1/")), &Progress::default()).unwrap();
        assert!(points.iter().all(|p| p.group == usize::from(subject(p) == "1")));
    }

    #[test]
    fn numbers_out_of_range_are_brought_back() {
        let c = ClusterSettings { most: 0, pca_dimensions: 1, perplexity: f64::NAN, learning_rate: 1e9, iterations: 0, groups: 99, ..Default::default() };
        let c = c.in_range();
        assert_eq!((c.most, c.pca_dimensions, c.perplexity, c.learning_rate, c.iterations, c.groups), (500, 2, 5.0, 1000.0, 100, 20));
    }
}
