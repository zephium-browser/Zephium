//! The window's own material over a live page.

use std::cell::Cell;
use std::ptr::NonNull;

use gpui::{AnyElement, App, IntoElement, NativeView, Window};
use objc2::{rc::Retained, runtime::Bool, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAppearance, NSAppearanceCustomization, NSAppearanceNameAqua, NSAppearanceNameDarkAqua,
    NSBezierPath, NSColor, NSImage, NSView, NSVisualEffectMaterial, NSVisualEffectView,
};
use objc2_foundation::{NSPoint, NSRect, NSSize};

/// The outline of what hangs from the window's upper edge: a line with hollow
/// shoulders, and a smaller piece beneath it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hung {
    /// The line, without its shoulders.
    pub wide: f64,
    pub high: f64,
    pub shoulder: f64,
    pub round: f64,
    pub piece: Option<Piece>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Piece {
    pub wide: f64,
    pub high: f64,
    pub round: f64,
    /// How round it is where it leaves the line.
    pub turn: f64,
}

impl Hung {
    fn size(&self) -> NSSize {
        NSSize::new(
            self.wide + self.shoulder * 2.,
            self.high + self.piece.map_or(0., |piece| piece.high),
        )
    }

    /// Counted from the upper left corner, down.
    fn path(&self) -> Retained<NSBezierPath> {
        let path = NSBezierPath::bezierPath();
        let to = |x: f64, y: f64| path.lineToPoint(NSPoint::new(x, y));
        let turn = |corner: (f64, f64), end: (f64, f64), round: f64| {
            path.appendBezierPathWithArcFromPoint_toPoint_radius(
                NSPoint::new(corner.0, corner.1),
                NSPoint::new(end.0, end.1),
                round,
            );
            to(end.0, end.1);
        };
        let (s, r, foot) = (self.shoulder, self.round, self.high);
        let (left, right) = (s, s + self.wide);
        path.moveToPoint(NSPoint::new(0., 0.));
        turn((left, 0.), (left, s), s);
        to(left, foot - r);
        turn((left, foot), (left + r, foot), r);
        if let Some(piece) = self.piece.filter(|piece| piece.high > 1.) {
            // One that has hardly come out has as much of its turns as there
            // is room for.
            let part = (piece.high / (piece.round + piece.turn)).min(1.);
            let (r, t) = (piece.round * part, piece.turn * part);
            let a = left + (self.wide - piece.wide) / 2.;
            let (b, end) = (a + piece.wide, foot + piece.high);
            to(a - t, foot);
            turn((a, foot), (a, foot + t), t);
            to(a, end - r);
            turn((a, end), (a + r, end), r);
            to(b - r, end);
            turn((b, end), (b, end - r), r);
            to(b, foot + t);
            turn((b, foot), (b + t, foot), t);
        }
        to(right - r, foot);
        turn((right, foot), (right, foot - r), r);
        to(right, s);
        turn((right, 0.), (right + s, 0.), s);
        path.closePath();
        path
    }

    fn image(self) -> Retained<NSImage> {
        let draw = block2::RcBlock::new(move |_: NSRect| {
            NSColor::blackColor().set();
            let path = self.path();
            path.fill();
            // The opening of the canvas has the exact edge. This goes a hair
            // further, so that no page shines through where the two meet.
            path.setLineWidth(1.);
            path.stroke();
            Bool::YES
        });
        NSImage::imageWithSize_flipped_drawingHandler(self.size(), true, &draw)
    }
}

/// Shows what stands behind the window, whatever lies between.
pub struct Veil {
    native: NativeView,
    view: Retained<NSVisualEffectView>,
    dark: Cell<Option<bool>>,
    shape: Cell<Option<Hung>>,
}

impl Veil {
    pub fn new(window: &mut Window, cx: &mut App) -> Option<Self> {
        let mtm = MainThreadMarker::new()?;
        let view = NSVisualEffectView::initWithFrame(
            NSVisualEffectView::alloc(mtm),
            NSRect::new(NSPoint::ZERO, NSSize::ZERO),
        );
        view.setMaterial(NSVisualEffectMaterial::Sidebar);
        let plain: &NSView = &view;
        // SAFETY: a live view of this thread that is in no other view.
        let native = unsafe { NativeView::new(NonNull::from(plain).cast(), window, cx) }.ok()?;
        // The canvas is opened in its shape, and what stands beside that stays.
        native.leave_ground();
        Some(Self {
            native,
            view,
            dark: Cell::new(None),
            shape: Cell::new(None),
        })
    }

    /// Fills what holds it, seen only inside `shape`.
    pub fn element(&self, shape: &Hung, dark: bool) -> AnyElement {
        // It is cut anew only while it moves.
        if self.shape.replace(Some(*shape)) != Some(*shape) {
            self.view.setMaskImage(Some(&shape.image()));
        }
        if self.dark.replace(Some(dark)) != Some(dark) {
            // SAFETY: these are AppKit's immutable appearance names.
            let name = unsafe {
                if dark {
                    NSAppearanceNameDarkAqua
                } else {
                    NSAppearanceNameAqua
                }
            };
            self.view
                .setAppearance(NSAppearance::appearanceNamed(name).as_deref());
        }
        self.native.clone().into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use objc2_app_kit::NSBitmapImageRep;

    /// Draws the mask and looks where it covers.
    #[test]
    fn the_mask_is_the_line_its_shoulders_and_the_piece() {
        let shape = Hung {
            wide: 640.,
            high: 40.,
            shoulder: 10.,
            round: 18.,
            piece: Some(Piece {
                wide: 560.,
                high: 42.,
                round: 18.,
                turn: 12.,
            }),
        };
        let data = shape.image().TIFFRepresentation().unwrap();
        let drawn = NSBitmapImageRep::imageRepWithData(&data).unwrap();
        let scale = drawn.pixelsWide() as f64 / shape.size().width;
        let covers = |x: f64, y: f64| {
            let (x, y) = ((x * scale) as isize, (y * scale) as isize);
            drawn.colorAtX_y(x, y).unwrap().alphaComponent() > 0.5
        };
        // The line, its shoulders at the window's edge and its round foot.
        assert!(covers(330., 20.) && covers(8., 0.5) && covers(652., 0.5));
        assert!(!covers(3., 8.) && !covers(657., 8.));
        assert!(!covers(11., 39.) && !covers(648., 39.));
        // The piece, hollow where it leaves the line and round at its foot.
        assert!(covers(330., 78.) && covers(49., 41.) && covers(611., 41.));
        assert!(!covers(41., 50.) && !covers(30., 60.));
        assert!(!covers(51., 81.) && !covers(608., 81.));
    }
}
