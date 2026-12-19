//! The picture of the row selected in the Image Details tab, fetched when it's selected.

use std::sync::mpsc::{Receiver, TryRecvError, channel};

use egui::{ColorImage, TextureHandle, Ui};

use crate::Shell;
use crate::i18n::{tr, tr_args};
use crate::widgets::{self, placeholder};

pub struct State {
    /// The table's share of the width.
    pub share: f32,
    /// The address shown, and how far it is.
    shown: Option<(String, Progress)>,
}

enum Progress {
    Loading(Receiver<Result<ColorImage, String>>),
    Ready(TextureHandle),
    Failed(String),
}

impl Default for State {
    fn default() -> Self {
        State { share: 0.67, shown: None }
    }
}

/// Shows the picture at the one address among `targets`.
pub fn show(shell: &mut Shell, ui: &mut Ui, mut targets: Vec<String>) {
    targets.sort();
    targets.dedup();
    let url = match targets.as_slice() {
        [] => return placeholder(ui, &tr("No picture selected")),
        [one] => one,
        _ => return placeholder(ui, &tr("Several pictures selected")),
    };
    if shell.picture.shown.as_ref().is_none_or(|(u, _)| u != url) {
        shell.picture.shown = Some((url.clone(), Progress::Loading(load(shell, ui.ctx(), url.clone()))));
    }
    let Some((_, progress)) = &mut shell.picture.shown else { return };
    if let Progress::Loading(from) = progress {
        match from.try_recv() {
            Ok(Ok(image)) => *progress = Progress::Ready(ui.ctx().load_texture("picture", image, egui::TextureOptions::LINEAR)),
            Ok(Err(why)) => *progress = Progress::Failed(why),
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => *progress = Progress::Failed(CANT_READ.into()),
        }
    }
    match progress {
        Progress::Loading(_) => placeholder(ui, &tr("Loading...")),
        Progress::Failed(why) => placeholder(ui, &format!("{}\n{}", tr("The picture can't be shown"), tr_args("Reason: {0}", &[&tr(why)]))),
        Progress::Ready(texture) => {
            let size = texture.resolution();
            widgets::fitted(ui, texture).on_hover_text(format!("{} × {}", size[0], size[1]));
        }
    }
}

const CANT_READ: &str = "it's in a format that can't be read";

fn load(shell: &Shell, ctx: &egui::Context, url: String) -> Receiver<Result<ColorImage, String>> {
    let (to, from) = channel();
    let (config, ctx) = (shell.session.config(), ctx.clone());
    let most = ctx.input(|i| i.max_texture_side);
    std::thread::spawn(move || {
        let image = crawlcraft_engine::download::file(&url, &config).and_then(|file| widgets::decode(&file, most).ok_or_else(|| CANT_READ.into()));
        let _ = to.send(image);
        ctx.request_repaint();
    });
    from
}
