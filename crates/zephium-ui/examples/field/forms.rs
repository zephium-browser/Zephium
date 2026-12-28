//! Three ideas for one field.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    canvas, div, point, px, size as area, AnyElement, Bounds, Context, Div, IntoElement,
    ParentElement, Render, SharedString, Styled, Window,
};
use zephium_ui::maker::{Maker, MakerMark};
use zephium_ui::material::{CanvasCut, Frame, Outline, Reach, Relief, Step};
use zephium_ui::parts::{ground, Typed as _};
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{radius, text, ActiveLook as _, Depth, Look};

use crate::bits::{at, card, caret, hit, ink_key, lit, opens, row, sign, Marks};

pub const WIDE: f32 = 760.;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Form {
    /// A smaller piece hangs from the line.
    Hang,
    /// One row of everybody who can answer, the agent last.
    Scale,
    /// The line is a sentence and its first words are the choices.
    Sentence,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum State {
    Rest,
    Empty,
    Typed,
    Where,
    Source,
    Deep,
    Agent,
}

pub struct Scene {
    pub form: Form,
    pub state: State,
    pub marks: Marks,
}

/// Our own sources: name, sign, what it adds to the free search, its price.
const SOURCES: [(&str, Sign, &str, &str); 6] = [
    (
        "Products",
        Sign::Shopping,
        "Prices from the shops, side by side",
        "1.5",
    ),
    (
        "Companies",
        Sign::Company,
        "What they do, how large, how funded",
        "0.7",
    ),
    (
        "People",
        Sign::Person,
        "Where they work and what they did",
        "0.7",
    ),
    (
        "Papers",
        Sign::Study,
        "Research, and how often it is cited",
        "0.1",
    ),
    (
        "Filings",
        Sign::Bars,
        "Annual reports and their numbers",
        "Free",
    ),
    (
        "Whole web",
        Sign::Page,
        "Pictures, video, news, talk and places",
        "3",
    ),
];

const SOURCES_WIDE: f32 = 372.;

const WORDS: &str = "sony wh-1000xm6";
const ASK: &str = "Compare these two and tell me where to start";

impl Form {
    pub const ALL: [Self; 3] = [Self::Hang, Self::Scale, Self::Sentence];
    pub fn states(self) -> &'static [State] {
        use State::*;
        match self {
            Self::Hang => &[Rest, Empty, Typed, Where, Source, Deep, Agent],
            Self::Sentence => &[Rest, Empty, Typed, Source, Deep, Agent],
            Self::Scale => &[Rest, Empty, Typed, Deep, Agent],
        }
    }
    pub fn high(self, state: State) -> f32 {
        match (self, state) {
            (_, State::Rest) => 84.,
            (_, State::Empty | State::Agent) => 150.,
            (_, State::Typed | State::Deep) => 350.,
            (_, State::Where) => 400.,
            (_, State::Source) => 446.,
        }
    }
}

/// The line and what hangs from it, measured from the canvas's top.
#[derive(Clone, Copy)]
struct Body {
    wide: f32,
    high: f32,
    /// How wide and how high the piece under it is.
    step: Option<(f32, f32)>,
}

const TOP: f32 = 8.;

impl Body {
    fn left(&self) -> f32 {
        (WIDE - self.wide) / 2.
    }
    fn draw(self, look: &Look) -> impl IntoElement {
        let look = look.clone();
        canvas(
            |_, _, _| (),
            move |whole, _, window, _| {
                let well = Bounds::new(
                    point(px(-40.), px(TOP)),
                    area(px(WIDE + 80.), whole.size.height + px(40.)),
                );
                let left = self.left();
                let bottom = TOP + self.high;
                let cut = CanvasCut {
                    well,
                    radius: radius::well(),
                    field_left: px(left),
                    field_right: px(left + self.wide),
                    field_bottom: px(bottom),
                    field_radius: px(18.),
                    shoulder: px(12.),
                    left: None,
                    right: None,
                    corner_bottom: px(bottom),
                    step: self.step.map(|(wide, high)| Step {
                        left: px((WIDE - wide) / 2.),
                        right: px((WIDE + wide) / 2.),
                        bottom: px(bottom + high),
                        radius: px(18.),
                        turn: px(12.),
                    }),
                };
                let mut shadow = look.shadow(Depth::Overlay);
                let open = self.high > 40.;
                shadow.retain(|_| open);
                let mut cast = |x: f32, w: f32, h: f32| {
                    let place = Bounds::new(point(px(x), px(TOP)), area(px(w), px(h)));
                    window.with_content_mask(Some(gpui::ContentMask { bounds: well }), |window| {
                        window.paint_drop_shadows(place, gpui::Corners::all(px(18.)), &shadow);
                    });
                };
                if let Some((w, h)) = self.step {
                    cast((WIDE - w) / 2., w, self.high + h);
                } else {
                    cast(left, self.wide, self.high);
                }
                cut.open_field(&Frame::of(&look), window);
                let rim = Bounds::new(point(px(0.), px(0.)), area(px(WIDE), px(TOP)));
                window.paint_opening(20, rim, gpui::Corners::default());
                Outline::Cut(cut).paint(&look.edge(Relief::Raised, Reach::Window), window);
            },
        )
        .absolute()
        .size_full()
    }
}

/// The two who can be asked, on one line, the chosen one under a lit piece.
fn switch(look: &Look, agent: bool, each: f32) -> Div {
    let name = |words: &'static str, here: bool| {
        let el = if here {
            lit(look, look.fill.slab, px(14.)).text_color(look.ink.primary)
        } else {
            div().text_color(look.ink.secondary)
        };
        el.flex()
            .flex_none()
            .items_center()
            .justify_center()
            .w(px(each))
            .h(px(28.))
            .step(text::label())
            .child(words)
    };
    row()
        .gap(px(2.))
        .child(name("Search", !agent))
        .child(name("Agent", agent))
}

/// What Return does, at the end of the line. A free search is a quiet key; one
/// that costs is the white one and says how much.
fn key(look: &Look, price: Option<&str>) -> Div {
    match price {
        None => lit(look, look.fill.slab, px(14.))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(28.))
            .child(sign(Sign::Return, 14., look.ink.secondary)),
        Some(price) => ink_key(look, px(14.))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(7.))
            .h(px(28.))
            .pl(px(12.))
            .pr(px(9.))
            .step(text::label())
            .figures()
            .text_color(look.ink.on_ink)
            .child(SharedString::from(price.to_owned()))
            .child(sign(Sign::Return, 14., look.ink.on_ink)),
    }
}

impl Scene {
    fn hits(&self, look: &Look, engine: &'static str) -> Vec<Div> {
        let look_for = |ink| sign(Sign::Search, 16., ink);
        vec![
            hit(
                look,
                look_for(look.ink.secondary),
                "sony wh-1000xm6",
                "",
                engine,
                true,
            ),
            hit(
                look,
                look_for(look.ink.tertiary),
                "sony wh-1000xm6",
                " vs bose quietcomfort ultra",
                "",
                false,
            ),
            hit(
                look,
                look_for(look.ink.tertiary),
                "sony wh-1000xm6",
                " battery replacement",
                "",
                false,
            ),
            hit(
                look,
                self.marks.of(look, "youtube", 16.),
                "Sony WH-1000XM6 after 6 months",
                "",
                "Open in Headphones",
                false,
            ),
            hit(
                look,
                self.marks.of(look, "reddit", 16.),
                "XM6 or QC Ultra for long flights?",
                "",
                "Read on Tuesday",
                false,
            ),
        ]
    }

    fn found(&self, look: &Look, x: f32, y: f32, w: f32, engine: &'static str) -> Div {
        let hits = self.hits(look, engine);
        let high = hits.len() as f32 * 36. + 12.;
        card(look, x, y, w, high, px(18.))
            .p(px(6.))
            .flex()
            .flex_col()
            .children(hits)
    }

    /// Where a search goes: the person's engine, or one site.
    fn places(&self, look: &Look, x: f32, y: f32) -> Div {
        let site = |mark: &'static str, name: &'static str, here: bool| {
            row()
                .h(px(34.))
                .px(px(12.))
                .gap(px(12.))
                .rounded(px(12.))
                .step(text::label())
                .text_color(if here {
                    look.ink.primary
                } else {
                    look.ink.name
                })
                .when(here, |el| el.bg(look.fill.quiet_hover))
                .child(self.marks.of(look, mark, 16.))
                .child(div().flex_1().child(name))
                .when(here, |el| el.child(sign(Sign::Tick, 15., look.ink.primary)))
        };
        card(look, x, y, 232., 7. * 34. + 8. + 12., px(18.))
            .p(px(6.))
            .flex()
            .flex_col()
            .child(site("duckduckgo", "DuckDuckGo", true))
            .child(div().h(px(8.)))
            .child(site("youtube", "YouTube", false))
            .child(site("wikipedia", "Wikipedia", false))
            .child(site("google-maps", "Google Maps", false))
            .child(site("reddit", "Reddit", false))
            .child(site("github", "GitHub", false))
            .child(site("amazon", "Amazon", false))
    }

    /// What we add to it, each with its price.
    fn sources(&self, look: &Look, x: f32, y: f32) -> Div {
        let ours = SOURCES
            .iter()
            .enumerate()
            .map(|(i, (name, mark, adds, price))| {
                row()
                    .h(px(46.))
                    .px(px(12.))
                    .gap(px(12.))
                    .rounded(px(12.))
                    .when(i == 0, |el| el.bg(look.fill.quiet_hover))
                    .child(sign(
                        *mark,
                        18.,
                        if i == 0 {
                            look.ink.primary
                        } else {
                            look.ink.secondary
                        },
                    ))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .child(
                                div()
                                    .step(text::label())
                                    .text_color(look.ink.primary)
                                    .child(*name),
                            )
                            .child(
                                div()
                                    .step(text::small())
                                    .text_color(look.ink.tertiary)
                                    .child(*adds),
                            ),
                    )
                    .child(
                        div()
                            .step(text::label())
                            .figures()
                            .text_color(look.ink.secondary)
                            .child(*price),
                    )
            });
        let head = row()
            .h(px(30.))
            .px(px(12.))
            .step(text::small())
            .text_color(look.ink.tertiary)
            .child(div().flex_1().child("Added to the free search"))
            .child(div().figures().child("412 credits left"));
        card(look, x, y, SOURCES_WIDE, 30. + 6. * 46. + 12., px(18.))
            .p(px(6.))
            .flex()
            .flex_col()
            .child(head)
            .children(ours)
    }

    fn words(&self, look: &Look, agent: bool) -> Div {
        let el = row().flex_shrink_1().step(zephium_ui::tokens::Step {
            size: px(16.),
            line: px(24.),
            weight: 400.,
        });
        match self.state {
            State::Rest => el,
            State::Empty | State::Where | State::Source => el.child(caret(look, 20.)).child(
                div().ml(px(1.)).text_color(look.ink.tertiary).child(
                    if self.form == Form::Sentence {
                        "anything, or an address"
                    } else if agent {
                        "Ask or hand over anything"
                    } else {
                        "Search, open or ask"
                    },
                ),
            ),
            State::Typed | State::Deep => el
                .text_color(look.ink.primary)
                .child(WORDS)
                .child(caret(look, 20.)),
            State::Agent => el
                .text_color(look.ink.primary)
                .child(ASK)
                .child(caret(look, 20.)),
        }
    }

    fn rest(&self, look: &Look) -> Vec<AnyElement> {
        let body = Body {
            wide: 440.,
            high: 40.,
            step: None,
        };
        vec![
            body.draw(look).into_any_element(),
            at(body.left(), TOP, 440., 40.)
                .flex()
                .items_center()
                .px(px(18.))
                .gap(px(11.))
                .step(text::reading())
                .text_color(look.ink.tertiary)
                .child(sign(Sign::Search, 17., look.ink.secondary))
                .child("Search, open or ask")
                .into_any_element(),
        ]
    }

    fn model(&self, look: &Look) -> Div {
        row()
            .h(px(28.))
            .pl(px(8.))
            .gap(px(8.))
            .step(text::label())
            .text_color(look.ink.name)
            .child(MakerMark::new(Maker::Anthropic).size(px(16.)))
            .child("Sonnet 5.5")
            .child(
                div()
                    .ml(px(-3.))
                    .text_color(look.ink.tertiary)
                    .child("Medium"),
            )
            .child(
                div()
                    .ml(px(-3.))
                    .child(sign(Sign::Down, 12., look.ink.tertiary)),
            )
    }

    fn hang(&self, look: &Look) -> Vec<AnyElement> {
        let agent = self.state == State::Agent;
        let body = Body {
            wide: 640.,
            high: 48.,
            step: Some((560., 42.)),
        };
        let deep = self.state == State::Deep;
        let lead = match self.state {
            State::Agent => sign(Sign::Agent, 18., look.ink.secondary),
            _ => sign(Sign::Search, 18., look.ink.secondary),
        };
        let typed = matches!(self.state, State::Typed | State::Deep | State::Agent);
        let line = at(body.left(), TOP, body.wide, body.high)
            .flex()
            .items_center()
            .pl(px(18.))
            .pr(px(10.))
            .gap(px(12.))
            .child(lead)
            .child(self.words(look, agent).flex_1().min_w_0().overflow_hidden())
            .when(typed, |el| {
                el.child(key(look, deep.then_some("1.5 of 412 credits")))
            });
        let x = (WIDE - 560.) / 2.;
        let y = TOP + body.high;
        let left = if agent {
            self.model(look)
        } else {
            let on = self.state == State::Where;
            opens(
                look,
                self.marks.of(look, "duckduckgo", 16.),
                "DuckDuckGo",
                on,
            )
        };
        let right = match self.state {
            State::Agent => row()
                .gap(px(14.))
                .pr(px(10.))
                .child(sign(Sign::Add, 17., look.ink.secondary))
                .child(sign(Sign::Speak, 17., look.ink.secondary)),
            State::Deep => opens(
                look,
                sign(Sign::Shopping, 16., look.ink.primary),
                "Products",
                false,
            )
            .text_color(look.ink.primary),
            state => {
                let on = state == State::Source;
                row()
                    .h(px(28.))
                    .pl(px(9.))
                    .pr(px(13.))
                    .gap(px(6.))
                    .rounded_full()
                    .when(on, |el| el.bg(look.fill.quiet_on))
                    .step(text::label())
                    .text_color(if on {
                        look.ink.primary
                    } else {
                        look.ink.secondary
                    })
                    .child(sign(Sign::Add, 15., look.ink.secondary))
                    .child("Add source")
            }
        };
        let piece = at(x, y, 560., 42.)
            .child(div().absolute().left(px(6.)).top(px(5.)).child(left))
            .child(
                div()
                    .absolute()
                    .left_0()
                    .top(px(5.))
                    .w_full()
                    .flex()
                    .justify_center()
                    .child(switch(look, agent, 76.)),
            )
            .child(
                div()
                    .absolute()
                    .right(px(6.))
                    .top(px(5.))
                    .h(px(28.))
                    .flex()
                    .items_center()
                    .child(right),
            );
        let under = y + 42. + 8.;
        let mut all = vec![
            body.draw(look).into_any_element(),
            line.into_any_element(),
            piece.into_any_element(),
        ];
        match self.state {
            State::Typed => all.push(
                self.found(look, x, under, 560., "DuckDuckGo")
                    .into_any_element(),
            ),
            State::Deep => all.push(
                self.found(look, x, under, 560., "DuckDuckGo and Products")
                    .into_any_element(),
            ),
            State::Where => all.push(self.places(look, x, under).into_any_element()),
            State::Source => {
                let x = x + 560. - SOURCES_WIDE;
                all.push(self.sources(look, x, under).into_any_element());
            }
            _ => {}
        }
        all
    }

    fn scale(&self, look: &Look) -> Vec<AnyElement> {
        let agent = self.state == State::Agent;
        let deep = self.state == State::Deep;
        let body = Body {
            wide: 640.,
            high: 92.,
            step: None,
        };
        let typed = matches!(self.state, State::Typed | State::Deep | State::Agent);
        let lead = if agent { Sign::Agent } else { Sign::Search };
        let line = at(body.left(), TOP, body.wide, 48.)
            .flex()
            .items_center()
            .pl(px(18.))
            .pr(px(10.))
            .gap(px(12.))
            .child(sign(lead, 18., look.ink.secondary))
            .child(self.words(look, agent).flex_1().min_w_0().overflow_hidden())
            .when(typed, |el| el.child(key(look, None)));
        let one = |name: &'static str, price: Option<&'static str>, here: bool| {
            let el = if here {
                lit(look, look.fill.slab, px(15.)).text_color(look.ink.primary)
            } else {
                div().text_color(look.ink.secondary)
            };
            el.flex()
                .flex_none()
                .items_center()
                .gap(px(6.))
                .h(px(30.))
                .px(px(13.))
                .step(text::label())
                .child(name)
                .when_some(price.filter(|_| here), |el, price| {
                    el.child(div().figures().text_color(look.ink.secondary).child(price))
                })
        };
        let free = !agent && !deep;
        let track = at(body.left() + 10., TOP + 50., 620., 30.)
            .flex()
            .items_center()
            .justify_between()
            .rounded_full()
            .bg(look.fill.quiet)
            .child(one("Web", None, free))
            .child(one("Products", Some("1.5 credits"), deep))
            .child(one("Companies", None, false))
            .child(one("People", None, false))
            .child(one("Papers", None, false))
            .child(one("Filings", None, false))
            .child(one("Agent", None, agent));
        let mut all = vec![
            body.draw(look).into_any_element(),
            line.into_any_element(),
            track.into_any_element(),
        ];
        if matches!(self.state, State::Typed | State::Deep) {
            let engine = if deep {
                "DuckDuckGo and Products"
            } else {
                "DuckDuckGo"
            };
            all.push(
                self.found(look, body.left(), TOP + 92. + 8., 640., engine)
                    .into_any_element(),
            );
        }
        all
    }

    fn sentence(&self, look: &Look) -> Vec<AnyElement> {
        let agent = self.state == State::Agent;
        let deep = self.state == State::Deep;
        let body = Body {
            wide: 640.,
            high: 52.,
            step: None,
        };
        let typed = matches!(self.state, State::Typed | State::Deep | State::Agent);
        let step = zephium_ui::tokens::Step {
            size: px(16.),
            line: px(24.),
            weight: 400.,
        };
        let verb = lit(look, look.fill.slab, px(15.))
            .flex()
            .flex_none()
            .items_center()
            .h(px(30.))
            .px(px(13.))
            .step(text::label())
            .text_color(look.ink.primary)
            .child(if agent { "Ask" } else { "Search" });
        let whom: Div = if agent {
            self.model(look)
        } else if deep {
            opens(
                look,
                sign(Sign::Shopping, 16., look.ink.secondary),
                "Products",
                false,
            )
        } else {
            opens(
                look,
                self.marks.of(look, "duckduckgo", 16.),
                "DuckDuckGo",
                self.state == State::Source,
            )
        };
        let line = at(body.left(), TOP, body.wide, body.high)
            .flex()
            .items_center()
            .pl(px(11.))
            .pr(px(12.))
            .gap(px(6.))
            .child(verb)
            .child(whom)
            .child(
                div()
                    .step(step)
                    .mr(px(4.))
                    .text_color(look.ink.tertiary)
                    .child(if agent { "to" } else { "for" }),
            )
            .child(self.words(look, agent).flex_1().min_w_0().overflow_hidden())
            .when(agent, |el| {
                el.child(sign(Sign::Speak, 17., look.ink.secondary))
                    .child(div().w(px(4.)))
            })
            .when(typed, |el| {
                el.child(key(look, deep.then_some("1.5 of 412 credits")))
            });
        let mut all = vec![body.draw(look).into_any_element(), line.into_any_element()];
        let y = TOP + 52. + 8.;
        match self.state {
            State::Typed | State::Deep => {
                let engine = if deep {
                    "DuckDuckGo and Products"
                } else {
                    "DuckDuckGo"
                };
                all.push(
                    self.found(look, body.left(), y, 640., engine)
                        .into_any_element(),
                );
            }
            State::Source => all.push(self.sources(look, body.left() + 76., y).into_any_element()),
            _ => {}
        }
        all
    }
}

impl Render for Scene {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = cx.look();
        let whole = window.viewport_size();
        let well = Bounds::new(
            point(px(-40.), px(TOP)),
            area(whole.width + px(80.), whole.height),
        );
        let parts = match (self.state, self.form) {
            (State::Rest, _) => self.rest(&look),
            (_, Form::Hang) => self.hang(&look),
            (_, Form::Scale) => self.scale(&look),
            (_, Form::Sentence) => self.sentence(&look),
        };
        div()
            .size_full()
            .relative()
            .step(text::body())
            .child(at(0., TOP, WIDE, 2000.).bg(look.tone.well))
            .child(ground::dots(well, point(px(8.), px(4.)), 1.))
            .children(parts)
    }
}

/// The name of a form over its pictures.
pub struct Title(pub Form);

impl Render for Title {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = cx.look();
        let (name, idea) = match self.0 {
            Form::Hang => (
                "A  The hanging piece",
                "Left: where. Middle: who. Right: what you add.",
            ),
            Form::Scale => ("B  The scale", "Everybody who can answer in one row."),
            Form::Sentence => (
                "C  The sentence",
                "The first words of the line are the choices.",
            ),
        };
        div()
            .size_full()
            .flex()
            .items_center()
            .gap(px(12.))
            .bg(gpui::rgb(0x18_18_19))
            .step(text::heading())
            .text_color(look.ink.primary)
            .child(name)
            .child(
                div()
                    .step(text::lead())
                    .text_color(look.ink.tertiary)
                    .child(idea),
            )
    }
}
