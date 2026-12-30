//! The bar at the foot of the canvas: its tools, and what it says of each.

use super::*;

/// From the middle of the canvas to each tool, with Voice named or not.
const NAMED: [(&str, f32); 5] = [
    ("pointer", -121.),
    ("note", -78.),
    ("voice", -23.),
    ("agents", 35.),
    ("zoom", 98.),
];
const BARE: [(&str, f32); 5] = [
    ("pointer", -101.),
    ("note", -58.),
    ("voice", -22.),
    ("agents", 15.),
    ("zoom", 78.),
];
/// How far above the window's end the tools stand.
const FOOT: f32 = 46.;

/// The tools of the bar, each with where it stands.
fn tools(shots: &mut Shots) -> anyhow::Result<Vec<(&'static str, gpui::Point<gpui::Pixels>)>> {
    shots.bench.update(|s, w, _| {
        let view = s.area().view;
        let high = f32::from(w.viewport_size().height);
        let named = view.size.x >= f32::from(zephium_ui::tokens::size::named_room());
        let tools = if named { NAMED } else { BARE };
        let at = |x: f32| {
            gpui::point(
                gpui::Pixels::from(view.center().x + x),
                gpui::Pixels::from(high - FOOT),
            )
        };
        tools.map(|(name, x)| (name, at(x))).into()
    })
}

/// A press on the tool of this name.
pub(super) fn press(shots: &mut Shots, name: &str) -> anyhow::Result<()> {
    let tools = tools(shots)?;
    let tool = tools.iter().find(|t| t.0 == name);
    click(shots, tool.expect("a tool of the bar").1)
}

pub(super) fn scenes(shots: &mut Shots) -> anyhow::Result<()> {
    shots.take("rest")?;
    let tools = tools(shots)?;
    for (name, at) in &tools {
        shots.point(*at)?;
        shots.take(&format!("tip-{name}"))?;
    }
    let pointer = tools[0].1;
    click(shots, pointer)?;
    shots.point(gpui::Point::default())?;
    shots.take("hand")?;
    shots.point(pointer)?;
    shots.take("tip-hand")
}

pub(super) fn click(shots: &mut Shots, position: gpui::Point<gpui::Pixels>) -> anyhow::Result<()> {
    shots.point(position)?;
    shots.rest()?;
    let b = &mut *shots.bench;
    b.cx.update_window(b.window, |_, w, cx| {
        let down = gpui::MouseDownEvent {
            position,
            click_count: 1,
            ..Default::default()
        };
        let up = gpui::MouseUpEvent {
            position,
            click_count: 1,
            ..Default::default()
        };
        w.dispatch_event(gpui::PlatformInput::MouseDown(down), cx);
        w.dispatch_event(gpui::PlatformInput::MouseUp(up), cx);
    })?;
    Ok(())
}
