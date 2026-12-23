//! For the tests: draws a part of the interface without a window and clicks what a screen reader finds by its name.

use egui::{Context, Event, Modifiers, PointerButton, Pos2, RawInput, Rect, Ui, pos2, vec2};

pub(crate) struct Hand(Context);

impl Hand {
    pub(crate) fn new() -> Hand {
        let ctx = Context::default();
        ctx.enable_accesskit();
        Hand(ctx)
    }

    /// One frame of `draw`; the names on it and where they are.
    fn frame(&self, events: Vec<Event>, draw: &mut dyn FnMut(&mut Ui)) -> Vec<(String, Pos2)> {
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(800.0, 900.0));
        let mut out = self.0.run_ui(RawInput { screen_rect: Some(screen), events, ..RawInput::default() }, |ui| draw(ui));
        out.textures_delta.clear();
        let nodes = out.platform_output.accesskit_update.map(|t| t.nodes).unwrap_or_default();
        let middle = |r: egui::accesskit::Rect| pos2(((r.x0 + r.x1) / 2.0) as f32, ((r.y0 + r.y1) / 2.0) as f32);
        nodes.iter().filter_map(|(_, n)| Some((n.label().or(n.value())?.to_string(), middle(n.bounds()?)))).collect()
    }

    /// The names on the screen, once it stands still.
    pub(crate) fn names(&self, draw: &mut dyn FnMut(&mut Ui)) -> Vec<String> {
        self.frame(Vec::new(), draw);
        self.frame(Vec::new(), draw).into_iter().map(|(name, _)| name).collect()
    }

    /// Clicks the first thing of this name.
    pub(crate) fn click(&self, name: &str, draw: &mut dyn FnMut(&mut Ui)) {
        self.frame(Vec::new(), draw);
        let seen = self.frame(Vec::new(), draw);
        let at = seen.iter().find(|(n, _)| n == name).map(|(_, at)| *at);
        let at = at.unwrap_or_else(|| panic!("there is no {name} in {seen:?}"));
        self.click_at(at, draw);
    }

    pub(crate) fn click_at(&self, at: Pos2, draw: &mut dyn FnMut(&mut Ui)) {
        let button = |pressed| Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::default() };
        self.frame(vec![Event::PointerMoved(at)], draw);
        self.frame(vec![button(true)], draw);
        self.frame(vec![button(false)], draw);
    }
}
