//! The same window, to be felt by hand.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{point, px, size, App, AppContext as _, Bounds, TitlebarOptions};
use gpui::{WindowBackgroundAppearance, WindowBounds, WindowOptions};

use crate::studio;
use crate::window::pictures::Pictures;
use crate::window::{self, Workspace};
use zephium_ui::dress;
use zephium_ui::tokens::{Look, Mode};

/// Where the system draws its buttons, so their middle lies on the line of
/// the closed field.
const BUTTONS: (f32, f32) = (18., 22.);
/// The smallest window the parts still fit in.
const SMALLEST: (f32, f32) = (860., 560.);

/// Opens the window and stays until it is closed. It follows `file`, or the
/// one look file where none is named.
pub fn run(file: Option<PathBuf>, measure: bool) -> anyhow::Result<()> {
    let apps = studio::kept_sites()?;
    let file: Arc<Path> = file.unwrap_or_else(|| dress::LOOK_FILE.into()).into();
    let app = gpui_platform::application().with_assets(zephium_ui::Assets);
    app.run(move |cx: &mut App| {
        if let Err(error) = open(apps, file, measure, cx) {
            eprintln!("The window could not open: {error}");
            cx.quit();
        }
    });
    Ok(())
}

fn open(
    apps: Vec<zephium_ui::parts::AppIcon>,
    file: Arc<Path>,
    measure: bool,
    cx: &mut App,
) -> anyhow::Result<()> {
    gpui_component::init(cx);
    zephium_ui::typeface::load(cx)?;
    let reduce_motion = cx.reduce_motion();
    dress::wear(
        Look {
            reduce_motion,
            ..Look::new(Mode::Dark)
        },
        cx,
    );
    window::bind_keys(cx);
    let pictures = Pictures::new(apps, cx)?;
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
    dress::follow(file, cx, dress::wear);
    cx.activate(true);
    Ok(())
}
