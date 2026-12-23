//! How the start of a workspace looks.

use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, px, relative, AnyElement, App, Bounds, Context, Div, ElementId, InteractiveElement as _,
    IntoElement, ParentElement, Pixels, RenderImage, RenderOnce, Role, SharedString, Size,
    StatefulInteractiveElement as _, Styled, TextAlign, Window,
};
use gpui_component::input::Input;
use zephium_ui::material::{focus_ring, Lit as _, Reach, Relief};
use zephium_ui::parts::card::{
    close, frame, head, pane, pane_corner, piece, CardHead, Hold, NoteCard, PageCard,
};
use zephium_ui::parts::{
    tile, Button, ButtonKind, Handler, Held, Lead, Pointer, Touch, Typed as _,
};
use zephium_ui::sign::{Glyph, Sign};
use zephium_ui::tokens::{radius, size, space, text, ActiveLook as _, Look, Step};

use super::gather::{Page, Thing, What};
use super::Way;
use crate::shell::places::library::Seen;
use crate::shell::Shell;

/// The most cards that look out from under another.
const UNDER: usize = 2;
/// The shape of what is shown of a page.
const SHAPE: f32 = 0.66;
/// How far down the first words stand.
const HIGH: f32 = 0.27;
/// How much of a paper looks over the edge.
const LOOKS: f32 = 0.68;
/// The most papers along the edge, and the most things in the line under the
/// piles.
const PAPERS: usize = 4;
const PILES: usize = 3;
/// How much stronger something not there yet gets under the pointer.
const FAINT: f32 = 0.6;

/// How a workspace begins.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Idea {
    /// What they were at, as piles in the middle.
    Piles,
    /// A page, a note and a file, where they will lie.
    Laid,
    /// Its name, and what is at hand along the lower edge.
    Edge,
}

impl Idea {
    fn of(n: u8) -> Self {
        match n {
            1 => Self::Piles,
            2 => Self::Laid,
            _ => Self::Edge,
        }
    }
}

/// How a thing is shown.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Face {
    /// Only its picture; its name stands under it.
    Picture,
    /// The card it will be.
    Card,
}

/// Something that can be put in, with the others of its pile under it.
#[derive(IntoElement)]
struct Paper {
    id: ElementId,
    thing: Thing,
    size: Size<Pixels>,
    face: Face,
    /// How far it comes up for the pointer.
    rise: Pixels,
    ring: bool,
    press: Handler,
}

fn cover(page: &Page, size: Size<Pixels>, round: Pixels, look: &Look) -> AnyElement {
    match &page.picture {
        Some(picture) => PageCard::picture(picture.clone(), size),
        None => div()
            .w(size.width)
            .h(size.height)
            .bg(look.tone.well)
            .rounded(round)
            .child(tile::stand_in(page.icon.clone(), &page.name, round, look))
            .into_any_element(),
    }
}

fn lead(page: &Page) -> Lead {
    match &page.icon {
        Some(icon) => Lead::Picture(icon.clone()),
        None => Lead::Letter(page.name.clone()),
    }
}

/// What a file shows, or its sign.
fn file(seen: &Seen, size: Size<Pixels>, look: &Look) -> AnyElement {
    let sign = |icon: Option<Arc<RenderImage>>| {
        div()
            .flex()
            .items_center()
            .justify_center()
            .w(size.width)
            .h(size.height)
            .bg(look.fill.quiet)
            .rounded(pane_corner())
            .child(match icon {
                Some(icon) => gpui::img(icon)
                    .size(size::control_l() * 1.6)
                    .into_any_element(),
                None => Glyph::new(Sign::File)
                    .size(size::icon_l() * 1.4)
                    .color(look.ink.tertiary)
                    .into_any_element(),
            })
            .into_any_element()
    };
    match seen {
        Seen::Picture(picture) => PageCard::picture(picture.clone(), size),
        Seen::Icon(icon) => sign(Some(icon.clone())),
        _ => sign(None),
    }
}

impl Paper {
    /// The card itself.
    fn front(&self, hold: Hold, look: &Look) -> AnyElement {
        let Size { width, height } = self.size;
        let inside = |head: Pixels| gpui::size(width - frame() * 2., height - head - frame());
        match (&self.thing.what, self.face) {
            (What::Pages(pages), Face::Card) => {
                let Some(first) = pages.first() else {
                    return div().into_any_element();
                };
                let lead = if self.thing.asked {
                    Lead::Sign(Sign::Search)
                } else {
                    lead(first)
                };
                let mut line = CardHead::new(lead, self.thing.name.clone());
                if pages.len() > 1 {
                    line = line.end(
                        div()
                            .figures()
                            .step(text::small())
                            .text_color(look.ink.tertiary)
                            .child(pages.len().to_string()),
                    );
                }
                PageCard {
                    head: line,
                    page: cover(first, inside(head()), pane_corner(), look),
                    width,
                    hold,
                }
                .into_any_element()
            }
            (What::Pages(pages), Face::Picture) => {
                let size = inside(frame());
                let shown = pages
                    .first()
                    .map(|page| cover(page, size, pane_corner(), look));
                let shown = pane(div().children(shown), pane_corner(), look);
                close(piece(hold, look).p(frame()).child(shown), hold, look).into_any_element()
            }
            (What::File(_, seen), _) => PageCard {
                head: CardHead::new(Lead::Sign(Sign::File), self.thing.name.clone()),
                page: file(seen, inside(head()), look),
                width,
                hold,
            }
            .into_any_element(),
            (What::Note(_, words), _) => div()
                .h(height)
                .child(
                    NoteCard::body(width, hold, look)
                        .h(height)
                        .overflow_hidden()
                        .when(!self.thing.name.is_empty(), |el| {
                            el.child(
                                div()
                                    .flex_none()
                                    .one_line()
                                    .step(text::title())
                                    .text_color(look.ink.primary)
                                    .child(self.thing.name.clone()),
                            )
                        })
                        .child(
                            div()
                                .step(text::body())
                                .text_color(look.ink.secondary)
                                .child(words.clone()),
                        )
                        .lit(radius::card(), look.edge(Relief::Raised, Reach::Panel)),
                )
                .into_any_element(),
        }
    }
}

impl RenderOnce for Paper {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let touch = Touch::new(&self.id, Held::default(), window, cx).part();
        let warm = touch.warm(window, cx);
        let near = if self.ring { 1. } else { warm.heat };
        let over = self.ring || touch.pointer(cx) != Pointer::Away;
        let hold = Hold {
            lift: near * 0.5,
            over,
            chosen: self.ring,
        };
        let front = self.front(hold, &look);
        let Size { width, height } = self.size;
        let pages = self.thing.pages();
        let under = pages.len().saturating_sub(1).min(UNDER);
        // A pile opens a little for the pointer.
        let step = space::s8() + space::s4() * near;
        let layers = (1..=under).rev().map(|n| {
            let (n, page) = (n as f32, &pages[n]);
            let inset = space::s12() * n;
            let hold = Hold::default();
            let size = gpui::size(width - inset * 2. - frame() * 2., height * 0.5);
            let sheet =
                piece(hold, &look)
                    .p(frame())
                    .child(cover(page, size, pane_corner(), &look));
            div()
                .absolute()
                .left(inset)
                .top(-step * n)
                .child(close(sheet, hold, &look))
        });
        let el = div()
            .id(self.id)
            .role(Role::Button)
            .aria_label(SharedString::from(format!(
                "{}, {}",
                self.thing.name, self.thing.about
            )))
            .relative()
            .flex_none()
            .w(width)
            .h(height)
            .child(
                div()
                    .absolute()
                    .left_0()
                    .top(-self.rise * near)
                    .w(width)
                    .h(height)
                    .children(layers)
                    .child(div().absolute().top_0().left_0().child(front)),
            );
        touch.wire(el, Some(self.press))
    }
}

impl Way {
    const ALL: [Self; 4] = [Self::Name, Self::Note, Self::Paste, Self::File];

    fn about(self) -> (&'static str, Sign, &'static str) {
        match self {
            Self::Name => ("way-name", Sign::Rename, "Name it"),
            Self::Note => ("way-note", Sign::Note, "Write a note"),
            Self::Paste => ("way-paste", Sign::Copy, "Paste"),
            Self::File => ("way-file", Sign::File, "Choose a file"),
        }
    }
}

impl Shell {
    fn paper(
        &self,
        i: usize,
        thing: Thing,
        size: Size<Pixels>,
        face: Face,
        rise: Pixels,
        cx: &Context<Self>,
    ) -> Paper {
        let (shell, taken) = (cx.weak_entity(), thing.clone());
        Paper {
            id: ("at-hand", i).into(),
            thing,
            size,
            face,
            rise,
            ring: self.field.by_keys && self.field.tile == Some(i),
            press: std::rc::Rc::new(move |window, cx| {
                let _ = shell.update(cx, |this, cx| this.put_in(&taken, window, cx));
            }),
        }
    }

    /// What can be done without anything at hand, in one quiet line.
    fn ways(&self, first: usize, ways: &[Way], cx: &Context<Self>) -> Div {
        let look = cx.look();
        div()
            .flex()
            .gap(space::s8())
            .children(ways.iter().copied().enumerate().map(|(i, way)| {
                let (id, sign, name) = way.about();
                let shell = cx.weak_entity();
                let ring = self.field.by_keys && self.field.tile == Some(first + i);
                div()
                    .relative()
                    .child(
                        Button::new(id, name)
                            .kind(ButtonKind::Bare)
                            .sign(sign)
                            .on_press(move |window, cx| {
                                let _ = shell.update(cx, |this, cx| this.go_way(way, window, cx));
                            }),
                    )
                    .when(ring, |el| el.child(focus_ring(radius::row(), &look)))
            }))
    }

    pub(super) fn ways_here(&self) -> &'static [Way] {
        match Idea::of(self.blank.idea) {
            Idea::Laid => &[Way::Paste],
            // A name stands there to be written in, or has been given.
            Idea::Edge => &Way::ALL[1..],
            Idea::Piles if self.own_name().is_some() => &Way::ALL[1..],
            Idea::Piles => &Way::ALL,
        }
    }

    /// What this way of beginning offers, in the order the arrow keys walk it.
    pub(super) fn offered(&mut self, cx: &mut Context<Self>) -> Vec<Thing> {
        let all = self.at_hand(cx);
        match Idea::of(self.blank.idea) {
            Idea::Piles => {
                let piled = |thing: &Thing| thing.pages().len() > 1;
                let (mut piles, mut others): (Vec<_>, Vec<_>) = all.into_iter().partition(piled);
                // A page alone takes a place that no pile needs.
                while piles.len() < PILES
                    && let Some(at) = others.iter().position(|thing| !thing.pages().is_empty())
                {
                    piles.push(others.remove(at));
                }
                piles.extend(others.into_iter().take(PILES));
                piles
            }
            Idea::Laid => {
                let page = all.iter().flat_map(|thing| thing.pages());
                let page = page.map(Thing::page).nth(self.blank.page);
                let file = all
                    .into_iter()
                    .find(|thing| matches!(thing.what, What::File(..)));
                page.into_iter().chain(file).collect()
            }
            Idea::Edge => {
                // One of each kind stays; the oldest pages go first.
                let mut all = all;
                while all.len() > PAPERS
                    && let Some(at) = all.iter().rposition(|thing| !thing.pages().is_empty())
                {
                    all.remove(at);
                }
                all.truncate(PAPERS);
                all
            }
        }
    }

    /// The middle of an empty canvas, `fade` strong.
    pub(in crate::shell) fn render_offers(
        &mut self,
        well: Bounds<Pixels>,
        fade: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let things = self.offered(cx);
        let shown = match Idea::of(self.blank.idea) {
            Idea::Piles => self.piles(things, well, cx),
            Idea::Laid => {
                let all = self.at_hand(cx);
                let pages = all.iter().flat_map(|thing| thing.pages()).cloned();
                self.laid(things, pages.take(8).collect(), well, cx)
            }
            Idea::Edge => self.edge(things, well, cx),
        };
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .overflow_hidden()
            .opacity(fade)
            .child(shown)
            .into_any_element()
    }

    /// Its name, which is written where it stands.
    fn name_line(&self, step: Step, words: SharedString, cx: &Context<Self>) -> Div {
        let look = cx.look();
        let middle = step.size == text::display().size;
        let named = self.own_name().is_some() || !middle;
        let line = div()
            .flex_1()
            .min_w_0()
            .h(step.line)
            .flex()
            .when(middle, |el| el.justify_center());
        if let Some((input, _)) = &self.blank.name {
            return line.child(
                Input::new(input)
                    .appearance(false)
                    .px_0()
                    .py_0()
                    .h(step.line)
                    .text_size(step.size)
                    .line_height(step.line)
                    .font_weight(gpui::FontWeight(step.weight))
                    .text_align(if middle {
                        TextAlign::Center
                    } else {
                        TextAlign::Left
                    })
                    .aria_label("Workspace name"),
            );
        }
        line.child(
            div()
                .id("name-here")
                .role(Role::Button)
                .aria_label("Name the workspace")
                .max_w_full()
                .one_line()
                .cursor_text()
                .step(step)
                .text_color(if named {
                    look.ink.primary
                } else {
                    look.ink.tertiary
                })
                .hover(|el| el.text_color(look.ink.secondary))
                .on_click(cx.listener(|this, _, window, cx| this.write_name(window, cx)))
                .child(words),
        )
    }

    /// What they were at, each question as the pile of its pages.
    fn piles(&self, mut things: Vec<Thing>, well: Bounds<Pixels>, cx: &mut Context<Self>) -> Div {
        let look = cx.look();
        let gap = space::s32();
        let room = well.size.width - space::s32() * 2.;
        let count = things.len();
        let many = count.min(PILES);
        let others = things.split_off(many);
        let wide = ((room - gap * 2.) / 3.).min(size::peek());
        let tile = gpui::size(wide, wide * SHAPE);
        let whole = wide * 3. + gap * 2.;
        let piles = things.into_iter().enumerate().map(|(i, thing)| {
            // Each site once.
            let mut icons: Vec<Arc<RenderImage>> = Vec::new();
            let mut sites = std::collections::HashSet::new();
            for page in thing.pages() {
                if let Some(icon) = &page.icon
                    && sites.insert(crate::media::site(&page.url))
                {
                    icons.push(icon.clone());
                }
            }
            let (title, about) = (thing.name.clone(), thing.about.clone());
            div()
                .flex()
                .flex_col()
                .w(wide)
                .child(self.paper(i, thing, tile, Face::Picture, space::s4(), cx))
                .child(
                    div()
                        .pt(space::s12())
                        .px(space::s4())
                        .one_line()
                        .step(text::title())
                        .text_color(look.ink.primary)
                        .child(title),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(space::s6())
                        .pt(space::s4())
                        .px(space::s4())
                        .children(
                            icons
                                .into_iter()
                                .map(|icon| Lead::Picture(icon).draw(look.ink.secondary, &look)),
                        )
                        .child(
                            div()
                                .one_line()
                                .step(text::body())
                                .text_color(look.ink.tertiary)
                                .child(about),
                        ),
                )
        });
        let first = self.own_name().map(SharedString::from);
        let words = first.unwrap_or(if many == 0 {
            "New workspace".into()
        } else {
            "Go on with".into()
        });
        let others = others.into_iter().enumerate().map(|(i, thing)| {
            let i = many + i;
            let shell = cx.weak_entity();
            let mut button = Button::new(("beside", i), thing.name.clone()).kind(ButtonKind::Bare);
            button = match &thing.what {
                What::Note(..) => button.sign(Sign::Note),
                What::File(..) => button.sign(Sign::File),
                What::Pages(pages) => match pages.first().and_then(|page| page.icon.clone()) {
                    Some(icon) => button.image(icon),
                    None => button.sign(Sign::Page),
                },
            };
            let ring = self.field.by_keys && self.field.tile == Some(i);
            div()
                .relative()
                .child(button.on_press(move |window, cx| {
                    let _ = shell.update(cx, |this, cx| this.put_in(&thing, window, cx));
                }))
                .when(ring, |el| el.child(focus_ring(radius::row(), &look)))
        });
        let others = (count > many).then(|| {
            div()
                .flex()
                .gap(space::s8())
                .pt(space::s24())
                .ml(-space::s8())
                .children(others)
        });
        div().size_full().flex().justify_center().child(
            div()
                .pt(relative(HIGH * 0.8))
                .w(whole)
                .flex()
                .flex_col()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(space::s16())
                        .child(self.name_line(text::heading(), words, cx))
                        .child(self.ways(count, self.ways_here(), cx).mr(-space::s8())),
                )
                .when(many > 0, |el| {
                    el.child(
                        div()
                            .flex()
                            .gap(gap)
                            .pt(space::s32() + space::s8())
                            .children(piles),
                    )
                })
                .children(others),
        )
    }

    /// The other pages at hand. The place shows the one that is pointed at.
    fn pages_beside(&self, pages: Vec<Page>, cx: &Context<Self>) -> Div {
        let look = cx.look();
        div()
            .flex()
            .gap(space::s4())
            .children(pages.into_iter().enumerate().map(|(i, page)| {
                let quiet = look.fill.quiet;
                div()
                    .id(("page-at-hand", i))
                    .role(Role::Button)
                    .aria_label(page.name.clone())
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(size::control_m())
                    .rounded(radius::row())
                    .when(i == self.blank.page, |el| el.bg(quiet))
                    .child(lead(&page).draw(look.ink.secondary, &look))
                    .on_hover(cx.listener(move |this, over: &bool, _, cx| {
                        if *over {
                            this.blank.page = i;
                            cx.notify();
                        }
                    }))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.put_in(&Thing::page(&page), window, cx);
                    }))
            }))
    }

    /// A page, a note and a file, each where it will lie.
    fn laid(
        &self,
        things: Vec<Thing>,
        pages: Vec<Page>,
        well: Bounds<Pixels>,
        cx: &mut Context<Self>,
    ) -> Div {
        let look = cx.look();
        let gap = space::s24();
        let room = (well.size.width - space::s32() * 2.).min(size::field_open() * 1.3);
        let side = (room - gap) * 0.36;
        let wide = room - gap - side;
        let high = head() + wide * SHAPE;
        let low = (high - gap) * 0.5;
        let count = things.len();
        let mut things = things.into_iter().enumerate();
        let page = things.next().filter(|(_, thing)| !thing.pages().is_empty());
        let file = things.next();
        let empty = |id: &'static str, sign: Sign, words: &'static str, size: Size<Pixels>| {
            let level = look.edge(Relief::Level, Reach::Panel);
            div()
                .id(id)
                .role(Role::Button)
                .aria_label(words)
                .flex()
                .flex_none()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(space::s8())
                .w(size.width)
                .h(size.height)
                .rounded(radius::card())
                .bg(look.tone.raised.opacity(FAINT))
                .lit(radius::card(), level)
                .step(text::label())
                .text_color(look.ink.secondary)
                .hover(|el| el.bg(look.tone.raised).text_color(look.ink.primary))
                .child(
                    Glyph::new(sign)
                        .size(size::icon_l())
                        .color(look.ink.tertiary),
                )
                .child(words)
        };
        let page = match page {
            Some((i, thing)) => self
                .paper(i, thing, gpui::size(wide, high), Face::Card, px(0.), cx)
                .into_any_element(),
            None => empty(
                "laid-page",
                Sign::Page,
                "Open a page",
                gpui::size(wide, high),
            )
            .on_click(cx.listener(|this, _, window, cx| this.new_field(window, cx)))
            .into_any_element(),
        };
        let file = match file {
            Some((i, thing)) => self
                .paper(i, thing, gpui::size(side, low), Face::Card, px(0.), cx)
                .into_any_element(),
            None => empty(
                "laid-file",
                Sign::File,
                "Choose a file",
                gpui::size(side, low),
            )
            .on_click(cx.listener(|this, _, w, cx| this.go_way(Way::File, w, cx)))
            .into_any_element(),
        };
        let note = NoteCard::body(side, Hold::default(), &look)
            .h(low)
            .lit(radius::card(), look.edge(Relief::Raised, Reach::Panel))
            .child(
                div()
                    .step(text::title())
                    .text_color(look.ink.tertiary)
                    .child("Write a note"),
            )
            .id("laid-note")
            .role(Role::Button)
            .aria_label("Write a note")
            .cursor_text()
            .on_click(cx.listener(|this, _, w, cx| this.go_way(Way::Note, w, cx)));
        div().size_full().flex().justify_center().child(
            div()
                .pt(relative(HIGH * 0.8))
                .w(room)
                .flex()
                .flex_col()
                .gap(space::s24())
                .child(
                    div()
                        .flex()
                        .gap(gap)
                        .child(page)
                        .child(div().flex().flex_col().gap(gap).child(note).child(file)),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(self.pages_beside(pages, cx))
                        .child(self.ways(count, self.ways_here(), cx)),
                ),
        )
    }

    /// Its name in the middle, and what is at hand looking over the lower
    /// edge.
    fn edge(&self, things: Vec<Thing>, well: Bounds<Pixels>, cx: &mut Context<Self>) -> Div {
        let gap = space::s16();
        let room = well.size.width - space::s32() * 2.;
        let many = things.len();
        let wide = ((room + gap) / (many.max(PAPERS) as f32) - gap).min(size::menu_choices() * 1.2);
        let paper = gpui::size(wide, head() + wide * SHAPE + frame());
        let whole = (wide + gap) * many as f32 - gap;
        let papers: Vec<_> = things
            .into_iter()
            .enumerate()
            .map(|(i, thing)| {
                div()
                    .absolute()
                    .left((wide + gap) * i as f32)
                    .top(paper.height * (1. - LOOKS))
                    .child(self.paper(i, thing, paper, Face::Card, space::s24(), cx))
            })
            .collect();
        div()
            .size_full()
            .relative()
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .flex_col()
                    .items_center()
                    .pt(relative(HIGH))
                    .gap(space::s16())
                    .child(
                        div()
                            .w(size::field_open().min(room))
                            .flex()
                            .child(self.name_line(text::display(), self.name_here(), cx)),
                    )
                    .child(self.ways(many, self.ways_here(), cx)),
            )
            .child(
                div()
                    .absolute()
                    .bottom_0()
                    .left((well.size.width - whole) / 2.)
                    .w(whole)
                    .h(paper.height)
                    .children(papers),
            )
    }
}
