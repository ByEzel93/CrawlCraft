//! Numbers one of Google's services gives for the whole site at once, rather than page by page.
//! They are asked for as the crawl starts, and written on the pages as these come.

use std::sync::{Arc, Mutex};

use chrono::NaiveDate;
use crawlcraft_core::analytics::PageNumbers;
use crawlcraft_core::google::{Known, Matching, Numbers, Period};
use crawlcraft_core::search_console::SearchNumbers;

use crate::requests::{self, Api};
use crate::session::{CrawlData, Session, Shared, lock};

pub(crate) trait SiteNumbers: Numbers {
    /// Where a crawl keeps them.
    fn known(d: &mut CrawlData) -> &mut Arc<Known<Self>>;
}

impl SiteNumbers for PageNumbers {
    fn known(d: &mut CrawlData) -> &mut Arc<Known<PageNumbers>> {
        &mut d.visits
    }
}

impl SiteNumbers for SearchNumbers {
    fn known(d: &mut CrawlData) -> &mut Arc<Known<SearchNumbers>> {
        &mut d.searches
    }
}

impl CrawlData {
    /// Takes an answer's rows about the whole site, or about the page `only`. Returns the addresses
    /// that are new.
    fn learn<N: SiteNumbers>(&mut self, rows: Vec<(String, N)>, only: Option<&str>) -> Vec<String> {
        let known = Arc::make_mut(N::known(self));
        known.read = true;
        let new = known.take(rows);
        let known = Arc::clone(N::known(self));
        match only {
            Some(page) => self.change(page, |r| known.show(r)),
            None => {
                Arc::make_mut(&mut self.records).iter_mut().for_each(|r| known.show(r));
                self.generation += 1;
            }
        }
        new
    }

    /// Makes room for new numbers, of `pages` or of the whole site.
    fn unlearn<N: SiteNumbers>(&mut self, matching: &Matching, pages: &[String]) {
        let known = Arc::make_mut(N::known(self));
        if pages.is_empty() || known.is_empty() {
            let read = known.read;
            *known = Known::new(matching);
            known.read = read;
        } else {
            pages.iter().for_each(|p| known.forget(p));
        }
    }
}

/// A service asked for the whole site's numbers.
pub(crate) trait SiteApi: Api {
    type Numbers: SiteNumbers;
    /// The first questions about one page or the whole site.
    fn questions(&self, only: Option<&String>) -> Vec<Self::Job>;
    fn matching(&self) -> &Matching;
    fn period(&self) -> &Period;
    /// The crawl still takes new addresses.
    fn crawling(&self) -> bool;
    /// Said when there is no page to ask about.
    const NO_PAGES: &str;

    /// The days to ask about today.
    fn days(&self) -> Result<(NaiveDate, NaiveDate), &'static str> {
        self.period().days(chrono::Local::now().date_naive())
    }

    /// Writes an answer's rows down, and crawls the new addresses if the settings say so.
    fn take(&self, s: &mut Shared, rows: Vec<(String, Self::Numbers)>, only: Option<&str>) {
        let new = s.data.learn(rows, only);
        if self.crawling() && self.matching().crawl_new {
            s.crawl_known(&new);
        }
    }
}

/// Asks next to a crawl. One that goes on keeps the numbers it has.
pub(crate) fn join_crawl<A: SiteApi>(shared: &Arc<Mutex<Shared>>, api: A) {
    {
        let mut s = lock(shared);
        if A::Numbers::known(&mut s.data).read {
            return;
        }
        s.data.unlearn::<A::Numbers>(api.matching(), &[]);
        let questions = api.questions(None);
        api.queue(&mut s).round(questions);
    }
    requests::man(shared, api);
}

impl Session {
    /// Asks again about the pages in `urls`, or the whole site. Returns how many requests that takes.
    pub(crate) fn request_numbers<A: SiteApi>(&mut self, api: A, urls: &[String]) -> Result<usize, String> {
        api.ready()?;
        api.days()?;
        let n = {
            let mut s = self.lock();
            if s.data.records.is_empty() {
                return Err(A::NO_PAGES.into());
            }
            s.take_settings()?;
            s.data.unlearn::<A::Numbers>(api.matching(), urls);
            let questions: Vec<A::Job> = if urls.is_empty() { api.questions(None) } else { urls.iter().flat_map(|u| api.questions(Some(u))).collect() };
            let n = questions.len();
            api.queue(&mut s).round(questions);
            s.reopen();
            n
        };
        requests::man(&self.shared, api);
        Ok(n)
    }
}
