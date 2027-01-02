//! What lies over the middle of the window, in the order it was opened. Escape
//! closes what came last, whatever it is. Something new that opens has a line
//! here, and no rule of its own.
use super::places::Panel;
use super::{Place, Shell};
use gpui::{Context, Window};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Layer {
    /// The keyboard is among the rows at the left.
    Rows,
    /// All of the canvas, every subject as a cover.
    Whole,
    /// The keyboard is in the agent's card at the right.
    Aside,
    /// A tool in the card that writes, or the card out over the page.
    Card,
    /// A page used where it lies on the canvas.
    InUse,
    /// A page that was opened beside its search.
    Beside,
    /// The steps of a search, or one of them by itself.
    Steps,
    Reading,
    Find,
    /// A coding agent that is spoken to, begun or seen whole on the canvas.
    Session,
    Place(Panel),
    Field,
    Models,
    Capsule,
    Focus,
    Switcher,
    Flow,
    Question(u64),
    Outside(u64),
    Start,
    /// A page has the whole screen.
    Screen,
    Renaming,
    Dragging,
    Watch,
    Account,
    Hiding,
    Store,
    Extension,
}

impl Shell {
    /// What came at the same moment stands in the order written here.
    fn open_layers(&self, window: &Window, cx: &Context<Self>) -> Vec<Layer> {
        let asked = self.asked_page();
        let question = self.asking.iter().find(|a| Some(a.card) == asked);
        let writes = self.card_writes(window, cx) && !self.shows_home();
        let reads = self.open_page_id().is_some() && self.front.tools.reading.is_some();
        let is_free = self.place == Place::Canvas && self.places.open.is_none();
        let steps = is_free && self.search.read(cx).has_steps();
        let place = self.places.open.map(Layer::Place);
        let question = question.map(|a| Layer::Question(a.id));
        let outside = self.outside.front().map(|(id, _)| Layer::Outside(*id));
        let when = |open: bool, layer| open.then_some(layer);
        [
            when(self.side.focus.is_focused(window), Layer::Rows),
            when(is_free && self.whole.read(cx).is_open(), Layer::Whole),
            when(self.writes_aside(window, cx), Layer::Aside),
            when(writes || self.card_over(), Layer::Card),
            when(self.board.borrow().in_use.is_some(), Layer::InUse),
            when(self.has_wall(cx), Layer::Beside),
            when(steps, Layer::Steps),
            when(reads, Layer::Reading),
            when(self.front.find.is_some(), Layer::Find),
            when(
                self.place == Place::Canvas && self.session_open(window, cx),
                Layer::Session,
            ),
            place,
            when(
                self.field.open || self.field.focused(window, cx),
                Layer::Field,
            ),
            when(self.choosing(window, cx), Layer::Models),
            when(self.capsule.open, Layer::Capsule),
            when(self.capsule.focus_open, Layer::Focus),
            when(self.switcher.is_some(), Layer::Switcher),
            when(self.flow_leaves(), Layer::Flow),
            question,
            outside,
            when(self.starting(), Layer::Start),
            when(self.has_screen(), Layer::Screen),
            when(self.side.renaming.is_some(), Layer::Renaming),
            when(
                self.side.dragging() || cx.has_active_drag(),
                Layer::Dragging,
            ),
            when(self.plans_watch(), Layer::Watch),
            when(self.signs_in(), Layer::Account),
            when(self.hiding.is_some(), Layer::Hiding),
            when(self.store_asks(), Layer::Store),
            when(self.services.consent.is_some(), Layer::Extension),
        ]
        .into_iter()
        .flatten()
        .collect()
    }

    /// Learns what opened and what went. Called whenever the window is drawn.
    pub(super) fn follow_layers(&mut self, window: &Window, cx: &Context<Self>) {
        let mut open = self.open_layers(window, cx);
        self.layers.retain(|layer| open.contains(layer));
        open.retain(|layer| !self.layers.contains(layer));
        self.layers.append(&mut open);
    }

    pub(super) fn escape(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.follow_layers(window, cx);
        if self.drop_fresh_note(window, cx) {
            return cx.notify();
        }
        for layer in self.layers.clone().into_iter().rev() {
            if self.close_layer(layer, window, cx) {
                return cx.notify();
            }
        }
        if self.place != Place::Canvas {
            self.go_back(window, cx);
        } else if self.writes_note(window, cx) {
            // Its card stays chosen: the next one lets go of that.
            self.focus_canvas(window, cx);
            cx.notify();
        } else if !self.search.update(cx, |l, cx| l.step_back(window, cx)) {
            self.canvas.update(cx, |c, cx| {
                c.selection = Default::default();
                cx.notify();
            });
        }
    }

    /// Somebody writes in a note on the canvas.
    pub(super) fn writes_note(&self, window: &Window, cx: &gpui::App) -> bool {
        let mut notes = self.notes.values();
        notes.any(|(note, _)| note.read(cx).is_written(window, cx))
    }

    /// Out of a page that is used where it stands. One that was just opened
    /// from a search leads back to what was found.
    fn leave_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let page = self.board.borrow().in_use;
        self.use_here(None, window, cx);
        let opened = self.connected.map.opened.take();
        let card = opened
            .filter(|_| opened == page)
            .and_then(|id| self.card(id));
        if let Some((search, _)) = card.and_then(|card| self.found_by(card)) {
            self.go_to_search(search, cx);
        }
    }

    /// Closes it, or takes one step out of it. True when there was one.
    fn close_layer(&mut self, layer: Layer, window: &mut Window, cx: &mut Context<Self>) -> bool {
        match layer {
            Layer::Rows => self.return_focus(window, cx),
            Layer::Whole => self.leave_covers(None, cx),
            Layer::Aside => self.toggle_talk(window, cx),
            Layer::Card if self.card_escape(window, cx) => {}
            Layer::Card if self.card_over() => self.leave_tool(window, cx),
            Layer::Card if self.places.open.is_some() => return false,
            Layer::Card => self.return_focus(window, cx),
            Layer::InUse => self.leave_page(window, cx),
            Layer::Beside => return self.close_beside(cx),
            Layer::Steps => {
                return self
                    .search
                    .update(cx, |l, cx| l.end_alone(cx) || l.leave_steps(cx));
            }
            Layer::Reading => return self.end_reading(cx),
            Layer::Find => return self.end_find(window, cx),
            Layer::Session => return self.session_escape(window, cx),
            Layer::Place(_) => self.places_escape(window, cx),
            Layer::Field => self.field_escape(window, cx),
            Layer::Models => self.close_models(window, cx),
            Layer::Capsule => self.capsule.open = false,
            Layer::Focus => self.capsule.focus_open = false,
            Layer::Switcher => self.switcher = None,
            Layer::Flow => return self.flow_escape(cx),
            Layer::Question(_) => return self.dismiss_question(cx),
            Layer::Outside(id) => self.answer_outside(id, false, cx),
            Layer::Start => return self.start_escape(window, cx),
            Layer::Screen => return self.leave_screen(cx),
            Layer::Renaming => self.side.renaming = None,
            Layer::Dragging => {
                return self.cancel_side_drag(cx) || cx.stop_active_drag(window);
            }
            Layer::Watch => return self.close_watch(window, cx),
            Layer::Account => return self.cancel_account(window, cx),
            Layer::Hiding => self.end_hiding(false, cx),
            Layer::Store => return self.store_key("escape", cx),
            Layer::Extension => return self.extension_key("escape", cx),
        }
        true
    }
}
