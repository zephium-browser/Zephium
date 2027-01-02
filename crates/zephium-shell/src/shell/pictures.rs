//! The whole window, drawn to pictures without a screen.
//!
//! `ZEPHIUM_PICTURES=<directory> cargo test -p zephium-shell --lib pictures -- --ignored`
//!
//! `ZEPHIUM_SCENE` keeps the scenes whose name contains it, `ZEPHIUM_LOOK` is
//! `dark` or `light`, `ZEPHIUM_SIZE` is like `1440x900`. `ZEPHIUM_LIFE` is
//! `day`, `week`, `month` or `year`: every scene then starts from a made-up
//! person's profile of that size instead of an empty one. That, and the scenes
//! of `life.rs` and `week.rs`, need `--features life-check`. A web page is a
//! plain stand-in here, and the system's window material doesn't show: both are
//! judged in the running app.

use std::path::PathBuf;

use super::bench::{run_on, Bench, Stage};
use super::*;
use zephium_ui::Appearance;

mod answers;
mod bar;
mod blank;
pub(super) mod blocks;
mod chat;
mod coders;
mod companion;
mod devices;
mod documents;
mod evening;
mod extensions;
mod field;
mod first;
pub(super) mod form;
mod library;
#[cfg(feature = "life-check")]
mod life;
pub(super) mod search;
mod sessions;
mod settings;
mod side;
pub(super) mod sky;
mod talk;
mod tools;
pub(in crate::shell) use tools::task;
mod voice;
#[cfg(feature = "life-check")]
mod week;
mod window;

type Play = fn(&mut Shots) -> anyhow::Result<()>;

/// What one sees after some use.
#[cfg(feature = "life-check")]
const LIVED: &[(&str, Play)] = &[
    ("coders-parts", coders::parts),
    ("life", life::screens),
    ("returning", life::returning),
    ("returns", life::returns),
    ("new-day", life::new_day),
    ("in-hand", life::in_hand),
    ("stopped", life::stopped),
    ("sheets", life::sheets),
    ("chosen", life::chosen),
    ("aged", life::aged),
    ("week", week::week),
    ("earlier", life::earlier),
    ("far", life::far),
    ("home-life", life::home),
    ("empties", life::empties),
    ("home-looks", life::looks),
];
#[cfg(not(feature = "life-check"))]
const LIVED: &[(&str, Play)] = &[];

/// Each scene starts from an empty profile.
const SCENES: &[(&str, Play)] = &[
    ("start", |s| s.take("")),
    ("companion", companion::scenes),
    ("companion-field", companion::field),
    ("companion-voice", companion::voice),
    ("companion-keys", companion::own_keys),
    ("coders-bell", coders::bell),
    ("together", search::together),
    ("bar", bar::scenes),
    ("documents", documents::scenes),
    ("links-signs-one", |s| devices::capture(s, 1)),
    ("links-signs-two", |s| devices::capture(s, 2)),
    ("links-signs-five", |s| devices::capture(s, 5)),
    ("links-profiles", devices::profiles),
    ("ask-file", devices::files),
    ("outside", |shots| {
        shots.bench.update(|s, _, cx| {
            s.stop_before(
                Some(flow::StopView {
                    command: "".into(),
                    step: "Press “Notify me”?".into(),
                    site: "x-kom.pl".into(),
                    page: Some("Amazon Kindle Paperwhite 16GB".into()),
                    why: Some("So you hear when the Paperwhite is back in stock".into()),
                    target: None,
                    kind: flow::Consequence::Irreversible,
                    cost: None,
                    always: None,
                }),
                cx,
            );
        })?;
        shots.take("press")
    }),
    ("notes", notes),
    ("answers", |s| match std::env::var_os("ZEPHIUM_ANSWERS") {
        Some(_) => answers::answers(s),
        None => Ok(()),
    }),
    ("field", field::scenes),
    ("source-added", field::added),
    ("asking-film", field::film),
    ("talk", talk::scenes),
    ("chat", chat::scenes),
    ("told", chat::told),
    ("reads", chat::reads),
    ("deeds", chat::deeds_alone),
    ("heard", voice::heard),
    #[cfg(debug_assertions)]
    ("beside", talk::beside),
    ("tasks", tools::tasks),
    ("tasks-beside", tools::beside),
    ("tasks-whole", tools::whole),
    ("empty-tasks", tools::empty),
    ("time", tools::time),
    ("empty-time", tools::empty_time),
    ("notebook", tools::notebook),
    ("writing", tools::writing),
    ("note-card", tools::note_card),
    ("empty-notes", tools::empty_notes),
    ("bell", tools::bell),
    ("work", tools::work),
    ("evening", evening::evening),
    ("morning", evening::morning),
    ("names", evening::names),
    ("given", evening::given),
    ("library-history", library::history),
    ("library-downloads", library::downloads),
    ("library-bookmarks", library::bookmarks),
    ("library-week", library::week),
    ("library-long", library::long),
    ("library-moves", library::moves),
    ("library-passwords", library::passwords),
    ("library-extensions", extensions::beside),
    ("search", search::ordinary),
    ("day", search::day),
    ("steps", search::steps),
    ("known", search::known),
    ("weather", search::weather),
    ("handed", search::handed),
    ("arrival", search::arrival),
    ("opened", search::opened),
    ("wall", search::wall),
    ("both", search::both),
    ("several", search::several),
    ("guided", search::guided),
    ("first", first::scenes),
    ("form", form::scenes),
    ("blocks", blocks::scenes),
    ("upgrade", first::upgrade),
    ("exported", first::exported),
    ("faces", settings::faces),
    ("looks", settings::looks),
    ("moves", settings::moves),
    ("settings", settings::scenes),
    ("behind", settings::behind),
    ("passwords", settings::passwords),
    ("everywhere", settings::everywhere),
    ("allowed", settings::allowed),
    ("blank", blank::scenes),
    ("sky", sky::scenes),
    ("landing", sky::lands),
    ("opening", sky::opens),
    ("small-places", sky::empties),
    ("side", side::scenes),
    ("asked", side::asked),
    ("voice", voice::scenes),
    ("window", window::scenes),
    ("narrow", window::narrow),
    ("extensions", extensions::scenes),
    ("sessions", sessions::scenes),
    ("coders-bug", coders::bug),
    ("coders-film", coders::film),
    ("coders-guest", coders::guest),
    ("added", extensions::places),
];

/// The time between two pictures of something that moves.
fn frame() -> Duration {
    Duration::from_secs(1) / 30
}

struct Shots<'a> {
    bench: &'a mut Bench,
    dir: PathBuf,
    name: String,
}

impl Shots<'_> {
    /// Draws until everything has come to rest.
    fn rest(&mut self) -> anyhow::Result<()> {
        let b = &mut *self.bench;
        for _ in 0..30 {
            b.cx.run_until_parked();
            b.cx.update_window(b.window, |_, w, cx| {
                w.simulate_next_frame(cx);
                w.refresh();
                w.draw(cx).clear(cx);
            })?;
            // The window's own clock stands still until it is told.
            b.cx.advance_clock(frame());
            // What reads a file or asks the store gets a moment to answer.
            std::thread::sleep(frame() / 8);
        }
        Ok(())
    }

    /// Moves the pointer.
    fn point(&mut self, position: gpui::Point<gpui::Pixels>) -> anyhow::Result<()> {
        let b = &mut *self.bench;
        b.cx.update_window(b.window, |_, w, cx| {
            let moved = gpui::MouseMoveEvent {
                position,
                ..Default::default()
            };
            w.dispatch_event(gpui::PlatformInput::MouseMove(moved), cx);
        })
    }

    /// Saves the window as it is at rest.
    fn take(&mut self, step: &str) -> anyhow::Result<()> {
        self.rest()?;
        self.save(step)
    }

    /// Saves the frames of something that moves.
    fn film(&mut self, step: &str, frames: usize) -> anyhow::Result<()> {
        self.film_every(step, frames, frame())
    }

    fn film_every(&mut self, step: &str, frames: usize, every: Duration) -> anyhow::Result<()> {
        // What moves on the canvas goes by the time of the film too.
        let began = zephium_canvas::clock::now();
        for n in 0..frames {
            zephium_canvas::clock::hold(Some(began + every * n as u32));
            let b = &mut *self.bench;
            b.cx.run_until_parked();
            b.cx.update_window(b.window, |_, w, cx| {
                w.simulate_next_frame(cx);
                let began = std::time::Instant::now();
                w.draw(cx).clear(cx);
                println!("{step} {n}: {:?}", began.elapsed());
            })?;
            self.save(&format!("{step}-{n:02}"))?;
            self.bench.cx.advance_clock(every);
        }
        zephium_canvas::clock::hold(None);
        Ok(())
    }

    fn save(&mut self, step: &str) -> anyhow::Result<()> {
        let b = &mut *self.bench;
        let step = if step.is_empty() {
            String::new()
        } else {
            format!("-{step}")
        };
        let path = self.dir.join(format!("{}{step}.png", self.name));
        b.cx.capture_screenshot(b.window)?.save(&path)?;
        println!("{}", path.display());
        Ok(())
    }
}

fn notes(shots: &mut Shots) -> anyhow::Result<()> {
    shots.bench.update(|s, _, cx| {
        s.set_travel(Duration::ZERO, cx);
        for name in ["What matters", "Questions for Maya", "Packing"] {
            s.new_note(name.into());
        }
    })?;
    shots.bench.settle(
        |_| true,
        |s| s.cards().len() == 3 && s.waiting_edits.borrow().is_empty(),
    )?;
    shots.take("open")?;
    shots.bench.update(|s, w, cx| s.go_back(w, cx))?;
    shots.take("canvas")?;
    for (name, factor) in [("near", 1.18), ("closer", 1.025)] {
        shots.bench.update(|s, _, cx| {
            let at = s.area().free.center();
            s.canvas
                .update(cx, |canvas, cx| canvas.zoom_at(at, factor, true, cx));
        })?;
        shots.take(name)?;
    }
    Ok(())
}

#[test]
#[ignore = "draws pictures for people to look at"]
fn pictures() -> anyhow::Result<()> {
    let asked = |name: &str| std::env::var(name).unwrap_or_default();
    let dir = PathBuf::from(asked("ZEPHIUM_PICTURES"));
    anyhow::ensure!(dir.is_dir(), "ZEPHIUM_PICTURES names no directory");
    anyhow::ensure!(
        cfg!(feature = "life-check") || asked("ZEPHIUM_LIFE").is_empty(),
        "ZEPHIUM_LIFE needs --features life-check"
    );
    let (scene, look, size) = (
        asked("ZEPHIUM_SCENE"),
        asked("ZEPHIUM_LOOK"),
        asked("ZEPHIUM_SIZE"),
    );
    let (wide, high) = match size.split_once('x') {
        Some((wide, high)) => (wide.parse()?, high.parse()?),
        None => (1440., 900.),
    };
    for (word, appearance) in [("dark", Appearance::Dark), ("light", Appearance::Light)] {
        if !word.contains(look.as_str()) {
            continue;
        }
        for (name, play) in LIVED
            .iter()
            .chain(SCENES)
            .filter(|(name, _)| name.contains(&scene))
        {
            let stage = Stage {
                wide,
                high,
                look: appearance,
                renderer: gpui_platform::current_headless_renderer,
                kept: name.starts_with("library"),
            };
            run_on(stage, |bench| {
                play(&mut Shots {
                    bench,
                    dir: dir.clone(),
                    name: format!("{name}-{word}"),
                })
            })?;
        }
    }
    Ok(())
}
