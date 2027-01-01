use super::*;
use gpui::{
    div, point, px, rgb, size, AppContext, HeadlessAppContext, IntoElement, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput, Render, Styled as _,
};
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Instant;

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
    /// Pages take the pointer themselves, as live ones do.
    takes: bool,
    /// Pages are pictures only.
    small: bool,
    /// Nobody has clicked into one yet.
    unused: bool,
    /// What a page of the system was given, which has the wheel before anybody
    /// who hears of it only on the way back.
    given: Rc<std::cell::Cell<usize>>,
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
        (!self.small).then_some(card.bounds)
    }
    fn still(&self, card: &CardFrame) -> Option<Rect> {
        Some(card.bounds)
    }
    fn interactive(&self, _: Id) -> bool {
        self.takes
    }
    fn in_use(&self, _: Id) -> bool {
        !self.unused
    }
    fn over(&self, _: &CardFrame, _: &mut App) -> Option<AnyElement> {
        let given = self.given.clone();
        let hears = gpui::canvas(
            |_, _, _| (),
            move |at, (), window, _| {
                window.on_mouse_event(move |e: &gpui::ScrollEvent, phase, _, cx| {
                    if phase == gpui::DispatchPhase::Bubble && at.contains(&e.position) {
                        given.set(given.get() + 1);
                        cx.stop_propagation();
                    }
                });
            },
        )
        .size_full();
        self.takes.then(|| hears.into_any_element())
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

type Heard = Rc<RefCell<Vec<Intent>>>;

/// A canvas of 400 by 300 with one page in its middle, at 150,100.
fn one_page(
    cx: &mut HeadlessAppContext,
    probe: Probe,
) -> anyhow::Result<(gpui::WindowHandle<Canvas>, Heard)> {
    let mut scene = Scene::default();
    scene.cards.set(1, Rect::new(-50., -50., 100., 100.));
    let color = rgb(0x333333).into();
    let style = Style {
        label: "Canvas".into(),
        ground: color,
        selection: color,
        connection: color,
        grid: None,
        lift: Duration::ZERO,
        drag: 4.,
        connects: false,
        text_size: 14.,
        travel: Duration::ZERO,
    };
    let handle = cx.open_window(size(px(400.), px(300.)), |window, cx| {
        cx.new(|cx| Canvas::new(scene, probe, style, 1024, window, cx))
    })?;
    let heard = Rc::new(RefCell::new(Vec::new()));
    let tell = heard.clone();
    handle.update(cx, |_, _, cx| {
        let canvas = cx.entity();
        cx.subscribe(&canvas, move |_, _, intent: &Intent, _| {
            tell.borrow_mut().push(intent.clone())
        })
        .detach();
    })?;
    Ok((handle, heard))
}

fn send(
    cx: &mut HeadlessAppContext,
    handle: gpui::WindowHandle<Canvas>,
    events: Vec<PlatformInput>,
) -> anyhow::Result<()> {
    cx.update_window(handle.into(), |_, window, cx| {
        for event in events {
            window.dispatch_event(event, cx);
        }
    })?;
    cx.run_until_parked();
    Ok(())
}

fn button(x: f32, y: f32, down: bool) -> PlatformInput {
    let position = point(px(x), px(y));
    if down {
        PlatformInput::MouseDown(MouseDownEvent {
            position,
            button: MouseButton::Left,
            click_count: 1,
            first_mouse: false,
            modifiers: Default::default(),
        })
    } else {
        PlatformInput::MouseUp(MouseUpEvent {
            position,
            button: MouseButton::Left,
            click_count: 1,
            modifiers: Default::default(),
        })
    }
}

#[test]
fn a_click_on_a_page_that_cannot_take_it_is_passed_on_and_a_drag_is_not() -> anyhow::Result<()> {
    // One that is not live yet, and one too small to be.
    for small in [false, true] {
        pressed_and_dragged(small)?;
    }
    Ok(())
}

fn pressed_and_dragged(small: bool) -> anyhow::Result<()> {
    let mut cx = HeadlessAppContext::new(gpui_platform::current_text_system());
    let probe = Probe {
        small,
        ..Default::default()
    };
    let (canvas, heard) = one_page(&mut cx, probe)?;
    let presses = |heard: &RefCell<Vec<Intent>>| -> Vec<Point> {
        let heard = heard.borrow();
        heard
            .iter()
            .filter_map(|intent| match intent {
                Intent::PressPage {
                    id: 1,
                    at,
                    high: 1.,
                } => Some(*at),
                _ => None,
            })
            .collect()
    };
    send(
        &mut cx,
        canvas,
        vec![button(175., 150., true), button(175., 150., false)],
    )?;
    assert_eq!(presses(&heard), [Point::new(0.25, 0.5)]);
    heard.borrow_mut().clear();
    let drag = PlatformInput::MouseMove(MouseMoveEvent {
        position: point(px(215.), px(150.)),
        pressed_button: Some(MouseButton::Left),
        modifiers: Default::default(),
    });
    send(
        &mut cx,
        canvas,
        vec![button(175., 150., true), drag, button(215., 150., false)],
    )?;
    assert!(presses(&heard).is_empty());
    Ok(())
}

#[test]
fn a_page_is_scrolled_only_once_somebody_clicked_into_it() -> anyhow::Result<()> {
    use gpui::TouchPhase::*;
    for unused in [true, false] {
        let mut cx = HeadlessAppContext::new(gpui_platform::current_text_system());
        let probe = Probe {
            takes: true,
            unused,
            ..Default::default()
        };
        let (canvas, _) = one_page(&mut cx, probe.clone())?;
        // Over the page itself, which lies in the middle.
        let page = probe.placements.borrow()[0].bounds.center();
        let over = |phase, y| {
            let PlatformInput::Scroll(mut e) = fingers(phase, 0., y) else {
                unreachable!()
            };
            e.position = point(px(page.x), px(page.y));
            PlatformInput::Scroll(e)
        };
        let events = vec![over(Started, 0.), over(Moved, -30.), over(Ended, 0.)];
        send(&mut cx, canvas, events)?;
        let went = at(&mut cx, canvas)?.y;
        let expected = if unused { (30., 0) } else { (0., 3) };
        assert_eq!((went, probe.given.get()), expected);
    }
    Ok(())
}

#[test]
fn resting_fingers_do_not_hand_a_gesture_of_the_canvas_to_a_page() -> anyhow::Result<()> {
    use gpui::{ScrollDelta, ScrollEvent, TouchPhase};
    let mut cx = HeadlessAppContext::new(gpui_platform::current_text_system());
    let probe = Probe {
        takes: true,
        ..Default::default()
    };
    let (canvas, _) = one_page(&mut cx, probe)?;
    let wheel = |touch_phase| {
        PlatformInput::Scroll(ScrollEvent {
            position: point(px(20.), px(20.)),
            delta: ScrollDelta::Pixels(point(px(0.), px(2.))),
            touch_phase,
            ..Default::default()
        })
    };
    let moving = |canvas: gpui::WindowHandle<Canvas>, cx: &mut HeadlessAppContext| {
        canvas.update(cx, |canvas, _, _| canvas.manipulating())
    };
    send(&mut cx, canvas, vec![wheel(TouchPhase::Started)])?;
    cx.advance_clock(Duration::from_millis(600));
    cx.run_until_parked();
    assert!(moving(canvas, &mut cx)?, "the fingers are still down");
    send(&mut cx, canvas, vec![wheel(TouchPhase::Ended)])?;
    cx.advance_clock(Duration::from_millis(200));
    cx.run_until_parked();
    assert!(!moving(canvas, &mut cx)?);
    Ok(())
}

#[test]
fn a_pinch_over_a_page_that_takes_the_pointer_zooms_the_canvas() -> anyhow::Result<()> {
    use gpui::{PinchEvent, TouchPhase};
    let mut cx = HeadlessAppContext::new(gpui_platform::current_text_system());
    let probe = Probe {
        takes: true,
        ..Default::default()
    };
    let (canvas, _) = one_page(&mut cx, probe)?;
    let pinch = PlatformInput::Pinch(PinchEvent {
        position: point(px(200.), px(150.)),
        delta: 0.5,
        modifiers: Default::default(),
        phase: TouchPhase::Moved,
    });
    send(&mut cx, canvas, vec![pinch])?;
    let zoom = canvas.update(&mut cx, |canvas, _, _| canvas.camera().zoom())?;
    assert!(zoom > 1., "{zoom}");
    Ok(())
}

struct Block {
    wants: model::rows::Wants,
    told: Vec<Seen>,
    drawn: usize,
}

impl Render for Block {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.drawn += 1;
        div()
    }
}

impl Stands for Block {
    fn wants(&self, _: &App) -> model::rows::Wants {
        self.wants
    }
    fn seen(&mut self, seen: Seen, _: &mut Context<Self>) {
        self.told.push(seen);
    }
}

#[test]
fn a_thing_says_its_size_and_is_told_how_it_is_looked_at() -> anyhow::Result<()> {
    use model::rows::{lay, Distance, Row, Thing, Wants};
    let mut cx = HeadlessAppContext::new(gpui_platform::current_text_system());
    let color = rgb(0x333333).into();
    let style = Style {
        label: "Canvas".into(),
        ground: color,
        selection: color,
        connection: color,
        grid: None,
        lift: Duration::ZERO,
        drag: 0.,
        connects: false,
        text_size: 14.,
        travel: Duration::ZERO,
    };
    let handle = cx.open_window(size(px(400.), px(300.)), |window, cx| {
        let probe = Probe::default();
        cx.new(|cx| Canvas::new(Scene::default(), probe, style, 1024, window, cx))
    })?;
    let canvas = cx.update(|cx| handle.entity(cx))?;
    let block = cx.update(|cx| {
        cx.new(|_| Block {
            wants: Wants::new(100., 80.),
            told: Vec::new(),
            drawn: 0,
        })
    });
    let wished = Rc::new(RefCell::new(0));
    let _hears = cx.update_window(handle.into(), |_, _, cx| {
        canvas.update(cx, |canvas, cx| {
            canvas.stand(7, block.clone(), cx);
            let row = Row {
                id: 1,
                things: vec![Thing {
                    id: 7,
                    wants: canvas.standing(7).expect("it stands").wants(cx),
                    put: None,
                }],
                ..Row::default()
            };
            let mut scene = Scene::default();
            for (id, rect) in lay(&[row]).things {
                scene.cards.set(id, rect);
            }
            canvas.set_scene(scene, cx);
        });
        let wished = wished.clone();
        cx.subscribe(&canvas, move |_, Wished(id), _| {
            assert_eq!(*id, 7);
            *wished.borrow_mut() += 1;
        })
    })?;
    cx.run_until_parked();
    for zoom in [1., 1., 0.3, 0.1] {
        cx.update_window(handle.into(), |_, window, cx| {
            let near = Camera::new(Point::default(), zoom);
            canvas.update(cx, |canvas, cx| canvas.set_camera(near, cx));
            window.draw(cx).clear(cx);
        })?;
    }
    // Far to the side it lets go.
    cx.update_window(handle.into(), |_, window, cx| {
        let away = Camera::new(Point::new(90_000., 0.), 1.);
        canvas.update(cx, |canvas, cx| canvas.set_camera(away, cx));
        window.draw(cx).clear(cx);
    })?;
    let told = cx.read_entity(&block, |block, _| {
        assert_eq!(block.drawn, 2, "its cover is drawn in its place");
        block.told.clone()
    });
    let from: Vec<_> = told.iter().map(|seen| (seen.from, seen.near)).collect();
    use Distance::*;
    let all = [
        (Whole, true),
        (Smaller, true),
        (Cover, true),
        (Cover, false),
    ];
    assert_eq!(from, all);
    // Only another size is worth laying the row again.
    cx.update_entity(&block, |_, cx| cx.notify());
    cx.run_until_parked();
    assert_eq!(*wished.borrow(), 0);
    cx.update_entity(&block, |block, cx| {
        block.wants.high = 120.;
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(*wished.borrow(), 1);
    Ok(())
}

fn drag(x: f32, y: f32) -> PlatformInput {
    PlatformInput::MouseMove(MouseMoveEvent {
        position: point(px(x), px(y)),
        pressed_button: Some(MouseButton::Left),
        modifiers: Default::default(),
    })
}

/// Holds the clock `after` later and delivers what waited for a frame.
fn frame(
    cx: &mut HeadlessAppContext,
    handle: gpui::WindowHandle<Canvas>,
    now: &mut Instant,
    after: u64,
) -> anyhow::Result<usize> {
    *now += Duration::from_millis(after);
    clock::hold(Some(*now));
    let ran = cx.update_window(handle.into(), |_, window, cx| {
        window.simulate_next_frame(cx)
    })?;
    cx.run_until_parked();
    Ok(ran)
}

fn at(cx: &mut HeadlessAppContext, handle: gpui::WindowHandle<Canvas>) -> anyhow::Result<Point> {
    handle.update(cx, |canvas, _, _| canvas.camera().center)
}

#[test]
fn a_card_carried_to_the_edge_takes_the_canvas_along_and_stays_in_hand() -> anyhow::Result<()> {
    let mut cx = HeadlessAppContext::new(gpui_platform::current_text_system());
    let (canvas, heard) = one_page(&mut cx, Probe::default())?;
    let mut now = Instant::now();
    clock::hold(Some(now));
    let seen = |cx: &mut HeadlessAppContext| {
        canvas.update(cx, |canvas, _, _| {
            let card = canvas.shown(1).expect("it lies there");
            canvas.camera().project(card, canvas.viewport())
        })
    };
    // Ten points from the right side.
    send(
        &mut cx,
        canvas,
        vec![button(200., 150., true), drag(390., 150.)],
    )?;
    let held = seen(&mut cx)?;
    assert_eq!(held.origin, Point::new(340., 100.));
    let near: f32 = (56. - 10.) / 56.;
    let step = near * near * 1300. * 0.04;
    for frames in 1..=3 {
        frame(&mut cx, canvas, &mut now, 40)?;
        let x = at(&mut cx, canvas)?.x;
        assert!((x - step * frames as f32).abs() < 0.01, "{x}");
        let card = seen(&mut cx)?;
        assert!((card.origin.x - held.origin.x).abs() < 0.01, "{card:?}");
    }
    // A frame that was missed does not make it jump.
    let before = at(&mut cx, canvas)?.x;
    frame(&mut cx, canvas, &mut now, 900)?;
    let went = at(&mut cx, canvas)?.x - before;
    assert!((went - step / 40. * 50.).abs() < 0.01, "{went}");
    // Out of the band it stops, and nothing more is asked for.
    send(&mut cx, canvas, vec![drag(300., 150.)])?;
    let rests = at(&mut cx, canvas)?;
    frame(&mut cx, canvas, &mut now, 40)?;
    assert_eq!(frame(&mut cx, canvas, &mut now, 40)?, 0);
    assert_eq!(at(&mut cx, canvas)?, rests);
    send(&mut cx, canvas, vec![button(300., 150., false)])?;
    let placed = heard.borrow().iter().find_map(|intent| match intent {
        Intent::Place(places) => Some(places[0].1),
        _ => None,
    });
    let placed = placed.expect("it is put down");
    assert!(
        (placed.origin.x - (50. + rests.x)).abs() < 0.01,
        "{placed:?}"
    );
    assert_eq!(
        at(&mut cx, canvas)?,
        rests,
        "the view stays where it came to"
    );
    clock::hold(None);
    Ok(())
}

#[test]
fn a_press_beside_an_edge_moves_nothing_until_the_pointer_leans_toward_it() -> anyhow::Result<()> {
    let mut cx = HeadlessAppContext::new(gpui_platform::current_text_system());
    let (canvas, _) = one_page(&mut cx, Probe::default())?;
    let mut now = Instant::now();
    clock::hold(Some(now));
    send(&mut cx, canvas, vec![button(380., 150., true)])?;
    frame(&mut cx, canvas, &mut now, 40)?;
    // Past a drag, along the side.
    send(&mut cx, canvas, vec![drag(380., 170.), drag(391., 170.)])?;
    frame(&mut cx, canvas, &mut now, 40)?;
    frame(&mut cx, canvas, &mut now, 40)?;
    assert_eq!(at(&mut cx, canvas)?, Point::default());
    send(&mut cx, canvas, vec![drag(392., 170.)])?;
    frame(&mut cx, canvas, &mut now, 40)?;
    assert!(at(&mut cx, canvas)?.x > 0.);
    send(&mut cx, canvas, vec![button(392., 170., false)])?;
    clock::hold(None);
    Ok(())
}

#[test]
fn the_first_corner_of_a_selection_stays_on_the_canvas_as_it_moves() -> anyhow::Result<()> {
    let mut cx = HeadlessAppContext::new(gpui_platform::current_text_system());
    let (canvas, _) = one_page(&mut cx, Probe::default())?;
    let mut now = Instant::now();
    clock::hold(Some(now));
    // Into the corner, where both ways go.
    send(
        &mut cx,
        canvas,
        vec![button(100., 80., true), drag(400., 300.)],
    )?;
    for _ in 0..6 {
        frame(&mut cx, canvas, &mut now, 50)?;
    }
    let went = at(&mut cx, canvas)?;
    assert_eq!(went, Point::new(390., 390.));
    canvas.update(&mut cx, |canvas, _, _| {
        assert!(canvas.selection.ids.contains(&1));
    })?;
    clock::hold(None);
    Ok(())
}

/// Two fingers on the pad, or what coasts after them.
fn fingers(touch_phase: gpui::TouchPhase, x: f32, y: f32) -> PlatformInput {
    PlatformInput::Scroll(gpui::ScrollEvent {
        position: point(px(20.), px(20.)),
        delta: gpui::ScrollDelta::Pixels(point(px(x), px(y))),
        touch_phase,
        ..Default::default()
    })
}

/// A canvas that holds much to both sides. The view can go 348 either way.
fn a_day(cx: &mut HeadlessAppContext) -> anyhow::Result<(gpui::WindowHandle<Canvas>, Heard)> {
    let (canvas, heard) = one_page(cx, Probe::default())?;
    canvas.update(cx, |canvas, _, cx| {
        let reach = Reach {
            all: Rect::new(-500., -100., 1000., 200.),
            before: true,
            after: true,
        };
        canvas.set_reach(Some(reach), cx);
    })?;
    Ok((canvas, heard))
}

fn turns(heard: &Heard) -> Vec<bool> {
    let heard = heard.borrow();
    let turn = |intent: &Intent| match intent {
        Intent::Turn { before } => Some(*before),
        _ => None,
    };
    heard.iter().filter_map(turn).collect()
}

#[test]
fn a_swipe_past_an_end_turns_once_and_nothing_moves_after_it() -> anyhow::Result<()> {
    use gpui::TouchPhase::*;
    // To the day before, then to the day after.
    for side in [1., -1.] {
        let mut cx = HeadlessAppContext::new(gpui_platform::current_text_system());
        let (canvas, heard) = a_day(&mut cx)?;
        send(
            &mut cx,
            canvas,
            vec![
                fingers(Started, 0., 0.),
                fingers(Moved, 348. * side, 0.),
                fingers(Moved, 200. * side, 10.),
            ],
        )?;
        let (turning, stands) = canvas.update(&mut cx, |canvas, _, _| {
            (canvas.turning(), canvas.camera().center)
        })?;
        assert_eq!(turning, -side);
        // It gives less and less, and goes up and down as ever.
        let given = 160. * (1. - (-200f32 / 160.).exp());
        assert!(
            (stands.x + (348. + given) * side).abs() < 0.01,
            "{stands:?}"
        );
        assert_eq!(stands.y, -10.);
        send(
            &mut cx,
            canvas,
            vec![
                fingers(Ended, 0., 0.),
                fingers(Moved, 90. * side, 0.),
                fingers(Moved, -90. * side, 20.),
            ],
        )?;
        assert_eq!(turns(&heard), [side > 0.]);
        assert_eq!(at(&mut cx, canvas)?, stands);
        // Nor where the next day has not yet said what it holds.
        canvas.update(&mut cx, |canvas, _, cx| canvas.set_reach(None, cx))?;
        send(&mut cx, canvas, vec![fingers(Moved, 90. * side, 0.)])?;
        assert_eq!(at(&mut cx, canvas)?, stands);
        canvas.update(&mut cx, |canvas, _, _| assert_eq!(canvas.turning(), 0.))?;
    }
    Ok(())
}

#[test]
fn a_swipe_too_short_or_taken_back_comes_back_to_the_end() -> anyhow::Result<()> {
    use gpui::TouchPhase::*;
    let mut cx = HeadlessAppContext::new(gpui_platform::current_text_system());
    let (canvas, heard) = a_day(&mut cx)?;
    let mut now = Instant::now();
    clock::hold(Some(now));
    canvas.update(&mut cx, |canvas, _, _| {
        canvas.style.travel = Duration::from_millis(200);
    })?;
    send(
        &mut cx,
        canvas,
        vec![
            fingers(Started, 100., 0.),
            fingers(Moved, 340., 0.),
            fingers(Ended, 0., 0.),
        ],
    )?;
    // What coasts neither stops the way back nor goes past the end again.
    send(&mut cx, canvas, vec![fingers(Moved, 200., 0.)])?;
    let on_its_way = at(&mut cx, canvas)?.x;
    assert!(on_its_way < -348. && on_its_way > -440., "{on_its_way}");
    // Fingers that come to rest on it do not stop it either.
    send(&mut cx, canvas, vec![fingers(Started, 0., 0.)])?;
    for _ in 0..60 {
        frame(&mut cx, canvas, &mut now, 16)?;
    }
    assert_eq!(at(&mut cx, canvas)?.x, -348.);
    // Far enough, then back by hand.
    canvas.update(&mut cx, |canvas, _, _| {
        canvas.style.travel = Duration::ZERO;
    })?;
    send(
        &mut cx,
        canvas,
        vec![
            fingers(Started, 200., 0.),
            fingers(Moved, -100., 0.),
            fingers(Ended, 0., 0.),
            fingers(Moved, 500., 0.),
        ],
    )?;
    assert_eq!(at(&mut cx, canvas)?.x, -348.);
    // Out, and back to the very point it began at.
    send(
        &mut cx,
        canvas,
        vec![
            fingers(Started, 300., 0.),
            fingers(Moved, -300., 0.),
            fingers(Ended, 0., 0.),
        ],
    )?;
    assert_eq!(at(&mut cx, canvas)?.x, -348.);
    assert!(turns(&heard).is_empty());
    clock::hold(None);
    Ok(())
}

#[test]
fn a_scroll_of_a_wheel_or_up_and_down_has_no_ends() -> anyhow::Result<()> {
    use gpui::TouchPhase::*;
    let mut cx = HeadlessAppContext::new(gpui_platform::current_text_system());
    let (canvas, heard) = a_day(&mut cx)?;
    // No fingers: nothing says when it begins.
    send(&mut cx, canvas, vec![fingers(Moved, 1000., 0.)])?;
    assert_eq!(at(&mut cx, canvas)?, Point::new(-1000., 0.));
    // From further out, a swipe may stay there but go no further freely.
    send(
        &mut cx,
        canvas,
        vec![
            fingers(Started, -100., 0.),
            fingers(Moved, 100., 0.),
            fingers(Ended, 0., 0.),
        ],
    )?;
    assert_eq!(at(&mut cx, canvas)?.x, -1000.);
    // Down first, so up and down it is, however far aside it then goes.
    send(
        &mut cx,
        canvas,
        vec![
            fingers(Started, 0., -40.),
            fingers(Moved, 800., 0.),
            fingers(Ended, 0., 0.),
        ],
    )?;
    assert_eq!(at(&mut cx, canvas)?, Point::new(-1800., 40.));
    assert!(turns(&heard).is_empty());
    Ok(())
}
