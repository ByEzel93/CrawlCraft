//! Visualisations › Inlink Anchor Text Word Cloud and Body Text Word Cloud: the words the pages use
//! most, or those of the links that lead to them.

use std::time::{Duration, Instant};

use crawlcraft_core::extraction::Item;
use crawlcraft_engine::ngrams::{Count, Text};
use egui::{Sense, Ui, Vec2};

use crate::Shell;
use crate::custom_window::combo;
use crate::i18n::{tr, tr_args};
use crate::pages_dialog::spin;
use crate::picture::{Bounds, View, paint};
use crate::segments_pane::bar;
use crate::theme::Theme;
use crate::visualisations::{
    self, Kept, Open, Panel, Part, check, explain, footer, line, panel, panel_button, save_buttons, scheme_line, section, theme_colour, travel, window,
};
use crate::widgets::{Glyph, icon_button, placeholder};
use crate::word_cloud::{ANGLES, Cloud, CloudLook, FADE, SIZES, Scale, Spiral, TURNS, WORDS};

/// How long words are counted in one frame.
const FRAME: Duration = Duration::from_millis(12);

/// The texts a cloud is made of, in the order of the menu.
pub const TEXTS: [Text; 2] = [Text::Anchors, Text::Body];

pub fn title(text: Text) -> &'static str {
    match text {
        Text::Anchors => "Inlink Anchor Text Word Cloud",
        Text::Body | Text::All => "Body Text Word Cloud",
    }
}

/// What a menu entry and a file are called.
pub fn id(text: Text) -> &'static str {
    match text {
        Text::Anchors => "inlink_anchor_text_word_cloud",
        Text::Body | Text::All => "body_text_word_cloud",
    }
}

/// An open window. There may be one for each text of each page, and of all pages.
pub struct CloudWindow {
    text: Text,
    /// The one page it is about.
    page: Option<String>,
    look: CloudLook,
    /// What the kept file holds.
    saved: CloudLook,
    counting: Option<Count>,
    /// The words counted, the most used first.
    words: Option<Vec<(String, u32)>>,
    cloud: Cloud,
    /// The cloud has to be laid out again.
    stale: bool,
    view: View,
    /// The view was moved, so it doesn't follow the size of the window.
    moved: bool,
    /// The size the cloud had last.
    size: Vec2,
    panel: Open,
    failed: Option<String>,
}

impl CloudWindow {
    fn new(text: Text, page: Option<&str>) -> Self {
        let (kept, failed) = Kept::load();
        CloudWindow {
            text,
            page: page.map(String::from),
            look: kept.word_cloud.clone(),
            saved: kept.word_cloud,
            counting: None,
            words: None,
            cloud: Cloud::default(),
            stale: true,
            view: View::default(),
            moved: false,
            size: Vec2::ZERO,
            panel: None,
            failed,
        }
    }

    /// Drops what was drawn: the crawl it was about isn't shown any more.
    pub fn forget(&mut self) {
        (self.counting, self.words, self.cloud) = (None, None, Cloud::default());
    }

    fn title(&self) -> String {
        let title = tr(title(self.text));
        self.page.as_ref().map_or(title.clone(), |page| format!("{title}: {page}"))
    }

    fn begin(&mut self, shell: &mut Shell) {
        // What is shown and saved is always the count asked for last.
        self.forget();
        self.counting = Some(shell.session.words(self.text, self.page.as_deref()));
    }

    fn go_on(&mut self, shell: &Shell, ctx: &egui::Context) {
        let Some(job) = &mut self.counting else { return };
        if !shell.session.with_data(|d| job.go_on(d, Instant::now() + FRAME)) {
            return ctx.request_repaint();
        }
        let source = self.text.source();
        let found = self.counting.take().map(|job| job.found).unwrap_or_default();
        let mut words: Vec<(String, u32)> = found.into_iter().map(|(word, c)| (word, c.uses(source))).filter(|w| w.1 > 0).collect();
        words.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        (self.words, self.stale, self.moved) = (Some(words), true, false);
    }

    /// Takes over settings changed in the panel.
    fn settings_changed(&mut self, before: &CloudLook) {
        if self.look.moves_words(before) {
            (self.stale, self.moved) = (true, false);
        }
    }

    fn save_settings(&mut self) {
        if self.look != self.saved {
            let look = self.look.clone();
            self.failed = Kept::change(|kept| kept.word_cloud = look).err();
            self.saved = self.look.clone();
        }
    }
}

/// Opens the window of a text, of one page or of all shown.
pub fn open(shell: &mut Shell, text: Text, page: Option<&str>) {
    if !shell.clouds.iter().any(|w| w.text == text && w.page.as_deref() == page) {
        let mut w = CloudWindow::new(text, page);
        w.begin(shell);
        shell.clouds.push(w);
    }
}

pub fn show(shell: &mut Shell, ctx: &egui::Context) {
    for mut w in std::mem::take(&mut shell.clouds) {
        if show_one(shell, &mut w, ctx) {
            shell.clouds.push(w);
        }
    }
}

/// Draws a window; returns whether it stays open.
fn show_one(shell: &mut Shell, w: &mut CloudWindow, ctx: &egui::Context) -> bool {
    w.go_on(shell, ctx);
    let (mut open, mut again, before) = (true, false, w.look.clone());
    let name = egui::Id::unique("cloud_window").with((id(w.text), &w.page));
    window(ctx, name, w.title(), &mut open, |ui, part| match part {
        Part::Bar => again |= toolbar(w, ui),
        Part::Body => cloud(shell, w, ui),
        Part::Foot => footer(ui, &counts(w)),
    });
    let mut shown = w.panel;
    panel(ctx, name.with("panel"), &mut shown, |ui, panel| match panel {
        Panel::Settings => settings(&mut w.look, ui),
        Panel::About | Panel::Find => about(w.text, ui),
    });
    w.panel = shown;
    w.settings_changed(&before);
    if !ctx.input(|i| i.pointer.any_down()) {
        w.save_settings();
    }
    if let Some(why) = w.failed.take() {
        shell.message = Some((why, true));
    }
    if again {
        w.begin(shell);
    }
    open
}

/// Returns whether the words are to be counted again.
fn toolbar(w: &mut CloudWindow, ui: &mut Ui) -> bool {
    let mut row = bar(ui);
    let again = icon_button(&mut row, Glyph::Reset, &tr("Redraw")).clicked();
    panel_button(&mut row, &mut w.panel, Panel::About);
    let (title, name, any) = (w.title(), id(w.text), w.cloud.len() > 0);
    let saved = save_buttons(&mut row, any, name, |picture| w.cloud.saved(&title, &w.look, w.size, picture));
    panel_button(&mut row, &mut w.panel, Panel::Settings);
    if let Err(why) = saved {
        w.failed = Some(why);
    }
    again
}

fn cloud(shell: &Shell, w: &mut CloudWindow, ui: &mut Ui) {
    let rect = ui.max_rect();
    ui.painter().rect_filled(rect, 0.0, w.look.background());
    if let Some(job) = &w.counting {
        return placeholder(ui, &format!("{} {:.0}%", tr("Counting words..."), job.progress() * 100.0));
    }
    let Some(words) = &w.words else { return placeholder(ui, &tr("Press Redraw to draw the crawl's pages")) };
    if words.is_empty() {
        let kept = w.text == Text::Anchors || shell.session.with_data(|d| d.records.iter().any(|r| r.html().is_some()));
        let on = shell.session.config().extracts(Item::Html);
        let why = if kept || on { "No words found" } else { "Only available when HTML is stored. Turn it on in Configuration > Crawl > Extraction." };
        return placeholder(ui, &tr(why));
    }
    let resized = std::mem::replace(&mut w.size, rect.size()) != rect.size();
    if std::mem::take(&mut w.stale) {
        let given: Vec<(&str, u32)> = words.iter().take(w.look.words).map(|(word, n)| (word.as_str(), *n)).collect();
        w.cloud = Cloud::new(ui.painter(), &given, &w.look, rect.size());
        w.view = w.cloud.fit(rect.size());
    } else if resized && !w.moved {
        w.view = w.cloud.fit(rect.size());
    }
    let resp = ui.interact(rect, ui.scope_id().with("cloud"), Sense::click_and_drag());
    let about = format!("{}: {}", w.title(), counts(w).join(", "));
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, &about));
    let before = w.view;
    travel(&mut w.view, ui, &resp, Bounds::plane(rect.size()), false);
    w.moved |= w.view != before;
    let word = resp.hover_pos().and_then(|p| w.cloud.at((p - rect.min).to_pos2(), &w.view));
    paint(&ui.painter_at(rect), rect.min, &w.cloud.shapes(&w.view, &w.look, word));
    if let Some(word) = word {
        resp.on_hover_text_at_pointer(w.cloud.about(word));
    }
}

fn counts(w: &CloudWindow) -> Vec<String> {
    if w.cloud.len() == 0 {
        return Vec::new();
    }
    vec![tr_args("Words: {0}", &[&w.cloud.len().to_string()])]
}

fn about(text: Text, ui: &mut Ui) {
    let what = match text {
        Text::Anchors => "The words of the links that lead to the pages shown. The more often a word is used, the larger it is.",
        Text::Body | Text::All => {
            "The words in the content area of the pages shown. The more often a word is used, the larger it is. It needs pages whose HTML was stored."
        }
    };
    let rest = "Words that say little, like \"and\" and \"the\", are left out in the language of the page.";
    explain(ui, &[("", what), ("", rest), ("", "The wheel enlarges and dragging moves.")]);
}

fn settings(look: &mut CloudLook, ui: &mut Ui) {
    visualisations::settings(ui, "cloud_settings", |ui| {
        words_settings(look, ui);
        colour_settings(look, ui);
    });
    if ui.button(tr("Reset to Defaults")).clicked() {
        *look = CloudLook::default();
    }
}

fn words_settings(look: &mut CloudLook, ui: &mut Ui) {
    let d = CloudLook::default();
    section(ui, "Text", "");
    line(ui, ("Max Number of Words", "The most used are drawn."), &mut look.words, &d.words, true, |ui, v| {
        spin(ui, v, WORDS);
    });
    line(ui, ("Bold", ""), &mut look.bold, &d.bold, true, check);
    line(ui, ("Text Size", "Of the least and of the most used word. The cloud is then made to fit the window."), &mut look.sizes, &d.sizes, true, |ui, v| {
        ui.horizontal(|ui| {
            spin(ui, &mut v.0, *SIZES.start()..=v.1);
            spin(ui, &mut v.1, v.0..=*SIZES.end());
        });
    });
    line(ui, ("Size Scale", "How the uses of a word make its size."), &mut look.scale, &d.scale, true, |ui, v| {
        combo(ui, "cloud_scale", v, &Scale::ALL, Scale::label, 160.0);
    });
    line(ui, ("Number of Angles", "How many ways words are turned, evenly spread over the angles."), &mut look.angles, &d.angles, true, |ui, v| {
        spin(ui, v, ANGLES);
    });
    line(ui, ("Angles", ""), &mut look.turns, &d.turns, true, |ui, v| {
        ui.horizontal(|ui| {
            spin(ui, &mut v.0, *TURNS.start()..=v.1);
            spin(ui, &mut v.1, v.0..=*TURNS.end());
        });
    });
    line(ui, ("Spiral", "The way words go looking for room, from the middle out."), &mut look.spiral, &d.spiral, true, |ui, v| {
        combo(ui, "cloud_spiral", v, &Spiral::ALL, Spiral::label, 160.0);
    });
}

fn colour_settings(look: &mut CloudLook, ui: &mut Ui) {
    let d = CloudLook::default();
    section(ui, "Colours", "");
    line(ui, ("Colour by", ""), &mut look.many_colours, &d.many_colours, true, |ui, v| {
        combo(ui, "cloud_colours", v, &[false, true], |many| if many { "Colour Scheme" } else { "One Colour" }, 160.0);
    });
    if look.many_colours {
        scheme_line(ui, "", (&mut look.scheme, &mut look.colours), (&d.scheme, &d.colours), true);
    } else {
        theme_colour(ui, "Word Colour", &mut look.colour, Theme::accent(), true);
    }
    line(ui, ("Fade Out", "How much of its colour the least used word loses."), &mut look.fade, &d.fade, true, |ui, v| {
        spin(ui, v, FADE);
    });
    theme_colour(ui, "Background Colour", &mut look.background, Theme::c().surface, true);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_text_of_a_page_has_one_window() {
        let mut shell = Shell::default();
        for page in [None, Some("https://a.test/"), None] {
            TEXTS.iter().for_each(|t| open(&mut shell, *t, page));
        }
        assert_eq!(shell.clouds.len(), 4);
        assert!(shell.clouds.iter().any(|w| w.title().ends_with(": https://a.test/")));
    }

    #[test]
    fn a_new_count_leaves_nothing_of_the_last_to_save() {
        let mut shell = Shell::default();
        let mut w = CloudWindow::new(Text::Body, None);
        w.cloud = crate::word_cloud::tests::cloud(3, &CloudLook::default(), Vec2::splat(300.0));
        w.begin(&mut shell);
        w.go_on(&shell, &egui::Context::default());
        assert_eq!((w.words.as_ref().map(Vec::len), w.cloud.len()), (Some(0), 0));
    }

    #[test]
    fn only_settings_that_move_words_lay_them_out_again() {
        let mut w = CloudWindow::new(Text::Body, None);
        (w.look, w.stale, w.moved) = (CloudLook::default(), false, true);
        let before = w.look.clone();
        w.look.fade = 0.1;
        w.settings_changed(&before);
        assert_eq!((w.stale, w.moved), (false, true));
        w.look.words = 3;
        w.settings_changed(&before);
        assert_eq!((w.stale, w.moved), (true, false));
    }
}
