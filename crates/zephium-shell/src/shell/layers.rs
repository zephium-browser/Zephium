//! What lies over the middle of the window, in the order it was opened. Escape
//! closes what came last, whatever it is. Something new that opens has a line
//! here, and no rule of its own.
use super::places::Panel;
use super::{Place, Shell};
use crate::model::{CardId, WorkspaceId};
use gpui::{Context, Window};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Layer {
    /// The keyboard is among the rows at the left.
    Rows,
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
    Island,
    Focus,
    Downloads,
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

/// The page, the place and the workspace somebody looks at.
pub(super) type Whereabouts = (Option<CardId>, Option<Panel>, Option<WorkspaceId>);

impl Shell {
    pub(super) fn whereabouts(&self) -> Whereabouts {
        let workspace = self.store.state.canvas.workspace.id;
        (self.place.card(), self.places.open, Some(workspace))
    }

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
            when(self.writes_aside(window, cx), Layer::Aside),
            when(writes || self.card_over(), Layer::Card),
            when(self.board.borrow().in_use.is_some(), Layer::InUse),
            when(self.page_beside(cx).is_some(), Layer::Beside),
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
            when(self.island.open, Layer::Island),
            when(self.island.focus_open, Layer::Focus),
            when(
                self.downloads_place.open && place != Some(Layer::Place(Panel::Downloads)),
                Layer::Downloads,
            ),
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
        if self.downloads_place.open && self.downloads_place.over != self.whereabouts() {
            self.downloads_place.open = false;
        }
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
        } else if !self.search.update(cx, |l, cx| l.step_back(window, cx)) {
            self.canvas.update(cx, |c, cx| {
                c.selection = Default::default();
                cx.notify();
            });
        }
    }

    /// Closes it, or takes one step out of it. True when there was one.
    fn close_layer(&mut self, layer: Layer, window: &mut Window, cx: &mut Context<Self>) -> bool {
        match layer {
            Layer::Rows => self.return_focus(window, cx),
            Layer::Aside => self.toggle_talk(window, cx),
            Layer::Card if self.card_escape(window, cx) => {}
            Layer::Card if self.card_over() => self.leave_tool(window, cx),
            Layer::Card if self.places.open.is_some() => return false,
            Layer::Card => self.return_focus(window, cx),
            Layer::InUse => self.use_here(None, window, cx),
            Layer::Beside => return self.close_beside(window, cx),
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
            Layer::Island => self.island.open = false,
            Layer::Focus => self.island.focus_open = false,
            Layer::Downloads => self.show_downloads(false, cx),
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
