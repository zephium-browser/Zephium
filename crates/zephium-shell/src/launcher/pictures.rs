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
use zephium_ui::tokens::{radius, ActiveLook as _};
use zephium_ui::Appearance;

use super::*;
use crate::media;

#[path = "made.rs"]
pub(super) mod made;
pub(crate) use made::clips as made_clips;
use made::Made;

/// A desktop with the launcher where it opens.
struct Desk {
    launcher: Entity<Launcher>,
    sharp: Option<Arc<RenderImage>>,
    soft: Option<Arc<RenderImage>>,
}

const WIDE: f32 = 1100.;
const HIGH: f32 = 760.;

impl Render for Desk {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use zephium_ui::tokens::size;
        let look = cx.look();
        let (wide, high) = (size::launcher(), self.launcher.read(cx).high.now());
        let left = (px(WIDE) - wide) / 2.;
        let top = px(130.);
        let whole = |image: Option<Arc<RenderImage>>| {
            image.map(|image| {
                img(image)
                    .absolute()
                    .w(px(WIDE))
                    .h(px(HIGH))
                    .object_fit(ObjectFit::Cover)
            })
        };
        // The system's own material is a blur under a cover of this tone.
        let cover = look.tone.material.opacity(0.72);
        div()
            .relative()
            .size_full()
            .children(whole(self.sharp.clone()))
            .child(
                div()
                    .absolute()
                    .left(left)
                    .top(top)
                    .w(wide)
                    .h(high)
                    .rounded(radius::window())
                    .shadow_xl()
                    .overflow_hidden()
                    .children(
                        whole(self.soft.clone())
                            .map(|i| i.left(-left).top(-top).rounded(radius::window())),
                    ),
            )
            .child(
                div()
                    .absolute()
                    .left(left)
                    .top(top)
                    .w(wide)
                    .h(high)
                    .rounded(radius::window())
                    .bg(cover)
                    .child(self.launcher.clone()),
            )
    }
}

pub(super) struct Shots {
    pub cx: HeadlessAppContext,
    window: AnyWindowHandle,
    dir: PathBuf,
    name: String,
}

impl Shots {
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
                    platform: true,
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
    let window: AnyWindowHandle = cx
        .open_window(size(px(WIDE), px(HIGH)), |window, cx| {
            let computer = Rc::new(made::computer());
            let launcher = cx.new(|cx| {
                let mut launcher = Launcher::new(Rc::new(made), computer, window, cx);
                launcher.come(window, cx);
                launcher
            });
            let desk = cx.new(|_| Desk {
                launcher,
                sharp,
                soft,
            });
            cx.new(|cx| gpui_component::Root::new(desk, window, cx))
        })?
        .into();
    cx.update_window(window, |_, w, _| w.activate_window())?;
    cx.run_until_parked();
    Ok(Shots {
        cx,
        window,
        dir,
        name,
    })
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
        shots.words("clipboard")?;
        shots.press("enter")?;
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
            "g-code",
            "h-colour",
            "i-table",
            "j-link",
            "k-files",
        ] {
            shots.press("down")?;
            shots.take(name)?;
        }
        let level = || -> anyhow::Result<Shots> {
            let mut shots = stage(true)?;
            shots.words("clipboard")?;
            shots.press("enter")?;
            Ok(shots)
        };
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
            ("4-app", "cal"),
            ("5-page", "whip"),
            ("6-everything", "lisbon"),
            ("7-figure", "1200 usd in eur"),
            ("8-web", "moving to portugal"),
            ("9-long", "annual report"),
            ("a-sum", "48*31.5"),
            ("b-named", "code"),
        ] {
            shots.words(words)?;
            shots.take(name)?;
        }
        shots.words("lisbon")?;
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
            ("q-with-page", "whip", ""),
            ("r-with-page-typed", "whip", "cop"),
            ("s-with-note", "what to pack", ""),
            ("t-with-note-typed", "what to pack", "sun cream"),
            ("u-with-task", "send maya", ""),
            ("v-with-task-typed", "send maya", "friday"),
            ("w-with-app", "music", ""),
            ("x-with-file", "lisbon tickets", ""),
            ("y-with-place", "trip to", ""),
        ] {
            shots.words(thing)?;
            shots.press("tab")?;
            for c in words.chars() {
                shots.press(&c.to_string())?;
            }
            shots.take(name)?;
        }
        for (n, c) in "whip".chars().enumerate() {
            shots.press(&c.to_string())?;
            let took = shots.frame()?;
            println!("{word} letter {n}: {took:?}");
            shots.save(&format!("typing-{n}-{c}"))?;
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
        ("a-word", "Lisboa"),
        ("b-line", "Leather upper, size 38 to 46, 139,95 €"),
        ("c-longer-line", "The ferry leaves from Cais do Sodré at ten past nine, platform two"),
        ("d-three-lines", "Rua do Ouro 12\n1100-063 Lisboa\nPortugal"),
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

/// Letters that find nothing, in a window that is as high as the launcher asked
/// for in the picture before: sixty pictures a second, each saved. There is
/// nothing to begin with, so it starts as low as it gets.
#[test]
#[ignore = "draws pictures to look at"]
fn film() -> anyhow::Result<()> {
    use zephium_ui::tokens::{motion, size as sizes};
    const TICK: std::time::Duration = std::time::Duration::from_nanos(16_666_667);
    let dir = PathBuf::from(std::env::var("ZEPHIUM_PICTURES").unwrap_or_default());
    anyhow::ensure!(dir.is_dir(), "ZEPHIUM_PICTURES names no directory");
    let mut cx = HeadlessAppContext::with_platform(
        gpui_platform::current_text_system(),
        Arc::new(zephium_ui::Assets),
        gpui_platform::current_headless_renderer,
    );
    cx.update(|cx| {
        gpui_component::init(cx);
        zephium_ui::theme::install(Appearance::Dark, cx);
    });
    let wants = Rc::new(std::cell::Cell::new(None));
    let asks = wants.clone();
    let (wide, line) = (sizes::launcher(), sizes::launcher_line());
    let window: AnyWindowHandle = cx
        .open_window(size(wide, line), |window, cx| {
            let made = Rc::new(Made::new(&PathBuf::new(), false, true));
            let apps = zephium_system::Apps::within(Vec::new());
            let computer = Rc::new(Computer::new(apps, Vec::new, Arc::new(|_| Vec::new())));
            let launcher = cx.new(|cx| {
                let mut launcher = Launcher::new(made, computer, window, cx);
                launcher.come(window, cx);
                launcher
            });
            cx.new(|cx| {
                cx.subscribe(&launcher, move |_, _, asked: &Asked, _| {
                    if let Asked::High(high, softly) = asked {
                        asks.set(Some((*high, *softly)));
                    }
                })
                .detach();
                gpui_component::Root::new(launcher, window, cx)
            })
        })?
        .into();
    cx.update_window(window, |_, w, _| w.activate_window())?;
    let keys = [
        "", "z", "z", "q", "q", "", "escape", "", "x", "", "escape", "j", "7", "k", "",
    ];
    let mut keys = keys.iter().flat_map(|key| {
        let rests = if key.is_empty() { 20 } else { 5 };
        std::iter::once(*key).chain(std::iter::repeat_n("", rests))
    });
    let (mut high, mut way) = (line, None);
    let mut n = 0;
    loop {
        let Some(key) = keys.next() else {
            return Ok(());
        };
        if !key.is_empty() {
            let key = Keystroke {
                key: key.into(),
                key_char: (key.len() == 1).then(|| key.into()),
                ..Default::default()
            };
            cx.update_window(window, |_, w, cx| {
                w.dispatch_keystroke(key, cx);
            })?;
        }
        cx.advance_clock(TICK);
        cx.run_until_parked();
        cx.update_window(window, |_, w, cx| {
            w.simulate_next_frame(cx);
            w.refresh();
            w.draw(cx).clear(cx);
        })?;
        let drawn = cx.capture_screenshot(window)?;
        let scale = drawn.width() as f32 / f32::from(wide);
        let mut whole = image::RgbaImage::from_pixel(
            drawn.width(),
            (f32::from(sizes::launcher_high()) * scale) as u32,
            image::Rgba([120, 120, 124, 255]),
        );
        image::imageops::overlay(&mut whole, &drawn, 0, 0);
        whole.save(dir.join(format!("film-{n:04}.png")))?;
        n += 1;
        // The window follows once the picture is drawn, as the real one does.
        cx.run_until_parked();
        if let Some((to, softly)) = wants.take() {
            way = softly.then_some((high, to, std::time::Duration::ZERO));
            if !softly {
                high = to;
            }
        }
        if let Some((from, to, took)) = way {
            let took = took + TICK;
            let part = (took.as_secs_f32() / motion::lead().as_secs_f32()).min(1.);
            high = from + (to - from) * zephium_ui::motion::ease_out(part);
            way = (part < 1.).then_some((from, to, took));
        }
        cx.update_window(window, |_, w, _| w.resize(size(wide, high.round())))?;
        cx.simulate_window_scale_factor_change(window, scale);
    }
}
