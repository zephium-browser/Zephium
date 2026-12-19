//! What a new day can become, as small true pictures: a search drawn as a map,
//! an answer with what it was read from, and a page. They are made of the
//! cards, lines and words that stand on the canvas later, and they are still.

use std::sync::Arc;

use gpui::{
    canvas, div, fill, point, px, size as area, App, Bounds, ContentMask, Corners, Div, FontWeight,
    Hsla, ParentElement as _, Pixels, RenderImage, Styled as _, Window,
};
use zephium_ui::material::{Outline, Reach, Relief};
use zephium_ui::parts::card::pane_edge;
use zephium_ui::sign::Sign;
use zephium_ui::tokens::{line, Depth, Look, Mode, Near};

use super::gather::Start;
use crate::shell::paint;

/// The room the drawings are made in. They are fitted to the room they get.
const ROOM: (f32, f32) = (240., 136.);
/// How much smaller than on the canvas everything in them is.
const SMALL: f32 = 0.5;
const CORNER: f32 = 6.;
const PICTURE: f32 = 4.;
/// The sizes of a name, of the words under it and of a heading.
const NAME: f32 = 5.6;
const ABOUT: f32 = 4.8;
const HEADING: f32 = 7.2;

/// The pictures in them, read when the first of them is drawn and gone with
/// the first day.
pub(super) struct Album {
    places: [Arc<RenderImage>; 5],
    machines: [Arc<RenderImage>; 3],
    wikipedia: Arc<RenderImage>,
}

impl Album {
    pub fn read(cx: &App) -> Option<Self> {
        macro_rules! scene {
            ($name:literal) => {
                include_bytes!(concat!("../../../assets/first-day/", $name, ".svg"))
            };
        }
        let drawn = |bytes: &[u8]| cx.svg_renderer().render_single_frame(bytes, 1.).ok();
        Some(Self {
            places: [
                drawn(scene!("alfama"))?,
                drawn(scene!("tower"))?,
                drawn(scene!("tram"))?,
                drawn(scene!("sintra"))?,
                drawn(scene!("weather"))?,
            ],
            machines: [
                drawn(scene!("machine-compact"))?,
                drawn(scene!("machine-classic"))?,
                drawn(scene!("machine-lever"))?,
            ],
            wikipedia: Arc::new(crate::media::bundled_mark("wikipedia.org")?),
        })
    }
}

impl Album {
    /// Frees what the window kept of the pictures.
    pub fn forget(&self, window: &mut Window, cx: &mut App) {
        let all = self.places.iter().chain(&self.machines);
        for picture in all.chain([&self.wikipedia]) {
            cx.drop_image(picture.clone(), Some(window));
        }
    }
}

/// A place in the drawing: its corner, its width and its height.
type At = (f32, f32, f32, f32);

struct Pen<'a> {
    from: gpui::Point<Pixels>,
    scale: f32,
    look: Look,
    window: &'a mut Window,
    cx: &'a mut App,
}

impl Pen<'_> {
    fn point(&self, x: f32, y: f32) -> gpui::Point<Pixels> {
        self.from + point(px(x * self.scale), px(y * self.scale))
    }
    fn bounds(&self, (x, y, w, h): At) -> Bounds<Pixels> {
        Bounds::new(
            self.point(x, y),
            area(px(w * self.scale), px(h * self.scale)),
        )
    }
    fn fill(&mut self, at: At, corner: f32, tone: Hsla) {
        let corner = px(corner * self.scale);
        self.window
            .paint_quad(fill(self.bounds(at), tone).corner_radii(corner));
    }
    /// A card as it lies on the canvas.
    fn card(&mut self, at: At) {
        let (bounds, corner) = (self.bounds(at), px(CORNER * self.scale));
        let shadow = Near(SMALL * self.scale).shadows(self.look.shadow(Depth::Card));
        paint::shadows(self.window, bounds, corner, &shadow);
        self.fill(at, CORNER, self.look.tone.raised);
        let edge = self.look.edge(Relief::Raised, Reach::Panel);
        Outline::rounded(bounds, corner).paint(&edge, self.window);
    }
    fn picture(&mut self, at: At, picture: &Arc<RenderImage>) {
        let (bounds, corner) = (self.bounds(at), px(PICTURE * self.scale));
        paint::cover(self.window, bounds, Corners::all(corner), picture.clone());
        Outline::rounded(bounds, corner).paint(&pane_edge(&self.look), self.window);
    }
    /// A site's mark. It has its own shape, so no edge.
    fn mark(&mut self, at: At, mark: &Arc<RenderImage>) {
        paint::cover(
            self.window,
            self.bounds(at),
            Corners::default(),
            mark.clone(),
        );
    }
    /// Words around the line at `y`. Says how wide they came out.
    fn words(
        &mut self,
        x: f32,
        y: f32,
        max: f32,
        size: f32,
        words: &'static str,
        ink: Hsla,
    ) -> f32 {
        let weight = if size == HEADING {
            FontWeight::SEMIBOLD
        } else if size == NAME {
            FontWeight::MEDIUM
        } else {
            FontWeight::NORMAL
        };
        let origin = self.point(x, y) - point(px(0.), px(size * self.scale * 0.65));
        let style = paint::Text {
            size: size * self.scale,
            weight,
            color: ink,
            max: max * self.scale,
        };
        paint::line(self.window, self.cx, words.into(), origin, style) / self.scale
    }
    fn centred(&mut self, x: f32, y: f32, size: f32, words: &'static str, ink: Hsla) {
        // Measured out of sight first, then set around its middle.
        let wide = self.words(x, y, ROOM.0, size, words, gpui::transparent_black());
        self.words(x - wide / 2., y, ROOM.0, size, words, ink);
    }
    fn sign(&mut self, x: f32, y: f32, side: f32, sign: Sign, ink: Hsla) {
        let at = self.point(x, y);
        let side = px(side * self.scale);
        sign.paint(at.x, at.y, side, ink, self.window, self.cx);
    }
    fn link(&mut self, from: (f32, f32), to: (f32, f32)) {
        let (a, b) = (self.point(from.0, from.1), self.point(to.0, to.1));
        let half = (b.x - a.x) / 2.;
        let mut path = gpui::PathBuilder::stroke(line::link());
        path.move_to(a);
        path.cubic_bezier_to(b, point(a.x + half, a.y), point(b.x - half, b.y));
        if let Ok(path) = path.build() {
            self.window.paint_path(path, self.look.link);
        }
    }
}

/// The question in the middle and what was found around it.
fn search(pen: &mut Pen, album: &Album) {
    const FOUND: [(At, &str, &str); 5] = [
        ((8., 14., 74., 44.), "Alfama", "The old town"),
        ((8., 78., 74., 44.), "Belém", "The tower"),
        ((164., 5., 70., 38.), "Tram 28", "Up the hill"),
        ((164., 49., 70., 38.), "Sintra", "By train"),
        ((164., 93., 70., 38.), "March", "Mild, 18°"),
    ];
    let ink = pen.look.ink;
    for ((x, y, w, h), ..) in FOUND {
        let left = x < ROOM.0 / 2.;
        let from = (if left { 92. } else { 154. }, ROOM.1 / 2.);
        pen.link(from, (if left { x + w } else { x }, y + h / 2.));
    }
    for ((at, name, about), picture) in FOUND.into_iter().zip(&album.places) {
        let (x, y, w, h) = at;
        let wide = h * 0.8;
        pen.card(at);
        pen.picture((x + 3., y + 3., wide, h - 6.), picture);
        let (left, room) = (x + wide + 7., w - wide - 9.);
        pen.words(left, y + h / 2. - 4., room, NAME, name, ink.primary);
        pen.words(left, y + h / 2. + 4., room, ABOUT, about, ink.tertiary);
    }
    pen.card((90., 58., 66., 20.));
    pen.sign(95., 68., 8., Sign::Search, ink.secondary);
    pen.words(106., 68., 48., NAME, "Lisbon, March", ink.primary);
}

/// Pages an agent read, and the answer it wrote from them.
fn ask(pen: &mut Pen, album: &Album) {
    const READ: [&str; 3] = ["Long test", "Prices today", "What owners say"];
    const COMPARED: [(&str, &str, f32); 3] = [
        ("Compact", "$249", 0.94),
        ("Classic", "$289", 0.81),
        ("Lever", "$219", 0.62),
    ];
    let ink = pen.look.ink;
    let top = |i: usize| 7. + 42. * i as f32;
    for i in 0..READ.len() {
        pen.link((68., top(i) + 19.), (90., ROOM.1 / 2.));
    }
    for (i, (name, picture)) in READ.into_iter().zip(&album.machines).enumerate() {
        pen.card((8., top(i), 60., 38.));
        pen.picture((11., top(i) + 3., 54., 22.), picture);
        pen.words(12., top(i) + 31., 53., ABOUT, name, ink.secondary);
    }
    pen.card((90., 9., 142., 118.));
    pen.sign(98., 21., 9., Sign::Agent, ink.secondary);
    pen.words(
        111.,
        21.,
        116.,
        HEADING,
        "Take the compact one",
        ink.primary,
    );
    let said = [
        "It is ready in seconds, steams milk well",
        "and leaves $51 of your $300.",
    ];
    for (i, words) in said.into_iter().enumerate() {
        pen.words(
            98.,
            36. + 8. * i as f32,
            130.,
            ABOUT + 0.4,
            words,
            ink.secondary,
        );
    }
    pen.fill((98., 55., 126., 0.6), 0., ink.faint);
    for (i, (name, price, part)) in COMPARED.into_iter().enumerate() {
        let y = 67. + 19. * i as f32;
        let best = i == 0;
        let strong = if best { ink.primary } else { ink.secondary };
        pen.words(98., y, 60., NAME, name, strong);
        let wide = pen.words(0., y, 40., NAME, price, gpui::transparent_black());
        pen.words(224. - wide, y, 40., NAME, price, strong);
        let track = pen.look.fill.quiet_on;
        pen.fill((98., y + 7., 126., 3.4), 1.7, track);
        let tone = if best { ink.primary } else { ink.tertiary };
        pen.fill((98., y + 7., 126. * part, 3.4), 1.7, tone);
    }
}

/// One page, open on its card.
fn open(pen: &mut Pen, album: &Album) {
    const SPOKEN: [(f32, f32, &str); 6] = [
        (87., 60., "English"),
        (153., 60., "Español"),
        (78., 76., "Deutsch"),
        (162., 76., "Français"),
        (87., 92., "Italiano"),
        (153., 92., "Português"),
    ];
    let ink = pen.look.ink;
    pen.card((34., 7., 172., 122.));
    pen.mark((40., 11.5, 7., 7.), &album.wikipedia);
    pen.words(51., 15., 120., NAME, "Wikipedia", ink.primary);
    // A page is white whatever the window is.
    let page = (37., 23., 166., 103.);
    pen.fill(page, PICTURE, gpui::white());
    let (strong, quiet) = (gpui::black().opacity(0.88), gpui::black().opacity(0.56));
    pen.centred(120., 34., HEADING + 3., "Wikipedia", strong);
    pen.centred(120., 43.5, ABOUT, "The Free Encyclopedia", quiet);
    pen.mark((108., 63., 24., 24.), &album.wikipedia);
    let link = Look::new(Mode::Light).accent.text;
    for (x, y, name) in SPOKEN {
        pen.centred(x, y, NAME, name, link);
    }
    let field = (72., 105., 96., 13.);
    let at = pen.bounds(field);
    let corner = px(3. * pen.scale);
    let edge = zephium_ui::material::Edge::closed(gpui::black().opacity(0.22), line::edge());
    Outline::rounded(at, corner).paint(&edge, pen.window);
    pen.sign(76., 111.5, 7., Sign::Search, quiet);
    pen.words(86., 111.5, 70., ABOUT, "Lisbon", strong);
}

pub(super) fn picture(start: Start, album: Option<Arc<Album>>, look: Look) -> Div {
    let drawing = canvas(
        |_, _, _| {},
        move |room, _, window, cx| {
            let Some(album) = album else { return };
            let scale =
                (f32::from(room.size.width) / ROOM.0).min(f32::from(room.size.height) / ROOM.1);
            let whole = area(px(ROOM.0 * scale / 2.), px(ROOM.1 * scale / 2.));
            let from = room.center() - point(whole.width, whole.height);
            window.with_content_mask(Some(ContentMask { bounds: room }), |window| {
                let mut pen = Pen {
                    from,
                    scale,
                    look,
                    window,
                    cx,
                };
                match start {
                    Start::Search => search(&mut pen, &album),
                    Start::Ask => ask(&mut pen, &album),
                    Start::Open => open(&mut pen, &album),
                }
            });
        },
    )
    .size_full();
    div().child(drawing)
}
