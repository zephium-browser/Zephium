//! Small drawings for places with nothing in them, in the dots of the canvas.
//! They are of one sky: what is seen in it stands for what will be here.

use std::cell::RefCell;
use std::collections::HashMap;

use gpui::{div, App, IntoElement, ParentElement as _, RenderOnce, Window};

use super::dots::{Dot, Screen, EVERY};
use crate::tokens::{size, ActiveLook as _, Mode};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, IntoElement)]
pub enum Drawing {
    /// The moon from night to night: days that were.
    History,
    /// A cloud that rains: what comes down.
    Downloads,
    /// Stars somebody joined: what is kept.
    Bookmarks,
    /// An eclipse: what is there and not shown.
    Passwords,
    /// The sun over a low cloud: nothing in its way.
    Tasks,
    /// Paper that flies.
    Notes,
    /// The sun on still water: nothing stirs.
    Calm,
    /// One small cloud in a wide sky: nothing like it.
    Nothing,
}

thread_local! {
    /// Each is made once for a look and then lies with the window's pictures.
    static MADE: RefCell<HashMap<(Drawing, bool), Screen>> = RefCell::default();
}

impl Drawing {
    #[cfg(test)]
    const ALL: [Self; 8] = [
        Self::History,
        Self::Downloads,
        Self::Bookmarks,
        Self::Passwords,
        Self::Tasks,
        Self::Notes,
        Self::Calm,
        Self::Nothing,
    ];

    fn bytes(self) -> &'static [u8] {
        match self {
            Self::History => include_bytes!("../../assets/dots/history.png"),
            Self::Downloads => include_bytes!("../../assets/dots/downloads.png"),
            Self::Bookmarks => include_bytes!("../../assets/dots/bookmarks.png"),
            Self::Passwords => include_bytes!("../../assets/dots/passwords.png"),
            Self::Tasks => include_bytes!("../../assets/dots/tasks.png"),
            Self::Notes => include_bytes!("../../assets/dots/notes.png"),
            Self::Calm => include_bytes!("../../assets/dots/calm.png"),
            Self::Nothing => include_bytes!("../../assets/dots/nothing.png"),
        }
    }

    /// Red holds the light of each dot for the dark look, green its ink for
    /// the light one.
    fn make(self, mode: Mode, rgb: [u8; 3]) -> Option<Screen> {
        let picture = image::load_from_memory(self.bytes()).ok()?.into_rgb8();
        let (columns, rows) = picture.dimensions();
        let channel = usize::from(mode == Mode::Light);
        Some(Screen::print(columns, rows, |x, y| Dot {
            rgb,
            size: (f32::from(picture.get_pixel(x, y)[channel]) / 255.).sqrt() * 0.92,
        }))
    }
}

impl RenderOnce for Drawing {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let ink = gpui::Rgba::from(if look.is_dark() {
            look.sky.text
        } else {
            look.sky.solid
        });
        let rgb = [ink.r, ink.g, ink.b].map(|c| (c * 255.).round() as u8);
        let screen = MADE.with_borrow_mut(|made| {
            if let Some(screen) = made.get(&(self, look.is_dark())) {
                return Some(screen.clone());
            }
            let screen = self.make(look.mode, rgb)?;
            made.insert((self, look.is_dark()), screen.clone());
            Some(screen)
        });
        // Nobody misses anything who can't see it.
        div().children(screen.map(|screen| screen.draw(size::grid() / EVERY as f32)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_drawing_can_be_made_for_both_looks() {
        for drawing in Drawing::ALL {
            for mode in [Mode::Dark, Mode::Light] {
                assert!(drawing.make(mode, [200; 3]).is_some(), "{drawing:?}");
            }
        }
    }
}
