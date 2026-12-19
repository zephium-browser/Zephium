//! The same window, to be felt by hand.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use gpui::{point, px, size, App, AppContext as _, Bounds, TitlebarOptions};
use gpui::{WindowBackgroundAppearance, WindowBounds, WindowOptions};

use crate::studio;
use crate::tokens::{ActiveLook as _, File, Look, Mode};
use crate::window::pictures::Pictures;
use crate::window::{self, Workspace};

/// Where the system draws its buttons, so their middle lies on the line of
/// the closed field.
const BUTTONS: (f32, f32) = (18., 22.);
/// The smallest window the parts still fit in.
const SMALLEST: (f32, f32) = (860., 560.);

/// The file every colour and number of the look is in.
const LOOK: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/examples/look/look.toml");
/// How often it is checked for a new save.
const LOOK_EVERY: Duration = Duration::from_millis(250);

/// Opens the window and stays until it is closed. It follows `file`, or the
/// one look file where none is named.
pub fn run(file: Option<PathBuf>, measure: bool) -> anyhow::Result<()> {
    let apps = studio::kept_sites()?;
    let file: Arc<Path> = file.unwrap_or_else(|| LOOK.into()).into();
    let app = gpui_platform::application().with_assets(crate::glyph::Assets);
    app.run(move |cx: &mut App| {
        if let Err(error) = open(apps, file, measure, cx) {
            eprintln!("The window could not open: {error}");
            cx.quit();
        }
    });
    Ok(())
}

fn open(
    apps: Vec<crate::controls::AppIcon>,
    file: Arc<Path>,
    measure: bool,
    cx: &mut App,
) -> anyhow::Result<()> {
    gpui_component::init(cx);
    crate::typeface::load(cx)?;
    let reduce_motion = cx.reduce_motion();
    studio::wear(
        Look {
            reduce_motion,
            ..Look::new(Mode::Dark)
        },
        cx,
    );
    window::bind_keys(cx);
    let pictures = Pictures::new(apps, window::SIZE, cx)?;
    let options = WindowOptions {
        titlebar: Some(TitlebarOptions {
            appears_transparent: true,
            traffic_light_position: Some(point(px(BUTTONS.0), px(BUTTONS.1))),
            ..Default::default()
        }),
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            None,
            window::SIZE,
            cx,
        ))),
        window_min_size: Some(size(px(SMALLEST.0), px(SMALLEST.1))),
        window_background: WindowBackgroundAppearance::Blurred,
        ..Default::default()
    };
    cx.on_window_closed(|cx, _| {
        if cx.windows().is_empty() {
            cx.quit();
        }
    })
    .detach();
    cx.open_window(options, move |window, cx| {
        window.set_window_title("Look");
        if measure {
            window
                .spawn(cx, async move |cx| {
                    if let Err(error) = crate::feel::live(cx).await {
                        eprintln!("{error}");
                    }
                })
                .detach();
        }
        cx.new(|cx| Workspace::live(pictures, window, cx))
    })
    .detach();
    follow(file, cx);
    cx.activate(true);
    Ok(())
}

/// Draws with the look file again each time it is saved. One that can't be
/// read changes nothing, and the terminal says why.
fn follow(path: Arc<Path>, cx: &App) {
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
                        studio::wear(look, cx);
                        cx.refresh_windows();
                    }),
                    Err(error) => {
                        eprintln!("The look stays as it was. {}\n{error}", path.display())
                    }
                }
            }
            cx.background_executor().timer(LOOK_EVERY).await;
        }
    })
    .detach();
}
