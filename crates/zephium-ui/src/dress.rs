//! Puts the look on: the tokens, the kit's text editing under them, and the
//! look file while it is being worked on.

use std::path::Path;
use std::sync::Arc;
use std::time::SystemTime;

use gpui::{App, AppContext as _};
use gpui_component::{Theme, ThemeMode};

use crate::movement;
use crate::tokens::{text, ActiveLook as _, File, Look};

/// The file every colour and number of the look is in, as the source has it.
pub const LOOK_FILE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/src/look.toml");

/// Sets the look and dresses the kit's text editing in it.
pub fn wear(look: Look, cx: &mut App) {
    cx.set_global(look);
    let mode = if look.is_dark() {
        ThemeMode::Dark
    } else {
        ThemeMode::Light
    };
    Theme::change(mode, None, cx);
    Theme::update(cx, |theme| {
        theme.font_family = text::family().into();
        theme.font_size = text::body().size;
        let c = &mut theme.colors;
        c.background = gpui::transparent_black();
        c.foreground = look.ink.primary;
        c.muted_foreground = look.ink.tertiary;
        c.caret = look.ink.primary;
        c.selection = look.marked;
    });
}

/// Draws with the look file again each time it is saved. One that can't be
/// read changes nothing, and the terminal says why. `wear_again` puts the new
/// look on, for an owner that dresses more than this library.
pub fn follow(path: Arc<Path>, cx: &App, wear_again: impl Fn(Look, &mut App) + 'static) {
    cx.spawn(async move |cx| {
        let mut last: Option<SystemTime> = None;
        loop {
            let here = path.clone();
            let read = cx.background_spawn(async move {
                let saved = std::fs::metadata(&here)
                    .and_then(|file| file.modified())
                    .ok();
                let words = saved
                    .filter(|_| saved != last)
                    .and_then(|_| std::fs::read_to_string(&here).ok());
                (saved, words)
            });
            let (saved, words) = read.await;
            if let Some(words) = words {
                last = saved;
                match File::read(&words) {
                    Ok(file) => cx.update(|cx| {
                        file.take_effect();
                        let now = cx.look();
                        let look = Look {
                            reduce_motion: now.reduce_motion,
                            ..Look::new(now.mode)
                        };
                        wear_again(look, cx);
                        cx.refresh_windows();
                    }),
                    Err(error) => {
                        eprintln!("The look stays as it was. {}\n{error}", path.display())
                    }
                }
            }
            cx.background_executor().timer(movement::LOOK_EVERY).await;
        }
    })
    .detach();
}
