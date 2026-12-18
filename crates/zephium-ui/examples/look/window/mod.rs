//! One whole window, from these tokens and controls only.

pub mod cards;
pub mod field;
pub mod pages;
pub mod pictures;
mod sidebar;

use gpui::{
    canvas, div, fill, img, linear_color_stop, linear_gradient, point, px, size as area, App,
    Bounds, Context, IntoElement, ParentElement, PathBuilder, Pixels, Point, Render, Size, Styled,
    Window,
};

use cards::{AgentCard, AnswerCard, FileCard, Group, NoteCard, PageCard, Place};
use field::Field;
use pages::Page;
use pictures::{Pictures, CARD, LARGE};
use sidebar::Sidebar;

use crate::controls::{Button, ButtonKind, ButtonSize, MenuButton, Typed as _};
use crate::glyph::Sign;
use crate::material::{Lit, Reach, Relief};
use crate::motion::Opening;
use crate::tokens::{line, radius, size, space, text, ActiveLook as _};

pub const SIZE: Size<Pixels> = Size {
    width: px(1440.),
    height: px(900.),
};

/// Seconds into its work at which the pictures catch the agent.
pub const CAUGHT: f32 = 0.2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scene {
    /// Choosing headphones, with an agent at work.
    Busy,
    /// Today, with nearly nothing on it.
    Quiet,
}

pub struct Workspace {
    pub scene: Scene,
    pub opening: Opening,
    pub pictures: Pictures,
}

/// The canvas inside the window.
pub fn well() -> Bounds<Pixels> {
    Bounds::from_corners(
        point(size::SIDEBAR, size::RIM),
        point(SIZE.width - size::RIM, SIZE.height - size::RIM),
    )
}

fn grid(well: Bounds<Pixels>) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |_, _, window, cx: &mut App| {
            let ink = cx.look().grid;
            let dot = area(line::FOCUS * 0.75, line::FOCUS * 0.75);
            let mut y = well.top() + size::GRID;
            while y < well.bottom() {
                let mut x = well.left() + size::GRID;
                while x < well.right() {
                    window.paint_quad(
                        fill(Bounds::new(point(x, y), dot), ink).corner_radii(dot.width / 2.),
                    );
                    x += size::GRID;
                }
                y += size::GRID;
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// A line from one card to the next: straight out, one soft bend each way.
fn connector(from: Point<Pixels>, to: Point<Pixels>, window: &mut Window, cx: &App) {
    let ink = cx.look().link;
    let middle = (from.x + to.x) / 2.;
    let down = if to.y > from.y { 1. } else { -1. };
    let right = if to.x > from.x { 1. } else { -1. };
    let r = radius::GROOVE
        .min((to.y - from.y).abs() / 2.)
        .min((to.x - from.x).abs() / 2.);
    let mut path = PathBuilder::stroke(line::LINK);
    path.move_to(from);
    path.line_to(point(middle - r * right, from.y));
    path.curve_to(point(middle, from.y + r * down), point(middle, from.y));
    path.line_to(point(middle, to.y - r * down));
    path.curve_to(point(middle + r * right, to.y), point(middle, to.y));
    path.line_to(to);
    if let Ok(path) = path.build() {
        window.paint_path(path, ink);
    }
    for end in [from, to] {
        let side = size::DOT;
        window.paint_quad(
            fill(
                Bounds::new(end - point(side / 2., side / 2.), area(side, side)),
                cx.look().link_end,
            )
            .corner_radii(side / 2.),
        );
    }
}

fn links(pairs: Vec<(Point<Pixels>, Point<Pixels>)>) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |_, _, window, cx: &mut App| {
            for (from, to) in pairs {
                connector(from, to, window, cx);
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

fn put(place: Place, card: impl IntoElement) -> gpui::Div {
    div().absolute().left(place.x).top(place.y).child(card)
}

impl Workspace {
    fn busy(&self) -> Vec<gpui::AnyElement> {
        let well = well();
        let gap = space::S24;
        let left = well.left() + gap;
        let right = well.right() - gap - CARD;
        let top = px(76.);
        let page = |i: usize| Place {
            x: left,
            y: top + (PageCard::height(CARD) + gap) * i as f32,
            w: CARD,
            h: PageCard::height(CARD),
        };
        let answer = Place {
            x: well.center().x - px(310.),
            y: well.top() + field::open_height() + space::S32,
            w: px(620.),
            h: px(398.),
        };
        let reviews = Place {
            x: answer.x,
            y: answer.y + answer.h + space::S24,
            ..answer
        };
        let agent = Place {
            x: right,
            y: top,
            w: CARD,
            h: px(318.),
        };
        let note = Place {
            x: right,
            y: agent.y + agent.h + gap,
            w: CARD,
            h: px(134.),
        };
        let file = Place {
            x: right,
            y: note.y + note.h + gap,
            w: CARD,
            h: px(57.),
        };
        let shops = [Page::Sony, Page::Bose, Page::Sennheiser];
        let mut out = Vec::new();
        for (i, shop) in shops.into_iter().enumerate() {
            out.push(
                put(
                    page(i),
                    PageCard {
                        lift: 0.,
                        page: shop,
                        width: CARD,
                        pictures: self.pictures.clone(),
                    },
                )
                .into_any_element(),
            );
        }
        out.push(
            put(
                answer,
                AnswerCard {
                    lift: 0.,
                    pictures: self.pictures.clone(),
                    width: answer.w,
                },
            )
            .into_any_element(),
        );
        out.push(
            put(
                agent,
                AgentCard {
                    lift: 0.,
                    pictures: self.pictures.clone(),
                    seconds: CAUGHT,
                },
            )
            .into_any_element(),
        );
        out.push(
            put(
                note,
                NoteCard {
                    lift: 0.,
                    title: "What matters".into(),
                    lines: vec![
                        "Twelve hours to Tokyo on 7 January, then ten days there.".into(),
                        "Has to sit over my glasses and fold into a small bag.".into(),
                    ],
                    width: CARD,
                    chosen: false,
                },
            )
            .into_any_element(),
        );
        out.push(
            put(
                file,
                FileCard {
                    lift: 0.,
                    pictures: self.pictures.clone(),
                },
            )
            .into_any_element(),
        );
        out.push(
            put(
                reviews,
                Group {
                    name: "Reviews".into(),
                    pages: vec![Page::Review, Page::Thread, Page::Video],
                    pictures: self.pictures.clone(),
                },
            )
            .into_any_element(),
        );
        out.push(
            links(vec![
                (page(0).right(0.5), answer.left(0.3)),
                (page(1).right(0.5), answer.left(0.3)),
                (page(2).right(0.5), answer.left(0.3)),
                (note.left(0.5), answer.right(0.3)),
            ])
            .into_any_element(),
        );
        out
    }

    fn quiet(&self) -> Vec<gpui::AnyElement> {
        let well = well();
        let guide = Place {
            x: well.center().x - LARGE * 0.75,
            y: px(250.),
            w: LARGE,
            h: PageCard::height(LARGE),
        };
        let note = Place {
            x: guide.x + guide.w + space::S32,
            ..guide
        };
        vec![
            put(
                guide,
                PageCard {
                    lift: 0.,
                    page: Page::Guide,
                    width: LARGE,
                    pictures: self.pictures.clone(),
                },
            )
            .into_any_element(),
            put(
                note,
                NoteCard {
                    lift: 0.,
                    title: "Saturday".into(),
                    lines: vec![
                        "Return the old pair before noon.".into(),
                        "Call Maya about the flat, then nothing.".into(),
                    ],
                    width: px(240.),
                    chosen: false,
                },
            )
            .into_any_element(),
        ]
    }
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = cx.look();
        if self.opening.step(cx.background_executor().now()) {
            window.request_animation_frame();
        }
        let open = self.opening.part();
        let well = well();
        let quiet = self.scene == Scene::Quiet;
        let material = look.tone.material;
        let layer = || div().absolute().top_0().left_0().size_full();
        let title = if quiet { "Today" } else { "Headphones" };
        let canvas_area = div()
            .absolute()
            .left(well.left())
            .top(well.top())
            .w(well.size.width)
            .h(well.size.height)
            .rounded(radius::WELL)
            .bg(look.tone.well);
        let head = div()
            .absolute()
            .left(well.left() + space::S12)
            .right(SIZE.width - well.right() + space::S12)
            .top(well.top())
            .h(size::FIELD_BAR)
            .flex()
            .items_center()
            .child(
                div()
                    .px(space::S8)
                    .step(text::TITLE)
                    .text_color(look.ink.primary)
                    .child(title),
            )
            .child(div().flex_1())
            .child(Button::icon("share", Sign::Share, "Share"))
            .child(Button::icon("more", Sign::More, "More"));
        let foot = div()
            .absolute()
            .right(SIZE.width - well.right() + space::S16)
            .bottom(SIZE.height - well.bottom() + space::S16)
            .child(
                MenuButton::new("zoom", "100%")
                    .size(ButtonSize::Small)
                    .kind(ButtonKind::Normal),
            );
        div()
            .size_full()
            .relative()
            .overflow_hidden()
            .rounded(radius::WINDOW)
            .child(
                layer().child(
                    img(self.pictures.desktop(look.mode))
                        .w(SIZE.width)
                        .h(SIZE.height)
                        .rounded(radius::WINDOW),
                ),
            )
            // Over the sidebar the desktop comes through a little; from the
            // canvas on, the material is whole.
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .w(size::SIDEBAR)
                    .h_full()
                    .rounded_l(radius::WINDOW)
                    .bg(material.opacity(look.sidebar_cover)),
            )
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left(size::SIDEBAR)
                    .right_0()
                    .h_full()
                    .rounded_r(radius::WINDOW)
                    .bg(linear_gradient(
                        90.,
                        linear_color_stop(material.opacity(look.sidebar_cover), 0.),
                        linear_color_stop(material, size::SIDEBAR / SIZE.width),
                    )),
            )
            .child(canvas_area)
            .child(grid(well))
            .child(
                // Cards keep the window's own coordinates and end at the canvas.
                div()
                    .absolute()
                    .left(well.left())
                    .top(well.top())
                    .w(well.size.width)
                    .h(well.size.height)
                    .overflow_hidden()
                    .child(
                        div()
                            .absolute()
                            .left(-well.left())
                            .top(-well.top())
                            .w(SIZE.width)
                            .h(SIZE.height)
                            .children(if quiet { self.quiet() } else { self.busy() }),
                    ),
            )
            .child(head)
            .child(foot)
            .child(field::body(well, open))
            .child(Field {
                well,
                open,
                pictures: self.pictures.clone(),
            })
            .child(layer().child(Sidebar {
                scene: self.scene,
                pictures: self.pictures.clone(),
            }))
            .child(layer().lit(radius::WINDOW, look.edge(Relief::Raised, Reach::Window)))
    }
}
