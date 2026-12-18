//! The field: type an address or words, or find a card, workspace or app.

use gpui::prelude::FluentBuilder as _;
use gpui::Focusable as _;
use gpui::StatefulInteractiveElement as _;
use gpui::{
    div, px, AnyElement, AppContext as _, Context, Entity, FontWeight, InteractiveElement,
    IntoElement, KeyDownEvent, MouseButton, ParentElement, SharedString, Styled, Subscription,
    Window,
};
use gpui_component::input::{Input, InputEvent, InputState};
use zephium_ui::activity::{AgentState, StateDot};
use zephium_ui::look::{radius, size, space, text, Elevation};
use zephium_ui::style::TextStyled;
use zephium_ui::{Glyph, Icon, IconName, Keys};

use super::search::Mode;
use super::{Place, SearchAsked, Shell};
use crate::model::{CardId, CardKind, Origin, ResourceId, WorkspaceId};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// Opens a new card.
    New,
    /// Goes somewhere else in this page.
    Page(CardId),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Pick {
    Go(String),
    Search { url: String, words: String },
    Card(CardId),
    Workspace(WorkspaceId),
    App(ResourceId),
    Note(String),
    Workflow(u64),
    Record,
    Agent(String),
}

pub struct Row {
    pub pick: Pick,
    pub glyph: Glyph,
    pub title: SharedString,
    pub detail: SharedString,
}

pub struct FieldState {
    pub input: Entity<InputState>,
    pub target: Target,
    pub rows: Vec<Row>,
    pub highlight: usize,
    /// The place to continue that the arrow keys reached, on an empty Today.
    pub tile: Option<usize>,
    /// Shown over an open page.
    pub shown: bool,
    /// The search mode chosen with Tab, over the one the words suggest.
    pub mode: Option<Mode>,
    /// Searching or the agent, when chosen over what the words suggest.
    pub agent: Option<bool>,
    /// The working agent's run, opened from the field.
    pub run_open: bool,
}

impl FieldState {
    pub fn new(window: &mut Window, cx: &mut Context<Shell>, subs: &mut Vec<Subscription>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Search, open or ask"));
        subs.push(cx.subscribe_in(&input, window, Shell::field_event));
        Self {
            input,
            target: Target::New,
            rows: Vec::new(),
            highlight: 0,
            tile: None,
            shown: false,
            mode: None,
            agent: None,
            run_open: false,
        }
    }

    pub fn focus(&self, window: &mut Window, cx: &mut gpui::App) {
        self.input.update(cx, |s, cx| s.focus(window, cx));
    }

    pub fn focused(&self, window: &Window, cx: &gpui::App) -> bool {
        self.input.read(cx).focus_handle(cx).is_focused(window)
    }

    pub fn text(&self, cx: &gpui::App) -> String {
        self.input.read(cx).value().to_string()
    }

    pub fn close(&mut self, window: &mut Window, cx: &mut gpui::App) {
        self.shown = false;
        self.rows.clear();
        self.highlight = 0;
        self.tile = None;
        self.mode = None;
        self.agent = None;
        self.target = Target::New;
        if !self.text(cx).is_empty() {
            self.input.update(cx, |s, cx| s.set_value("", window, cx));
        }
    }
}

impl Shell {
    /// Does what Return in the field does: takes the highlighted row.
    pub fn accept_field(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pick = self
            .field
            .rows
            .get(self.field.highlight)
            .map(|r| r.pick.clone());
        if let Some(pick) = pick {
            self.pick(pick, window, cx);
        }
    }

    pub(super) fn field_event(
        &mut self,
        _: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Change => self.suggest(cx),
            InputEvent::PressEnter { .. } => self.accept_field(window, cx),
            InputEvent::Blur => {
                if self.place != Place::Canvas && self.field.shown {
                    self.field.close(window, cx);
                } else {
                    self.field.rows.clear();
                }
                cx.notify();
            }
            InputEvent::Focus => {
                self.suggest(cx);
            }
        }
    }

    /// Cmd/Ctrl+L: the field, for the open page's address or a new card.
    pub(super) fn edit_field(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.open_page_id() {
            self.pages.borrow_mut().blur(id, &self.focus, window, cx);
            let url = self
                .info
                .get(&id)
                .map(|i| i.url.clone())
                .unwrap_or_default();
            self.field.target = Target::Page(id);
            self.field.shown = true;
            self.field.input.update(cx, |s, cx| {
                s.set_value(url, window, cx);
                s.focus(window, cx);
                s.select_all(window, cx);
            });
        } else {
            self.new_field(window, cx);
        }
        self.suggest(cx);
    }

    /// Cmd/Ctrl+T: the field, for a new card.
    pub(super) fn new_field(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.place.card() {
            self.pages.borrow_mut().blur(id, &self.focus, window, cx);
        }
        self.field.target = Target::New;
        self.field.shown = self.place != Place::Canvas;
        self.field.input.update(cx, |s, cx| {
            s.set_value("", window, cx);
            s.focus(window, cx);
        });
        self.field.rows.clear();
        cx.notify();
    }

    /// Writing on the canvas writes in the chosen note, else in the field.
    pub(super) fn type_on_canvas(
        &mut self,
        key: &gpui::Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let m = key.modifiers;
        let Some(text) = key.key_char.clone().filter(|t| {
            !t.trim().is_empty()
                && !t.chars().any(char::is_control)
                && !(m.platform || m.control || m.alt || m.function)
        }) else {
            return false;
        };
        if self.place != Place::Canvas || !self.canvas.read(cx).focus_handle(cx).is_focused(window)
        {
            return false;
        }
        let chosen = self.canvas.read(cx).selection.focus;
        if let Some(note) = chosen.and_then(|id| self.notes.get(&id)).cloned() {
            note.update(cx, |n, cx| n.write(text, window, cx));
            return true;
        }
        self.new_field(window, cx);
        self.field
            .input
            .update(cx, |s, cx| s.insert(text, window, cx));
        self.suggest(cx);
        true
    }

    pub(super) fn suggest(&mut self, cx: &mut Context<Self>) {
        let typed = self.field.text(cx);
        let words = typed.trim();
        let mut rows = Vec::new();
        if !words.is_empty() && words.len() <= 4096 {
            let lower = words.to_lowercase();
            // A workflow answers to its command, and to its name.
            if self.field.target == Target::New {
                let slash = lower.strip_prefix('/');
                for w in &self.flow.workflows {
                    let hit = match slash {
                        Some(c) => w
                            .command
                            .to_lowercase()
                            .trim_start_matches('/')
                            .starts_with(c),
                        None => lower.len() >= 3 && w.name.to_lowercase().contains(&lower),
                    };
                    if hit && rows.len() < 4 {
                        rows.push(Row {
                            pick: Pick::Workflow(w.id),
                            glyph: IconName::Play.into(),
                            title: w.name.clone(),
                            detail: match &w.when {
                                Some(when) => format!("{} · {when}", w.command).into(),
                                None => w.command.clone(),
                            },
                        });
                    }
                }
                if slash.is_some_and(|c| "record".starts_with(c) || c.is_empty()) {
                    rows.push(Row {
                        pick: Pick::Record,
                        glyph: IconName::Stop.into(),
                        title: "Record a workflow".into(),
                        detail: "Do it once, Zephium repeats it".into(),
                    });
                }
                if slash.is_some() {
                    self.field.rows = rows;
                    self.field.highlight = 0;
                    cx.notify();
                    return;
                }
            }
            if let Some(url) = zephium_core::navigation::classify(words) {
                let url = url.to_string();
                if zephium_core::navigation::is_query(words) {
                    rows.push(Row {
                        pick: Pick::Search {
                            url,
                            words: words.to_owned(),
                        },
                        glyph: IconName::Search.into(),
                        title: words.to_owned().into(),
                        detail: "Search the web".into(),
                    });
                    if self.field.target == Target::New
                        && let Some(product) = self.store.product()
                    {
                        let profile = product.scope().0.profile;
                        let field = zephium_search::Field::new(profile, []);
                        let agent_first = matches!(
                            field.understand(profile, words),
                            Ok(zephium_search::Action::Question(_))
                        );
                        let agent = Row {
                            pick: Pick::Agent(words.to_owned()),
                            glyph: IconName::Bot.into(),
                            title: words.to_owned().into(),
                            detail: "Ask Zephium".into(),
                        };
                        if agent_first {
                            rows.insert(0, agent)
                        } else {
                            rows.push(agent)
                        }
                    }
                } else {
                    rows.push(Row {
                        glyph: IconName::Globe.into(),
                        title: crate::media::site(&url)
                            .map(|s| format!("{s}{}", path_of(&url)))
                            .unwrap_or_else(|| url.clone())
                            .into(),
                        pick: Pick::Go(url),
                        detail: "Open".into(),
                    });
                }
            }
            if self.field.target == Target::New {
                let board = self.board.borrow();
                for c in self.cards() {
                    let Some(face) = board.faces.get(&c.id) else {
                        continue;
                    };
                    let hay = format!(
                        "{} {}",
                        face.title.to_lowercase(),
                        face.url.as_deref().unwrap_or("").to_lowercase()
                    );
                    if hay.contains(&lower) && rows.len() < 6 {
                        let glyph = match board.icon(c.id, face.site.as_deref()) {
                            Some(icon) => Glyph::Image(icon),
                            None => card_icon(c.kind).into(),
                        };
                        rows.push(Row {
                            pick: Pick::Card(c.id),
                            glyph,
                            title: face.title.clone(),
                            detail: "On this canvas".into(),
                        });
                    }
                }
                for w in &self.snap.active {
                    if w.title().to_lowercase().contains(&lower)
                        && Some(w.id) != self.workspace()
                        && rows.len() < 7
                    {
                        rows.push(Row {
                            pick: Pick::Workspace(w.id),
                            glyph: if w.day.is_some() {
                                IconName::Today.into()
                            } else {
                                IconName::Canvas.into()
                            },
                            title: w.title().to_owned().into(),
                            detail: "Workspace".into(),
                        });
                    }
                }
                for a in &self.snap.apps {
                    if a.title.to_lowercase().starts_with(&lower) && rows.len() < 8 {
                        let site = crate::media::site(&a.url);
                        rows.push(Row {
                            pick: Pick::App(a.id),
                            glyph: match board.site_icon(site.as_deref().unwrap_or("")) {
                                Some(icon) => Glyph::Image(icon),
                                None => Glyph::letter(&a.title),
                            },
                            title: a.title.clone().into(),
                            detail: "App".into(),
                        });
                    }
                }
                drop(board);
                rows.push(Row {
                    pick: Pick::Note(words.to_owned()),
                    glyph: IconName::Note.into(),
                    title: words.to_owned().into(),
                    detail: "New note".into(),
                });
            }
        }
        // The switch puts searching or the agent first, over the guess.
        if let Some(agent) = self.field.agent
            && let Some(i) = rows.iter().position(|r| {
                if agent {
                    matches!(r.pick, Pick::Agent(_))
                } else {
                    matches!(r.pick, Pick::Search { .. })
                }
            })
        {
            let row = rows.remove(i);
            rows.insert(0, row);
        }
        self.field.rows = rows;
        self.field.highlight = 0;
        cx.notify();
    }

    /// The mode a search from the field would use now.
    pub(super) fn field_mode(&self, cx: &gpui::App) -> Mode {
        self.field
            .mode
            .or_else(|| Mode::guess(&self.field.text(cx)))
            .unwrap_or_default()
    }

    /// Whether the field offers a search drawn on the canvas.
    fn offers_modes(&self) -> bool {
        self.draw_searches
            && self.field.target == Target::New
            && matches!(
                self.field.rows.first(),
                Some(Row {
                    pick: Pick::Search { .. },
                    ..
                })
            )
    }

    fn pick(&mut self, pick: Pick, window: &mut Window, cx: &mut Context<Self>) {
        let target = self.field.target;
        if let (Pick::Search { words, .. }, Target::New, true) = (&pick, target, self.draw_searches)
        {
            let mode = self.field_mode(cx);
            let query = words.clone();
            self.field.close(window, cx);
            if self.place != Place::Canvas {
                self.go_back(window, cx);
            }
            self.begin_search(
                super::search::Search {
                    query: query.clone().into(),
                    mode,
                    about: None,
                },
                cx,
            );
            cx.emit(SearchAsked { query, mode });
            self.focus_canvas(window, cx);
            cx.notify();
            return;
        }
        self.field.close(window, cx);
        match (pick, target) {
            (Pick::Go(url) | Pick::Search { url, .. }, Target::Page(id)) => {
                self.pages.borrow_mut().navigate(id, &url);
                self.return_focus(window, cx);
            }
            (Pick::Go(url) | Pick::Search { url, .. }, Target::New) => {
                if let Some(id) = self.open_page(url, Origin::Field, window, cx) {
                    self.touch(id);
                    if self.place == Place::Canvas {
                        self.bring_into_view(id, cx);
                        self.focus_canvas(window, cx);
                    } else {
                        self.open_card(id, window, cx);
                    }
                }
            }
            (Pick::Agent(words), _) => self.start_agent(words, None, window, cx),
            (Pick::Card(id), _) => {
                if self.place == Place::Canvas {
                    self.go_to(id, cx);
                    self.focus_canvas(window, cx);
                } else {
                    self.open_card(id, window, cx);
                }
            }
            (Pick::Workspace(w), _) => self.switch_workspace(w, window, cx),
            (Pick::App(app), _) => self.open_app(app, window, cx),
            (Pick::Note(text), _) => self.new_note(text, window, cx),
            (Pick::Workflow(id), _) => {
                self.field.close(window, cx);
                self.flow_intent(super::flow::FlowIntent::Run(id), cx);
            }
            (Pick::Record, _) => {
                self.field.close(window, cx);
                self.flow_intent(super::flow::FlowIntent::Record, cx);
            }
        }
        cx.notify();
    }

    /// An app opens its page in this workspace, once.
    pub(super) fn open_app(
        &mut self,
        app: ResourceId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let existing = self
            .cards()
            .iter()
            .find(|c| c.origin == Origin::App(app))
            .map(|c| c.id);
        let id = match existing {
            Some(id) => Some(id),
            None => {
                let url = self
                    .snap
                    .apps
                    .iter()
                    .find(|a| a.id == app)
                    .map(|a| a.url.clone());
                url.and_then(|url| self.open_page(url, Origin::App(app), window, cx))
            }
        };
        if let Some(id) = id {
            self.open_card(id, window, cx);
        }
    }

    pub(super) fn field_key(
        &mut self,
        e: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let n = self.field.rows.len();
        let key = e.keystroke.key.as_str();
        // On an empty workspace the arrow keys walk what it offers.
        if n == 0
            && self.field.text(cx).is_empty()
            && self.place == Place::Canvas
            && self.dock.target() < 0.5
        {
            let items = self.today_items();
            let last = items.len().saturating_sub(1);
            let tile = self.field.tile;
            let next = match (key, tile) {
                ("down" | "right", None) if !items.is_empty() => Some(Some(0)),
                ("down" | "right", Some(i)) => Some(Some((i + 1).min(last))),
                ("up" | "left", Some(0)) => Some(None),
                ("up" | "left", Some(i)) => Some(Some(i - 1)),
                ("enter", Some(i)) => {
                    if let Some(item) = items.get(i).cloned() {
                        cx.stop_propagation();
                        self.take_item(item, window, cx);
                        return;
                    }
                    None
                }
                _ => None,
            };
            if let Some(next) = next {
                self.field.tile = next;
                cx.stop_propagation();
                cx.notify();
                return;
            }
        }
        let agent_row = self
            .field
            .rows
            .iter()
            .any(|r| matches!(r.pick, Pick::Agent(_)));
        if key == "tab" && (self.offers_modes() || agent_row) {
            // Tab walks the search modes, then the agent, and around.
            let back = e.keystroke.modifiers.shift;
            let on_agent = matches!(
                self.field.rows.first(),
                Some(Row {
                    pick: Pick::Agent(_),
                    ..
                })
            );
            let modes: &[Mode] = if self.offers_modes() || on_agent && self.draw_searches {
                &Mode::ALL
            } else {
                &[]
            };
            let count = modes.len() + 1;
            let at = if on_agent {
                modes.len()
            } else {
                let now = self.field_mode(cx);
                modes.iter().position(|m| *m == now).unwrap_or(0)
            };
            let next = (at + if back { count - 1 } else { 1 }) % count;
            if next == modes.len() && agent_row {
                self.field.agent = Some(true);
            } else {
                self.field.agent = Some(false);
                if let Some(m) = modes.get(next) {
                    self.field.mode = Some(*m);
                }
            }
            self.suggest(cx);
            cx.stop_propagation();
            return;
        }
        match key {
            "down" if n > 0 => {
                self.field.highlight = (self.field.highlight + 1) % n;
                cx.stop_propagation();
            }
            "up" if n > 0 => {
                self.field.highlight = (self.field.highlight + n - 1) % n;
                cx.stop_propagation();
            }
            "escape" => {
                self.field.close(window, cx);
                self.return_focus(window, cx);
                cx.stop_propagation();
            }
            _ => return,
        }
        cx.notify();
    }

    /// The field: a piece joined to the top edge of the content, the same in
    /// every place. It opens downward into the switch, modes and suggestions
    /// as one surface; while an agent works it says what it is doing.
    pub(super) fn render_field(
        &mut self,
        w: f32,
        h: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<(AnyElement, gpui::Bounds<gpui::Pixels>)> {
        let look = self.look;
        let p = look.palette;
        let dark = look.is_dark();
        let over_page = self.place != Place::Canvas;
        let focused = self.field.focused(window, cx);
        let empty = self.field.text(cx).is_empty();
        let u = self.unfold.value().clamp(0., 1.);
        let open_card = self.place.card();
        let working = (!over_page && !focused)
            .then_some(self.running.as_ref())
            .flatten()
            .and_then(|r| match &r.view.now {
                super::answer::Now::Working(what) => Some((r.view.id, what.clone())),
                _ => None,
            });
        // A run that stopped to ask the person holds still and turns warm.
        let waiting = working.is_some() && (!self.asking.is_empty() || self.flow.stop.is_some());
        // One clock for everything that lives while an agent works.
        let beat =
            if working.is_some() && !waiting && !look.reduce_motion && window.is_window_active() {
                Some(self.started.elapsed().as_secs_f32())
            } else {
                None
            };

        // Width: compact at rest, wider open, never under the window's buttons.
        // Room for the page tools, or for the corner that stands in for a
        // hidden sidebar.
        let corner = if self.sidebar.target() < 0.5 {
            220.
        } else {
            112.
        };
        let tools = if over_page { 300. } else { corner };
        let rest_w = (w - tools * 2.).clamp(280., if over_page { 560. } else { 520. });
        let open_w = (w - 64.).clamp(280., 680.);
        let width = lerp(rest_w, open_w, u).round();
        let x = ((w - width) / 2.).round();
        let shortcut: SharedString = if cfg!(target_os = "macos") {
            "⌘L"
        } else {
            "Ctrl L"
        }
        .into();
        let agent_first = matches!(
            self.field.rows.first(),
            Some(Row {
                pick: Pick::Agent(_),
                ..
            })
        );

        // What the piece says at rest: the open card's address, the agent's
        // work, or the place to type.
        let address = (over_page && !focused)
            .then(|| open_card.and_then(|id| self.address_of(id)))
            .flatten();
        let bar = div()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(space::S4)
            .h(px(FIELD_H))
            .pl(px(14.))
            .pr(space::S4)
            .map(|el| {
                if let Some((glyph, host, rest)) = address {
                    el.justify_center()
                        .cursor_text()
                        .child(glyph.render(px(15.), p.ink_soft))
                        .child(
                            div()
                                .flex()
                                .min_w_0()
                                .text_step(text::UI)
                                .child(div().flex_none().text_color(p.ink).medium().child(host))
                                .child(
                                    div()
                                        .min_w_0()
                                        .one_line()
                                        .text_color(p.ink_faint)
                                        .child(rest),
                                ),
                        )
                } else if let Some((id, what)) = working.clone() {
                    let open = self.field.run_open;
                    el.cursor_pointer()
                        .child(working_mark(&look, beat, waiting))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .one_line()
                                .text_step(text::UI)
                                .medium()
                                .text_color(p.ink)
                                .child(what),
                        )
                        .child(
                            div()
                                .flex_none()
                                .flex()
                                .items_center()
                                .gap(px(2.))
                                .child(
                                    Icon::new(if open {
                                        IconName::ArrowUp
                                    } else {
                                        IconName::ArrowDown
                                    })
                                    .size(px(13.))
                                    .color(p.ink_faint),
                                )
                                .child(
                                    zephium_ui::Button::icon(
                                        "field-stop-quick",
                                        IconName::Stop,
                                        "Stop",
                                    )
                                    .size(zephium_ui::ButtonSize::Small)
                                    .on_click({
                                        let shell = cx.entity().downgrade();
                                        move |window, cx| {
                                            let _ = shell.update(cx, |this, cx| {
                                                this.field.run_open = false;
                                                this.run_intent(
                                                    super::answer::RunIntent::Stop(id),
                                                    window,
                                                    cx,
                                                );
                                            });
                                        }
                                    }),
                                ),
                        )
                } else {
                    el.child(
                        Icon::new(if agent_first {
                            IconName::Sparkles
                        } else {
                            IconName::Search
                        })
                        .size(size::ICON)
                        .color(if agent_first {
                            p.alive
                        } else if focused {
                            p.ink_soft
                        } else {
                            p.ink_faint
                        }),
                    )
                    .child(
                        div().flex_1().min_w_0().text_color(p.ink).child(
                            Input::new(&self.field.input)
                                .appearance(false)
                                .px_0()
                                .py_0()
                                .h(px(22.))
                                .text_size(text::LEAD.size),
                        ),
                    )
                    .when(!focused && !empty, |el| {
                        el.child(
                            zephium_ui::Button::icon("field-clear", IconName::Cancel, "Clear")
                                .size(zephium_ui::ButtonSize::Small)
                                .on_click({
                                    let shell = cx.entity().downgrade();
                                    move |window, cx| {
                                        let _ = shell.update(cx, |this, cx| {
                                            this.field.close(window, cx);
                                            cx.notify();
                                        });
                                    }
                                }),
                        )
                    })
                    .when(!focused && empty, |el| el.child(Keys(shortcut.clone())))
                }
            });

        // Open: the switch between searching and the agent, the modes, and
        // what the words could mean. The switch shows only when the words
        // can go either way.
        let can_ask = self.field.target == Target::New
            && self
                .field
                .rows
                .iter()
                .any(|r| matches!(r.pick, Pick::Agent(_)));
        let switch = (focused && can_ask && !empty).then(|| {
            let modes = self.offers_modes().then(|| {
                let now = self.field_mode(cx);
                div()
                    .flex()
                    .items_center()
                    .gap(px(2.))
                    .children(Mode::ALL.iter().map(|m| {
                        let on = *m == now;
                        let m = *m;
                        div()
                            .id(SharedString::from(format!("mode-{}", m.name())))
                            .role(gpui::Role::RadioButton)
                            .aria_label(SharedString::from(m.name()))
                            .aria_selected(on)
                            .h(px(26.))
                            .px(space::S4)
                            .flex()
                            .items_center()
                            .rounded(radius::FULL)
                            .text_step(text::SMALL)
                            .cursor_pointer()
                            .when(on, |el| el.bg(p.selected).text_color(p.ink).medium())
                            .when(!on, |el| {
                                el.text_color(p.ink_faint)
                                    .hover(move |s| s.bg(p.hover).text_color(p.ink_soft))
                            })
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.field.mode = Some(m);
                                    this.field.agent = Some(false);
                                    this.suggest(cx);
                                }),
                            )
                            .child(m.name())
                    }))
            });
            let side = |id: &'static str, icon: IconName, name: &'static str, on: bool, agent| {
                div()
                    .id(id)
                    .role(gpui::Role::RadioButton)
                    .aria_label(name)
                    .aria_selected(on)
                    .h(px(26.))
                    .px(space::S4)
                    .flex()
                    .items_center()
                    .gap(space::S3)
                    .rounded(px(7.))
                    .text_step(text::SMALL)
                    .medium()
                    .cursor_pointer()
                    .map(|el| {
                        if on {
                            el.bg(if dark {
                                p.surface.blend(p.hover)
                            } else {
                                p.surface
                            })
                            .shadow(look.depth(Elevation::Rest))
                            .text_color(p.ink)
                        } else {
                            el.text_color(p.ink_soft)
                                .hover(move |s| s.text_color(p.ink))
                        }
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.field.agent = Some(agent);
                            this.suggest(cx);
                        }),
                    )
                    .child(Icon::new(icon).size(size::ICON_SM).color(if on {
                        if agent {
                            p.alive
                        } else {
                            p.accent
                        }
                    } else {
                        p.ink_faint
                    }))
                    .child(name)
            };
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(space::S5)
                .h(px(SWITCH_H))
                .px(space::S4)
                .child(
                    div()
                        .flex_none()
                        .flex()
                        .p(px(2.))
                        .gap(px(2.))
                        .rounded(px(9.))
                        .bg(if dark {
                            p.sunken
                        } else {
                            p.press.opacity(0.75)
                        })
                        .child(side(
                            "as-search",
                            IconName::Search,
                            "Search",
                            !agent_first,
                            false,
                        ))
                        .child(side(
                            "as-agent",
                            IconName::Sparkles,
                            "Agent",
                            agent_first,
                            true,
                        )),
                )
                .when(!agent_first, |el| el.children(modes))
                .when(agent_first, |el| {
                    el.child(
                        div()
                            .min_w_0()
                            .one_line()
                            .text_step(text::SMALL)
                            .text_color(p.ink_faint)
                            .child("Works in this workspace. Asks before anything it cannot undo."),
                    )
                })
        });
        let search_detail: Option<SharedString> = self
            .offers_modes()
            .then(|| format!("Search {}", self.field_mode(cx).name().to_lowercase()).into());
        let rows = (focused && !self.field.rows.is_empty()).then(|| {
            div()
                .flex()
                .flex_none()
                .flex_col()
                .gap(px(ROW_GAP))
                .px(space::S3)
                .py(px(ROWS_PAD))
                .children(self.field.rows.iter().enumerate().map(|(i, row)| {
                    let lit = i == self.field.highlight;
                    let pick = row.pick.clone();
                    let kind = match row.pick {
                        Pick::Agent(_) => Tile::Agent,
                        Pick::Search { .. } => Tile::Search,
                        _ => Tile::Plain,
                    };
                    div()
                        .id(("pick", i))
                        .role(gpui::Role::ListBoxOption)
                        .aria_label(row.title.clone())
                        .aria_selected(lit)
                        .flex()
                        .items_center()
                        .gap(space::S4)
                        .h(px(ROW_H))
                        .px(space::S3)
                        .rounded(px(10.))
                        .when(lit, |el| el.bg(p.selected))
                        .when(!lit, |el| el.hover(move |s| s.bg(p.hover)))
                        .cursor_pointer()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.pick(pick.clone(), window, cx);
                            }),
                        )
                        .child(row_tile(row.glyph.clone(), kind, &look))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .one_line()
                                .text_step(text::UI)
                                .text_color(p.ink)
                                .when(lit, |el| el.medium())
                                .child(row.title.clone()),
                        )
                        .child(
                            div()
                                .flex_none()
                                .text_step(text::SMALL)
                                .text_color(if lit { p.ink_soft } else { p.ink_faint })
                                .child(match (&search_detail, i) {
                                    (Some(d), 0) => d.clone(),
                                    _ => row.detail.clone(),
                                }),
                        )
                        .child(
                            div()
                                .flex_none()
                                .w(px(22.))
                                .flex()
                                .justify_end()
                                .when(lit, |el| el.child(Keys("↵".into()))),
                        )
                }))
        });

        // The run, opened from its status: what was asked, what it does now,
        // and a way to stop it.
        let mut run_h = RUN_H;
        let run = (self.field.run_open && working.is_some() && !focused).then(|| {
            let (id, what) = working.clone().unwrap_or_default();
            let asked = self
                .running
                .as_ref()
                .map(|r| r.view.asked.clone())
                .unwrap_or_default();
            // One line of question or two: the panel is only as tall as it.
            if asked.chars().count() as f32 * 7.8 < width - 48. {
                run_h -= 22.;
            }
            div()
                .flex()
                .flex_none()
                .flex_col()
                .gap(space::S3)
                .h(px(run_h))
                .px(px(16.))
                .pt(space::S5)
                .child(
                    div()
                        .text_step(text::MICRO)
                        .medium()
                        .text_color(p.ink_faint)
                        .child("YOU ASKED"),
                )
                .child(
                    div()
                        .text_step(text::BODY)
                        .text_color(p.ink)
                        .line_clamp(2)
                        .child(asked),
                )
                .child(
                    div()
                        .mt(space::S2)
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(space::S4)
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(space::S3)
                                .min_w_0()
                                .child(StateDot::new(AgentState::Working))
                                .child(
                                    div()
                                        .min_w_0()
                                        .one_line()
                                        .text_step(text::SMALL)
                                        .text_color(p.ink_soft)
                                        .child(what),
                                ),
                        )
                        .child(
                            zephium_ui::Button::new("field-stop", "Stop")
                                .leading(IconName::Stop)
                                .size(zephium_ui::ButtonSize::Small)
                                .kind(zephium_ui::ButtonKind::Secondary)
                                .on_click({
                                    let shell = cx.entity().downgrade();
                                    move |window, cx| {
                                        let _ = shell.update(cx, |this, cx| {
                                            this.field.run_open = false;
                                            this.run_intent(
                                                super::answer::RunIntent::Stop(id),
                                                window,
                                                cx,
                                            );
                                        });
                                    }
                                }),
                        ),
                )
        });

        // The keys that work here, at the foot of the opened field.
        let hint = |k: &'static str, what: &'static str| {
            div()
                .flex()
                .items_center()
                .gap(space::S2)
                .child(Keys(k.into()))
                .child(what)
        };
        let footer = rows.is_some().then(|| {
            let open_word = match self.field.rows.get(self.field.highlight).map(|r| &r.pick) {
                Some(Pick::Agent(_)) => "Ask",
                Some(Pick::Search { .. }) => "Search",
                Some(Pick::Note(_)) => "Write",
                Some(Pick::Workflow(_) | Pick::Record) => "Run",
                _ => "Open",
            };
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_between()
                .h(px(FOOT_H))
                .px(px(16.))
                .border_t_1()
                .border_color(p.line)
                .text_step(text::MICRO)
                .text_color(p.ink_faint)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(space::S5)
                        .child(hint("↵", open_word))
                        .child(hint("↑↓", "Move")),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(space::S5)
                        .when(can_ask, |el| el.child(hint("Tab", "Search or agent")))
                        .child(hint("Esc", "Close")),
                )
        });

        let n = if rows.is_some() {
            self.field.rows.len()
        } else {
            0
        };
        let opened = rows.is_some() || run.is_some() || switch.is_some();
        let total = FIELD_H
            + if opened { 1. } else { 0. }
            + if switch.is_some() { SWITCH_H } else { 0. }
            + if n > 0 {
                n as f32 * ROW_H + (n as f32 - 1.) * ROW_GAP + ROWS_PAD * 2.
            } else {
                0.
            }
            + if run.is_some() { run_h } else { 0. }
            + if footer.is_some() { FOOT_H } else { 0. };
        self.field_h.set(total, look.reduce_motion);
        if self.field_h.step() || beat.is_some() {
            window.request_animation_frame();
        }
        let height = self.field_h.value().max(FIELD_H);
        // The panel's contents arrive with the surface that carries them.
        let shown = if total > FIELD_H + 0.5 {
            ((height - FIELD_H) / (total - FIELD_H)).clamp(0., 1.)
        } else {
            0.
        };

        let fill = if dark { p.raised } else { p.surface };
        let edge = if dark {
            p.line_strong
        } else {
            p.ink.opacity(0.09)
        };
        let lifted = focused || opened || self.field_h.moving();
        let quiet = over_page && !lifted;
        let sweep = beat.map(|t| (t / 1.6).fract());
        let (accent, alive) = (p.accent, p.alive);
        let shape = gpui::canvas(
            |_, _, _| {},
            move |b, _, window, _| {
                let radius = lerp(RADIUS, RADIUS_OPEN, shown);
                let body = gpui::Bounds::new(
                    gpui::point(b.origin.x, b.origin.y - px(radius)),
                    gpui::size(b.size.width, b.size.height + px(radius)),
                );
                let depth = if lifted {
                    look.depth(Elevation::Float)
                } else if quiet {
                    look.depth(Elevation::Rest)
                } else {
                    rest_depth(&look)
                };
                super::paint::shadows(window, body, px(radius), &depth);
                if let Some(path) = notch(b, radius, false) {
                    window.paint_path(path, fill);
                }
                if let Some(path) = notch(b, radius, true) {
                    window.paint_path(path, edge);
                }
                // While an agent works, light runs along the foot of the field.
                if let Some(phase) = sweep {
                    let bottom = b.origin.y + b.size.height - px(1.5);
                    let left = b.origin.x + px(radius);
                    let span = b.size.width - px(radius * 2.);
                    let seg = span * 0.42;
                    let at = left - seg + (span + seg) * phase;
                    let line =
                        gpui::Bounds::new(gpui::point(left, bottom), gpui::size(span, px(1.5)));
                    window.with_content_mask(Some(gpui::ContentMask { bounds: line }), |window| {
                        window.paint_quad(gpui::quad(
                            gpui::Bounds::new(gpui::point(at, bottom), gpui::size(seg, px(1.5))),
                            px(0.75),
                            gpui::linear_gradient(
                                90.,
                                gpui::linear_color_stop(accent.opacity(0.), 0.),
                                gpui::linear_color_stop(alive, 1.),
                            ),
                            px(0.),
                            gpui::transparent_black(),
                            Default::default(),
                        ));
                    });
                }
            },
        )
        .absolute()
        .top_0()
        .left(px(SHOULDER))
        .w(px(width))
        .h(px(height));

        let panel = div()
            .flex()
            .flex_col()
            .flex_none()
            .opacity(shown)
            .when(opened, |el| {
                el.child(div().mx(px(14.)).h(px(1.)).bg(p.line))
            })
            .children(switch)
            .children(rows)
            .children(run)
            .children(footer);

        let piece = div()
            .id("field")
            .key_context("Field")
            .absolute()
            .left(px(x - SHOULDER))
            .top_0()
            .w(px(width + SHOULDER * 2.))
            .h(px(height))
            .occlude()
            .child(shape)
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left(px(SHOULDER))
                    .w(px(width))
                    .h(px(height))
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .child(bar)
                    .child(panel),
            )
            .capture_key_down(cx.listener(Self::field_key))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, window, cx| {
                    if this.place != Place::Canvas && !this.field.focused(window, cx) {
                        this.edit_field(window, cx);
                    } else if working.is_some() && !this.field.focused(window, cx) {
                        this.field.run_open = !this.field.run_open;
                        cx.notify();
                    } else if !this.field.focused(window, cx) {
                        this.field.focus(window, cx);
                    }
                }),
            );

        let mut layer = div().absolute().top_0().left_0().size_full();
        // An empty workspace says where you are and offers a start, in the
        // middle of the canvas; it fades when the first card arrives, and
        // steps back while the field is open over it.
        let open = ((self.field_h.value() - FIELD_H) / 80.).clamp(0., 1.);
        let leaving = (1. - self.dock.value().clamp(0., 1.)) * (1. - 0.75 * open);
        if leaving > 0.01 && !over_page {
            layer = layer.child(self.welcome(w, h, leaving, empty, cx));
        }
        let layer = layer.child(piece);
        let bounds = gpui::Bounds::new(
            gpui::point(px(x - SHOULDER), px(0.)),
            gpui::size(px(width + SHOULDER * 2.), px(height + 24.)),
        );
        Some((layer.into_any_element(), bounds))
    }

    /// What an empty workspace shows in the middle of its canvas: where you
    /// are, what waits for you, what you were doing, and a few good starts.
    fn welcome(
        &self,
        w: f32,
        h: f32,
        fade: f32,
        empty: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = self.look;
        let p = look.palette;
        let col = (w - 96.).clamp(320., 760.);
        let left = ((w - col) / 2.).round();
        let items = self.today_items();
        // Today is named by its date; any other empty workspace by its name.
        let named = self
            .snap
            .canvas
            .as_ref()
            .filter(|c| c.workspace.day.is_none())
            .map(|c| c.workspace.title().to_owned());
        let title = named.clone().unwrap_or_else(today_line);
        let subtitle = if named.is_some() {
            "Nothing here yet. What you search, open or ask lands on this canvas."
        } else {
            "A new day. What you open or ask today lands here, and stays."
        };
        let lit = |i: usize| self.field.tile == Some(i);
        let section = |label: &'static str, count: Option<usize>| {
            div()
                .flex()
                .items_baseline()
                .gap(space::S3)
                .mb(space::S4)
                .child(
                    div()
                        .text_step(text::SMALL)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.ink_soft)
                        .child(label),
                )
                .children(count.map(|n| {
                    div()
                        .text_step(text::SMALL)
                        .text_color(p.ink_faint)
                        .child(n.to_string())
                }))
        };

        let mut body = div()
            .flex()
            .flex_col()
            .w(px(col))
            .child(
                div()
                    .text_size(text::DISPLAY.size)
                    .line_height(text::DISPLAY.line)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.ink)
                    .one_line()
                    .child(title),
            )
            .child(
                div()
                    .mt(space::S3)
                    .text_step(text::BODY)
                    .text_color(p.ink_soft)
                    .child(subtitle),
            );

        if empty {
            // What waits for you comes first.
            let waiting: Vec<(usize, super::places::TaskRow)> = items
                .iter()
                .enumerate()
                .filter_map(|(i, it)| match it {
                    TodayItem::Task(t) => self.places_task(*t).map(|row| (i, row)),
                    _ => None,
                })
                .collect();
            if !waiting.is_empty() {
                let n = waiting.len();
                body = body.child(
                    div()
                        .mt(px(36.))
                        .child(section("Needs you", Some(n)))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .rounded(radius::LG)
                                .bg(if look.is_dark() { p.surface } else { p.raised })
                                .border_1()
                                .border_color(p.line)
                                .shadow(look.depth(Elevation::Rest))
                                .overflow_hidden()
                                .children(waiting.into_iter().take(4).enumerate().map(
                                    |(k, (i, t))| {
                                        let id = t.id;
                                        let failed = t.state == super::places::TaskState::Failed;
                                        div()
                                            .id(("waits", id))
                                            .role(gpui::Role::Button)
                                            .aria_label(t.title.clone())
                                            .flex()
                                            .items_center()
                                            .gap(space::S5)
                                            .h(px(52.))
                                            .px(space::S6)
                                            .when(k > 0, |el| el.border_t_1().border_color(p.line))
                                            .cursor_pointer()
                                            .when(lit(i), |el| el.bg(p.selected))
                                            .hover(move |s| s.bg(p.hover))
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                this.field.tile = None;
                                                this.place_intent(
                                                    super::places::PlaceIntent::OpenTask(id),
                                                    window,
                                                    cx,
                                                );
                                            }))
                                            .child(StateDot::new(if failed {
                                                AgentState::Failed
                                            } else {
                                                AgentState::NeedsYou
                                            }))
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .flex()
                                                    .flex_col()
                                                    .child(
                                                        div()
                                                            .one_line()
                                                            .text_step(text::UI)
                                                            .medium()
                                                            .text_color(p.ink)
                                                            .child(t.title.clone()),
                                                    )
                                                    .child(
                                                        div()
                                                            .one_line()
                                                            .text_step(text::SMALL)
                                                            .text_color(p.ink_soft)
                                                            .child(t.detail.clone()),
                                                    ),
                                            )
                                            .children(t.workspace.map(|(_, name)| {
                                                div()
                                                    .flex_none()
                                                    .max_w(px(180.))
                                                    .one_line()
                                                    .text_step(text::SMALL)
                                                    .text_color(p.ink_faint)
                                                    .child(name)
                                            }))
                                            .child(
                                                Icon::new(IconName::ArrowRight)
                                                    .size(px(14.))
                                                    .color(p.ink_faint),
                                            )
                                    },
                                )),
                        ),
                );
            }

            // What you were doing, as pictures of each workspace.
            let continuing: Vec<(usize, WorkspaceId)> = items
                .iter()
                .enumerate()
                .filter_map(|(i, it)| match it {
                    TodayItem::Continue(w) => Some((i, *w)),
                    _ => None,
                })
                .collect();
            if !continuing.is_empty() {
                body = body.child(
                    div()
                        .mt(px(36.))
                        .child(section("Pick up where you left off", None))
                        .child(self.continue_tiles(&continuing, col, cx)),
                );
            }

            // A few things that work at once, each put in the field to send
            // or change. No tour.
            let starts: Vec<(usize, Start)> = items
                .iter()
                .enumerate()
                .filter_map(|(i, it)| match it {
                    TodayItem::Start(s) => Some((i, s.clone())),
                    _ => None,
                })
                .collect();
            let gap = 12.;
            let card_w = ((col - gap * 2.) / 3.).floor();
            body = body.child(
                div().mt(px(36.)).child(section("Start", None)).child(
                    div()
                        .flex()
                        .gap(px(gap))
                        .children(starts.into_iter().map(|(i, start)| {
                            let (icon, tone, kind) = match start.kind {
                                StartKind::Ask => {
                                    (IconName::Sparkles, Tile::Agent, "Ask the agent")
                                }
                                StartKind::Search => {
                                    (IconName::Search, Tile::Search, "Search the web")
                                }
                                StartKind::Open => (IconName::Globe, Tile::Plain, "Open the site"),
                                StartKind::Note => (IconName::Note, Tile::Plain, "Write a note"),
                            };
                            let on = lit(i);
                            let text = start.text.clone();
                            div()
                                .id(("start", i))
                                .role(gpui::Role::Button)
                                .aria_label(text.clone())
                                .w(px(card_w))
                                .h(px(104.))
                                .p(px(14.))
                                .flex()
                                .flex_col()
                                .justify_between()
                                .rounded(radius::XL)
                                .bg(if look.is_dark() { p.surface } else { p.raised })
                                .border_1()
                                .border_color(p.line)
                                .shadow(look.depth(if on {
                                    Elevation::Lifted
                                } else {
                                    Elevation::Rest
                                }))
                                .when(on, |el| el.shadow(look.focus_ring()))
                                .cursor_pointer()
                                .hover(move |s| s.border_color(p.line_strong))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.field.tile = None;
                                    this.take_start(&start, window, cx);
                                }))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(space::S3)
                                        .child(row_tile(icon.into(), tone, &look))
                                        .child(
                                            div()
                                                .text_step(text::SMALL)
                                                .text_color(p.ink_faint)
                                                .child(kind),
                                        ),
                                )
                                .child(
                                    div().h(px(38.)).flex().items_end().child(
                                        div()
                                            .text_step(text::UI)
                                            .medium()
                                            .text_color(p.ink)
                                            .line_clamp(2)
                                            .child(text),
                                    ),
                                )
                        })),
                ),
            );

            // The keys worth knowing, once, quietly.
            let keys_line = |k: SharedString, what: &'static str| {
                div()
                    .flex()
                    .items_center()
                    .gap(space::S3)
                    .child(Keys(k))
                    .child(what)
            };
            body = body.child(
                div()
                    .mt(px(32.))
                    .flex()
                    .flex_wrap()
                    .gap(space::S7)
                    .text_step(text::SMALL)
                    .text_color(p.ink_faint)
                    .child(keys_line(super::side::keys("L"), "Search, open or ask"))
                    .child(keys_line(
                        super::side::keys("\\"),
                        "Show or hide the sidebar",
                    ))
                    .child(keys_line("↓".into(), "Choose from here")),
            );
        }

        let top = (h * 0.15).clamp(72., 150.);
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .child(
                div()
                    .absolute()
                    .left(px(left))
                    .top(px(top))
                    .opacity(fade)
                    .child(body),
            )
            .into_any_element()
    }

    /// Everything an empty workspace offers, in the order the arrow keys
    /// walk it.
    pub(super) fn today_items(&self) -> Vec<TodayItem> {
        let mut items = Vec::new();
        let workspace = self
            .snap
            .canvas
            .as_ref()
            .filter(|c| c.workspace.day.is_none())
            .map(|c| c.workspace.title().to_owned());
        let day = workspace.is_none();
        // A name nobody chose says nothing to start from.
        let named = workspace.filter(|n| !n.starts_with("New workspace"));
        if day {
            items.extend(
                self.places_waiting()
                    .into_iter()
                    .take(4)
                    .map(TodayItem::Task),
            );
            items.extend(self.continue_list().into_iter().map(TodayItem::Continue));
        }
        let starts = match named {
            Some(name) => vec![
                Start {
                    kind: StartKind::Search,
                    text: format!("Search for {name}").into(),
                },
                Start {
                    kind: StartKind::Ask,
                    text: format!("What should I know about {name}?").into(),
                },
                Start {
                    kind: StartKind::Note,
                    text: format!("Notes on {name}").into(),
                },
            ],
            None => vec![
                Start {
                    kind: StartKind::Ask,
                    text: "Best espresso machine under $300?".into(),
                },
                Start {
                    kind: StartKind::Search,
                    text: "Weekend in Lisbon in March".into(),
                },
                Start {
                    kind: StartKind::Open,
                    text: "wikipedia.org".into(),
                },
            ],
        };
        items.extend(starts.into_iter().map(TodayItem::Start));
        items
    }

    /// Takes one of an empty workspace's offers.
    pub(super) fn take_item(
        &mut self,
        item: TodayItem,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.field.tile = None;
        match item {
            TodayItem::Task(id) => {
                self.place_intent(super::places::PlaceIntent::OpenTask(id), window, cx)
            }
            TodayItem::Continue(w) => self.switch_workspace(w, window, cx),
            TodayItem::Start(start) => self.take_start(&start, window, cx),
        }
    }

    fn take_start(&mut self, start: &Start, window: &mut Window, cx: &mut Context<Self>) {
        match start.kind {
            StartKind::Note => self.new_note(start.text.to_string(), window, cx),
            _ => self.type_in_field(&start.text, window, cx),
        }
    }

    /// The open card's mark and address, as the field shows it at rest: the
    /// site plain, the rest of the address quieter.
    fn address_of(&self, id: CardId) -> Option<(Glyph, SharedString, SharedString)> {
        let card = self.card(id)?;
        let page = matches!(card.kind, CardKind::Page(_));
        let b = self.board.borrow();
        let site = b.faces.get(&id).and_then(|f| f.site.clone());
        let glyph = b
            .icon(id, site.as_deref())
            .map(Glyph::Image)
            .unwrap_or_else(|| card_icon(card.kind).into());
        let url = self
            .info
            .get(&id)
            .map(|i| i.url.clone())
            .unwrap_or_default();
        let plain = || Some((glyph.clone(), card.title.clone().into(), "".into()));
        if !page {
            return plain();
        }
        let Some(pretty) = super::view::pretty_url(&url) else {
            return plain();
        };
        let cut = pretty.find('/').unwrap_or(pretty.len());
        let (host, rest) = pretty.split_at(cut);
        Some((glyph, host.to_owned().into(), rest.to_owned().into()))
    }
}

/// Height of the field at rest.
pub(super) const FIELD_H: f32 = 40.;
/// Height of one suggestion.
const ROW_H: f32 = 38.;
const ROW_GAP: f32 = 2.;
const ROWS_PAD: f32 = 6.;
const SWITCH_H: f32 = 42.;
const FOOT_H: f32 = 32.;
const RUN_H: f32 = 132.;
/// The curve where the field meets the top edge.
const SHOULDER: f32 = 16.;
const RADIUS: f32 = 14.;
const RADIUS_OPEN: f32 = 18.;

/// The field's outline: joined to the top edge by two inward curves, round
/// at its foot. With `stroke`, only its visible edge as a hairline. The
/// curves are a little flatter than a circle's, so they meet the straight
/// edges without a visible break.
fn notch(b: gpui::Bounds<gpui::Pixels>, radius: f32, stroke: bool) -> Option<gpui::Path> {
    let (x, y) = (f32::from(b.origin.x), f32::from(b.origin.y));
    let (w, h) = (f32::from(b.size.width), f32::from(b.size.height));
    let r = radius.min(h / 2.).min(w / 2.);
    let s = SHOULDER;
    let k = 0.62;
    let pt = |a: f32, b: f32| gpui::point(px(a), px(b));
    let mut path = if stroke {
        gpui::PathBuilder::stroke(px(1.))
    } else {
        gpui::PathBuilder::fill()
    };
    path.move_to(pt(x - s, y));
    path.cubic_bezier_to(pt(x, y + s), pt(x - s + s * k, y), pt(x, y + s - s * k));
    path.line_to(pt(x, y + h - r));
    path.cubic_bezier_to(
        pt(x + r, y + h),
        pt(x, y + h - r + r * k),
        pt(x + r - r * k, y + h),
    );
    path.line_to(pt(x + w - r, y + h));
    path.cubic_bezier_to(
        pt(x + w, y + h - r),
        pt(x + w - r + r * k, y + h),
        pt(x + w, y + h - r + r * k),
    );
    path.line_to(pt(x + w, y + s));
    path.cubic_bezier_to(
        pt(x + w + s, y),
        pt(x + w, y + s - s * k),
        pt(x + w + s - s * k, y),
    );
    if !stroke {
        path.close();
    }
    path.build().ok()
}

/// The field at rest: a close contact shadow and a wide soft one, so it
/// hangs from the edge instead of floating over the canvas.
fn rest_depth(look: &zephium_ui::Look) -> Vec<gpui::BoxShadow> {
    let k = if look.is_dark() { 2.6 } else { 1. };
    let s = |y: f32, blur: f32, spread: f32, a: f32| gpui::BoxShadow {
        color: look.palette.shadow.opacity((a * k).min(0.5)),
        offset: gpui::point(px(0.), px(y)),
        blur_radius: px(blur),
        spread_radius: px(spread),
        inset: false,
    };
    vec![
        s(1., 2., 0., 0.04),
        s(6., 18., -4., 0.07),
        s(14., 40., -12., 0.06),
    ]
}

#[derive(Clone, Copy, PartialEq)]
enum Tile {
    Agent,
    Search,
    Plain,
}

/// A suggestion's mark on a small tile that says what kind of thing it is.
fn row_tile(glyph: Glyph, kind: Tile, look: &zephium_ui::Look) -> AnyElement {
    let p = look.palette;
    let dark = look.is_dark();
    let tile = div()
        .flex_none()
        .size(px(26.))
        .rounded(px(7.))
        .flex()
        .items_center()
        .justify_center();
    match (kind, glyph) {
        (_, Glyph::Image(image)) => tile
            .bg(if dark { p.ink.opacity(0.08) } else { p.surface })
            .border_1()
            .border_color(p.line)
            .child(Glyph::Image(image).render(px(16.), p.ink))
            .into_any_element(),
        (Tile::Agent, glyph) => tile
            .bg(gpui::linear_gradient(
                135.,
                gpui::linear_color_stop(p.accent, 0.),
                gpui::linear_color_stop(p.alive, 1.),
            ))
            .child(glyph.render(px(14.), gpui::white()))
            .into_any_element(),
        (Tile::Search, glyph) => tile
            .bg(p.accent_soft)
            .child(glyph.render(px(14.), p.accent_ink))
            .into_any_element(),
        (Tile::Plain, glyph) => tile
            .bg(if dark { p.ink.opacity(0.07) } else { p.sunken })
            .child(glyph.render(px(14.), p.ink_soft))
            .into_any_element(),
    }
}

/// An agent at work, as one mark: a point of the living colour inside a
/// ring that breathes. Still under reduced motion.
fn working_mark(look: &zephium_ui::Look, beat: Option<f32>, waiting: bool) -> AnyElement {
    let p = look.palette;
    if waiting {
        return div()
            .flex_none()
            .size(px(18.))
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .size(px(16.))
                    .rounded_full()
                    .bg(p.warning_soft)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(div().size(px(8.)).rounded_full().bg(p.warning)),
            )
            .into_any_element();
    }
    let t = beat.map_or(0.5, |t| (t * std::f32::consts::TAU / 1.8).sin() * 0.5 + 0.5);
    div()
        .flex_none()
        .size(px(18.))
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .size(px(12. + 6. * t))
                .rounded_full()
                .bg(p.alive.opacity(0.10 + 0.12 * (1. - t)))
                .flex()
                .items_center()
                .justify_center()
                .child(div().size(px(8.)).rounded_full().bg(gpui::linear_gradient(
                    135.,
                    gpui::linear_color_stop(p.accent, 0.),
                    gpui::linear_color_stop(p.alive, 1.),
                ))),
        )
        .into_any_element()
}

impl Shell {
    /// Workspaces worth going back to from an empty Today, latest first.
    pub(super) fn continue_list(&self) -> Vec<WorkspaceId> {
        let mut list: Vec<_> = self
            .snap
            .active
            .iter()
            .filter(|w| Some(w.id) != self.workspace())
            .map(|w| (w.changed, w.id))
            .collect();
        list.sort_by(|a, b| b.cmp(a));
        list.into_iter()
            .map(|(_, id)| id)
            .filter(|id| !self.peek(*id).cards.is_empty())
            .take(3)
            .collect()
    }

    fn continue_tiles(
        &self,
        list: &[(usize, WorkspaceId)],
        width: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = self.look;
        let p = look.palette;
        let gap = 12.;
        let tile_w = ((width - gap * 2.) / 3.).floor();
        let tiles = list.iter().map(|&(i, w)| {
            let peek = self.peek(w);
            let lit = self.field.tile == Some(i);
            let count = match peek.cards.len() {
                1 => "1 card".to_string(),
                n => format!("{n} cards"),
            };
            let cards = peek.cards.clone();
            div()
                .id(("continue", w))
                .role(gpui::Role::Button)
                .aria_label(SharedString::from(peek.name.clone()))
                .w(px(tile_w))
                .flex()
                .flex_col()
                .rounded(radius::XL)
                .bg(if look.is_dark() { p.surface } else { p.raised })
                .border_1()
                .border_color(p.line)
                .overflow_hidden()
                .shadow(look.depth(if lit {
                    Elevation::Lifted
                } else {
                    Elevation::Rest
                }))
                .when(lit, |el| el.shadow(look.focus_ring()))
                .cursor_pointer()
                .hover(move |s| s.border_color(p.line_strong))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.field.tile = None;
                    this.switch_workspace(w, window, cx);
                }))
                .child(
                    div()
                        .h(px((tile_w * 0.56).round()))
                        .bg(if look.is_dark() { p.sunken } else { p.ground })
                        .border_b_1()
                        .border_color(p.line)
                        .child(
                            gpui::canvas(
                                |_, _, _| {},
                                move |area, _, window, cx| {
                                    super::side::paint_cover(area, &cards, &look, window, cx)
                                },
                            )
                            .size_full(),
                        ),
                )
                .child(
                    div()
                        .px(px(14.))
                        .py(px(11.))
                        .flex()
                        .items_baseline()
                        .justify_between()
                        .gap(space::S3)
                        .child(
                            div()
                                .min_w_0()
                                .one_line()
                                .text_step(text::UI)
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(p.ink)
                                .child(peek.name.clone()),
                        )
                        .child(
                            div()
                                .flex_none()
                                .text_step(text::SMALL)
                                .text_color(p.ink_faint)
                                .child(count),
                        ),
                )
        });
        div().flex().gap(px(gap)).children(tiles).into_any_element()
    }
}

/// One offer of an empty workspace.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum TodayItem {
    Task(u64),
    Continue(WorkspaceId),
    Start(Start),
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Start {
    kind: StartKind,
    text: SharedString,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum StartKind {
    Ask,
    Search,
    Open,
    Note,
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn path_of(url: &str) -> String {
    url::Url::parse(url)
        .ok()
        .map(|u| u.path().trim_end_matches('/').to_owned())
        .unwrap_or_default()
}

pub fn card_icon(kind: CardKind) -> IconName {
    match kind {
        CardKind::Search(_) | CardKind::Page(_) => IconName::Globe,
        CardKind::Note(_) => IconName::Note,
        CardKind::Image(_) => IconName::Image,
        CardKind::File(_) => IconName::File,
    }
}

/// The day, as a person says it.
fn today_line() -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    let days = now.div_euclid(86_400);
    let (y, m, d) = civil(days);
    let weekday = [
        "Thursday",
        "Friday",
        "Saturday",
        "Sunday",
        "Monday",
        "Tuesday",
        "Wednesday",
    ][days.rem_euclid(7) as usize];
    let month = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ][(m - 1) as usize];
    let _ = y;
    format!("{weekday}, {d} {month}")
}

/// Days since 1970-01-01 to a calendar date.
pub fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}
