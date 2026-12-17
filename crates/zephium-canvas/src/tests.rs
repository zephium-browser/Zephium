use super::*;
use gpui::{
    div, point, px, rgb, size, AppContext, HeadlessAppContext, IntoElement, MouseButton,
    MouseDownEvent, MouseUpEvent, PlatformInput, Render,
};
use std::cell::RefCell;
use std::rc::Rc;

struct Empty;
impl Render for Empty {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

#[derive(Default, Clone)]
struct Probe {
    placements: Rc<RefCell<Vec<PagePlacement>>>,
    created: Rc<RefCell<Vec<Id>>>,
}
impl Cards for Probe {
    fn label(&self, _: Id) -> SharedString {
        "Page".into()
    }
    fn full(&mut self, id: Id, _: &mut Window, cx: &mut App) -> AnyView {
        self.created.borrow_mut().push(id);
        cx.new(|_| Empty).into()
    }
    fn paint(&self, _: &CardFrame, _: &mut Window, _: &mut App) {}
    fn page(&self, card: &CardFrame) -> Option<Rect> {
        Some(card.bounds)
    }
    fn pages(&mut self, p: &[PagePlacement], _: &mut Window, _: &mut App) {
        self.placements.replace(p.to_vec());
    }
}

#[test]
fn placement_tracks_clipping_capture_zoom_and_return() -> anyhow::Result<()> {
    let mut cx = HeadlessAppContext::new(gpui_platform::current_text_system());
    let probe = Probe::default();
    let mut scene = Scene::default();
    scene.cards.set(1, Rect::new(-220., -80., 120., 160.));
    scene.cards.set(2, Rect::new(280., 0., 100., 100.));
    let color = rgb(0x333333).into();
    let style = Style {
        label: "Canvas".into(),
        ground: color,
        selection: color,
        connection: color,
        grid: None,
        radius: 0.,
        text_size: 14.,
        travel: Duration::ZERO,
    };
    let handle = cx.open_window(size(px(400.), px(300.)), |window, cx| {
        cx.new(|cx| Canvas::new(scene, probe.clone(), style, 1024, window, cx))
    })?;
    let first = probe.placements.borrow()[0];
    assert_eq!(first.bounds, Rect::new(-20., 70., 120., 160.));
    assert_eq!(first.clip, Rect::new(0., 70., 100., 160.));
    assert_eq!(*probe.created.borrow(), [1]);

    cx.update_window(handle.into(), |_, window, cx| {
        window.dispatch_event(
            PlatformInput::MouseDown(MouseDownEvent {
                position: point(px(100.), px(100.)),
                button: MouseButton::Middle,
                click_count: 1,
                first_mouse: false,
                modifiers: Default::default(),
            }),
            cx,
        );
        window.dispatch_event(
            PlatformInput::MouseUp(MouseUpEvent {
                position: point(px(150.), px(100.)),
                button: MouseButton::Middle,
                click_count: 1,
                modifiers: Default::default(),
            }),
            cx,
        );
    })?;
    assert_eq!(probe.placements.borrow()[0].bounds.origin.x, 30.);
    assert_eq!(*probe.created.borrow(), [1]);
    handle.update(&mut cx, |canvas, _, cx| {
        canvas.zoom_at(Point::new(30., 70.), 0.5, true, cx)
    })?;
    let zoomed = probe.placements.borrow()[0];
    assert_eq!(zoomed.scale, 0.5);
    assert_eq!(zoomed.bounds, Rect::new(30., 70., 60., 80.));
    handle.update(&mut cx, |canvas, _, cx| canvas.enter(1, cx))?;
    assert_eq!(probe.placements.borrow().len(), 1);
    assert_eq!(
        probe.placements.borrow()[0].bounds,
        Rect::new(0., 0., 400., 300.)
    );
    handle.update(&mut cx, |canvas, _, cx| canvas.back(cx))?;
    assert_eq!(probe.placements.borrow()[0].bounds, zoomed.bounds);
    handle.update(&mut cx, |canvas, _, cx| {
        canvas.set_scene(Scene::default(), cx)
    })?;
    assert!(probe.placements.borrow().is_empty());
    Ok(())
}
