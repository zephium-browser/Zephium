//! The same window, to be felt by hand.

use gpui::{point, px, size, App, AppContext as _, Bounds, TitlebarOptions};
use gpui::{WindowBackgroundAppearance, WindowBounds, WindowOptions};

use crate::studio;
use crate::tokens::{Look, Mode};
use crate::window::pictures::Pictures;
use crate::window::{self, Workspace};

/// Where the system draws its buttons, so their middle lies on the line of
/// the closed field.
const BUTTONS: (f32, f32) = (18., 22.);
/// The smallest window the parts still fit in.
const SMALLEST: (f32, f32) = (860., 560.);

/// Opens the window and stays until it is closed.
pub fn run() -> anyhow::Result<()> {
    let apps = studio::kept_sites()?;
    let app = gpui_platform::application().with_assets(crate::glyph::Assets);
    app.run(move |cx: &mut App| {
        if let Err(error) = open(apps, cx) {
            eprintln!("The window could not open: {error}");
            cx.quit();
        }
    });
    Ok(())
}

fn open(apps: Vec<crate::controls::AppIcon>, cx: &mut App) -> anyhow::Result<()> {
    gpui_component::init(cx);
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
        cx.new(|cx| Workspace::live(pictures, window, cx))
    })
    .detach();
    cx.activate(true);
    Ok(())
}
