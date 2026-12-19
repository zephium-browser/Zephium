use super::*;
use gpui::{
    div, point, px, rgb, size, AppContext, HeadlessAppContext, IntoElement, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput, Render,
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
    fn full(&mut self, id: Id, _: &mut Window, cx: &mut App) -> Option<AnyView> {
        self.created.borrow_mut().push(id);
        Some(cx.new(|_| Empty).into())
    }
    fn paint(&self, _: &CardFrame, _: &mut Window, _: &mut App) {}
    fn page(&self, card: &CardFrame) -> Option<Rect> {
        Some(card.bounds)
    }
    fn pages(&mut self, p: &[PagePlacement], _: bool, _: &mut Window, _: &mut App) {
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
        lift: Duration::ZERO,
        drag: 0.,
        connects: true,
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
    // A sibling draws at layout time. Its projection must already match
    // where the page will be placed, including the first spring step.
    let projected = handle.update(&mut cx, |canvas, _, cx| {
        canvas.style.travel = Duration::from_millis(250);
        canvas.glide(Camera::new(Point::new(200., 100.), 1.), cx);
        let (camera, view) = *canvas.projection.frame.read(cx);
        camera.project(Rect::new(-220., -80., 120., 160.), view)
    })?;
    assert_ne!(projected, zoomed.bounds);
    assert_eq!(probe.placements.borrow()[0].bounds, projected);
    handle.update(&mut cx, |canvas, _, cx| {
        canvas.style.travel = Duration::ZERO;
        canvas.set_scene(Scene::default(), cx)
    })?;
    assert!(probe.placements.borrow().is_empty());
    Ok(())
}

#[test]
fn a_dropped_card_stays_where_it_was_let_go() -> anyhow::Result<()> {
    let mut cx = HeadlessAppContext::new(gpui_platform::current_text_system());
    let probe = Probe::default();
    let mut scene = Scene::default();
    scene.cards.set(1, Rect::new(0., 0., 100., 100.));
    let color = rgb(0x333333).into();
    let long = Duration::from_secs(60);
    let style = Style {
        label: "Canvas".into(),
        ground: color,
        selection: color,
        connection: color,
        grid: None,
        lift: long,
        drag: 4.,
        connects: false,
        text_size: 14.,
        travel: long,
    };
    let handle = cx.open_window(size(px(400.), px(300.)), |window, cx| {
        cx.new(|cx| Canvas::new(scene, probe, style, 1024, window, cx))
    })?;
    let press = |x: f32| {
        PlatformInput::MouseDown(MouseDownEvent {
            position: point(px(x), px(180.)),
            button: MouseButton::Left,
            click_count: 1,
            first_mouse: false,
            modifiers: Default::default(),
        })
    };
    let to = |x: f32| {
        PlatformInput::MouseMove(MouseMoveEvent {
            position: point(px(x), px(180.)),
            pressed_button: Some(MouseButton::Left),
            modifiers: Default::default(),
        })
    };
    let release = |x: f32| {
        PlatformInput::MouseUp(MouseUpEvent {
            position: point(px(x), px(180.)),
            button: MouseButton::Left,
            click_count: 1,
            modifiers: Default::default(),
        })
    };
    let mut send = |events: Vec<PlatformInput>| {
        cx.update_window(handle.into(), |_, window, cx| {
            for event in events {
                window.dispatch_event(event, cx);
            }
        })
    };
    // Less than a drag moves nothing.
    send(vec![press(220.), to(222.), release(222.)])?;
    send(vec![press(220.), to(260.), release(260.)])?;
    handle.update(&mut cx, |canvas, _, cx| {
        let there = Rect::new(40., 0., 100., 100.);
        assert_eq!(canvas.shown(1), Some(there));
        // What comes back from the store starts no slide either.
        canvas.update_scene(&[(1, there)], &[], Vec::new(), Vec::new(), cx);
        assert_eq!(canvas.shown(1), Some(there));
        assert!(canvas.touched());
    })?;
    Ok(())
}
