//! Small drawings of what Zephium does, for a day with nothing in it yet:
//! the same cards and lines as on the canvas, without words.

use gpui::{
    canvas, div, fill, point, px, size as area, Bounds, Div, ParentElement as _, Pixels,
    Styled as _, Window,
};
use zephium_ui::material::Outline;
use zephium_ui::parts::card::pane_edge;
use zephium_ui::tokens::{line, Look};

use super::gather::Start;

/// The room the drawings are made in. They are fitted to the room they get.
const ROOM: (f32, f32) = (240., 136.);
const CORNER: f32 = 5.;
/// The height of a line that stands for words.
const WORDS: f32 = 3.;

struct Pen<'a> {
    from: gpui::Point<Pixels>,
    scale: f32,
    look: Look,
    window: &'a mut Window,
}

impl Pen<'_> {
    fn bounds(&self, (x, y, w, h): (f32, f32, f32, f32)) -> Bounds<Pixels> {
        let s = self.scale;
        Bounds::new(
            self.from + point(px(x * s), px(y * s)),
            area(px(w * s), px(h * s)),
        )
    }
    fn card(&mut self, at: (f32, f32, f32, f32)) {
        let (bounds, corner) = (self.bounds(at), px(CORNER * self.scale));
        self.window
            .paint_quad(fill(bounds, self.look.tone.raised).corner_radii(corner));
        Outline::rounded(bounds, corner).paint(&pane_edge(&self.look), self.window);
    }
    /// A picture on a card: a quiet field.
    fn picture(&mut self, at: (f32, f32, f32, f32)) {
        let corner = px((CORNER - 2.) * self.scale);
        self.window
            .paint_quad(fill(self.bounds(at), self.look.fill.quiet_on).corner_radii(corner));
    }
    fn words(&mut self, x: f32, y: f32, wide: f32, strong: bool) {
        let ink = if strong {
            self.look.ink.tertiary
        } else {
            self.look.ink.faint
        };
        let at = self.bounds((x, y, wide, WORDS));
        self.window
            .paint_quad(fill(at, ink).corner_radii(at.size.height / 2.));
    }
    fn dot(&mut self, x: f32, y: f32, side: f32) {
        let at = self.bounds((x, y, side, side));
        let ink = self.look.ink.secondary;
        self.window
            .paint_quad(fill(at, ink).corner_radii(at.size.width / 2.));
    }
    fn link(&mut self, from: (f32, f32), to: (f32, f32)) {
        let s = self.scale;
        let at = |(x, y): (f32, f32)| self.from + point(px(x * s), px(y * s));
        let (a, b) = (at(from), at(to));
        let half = (b.x - a.x) / 2.;
        let mut path = gpui::PathBuilder::stroke(line::link());
        path.move_to(a);
        path.cubic_bezier_to(b, point(a.x + half, a.y), point(b.x - half, b.y));
        if let Ok(path) = path.build() {
            self.window.paint_path(path, self.look.ink.faint);
        }
    }
}

/// A question in the middle and what was found around it.
fn search(pen: &mut Pen) {
    let found = [
        (14., 14., 58., 40.),
        (14., 82., 58., 40.),
        (168., 10., 58., 34.),
        (168., 51., 58., 34.),
        (168., 92., 58., 34.),
    ];
    for (x, y, w, h) in found {
        let left = x < ROOM.0 / 2.;
        let from = (if left { 96. } else { 144. }, ROOM.1 / 2.);
        pen.link(from, (if left { x + w } else { x }, y + h / 2.));
    }
    for (x, y, w, h) in found {
        pen.card((x, y, w, h));
        pen.picture((x + 4., y + 4., 20., h - 8.));
        pen.words(x + 29., y + 8., 22., true);
        pen.words(x + 29., y + 15., 16., false);
    }
    pen.card((94., 58., 52., 20.));
    pen.dot(101., 65.5, 5.);
    pen.words(111., 66.5, 27., true);
}

/// Pages an agent read, and the answer it wrote from them.
fn ask(pen: &mut Pen) {
    for y in [12., 51., 90.] {
        pen.link((66., y + 17.), (96., ROOM.1 / 2.));
    }
    for y in [12., 51., 90.] {
        pen.card((14., y, 52., 34.));
        pen.picture((18., y + 4., 44., 16.));
        pen.words(19., y + 25., 26., false);
    }
    pen.card((96., 14., 130., 108.));
    pen.dot(106., 24., 6.);
    pen.words(117., 25.5, 54., true);
    for (i, wide) in [108., 96., 104., 62.].into_iter().enumerate() {
        pen.words(106., 42. + 9. * i as f32, wide, false);
    }
    for (i, part) in [1., 0.72, 0.46].into_iter().enumerate() {
        pen.picture((106., 84. + 11. * i as f32, 110. * part, 6.));
    }
}

/// One page, open.
fn open(pen: &mut Pen) {
    pen.card((44., 14., 152., 108.));
    pen.dot(53., 21.5, 5.);
    pen.words(63., 22.5, 44., true);
    pen.picture((48., 33., 144., 85.));
    pen.card((58., 43., 66., 30.));
    pen.words(64., 51., 40., true);
    pen.words(64., 60., 28., false);
    for (i, wide) in [70., 62., 48.].into_iter().enumerate() {
        pen.words(58., 84. + 9. * i as f32, wide, false);
    }
    pen.card((136., 43., 46., 62.));
}

pub(super) fn picture(start: Start, look: Look) -> Div {
    let drawing = canvas(
        |_, _, _| {},
        move |room, _, window, _| {
            let scale =
                (f32::from(room.size.width) / ROOM.0).min(f32::from(room.size.height) / ROOM.1);
            let from = room.center() - point(px(ROOM.0 * scale / 2.), px(ROOM.1 * scale / 2.));
            let mut pen = Pen {
                from,
                scale,
                look,
                window,
            };
            match start {
                Start::Search => search(&mut pen),
                Start::Ask => ask(&mut pen),
                Start::Open => open(&mut pen),
            }
        },
    )
    .size_full();
    div().child(drawing)
}
