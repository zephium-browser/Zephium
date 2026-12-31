use std::rc::Rc;
use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, img, px, AnyElement, App, Div, ElementId, Hsla, InteractiveElement, IntoElement,
    MouseButton, ParentElement, Pixels, RenderImage, RenderOnce, Role, SharedString,
    StatefulInteractiveElement, Styled, StyledImage as _, Window,
};

use super::slip::Place;
use super::{held, Handler, Held, Lead, Name, Pointer, RunState, Touch, Typed, Warm};
use crate::material::{edge_layer, focus_ring, stem, Branch, Reach, Relief};
use crate::movement::{arrival, Spring};
use crate::sign::{Glyph, Sign};
use crate::tokens::{line, opacity, radius, size, space, text, ActiveLook, Look};

/// How a row hangs on those above it: whether each stem goes on past it, and
/// whether that is the way to where you are.
#[derive(Clone, Default)]
pub(super) struct Twig {
    /// The stems of the rows further out, outermost first.
    pub passes: Vec<Option<bool>>,
    /// The stem it hangs on, as far as here.
    pub above: bool,
    pub branch: bool,
    pub below: Option<bool>,
}

impl Twig {
    pub fn depth(&self) -> usize {
        self.passes.len() + 1
    }

    fn draw(self) -> impl IntoElement {
        let left = size::indent() * self.depth() as f32;
        gpui::canvas(
            |_, _, _| (),
            move |bounds, _, window, cx| {
                let look = cx.look();
                let ink = |lit: bool| if lit { look.stem_lit } else { look.stem };
                let x = |depth: usize| bounds.left() + TabRow::inset(depth) + size::icon_m() / 2.;
                let (top, end) = (bounds.top(), bounds.bottom());
                let width = line::link();
                for (depth, lit) in self.passes.iter().enumerate() {
                    if let Some(lit) = lit {
                        stem(x(depth), top, end, width, ink(*lit), window);
                    }
                }
                let depth = self.passes.len();
                Branch {
                    x: x(depth),
                    top,
                    middle: bounds.center().y,
                    to: bounds.left() + TabRow::inset(depth + 1) - space::s4(),
                    bend: space::s6(),
                    width,
                    above: ink(self.above),
                    branch: ink(self.branch),
                    below: self.below.map(|lit| (ink(lit), end)),
                }
                .paint(window);
            },
        )
        .absolute()
        .top_0()
        .bottom_0()
        .left(-left)
        .w_full()
    }
}

/// Small status marks that remain visible beside a row's hover actions.
#[derive(Clone, Default)]
pub struct Indicators(pub Vec<(Sign, Option<Sign>, &'static str)>);
impl Indicators {
    pub fn draw(&self, side: Pixels, look: &Look) -> Option<AnyElement> {
        let first = self
            .0
            .iter()
            .find(|(_, mark, _)| mark.is_none())
            .or_else(|| {
                self.0
                    .iter()
                    .find(|(_, mark, _)| *mark == Some(Sign::Warning))
            })
            .or_else(|| self.0.first())?;
        let label = self
            .0
            .iter()
            .map(|(_, _, name)| *name)
            .collect::<Vec<_>>()
            .join(", ");
        Some(Self::mark(0, first.0, first.1, label, side, look))
    }

    /// A status without an action, in the same footprint as a device button.
    pub fn unknown(
        i: usize,
        sign: Sign,
        label: String,
        size: super::ButtonSize,
        look: &Look,
    ) -> impl IntoElement {
        div()
            .flex()
            .flex_none()
            .size(size.height())
            .items_center()
            .justify_center()
            .child(Self::mark(
                i,
                sign,
                Some(Sign::Warning),
                label,
                size.icon(),
                look,
            ))
    }

    fn mark(
        i: usize,
        sign: Sign,
        mark: Option<Sign>,
        label: String,
        side: Pixels,
        look: &Look,
    ) -> AnyElement {
        let muted = mark == Some(Sign::Pause);
        let ink = if muted {
            look.ink.tertiary
        } else {
            look.ink.primary
        };
        let glyph = Glyph::new(sign).size(side).color(ink);
        div()
            .id(("device-mark", i))
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .role(Role::Status)
            .aria_label(label.clone())
            .tooltip(move |_, cx| super::Tooltip::new(label.clone()).view(cx))
            .child(if muted {
                crossed(glyph, side, ink)
            } else {
                glyph.into_any_element()
            })
            .when(mark == Some(Sign::Warning), |el| {
                el.child(
                    div()
                        .absolute()
                        .bottom(-space::s2())
                        .right(-space::s2())
                        .rounded_full()
                        .bg(look.tone.overlay)
                        .child(Glyph::new(Sign::Warning).size(side * 0.7).color(ink)),
                )
            })
            .into_any_element()
    }
}

pub(super) fn crossed(glyph: Glyph, side: Pixels, ink: Hsla) -> AnyElement {
    div()
        .relative()
        .size(side)
        .child(glyph)
        .child(
            gpui::canvas(
                |_, _, _| (),
                move |bounds, _, window, _| {
                    let mut slash = gpui::PathBuilder::stroke(line::link());
                    slash.move_to(bounds.origin);
                    slash.line_to(bounds.bottom_right());
                    if let Ok(path) = slash.build() {
                        window.paint_path(path, ink);
                    }
                },
            )
            .absolute()
            .inset_0(),
        )
        .into_any_element()
}

/// A row of the sidebar: a workspace, or a card in the outline.
#[derive(IntoElement)]
pub struct TabRow {
    id: ElementId,
    name: SharedString,
    /// Its name for those who listen, where it needs more words.
    spoken: Option<SharedString>,
    lead: Option<Lead>,
    pub(super) indicators: Indicators,
    /// A few quiet words after the name.
    about: Option<SharedString>,
    /// The marks of what is folded away in it.
    marks: Vec<Lead>,
    /// Its picture, which makes it a taller row.
    cover: Option<Cover>,
    /// A count or a time at the end.
    end: Option<SharedString>,
    /// An agent works in it.
    run: Option<Lead>,
    chosen: bool,
    /// Where a group's arrow points; `None` for a row that holds nothing.
    open: Option<bool>,
    fold: Option<Handler>,
    hangs: Option<Twig>,
    strong: bool,
    /// The name only describes it.
    described: bool,
    editor: Option<AnyElement>,
    /// The list it is in has the keyboard for all its rows.
    in_list: bool,
    actions: Vec<AnyElement>,
    /// The list slides one slip under its rows, and this is where to tell it.
    place: Option<(Place, u128)>,
    held: Held,
    press: Option<Handler>,
    mates: Vec<Mate>,
}

held!(TabRow);

/// Another thing the same row stands for, like the page beside this one.
pub struct Mate {
    pub id: ElementId,
    pub lead: Lead,
    pub indicators: Indicators,
    pub name: SharedString,
    /// The person is in this one of them.
    pub front: bool,
    pub press: Option<Handler>,
}

impl Mate {
    fn draw(self, strong: Hsla, quiet: Hsla, look: &Look) -> AnyElement {
        let ink = if self.front { strong } else { quiet };
        div()
            .id(self.id)
            .flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .items_center()
            .gap(space::s8())
            .text_color(ink)
            .child(self.lead.draw(ink, look))
            .children(self.indicators.draw(size::icon_s(), look))
            .child(div().flex_1().min_w_0().child(Name::new(self.name)))
            .when_some(self.press, |el, press| {
                el.on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    press(window, cx);
                })
            })
            .into_any_element()
    }
}

impl TabRow {
    pub fn new(id: impl Into<ElementId>, name: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            spoken: None,
            lead: None,
            indicators: Default::default(),
            about: None,
            marks: Vec::new(),
            cover: None,
            end: None,
            run: None,
            chosen: false,
            open: None,
            fold: None,
            hangs: None,
            strong: false,
            described: false,
            editor: None,
            in_list: false,
            actions: Vec::new(),
            place: None,
            held: Held::default(),
            press: None,
            mates: Vec::new(),
        }
    }
    /// What else it stands for, each as wide as its own name.
    pub fn mates(mut self, mates: Vec<Mate>) -> Self {
        self.mates = mates;
        self
    }
    pub fn spoken(mut self, spoken: impl Into<SharedString>) -> Self {
        self.spoken = Some(spoken.into());
        self
    }
    pub fn lead(mut self, lead: Lead) -> Self {
        self.lead = Some(lead);
        self
    }
    pub fn sign(self, sign: Sign) -> Self {
        self.lead(Lead::Sign(sign))
    }
    pub fn end(mut self, end: impl Into<SharedString>) -> Self {
        self.end = Some(end.into());
        self
    }
    /// Says a little more after the name, as far as there is room.
    pub fn about(mut self, about: Option<SharedString>) -> Self {
        self.about = about;
        self
    }
    /// Its picture instead of a mark: a taller row, and what is said more
    /// stands under the name.
    pub fn cover(mut self, cover: Option<Cover>) -> Self {
        self.cover = cover;
        self
    }
    pub fn marks(mut self, marks: Vec<Lead>) -> Self {
        self.marks = marks;
        self
    }
    /// The state of an agent in it, at its end.
    /// Its state, as a mark or as who does it.
    pub fn run(mut self, run: Lead) -> Self {
        self.run = Some(run);
        self
    }
    pub fn chosen(mut self, chosen: bool) -> Self {
        self.chosen = chosen;
        self
    }
    /// A group, open or folded.
    pub fn group(mut self, open: bool) -> Self {
        self.open = Some(open);
        self
    }
    /// The arrow folds it by itself, and the row does something else.
    pub fn on_fold(mut self, fold: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.fold = Some(Rc::new(fold));
        self
    }
    /// Where what is in it begins.
    pub(super) fn inset(depth: usize) -> Pixels {
        space::s8() + size::indent() * depth as f32
    }

    /// Lies in another row, tied to it by a branch.
    pub(super) fn hangs(mut self, twig: Option<Twig>) -> Self {
        self.hangs = twig;
        self
    }
    /// The name at full strength while not chosen.
    pub fn strong(mut self) -> Self {
        self.strong = true;
        self
    }
    pub fn described(mut self) -> Self {
        self.described = true;
        self
    }
    /// What its name is written in, while it is renamed.
    pub fn editor(mut self, editor: AnyElement) -> Self {
        self.editor = Some(editor);
        self
    }
    pub fn in_list(mut self) -> Self {
        self.in_list = true;
        self
    }
    /// Small buttons that take the place of the end while the pointer is here.
    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.actions.push(action.into_any_element());
        self
    }
    pub fn place(mut self, place: &Place, row: u128) -> Self {
        self.place = Some((place.clone(), row));
        self
    }
    pub fn on_press(mut self, press: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.press = Some(Rc::new(press));
        self
    }

    /// Its name, or what its name is written in.
    fn words(editor: Option<AnyElement>, name: SharedString, look: &Look) -> Div {
        let words = div().flex_1().min_w_0();
        match editor {
            None => words.child(Name::new(name)),
            Some(editor) => words
                .flex()
                .items_center()
                .h(size::control_s())
                .mx(-space::s6())
                .px(space::s6())
                .rounded(radius::row())
                .bg(look.tone.well)
                .text_color(look.ink.primary)
                .relative()
                .child(editor)
                .child(focus_ring(radius::row(), look)),
        }
    }

    fn arrow(id: &ElementId, open: bool, fold: Option<Handler>, look: &Look) -> AnyElement {
        let arrow = Glyph::new(if open { Sign::Down } else { Sign::Next })
            .size(size::icon_s())
            .color(look.ink.tertiary);
        let Some(fold) = fold else {
            return arrow.into_any_element();
        };
        // As large as the row is high, so it is easy to hit.
        div()
            .id((id.clone(), "fold"))
            .role(Role::Button)
            .aria_label(if open { "Fold" } else { "Unfold" })
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(size::row())
            .mx((size::icon_s() - size::row()) / 2.)
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .on_click(move |_, window, cx| {
                cx.stop_propagation();
                fold(window, cx);
            })
            .child(arrow)
            .into_any_element()
    }
}

/// How high a row with a picture is, in plain rows.
pub(crate) const TALL: f32 = 1.6;

/// What something is known by at a glance: the sign somebody chose for it,
/// its picture, the mark of its site, or its first letter on a tone of its
/// own. The first there is counts.
#[derive(Clone)]
pub struct Cover {
    pub sign: Option<Sign>,
    pub picture: Option<Arc<RenderImage>>,
    pub mark: Option<Arc<RenderImage>>,
    pub letter: SharedString,
    /// Always the same for the same thing.
    pub tone: Hsla,
}

impl Cover {
    fn draw(self, look: &Look) -> AnyElement {
        let (side, round) = (size::row() + space::s2(), radius::row());
        div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(side)
            .rounded(round)
            .overflow_hidden()
            .map(|el| match self {
                Self {
                    sign: Some(sign), ..
                } => el.bg(look.fill.quiet).child(
                    Glyph::new(sign)
                        .size(size::icon_m())
                        .color(look.ink.secondary),
                ),
                Self {
                    picture: Some(picture),
                    ..
                } => el.child(
                    img(picture)
                        .size_full()
                        .rounded(round)
                        .object_fit(gpui::ObjectFit::Cover),
                ),
                Self {
                    mark: Some(mark), ..
                } => el
                    .bg(look.fill.quiet)
                    .child(img(mark).size(size::icon_m()).rounded(radius::mark())),
                Self { letter, tone, .. } => el
                    .bg(tone)
                    .step(text::label())
                    .text_color(crate::tokens::People::on())
                    .child(letter),
            })
            .child(edge_layer(round, look.edge(Relief::Raised, Reach::Control)))
            .relative()
            .into_any_element()
    }
}

/// What a row lies on: nothing, a breath of tone under the pointer, or a slip.
fn ground(slip: bool, chosen: bool, warm: Warm, look: &Look) -> Hsla {
    let none = gpui::transparent_black();
    let (away, over) = match (chosen, slip) {
        (true, true) => (look.fill.slip, look.fill.slip),
        (true, false) => (none, none),
        (false, _) => (none, look.fill.quiet.opacity(0.42)),
    };
    warm.tone(away, over, look.fill.quiet_pressed)
}

impl RenderOnce for TabRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let mut touch = Touch::new(&self.id, self.held, window, cx);
        if self.in_list {
            touch = touch.part();
        }
        let pointer = touch.pointer(cx);
        let warm = touch.warm(window, cx);
        let here = pointer != Pointer::Away;
        let ink = &look.ink;
        let inked = |strong: bool| {
            let rest = if strong { ink.primary } else { ink.name };
            warm.tone(rest, ink.primary, ink.primary)
        };
        let words = if self.described {
            ink.secondary
        } else {
            inked(self.chosen || self.strong)
        };
        let sign_ink = inked(self.chosen);
        let words = if self.mates.iter().any(|mate| mate.front) {
            ink.name
        } else {
            words
        };
        // A slip that slides is drawn by the list.
        let slip = self.chosen && self.place.is_none();
        let tone = ground(slip, self.chosen, warm, &look);
        // With the pointer here, the state of its agent is said in words.
        let no_actions = self.actions.is_empty();
        let depth = self.hangs.as_ref().map_or(0, Twig::depth);
        let end = match (&self.run, here) {
            (Some(Lead::Run(run) | Lead::By(run, _)), true) if self.actions.is_empty() => {
                Some(run.word().into())
            }
            (_, true) => None,
            (_, false) => self.end,
        };
        let tall = self.cover.is_some();
        let el = div()
            .id(self.id.clone())
            .role(Role::TreeItem)
            .aria_label(self.spoken.unwrap_or_else(|| self.name.clone()))
            .aria_level(depth + 1)
            .aria_selected(self.chosen)
            // The list has the keyboard; a screen reader follows the cursor.
            .when(self.held.focused && !touch.holds(window), |el| {
                el.aria_active_descendant()
            })
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(space::s8())
            .h(size::row() * if tall { TALL } else { 1. })
            .ml(size::indent() * depth as f32)
            .px(space::s8())
            .rounded(radius::groove())
            .bg(tone)
            .step(if self.chosen {
                text::label()
            } else {
                text::body()
            })
            .text_color(words)
            .when_some(self.open, |el, open| el.aria_expanded(open))
            .when_some(self.place.filter(|_| self.chosen), |el, (place, row)| {
                el.child(place.here(row))
            })
            .when(self.held.disabled, |el| el.opacity(opacity::disabled()))
            .children(self.hangs.map(Twig::draw))
            .map(|el| match (self.cover, self.lead) {
                (Some(cover), _) => el.child(cover.draw(&look)),
                (None, Some(lead)) => el.child(lead.draw(sign_ink, &look)),
                _ => el,
            })
            .map(|el| match self.about.filter(|_| self.editor.is_none()) {
                Some(about) if tall => el.child(
                    div().flex_1().min_w_0().child(Name::new(self.name)).child(
                        div()
                            .one_line()
                            .step(text::small())
                            // What waits for the person is a little brighter.
                            .text_color(match &self.run {
                                Some(Lead::By(RunState::Waiting, _)) => look.ink.secondary,
                                _ => look.ink.tertiary,
                            })
                            .child(about),
                    ),
                ),
                // The name whole, and of the rest what fits.
                Some(about) => el
                    .child(div().flex_none().max_w_full().child(self.name))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .one_line()
                            .text_color(look.ink.tertiary)
                            .child(about),
                    ),
                None => el.child(Self::words(self.editor, self.name, &look)),
            })
            .children(self.indicators.draw(size::icon_s(), &look))
            .children(
                self.mates
                    .into_iter()
                    .map(|mate| mate.draw(ink.primary, ink.name, &look)),
            )
            .when(here && !self.actions.is_empty(), |el| {
                el.child(
                    div()
                        .flex()
                        .flex_none()
                        .mr(-space::s4())
                        // A press on one of them is not a press on the row,
                        // nor on what holds it.
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .children(self.actions),
                )
            })
            .when(!self.marks.is_empty() && !(here && !no_actions), |el| {
                let marks = self.marks.into_iter();
                el.child(
                    div()
                        .flex()
                        .flex_none()
                        .gap(space::s2())
                        .opacity(0.8)
                        .children(marks.map(|mark| mark.draw(look.ink.tertiary, &look))),
                )
            })
            .when_some(end, |el, end| {
                el.child(
                    div()
                        .flex_none()
                        .step(text::caption())
                        .figures()
                        .max_w(size::card() / 3.)
                        .one_line()
                        .text_color(look.ink.tertiary)
                        .child(end),
                )
            })
            .when_some(self.run.filter(|_| !here || no_actions), |el, run| {
                el.child(run.draw(sign_ink, &look))
            })
            .when_some(self.open, |el, open| {
                el.child(Self::arrow(&self.id, open, self.fold, &look))
            })
            .when(touch.shows_focus(window), |el| {
                el.child(focus_ring(radius::groove(), &look))
            });
        touch.wire(el, self.press)
    }
}

/// Rows that fold away under the row that holds them.
#[derive(IntoElement)]
pub struct Fold {
    id: ElementId,
    open: bool,
    /// The height of everything in it.
    height: Pixels,
    rows: Vec<AnyElement>,
}

impl Fold {
    pub fn new(
        id: impl Into<ElementId>,
        open: bool,
        height: Pixels,
        rows: Vec<AnyElement>,
    ) -> Self {
        Self {
            id: id.into(),
            open,
            height,
            rows,
        }
    }
}

impl RenderOnce for Fold {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let open = self.open;
        let reduce = cx.look().reduce_motion;
        let height = if open { f32::from(self.height) } else { 0. };
        let response = crate::tokens::motion::fold();
        let state =
            window.use_keyed_state((self.id, "fold"), cx, |_, _| Spring::at(height, response));
        let now = cx.background_executor().now();
        let (shown, moving) = state.update(cx, |spring, _| {
            spring.aim(height, response, reduce);
            let moving = spring.step(now);
            (px(spring.value().max(0.)), moving)
        });
        let part = (shown / self.height.max(size::row())).min(1.);
        if moving {
            window.request_animation_frame();
        }
        div()
            .flex()
            .flex_col()
            .flex_none()
            .when(moving || !open, |el| {
                el.h(shown)
                    .overflow_hidden()
                    .opacity(arrival((shown / size::row()).min(1.), 0.))
            })
            .when(part > 0., |el| el.children(self.rows))
    }
}

/// A row of a list: what it is, a few words about it, and what can be done.
#[derive(IntoElement)]
pub struct ListRow {
    help: Option<SharedString>,
    stacked: bool,
    slim: bool,
    id: ElementId,
    name: SharedString,
    detail: Option<SharedString>,
    lead: Option<AnyElement>,
    end: Vec<AnyElement>,
    actions: Vec<AnyElement>,
    chosen: bool,
    /// The list slides one slip under its rows, and this is where to tell it.
    place: Option<(Place, u128)>,
    held: Held,
    press: Option<Handler>,
}

held!(ListRow);

impl ListRow {
    pub fn help(mut self, words: impl Into<SharedString>) -> Self {
        self.help = Some(words.into());
        self
    }
    pub fn stacked(mut self) -> Self {
        self.stacked = true;
        self
    }

    /// As tight as the rows of the tree, for a list beside it.
    pub fn slim(mut self, slim: bool) -> Self {
        self.slim = slim;
        self
    }

    pub fn stacked_height() -> Pixels {
        text::label().line + text::small().line + space::s16()
    }

    pub fn new(id: impl Into<ElementId>, name: impl Into<SharedString>) -> Self {
        Self {
            help: None,
            stacked: false,
            slim: false,
            id: id.into(),
            name: name.into(),
            detail: None,
            lead: None,
            end: Vec::new(),
            actions: Vec::new(),
            chosen: false,
            place: None,
            held: Held::default(),
            press: None,
        }
    }
    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(detail.into());
        self
    }
    pub fn lead(mut self, lead: impl IntoElement) -> Self {
        self.lead = Some(lead.into_any_element());
        self
    }
    /// What stands at the end, always.
    pub fn end(mut self, end: impl IntoElement) -> Self {
        self.end.push(end.into_any_element());
        self
    }
    /// What can be done, while the pointer or the keyboard is here.
    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.actions.push(action.into_any_element());
        self
    }
    pub fn chosen(mut self, chosen: bool) -> Self {
        self.chosen = chosen;
        self
    }
    pub fn place(mut self, place: &Place, row: u128) -> Self {
        self.place = Some((place.clone(), row));
        self
    }
    pub fn on_press(mut self, press: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.press = Some(Rc::new(press));
        self
    }
}

impl RenderOnce for ListRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let touch = Touch::new(&self.id, self.held, window, cx);
        let pointer = touch.pointer(cx);
        let here = pointer != Pointer::Away || self.chosen || touch.shows_focus(window);
        // A slip that slides is drawn by the list.
        let slip = self.chosen && self.place.is_none();
        let warm = touch.warm(window, cx);
        let tone = ground(slip, self.chosen, warm, &look);
        let inset = if self.slim {
            space::s8()
        } else {
            space::s8() + space::s2()
        };
        let el = div()
            .id(self.id)
            .role(Role::ListItem)
            .aria_label(self.help.clone().unwrap_or_else(|| self.name.clone()))
            .when_some(self.help, |el, help| {
                el.tooltip(move |_, cx| super::Tooltip::new(help.clone()).view(cx))
            })
            .aria_selected(self.chosen)
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(inset)
            .h(if self.stacked {
                Self::stacked_height()
            } else if self.slim {
                size::row()
            } else {
                size::control_l()
            })
            .px(inset)
            .rounded(radius::groove())
            .bg(tone)
            .step(text::body())
            .text_color(look.ink.primary)
            .when_some(self.place.filter(|_| self.chosen), |el, (place, row)| {
                el.child(place.here(row))
            })
            .when(self.held.disabled, |el| el.opacity(opacity::disabled()))
            .children(self.lead)
            .child(if self.stacked {
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(div().step(text::label()).child(Name::new(self.name)))
                    .when_some(self.detail.filter(|d| !d.is_empty()), |el, detail| {
                        el.child(
                            div()
                                .step(text::small())
                                .text_color(look.ink.secondary)
                                .child(Name::new(detail)),
                        )
                    })
            } else {
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .gap(space::s8())
                    // A long name leaves room for what says which one it is.
                    .child(
                        div()
                            .min_w_0()
                            .when(self.detail.is_some(), |el| el.max_w(gpui::relative(0.7)))
                            .child(Name::new(self.name)),
                    )
                    .when_some(self.detail, |el, detail| {
                        el.child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_color(look.ink.tertiary)
                                .child(Name::new(detail)),
                        )
                    })
            })
            .when(here && !self.actions.is_empty(), |el| {
                el.child(
                    div()
                        .flex()
                        .flex_none()
                        .gap(space::s2())
                        // A press on one of them is not a press on the row,
                        // nor on what holds it.
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .children(self.actions),
                )
            })
            .children(self.end)
            .when(touch.shows_focus(window), |el| {
                el.child(focus_ring(radius::groove(), &look))
            });
        touch.wire(el, self.press)
    }
}
