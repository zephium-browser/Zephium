//! The launcher over a made-up desktop, drawn to pictures without a screen.
//!
//! `ZEPHIUM_PICTURES=<directory> ZEPHIUM_DESK=<directory> cargo test -p zephium-shell --lib launcher::pictures -- --ignored`
//!
//! The desk directory holds `<name>-sharp.png` and `<name>-soft.png` of a
//! desktop, and pictures of pages. Nothing of the person's own is read: apps
//! are those that come with the system, everything else is written here.

use std::path::PathBuf;

use gpui::{
    div, img, prelude::*, px, size, AnyWindowHandle, HeadlessAppContext, Keystroke, ObjectFit,
    Render,
};
use zephium_ui::parts::launcher::{corners, whole, with_air};
use zephium_ui::tokens::{radius, ActiveLook as _};
use zephium_ui::Appearance;

use super::*;
use crate::media;

mod keys;

#[path = "made.rs"]
pub(super) mod made;
pub(crate) use made::clips as made_clips;
use made::Made;

/// A desktop with the launcher where it opens.
struct Desk {
    launcher: Entity<Launcher>,
    sharp: Option<Arc<RenderImage>>,
    soft: Option<Arc<RenderImage>>,
    /// It is closed, before it opens and after.
    gone: Rc<std::cell::Cell<bool>>,
    /// What is pressed, written below it in a film.
    pressed: Rc<RefCell<SharedString>>,
}

const WIDE: f32 = 1100.;
const HIGH: f32 = 680.;

impl Render for Desk {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use zephium_ui::tokens::size;
        let look = cx.look();
        let (whole, air) = (whole(), with_air(whole()));
        let (sides, above, _) = size::launcher_air();
        let left = (px(WIDE) - whole.width) / 2.;
        let top = px(90.);
        let screen = |image: Option<Arc<RenderImage>>| {
            image.map(|image| {
                img(image)
                    .absolute()
                    .w(px(WIDE))
                    .h(px(HIGH))
                    .object_fit(ObjectFit::Cover)
            })
        };
        let pressed = self.pressed.borrow().clone();
        let desk = div()
            .relative()
            .size_full()
            .children(screen(self.sharp.clone()))
            .children((!pressed.is_empty()).then(|| {
                div()
                    .absolute()
                    .bottom(px(28.))
                    .w_full()
                    .flex()
                    .justify_center()
                    .child(
                        div()
                            .p(px(10.))
                            .rounded(radius::window())
                            .bg(look.tone.material)
                            .child(zephium_ui::parts::launcher::KeyCaps::new(pressed)),
                    )
            }));
        if self.gone.get() {
            return desk;
        }
        // The system lays its material under each piece: the desktop, blurred.
        let under = |from: gpui::Pixels, high: gpui::Pixels, round: gpui::Pixels| {
            let top = top + from;
            div()
                .absolute()
                .left(left)
                .top(top)
                .w(whole.width)
                .h(high)
                .rounded(round)
                .overflow_hidden()
                .children(screen(self.soft.clone()).map(|i| i.left(-left).top(-top).rounded(round)))
        };
        let (line_round, round) = corners();
        let piece = size::launcher_line() + size::launcher_gap();
        desk.child(under(px(0.), size::launcher_line(), line_round))
            .child(under(piece, whole.height - piece, round))
            .child(
                div()
                    .absolute()
                    .left(left - sides)
                    .top(top - above)
                    .w(air.width)
                    .h(air.height)
                    .child(self.launcher.clone()),
            )
    }
}

pub(super) struct Shots {
    pub cx: HeadlessAppContext,
    pub(super) window: AnyWindowHandle,
    dir: PathBuf,
    name: String,
    gone: Rc<std::cell::Cell<bool>>,
    pressed: Rc<RefCell<SharedString>>,
    pub launcher: Entity<Launcher>,
    pub made: Rc<Made>,
}

impl Shots {
    pub fn window(&self) -> AnyWindowHandle {
        self.window
    }
    /// The person's things were read again, or an agent is further.
    pub fn news(&mut self) {
        let launcher = self.launcher.clone();
        self.cx.update(|cx| {
            launcher.update(cx, |launcher, cx| {
                launcher.news(cx);
                launcher.heard(cx);
            });
        });
        self.cx.run_until_parked();
    }
    pub fn types(&mut self, words: &str) -> anyhow::Result<()> {
        for c in words.chars() {
            self.press(&c.to_string())?;
            self.frame()?;
        }
        Ok(())
    }
    pub fn frame(&mut self) -> anyhow::Result<std::time::Duration> {
        let took = self.cx.update_window(self.window, |_, w, cx| {
            w.simulate_next_frame(cx);
            let began = std::time::Instant::now();
            w.draw(cx).clear(cx);
            began.elapsed()
        })?;
        self.cx.run_until_parked();
        Ok(took)
    }
    fn take(&mut self, step: &str) -> anyhow::Result<()> {
        for _ in 0..12 {
            self.cx.run_until_parked();
            self.cx.update_window(self.window, |_, w, _| w.refresh())?;
            self.frame()?;
            self.cx.advance_clock(std::time::Duration::from_millis(33));
            std::thread::sleep(std::time::Duration::from_millis(6));
        }
        self.save(step)
    }
    fn save(&mut self, step: &str) -> anyhow::Result<()> {
        let path = self.dir.join(format!("{}-{step}.png", self.name));
        self.cx.capture_screenshot(self.window)?.save(&path)?;
        Ok(())
    }
    pub fn press(&mut self, key: &str) -> anyhow::Result<()> {
        let key = match key {
            " " => Keystroke {
                key: "space".into(),
                key_char: Some(" ".into()),
                ..Default::default()
            },
            "cmd-shift-v" => Keystroke {
                key: "v".into(),
                modifiers: gpui::Modifiers {
                    platform: cfg!(target_os = "macos"),
                    control: cfg!(not(target_os = "macos")),
                    shift: true,
                    ..Default::default()
                },
                ..Default::default()
            },
            key if key.starts_with("shift-") => Keystroke {
                key: key[6..].into(),
                modifiers: gpui::Modifiers {
                    shift: true,
                    ..Default::default()
                },
                ..Default::default()
            },
            key if key.starts_with("cmd-") => Keystroke {
                key: key[4..].into(),
                modifiers: gpui::Modifiers {
                    platform: cfg!(target_os = "macos"),
                    control: cfg!(not(target_os = "macos")),
                    ..Default::default()
                },
                ..Default::default()
            },
            key if key.chars().count() == 1 => Keystroke {
                key: key.to_lowercase(),
                key_char: Some(key.into()),
                ..Default::default()
            },
            key => Keystroke {
                key: key.to_owned(),
                ..Default::default()
            },
        };
        self.cx.update_window(self.window, |_, w, cx| {
            w.dispatch_keystroke(key, cx);
        })
    }
    /// The key for shortcuts is held, or let go.
    fn holds(&mut self, held: bool) -> anyhow::Result<()> {
        let launcher = self.launcher.clone();
        self.cx.update(|cx| {
            launcher.update(cx, |launcher, cx| {
                launcher.held = held;
                cx.notify();
            });
        });
        self.frame().map(drop)
    }
    pub fn words(&mut self, words: &str) -> anyhow::Result<()> {
        for _ in 0..4 {
            self.press("escape")?;
        }
        for c in words.chars() {
            self.press(&c.to_string())?;
            self.frame()?;
        }
        Ok(())
    }
}

pub(super) fn stage(
    look: Appearance,
    desk: &std::path::Path,
    made: Made,
    dir: PathBuf,
    name: String,
) -> anyhow::Result<Shots> {
    staged(look, desk, made, dir, name, |_| {})
}

/// The same, with what else there is when it opens.
pub(super) fn staged(
    look: Appearance,
    desk: &std::path::Path,
    made: Made,
    dir: PathBuf,
    name: String,
    also: impl FnOnce(&mut App),
) -> anyhow::Result<Shots> {
    let mut cx = HeadlessAppContext::with_platform(
        gpui_platform::current_text_system(),
        Arc::new(zephium_ui::Assets),
        gpui_platform::current_headless_renderer,
    );
    cx.update(|cx| {
        gpui_component::init(cx);
        zephium_ui::theme::set_material(true, cx);
        zephium_ui::theme::install(look, cx);
        also(cx);
    });
    cx.run_until_parked();
    let wall = if look == Appearance::Dark {
        "sonoma"
    } else {
        "wall"
    };
    let read = |end: &str| {
        let bytes = std::fs::read(desk.join(format!("{wall}-{end}.png"))).ok()?;
        media::decode(&bytes, 1600).map(Arc::new)
    };
    let (sharp, soft) = (read("sharp"), read("soft"));
    let gone = Rc::new(std::cell::Cell::new(false));
    let seen = gone.clone();
    let pressed = Rc::new(RefCell::new(SharedString::default()));
    let written = pressed.clone();
    let made = Rc::new(made);
    let (around, there) = (made.clone(), Rc::new(RefCell::new(None)));
    let kept = there.clone();
    let window: AnyWindowHandle = cx
        .open_window(size(px(WIDE), px(HIGH)), |window, cx| {
            let mut computer = made::computer();
            computer.meaning = Some(|word| {
                let lull = "lull | lʌl | noun a time of quiet between two that are \
                            loud: there was a lull in the storm.";
                (word == "lull").then(|| lull.into())
            });
            let computer = Rc::new(computer);
            let launcher = cx.new(|cx| {
                let mut launcher = Launcher::new(around, computer, window, cx);
                launcher.come(window, cx);
                launcher
            });
            kept.replace(Some(launcher.clone()));
            let desk = cx.new(|_| Desk {
                launcher,
                sharp,
                soft,
                gone: seen,
                pressed: written,
            });
            cx.new(|cx| gpui_component::Root::new(desk, window, cx))
        })?
        .into();
    cx.update_window(window, |_, w, _| w.activate_window())?;
    cx.run_until_parked();
    let launcher = there.take().expect("it was just made");
    Ok(Shots {
        launcher,
        made,
        cx,
        window,
        dir,
        name,
        gone,
        pressed,
    })
}

/// Notes, tasks, agents and their answers.
#[test]
#[ignore = "draws pictures to look at"]
fn own() -> anyhow::Result<()> {
    let asked = |name: &str| PathBuf::from(std::env::var(name).unwrap_or_default());
    let (dir, desk) = (asked("ZEPHIUM_PICTURES"), asked("ZEPHIUM_DESK"));
    anyhow::ensure!(dir.is_dir(), "ZEPHIUM_PICTURES names no directory");
    let only = std::env::var("ZEPHIUM_LOOK").unwrap_or_default();
    for (word, look) in [("dark", Appearance::Dark), ("light", Appearance::Light)] {
        if !word.contains(only.as_str()) {
            continue;
        }
        let stage = |waits: bool, bare: bool| {
            let made = Made::new(&desk, waits, bare);
            stage(look, &desk, made, dir.clone(), format!("{word}-own"))
        };
        let mut shots = stage(false, false)?;
        shots.take("a-start")?;
        shots.holds(true)?;
        shots.take("a-start-held")?;
        shots.holds(false)?;
        shots.press("up")?;
        shots.take("a-start-place")?;
        shots.press("down")?;
        shots.press("down")?;
        shots.take("a-start-next")?;
        let mut shots = stage(true, false)?;
        shots.take("a-start-asked")?;
        shots.press("down")?;
        shots.take("a-start-asked-yes")?;
        let mut shots = stage(true, false)?;
        shots.made.waits.set(2);
        shots.words("")?;
        shots.press("a")?;
        shots.press("backspace")?;
        shots.take("a-start-asked-two")?;
        let mut shots = stage(false, false)?;
        shots.made.places.set(1);
        shots.press("a")?;
        shots.press("backspace")?;
        shots.take("a-start-one")?;
        shots.press("down")?;
        shots.take("a-start-one-app")?;
        stage(false, true)?.take("a-start-bare")?;

        let mut shots = stage(false, false)?;
        shots.press("cmd-t")?;
        shots.take("b-tasks")?;
        for key in ["down", "enter", "down", "enter"] {
            shots.press(key)?;
        }
        shots.take("b-ticked")?;
        shots.types("Call the harbour office tomorrow at 9:30 !2")?;
        shots.take("b-writing")?;
        shots.press("enter")?;
        shots.take("b-added")?;
        shots.types("boots")?;
        shots.press("down")?;
        shots.take("b-found")?;
        shots.press("tab")?;
        shots.take("b-with")?;
        for _ in 0..4 {
            shots.press("escape")?;
        }
        shots.take("b-back")?;
        let mut shots = stage(false, true)?;
        shots.press("cmd-t")?;
        shots.take("b-none")?;

        // A program, our own place and files with the same name.
        let mut shots = stage(false, false)?;
        for words in ["notes", "tasks", "clipboard", "calendar"] {
            shots.words(words)?;
            shots.take(&format!("f-{words}"))?;
        }

        let mut shots = stage(false, false)?;
        shots.words("notes")?;
        shots.take("c-found")?;
        shots.press("down")?;
        shots.press("enter")?;
        shots.take("c-notes")?;
        shots.press("down")?;
        shots.press("down")?;
        shots.take("c-third")?;
        shots.press("tab")?;
        shots.take("c-with")?;
        shots.press("escape")?;
        shots.types("harbour")?;
        shots.take("c-harbour")?;
        shots.press("up")?;
        shots.take("c-new")?;
        shots.press("down")?;
        shots.press("enter")?;
        shots.take("d-open")?;
        shots.types(" and the good knife")?;
        shots.press("enter")?;
        shots.types("Ask Maya for the **big** tent")?;
        shots.take("d-written")?;
        shots.press("escape")?;
        shots.take("d-left")?;
        let mut shots = stage(false, false)?;
        shots.words("A shed by the water")?;
        shots.press("cmd-n")?;
        shots.take("d-begun")?;
        shots.types("Two rooms, one stove.")?;
        shots.take("d-begun-more")?;
        for _ in 0..4 {
            shots.press("escape")?;
        }
        shots.take("d-go-on")?;
        let mut shots = stage(false, false)?;
        shots.press("cmd-n")?;
        shots.take("d-blank")?;
        let mut shots = stage(false, true)?;
        shots.press("cmd-n")?;
        shots.press("cmd-f")?;
        shots.take("c-none")?;

        let mut shots = stage(false, false)?;
        shots.made.says(0.);
        shots.words("What does Pin really do?")?;
        shots.press("cmd-enter")?;
        shots.take("e-asked")?;
        shots.made.says(0.5);
        shots.news();
        shots.take("e-coming")?;
        shots.made.says(1.);
        shots.news();
        shots.take("e-answer")?;
        shots.press("cmd-n")?;
        shots.take("e-kept")?;
    }
    Ok(())
}

/// Every state of what was copied.
#[test]
#[ignore = "draws pictures to look at"]
fn copied() -> anyhow::Result<()> {
    let asked = |name: &str| PathBuf::from(std::env::var(name).unwrap_or_default());
    let (dir, desk) = (asked("ZEPHIUM_PICTURES"), asked("ZEPHIUM_DESK"));
    anyhow::ensure!(dir.is_dir(), "ZEPHIUM_PICTURES names no directory");
    let only = std::env::var("ZEPHIUM_LOOK").unwrap_or_default();
    for (word, look) in [("dark", Appearance::Dark), ("light", Appearance::Light)] {
        if !word.contains(only.as_str()) {
            continue;
        }
        let stage = |on: bool| {
            let made = Made::new(&desk, false, false);
            let own = desk.clone();
            let name = format!("{word}-copied");
            staged(look, &desk, made, dir.clone(), name, move |cx| {
                made::clips(&own, on, cx);
            })
        };
        let mut shots = stage(false)?;
        shots.press("cmd-shift-v")?;
        shots.take("a-off")?;
        let mut shots = stage(true)?;
        shots.take("b-empty")?;
        for key in ["up", "right"] {
            shots.press(key)?;
        }
        shots.take("b-just")?;
        shots.words("what i copied")?;
        shots.press("enter")?;
        shots.take("c-all")?;
        for name in [
            "d-secret",
            "e-long",
            "f-picture",
            "g-picture",
            "h-code",
            "i-colour",
            "j-table",
            "k-link",
            "k-files",
            "k-other-device",
        ] {
            shots.press("down")?;
            shots.take(name)?;
        }
        for _ in 0..8 {
            shots.press("up")?;
        }
        shots.take("k-up-again")?;
        let level = || -> anyhow::Result<Shots> {
            let mut shots = stage(true)?;
            shots.words("clipboard")?;
            shots.press("enter")?;
            Ok(shots)
        };
        let mut shots = level()?;
        for _ in 0..3 {
            shots.press("right")?;
        }
        shots.take("l-kind")?;
        for (name, words) in [
            ("l-yesterday", "link from yesterday"),
            ("m-picture", "picture"),
            ("n-none", "zebra"),
        ] {
            let mut shots = level()?;
            for c in words.chars() {
                shots.press(&c.to_string())?;
            }
            shots.take(name)?;
        }
        let mut shots = level()?;
        for key in ["cmd-enter", "down", "down", "cmd-enter"] {
            shots.press(key)?;
        }
        shots.take("o-several")?;
        shots.press("escape")?;
        shots.press("up")?;
        shots.press("tab")?;
        shots.take("p-with")?;
        shots.press("escape")?;
        shots.press("enter")?;
        shots.take("q-asks")?;
        shots.press("left")?;
        shots.cx.advance_clock(std::time::Duration::from_secs(1));
        shots.press("enter")?;
        shots.take("r-copied")?;
        let mut shots = stage(true)?;
        shots.words("ownership")?;
        shots.take("s-everything")?;
    }
    Ok(())
}

#[test]
#[ignore = "draws pictures to look at"]
fn launcher() -> anyhow::Result<()> {
    let asked = |name: &str| PathBuf::from(std::env::var(name).unwrap_or_default());
    let (dir, desk) = (asked("ZEPHIUM_PICTURES"), asked("ZEPHIUM_DESK"));
    anyhow::ensure!(dir.is_dir(), "ZEPHIUM_PICTURES names no directory");
    let only = std::env::var("ZEPHIUM_LOOK").unwrap_or_default();
    for (word, look) in [("dark", Appearance::Dark), ("light", Appearance::Light)] {
        if !word.contains(only.as_str()) {
            continue;
        }
        let made = |waits, bare| Made::new(&desk, waits, bare);
        stage(
            look,
            &desk,
            made(true, false),
            dir.clone(),
            format!("{word}-asked"),
        )?
        .take("1-empty")?;
        stage(
            look,
            &desk,
            made(false, true),
            dir.clone(),
            format!("{word}-new"),
        )?
        .take("2-empty")?;
        let mut shots = stage(look, &desk, made(false, false), dir.clone(), word.into())?;
        shots.take("3-empty")?;
        for (name, words) in [
            ("4-app", "mess"),
            ("4-calendar", "cal"),
            ("5-page", "chorus"),
            ("5-word", "define lull"),
            ("5-address", "ferrytimes.example/coast"),
            ("6-everything", "coast"),
            ("7-figure", "1200 usd in eur"),
            ("8-web", "moving to the coast"),
            ("9-long", "annual report"),
            ("a-sum", "48*31.5"),
            ("b-named", "code"),
        ] {
            shots.words(words)?;
            shots.take(name)?;
        }
        shots.words("coast")?;
        for _ in 0..3 {
            shots.press("down")?;
        }
        shots.take("c-down")?;
        shots.words("ask Maya about the keys")?;
        shots.press("cmd-n")?;
        shots.take("d-note")?;
        for (name, words) in [
            ("e-dark", "dark"),
            ("f-block", "ads"),
            ("g-focus", "focus"),
            ("h-off", "turn off suggestions"),
            ("i-clear", "clear history"),
            ("j-computer", "wifi"),
            ("k-settings", "settings"),
            ("l-private", "incognito"),
        ] {
            shots.words(words)?;
            shots.take(name)?;
        }
        shots.words("block ads on")?;
        shots.press("enter")?;
        shots.take("m-turned")?;
        shots.words("focus round")?;
        shots.press("enter")?;
        shots.take("n-round")?;
        shots.words("clear the last hour")?;
        shots.press("enter")?;
        shots.take("o-cleared")?;
        shots.words("search engine")?;
        shots.press("enter")?;
        shots.take("p-choices")?;
        for (name, thing, words) in [
            ("q-with-page", "chorus", ""),
            ("r-with-page-typed", "chorus", "cop"),
            ("s-with-note", "what to pack", ""),
            ("t-with-note-typed", "what to pack", "sun cream"),
            ("u-with-task", "send maya", ""),
            ("v-with-task-typed", "send maya", "friday"),
            ("w-with-app", "music", ""),
            ("x-with-file", "coast tickets", ""),
            ("y-with-place", "trip to", ""),
        ] {
            shots.words(thing)?;
            shots.press("tab")?;
            for c in words.chars() {
                shots.press(&c.to_string())?;
            }
            shots.take(name)?;
        }
        for (n, c) in "chorus".chars().enumerate() {
            shots.press(&c.to_string())?;
            let took = shots.frame()?;
            println!("{word} letter {n}: {took:?}");
            shots.save(&format!("typing-{n}-{c}"))?;
        }
    }
    Ok(())
}

/// What fills the room where little was found, and what is in a workspace.
#[test]
#[ignore = "draws pictures to look at"]
fn few() -> anyhow::Result<()> {
    let asked = |name: &str| PathBuf::from(std::env::var(name).unwrap_or_default());
    let (dir, desk) = (asked("ZEPHIUM_PICTURES"), asked("ZEPHIUM_DESK"));
    anyhow::ensure!(dir.is_dir(), "ZEPHIUM_PICTURES names no directory");
    let only = std::env::var("ZEPHIUM_LOOK").unwrap_or_default();
    for (word, look) in [("dark", Appearance::Dark), ("light", Appearance::Light)] {
        if !word.contains(only.as_str()) {
            continue;
        }
        let made = Made::new(&desk, false, false);
        let name = format!("{word}-few");
        let mut shots = stage(look, &desk, made, dir.clone(), name)?;
        for (name, words, keys) in [
            ("a-money", "1200 usd in eur", &[][..]),
            ("b-unit", "5 mi in km", &[]),
            ("c-sum", "48*31.5", &["down"]),
            ("d-app", "podcasts", &[]),
            ("e-two", "handbook", &[]),
            ("f-deed", "sketch", &["down", "down"]),
            ("g-file", "annual", &[]),
            ("h-note", "questions for", &[]),
            ("i-command", "dark mode", &[]),
            ("j-nothing", "zqxv", &[]),
        ] {
            shots.words(words)?;
            for key in keys {
                shots.press(key)?;
            }
            shots.take(name)?;
        }
        shots.words("timetable")?;
        shots.take("p-alike")?;
        for (name, keys) in [
            ("p-alike-all", &["down", "down", "enter"][..]),
            ("p-alike-typed", &["o", "l", "d"]),
            ("p-alike-one", &["tab"]),
        ] {
            for key in keys {
                shots.press(key)?;
            }
            shots.take(name)?;
        }
        for (name, words) in [
            ("m-within", ""),
            ("n-within-typed", "har"),
            ("o-within-new", "buy sun cream"),
        ] {
            shots.words("trip to")?;
            shots.press("tab")?;
            for c in words.chars() {
                shots.press(&c.to_string())?;
            }
            shots.take(name)?;
        }
    }
    Ok(())
}

/// Texts of every length on the card above the list.
#[test]
#[ignore = "draws pictures to look at"]
fn lengths() -> anyhow::Result<()> {
    let asked = |name: &str| PathBuf::from(std::env::var(name).unwrap_or_default());
    let (dir, desk) = (asked("ZEPHIUM_PICTURES"), asked("ZEPHIUM_DESK"));
    anyhow::ensure!(dir.is_dir(), "ZEPHIUM_PICTURES names no directory");
    let only = std::env::var("ZEPHIUM_LOOK").unwrap_or_default();
    let texts = [
        ("a-word", "Harbour"),
        ("b-line", "Leather upper, size 38 to 46, 139,95 €"),
        ("c-longer-line", "The ferry leaves from the old harbour gate at ten past nine, platform two"),
        ("d-three-lines", "Harbour Row 12\n4410 Farpost\nSecond bell"),
        ("e-long-word", "Donaudampfschifffahrtselektrizitätenhauptbetriebswerkbauunterbeamtengesellschaftsvorstandswahlergebnis"),
        ("f-from-right", "המעבורת יוצאת בעשרה אחרי תשע"),
        ("g-from-right-long", "تغادر العبارة من الرصيف الثاني في التاسعة وعشر دقائق، ويمكن شراء التذاكر من المكتب بجانب المدخل أو على متن العبارة نفسها قبل المغادرة بقليل"),
        ("h-secret-link", "https://example.com/in?token=a8Kd03LmQ2"),
        ("i-code", "cargo.build(\"--release\");"),
        ("j-paragraph", "The committee met on Tuesday and agreed to keep the old tramway line open through the winter, on the condition that the repairs to the third bridge begin before the end of March. A second report is due in April, and until then the timetable stays as it was: every twelve minutes by day, every half hour at night. Tickets bought before the change keep their price."),
    ];
    let words = texts.map(|(_, words)| words);
    for (word, look) in [("dark", Appearance::Dark), ("light", Appearance::Light)] {
        if !word.contains(only.as_str()) {
            continue;
        }
        let made = Made::new(&desk, false, false);
        let name = format!("{word}-length");
        let mut shots = staged(look, &desk, made, dir.clone(), name, |cx| {
            made::texts(&words, cx);
        })?;
        shots.words("clipboard")?;
        shots.press("enter")?;
        for (i, (name, _)) in texts.iter().enumerate() {
            if i > 0 {
                shots.press("down")?;
            }
            shots.take(name)?;
        }
    }
    Ok(())
}

/// Films, sixty pictures a second: what somebody sees who types, and how often
/// it was drawn for it.
#[test]
#[ignore = "draws pictures to look at"]
fn film() -> anyhow::Result<()> {
    const TICK: std::time::Duration = std::time::Duration::from_nanos(16_666_667);
    /// Between two letters of somebody quick, and so long one reads.
    const LETTER: usize = 6;
    const REST: usize = 45;
    let asked = |name: &str| PathBuf::from(std::env::var(name).unwrap_or_default());
    let (dir, desk) = (asked("ZEPHIUM_PICTURES"), asked("ZEPHIUM_DESK"));
    anyhow::ensure!(dir.is_dir(), "ZEPHIUM_PICTURES names no directory");
    let only = std::env::var("ZEPHIUM_LOOK").unwrap_or_default();
    // A dot rests.
    let films = [
        (
            "word",
            ". c h o r u s . backspace backspace backspace . escape .",
        ),
        ("few", ". h a n d b . down . backspace backspace . escape ."),
        ("whole", "! . m e s s . down . down . down . up . up . up . escape . escape !"),
        (
            "clipboard",
            ". cmd-shift-v . down . down . down . down . down . right . right . escape .",
        ),
        (
            "note",
            ". cmd-n . T h e _ h a r b o u r enter T w o _ r o o m s . escape . cmd-n . cmd-f . down . down . enter . escape . escape .",
        ),
        (
            "tasks",
            ". cmd-t . down . enter . C a l l _ t h e _ h a r b o u r _ t o m o r r o w . enter . . down . enter . escape .",
        ),
    ];
    let which = std::env::var("ZEPHIUM_FILM").unwrap_or_default();
    for (word, look) in [("dark", Appearance::Dark), ("light", Appearance::Light)] {
        if !word.contains(only.as_str()) {
            continue;
        }
        for (film, keys) in films {
            if !which.is_empty() && !which.split(' ').any(|one| one == film) {
                continue;
            }
            let own = dir.join(format!("{word}-{film}"));
            std::fs::create_dir(&own)?;
            let clips = desk.clone();
            let made = Made::new(&desk, false, false);
            let mut shots = staged(look, &desk, made, own, "f".into(), move |cx| {
                made::clips(&clips, true, cx);
                // Its blinking isn't what is counted.
                zephium_ui::theme::set_caret_live(false, cx);
            })?;
            let (mut n, mut drawn, mut last) = (0, 0, None);
            for key in keys.split(' ') {
                if key == "!" {
                    // Nothing but the desktop, and then the launcher over it.
                    shots.gone.set(true);
                    let whole = shots.window;
                    shots.cx.update_window(whole, |_, w, _| w.refresh())?;
                } else if shots.gone.replace(false) {
                    let whole = shots.window;
                    shots.cx.update_window(whole, |_, w, _| w.refresh())?;
                }
                if !matches!(key, "." | "!") {
                    shots.press(if key == "_" { " " } else { key })?;
                }
                for _ in 0..if matches!(key, "." | "!") {
                    REST
                } else {
                    LETTER
                } {
                    shots.cx.advance_clock(TICK);
                    shots.cx.run_until_parked();
                    std::thread::sleep(std::time::Duration::from_millis(2));
                    shots.cx.run_until_parked();
                    shots.cx.update_window(shots.window, |_, w, cx| {
                        w.simulate_next_frame(cx);
                    })?;
                    // Nothing is asked to draw here: only what draws by itself
                    // is counted.
                    let now = shots.cx.capture_screenshot(shots.window)?;
                    let own = |n: usize| shots.dir.join(format!("f-{n:04}.png"));
                    if last.as_ref() == Some(&now) {
                        std::fs::hard_link(own(n - 1), own(n))?;
                    } else {
                        drawn += 1;
                        now.save(own(n))?;
                        last = Some(now);
                    }
                    n += 1;
                }
            }
            println!("{word} {film}: {drawn} of {n} pictures differ from the one before");
        }
    }
    Ok(())
}
