//! A screen of round dots, each with its own size and colour. However many
//! they are, they are one small picture and one piece to draw.

use std::sync::Arc;

use gpui::{
    canvas, point, size, App, Bounds, IntoElement, Pixels, Point, RenderImage, Styled, Window,
};
use image::{Frame, ImageBuffer};

/// One dot: its colour, and its size from 0 to 1, where it touches the next.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Dot {
    pub rgb: [u8; 3],
    pub size: f32,
}

/// How many dots lie between two of the canvas in the finest screen that
/// grows out of it.
pub const EVERY: u32 = 8;

/// How early a dot comes as a tone gets stronger, from just under 1 for a dot
/// of the canvas itself down to 0. What is thin so stands on the canvas's own
/// dots, and everything stronger fills in between them.
pub fn order(x: u32, y: u32) -> f32 {
    const STEP: [[u32; 2]; 2] = [[0, 2], [3, 1]];
    let bit = |n: u32, k: u32| (n >> k & 1) as usize;
    let late = (0..3).fold(0, |late, k| late * 4 + STEP[bit(y, k)][bit(x, k)]);
    1. - (late as f32 + 0.5) / (EVERY * EVERY) as f32
}

/// Dots in rows, printed once.
#[derive(Clone)]
pub struct Screen {
    columns: u32,
    rows: u32,
    image: Arc<RenderImage>,
}

impl Screen {
    pub fn print(columns: u32, rows: u32, dot: impl Fn(u32, u32) -> Dot) -> Self {
        let mut bytes = Vec::with_capacity((columns * rows * 4) as usize);
        for row in 0..rows {
            for column in 0..columns {
                let Dot { rgb, size } = dot(column, row);
                let size = (size.clamp(0., 1.) * 255.).round() as u8;
                bytes.extend([rgb[2], rgb[1], rgb[0], size]);
            }
        }
        let picture = ImageBuffer::from_raw(columns, rows, bytes).expect("a picture of its size");
        let image = Arc::new(RenderImage::new([Frame::new(picture)]));
        Self {
            columns,
            rows,
            image,
        }
    }

    /// Draws it with the middle of its first dot at `first`.
    pub fn paint(&self, first: Point<Pixels>, pitch: Pixels, window: &mut Window) {
        let half = pitch / 2.;
        let at = first - point(half, half);
        let whole = size(pitch * self.columns as f32, pitch * self.rows as f32);
        // A picture that can't be drawn leaves the ground as it is.
        let _ = window.paint_dots(Bounds::new(at, whole), self.image.clone());
    }

    /// It is drawn no more.
    pub fn leave(self, cx: &mut App) {
        cx.drop_image(self.image, None);
    }

    /// The screen as a piece of the window.
    pub fn draw(self, pitch: Pixels) -> impl IntoElement {
        let whole = size(pitch * self.columns as f32, pitch * self.rows as f32);
        canvas(
            |_, _, _| (),
            move |at, _, window: &mut Window, _: &mut App| {
                self.paint(at.origin + point(pitch / 2., pitch / 2.), pitch, window)
            },
        )
        .w(whole.width)
        .h(whole.height)
    }
}
