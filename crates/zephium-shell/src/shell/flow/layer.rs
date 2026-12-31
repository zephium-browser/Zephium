//! Pieces and run boards drawn on the canvas, in canvas units: what was
//! collected is set in our own type, values first, with where it came from
//! and how fresh it is.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, px, AnyElement, Context, Entity, EventEmitter, FontWeight, Hsla, InteractiveElement,
    IntoElement, ParentElement, Pixels, Render, StatefulInteractiveElement as _, Styled, Window,
};
use zephium_canvas::model::{Camera, Rect};
use zephium_canvas::Canvas;
use zephium_ui::look::Look as OldLook;
use zephium_ui::material::{edge_layer, Reach, Relief};
use zephium_ui::tokens::{radius, size, space, text, ActiveLook as _, Look, Step};

use super::{say, Better, BoardView, FlowIntent, Fresh, PieceView, Reading};
use crate::shell::search::{picture, spark, Ink, Z};

pub struct FlowLayer {
    frame: Entity<(Camera, Rect)>,
    look: OldLook,
    pieces: Vec<(PieceView, Rect)>,
    board: Option<(BoardView, Rect)>,
    icons: crate::shell::icons::Icons,
}

impl EventEmitter<FlowIntent> for FlowLayer {}

pub const PIECE_W: f32 = 280.;

/// The narrowest a value stands in a row of them.
const VALUE_W: f32 = 190.;
const ROW: f32 = 30.;
const HEAD: f32 = 28.;
const FOOT: f32 = 34.;
const STALE: f32 = 64.;
const PAD: f32 = 16.;
/// A board's own edge, and the room its name takes.
const BOARD_PAD: f32 = 28.;
const BOARD_HEAD: f32 = 108.;
const BOARD_NAME: f32 = 72.;
const PROBLEM: f32 = 48.;

impl FlowLayer {
    pub fn new(canvas: Entity<Canvas>, look: OldLook, cx: &mut Context<Self>) -> Self {
        Self {
            frame: canvas.read(cx).projection.frame.clone(),
            look,
            pieces: Vec::new(),
            board: None,
            icons: Default::default(),
        }
    }

    pub fn set_look(&mut self, look: OldLook, cx: &mut Context<Self>) {
        self.look = look;
        cx.notify();
    }

    pub fn set_pieces(&mut self, pieces: Vec<(PieceView, Rect)>, cx: &mut Context<Self>) {
        self.pieces = pieces;
        cx.notify();
    }

    pub fn set_board(&mut self, board: Option<(BoardView, Rect)>, cx: &mut Context<Self>) {
        self.board = board;
        cx.notify();
    }

    /// It stands elsewhere now.
    pub fn move_board(&mut self, at: Rect, cx: &mut Context<Self>) {
        if let Some((_, rect)) = self.board.as_mut().filter(|(_, rect)| *rect != at) {
            *rect = at;
            cx.notify();
        }
    }

    pub fn is_empty(&self) -> bool {
        self.pieces.is_empty() && self.board.is_none()
    }
}

fn is_value(piece: &PieceView) -> bool {
    matches!(piece.reading, Reading::Value { .. } | Reading::Count { .. })
}

fn body_height(piece: &PieceView, width: f32) -> f32 {
    let body = match &piece.reading {
        Reading::Value { .. } | Reading::Count { .. } => {
            52. + if piece.history.len() > 1 { 52. } else { 0. }
        }
        Reading::Text(t) => {
            let line = f32::from(text::reading().line);
            line * (t.chars().count() as f32 / (width / 7.5))
                .ceil()
                .clamp(1., 4.)
                + 8.
        }
        Reading::List(rows) => rows.len().min(6) as f32 * ROW + 4.,
        Reading::Table(rows) => {
            (rows.len().clamp(5, 6) as f32 + 1.) * f32::from(text::body().line + space::s12())
                + f32::from(space::s8())
        }
        Reading::Picture => {
            let aspect = piece.picture.as_ref().map_or(1.6, |p| p.aspect());
            width / aspect + 8.
        }
    };
    body + if matches!(piece.fresh, Fresh::Stale { .. }) {
        STALE
    } else {
        0.
    }
}

/// How tall a piece of `width` is, for placing it.
pub fn piece_height(piece: &PieceView, width: f32) -> f32 {
    PAD + HEAD + body_height(piece, width - PAD * 2.) + FOOT
}

/// Where each piece sits on a board `width` wide, below its head: the values
/// in rows first, then everything that takes reading.
pub fn board_places(board: &BoardView, width: f32) -> (Vec<Rect>, f32) {
    let gap = space::s24().as_f32();
    let inner = width - BOARD_PAD * 2.;
    let fits = |least: f32| ((inner + gap) / (least + gap)).floor().max(1.) as usize;
    let wide = |cols: usize| (inner - gap * (cols as f32 - 1.)) / cols as f32;
    let mut out = vec![Rect::new(0., 0., 0., 0.); board.pieces.len()];
    let mut y = if board.summary.is_empty() {
        BOARD_NAME
    } else {
        BOARD_HEAD
    };
    let (values, rest): (Vec<_>, Vec<_>) = board
        .pieces
        .iter()
        .enumerate()
        .partition(|(_, piece)| is_value(piece));
    if !values.is_empty() {
        let cols = fits(VALUE_W).min(values.len());
        let w = wide(cols);
        for row in values.chunks(cols) {
            let h = row
                .iter()
                .map(|(_, piece)| PAD + HEAD + body_height(piece, w))
                .fold(0., f32::max);
            for (c, (i, _)) in row.iter().enumerate() {
                out[*i] = Rect::new(BOARD_PAD + c as f32 * (w + gap), y, w, h);
            }
            y += h + gap / 2.;
        }
    }
    let cols = fits(PIECE_W).min(rest.len().max(1));
    let w = wide(cols);
    let mut heights = vec![y; cols];
    for (i, piece) in rest {
        let mut c = 0;
        for (n, height) in heights.iter().enumerate() {
            if *height < heights[c] - 0.5 {
                c = n;
            }
        }
        let h = PAD + HEAD + body_height(piece, w);
        out[i] = Rect::new(BOARD_PAD + c as f32 * (w + gap), heights[c], w, h);
        heights[c] += h + gap / 2.;
    }
    let bottom = heights.into_iter().fold(y, f32::max);
    let problems = if board.problems.is_empty() {
        0.
    } else {
        HEAD + PAD + board.problems.len() as f32 * PROBLEM
    };
    (out, bottom + problems + BOARD_PAD - gap / 2.)
}

/// Words on a step of the type scale at this zoom.
fn words(
    ink: &Ink,
    s: impl Into<gpui::SharedString>,
    step: Step,
    lines: usize,
    color: Hsla,
) -> AnyElement {
    ink.text(
        s,
        step.size.as_f32(),
        step.line.as_f32(),
        lines,
        color,
        FontWeight(step.weight),
    )
}

impl Render for FlowLayer {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let root = div().absolute().top_0().left_0().size_full();
        let (camera, view): (Camera, Rect) = *self.frame.read(cx);
        if view.size.x < 1. || self.is_empty() {
            return root;
        }
        let look = cx.look();
        let dark = look.is_dark();
        let ink = Ink {
            look: self.look,
            z: Z(camera.zoom()),
        };
        let place = |r: Rect| {
            let s = camera.project(r, view);
            div()
                .absolute()
                .left(px(s.origin.x - view.origin.x))
                .top(px(s.origin.y - view.origin.y))
                .w(px(s.size.x))
                .h(px(s.size.y))
        };
        // What lies outside the view is not drawn.
        let seen = |r: Rect| {
            let s = camera.project(r, view);
            s.end().x > view.origin.x
                && s.end().y > view.origin.y
                && s.origin.x < view.end().x
                && s.origin.y < view.end().y
        };
        let mut kids = Vec::new();
        for (piece, rect) in self.pieces.iter().filter(|(_, r)| seen(*r)) {
            let mut piece = piece.clone();
            piece.icon = piece.icon.map(|i| self.icons.tune(i, dark));
            kids.push(
                place(*rect)
                    .child(piece_card(&piece, &ink, rect.size.x, &look, cx))
                    .into_any_element(),
            );
        }
        if let Some((board, rect)) = self.board.as_ref().filter(|(_, r)| seen(*r)) {
            let mut board = board.clone();
            for piece in &mut board.pieces {
                piece.icon = piece.icon.take().map(|i| self.icons.tune(i, dark));
            }
            kids.push(
                place(*rect)
                    .child(board_card(&board, &ink, rect.size.x, &look, cx))
                    .into_any_element(),
            );
        }
        root.children(kids)
    }
}

/// The site's own mark, or nothing where it has none.
fn mark(piece: &PieceView, z: Z) -> Option<AnyElement> {
    let icon = piece.icon.clone()?;
    Some(
        gpui::img(icon)
            .size(z.of(size::mark()))
            .rounded(z.of(space::s4()))
            .into_any_element(),
    )
}

fn when(piece: &PieceView, look: &Look) -> (gpui::SharedString, Hsla) {
    match &piece.fresh {
        Fresh::Read(at) => (at.clone(), look.ink.tertiary),
        Fresh::Stale { since, .. } => (format!("Last read {since}").into(), look.status.wait.text),
    }
}

/// The surface of something that lies on the canvas, at this zoom.
fn surface(corner: Pixels, look: &Look) -> gpui::Div {
    div()
        .relative()
        .size_full()
        .flex()
        .flex_col()
        .rounded(corner)
        .font_family(text::family())
        .bg(look.tone.raised)
        .shadow(look.lifted(0.))
}

fn edge(corner: Pixels, look: &Look) -> impl IntoElement {
    edge_layer(corner, look.edge(Relief::Raised, Reach::Panel))
}

/// A piece that stands by itself on the canvas.
fn piece_card(
    piece: &PieceView,
    ink: &Ink,
    width: f32,
    look: &Look,
    cx: &mut Context<FlowLayer>,
) -> AnyElement {
    let z = ink.z;
    let corner = z.of(radius::card());
    let (at, at_ink) = when(piece, look);
    surface(corner, look)
        .px(z.u(PAD))
        .pt(z.u(PAD))
        .child(div().h(z.u(HEAD)).child(words(
            ink,
            piece.name.clone(),
            text::label(),
            1,
            look.ink.secondary,
        )))
        .child(
            div()
                .flex_1()
                .child(reading(piece, ink, width - PAD * 2., look, "card", cx)),
        )
        .child(
            div()
                .h(z.u(FOOT))
                .flex()
                .flex_none()
                .items_center()
                .gap(z.of(space::s6()))
                .children(mark(piece, z))
                .child(div().flex_1().min_w_0().child(words(
                    ink,
                    piece.site.clone(),
                    text::small(),
                    1,
                    look.ink.secondary,
                )))
                .child(words(ink, at, text::small(), 1, at_ink)),
        )
        .child(edge(corner, look))
        .into_any_element()
}

/// The same on a board, which holds it: no surface of its own.
fn piece_part(
    piece: &PieceView,
    ink: &Ink,
    width: f32,
    look: &Look,
    cx: &mut Context<FlowLayer>,
) -> AnyElement {
    let z = ink.z;
    let (at, at_ink) = when(piece, look);
    div()
        .size_full()
        .flex()
        .flex_col()
        .border_t_1()
        .border_color(look.guide)
        .pt(z.u(PAD))
        .child(
            div()
                .h(z.u(HEAD))
                .flex()
                .items_start()
                .gap(z.of(space::s6()))
                .children(mark(piece, z).map(|mark| {
                    div()
                        .flex()
                        .items_center()
                        .h(z.of(text::label().line))
                        .child(mark)
                }))
                .child(div().flex_1().min_w_0().child(words(
                    ink,
                    piece.name.clone(),
                    text::label(),
                    1,
                    look.ink.secondary,
                )))
                .child(words(
                    ink,
                    format!("{} · {at}", piece.site),
                    text::small(),
                    1,
                    at_ink,
                )),
        )
        .child(reading(piece, ink, width, look, "board", cx))
        .into_any_element()
}

fn reading(
    piece: &PieceView,
    ink: &Ink,
    width: f32,
    look: &Look,
    owner: &str,
    cx: &mut Context<FlowLayer>,
) -> AnyElement {
    let z = ink.z;
    let stale = matches!(piece.fresh, Fresh::Stale { .. });
    let strong = if stale {
        look.ink.secondary
    } else {
        look.ink.primary
    };
    let big =
        |words: gpui::SharedString| ink.text(words, 34., 42., 1, strong, FontWeight::SEMIBOLD);
    let line = |i: usize| {
        div()
            .h(z.u(ROW))
            .flex()
            .items_center()
            .gap(z.of(space::s8()))
            .when(i > 0, |el| el.border_t_1().border_color(look.guide))
    };
    let body: AnyElement = match &piece.reading {
        Reading::Value {
            value,
            change,
            better,
        } => div()
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .gap(z.of(space::s8()))
                    .h(z.u(52.))
                    .child(big(value.clone()))
                    .children(change.as_ref().map(|(by, since)| {
                        // Colour follows what it means to the person, not
                        // its sign.
                        let tone = match better {
                            Some(Better::Up) if *by > 0. => look.status.good.text,
                            Some(Better::Down) if *by < 0. => look.status.good.text,
                            Some(_) if *by != 0. => look.status.wait.text,
                            _ => look.ink.secondary,
                        };
                        let by = format!("{}{:.1}%", if *by >= 0. { "+" } else { "−" }, by.abs());
                        div()
                            .flex()
                            .items_baseline()
                            .gap(z.of(space::s4()))
                            .child(words(ink, by, text::label(), 1, tone))
                            .child(words(
                                ink,
                                since.clone(),
                                text::small(),
                                1,
                                look.ink.tertiary,
                            ))
                    })),
            )
            .when(piece.history.len() > 1, |el| {
                el.child(div().h(z.u(44.)).child(spark(
                    piece.history.clone(),
                    look.ink.secondary,
                    true,
                )))
            })
            .into_any_element(),
        Reading::Count { amount, noun } => div()
            .flex()
            .items_baseline()
            .gap(z.of(space::s8()))
            .h(z.u(52.))
            .child(big(amount.to_string().into()))
            .child(words(
                ink,
                noun.clone(),
                text::reading(),
                1,
                look.ink.secondary,
            ))
            .into_any_element(),
        Reading::Text(t) => words(ink, t.clone(), text::reading(), 4, strong),
        Reading::List(rows) => div()
            .children(rows.iter().take(6).enumerate().map(|(i, row)| {
                line(i).child(div().flex_1().min_w_0().child(words(
                    ink,
                    row.clone(),
                    text::body(),
                    1,
                    strong,
                )))
            }))
            .into_any_element(),
        Reading::Table(rows) => zephium_ui::parts::answer::Living::table(
            format!("{owner}-reading-{}", piece.id).into(),
            rows.clone(),
            zephium_ui::parts::answer::Scale(z.0),
        )
        .into_any_element(),
        Reading::Picture => match &piece.picture {
            Some(pic) => {
                let h = width / pic.aspect();
                let corner = z.of(radius::row());
                div()
                    .relative()
                    .w(z.u(width))
                    .h(z.u(h))
                    .child(picture(pic, z.u(width), z.u(h), corner, &ink.look))
                    .into_any_element()
            }
            None => words(
                ink,
                "Its picture is not here yet.",
                text::body(),
                1,
                look.ink.tertiary,
            ),
        },
    };
    let Fresh::Stale { why, .. } = &piece.fresh else {
        return body;
    };
    let id = piece.id;
    div()
        .child(body)
        .child(
            div()
                .h(z.u(STALE - 8.))
                .flex()
                .items_center()
                .gap(z.of(space::s8()))
                .child(div().flex_1().min_w_0().child(words(
                    ink,
                    say(*why),
                    text::small(),
                    2,
                    look.status.wait.text,
                )))
                .child(
                    div()
                        .id(zephium_ui::element_id(
                            b"agai",
                            u128::from_be_bytes(id.bytes()),
                        ))
                        .role(gpui::Role::Button)
                        .aria_label("Point again")
                        .tab_index(0)
                        .focus_visible(|el| el.shadow(look.focus_shadow()))
                        .flex()
                        .flex_none()
                        .items_center()
                        .h(z.of(size::control_s()))
                        .px(z.of(size::pad_s().1))
                        .rounded(z.of(size::control_s() / 2.))
                        .bg(look.fill.quiet)
                        .hover({
                            let over = look.fill.quiet_hover;
                            move |s| s.bg(over)
                        })
                        .on_click(
                            cx.listener(move |_, _, _, cx| cx.emit(FlowIntent::PointAgain(id))),
                        )
                        .child(words(
                            ink,
                            "Point again",
                            text::small(),
                            1,
                            look.ink.primary,
                        )),
                ),
        )
        .into_any_element()
}

fn board_card(
    board: &BoardView,
    ink: &Ink,
    width: f32,
    look: &Look,
    cx: &mut Context<FlowLayer>,
) -> AnyElement {
    let z = ink.z;
    let corner = z.of(radius::window());
    let (places, total) = board_places(board, width);
    let mut el = surface(corner, look).child(
        div()
            .absolute()
            .left(z.u(BOARD_PAD))
            .right(z.u(BOARD_PAD))
            .top(z.of(space::s24()))
            .flex()
            .flex_col()
            .gap(z.of(space::s4()))
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .gap(z.of(space::s12()))
                    .child(div().flex_1().min_w_0().child(words(
                        ink,
                        board.command.clone(),
                        text::heading(),
                        1,
                        look.ink.primary,
                    )))
                    .child(words(
                        ink,
                        board.when.clone(),
                        text::small(),
                        1,
                        look.ink.tertiary,
                    )),
            )
            .child(words(
                ink,
                board.summary.clone(),
                text::body(),
                2,
                look.ink.secondary,
            )),
    );
    for (piece, r) in board.pieces.iter().zip(places) {
        el = el.child(
            div()
                .absolute()
                .left(z.u(r.origin.x))
                .top(z.u(r.origin.y))
                .w(z.u(r.size.x))
                .h(z.u(r.size.y))
                .child(piece_part(piece, ink, r.size.x, look, cx)),
        );
    }
    if !board.problems.is_empty() {
        let tall = HEAD + PAD + board.problems.len() as f32 * PROBLEM;
        el = el.child(
            div()
                .absolute()
                .left(z.u(BOARD_PAD))
                .right(z.u(BOARD_PAD))
                .top(z.u(total - BOARD_PAD - tall))
                .flex()
                .flex_col()
                .border_t_1()
                .border_color(look.guide)
                .pt(z.u(PAD))
                .child(div().h(z.u(HEAD)).child(words(
                    ink,
                    "Not done",
                    text::label(),
                    1,
                    look.status.wait.text,
                )))
                .children(board.problems.iter().map(|(what, why)| {
                    div()
                        .h(z.u(PROBLEM))
                        .child(words(ink, what.clone(), text::label(), 1, look.ink.primary))
                        .child(words(ink, say(*why), text::small(), 1, look.ink.tertiary))
                })),
        );
    }
    el.child(edge(corner, look)).into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn piece(reading: Reading) -> PieceView {
        PieceView {
            id: 1.into(),
            name: "Piece".into(),
            site: "shop.example".into(),
            icon: None,
            reading,
            picture: None,
            fresh: Fresh::Read("Today".into()),
            history: vec![],
        }
    }

    #[test]
    fn a_board_shows_values_first_and_nothing_overlaps() {
        let count = |n| {
            piece(Reading::Count {
                amount: n,
                noun: "left".into(),
            })
        };
        let list = |n: usize| piece(Reading::List(vec!["row".into(); n]));
        let board = BoardView {
            command: "Morning".into(),
            when: "Today".into(),
            summary: "".into(),
            pieces: vec![
                list(5),
                count(3),
                list(2),
                count(9),
                piece(Reading::Picture),
            ],
            problems: vec![("Weather".into(), super::super::Why::Empty)],
        };
        for width in [360., 420., 760., 940.] {
            let (places, total) = board_places(&board, width);
            let values = [places[1], places[3]];
            let others = [places[0], places[2], places[4]];
            for v in values {
                for o in others {
                    assert!(v.end().y <= o.origin.y, "{width}");
                }
            }
            for (i, a) in places.iter().enumerate() {
                assert!(a.origin.x >= 0. && a.end().x <= width && a.end().y <= total);
                for b in &places[i + 1..] {
                    let apart = a.end().x <= b.origin.x
                        || b.end().x <= a.origin.x
                        || a.end().y <= b.origin.y
                        || b.end().y <= a.origin.y;
                    assert!(apart, "{width}");
                }
            }
        }
    }
}
