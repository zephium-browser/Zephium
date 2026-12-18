//! The field: the window's own material, hanging from the top edge into the
//! canvas. Closed it is one line; open it is the line, one row with
//! everything, and what was found.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    canvas, div, img, px, size as area, Anchor, App, Bounds, Div, Entity, InteractiveElement,
    IntoElement, ParentElement, Pixels, RenderOnce, Role, SharedString, StatefulInteractiveElement,
    Styled, Window,
};
use gpui_component::input::{Input, InputState};

use super::desks::Desks;
use super::pages::Page;
use super::pictures::{Pictures, PRODUCT};
use super::{act, press, Workspace};
use crate::controls::{
    Body, Button, ButtonKind, Held, KeyHint, ListRow, Menu, MenuButton, MenuItem, Opens, Place,
    Pointer, Segment, Segmented, Slip, Touch, Typed as _,
};
use crate::glyph::{Glyph, Sign};
use crate::material::{focus_ring, CanvasCut, Outline, Reach, Relief};
use crate::motion;
use crate::tokens::{motion as time, radius, size, space, text, ActiveLook as _, Depth, Look};

/// What was typed for the pictures.
pub const ASKED: &str = "quiet headphones for long flights with glasses under $450";
/// The most rows under the field.
const ROWS: usize = 5;
fn pad() -> Pixels {
    space::s12()
}

/// The height of the field when it is open over `rows` rows.
pub fn height(rows: usize) -> Pixels {
    size::field_bar()
        + space::s4()
        + size::control_m()
        + space::s12()
        + size::control_l() * rows as f32
        + space::s8()
}

/// Its height with every row there can be.
pub fn open_height() -> Pixels {
    height(ROWS)
}

/// Where a row leads.
#[derive(Clone, Copy, Debug)]
pub enum To {
    Search,
    Desk(usize),
    Card(usize, usize),
}

/// Something the field has found.
pub struct Found {
    sign: Option<Sign>,
    page: Option<Page>,
    name: SharedString,
    detail: SharedString,
    end: Option<&'static str>,
    pub to: To,
}

/// What a thing is also found by, what is said about it and its price.
fn known(page: Option<Page>, desk: usize) -> (&'static str, &'static str, Option<&'static str>) {
    match (page, desk) {
        (Some(Page::Sony | Page::Bose), _) => ("headphones", "On this canvas", Some("$449")),
        (Some(Page::Sennheiser), _) => ("headphones", "Opened on Tuesday", Some("$379")),
        (Some(_), _) => ("plane", "Opened this morning", None),
        (None, Desks::TOKYO) => ("flights trip", "Workspace with your flight in it", None),
        _ => ("", "Workspace", None),
    }
}

/// What fits `typed`, best first.
pub fn found(typed: &str, agent: bool, desks: &Desks, here: usize) -> Vec<Found> {
    let asked: Vec<String> = typed.split_whitespace().map(str::to_lowercase).collect();
    let fits = |name: &str, also: &str| {
        let of = format!("{name} {also}").to_lowercase();
        let mut words = of.split_whitespace();
        asked.is_empty()
            || words.any(|word| asked.iter().any(|a| a.len() > 1 && word.starts_with(a)))
    };
    let first = (!asked.is_empty()).then(|| Found {
        sign: Some(if agent { Sign::Agent } else { Sign::Search }),
        page: None,
        name: if agent {
            "Ask the agent"
        } else {
            "Search the web"
        }
        .into(),
        detail: typed.to_string().into(),
        end: None,
        to: To::Search,
    });
    // What lies on the open canvas comes first.
    let all = || desks.all.iter().enumerate();
    let near = all().filter(move |(at, _)| *at == here);
    let far = all().filter(move |(at, _)| *at != here);
    let cards = near.chain(far).flat_map(|(at, desk)| {
        desk.cards.iter().filter_map(move |card| {
            let page = card.page()?;
            let (also, detail, end) = known(Some(page), at);
            Some((
                also,
                Found {
                    sign: None,
                    page: Some(page),
                    name: card.name(),
                    detail: detail.into(),
                    end,
                    to: To::Card(at, card.id),
                },
            ))
        })
    });
    let places = desks.all[..desks.workspaces()]
        .iter()
        .enumerate()
        .map(|(at, desk)| {
            let (also, detail, _) = known(None, at);
            (
                also,
                Found {
                    sign: Some(desk.sign),
                    page: None,
                    name: desk.name.clone(),
                    detail: detail.into(),
                    end: None,
                    to: To::Desk(at),
                },
            )
        });
    let mut seen = Vec::new();
    let mut things: Vec<Found> = if asked.is_empty() {
        places.chain(cards).map(|(_, found)| found).collect()
    } else {
        cards
            .chain(places)
            .filter(|(also, found)| fits(&found.name, also))
            .map(|(_, found)| found)
            .collect()
    };
    things.retain(|found| {
        let new = !seen.contains(&found.name);
        seen.push(found.name.clone());
        new
    });
    first.into_iter().chain(things).take(ROWS).collect()
}

/// How far the field hangs into the canvas.
#[derive(Clone, Copy)]
pub struct Hang {
    pub well: Bounds<Pixels>,
    /// From 0 to 1.
    pub open: f32,
    /// Its height when it is open.
    pub tall: Pixels,
}

impl Hang {
    /// How the canvas is cut around it. The width runs ahead of the height.
    fn cut(&self) -> CanvasCut {
        let Self { well, open, tall } = *self;
        let mix = |a: Pixels, b: Pixels, t: f32| a + (b - a) * t;
        let wide = (open / time::width_ahead()).min(1.);
        let room = well.size.width - space::s32() * 2.;
        let width = mix(
            size::field_closed().min(room),
            size::field_open().min(room),
            wide,
        );
        // Both sides stay on whole points, so the edge stays sharp.
        let half = (width / 2.).round();
        let middle = well.center().x.round();
        CanvasCut {
            well,
            radius: radius::well(),
            field_left: middle - half,
            field_right: middle + half,
            field_bottom: well.top() + mix(size::field_bar(), tall, open),
            field_radius: radius::window(),
            shoulder: radius::well(),
        }
    }
}

/// The field's body and the one edge around it and the canvas. `origin` is
/// the window's corner.
pub fn body(hang: Hang) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |_, _, window, cx| {
            let look = cx.look();
            let Hang { well, open, .. } = hang;
            let cut = hang.cut();
            let hung = Bounds::new(
                gpui::point(cut.field_left, well.top()),
                area(
                    cut.field_right - cut.field_left,
                    cut.field_bottom - well.top(),
                ),
            );
            // What is under the open field falls into its shadow.
            window.with_content_mask(Some(gpui::ContentMask { bounds: well }), |window| {
                let mut shadow = look.shadow(Depth::Overlay);
                for s in &mut shadow {
                    s.color = s.color.opacity(open);
                }
                window.paint_drop_shadows(hung, gpui::Corners::all(cut.field_radius), &shadow);
            });
            cut.paint_field(look.tone.material, window);
            Outline::Cut(cut).paint(&look.edge(Relief::Raised, Reach::Window), window);
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

#[derive(IntoElement)]
pub struct Field {
    pub hang: Hang,
    pub view: Entity<Workspace>,
    pub pictures: Pictures,
    pub input: Entity<InputState>,
    /// Something is typed.
    pub typed: bool,
    pub found: Vec<Found>,
    pub row: usize,
    pub row_by_keys: bool,
    pub agent: bool,
    pub mode: usize,
    pub speaking: bool,
}

/// What the search looks for.
const MODES: [(&str, Sign); 4] = [
    ("Shopping", Sign::Shopping),
    ("Everything", Sign::Search),
    ("Pages", Sign::Pdf),
    ("Videos", Sign::Film),
];

impl Field {
    fn rows(&mut self, look: &Look) -> Vec<ListRow> {
        let slot = || {
            div()
                .flex()
                .flex_none()
                .justify_center()
                .w(PRODUCT - space::s4())
        };
        let mut rows = Vec::new();
        for (i, found) in self.found.drain(..).enumerate() {
            let lead = match (found.sign, found.page) {
                (Some(sign), _) => slot().child(Glyph::new(sign)),
                (None, Some(page)) => slot().child(match self.pictures.product(page) {
                    Some(product) => img(product)
                        .size(PRODUCT - space::s4())
                        .rounded(radius::mark()),
                    None => img(self.pictures.icon(page))
                        .size(size::mark())
                        .rounded(radius::mark() * 0.7),
                }),
                (None, None) => slot(),
            };
            let chosen = i == self.row;
            let row = ListRow::new(("found", i), found.name)
                .lead(lead)
                .detail(found.detail)
                .chosen(chosen)
                .on_press(press(act(&self.view, move |this, window, cx| {
                    this.take_row(i, window, cx)
                })));
            let row = match found.end {
                Some(end) => row.end(
                    div()
                        .step(text::body())
                        .text_color(look.ink.secondary)
                        .child(end),
                ),
                None if chosen => row.end(KeyHint("↩".into())),
                None => row,
            };
            rows.push(row);
        }
        rows
    }

    fn controls(&self) -> Div {
        let view = &self.view;
        let who = view.clone();
        let (name, sign) = MODES[self.mode];
        let modes = MODES.iter().enumerate().map(|(i, (name, sign))| {
            let item = MenuItem::new(("mode", i), *name)
                .sign(*sign)
                .on_press(press(act(view, move |this, _, _| this.mode = i)));
            if i == self.mode {
                item.ticked()
            } else {
                item
            }
        });
        let add = Menu::new("add-menu", px(200.)).group(vec![
            MenuItem::new("add-page", "A page").sign(Sign::Split),
            MenuItem::new("add-file", "A file").sign(Sign::Pdf),
            MenuItem::new("add-note", "A note")
                .sign(Sign::Note)
                .on_press(press(act(view, |this, window, cx| {
                    let id = this.desks.note(this.here);
                    this.turn_field(false, window, cx);
                    this.show(id, window, cx);
                }))),
        ]);
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(space::s8())
            .h(size::control_m())
            .child(
                Segmented::new(
                    "ask-who",
                    "Who answers",
                    vec![
                        Segment::new("Search").sign(Sign::Search),
                        Segment::new("Agent").sign(Sign::Agent),
                    ],
                    usize::from(self.agent),
                )
                .on_change(move |who_answers, _, cx| {
                    who.update(cx, |this, cx| {
                        this.agent = who_answers == 1;
                        cx.notify();
                    })
                }),
            )
            .child(Opens::new(
                "mode-opens",
                move |open, key| {
                    MenuButton::new("mode", name)
                        .sign(sign)
                        .open(open)
                        .on_press(press(key))
                },
                Body::Menu(Menu::new("modes", px(200.)).group(modes.collect())),
            ))
            .child(div().flex_1())
            .child(
                Opens::new(
                    "add-opens",
                    |open, key| {
                        Button::icon("add", Sign::Add, "Add")
                            .on(open)
                            .on_press(press(key))
                    },
                    Body::Menu(add),
                )
                .anchor(Anchor::TopRight),
            )
            .child(
                Button::icon("voice", Sign::Speak, "Speak")
                    .on(self.speaking)
                    .on_press(press(act(view, |this, _, _| {
                        this.speaking = !this.speaking
                    }))),
            )
            .child(
                Button::icon(
                    "send",
                    Sign::Send,
                    if self.agent { "Ask" } else { "Search" },
                )
                .kind(ButtonKind::Main)
                .disabled(!self.typed)
                .on_press(press(act(view, |this, window, cx| {
                    this.take_row(0, window, cx)
                }))),
            )
    }
}

impl RenderOnce for Field {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let open = self.hang.open;
        let cut = self.hang.cut();
        let well = self.hang.well;
        let bar = Touch::new(&"field".into(), Held::default(), window, cx);
        let near = open == 0. && bar.pointer(cx) != Pointer::Away;
        let shown = motion::arrival(open, time::rows_from());
        // The hint rolls up and out while the words roll in under it, so the
        // line is never empty and the two never lie over each other. With
        // nothing typed the hint stays.
        let typed = if self.typed {
            motion::arrival((open / time::words_by()).min(1.), 0.)
        } else {
            0.
        };
        let hint = 1. - typed;
        let line_of = || {
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .flex()
                .items_center()
                .whitespace_nowrap()
        };
        let words = div()
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_hidden()
            .when(hint > 0., |el| {
                el.child(
                    line_of()
                        .top(px(-time::roll() * typed))
                        .opacity(hint)
                        .text_color(if near {
                            look.ink.secondary
                        } else {
                            look.ink.tertiary
                        })
                        .child("Search, ask or open"),
                )
            })
            .when(open > 0., |el| {
                el.child(
                    line_of()
                        .when(self.typed, |el| {
                            el.top(px(time::roll() * hint)).opacity(typed)
                        })
                        .text_color(look.ink.primary)
                        .child(
                            Input::new(&self.input)
                                .appearance(false)
                                .px_0()
                                .py_0()
                                .h(text::reading().line)
                                .text_size(text::reading().size)
                                .aria_label("Search, ask or open"),
                        ),
                )
            });
        let closed = 1. - motion::arrival(open, 0.);
        let place = Place::default();
        let (row, at_once) = (self.row, !self.row_by_keys);
        let rows = if open > 0. {
            self.rows(&look)
        } else {
            Vec::new()
        };
        let controls = self.controls();
        let view = self.view.clone();
        let line = div()
            .id("field")
            .role(Role::SearchInput)
            .aria_label("Search, ask or open")
            .flex()
            .flex_none()
            .items_center()
            .gap(space::s8())
            .px(pad() + space::s6())
            .pr(pad())
            .h(size::field_bar())
            .step(text::reading())
            .when(closed > 0., |el| {
                el.child(
                    div()
                        .flex_none()
                        .w((size::icon_m() + space::s2()) * closed)
                        .opacity(hint.min(closed))
                        .child(Glyph::new(Sign::Search).color(if near {
                            look.ink.primary
                        } else {
                            look.ink.secondary
                        })),
                )
            })
            .child(words)
            .when(closed > 0., |el| {
                el.child(
                    div()
                        .flex_none()
                        .opacity(closed)
                        .child(KeyHint("⌘L".into())),
                )
            })
            .when(bar.shows_focus(window), |el| {
                el.child(
                    div()
                        .absolute()
                        .inset(space::s6())
                        .h(size::field_bar() - space::s12())
                        .child(focus_ring(radius::groove(), &look)),
                )
            });
        // Open, the line belongs to the words in it.
        let line = if open == 0. {
            bar.wire(
                line,
                Some(act(&view, |this, window, cx| {
                    this.turn_field(true, window, cx)
                })),
            )
            .into_any_element()
        } else {
            line.into_any_element()
        };
        let hover = view.clone();
        div()
            .absolute()
            .left(cut.field_left)
            .top(well.top())
            .w(cut.field_right - cut.field_left)
            .h(cut.field_bottom - well.top())
            .overflow_hidden()
            .key_context("Field")
            .occlude()
            .child(line)
            .when(open > 0., |el| {
                el.child(
                    div()
                        .flex()
                        .flex_col()
                        .px(pad())
                        .child(div().flex_none().h(space::s4()))
                        .child(controls.opacity(shown))
                        .child(div().flex_none().h(space::s12()))
                        .child(
                            div()
                                .relative()
                                .flex()
                                .flex_col()
                                .mx(-space::s4())
                                .child(
                                    div()
                                        .absolute()
                                        .top_0()
                                        .left_0()
                                        .size_full()
                                        .opacity(shown)
                                        .child(
                                            Slip::new("found", &place, radius::groove())
                                                .at_once(at_once),
                                        ),
                                )
                                .children(rows.into_iter().enumerate().map(|(i, found)| {
                                    let from = time::rows_from() + time::row_stagger() * i as f32;
                                    let here = motion::arrival(open, from);
                                    let hover = hover.clone();
                                    div()
                                        .id(("row", i))
                                        .opacity(here)
                                        .pt(px(time::row_rise() * (1. - here)))
                                        .on_mouse_move(move |_, _, cx| {
                                            if i != row {
                                                hover.update(cx, |this, cx| {
                                                    this.row = i;
                                                    this.row_by_keys = false;
                                                    cx.notify();
                                                })
                                            }
                                        })
                                        .child(found.place(&place, i))
                                })),
                        ),
                )
            })
    }
}
