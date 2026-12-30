//! The launcher's real window with a made-up person's things, measured while
//! somebody works on this computer: the window can't be seen, takes no
//! keyboard and lets every press through, and no key is registered.
//!
//! `cargo run --profile app -p zephium-shell --features measure --example launcher -- <pages> <hidden seconds> [app] [clips] [windowless]`
//!
//! With `clips` it is about a clipboard history as full as it gets instead,
//! and with `windowless` that without any window. `windowless ten` copies ten
//! large pictures instead, and `windowless own` is about notes and tasks.
//!
//! `keys` is the one run that can be seen: it takes the keyboard as it does
//! for a person, for as long as keys are sent to this process from outside,
//! and says what they led to.
//!
//! `app` has another window open before, as in Zephium itself. Without it the
//! launcher is the first thing the process ever draws.

use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{AnyWindowHandle, AsyncApp, Keystroke};
use zephium_shell::{clips, media};
use zephium_ui::Appearance;

mod launcher {
    pub use zephium_shell::launcher::*;
}
mod full;
#[path = "../../src/launcher/made.rs"]
mod made;

/// What the system says this process has taken: memory of its own in
/// megabytes, and processor time.
fn cost() -> (f64, Duration) {
    let pid = std::process::id().to_string();
    let read = |what: &str| {
        let out = std::process::Command::new("ps")
            .args(["-o", what, "-p", &pid])
            .output();
        out.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
            .unwrap_or_default()
    };
    let time = read("time=");
    let seconds = time.split(':').fold(0., |all, part| {
        all * 60. + part.parse::<f64>().unwrap_or_default()
    });
    let out = std::process::Command::new("/usr/bin/footprint")
        .arg(&pid)
        .output();
    let text = out
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default();
    let memory = text.split("Footprint: ").nth(1).and_then(|rest| {
        let mut words = rest.split_whitespace();
        let number: f64 = words.next()?.parse().ok()?;
        Some(match words.next()? {
            "KB" => number / 1024.,
            "GB" => number * 1024.,
            _ => number,
        })
    });
    (memory.unwrap_or_default(), Duration::from_secs_f64(seconds))
}

async fn wait(ms: u64, cx: &AsyncApp) {
    cx.background_executor()
        .timer(Duration::from_millis(ms))
        .await;
}

/// When a frame of this window has been drawn and handed over, at the latest.
async fn drawn(window: AnyWindowHandle, cx: &mut AsyncApp) -> Option<(Instant, Instant)> {
    let (tell, told) = tokio::sync::oneshot::channel();
    window
        .update(cx, |_, window, _| {
            // The second one begins when the first was handed over.
            window.on_next_frame(move |window, _| {
                let first = Instant::now();
                window.on_next_frame(move |_, _| {
                    let _ = tell.send((first, Instant::now()));
                });
                window.refresh();
            });
            window.refresh();
        })
        .ok()?;
    tokio::time::timeout(Duration::from_secs(2), told)
        .await
        .ok()?
        .ok()
}

async fn open(
    panel: &launcher::Panel,
    cx: &mut AsyncApp,
) -> anyhow::Result<(Duration, AnyWindowHandle)> {
    let began = Instant::now();
    cx.update(|cx| panel.toggle(cx));
    let window = loop {
        if let Some(window) = panel.window() {
            break window;
        }
        futures_util::future::poll_fn(|cx| {
            cx.waker().wake_by_ref();
            std::task::Poll::Ready(())
        })
        .await;
        cx.background_executor()
            .timer(Duration::from_micros(200))
            .await;
        anyhow::ensure!(began.elapsed() < Duration::from_secs(5), "no window came");
    };
    let made = began.elapsed();
    let (first, at) = drawn(window, cx)
        .await
        .ok_or_else(|| anyhow::anyhow!("nothing was drawn"))?;
    println!(
        "  made in {made:?}, first frame asked for at {:?}, handed over at {:?}",
        first - began,
        at - began
    );
    Ok((at - began, window))
}

/// Zephium's own window as far as drawing goes: the size, the letters and
/// the icons are what the launcher finds already warm.
struct Window;
impl gpui::Render for Window {
    fn render(
        &mut self,
        _: &mut gpui::Window,
        _: &mut gpui::Context<Self>,
    ) -> impl gpui::IntoElement {
        use gpui::{ParentElement as _, Styled as _};
        use zephium_ui::sign::{Glyph, Sign};
        gpui::div()
            .size_full()
            .font_family(zephium_ui::tokens::text::family())
            .child("Zephium, the window it belongs to")
            .child(Glyph::new(Sign::Search))
    }
}

async fn main_window(cx: &mut AsyncApp) -> anyhow::Result<AnyWindowHandle> {
    use gpui::AppContext as _;
    let options = gpui::WindowOptions {
        show: false,
        focus: false,
        ..Default::default()
    };
    let window = cx.open_window(options, |_, cx| cx.new(|_| Window)).await?;
    launcher::Panel::lay_unseen(window.into(), cx);
    drawn(window.into(), cx).await;
    Ok(window.into())
}

async fn walk(
    panel: launcher::Panel,
    app: bool,
    rest: u64,
    cx: &mut AsyncApp,
) -> anyhow::Result<()> {
    if app {
        main_window(cx).await?;
    }
    wait(1500, cx).await;
    let (before, _) = cost();
    println!("before the first time: {before:.1} MB");
    let mut opens = Vec::new();
    let mut letters = Vec::new();
    for round in 0..12 {
        let (took, window) = open(&panel, cx).await?;
        opens.push(took);
        wait(120, cx).await;
        for word in ["whip", "lisbon", "cal"] {
            for c in word.chars() {
                let began = Instant::now();
                let key = Keystroke {
                    key: c.to_string(),
                    key_char: Some(c.to_string()),
                    ..Default::default()
                };
                // The list is made as this update ends, before any frame.
                window.update(cx, |_, window, cx| window.dispatch_keystroke(key, cx))?;
                let list = began.elapsed();
                window.update(cx, |_, window, cx| window.draw(cx).clear(cx))?;
                letters.push((list, began.elapsed()));
                wait(if round == 0 { 60 } else { 16 }, cx).await;
            }
            let clear = Keystroke {
                key: "escape".into(),
                ..Default::default()
            };
            window.update(cx, |_, window, cx| window.dispatch_keystroke(clear, cx))?;
        }
        if round == 0 {
            println!("open: {:.1} MB", cost().0);
        }
        cx.update(|cx| panel.toggle(cx));
        wait(if round == 0 { 2000 } else { 200 }, cx).await;
        if round == 0 {
            println!("closed once: {:.1} MB", cost().0);
        }
    }
    println!("key to screen, first: {:?}", opens[0]);
    let mut later = opens[1..].to_vec();
    later.sort();
    println!(
        "key to screen, later: median {:?}, worst {:?}",
        later[later.len() / 2],
        later[later.len() - 1]
    );
    let mut lists: Vec<_> = letters.iter().map(|l| l.0).collect();
    let mut whole: Vec<_> = letters.iter().map(|l| l.1).collect();
    lists.sort();
    whole.sort();
    for (what, times) in [("list after a letter", lists), ("list and frame", whole)] {
        println!(
            "{what}: median {:?}, worst {:?}, of {}",
            times[times.len() / 2],
            times[times.len() - 1],
            times.len()
        );
    }
    wait(3000, cx).await;
    let (memory, spent) = cost();
    println!("closed twelve times: {memory:.1} MB");
    wait(rest * 1000, cx).await;
    let (memory, after) = cost();
    println!(
        "hidden for {rest} s: {memory:.1} MB, processor {:?}",
        after.saturating_sub(spent)
    );
    let (took, _) = open(&panel, cx).await?;
    println!("key to screen after that: {took:?}");
    Ok(())
}

/// What keys from outside do, from the first moment the window is there.
async fn keys(panel: launcher::Panel, cx: &mut AsyncApp) -> anyhow::Result<()> {
    for round in 0..3 {
        println!("KEYS {round} {}", std::process::id());
        cx.update(|cx| panel.toggle(cx));
        #[cfg(windows)]
        let mut last = None;
        for _ in 0..15 {
            wait(100, cx).await;
            #[cfg(windows)]
            {
                let material = cx.update(|cx| panel.material(cx));
                if last != material {
                    if let Some(on) = material {
                        anyhow::ensure!(!on || std::env::var_os("ZEPHIUM_NO_MATERIAL").is_none());
                        println!("  launcher material {on}");
                    }
                    last = material;
                }
            }
            let rows = cx.update(|cx| panel.rows(cx));
            let active = cx.update(|cx| cx.active_window() == panel.window());
            println!("  active {active} {:?}", rows.first());
        }
        cx.update(|cx| panel.toggle(cx));
        wait(700, cx).await;
    }
    Ok(())
}

fn ready(cx: &mut gpui::App) -> launcher::Panel {
    ready_with(20_000, cx)
}

fn ready_with(pages: usize, cx: &mut gpui::App) -> launcher::Panel {
    gpui_component::init(cx);
    zephium_ui::theme::set_material(true, cx);
    zephium_ui::theme::install(Appearance::Dark, cx);
    zephium_shell::bind_keys(cx);
    let made = made::Made::new(std::path::Path::new(""), false, false).with(pages);
    let computer = made.computer();
    let panel = if std::env::args().any(|a| a == "keys") {
        launcher::Panel::new(Rc::new(made), computer)
    } else {
        launcher::Panel::unseen(Rc::new(made), computer)
    };
    panel.ready(cx);
    panel
}

fn main() {
    if zephium_system::helper::run_if_asked() {
        return;
    }
    zephium_system::helper::use_helper();
    let mut asked = std::env::args().skip(1).map(|a| a.parse().unwrap_or(0));
    let (pages, rest) = (asked.next().unwrap_or(20_000), asked.next().unwrap_or(60));
    let app = std::env::args().any(|a| a == "app");
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let _guard = runtime.enter();
    if std::env::args().any(|a| a == "windowless") {
        if let Err(error) = full::unseen(rest) {
            println!("FAIL {error}");
        }
        return;
    }
    gpui_platform::application()
        .with_assets(zephium_ui::Assets)
        .run(move |cx| {
            #[cfg(target_os = "macos")]
            quiet();
            let panel = ready_with(pages as usize, cx);
            let clips = std::env::args().any(|a| a == "clips");
            cx.spawn(async move |cx| {
                let walked = if std::env::args().any(|a| a == "keys") {
                    keys(panel, cx).await
                } else if clips {
                    full::walk(panel, rest, cx).await
                } else {
                    walk(panel, app, rest, cx).await
                };
                if let Err(error) = walked {
                    println!("FAIL {error}");
                }
                cx.update(|cx| cx.quit());
            })
            .detach();
        });
}

/// No place in the dock, and never the app in front.
#[cfg(target_os = "macos")]
fn quiet() {
    use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy as Policy};
    if let Some(main) = objc2::MainThreadMarker::new() {
        NSApplication::sharedApplication(main).setActivationPolicy(Policy::Accessory);
    }
}
