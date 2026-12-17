//! Desktop notifications (Settings › Notifications): a crawl that finishes while you're in another
//! window says so.

use crate::i18n::{tr, tr_args};

/// The app's bundle id, so macOS shows the notification as CrawlCraft's.
const BUNDLE_ID: &str = "io.github.byezel93.crawlcraft";

/// The notification for a crawl of `site` that ended with `urls` crawled; `complete` is false when
/// it was stopped before the end.
pub fn crawl_ended_text(site: &str, urls: usize, complete: bool) -> (String, String) {
    let n = urls.to_string();
    if complete {
        (tr("Crawl finished"), tr_args("{0}: {1} URLs crawled.", &[site, &n]))
    } else {
        (tr("Crawl stopped"), tr_args("{0}: {1} URLs crawled before it stopped.", &[site, &n]))
    }
}

/// Shows a notification without holding up the window; the result comes back through `done`.
pub fn send(title: String, body: String, done: impl FnOnce(Result<(), String>) + Send + 'static) {
    std::thread::spawn(move || {
        #[cfg(target_os = "macos")]
        {
            // Unbundled builds have no app to show it as; the notification then shows anyway.
            let _ = notify_rust::set_application(BUNDLE_ID);
        }
        let shown = notify_rust::Notification::new().appname("CrawlCraft").summary(&title).body(&body).show();
        done(shown.map(|_| ()).map_err(|e| e.to_string()));
    });
}
