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
use zephium_ui::look::{radius, space, text, Elevation};
use zephium_ui::style::TextStyled;
use zephium_ui::{Glyph, Icon, IconName};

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
}

impl FieldState {
    pub fn new(window: &mut Window, cx: &mut Context<Shell>, subs: &mut Vec<Subscription>) -> Self {
        let input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Search or type an address"));
        subs.push(cx.subscribe_in(&input, window, Shell::field_event));
        Self {
            input,
            target: Target::New,
            rows: Vec::new(),
            highlight: 0,
            tile: None,
            shown: false,
            mode: None,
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
        let tiles = self.continue_list().len();
        let key = e.keystroke.key.as_str();
        if n == 0 && tiles > 0 && self.field.text(cx).is_empty() && self.place == Place::Canvas {
            let tile = self.field.tile;
            let next = match (key, tile) {
                ("down", None) => Some(Some(0)),
                ("up", Some(_)) => Some(None),
                ("right", Some(i)) => Some(Some((i + 1).min(tiles - 1))),
                ("left", Some(i)) => Some(Some(i.saturating_sub(1))),
                ("enter", Some(i)) => {
                    if let Some(w) = self.continue_list().get(i).copied() {
                        self.field.tile = None;
                        self.switch_workspace(w, window, cx);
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
            if key == "enter" && tile.is_some() {
                cx.stop_propagation();
                return;
            }
        }
        if key == "tab" && self.offers_modes() {
            let now = self.field_mode(cx);
            let i = Mode::ALL.iter().position(|m| *m == now).unwrap_or(0);
            let step = if e.keystroke.modifiers.shift {
                Mode::ALL.len() - 1
            } else {
                1
            };
            self.field.mode = Some(Mode::ALL[(i + step) % Mode::ALL.len()]);
            self.field.highlight = 0;
            cx.stop_propagation();
            cx.notify();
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

    /// The field and its suggestions, placed in the content area of `w` by `h`.
    pub(super) fn render_field(
        &mut self,
        w: f32,
        h: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<(AnyElement, gpui::Bounds<gpui::Pixels>)> {
        let look = self.look;
        let p = look.palette;
        let over_page = self.place != Place::Canvas;
        if over_page && !self.field.shown {
            return None;
        }
        // Leaving the middle goes in order: the date and tiles leave first,
        // then the field travels, then the new card appears.
        let raw = if over_page {
            1.
        } else {
            self.dock.value().clamp(0., 1.)
        };
        let d = if over_page || self.dock.target() < 0.5 {
            raw
        } else {
            ((raw - 0.18) / 0.62).clamp(0., 1.)
        };
        let leaving = if self.dock.target() < 0.5 {
            1. - raw
        } else {
            (1. - raw / 0.2).clamp(0., 1.)
        };
        let focused = self.field.focused(window, cx);
        let width = if over_page {
            (w - 48.).min(620.)
        } else {
            (w - 48.).min(lerp(600., 520., d))
        };
        let height = lerp(54., 44., d);
        let x = (w - width) / 2.;
        let y = if over_page {
            6.
        } else {
            lerp(h * 0.4 - height / 2., h - height - 22., d)
        };
        let below = over_page || d < 0.5;
        let empty = self.field.text(cx).is_empty();
        let corner = px(lerp(16., 14., d));
        let shortcut: SharedString = if cfg!(target_os = "macos") {
            "⌘L"
        } else {
            "Ctrl L"
        }
        .into();

        let bar = div()
            .flex()
            .items_center()
            .gap(space::S4)
            .h(px(height))
            .pl(px(lerp(20., 16., d)))
            .pr(space::S4)
            .child(
                Icon::new(IconName::Search)
                    .size(px(lerp(18., 16., d)))
                    .color(if focused { p.ink_soft } else { p.ink_faint }),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_color(if focused || over_page {
                        p.ink
                    } else {
                        p.ink_soft
                    })
                    .child(
                        Input::new(&self.field.input)
                            .appearance(false)
                            .px_0()
                            .py_0()
                            .h(px(26.))
                            .text_size(px(lerp(17., 14.5, d))),
                    ),
            )
            // Words left behind stay, quiet, with a way to clear them.
            .when(!focused && !empty && !over_page, |el| {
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
            .when(!focused && empty && d > 0.5, |el| {
                el.child(
                    div()
                        .flex_none()
                        .text_step(text::MICRO)
                        .text_color(p.ink_faint)
                        .child(shortcut),
                )
            });

        let modes = self.offers_modes().then(|| {
            let now = self.field_mode(cx);
            div()
                .flex()
                .items_center()
                .gap(px(1.))
                .px(space::S3)
                .pt(space::S2)
                .children(Mode::ALL.iter().map(|m| {
                    let on = *m == now;
                    let m = *m;
                    div()
                        .id(SharedString::from(format!("mode-{}", m.name())))
                        .role(gpui::Role::RadioButton)
                        .aria_label(SharedString::from(m.name()))
                        .aria_selected(on)
                        .h(px(24.))
                        .px(space::S3)
                        .flex()
                        .items_center()
                        .rounded(radius::FULL)
                        .text_step(text::SMALL)
                        .cursor_pointer()
                        .when(on, |el| {
                            el.bg(p.selected)
                                .text_color(p.ink)
                                .font_weight(FontWeight::MEDIUM)
                        })
                        .when(!on, |el| {
                            el.text_color(p.ink_faint)
                                .hover(move |s| s.bg(p.hover).text_color(p.ink_soft))
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.field.mode = Some(m);
                            cx.notify();
                        }))
                        .child(m.name())
                }))
        });
        let search_detail: Option<SharedString> = self
            .offers_modes()
            .then(|| format!("Search {}", self.field_mode(cx).name().to_lowercase()).into());
        let rows = (!self.field.rows.is_empty()).then(|| {
            div()
                .flex()
                .flex_col()
                .p(space::S2)
                .when(below, |el| el.border_t_1())
                .when(!below, |el| el.border_b_1())
                .border_color(p.line)
                .children(modes)
                .children(self.field.rows.iter().enumerate().map(|(i, row)| {
                    let lit = i == self.field.highlight;
                    let pick = row.pick.clone();
                    div()
                        .id(("pick", i))
                        .flex()
                        .items_center()
                        .gap(space::S4)
                        .h(px(34.))
                        .px(space::S4)
                        .rounded(radius::MD)
                        .when(lit, |el| el.bg(p.hover))
                        .cursor_pointer()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.pick(pick.clone(), window, cx);
                            }),
                        )
                        .child(row.glyph.clone().render(px(16.), p.ink_soft))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .one_line()
                                .text_step(text::UI)
                                .text_color(p.ink)
                                .when(lit, |el| el.font_weight(FontWeight::MEDIUM))
                                .child(row.title.clone()),
                        )
                        .child(
                            div()
                                .flex_none()
                                .text_step(text::SMALL)
                                .text_color(p.ink_faint)
                                .child(match (&search_detail, i) {
                                    (Some(d), 0) => d.clone(),
                                    _ => row.detail.clone(),
                                }),
                        )
                }))
        });
        let n = rows.as_ref().map_or(0, |_| self.field.rows.len());
        let total = height
            + if n > 0 { n as f32 * 34. + 9. } else { 0. }
            + if n > 0 && self.offers_modes() {
                28.
            } else {
                0.
            };
        let top = if below { y } else { y - (total - height) };

        let panel = div()
            .id("field")
            .key_context("Field")
            .absolute()
            .left(px(x))
            .top(px(top))
            .w(px(width))
            .flex()
            .flex_col()
            .rounded(corner)
            .bg(if look.is_dark() { p.raised } else { p.surface })
            .border_1()
            .border_color(if look.is_dark() {
                p.line
            } else {
                p.line_strong.opacity(0.6)
            })
            .shadow(look.depth(if focused || d < 0.5 {
                Elevation::Float
            } else {
                Elevation::Lifted
            }))
            .occlude()
            .capture_key_down(cx.listener(Self::field_key))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    if !this.field.focused(window, cx) {
                        this.field.focus(window, cx);
                    }
                }),
            )
            .map(|el| {
                if below {
                    el.child(bar).children(rows)
                } else {
                    el.children(rows).child(bar)
                }
            });

        let mut layer = div().absolute().top_0().left_0().size_full().child(panel);
        // The date and tiles stay where they were and fade, never riding
        // along with the field across a card.
        let rest_y = h * 0.4 - 54. / 2.;
        let rest_w = (w - 48.).min(600.);
        let rest_x = (w - rest_w) / 2.;
        // Today is named by its date; any other empty workspace by its name.
        let named = self
            .snap
            .canvas
            .as_ref()
            .filter(|c| c.workspace.day.is_none())
            .map(|c| c.workspace.title().to_owned());
        if leaving > 0. && !over_page {
            let fade = leaving;
            let today = named.clone().unwrap_or_else(today_line);
            layer = layer.child(
                div()
                    .absolute()
                    .left(px(rest_x))
                    .w(px(rest_w))
                    .top(px(rest_y - 40.))
                    .flex()
                    .justify_center()
                    .opacity(fade)
                    .text_size(px(if named.is_some() { 20. } else { 15. }))
                    .font_weight(if named.is_some() {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::MEDIUM
                    })
                    .text_color(if named.is_some() { p.ink } else { p.ink_soft })
                    .child(today),
            );
        }
        if leaving > 0. && !over_page && empty {
            let list = if named.is_some() {
                vec![]
            } else {
                self.continue_list()
            };
            if !list.is_empty() {
                layer = layer.child(self.continue_tiles(
                    &list,
                    rest_x,
                    rest_w,
                    rest_y + 54. + 36.,
                    leaving,
                    cx,
                ));
            } else {
                layer = layer.child(self.starters(
                    named.as_deref(),
                    (rest_x, rest_w, rest_y + 54. + 24.),
                    leaving,
                    cx,
                ));
            }
        }
        let bounds = gpui::Bounds::new(
            gpui::point(px(x), px(top)),
            gpui::size(px(width), px(total)),
        );
        Some((layer.into_any_element(), bounds))
    }
}

impl Shell {
    /// What a first, empty screen offers: a few things that work at once,
    /// each put in the field to send or change. No tour.
    fn starters(
        &self,
        named: Option<&str>,
        (x, width, y): (f32, f32, f32),
        fade: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = self.look;
        let p = look.palette;
        let list: Vec<(IconName, String)> = match named {
            Some(name) => vec![
                (
                    IconName::Search,
                    format!("Search for {}", name.to_lowercase()),
                ),
                (
                    IconName::Sparkles,
                    format!("What should I know about {}?", name.to_lowercase()),
                ),
            ],
            None => vec![
                (
                    IconName::Sparkles,
                    "Best espresso machine under $300?".into(),
                ),
                (IconName::Search, "Weekend in Lisbon in March".into()),
                (IconName::Globe, "wikipedia.org".into()),
            ],
        };
        div()
            .absolute()
            .left(px(x))
            .top(px(y))
            .w(px(width))
            .opacity(fade)
            .flex()
            .flex_col()
            .items_center()
            .gap(space::S4)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .justify_center()
                    .gap(space::S2)
                    .children(list.into_iter().enumerate().map(|(i, (icon, text))| {
                        let fill = text.clone();
                        div()
                            .id(("starter", i))
                            .role(gpui::Role::Button)
                            .aria_label(SharedString::from(text.clone()))
                            .h(px(32.))
                            .px(space::S4)
                            .rounded(px(16.))
                            .bg(if look.is_dark() { p.surface } else { p.raised })
                            .border_1()
                            .border_color(p.line)
                            .flex()
                            .items_center()
                            .gap(space::S2)
                            .cursor_pointer()
                            .hover(move |s| s.border_color(p.line_strong))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.type_in_field(&fill, window, cx);
                            }))
                            .child(Icon::new(icon).size(px(14.)).color(p.ink_faint))
                            .child(
                                div()
                                    .text_step(text::SMALL)
                                    .text_color(p.ink_soft)
                                    .child(text),
                            )
                    })),
            )
            .child(
                div()
                    .text_step(text::SMALL)
                    .text_color(p.ink_faint)
                    .child(match named {
                        Some(_) => "Search, open a page or ask. Whatever you find stays here.",
                        None => "Search, open a page or ask a question. Every answer shows where it came from.",
                    }),
            )
            .into_any_element()
    }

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
        list: &[WorkspaceId],
        x: f32,
        width: f32,
        y: f32,
        fade: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = self.look;
        let p = look.palette;
        let gap = 14.;
        let n = list.len() as f32;
        let tile_w = ((width - gap * (3. - 1.)) / 3.).floor();
        let row_w = tile_w * n + gap * (n - 1.);
        let tiles = list.iter().enumerate().map(|(i, w)| {
            let peek = self.peek(*w);
            let lit = self.field.tile == Some(i);
            let count = match peek.cards.len() {
                1 => "1 card".to_string(),
                n => format!("{n} cards"),
            };
            let cards = peek.cards.clone();
            let w = *w;
            div()
                .id(("continue", w))
                .role(gpui::Role::Button)
                .aria_label(SharedString::from(peek.name.clone()))
                .w(px(tile_w))
                .flex()
                .flex_col()
                .gap(px(8.))
                .cursor_pointer()
                .group("continue")
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.field.tile = None;
                    this.switch_workspace(w, window, cx);
                }))
                .child(
                    div()
                        .h(px(tile_w * 0.58))
                        .rounded(radius::LG)
                        .bg(if look.is_dark() { p.sunken } else { p.surface })
                        .border_1()
                        .border_color(p.line)
                        .overflow_hidden()
                        .shadow(look.depth(if lit {
                            Elevation::Lifted
                        } else {
                            Elevation::Rest
                        }))
                        .when(lit, |el| el.shadow(look.focus_ring()))
                        .hover(move |s| s.border_color(p.line_strong))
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
                        .px(px(2.))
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
        div()
            .absolute()
            .left(px(x + (width - row_w) / 2.))
            .top(px(y))
            .w(px(row_w))
            .opacity(fade)
            .flex()
            .gap(px(gap))
            .children(tiles)
            .into_any_element()
    }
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
