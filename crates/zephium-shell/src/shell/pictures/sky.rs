//! The sky of an empty canvas at four hours, and the first page landing.

use std::path::PathBuf;

use super::*;
use crate::model::{Ask, Intent, Open, Origin};
use crate::shell::sky::Hour;

const HOURS: [(&str, f32, f32); 4] = [
    ("morning", 0.035, 0.),
    ("noon", 0.46, 0.),
    ("evening", 0.975, 0.),
    ("night", 1.6, 0.78),
];

fn at(shots: &mut Shots, (_, day, night): (&str, f32, f32)) -> anyhow::Result<()> {
    shots.bench.update(|s, _, cx| {
        s.sky.hour = Some(Hour {
            day,
            night,
            moon: moon(),
        });
        cx.notify();
    })?;
    for _ in 0..8 {
        shots.rest()?;
        if shots.bench.read(|s| s.sky_part()) >= 1. {
            return Ok(());
        }
    }
    anyhow::bail!("the sky didn't rise")
}

/// The moon as it was on the night of 2 January 2027, or how old it is asked
/// to be.
fn moon() -> f32 {
    let asked = std::env::var("ZEPHIUM_MOON").ok();
    asked.and_then(|age| age.parse().ok()).unwrap_or(0.84)
}

pub(super) fn scenes(shots: &mut Shots) -> anyhow::Result<()> {
    for hour in HOURS {
        at(shots, hour)?;
        shots.take(hour.0)?;
    }
    shots.bench.update(|s, w, cx| s.toggle_sidebar(w, cx))?;
    shots.rest()?;
    shots.take("alone")
}

/// The first page lands, and the sky becomes the canvas.
pub(super) fn lands(shots: &mut Shots) -> anyhow::Result<()> {
    at(
        shots,
        if shots.name.ends_with("light") {
            HOURS[1]
        } else {
            HOURS[3]
        },
    )?;
    shots.film_every("lands-a", 4, frame())?;
    // Nothing moves before the film goes on.
    zephium_canvas::clock::hold(Some(zephium_canvas::clock::now()));
    shots.bench.update(|s, _, _| {
        s.enqueue(Ask::Edit(Intent::Open {
            content: Open::Page {
                url: "https://en.wikipedia.org/wiki/Cloud".into(),
                title: "Cloud".into(),
            },
            origin: Origin::Field,
        }))
    })?;
    shots.bench.settle(|_| true, |s| !s.cards().is_empty())?;
    let dir = PathBuf::from(std::env::var("ZEPHIUM_PAGES").unwrap_or_default());
    let picture = std::fs::read(dir.join("page.png")).ok();
    let picture = picture.and_then(|bytes| media::decode(&bytes, 1280));
    if let Some(picture) = picture {
        shots.bench.update(|s, _, cx| {
            let id = s.cards()[0].id;
            let media = &mut s.board.borrow_mut().media;
            media.set_picture(id, picture.into(), cx);
            media.set_clear(id, true);
        })?;
    }
    shots.film_every("lands-b", 36, frame())?;
    shots.take("rest")
}

/// The field is pressed over the sky, and let go again.
pub(super) fn opens(shots: &mut Shots) -> anyhow::Result<()> {
    at(
        shots,
        HOURS[if shots.name.ends_with("light") { 1 } else { 3 }],
    )?;
    shots.bench.update(|s, w, cx| s.new_field(w, cx))?;
    shots.film_every("open", 24, frame())?;
    shots.bench.update(|s, w, cx| s.field.close(w, cx))?;
    shots.film_every("shut", 20, frame())
}

/// Places with nothing in them yet, at the side and as large as they get.
pub(super) fn empties(shots: &mut Shots) -> anyhow::Result<()> {
    use crate::shell::places::Panel;
    for (name, panel) in [
        ("history", Panel::History),
        ("downloads", Panel::Downloads),
        ("bookmarks", Panel::Bookmarks),
        ("tasks", Panel::Tasks),
        ("notes", Panel::Notes),
        ("passwords", Panel::Passwords),
    ] {
        shots.bench.update(|s, _, cx| s.bring(panel, cx))?;
        shots.rest()?;
        shots.take(name)?;
    }
    Ok(())
}
