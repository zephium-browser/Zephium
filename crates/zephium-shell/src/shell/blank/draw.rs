//! How the start of a workspace looks: its name, and under it what is at
//! hand, looking over the lower edge.

use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, px, AnyElement, App, Bounds, Context, Div, ElementId, InteractiveElement as _,
    IntoElement, ParentElement, Pixels, RenderImage, RenderOnce, Role, SharedString, Size,
    StatefulInteractiveElement as _, Styled, TextAlign, Window,
};
use gpui_component::{input::Input, ActiveTheme as _};
use zephium_ui::material::focus_ring;
use zephium_ui::parts::card::{close, frame, pane, pane_corner, piece, Hold, PageCard};
use zephium_ui::parts::{
    tile, Button, ButtonKind, Handler, Held, Lead, Name, Pointer, Touch, Typed as _,
};
use zephium_ui::sign::{Glyph, Sign};
use zephium_ui::tokens::{radius, size, space, text, ActiveLook as _, Look};

use super::gather::{Page, Thing, What};
use super::Way;
use crate::shell::places::library::Seen;
use crate::shell::Shell;

/// The most cards that look out from under another.
const UNDER: usize = 2;
/// The shape of what is shown of a page.
const SHAPE: f32 = 0.66;
/// The least number of papers the edge is made for.
const PAPERS: usize = 4;
/// How many lines of a note look over the edge.
const LINES: f32 = 5.;
/// How much of what is under the edge comes up for the pointer.
const RISE: f32 = 0.7;
/// Where the words stand between the field and the papers.
const LOW: f32 = 0.42;

/// Two lines, on every paper alike.
fn head() -> Pixels {
    space::s8() * 2. + text::small().line * 2.
}

/// How much of a paper looks over the edge. It ends between two lines of a
/// note, and as far down on every other paper.
fn looks() -> Pixels {
    space::s12() + space::s2() + text::title().line + space::s6() + text::body().line * LINES
}

/// The same of a paper with nothing on it: each at a height of its own.
fn blank_looks(way: Way) -> Pixels {
    looks()
        + match way {
            Way::Note => space::s32(),
            Way::Paste => -space::s24(),
            Way::File => space::s8(),
            Way::Bring => -space::s16(),
        }
}

/// How far above the edge the words stand. They belong to the papers: however
/// tall the window is, they stay near them.
pub(in crate::shell) fn words_from(well: Bounds<Pixels>) -> Pixels {
    let words = text::display().line + space::s16() + size::control_m();
    let free = (well.size.height - size::field_bar() - looks() - words).max(px(0.));
    looks() + (free * LOW).min(space::s32() * 8.)
}

/// What lies there: something that can be put in, or a paper that waits to be
/// used.
#[derive(Clone)]
enum Lies {
    Thing(Thing),
    Blank(Way),
}

/// One paper, with the others of its pile under it.
#[derive(IntoElement)]
struct Paper {
    id: ElementId,
    lies: Lies,
    size: Size<Pixels>,
    ring: bool,
    press: Handler,
}

/// What shows a page: its picture, or its icon on its own colour.
fn cover(page: &Page, size: Size<Pixels>, look: &Look) -> AnyElement {
    if let Some(picture) = &page.picture {
        return PageCard::picture(picture.clone(), size);
    }
    let under = (size.height - looks() + head()).max(px(0.));
    let (icon, round) = (page.icon.clone(), pane_corner());
    div()
        .w(size.width)
        .h(size.height)
        .bg(look.tone.well)
        .rounded(round)
        .child(tile::stand_in(icon, &page.name, (round, under), look))
        .into_any_element()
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
            .pb((size.height - looks() + head()).max(px(0.)))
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

/// A name that is too long for one line goes on in a second.
fn two_lines(name: &SharedString, room: Pixels, cx: &App) -> (SharedString, Option<SharedString>) {
    let fits = |words: &str| {
        let words = SharedString::from(words.to_owned());
        Name::seen(&words, text::small(), Pixels::MAX, cx).1 <= room
    };
    if fits(name) {
        return (name.clone(), None);
    }
    let ends = name.char_indices().filter(|(_, c)| c.is_whitespace());
    let ends: Vec<usize> = ends.map(|(at, _)| at).collect();
    match ends.into_iter().rev().find(|at| fits(&name[..*at])) {
        Some(at) => {
            let rest = name[at..].trim_start().to_owned();
            (name[..at].to_owned().into(), Some(rest.into()))
        }
        None => (name.clone(), None),
    }
}

impl Paper {
    fn head(&self, thing: &Thing, lead: Lead, look: &Look, cx: &App) -> Div {
        let pad = space::s8() + space::s2();
        let room = self.size.width - pad * 2. - space::s8() - size::icon_m();
        let (first, second) = two_lines(&thing.name, room, cx);
        let under = match second {
            Some(rest) => div().text_color(look.ink.primary).child(Name::new(rest)),
            None => div()
                .text_color(look.ink.tertiary)
                .child(Name::new(thing.about.clone())),
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(space::s8())
            .h(head())
            .px(pad)
            .child(lead.draw(look.ink.secondary, look))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .step(text::small())
                    .child(div().text_color(look.ink.primary).child(Name::new(first)))
                    .child(under),
            )
    }

    fn page(
        &self,
        thing: &Thing,
        (lead, shown): (Lead, AnyElement),
        hold: Hold,
        look: &Look,
        cx: &App,
    ) -> AnyElement {
        let card = piece(hold, look)
            .w(self.size.width)
            .h(self.size.height)
            .child(self.head(thing, lead, look, cx))
            .child(div().px(frame()).child(pane(shown, pane_corner(), look)));
        close(card, hold, look).into_any_element()
    }

    /// Words on a sheet, as many lines as there is room for.
    fn note(&self, title: Option<Div>, words: SharedString, hold: Hold, look: &Look) -> AnyElement {
        let Size { width, height } = self.size;
        let above = space::s12() + space::s2();
        let top = title
            .as_ref()
            .map_or(px(0.), |_| text::title().line + space::s6());
        let lines = ((height - above - top) / text::body().line).floor().max(1.);
        let card = piece(hold, look)
            .w(width)
            .h(height)
            .px(space::s16())
            .pt(above)
            .gap(space::s6())
            .children(title.map(|title| title.flex_none().one_line().step(text::title())))
            .child(
                div()
                    .step(text::body())
                    .text_color(look.ink.secondary)
                    .line_clamp(lines as usize)
                    .child(words),
            );
        close(card, hold, look).into_any_element()
    }

    /// A paper with nothing on it but what it is for.
    fn blank(&self, way: Way, hold: Hold, look: &Look) -> AnyElement {
        let ink = if hold.over {
            look.ink.primary
        } else {
            look.ink.secondary
        };
        let card = piece(hold, look)
            .w(self.size.width)
            .h(self.size.height)
            // Nothing lies on it that would set it off from the ground.
            .bg(look.tone.overlay)
            .px(space::s16())
            .pt(space::s16())
            .child(way.words(ink));
        close(card, hold, look).into_any_element()
    }

    /// How much of it looks over the edge. Blank papers were not laid down
    /// by hand on one line.
    fn looks(&self) -> Pixels {
        match self.lies {
            Lies::Thing(_) => looks(),
            Lies::Blank(way) => blank_looks(way),
        }
    }

    /// The card itself.
    fn front(&self, hold: Hold, look: &Look, cx: &App) -> AnyElement {
        let Size { width, height } = self.size;
        let inside = gpui::size(width - frame() * 2., height - head() - frame());
        let thing = match &self.lies {
            Lies::Thing(thing) => thing,
            Lies::Blank(way) => return self.blank(*way, hold, look),
        };
        match &thing.what {
            What::Pages(pages) => {
                let Some(first) = pages.first() else {
                    return div().into_any_element();
                };
                let lead = if thing.asked {
                    Lead::Sign(Sign::Search)
                } else {
                    lead(first)
                };
                self.page(thing, (lead, cover(first, inside, look)), hold, look, cx)
            }
            What::File(_, seen) => {
                let lead = Lead::Sign(Sign::File);
                self.page(thing, (lead, file(seen, inside, look)), hold, look, cx)
            }
            What::Note(_, words) => {
                let title = (!thing.name.is_empty()).then(|| {
                    div()
                        .text_color(look.ink.primary)
                        .child(Name::new(thing.name.clone()))
                });
                self.note(title, words.clone(), hold, look)
            }
        }
    }
}

impl RenderOnce for Paper {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let touch = Touch::new(&self.id, Held::default(), window, cx).part();
        let warm = touch.warm(window, cx);
        let near = if self.ring { 1. } else { warm.heat };
        // With less motion only the edge says where the pointer is.
        let up = if look.reduce_motion { 0. } else { near };
        let hold = Hold {
            lift: up * 0.5,
            over: self.ring || touch.pointer(cx) != Pointer::Away,
            chosen: self.ring,
        };
        let front = self.front(hold, &look, cx);
        let rests = self.looks();
        let Size { width, height } = self.size;
        let pages = match &self.lies {
            Lies::Thing(thing) => thing.pages(),
            Lies::Blank(_) => &[],
        };
        let under = pages.len().saturating_sub(1).min(UNDER);
        // A pile opens a little for the pointer.
        let step = space::s8() + space::s4() * up;
        let layers = (1..=under).rev().map(|n| {
            let (n, page) = (n as f32, &pages[n]);
            let inset = space::s12() * n;
            let hold = Hold::default();
            let size = gpui::size(width - inset * 2. - frame() * 2., height * 0.5);
            let sheet = piece(hold, &look)
                .p(frame())
                .child(cover(page, size, &look));
            div()
                .absolute()
                .left(inset)
                .top(-step * n)
                .child(close(sheet, hold, &look))
        });
        let el = div()
            .id(self.id)
            .role(Role::Button)
            .aria_label(match &self.lies {
                Lies::Thing(thing) => {
                    SharedString::from(format!("{}, {}", thing.name, thing.about))
                }
                Lies::Blank(way) => way.about().2.into(),
            })
            .flex_none()
            .relative()
            .w(width)
            // It stays under the pointer that brought it up.
            .h(rests + (height - rests) * RISE * up)
            .children(layers)
            .child(div().absolute().top_0().left_0().child(front));
        touch.wire(el, Some(self.press))
    }
}

impl Way {
    pub const ALL: [Self; 3] = [Self::Note, Self::Paste, Self::File];

    fn about(self) -> (&'static str, Sign, &'static str) {
        match self {
            Self::Note => ("way-note", Sign::Note, "Write a note"),
            Self::Paste => ("way-paste", Sign::Copy, "Paste"),
            Self::File => ("way-file", Sign::File, "Choose a file"),
            Self::Bring => ("way-bring", Sign::Bookmark, "Import from another browser"),
        }
    }

    /// What stands on its paper.
    fn words(self, ink: gpui::Hsla) -> Div {
        let (_, sign, name) = self.about();
        div()
            .flex()
            .flex_none()
            .items_center()
            .step(text::body())
            .text_color(ink)
            .gap(space::s8())
            .child(Glyph::new(sign).size(size::icon_m()).color(ink))
            .child(name)
    }
}

impl Shell {
    fn paper(&self, i: usize, lies: Lies, size: Size<Pixels>, cx: &Context<Self>) -> Paper {
        let (shell, taken) = (cx.weak_entity(), lies.clone());
        Paper {
            id: ("at-hand", i).into(),
            lies,
            size,
            ring: self.field.by_keys && self.field.tile == Some(i),
            press: std::rc::Rc::new(move |window, cx| {
                let _ = shell.update(cx, |this, cx| match &taken {
                    Lies::Thing(thing) => this.put_in(thing, window, cx),
                    Lies::Blank(way) => this.go_way(*way, window, cx),
                });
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

    /// The paper that is written on, on its way to its place on the canvas.
    /// Everything else goes as it comes.
    fn rising(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<(AnyElement, f32)> {
        let (reduce, now) = (self.reduce(), cx.background_executor().now());
        let look = cx.look();
        let (name, named) = match self.own_name() {
            Some(name) => (name.into(), true),
            None => (SharedString::from("Title"), false),
        };
        // The view may still make room for what comes with the first card.
        let place = self.blank.rise.as_ref()?.to;
        let shown = self.over_card(place).project(place, self.area().view);
        let well = self.settled_well().origin;
        let to = Bounds::new(
            gpui::point(px(shown.origin.x) - well.x, px(shown.origin.y) - well.y),
            gpui::size(px(shown.size.x), px(shown.size.y)),
        );
        let rise = self.blank.rise.as_mut()?;
        rise.way.turn(true, reduce);
        if rise.way.step(now) {
            window.request_animation_frame();
        }
        let part = rise.way.part();
        if part >= 1. && rise.lies {
            // The note is where the paper came to.
            self.paper_lies(cx);
            return Some((div().into_any_element(), 1.));
        }
        let mix = |from: Pixels, to: Pixels| from + (to - from) * part;
        let from = rise.from;
        let hold = Hold {
            lift: 0.5 * (1. - part),
            over: false,
            chosen: false,
        };
        // What stood on the paper goes, and the heading of the note comes
        // where the note will have it.
        let near = to.size.width / size::field_open();
        let margin = to.size.width * crate::shell::note::MARGIN;
        let step = text::heading();
        let sheet = piece(hold, &look)
            .bg(zephium_ui::material::mix(
                look.tone.overlay,
                look.tone.raised,
                part,
            ))
            .w(mix(from.size.width, to.size.width))
            .h(mix(from.size.height, to.size.height))
            .child(
                div()
                    .absolute()
                    .left(space::s16())
                    .top(space::s16())
                    .opacity((1. - part * 2.2).max(0.))
                    .child(Way::Note.words(look.ink.primary)),
            )
            .child(
                div()
                    .absolute()
                    .left(margin)
                    .right(margin)
                    .top(margin)
                    .opacity(((part - 0.36) * 2.).clamp(0., 1.))
                    .one_line()
                    .text_size(step.size * near)
                    .line_height(step.line * near)
                    .font_weight(gpui::FontWeight(step.weight))
                    .text_color(if named {
                        look.ink.primary
                    } else {
                        cx.theme().muted_foreground
                    })
                    .child(name),
            );
        let sheet = div()
            .absolute()
            .left(mix(from.origin.x, to.origin.x))
            .top(mix(from.origin.y, to.origin.y))
            .child(close(sheet, hold, &look));
        Some((sheet.into_any_element(), part))
    }

    /// The note is on the canvas like any other.
    pub(super) fn paper_lies(&mut self, cx: &mut Context<Self>) {
        self.blank.rise = None;
        self.dock.jump(self.dock.target());
        self.board.borrow_mut().waits = false;
        self.canvas.update(cx, |_, cx| cx.notify());
    }

    /// How far a paper is on its way to the canvas.
    pub(in crate::shell) fn paper_part(&self) -> Option<f32> {
        self.blank.rise.as_ref().map(|rise| rise.way.part())
    }

    /// A paper is on its way to the canvas, which waits for it.
    pub(in crate::shell) fn paper_rises(&self) -> bool {
        self.blank.rise.is_some()
    }

    /// The middle of an empty canvas, `fade` strong.
    pub(in crate::shell) fn render_offers(
        &mut self,
        well: Bounds<Pixels>,
        fade: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let rising = self.rising(window, cx);
        let gone = rising.as_ref().map(|(_, part)| *part);
        let fade = gone.map_or(fade, |part| 1. - part);
        let (stands, reduce) = (self.stands_at_bottom(), self.reduce());
        self.blank.sink.turn(stands, reduce);
        if self.blank.sink.step(cx.background_executor().now()) {
            window.request_animation_frame();
        }
        let sunk = self.blank.sink.part();
        // The other papers go down while one comes up, and all of them for
        // what stands at the bottom.
        let part = (gone.unwrap_or(0.) / super::GONE).min(1.).max(sunk);
        let down = (looks() + space::s32() * 2.) * part;
        let things = self.at_hand(cx);
        let blanks = self.blanks(things.len());
        let line = blanks.is_empty();
        let known = things.len();
        let papers: Vec<Lies> = things
            .into_iter()
            .map(Lies::Thing)
            .chain(blanks.into_iter().map(Lies::Blank))
            .collect();
        let gap = space::s12();
        let room = well.size.width - space::s24() * 2.;
        let many = papers.len();
        let wide = ((room + gap) / (many.max(PAPERS) as f32) - gap).min(size::menu_choices() * 1.2);
        let paper = gpui::size(wide, head() + wide * SHAPE + frame());
        let whole = (wide + gap) * many as f32 - gap;
        let loose = gpui::size(wide + gap + space::s24(), paper.height);
        let left = (well.size.width - whole) / 2.;
        if rising.is_none()
            && let Some(at) = papers
                .iter()
                .position(|lies| matches!(lies, Lies::Blank(Way::Note)))
        {
            let looks = blank_looks(Way::Note);
            self.blank.sheet = Bounds::new(
                gpui::point(
                    left + (wide + gap) * at as f32,
                    well.size.height - looks - (paper.height - looks) * RISE,
                ),
                if at + 1 < many { loose } else { paper },
            );
        }
        let written = rising.is_some();
        // What is out of sight is not there for anyone, a reader of the screen
        // included.
        let papers = if sunk < 1. { papers } else { Vec::new() };
        let offers = div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .child(
                div()
                    .absolute()
                    .opacity(fade)
                    .left_0()
                    .right_0()
                    .bottom(words_from(well))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(space::s16())
                    .child(
                        div()
                            .w(size::field_open().min(room))
                            .flex()
                            .child(self.name_line(cx)),
                    )
                    .when(line, |el| el.child(self.ways(known, &Way::ALL, cx))),
            )
            .child(
                div()
                    .absolute()
                    .opacity(if gone.is_some() { 1. } else { fade })
                    .bottom(-down)
                    .left(left)
                    .w(whole)
                    .flex()
                    .items_end()
                    .gap(gap)
                    .children(papers.into_iter().enumerate().map(|(i, lies)| {
                        if written && matches!(lies, Lies::Blank(Way::Note)) {
                            return div().flex_none().w(wide).into_any_element();
                        }
                        // Blank ones lie a little over each other, as papers
                        // do that nobody has laid out yet.
                        let blank = matches!(lies, Lies::Blank(_));
                        let size = if blank && i + 1 < many { loose } else { paper };
                        let paper = div()
                            .flex_none()
                            .w(wide)
                            .child(self.paper(i, lies, size, cx));
                        zephium_ui::movement::pointer_when(!stands, paper)
                    })),
            );
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .overflow_hidden()
            .child(zephium_ui::movement::pointer_when(!written, offers))
            .children(rising.map(|(sheet, _)| sheet))
            .into_any_element()
    }

    /// Its name, which is written where it stands.
    fn name_line(&self, cx: &Context<Self>) -> Div {
        let look = cx.look();
        let step = text::display();
        let line = div()
            .flex_1()
            .min_w_0()
            .h(step.line)
            .flex()
            .justify_center();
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
                    .text_align(TextAlign::Center)
                    .aria_label("Workspace name"),
            );
        }
        line.child(
            div()
                .id("name-here")
                .role(Role::Button)
                .aria_label("Name the workspace")
                .tab_index(0)
                .focus_visible(|el| el.shadow(look.focus_shadow()))
                .max_w_full()
                .one_line()
                .cursor_text()
                .step(step)
                .text_color(if self.own_name().is_some() {
                    look.ink.primary
                } else {
                    look.ink.tertiary
                })
                .hover(|el| el.text_color(look.ink.secondary))
                .on_click(cx.listener(|this, _, window, cx| this.write_name(window, cx)))
                .child(self.name_here()),
        )
    }
}
