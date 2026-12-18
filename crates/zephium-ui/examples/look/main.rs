//! The foundation of Zephium's look, drawn by the app's own renderer.
//!
//! `cargo run -p zephium-ui --example look -- <directory> [part …]`
//!
//! Writes the pictures without opening a window. With `--live` in place of the
//! directory it opens the same window, to be used by hand.

mod controls;
mod corners;
mod glyph;
mod live;
mod material;
mod motion;
mod numbers;
mod sheet;
mod strips;
mod studio;
mod tokens;
mod walk;
mod window;

use gpui::{px, size, AppContext as _};

use crate::studio::Studio;
use crate::tokens::{Look, Mode};
use crate::window::pictures::Pictures;
use crate::window::{Scene, Workspace};

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let dir = args.next().unwrap_or_else(|| ".".into());
    if dir == "--live" {
        return live::run();
    }
    let parts: Vec<String> = args.collect();
    let wants = |part: &str| parts.is_empty() || parts.iter().any(|p| p == part);
    let mut studio = Studio::new(dir.into())?;
    let apps = studio.apps();
    let pictures = studio
        .cx
        .update(|cx| Pictures::new(apps, window::SIZE, cx))?;
    for (mode, name) in [(Mode::Dark, "dark"), (Mode::Light, "light")] {
        studio.wear(Look::new(mode));
        if wants("controls") {
            let apps = studio.apps();
            studio.picture(
                &format!("controls-{name}"),
                size(px(1440.), px(1596.)),
                move |window, cx| cx.new(|cx| sheet::Sheet::new(apps, window, cx)),
            )?;
        }
        for (part, scene, open) in [
            ("window", Scene::Busy, true),
            ("window-quiet", Scene::Quiet, false),
        ] {
            if wants(part) {
                let pictures = pictures.clone();
                studio.picture(
                    &format!("{part}-{name}"),
                    window::SIZE,
                    move |window, cx| {
                        cx.new(|cx| Workspace::pictured(scene, open, pictures, window, cx))
                    },
                )?;
            }
        }
        // The same window with nothing from the system behind it.
        if wants("window-solid") {
            studio.wear(Look::new(mode).solid());
            let pictures = pictures.clone();
            studio.picture(
                &format!("window-solid-{name}"),
                window::SIZE,
                move |window, cx| {
                    cx.new(|cx| Workspace::pictured(Scene::Busy, false, pictures, window, cx))
                },
            )?;
            studio.wear(Look::new(mode));
        }
        if wants("motion") {
            strips::write(&mut studio, &pictures, name)?;
        }
    }
    if wants("walk") {
        studio.wear(Look::new(Mode::Dark));
        walk::write(&mut studio, &pictures)?;
    }
    if wants("numbers") {
        numbers::contrasts();
        numbers::cost(&mut studio)?;
    }
    Ok(())
}
