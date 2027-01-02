//! The foundation of Zephium's look, drawn by the app's own renderer.
//!
//! `cargo run -p zephium-ui --example look -- <directory> [part …]`
//!
//! Writes the pictures without opening a window. With `--live` in place of the
//! directory it opens the same window, to be used by hand, and draws it again
//! each time `look.toml` is saved. `--look <file>` first tries another file.

mod feel;
mod live;
mod numbers;
mod sheet;
mod strips;
mod studio;
mod tables;
mod walk;
mod window;

use std::path::PathBuf;

use anyhow::Context as _;
use gpui::{px, size, AppContext as _};

use crate::studio::Studio;
use crate::window::pictures::Pictures;
use crate::window::{Scene, Workspace};
use zephium_ui::tokens::{File, Look, Mode};

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1).peekable();
    let file = match args.next_if(|arg| arg == "--look") {
        Some(_) => Some(PathBuf::from(args.next().context("--look needs a file")?)),
        None => None,
    };
    if let Some(file) = &file {
        let words = std::fs::read_to_string(file).with_context(|| file.display().to_string())?;
        File::read(&words)?.take_effect();
    }
    let dir = args.next().unwrap_or_else(|| ".".into());
    if dir == "--live" {
        return live::run(file, args.any(|arg| arg == "--measure"));
    }
    let parts: Vec<String> = args.collect();
    let wants = |part: &str| parts.is_empty() || parts.iter().any(|p| p == part);
    let mut studio = Studio::new(dir.into())?;
    let apps = studio.apps();
    let pictures = studio
        .cx
        .update(|cx| Pictures::new(apps, cx)?.with_desktop(window::SIZE, cx))?;
    for (mode, name) in [(Mode::Dark, "dark"), (Mode::Light, "light")] {
        studio.wear(Look::new(mode));
        if wants("controls") {
            let apps = studio.apps();
            studio.picture(
                &format!("controls-{name}"),
                size(px(1440.), px(1600.)),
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
        if wants("table") {
            tables::write(&mut studio, mode, name)?;
        }
        if wants("motion") {
            strips::write(&mut studio, &pictures, name)?;
        }
    }
    if wants("walk") {
        studio.wear(Look::new(Mode::Dark));
        walk::write(&mut studio, &pictures)?;
    }
    if parts.iter().any(|part| part == "feel") {
        studio.wear(Look::new(Mode::Dark));
        feel::build(&mut studio, &pictures)?;
    }
    if wants("numbers") {
        numbers::contrasts();
        numbers::cost(&mut studio)?;
    }
    Ok(())
}
