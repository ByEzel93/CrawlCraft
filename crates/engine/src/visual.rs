//! The page the visual extractor picks from: a browser without a window shows it, and what it draws comes back as
//! pictures. Nothing is written into the page, so what is extracted is the page's own.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::time::{Duration, Instant};

use base64::Engine as _;
use crawlcraft_core::custom::{ExtractBy, Extractor};
use crawlcraft_core::json::Field as _;
use crawlcraft_core::picked::{Picked, split_attribute};
use crawlcraft_core::{CrawlConfig, urls};
use serde_json::json;

use crate::cdp::{Page, Stay};
use crate::render::{self, Renderer};

/// How big the page is drawn: its width and height, and how many dots a point has.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Size {
    pub width: u32,
    pub height: u32,
    pub scale: f32,
}

enum Ask {
    Open(String, Arc<AtomicBool>),
    /// A click at a point of the picture; `follow` opens the link there.
    Click {
        x: f32,
        y: f32,
        follow: bool,
    },
    Scroll {
        x: f32,
        y: f32,
        by: [f32; 2],
    },
    Mark(Extractor),
    Size(Size),
}

/// What the page has to say.
#[derive(Debug)]
pub enum News {
    /// An address is being opened: the one asked for, or a link that was followed.
    Loading(String),
    Failed(String),
    /// It is there: its address and its HTML after its scripts ran.
    Rendered {
        url: String,
        html: String,
    },
    /// Its HTML as the server sends it.
    Source(Result<String, String>),
    /// What it looks like now (a JPEG file), and where the elements the extractor finds are: left, top, width, height.
    Picture {
        jpeg: Vec<u8>,
        marks: Vec<[f32; 4]>,
    },
    Picked(Picked),
}

/// A page open for picking. The browser closes when this is dropped.
#[derive(Debug)]
pub struct Viewer {
    asks: Sender<Ask>,
    news: Receiver<News>,
    /// Ends the waits of the page being opened.
    cancel: Arc<AtomicBool>,
}

impl Viewer {
    /// `wake` is called when there is news.
    pub fn new(config: CrawlConfig, size: Size, wake: impl Fn() + Send + Sync + 'static) -> Viewer {
        let (asks, asked) = channel();
        let (tell, news) = channel();
        let out = Out { tell, wake: Arc::new(wake) };
        std::thread::spawn(move || run(&config, size, &asked, &out));
        Viewer { asks, news, cancel: Arc::default() }
    }

    /// Opens an address, in place of the one that is open or on its way.
    pub fn open(&mut self, url: &str) {
        self.cancel.store(true, Ordering::Relaxed);
        self.cancel = Arc::default();
        self.ask(Ask::Open(url.into(), self.cancel.clone()));
    }

    pub fn click(&self, x: f32, y: f32, follow: bool) {
        self.ask(Ask::Click { x, y, follow });
    }

    pub fn scroll(&self, x: f32, y: f32, by: [f32; 2]) {
        self.ask(Ask::Scroll { x, y, by });
    }

    /// Marks what `extractor` finds.
    pub fn mark(&self, extractor: &Extractor) {
        self.ask(Ask::Mark(extractor.clone()));
    }

    pub fn resize(&self, size: Size) {
        self.ask(Ask::Size(size));
    }

    pub fn news(&self) -> Option<News> {
        self.news.try_recv().ok()
    }

    fn ask(&self, ask: Ask) {
        // It only fails when the thread ended, which it said why.
        let _ = self.asks.send(ask);
    }
}

impl Drop for Viewer {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

#[derive(Clone)]
struct Out {
    tell: Sender<News>,
    wake: Arc<dyn Fn() + Send + Sync>,
}

impl Out {
    fn say(&self, news: News) {
        let _ = self.tell.send(news);
        (self.wake)();
    }
}

/// How long after something happened the page is drawn again: at once, and when what it set off has settled.
const LOOKS: [Duration; 4] = [Duration::ZERO, Duration::from_millis(150), Duration::from_millis(500), Duration::from_millis(1500)];

/// How long the page is let run between two looks at what is asked.
const SLICE: Duration = Duration::from_millis(15);

fn run(config: &CrawlConfig, mut size: Size, asked: &Receiver<Ask>, out: &Out) {
    let mut browser: Option<Renderer> = None;
    let mut tab: Option<Page<'static>> = None;
    let mut cancel = Arc::<AtomicBool>::default();
    let mut marked = Extractor::default();
    let mut looks: Vec<Instant> = Vec::new();
    let mut last = (Vec::new(), Vec::new());
    loop {
        let first = match &mut tab {
            // Nothing goes on until something is asked.
            None => match asked.recv() {
                Ok(a) => Some(a),
                Err(_) => return,
            },
            Some(t) => {
                // A link that was refused doesn't end the page's waits.
                if let Some(s) = &mut t.stay {
                    s.sent_to = None;
                }
                // The page's own requests wait for an answer, which reading its events gives.
                t.take_events(SLICE);
                match asked.try_recv() {
                    Ok(a) => Some(a),
                    Err(TryRecvError::Empty) => None,
                    Err(TryRecvError::Disconnected) => return,
                }
            }
        };
        let (mut open, mut scroll, mut changed) = (None, None::<([f32; 2], [f32; 2])>, first.is_some());
        for ask in first.into_iter().chain(asked.try_iter()) {
            match ask {
                Ask::Open(url, c) => {
                    open = Some(url);
                    cancel = c;
                }
                Ask::Mark(e) => marked = e,
                Ask::Size(s) => {
                    size = s;
                    if let Some(t) = &mut tab {
                        let _ = draw_at(t, size);
                    }
                }
                Ask::Scroll { x, y, by } => {
                    // Many small steps at once are one long one.
                    let sum = scroll.map_or([0.0; 2], |(_, s)| s);
                    scroll = Some(([x, y], [sum[0] + by[0], sum[1] + by[1]]));
                }
                Ask::Click { x, y, follow } => match tab.as_mut().map(|t| pick(t, x, y)) {
                    Some(Ok(at)) => match at.link.filter(|_| follow) {
                        Some(link) => open = Some(link),
                        None if at.chain.0.is_empty() => {}
                        None => {
                            out.say(News::Picked(at.chain));
                            // The page hears of the click too, so a notice in the way can be closed.
                            if let Some(t) = &mut tab {
                                let _ = click(t, x, y);
                            }
                        }
                    },
                    Some(Err(e)) => out.say(News::Failed(e)),
                    None => {}
                },
            }
        }
        if let (Some(([x, y], [dx, dy])), Some(t)) = (scroll, &mut tab) {
            let _ = t.call("Input.dispatchMouseEvent", json!({ "type": "mouseWheel", "x": x, "y": y, "deltaX": dx, "deltaY": dy }));
        }
        if let Some(url) = open {
            tab = None;
            last = Default::default();
            out.say(News::Loading(url.clone()));
            let mut loaded = load(&mut browser, &url, config, size, &cancel);
            for _ in 0..MOST_HOPS {
                let Ok(Load::SentTo(to)) = &loaded else { break };
                loaded = load(&mut browser, to, config, size, &cancel);
            }
            changed = false;
            match loaded {
                _ if cancel.load(Ordering::Relaxed) => {}
                Err(e) => out.say(News::Failed(e)),
                Ok(Load::SentTo(_)) => out.say(News::Failed("The page leads on to others without end".into())),
                Ok(Load::There(t, at, html)) => {
                    changed = true;
                    tab = Some(*t);
                    out.say(News::Rendered { url: at.clone(), html });
                    let (config, out) = (config.clone(), out.clone());
                    std::thread::spawn(move || out.say(News::Source(source(&at, &config))));
                }
            }
        }
        let now = Instant::now();
        if changed {
            looks = LOOKS.iter().map(|d| now + *d).collect();
        }
        let due = looks.len();
        looks.retain(|at| *at > now);
        if looks.len() < due
            && let Some(t) = &mut tab
            && let Ok(picture) = look(t, &marked)
            && picture != last
        {
            last.clone_from(&picture);
            out.say(News::Picture { jpeg: picture.0, marks: picture.1 });
        }
    }
}

enum Load {
    /// The tab, the address it came to and the page's HTML.
    There(Box<Page<'static>>, String, String),
    /// The page's scripts lead to another one.
    SentTo(String),
}

/// How often pages may lead on to another before it is given up.
const MOST_HOPS: usize = 5;

/// Opens `url` in a tab of its own.
fn load(browser: &mut Option<Renderer>, url: &str, config: &CrawlConfig, size: Size, cancel: &Arc<AtomicBool>) -> Result<Load, String> {
    let url = urls::parse_start(url).ok_or("Enter a valid http(s) URL")?;
    let browser = match browser {
        Some(b) => b,
        None => browser.insert(Renderer::launch(config)?),
    };
    let mut tab: Page<'static> = browser.browser.new_page(render::render_timeout(config))?;
    tab.stop_on(cancel.clone());
    // The page may not lead the tab away; where it wants to go while it loads is opened instead.
    tab.stay = Some(Stay::default());
    render::introduce(&mut tab, config, &[], None)?;
    draw_at(&mut tab, size)?;
    tab.call("Page.enable", json!({}))?;
    tab.call("Page.addScriptToEvaluateOnNewDocument", json!({ "source": STAY }))?;
    render::visit(&mut tab, url.as_str(), config)?;
    if let Some(to) = tab.stay.as_mut().and_then(|s| s.sent_to.take()) {
        return Ok(Load::SentTo(to));
    }
    let kind = render::string(&mut tab, "document.contentType")?;
    if !kind.contains("html") {
        return Err("This isn't an HTML page".into());
    }
    let html = render::page_html(&mut tab, &config.render)?;
    let at = render::string(&mut tab, "location.href")?;
    Ok(Load::There(Box::new(tab), at, html))
}

fn source(url: &str, config: &CrawlConfig) -> Result<String, String> {
    let (_, f) = crate::download::follow(&crate::fetch::agent(config)?, url, config)?;
    Ok(crate::charset::decode_answer(&f.headers, &f.body))
}

fn draw_at(tab: &mut Page, s: Size) -> Result<(), String> {
    let at = json!({ "width": s.width.max(1), "height": s.height.max(1), "deviceScaleFactor": f64::from(s.scale), "mobile": false });
    tab.call("Emulation.setDeviceMetricsOverride", at).map(|_| ())
}

fn look(tab: &mut Page, marked: &Extractor) -> Result<(Vec<u8>, Vec<[f32; 4]>), String> {
    let shot = tab.call("Page.captureScreenshot", json!({ "format": "jpeg", "quality": 85, "fromSurface": true }))?;
    let jpeg = base64::engine::general_purpose::STANDARD.decode(shot.field("data").as_str().unwrap_or_default()).map_err(|e| e.to_string())?;
    let path = match marked.by {
        ExtractBy::XPath => split_attribute(&marked.expr).0,
        ExtractBy::Css => &marked.expr,
        ExtractBy::Regex => "",
    };
    if path.trim().is_empty() {
        return Ok((jpeg, Vec::new()));
    }
    let found = tab.evaluate(&format!("({MARKS})({}, {})", marked.by == ExtractBy::XPath, json!(path)));
    // A path still being typed finds nothing.
    Ok((jpeg, found.ok().and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default()))
}

#[derive(serde::Deserialize)]
struct At {
    link: Option<String>,
    chain: Picked,
}

fn pick(tab: &mut Page, x: f32, y: f32) -> Result<At, String> {
    let found = tab.evaluate(&format!("({PICK})({x}, {y})"))?;
    serde_json::from_value(found).map_err(|e| e.to_string())
}

fn click(tab: &mut Page, x: f32, y: f32) -> Result<(), String> {
    for kind in ["mousePressed", "mouseReleased"] {
        tab.call("Input.dispatchMouseEvent", json!({ "type": kind, "x": x, "y": y, "button": "left", "clickCount": 1 }))?;
    }
    Ok(())
}

/// Keeps a click from leading away or opening something that waits for an answer.
const STAY: &str = "addEventListener('click', e => { if (e.composedPath().some(n => n.localName === 'a')) e.preventDefault() }, true);
addEventListener('submit', e => e.preventDefault(), true);
window.open = () => null; window.alert = () => {}; window.confirm = () => false; window.prompt = () => null;";

/// The element at a point with those it's in, outermost first, and the link it's in.
const PICK: &str = "(x, y) => {
  const el = document.elementFromPoint(x, y), chain = [];
  for (let e = el; e; e = e.parentElement) {
    const same = e.parentElement ? [...e.parentElement.children].filter(s => s.tagName === e.tagName) : [e];
    chain.unshift({ tag: e.localName.toLowerCase(), attrs: [...e.attributes].map(a => [a.name, a.value]),
      same: same.map(s => s.getAttribute('class') || ''), nth: same.indexOf(e) });
  }
  const link = el && el.closest('a[href]');
  return { link: link && /^https?:/.test(link.href) ? link.href : null, chain };
}";

/// Where the elements a path finds are, those in view.
const MARKS: &str = "(xpath, path) => {
  let found = [];
  if (xpath) {
    const all = document.evaluate(path, document, null, XPathResult.ORDERED_NODE_SNAPSHOT_TYPE, null);
    for (let i = 0; i < all.snapshotLength; i++) found.push(all.snapshotItem(i));
  } else found = [...document.querySelectorAll(path)];
  const out = [];
  for (const e of found) {
    if (!e.getBoundingClientRect) continue;
    const r = e.getBoundingClientRect();
    if (r.width > 0 && r.height > 0 && r.bottom > 0 && r.right > 0 && r.top < innerHeight && r.left < innerWidth) out.push([r.left, r.top, r.width, r.height]);
    if (out.length === 500) break;
  }
  return out;
}";
