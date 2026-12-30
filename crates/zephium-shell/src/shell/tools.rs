//! The line of tools at the left edge and the card beside it, which shows
//! what is in the chosen one. Kept open it stands beside the page; hidden it
//! comes out over the page while the pointer is there.
//!
//! A tool gets into the card with a place in [`Tool::in_card`] and its
//! content in [`Shell::card_of`]. Until then its button opens it whole.

mod near;
mod pull;
#[cfg(test)]
mod tests;

use std::time::Instant;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    canvas, div, px, AnyElement, Bounds, Context, DispatchPhase, InteractiveElement, IntoElement,
    MouseExitEvent, MouseMoveEvent, ParentElement, Pixels, Point, Render, Size,
    StatefulInteractiveElement as _, Styled, Window,
};
use zephium_core::preferences::{Preference, PreferenceValue};
use zephium_host::contract::SettingChange;
use zephium_ui::material::Sheet;
use zephium_ui::movement::{pointer_when, Opening};
use zephium_ui::parts::ground::Layout;
use zephium_ui::parts::tools::{self as kit, ToolButton};
use zephium_ui::parts::{menus_open, Avatar, Body, Button, Ground, Menu, Opens, Place, Slip};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{radius, size, space};

use super::places::{bell::Bell, settings::Group, Panel};
use super::side::drag_area;
use super::{Chrome, Shell};
use crate::model as m;
use near::{Near, Turn, Zone};

/// Something the line of tools opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::shell) enum Tool {
    Home,
    Tasks,
    Notes,
    Time,
    History,
    Bookmarks,
    Downloads,
    Extensions,
    Passwords,
}

impl Tool {
    /// Always in the line.
    const FIRST: [Self; 4] = [Self::Home, Self::Tasks, Self::Notes, Self::Time];
    /// Behind "More", and in the line once pinned.
    const MORE: [Self; 5] = [
        Self::History,
        Self::Downloads,
        Self::Bookmarks,
        Self::Extensions,
        Self::Passwords,
    ];

    /// Whether it has something to show in the card.
    fn in_card(self) -> bool {
        matches!(
            self,
            Self::Home | Self::Tasks | Self::Notes | Self::Time | Self::Extensions
        )
    }

    /// Whether its list goes on standing in the card while the rest of it is
    /// whole in the middle.
    fn lists(self) -> bool {
        matches!(self, Self::Tasks | Self::Notes | Self::Time)
    }

    /// The tool of the card that a place belongs to.
    pub(in crate::shell) fn of(panel: Panel) -> Option<Self> {
        let mut first = Self::FIRST.into_iter();
        first.find(|tool| tool.whole() == Some(panel))
    }

    fn name(self) -> &'static str {
        match self {
            Self::Home => "Home",
            Self::Tasks => "Tasks",
            Self::Notes => "Notes",
            Self::Time => "Time",
            Self::History => "History",
            Self::Bookmarks => "Bookmarks",
            Self::Downloads => "Downloads",
            Self::Extensions => "Extensions",
            Self::Passwords => "Passwords",
        }
    }

    fn sign(self) -> Sign {
        match self {
            Self::Home => Sign::HomeFull,
            Self::Tasks => Sign::TasksFull,
            Self::Notes => Sign::NotesFull,
            Self::Time => Sign::TimeFull,
            Self::History => Sign::HistoryFull,
            Self::Bookmarks => Sign::BookmarksFull,
            Self::Downloads => Sign::DownloadsFull,
            Self::Extensions => Sign::ExtensionsFull,
            Self::Passwords => Sign::PasswordsFull,
        }
    }

    fn command(self) -> &'static str {
        match self {
            Self::Tasks => "tool.tasks",
            Self::Notes => "tool.notes",
            Self::Time => "tool.time",
            Self::History => "tool.history",
            Self::Bookmarks => "tool.bookmarks",
            Self::Downloads => "tool.downloads",
            Self::Home | Self::Extensions | Self::Passwords => "",
        }
    }

    /// The word it is remembered by.
    fn word(self) -> &'static str {
        match self {
            Self::History => "history",
            Self::Bookmarks => "bookmarks",
            Self::Downloads => "downloads",
            Self::Extensions => "extensions",
            Self::Passwords => "passwords",
            _ => "",
        }
    }

    /// The part of the settings that is its place.
    fn settings(self) -> Option<Group> {
        match self {
            Self::Passwords => Some(Group::Passwords),
            _ => None,
        }
    }

    /// What of it can stand whole in the middle of the window.
    pub(in crate::shell) fn whole(self) -> Option<Panel> {
        Some(match self {
            Self::Home | Self::Passwords => return None,
            Self::Tasks => Panel::Tasks,
            Self::Notes => Panel::Notes,
            Self::Time => Panel::Time,
            Self::History => Panel::History,
            Self::Bookmarks => Panel::Bookmarks,
            Self::Downloads => Panel::Downloads,
            Self::Extensions => Panel::Extensions,
        })
    }
}

/// How a tool is drawn before its things are connected.
#[cfg(test)]
pub(in crate::shell) type Drawing =
    fn(&Shell, Pixels, &mut Window, &mut Context<Shell>) -> AnyElement;

pub(in crate::shell) struct Tools {
    /// Drawn in the card, and in the middle.
    #[cfg(test)]
    pub(super) drawn: [Option<Drawing>; 2],
    /// What the card shows.
    pub(super) tool: Tool,
    /// How far the card has come out of the line.
    pub(super) out: Opening,
    /// How much of the window it keeps for itself.
    pub(super) kept: Opening,
    /// The same of the agent's card at the right.
    pub(super) aside: Opening,
    /// It is out over the page and goes again.
    over: bool,
    near: Near,
    wake: Option<(Instant, gpui::Task<()>)>,
    pub(super) pins: Vec<Tool>,
    /// The person's presses to keep or hide it, and the last one saved. A
    /// newer press takes the place of one that still waits.
    pub(super) presses: usize,
    pub(super) saved: usize,
    slip: Place,
    pub(super) bell: Bell,
    /// How often the person's menu was asked for by key.
    pub(super) person_asked: usize,
    /// How far the system's buttons reach into the window from the left.
    pub(super) corner: Pixels,
    pull: pull::Pull,
    #[cfg(windows)]
    pub(super) fullscreen: bool,
}

impl Tools {
    pub(super) fn new(
        hidden: bool,
        pins: &PreferenceValue,
        wide: &PreferenceValue,
        cx: &mut Context<Shell>,
    ) -> Self {
        let way = |there: bool| {
            let way = Opening::sidebar();
            if there {
                way.opened()
            } else {
                way
            }
        };
        Self {
            #[cfg(test)]
            drawn: [None; 2],
            tool: Tool::Home,
            out: way(!hidden),
            kept: way(!hidden),
            aside: way(false),
            over: false,
            near: Near::default(),
            wake: None,
            pins: pinned(pins),
            presses: 0,
            saved: 0,
            slip: Place::default(),
            bell: Bell::new(cx),
            person_asked: 0,
            corner: px(0.),
            pull: pull::Pull::new(wide),
            #[cfg(windows)]
            fullscreen: false,
        }
    }
}

/// The tools a person pinned, in the order they did.
fn pinned(kept: &PreferenceValue) -> Vec<Tool> {
    let PreferenceValue::Text(kept) = kept else {
        return Vec::new();
    };
    let mut pins = Vec::new();
    for tool in kept
        .lines()
        .filter_map(|word| Tool::MORE.into_iter().find(|t| t.word() == word))
    {
        if !pins.contains(&tool) {
            pins.push(tool);
        }
    }
    pins
}

/// While a side comes in, a press would meet whatever just comes by.
/// Nearly there, it is where the eye expects it.
pub(super) fn passes(way: &Opening) -> bool {
    const THERE: f32 = 0.9;
    way.heads_open() && way.part() < THERE
}

/// Lies over what passes and takes its presses.
pub(super) fn untouched() -> gpui::Div {
    div().absolute().inset_0().block_mouse_except_scroll()
}

/// Where the line's first tool begins, and the sidebar beside the system's
/// buttons.
fn top() -> Pixels {
    size::rim() + size::field_bar()
}

/// Where the sidebar lies in a window, whether it is kept or only came out.
pub(super) fn card(window: Size<Pixels>, wide: Pixels) -> Bounds<Pixels> {
    let layout = Layout {
        window,
        card: wide,
        out: 1.,
        ..Layout::default()
    };
    layout.sheet().bounds
}

/// The side of the window: the line of tools and the card.
pub(in crate::shell) struct SideLayer(pub(super) gpui::WeakEntity<Shell>);

impl Render for SideLayer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.0
            .update(cx, |s, cx| s.render_side(window, cx))
            .unwrap_or_else(|_| div().into_any_element())
    }
}

impl Shell {
    /// Whether the card stands beside the page.
    pub(super) fn keeps_card(&self) -> bool {
        self.tools.kept.heads_open()
    }

    /// Whether the card is to be seen, over the page or beside it.
    pub(super) fn card_out(&self) -> bool {
        self.tools.out.heads_open()
    }

    /// How far to the right the side reaches now.
    pub(super) fn side_end(&self) -> Pixels {
        if self.card_out() {
            size::tools() + self.tools.settled_width()
        } else {
            size::tools()
        }
    }

    /// Whether Home is what the card shows.
    pub(super) fn shows_home(&self) -> bool {
        self.card_out() && self.tools.tool == Tool::Home
    }

    /// Whether it is out over the page, and goes again.
    pub(super) fn card_over(&self) -> bool {
        self.tools.over
    }

    /// Whether the card shows a place now.
    pub(super) fn card_shows(&self, panel: Panel) -> bool {
        let tool = self.tools.tool;
        self.card_out() && tool.in_card() && tool.whole() == Some(panel)
    }

    /// Whether the card holds a tool's list while the rest of it stands in
    /// the middle, which then has no list of its own.
    pub(super) fn lists_in_card(&self, panel: Panel) -> bool {
        self.places.open == Some(panel)
            && self.keeps_card()
            && self.card_shows(panel)
            && self.tools.tool.lists()
    }

    /// A place opens in the middle. The card doesn't show the same again.
    pub(super) fn card_gives(&mut self, panel: Panel, cx: &mut Context<Self>) {
        if !self.card_shows(panel) || self.lists_in_card(panel) {
            return;
        }
        if !self.go_in(cx) {
            self.tools.tool = Tool::Home;
        }
    }

    fn side_changed(&self, cx: &mut Context<Self>) {
        gpui::App::notify(cx, self.side.layer.entity_id());
    }

    /// What stands in the card, as a column of the card's width and height.
    fn card_of(&mut self, tool: Tool, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        #[cfg(test)]
        if let Some(draw) = self.tools.drawn[0] {
            return draw(self, self.tools.width(), window, cx);
        }
        match tool {
            Tool::Home => self.home_card(window, cx),
            Tool::Tasks | Tool::Notes | Tool::Time | Tool::Extensions => {
                let Some(panel) = tool.whole() else {
                    return div().into_any_element();
                };
                self.arrive_once(panel, window, cx);
                let body = self.panel_body(panel, self.tools.width(), true, window, cx);
                div()
                    .size_full()
                    .pb(space::s8())
                    .child(body)
                    .into_any_element()
            }
            _ => div().into_any_element(),
        }
    }

    // How it comes and goes ---------------------------------------------------

    /// Keeps the card beside the page, or hides it.
    pub(super) fn keep_card(&mut self, keep: bool, cx: &mut Context<Self>) {
        if !keep {
            self.cancel_side_drag(cx);
        }
        let reduce = self.reduce();
        let before = self.settled_well().size.width;
        self.tools.kept.turn(keep, reduce);
        self.bear_sides(before, cx);
        self.tools.out.turn(keep, reduce);
        self.moves(cx);
        self.tools.over = false;
        self.tools.near.send_away();
        cx.notify();
    }

    /// Slides the hidden card out over the page.
    fn come_out(&mut self, cx: &mut Context<Self>) {
        if self.keeps_card() || self.tools.over {
            return;
        }
        // What stands whole in the middle has its list there.
        if self.places.open.is_some() && self.tools.tool.whole() == self.places.open {
            self.tools.tool = Tool::Home;
        }
        self.tools.over = true;
        let reduce = self.reduce();
        self.tools.out.turn(true, reduce);
        self.moves(cx);
        cx.notify();
    }

    /// Shows a tool in the card, which comes out for it.
    pub(super) fn turn_card_to(&mut self, tool: Tool, cx: &mut Context<Self>) {
        self.tools.tool = tool;
        self.come_out(cx);
        self.tools.tool = tool;
        cx.notify();
    }

    /// A side starts to move. The pages lie in the canvas, and what is drawn
    /// around them must not be a frame ahead of them, also in the first one.
    pub(super) fn moves(&self, cx: &mut Context<Self>) {
        let canvas = self.canvas.clone();
        cx.defer(move |cx| canvas.update(cx, |_, cx| cx.notify()));
    }

    /// Slides it away again. Whether it was out.
    pub(super) fn go_in(&mut self, cx: &mut Context<Self>) -> bool {
        if !std::mem::take(&mut self.tools.over) {
            return false;
        }
        self.cancel_side_drag(cx);
        let reduce = self.reduce();
        self.tools.out.turn(false, reduce);
        self.moves(cx);
        self.tools.near.send_away();
        cx.notify();
        true
    }

    /// The same by key, with the pointer wherever it is.
    pub(super) fn call_card(&mut self, tool: Tool, cx: &mut Context<Self>) {
        self.turn_card_to(tool, cx);
        if !self.keeps_card() {
            self.tools.near.called();
        }
    }

    /// The keyboard is somewhere in the card.
    pub(super) fn card_writes(&self, window: &Window, cx: &Context<Self>) -> bool {
        self.side.card_focus.contains_focused(window, cx)
    }

    /// Goes back from the card to what is in the middle: a card that only
    /// came out goes away, one that is kept shows Home again.
    pub(super) fn leave_tool(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let writes = self.card_writes(window, cx);
        if !self.go_in(cx) {
            self.tools.tool = Tool::Home;
        }
        if writes {
            self.return_focus(window, cx);
        }
        cx.notify();
    }

    /// How the card stands and why, for a check that waited in vain.
    #[cfg(any(test, all(debug_assertions, feature = "check-app")))]
    pub(super) fn how_card(&self, window: &Window, cx: &Context<Self>) -> String {
        let t = &self.tools;
        format!(
            "shows {:?}, kept {} {:.2}, out {} {:.2}, over {}, presses {} saved {}, stays hidden {}, aside {}, \
             writes {}, held {}, arriving {:?}, pointer {:?}, {:?}",
            t.tool,
            t.kept.heads_open(),
            t.kept.part(),
            t.out.heads_open(),
            t.out.part(),
            t.over,
            t.presses,
            t.saved,
            self.saved_hidden(),
            self.side_aside,
            self.writes_in_card(window, cx),
            self.card_held(window, cx),
            self.places.arriving,
            window.mouse_position(),
            t.near,
        )
    }

    /// Something in the card is being used, wherever the pointer is.
    fn card_held(&self, window: &Window, cx: &Context<Self>) -> bool {
        menus_open()
            || self.menu_subject(cx).is_some()
            || self.side.renaming.is_some()
            || self.side.dragging()
            || cx.has_active_drag()
            || self.writes_in_card(window, cx)
    }

    /// The keyboard is in a field of the card.
    fn writes_in_card(&self, window: &Window, cx: &Context<Self>) -> bool {
        self.side.card_focus.contains_focused(window, cx)
            && window
                .context_stack()
                .iter()
                .any(|part| part.contains("Input") || part.contains("Textarea"))
    }

    fn zone(&self, at: Point<Pixels>, window: &Window) -> Zone {
        let whole = window.viewport_size();
        let inside = Bounds::new(Point::default(), whole).contains(&at);
        if !inside {
            return Zone::Away;
        }
        if self.tools.over {
            let on = at.x < card(whole, self.tools.width()).right() + space::s12();
            return if on { Zone::Card } else { Zone::Away };
        }
        // Who goes for the bell or their own picture wants a press there.
        let foot = whole.height - size::rim() - size::tool_step() * 2.;
        let on = at.x < size::tools() && at.y >= top() && (at.y < foot || at.x <= px(1.));
        if on {
            Zone::Line
        } else {
            Zone::Away
        }
    }

    fn pointer_moved(
        &mut self,
        at: Option<Point<Pixels>>,
        pressed: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.keeps_card() {
            let zone = at.map_or(Zone::Away, |at| self.zone(at, window));
            return self.tools.near.passes(zone);
        }
        let over = self.tools.over;
        // A press that goes on belongs to whatever it began on, unless it
        // brings something along.
        let looks = window.is_window_active()
            // A check never takes the front from a person at work.
            || cfg!(all(debug_assertions, feature = "check-app"));
        let busy = !over
            && (pressed && !cx.has_active_drag() && !self.canvas.read(cx).carries()
                || menus_open()
                || !looks);
        let zone = match at {
            Some(at) if !busy => self.zone(at, window),
            _ => Zone::Away,
        };
        let held = over && zone == Zone::Away && self.card_held(window, cx);
        let now = cx.background_executor().now();
        let at = at.unwrap_or_default();
        let turn = self.tools.near.moved(zone, at, over, held, now);
        self.turn_card(turn, window, cx);
    }

    fn turn_card(&mut self, turn: Turn, window: &mut Window, cx: &mut Context<Self>) {
        match turn {
            Turn::Nothing => self.tools.wake = None,
            Turn::Come => self.come_out(cx),
            Turn::Go => {
                self.leave_tool(window, cx);
                self.tools.near = Near::default();
            }
            Turn::Later(wait) => {
                let due = cx.background_executor().now() + wait;
                // A timer that rings early asks again.
                if self.tools.wake.as_ref().is_some_and(|(at, _)| *at <= due) {
                    return;
                }
                let task = cx.spawn_in(window, async move |this, cx| {
                    cx.background_executor().timer(wait).await;
                    let _ = this.update_in(cx, |s, window, cx| {
                        s.tools.wake = None;
                        if s.keeps_card() {
                            return;
                        }
                        let (over, now) = (s.tools.over, cx.background_executor().now());
                        let held = over && s.card_held(window, cx);
                        let turn = s.tools.near.turn(over, held, now);
                        s.turn_card(turn, window, cx);
                    });
                });
                self.tools.wake = Some((due, task));
            }
        }
    }

    /// Hears where the pointer goes, over the pages too.
    fn follow_pointer(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let owner = cx.weak_entity();
        canvas(
            |_, _, _| (),
            move |_, _, window, _| {
                let moved = owner.clone();
                window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, cx| {
                    if phase == DispatchPhase::Capture {
                        let pressed = e.pressed_button.is_some();
                        let _ = moved.update(cx, |s, cx| {
                            s.pointer_moved(Some(e.position), pressed, window, cx)
                        });
                    }
                });
                window.on_mouse_event(move |_: &MouseExitEvent, phase, window, cx| {
                    if phase == DispatchPhase::Capture {
                        let _ = owner.update(cx, |s, cx| s.pointer_moved(None, false, window, cx));
                    }
                });
            },
        )
        .absolute()
    }

    // What a press does -------------------------------------------------------

    /// The tool that stands whole in the middle.
    fn whole_tool(&self) -> Option<Tool> {
        let open = self.places.open?;
        let group = (open == Panel::Settings).then(|| self.settings_group());
        Tool::FIRST
            .into_iter()
            .chain(Tool::MORE)
            .find(|tool| tool.whole() == Some(open) || group.is_some() && tool.settings() == group)
    }

    /// The tool the line marks: the one opened in the card, else what stands
    /// whole in the middle, else Home.
    fn chosen_tool(&self) -> Tool {
        let shown = self.tools.tool;
        self.whole_tool()
            .filter(|_| !self.card_out() || shown == Tool::Home)
            .unwrap_or(shown)
    }

    pub(super) fn show_tool(&mut self, tool: Tool, window: &mut Window, cx: &mut Context<Self>) {
        if !tool.in_card() {
            if let Some(panel) = tool.whole() {
                self.show_panel(Some(panel), cx);
            } else if let Some(group) = tool.settings() {
                self.show_settings(group, cx);
            }
            return;
        }
        // Home is also the way back from what stands whole in the middle.
        if tool == Tool::Home {
            self.show_panel(None, cx);
        }
        // What stands whole has its list there while the card is hidden.
        if tool.whole().is_some_and(|p| self.places.open == Some(p))
            && !(self.keeps_card() && tool.lists())
        {
            return self.stay_in_place(cx);
        }
        if window.last_input_was_keyboard() {
            self.call_card(tool, cx);
            self.places.arriving = tool.whole();
        } else {
            self.turn_card_to(tool, cx);
        }
        cx.notify();
    }

    /// Another window changed what is pinned.
    pub(crate) fn read_pins(&mut self, kept: &PreferenceValue, cx: &mut Context<Self>) {
        self.tools.pins = pinned(kept);
        self.side_changed(cx);
    }

    pub(super) fn pin_tool(&mut self, tool: Tool, cx: &mut Context<Self>) {
        let pins = &mut self.tools.pins;
        if pins.contains(&tool) {
            pins.retain(|pin| *pin != tool);
        } else {
            pins.push(tool);
        }
        let words: Vec<_> = pins.iter().map(|tool| tool.word()).collect();
        self.enqueue(m::Ask::Set(SettingChange::Set(
            Preference::Tools,
            PreferenceValue::Text(words.join("\n")),
        )));
        self.side_changed(cx);
    }

    // Drawing -----------------------------------------------------------------

    /// The button that keeps or hides the card, in the corner beside the
    /// system's buttons, or over the line where those stand elsewhere.
    fn corner_button(&self, window: &Window, cx: &Context<Self>) -> impl IntoElement {
        let side = size::control_m();
        let middle = self.corner_middle(window);
        let name = if self.keeps_card() {
            "Hide the sidebar"
        } else {
            "Keep the sidebar open"
        };
        div()
            .absolute()
            .left((middle.x - side / 2.).round())
            .top(middle.y - side / 2.)
            // What slides out under it must not get its press.
            .block_mouse_except_scroll()
            .child(
                Button::icon("toggle-sidebar", Sign::Sidebar, name)
                    .help_keys(self.shortcut("sidebar.toggleCompact"))
                    .on_press(self.on_shell(cx, |s, window, cx| s.toggle_sidebar(window, cx))),
            )
    }

    pub(super) fn corner_middle(&self, window: &Window) -> Point<Pixels> {
        let across = if self.corner(window) > px(0.) {
            size::corner() - space::s6() - size::control_m() / 2.
        } else {
            size::tools() / 2.
        };
        gpui::point(across, size::rim() + size::field_bar() / 2.)
    }

    /// How far the system's buttons reach into the window from the left, when
    /// they stand there.
    pub(super) fn corner(&self, window: &Window) -> Pixels {
        if self.chrome == Chrome::Mac && !window.is_fullscreen() {
            size::corner()
        } else {
            px(0.)
        }
    }

    fn tool_button(&self, tool: Tool, chosen: bool, cx: &Context<Self>) -> ToolButton {
        ToolButton::new(tool.name(), tool.sign())
            .keys(self.keys_of(tool.command()))
            .chosen(chosen)
            .place(&self.tools.slip, tool as u128)
            .on_press(self.on_shell(cx, move |s, window, cx| s.show_tool(tool, window, cx)))
    }

    fn more_menu(&self, cx: &Context<Self>) -> Menu {
        let rows = Tool::MORE.into_iter().map(|tool| {
            let pinned = self.tools.pins.contains(&tool);
            let pin = if pinned {
                format!("Take {} out of the toolbar", tool.name())
            } else {
                format!("Keep {} in the toolbar", tool.name())
            };
            self.menu_command(tool.word(), tool.name(), tool.sign(), tool.command())
                .also(
                    Sign::Pushpin,
                    pin,
                    pinned,
                    self.on_shell(cx, move |s, _, cx| s.pin_tool(tool, cx)),
                )
                .on_press(self.on_shell(cx, move |s, window, cx| s.show_tool(tool, window, cx)))
        });
        Menu::new("more-tools", size::menu_wide() + space::s24())
            .tall_lines()
            .group(rows.collect())
    }

    fn tool_line(
        &mut self,
        out: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let private = self.store.link.private;
        let chosen = self.chosen_tool();
        // What would be kept is not offered where nothing is.
        let tools = if private {
            vec![Tool::Home, Tool::Downloads]
        } else {
            let pins = self.tools.pins.iter().copied();
            Tool::FIRST.into_iter().chain(pins).collect()
        };
        let more = (!private).then(|| {
            let within = Tool::MORE.contains(&chosen) && !tools.contains(&chosen);
            let slip = self.tools.slip.clone();
            Opens::new(
                "more",
                move |open, press| {
                    ToolButton::new("More", Sign::MoreFull)
                        .chosen(within)
                        .place(&slip, u128::MAX)
                        .open(open)
                        .on_press(move |window, cx| press(window, cx))
                },
                Body::Menu(self.more_menu(cx)),
            )
            .beside(false)
        });
        let (name, face) = self.whose();
        let person = Opens::new(
            "person",
            move |open, press| {
                ToolButton::person(name.clone(), Avatar::new(name).face(face))
                    .open(open)
                    .on_press(move |window, cx| press(window, cx))
            },
            Body::Menu(self.person_menu(cx)),
        )
        .beside(true)
        .asked(self.tools.person_asked);
        let bell = (!private).then(|| {
            let (waits, happened) = self.bell(cx);
            let (most, list) = self.bell_panel(window, cx);
            Opens::new(
                "bell",
                move |open, press| {
                    ToolButton::new("Notifications", Sign::BellFull)
                        .waits(waits > 0)
                        .news(happened > 0)
                        .open(open)
                        .on_press(move |window, cx| press(window, cx))
                },
                Body::Fits(most, list),
            )
            .beside(true)
            .kept(&self.tools.bell.flyout)
        });
        let rest = div().id("side-rest").flex_1().w_full();
        div()
            .id("tools")
            .role(gpui::Role::TabList)
            .aria_label("Tools")
            .key_context("Tools")
            .absolute()
            .left_0()
            .top(top())
            .bottom(size::rim() - (size::tool_step() - size::tool()))
            .w(size::tools())
            .flex()
            .flex_col()
            .child(
                // The plate says that something is open, so it goes with the
                // card. What stands whole in the middle keeps it.
                div()
                    .absolute()
                    .inset_0()
                    .opacity(if self.whole_tool().is_some() { 1. } else { out })
                    .child(
                        Slip::new("tool", &self.tools.slip, radius::groove()).ground(Ground::Tools),
                    ),
            )
            .children(
                tools
                    .into_iter()
                    .map(|tool| self.tool_button(tool, tool == chosen, cx)),
            )
            .children(more)
            .child(drag_area(rest, self.chrome))
            .children(bell)
            .child(person)
    }

    pub(super) fn render_side(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        #[cfg(any(test, feature = "measure"))]
        crate::shell::bench::SIDE.with(|n| n.set(n.get() + 1));

        #[cfg(all(windows, feature = "measure-overlay"))]
        if let Some(card) = super::measure::overlay::fixture(self, window, cx) {
            return card;
        }
        self.follow_tools();
        let layout = self.layout();
        let band = div()
            .id("side-band")
            .absolute()
            .left_0()
            .top_0()
            .h(top())
            .w(layout.seen().left());
        let mut side = div()
            .absolute()
            .inset_0()
            .child(drag_area(band, self.chrome));
        if layout.out > 0. {
            side = side.children(self.render_card(layout.sheet(), window, cx));
        } else {
            self.side.put_away();
        }
        side.child(self.tool_line(layout.out, window, cx))
            .child(self.corner_button(window, cx))
            .child(self.follow_pointer(cx))
            .into_any_element()
    }

    /// The room the system's buttons take from the sidebar's first line.
    pub(super) fn side_inset(&self) -> Pixels {
        (self.tools.corner - size::tools()).max(px(0.))
    }

    fn render_card(
        &mut self,
        sheet: Sheet,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let card = card(window.viewport_size(), self.tools.width());
        let seen = sheet.bounds;
        let tool = self.tools.tool;
        let content = self.card_of(tool, window, cx);
        // It comes from under the line, its far side first, and nothing in it
        // moves against it.
        let content = div()
            .id(("card", tool as usize))
            .absolute()
            .top_0()
            .right_0()
            .w(card.size.width)
            .h(card.size.height)
            .child(content);
        let slot = div()
            .id("side-card")
            .track_focus(&self.side.card_focus)
            .absolute()
            .left(seen.left())
            .top(seen.top())
            .w(seen.size.width)
            .h(seen.size.height)
            .overflow_hidden()
            .when(tool == Tool::Home, |el| {
                el.on_scroll(cx.listener(Self::swipe_space))
            })
            .when(self.tools.over, |el| {
                el.on_mouse_down_out(cx.listener(|s, e: &gpui::MouseDownEvent, window, cx| {
                    // A press on the line or in a menu is still about it.
                    if e.position.x >= size::tools() && !menus_open() {
                        s.leave_tool(window, cx);
                    }
                }))
            })
            // What lies under it hears nothing. Its first line still moves
            // the window.
            .child(
                div()
                    .absolute()
                    .top_0()
                    .w_full()
                    .h(size::field_bar())
                    .block_mouse_except_scroll()
                    .child(drag_area(
                        div().id("side-line-of-card").size_full(),
                        self.chrome,
                    )),
            )
            .child(
                div()
                    .id("side-rest-of-card")
                    .absolute()
                    .top(size::field_bar())
                    .bottom_0()
                    .w_full()
                    .occlude()
                    .when(tool == Tool::Home, |el| {
                        el.on_scroll(cx.listener(Self::swipe_space))
                    }),
            )
            .child(content)
            .children(passes(&self.tools.out).then(untouched));
        let mut parts = vec![
            kit::ground(sheet).into_any_element(),
            pointer_when(self.card_out(), slot),
        ];
        if seen.size.width < card.size.width {
            parts.push(kit::corner(sheet).into_any_element());
        }
        if self.card_out() && seen.size.width >= card.size.width {
            parts.push(self.pull_edge(card, cx).into_any_element());
        }
        if tool == Tool::Home {
            parts.extend(self.beside_home(card, cx));
        }
        parts
    }
}
