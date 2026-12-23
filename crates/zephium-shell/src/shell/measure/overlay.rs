//! Exercise material openings independently of the tool strip. The fixture
//! owns its edge, motion and focus loan. Input uses normal window dispatch.
use super::*;
use anyhow::ensure;
use gpui::{
    div, AnyElement, HoverListenerMode, InteractiveElement, IntoElement, ParentElement, Pixels,
    StatefulInteractiveElement, Styled,
};
use gpui::{FrameEvent, FrameTimingCollector, MouseMoveEvent, PlatformInput};
use serde_json::json;
use std::cell::Cell;
use std::time::{SystemTime, UNIX_EPOCH};
use zephium_page_surface::{MaterialCard, MaterialLayer};
use zephium_ui::tokens::{radius, space, Depth};

struct Fixture {
    window: gpui::WindowId,
    card: MaterialCard,
    floating: bool,
    slide: Spring,
    return_page: Option<CardId>,
    expanded: bool,
    failed: Cell<bool>,
    moves: Cell<u64>,
    recipient: Cell<&'static str>,
    agent: Option<gpui::Bounds<Pixels>>,
    tooltip: bool,
}

impl gpui::Global for Fixture {}

const ROWS: [&str; 10] = [
    "Window material",
    "Live page",
    "Pointer",
    "Keyboard",
    "Frame timing",
    "Display scale",
    "Page frames",
    "Presentation",
    "Capture",
    "Return to page",
];

fn row_count(expanded: bool) -> usize {
    if expanded {
        ROWS.len()
    } else {
        ROWS.len() / 2
    }
}

fn dimensions(expanded: bool) -> (gpui::Bounds<Pixels>, Pixels) {
    let count = row_count(expanded);
    let height = space::s16() * 2. + size::row() * count as f32;
    let inset = space::s8();
    (
        gpui::Bounds::new(point(inset, inset), gpui::size(size::sidebar(), height)),
        radius::window() + space::s2(),
    )
}

const LEFT: usize = 0;
const AGENT: usize = 1;
const TIP: usize = 2;
const POINTER_ROW: usize = 2;

fn tip_bounds(card: gpui::Bounds<Pixels>) -> gpui::Bounds<Pixels> {
    gpui::Bounds::new(
        point(
            card.right() - size::row(),
            card.top() + space::s16() + size::row() * POINTER_ROW as f32,
        ),
        gpui::size(size::menu_choices(), size::row() + space::s8() * 2.),
    )
}

fn receive(z: usize) -> impl Fn(&MouseMoveEvent, &mut Window, &mut gpui::App) {
    move |event, w, cx| {
        if let Some(probe) = cx.try_global::<Fixture>()
            && probe.card.hit_test(w, event.position) == Some(z)
        {
            probe.moves.set(probe.moves.get().wrapping_add(1));
            probe.recipient.set(["card", "agent", "tip"][z]);
            cx.stop_propagation();
        }
    }
}

fn edge(w: &mut Window, cx: &mut Context<Shell>) -> AnyElement {
    div()
        .id("overlay-edge")
        .child(zephium_ui::parts::covers("overlay-sensor", w, cx))
        .absolute()
        .left_0()
        .top_0()
        .h_full()
        .w(space::s4())
        .on_mouse_move(cx.listener(|s, _, w, cx| {
            let Some(probe) = cx.try_global::<Fixture>() else {
                return;
            };
            if probe.floating {
                return;
            }
            if let Some(id) = s.open_page_id()
                && w.is_window_active()
                && s.pages.borrow().has_keyboard(id, w, cx)
            {
                cx.global_mut::<Fixture>().return_page = Some(id);
                s.pages.borrow_mut().blur(id, &s.side.focus, w, cx);
            }
            cx.global_mut::<Fixture>().floating = true;
            gpui::App::notify(cx, s.side.layer.entity_id());
        }))
        .into_any_element()
}

pub(in crate::shell) fn fixture(
    s: &mut Shell,
    w: &mut Window,
    cx: &mut Context<Shell>,
) -> Option<AnyElement> {
    let probe = cx.try_global::<Fixture>()?;
    if probe.window != w.window_handle().window_id() {
        return None;
    }
    let (expanded, agent, tooltip) = (probe.expanded, probe.agent, probe.tooltip);
    let (mut bounds, corner) = dimensions(expanded);
    let now = cx.background_executor().now();
    let probe = cx.global_mut::<Fixture>();
    let slide =
        zephium_page_surface::EdgeSlide::from_left(w, bounds.right(), probe.floating, |target| {
            probe.slide.set(target, s.reduce());
            let moving = probe.slide.step(now);
            (probe.slide.value(), moving)
        });
    let progress = probe.slide.value().clamp(0., 1.);
    if slide.is_none()
        && let Some(id) = probe.return_page.take()
        && s.side.focus.is_focused(w)
        && w.is_window_active()
        && s.open_page_id() == Some(id)
        && s.pages.borrow().presented(id)
    {
        s.pages.borrow_mut().focus(id, w, cx);
    }
    if agent.is_none() && slide.is_none() {
        let probe = cx.global::<Fixture>();
        if probe.card.hide().is_err() {
            probe.failed.set(true);
        }
        return Some(edge(w, cx));
    }
    let look = zephium_ui::tokens::ActiveLook::look(&**cx);
    let mut layers = Vec::new();
    let mut root = div().absolute().inset_0();
    if let Some(slide) = slide {
        bounds.origin.x = slide.left(bounds.left());
        let mut shadows = look.shadow(Depth::Overlay);
        for shadow in &mut shadows {
            shadow.color.a *= progress;
        }
        let rows = ROWS.into_iter().take(row_count(expanded)).enumerate();
        let content = div()
            .id("material-card-content")
            .size_full()
            .flex()
            .flex_col()
            .p(space::s16())
            .text_color(look.ink.primary)
            .text_size(text::body().size)
            .hover_listener_mode(HoverListenerMode::InputModalityIndependent)
            .on_mouse_move(receive(LEFT))
            .on_hover(cx.listener(|s, over, _, cx| {
                if !over
                    && cx
                        .try_global::<Fixture>()
                        .is_some_and(|p| p.floating && !p.tooltip)
                {
                    cx.global_mut::<Fixture>().floating = false;
                    gpui::App::notify(cx, s.side.layer.entity_id());
                }
            }))
            .children(rows.map(|(i, label)| {
                let row = div().h(size::row()).flex().items_center().child(label);
                if i == POINTER_ROW && agent.is_some() {
                    row.on_mouse_move(cx.listener(|s, _, _, cx| {
                        if !cx.global::<Fixture>().tooltip {
                            cx.global_mut::<Fixture>().tooltip = true;
                            gpui::App::notify(cx, s.side.layer.entity_id());
                        }
                    }))
                } else {
                    row
                }
            }));
        if agent.is_none() {
            // Keep the accepted timed path independent of stack setup and readback.
            let probe = cx.global::<Fixture>();
            let Ok(card) = probe.card.show(w, bounds, corner, shadows) else {
                probe.failed.set(true);
                return Some(div().into_any_element());
            };
            return Some(card.child(content).into_any_element());
        }
        layers.push(MaterialLayer {
            z: LEFT,
            bounds,
            radius: corner,
            shadows,
            content: content.into_any_element(),
        });
        if tooltip {
            // Keep the row and its tip open as one hover region, even over
            // the part beyond the card. Observe exits before native dispatch.
            let shell = cx.weak_entity();
            root = root.child(
                gpui::canvas(
                    |_, _, _| (),
                    move |_, _, w, _| {
                        w.on_mouse_event(move |e: &MouseMoveEvent, phase, w, cx| {
                            if phase != gpui::DispatchPhase::Capture {
                                return;
                            }
                            let Some(probe) = cx.try_global::<Fixture>() else {
                                return;
                            };
                            if !matches!(probe.card.hit_test(w, e.position), Some(LEFT | TIP)) {
                                cx.global_mut::<Fixture>().tooltip = false;
                                let _ = shell.update(cx, |s, cx| {
                                    cx.global_mut::<Fixture>().floating = false;
                                    gpui::App::notify(cx, s.side.layer.entity_id());
                                });
                            }
                        });
                    },
                )
                .absolute()
                .inset_0(),
            );
            layers.push(MaterialLayer {
                z: TIP,
                bounds: tip_bounds(bounds),
                radius: radius::row(),
                shadows: look.shadow(Depth::Overlay),
                content: div()
                    .size_full()
                    .flex()
                    .items_center()
                    .px(space::s8())
                    .text_color(look.ink.primary)
                    .text_size(text::body().size)
                    .on_mouse_move(receive(TIP))
                    .child("Pointer movement")
                    .into_any_element(),
            });
        }
    } else {
        root = root.child(edge(w, cx));
    }
    if let Some(bounds) = agent {
        layers.push(MaterialLayer {
            z: AGENT,
            bounds,
            radius: radius::card(),
            shadows: look.shadow(Depth::Card),
            content: div()
                .size_full()
                .flex()
                .flex_col()
                .p(space::s16())
                .text_color(look.ink.primary)
                .text_size(text::body().size)
                .on_mouse_move(receive(AGENT))
                .children(
                    ["Agent", "Page frames", "Presentation"]
                        .map(|label| div().h(size::row()).flex().items_center().child(label)),
                )
                .into_any_element(),
        });
    }
    let probe = cx.global::<Fixture>();
    match probe.card.show_layers(w, layers) {
        Ok(group) => root = root.child(group),
        Err(_) => probe.failed.set(true),
    }
    Some(root.into_any_element())
}

// Only fixed protocol words cross stdout, never the underlying error or URL.
fn rejected(reason: &'static str) -> anyhow::Error {
    println!("MEASURE rejected {reason}");
    anyhow::anyhow!(reason)
}

struct Trace(bool);
impl Drop for Trace {
    fn drop(&mut self) {
        if self.0 {
            gpui::set_trace_enabled(false);
        }
    }
}

async fn tick(cx: &mut AsyncWindowContext) -> Result<()> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    cx.update(|w, _| {
        w.on_next_frame(move |_, _| {
            let _ = tx.send(());
        })
    })?;
    let timeout = cx.background_executor().timer(Duration::from_secs(3));
    match futures_util::future::select(rx, timeout).await {
        futures_util::future::Either::Left((arrived, _)) => Ok(arrived?),
        _ => Err(rejected("display")),
    }
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.
}

fn move_pointer(
    shell: &WeakEntity<Shell>,
    id: CardId,
    x: f32,
    y: f32,
    cx: &mut AsyncWindowContext,
) -> Result<&'static str> {
    cx.update(|w, cx| {
        let moves = |cx: &gpui::App| {
            shell.read_with(cx, |s, cx| {
                let pages = s.pages.borrow();
                Some((
                    pages.measured_surface(id)?.1.overlay_moves()?,
                    cx.global::<Fixture>().floating,
                    cx.global::<Fixture>().moves.get(),
                ))
            })
        };
        let before = moves(cx)?;
        let result = w.dispatch_event(
            PlatformInput::MouseMove(MouseMoveEvent {
                position: point(px(x), px(y)),
                pressed_button: None,
                modifiers: Default::default(),
            }),
            cx,
        );
        Ok(match (before, moves(cx)?) {
            (Some((a, _, m)), Some((b, _, n))) if b == a.wrapping_add(1) && m == n => "page",
            (Some((a, _, m)), Some((b, _, n))) if a == b && n == m.wrapping_add(1) => {
                cx.global::<Fixture>().recipient.get()
            }
            (Some((a, _, m)), Some((b, _, n))) if a != b || m != n => "duplicate",
            (Some((_, was, _)), Some((_, now, _))) if was != now || !result.propagate => "gpui",
            (Some(_), Some(_)) => "unconsumed",
            _ => "missing",
        })
    })?
}

fn hit_edge(w: &Window) -> f32 {
    zephium_ui::parts::flyouts()
        .into_iter()
        .filter(|b| b.left() <= px(0.) && b.size.height == w.viewport_size().height)
        .map(|b| f32::from(b.right()))
        .fold(0., f32::max)
}

async fn focus_page(
    shell: &WeakEntity<Shell>,
    id: CardId,
    cx: &mut AsyncWindowContext,
) -> Result<()> {
    // Surface::focus deliberately skips MoveFocus for a background HWND.
    // Activation is asynchronous. Ask once, and never reclaim focus during a trip.
    cx.update(|w, _| w.activate_window())?;
    let start = Instant::now();
    let mut requested = false;
    loop {
        let (keyboard, focused) = cx
            .update(|w, cx| {
                shell.read_with(cx, |s, cx| {
                    let pages = s.pages.borrow();
                    let page = pages.measured_surface(id)?.1.overlay_state()?;
                    Some((page.keyboard, pages.has_keyboard(id, w, cx)))
                })
            })??
            .ok_or_else(|| rejected("controller"))?;
        if keyboard == "page" && focused {
            return Ok(());
        }
        if start.elapsed() >= Duration::from_secs(10) {
            return Err(rejected(if keyboard == "background" {
                "foreground"
            } else {
                "focus"
            }));
        }
        if keyboard != "background" && !requested {
            shell.update_in(cx, |s, w, cx| s.pages.borrow_mut().focus(id, w, cx))?;
            requested = true;
        }
        pause(cx, 50).await;
    }
}

fn sample(
    s: &Shell,
    id: CardId,
    stage: u64,
    initial: u64,
    w: &Window,
    cx: &gpui::App,
) -> serde_json::Value {
    let now = cx.background_executor().now();
    let pages = s.pages.borrow();
    let surface = pages.measured_surface(id);
    let p = surface.and_then(|(_, surface)| surface.overlay_state());
    let board = s.board.borrow();
    let alpha = board
        .reveals
        .get(&id)
        .map_or(1., |fade| 1. - fade.progress(now).0);
    let cover = if alpha == 0. {
        "none"
    } else if board.media.picture(id).is_some() {
        "picture"
    } else {
        "placeholder"
    };
    let probe = cx.global::<Fixture>();
    let card = probe.card.geometry(w);
    json!({
        "agent": probe.card.layer_geometry(w, AGENT), "tip": probe.card.layer_geometry(w, TIP),
        "card": card, "failed": probe.failed.get(), "card_moves": probe.moves.get(),
        "mask_activity": p.as_ref().map(|p| p.mask_activity),
        "masked": p.as_ref().is_some_and(|p| p.masked),
        "floating": probe.floating, "edge_dip": card.map_or_else(|| hit_edge(w), |b| b[0] + b[2]), "scale": w.scale_factor(),
        "progress": probe.slide.value(), "moving": probe.slide.moving(),
        "card_focus": s.side.focus.is_focused(w),
        "presented": pages.presented(id), "live": p.as_ref().is_some_and(|p| p.live),
        "replaced": surface.is_none_or(|(current, _)| current != stage) || s.open_page_id() != Some(id),
        "generation": p.as_ref().map(|p| p.generation), "initial_generation": initial,
        "cover": cover, "cover_alpha": alpha,
        "bounds": p.as_ref().map(|p| [p.bounds.x, p.bounds.y, p.bounds.width, p.bounds.height]),
        "page_dpi": p.as_ref().map(|p| p.dpi),
        "keyboard": p.as_ref().map(|p| p.keyboard),
        "gpui_page_focus": pages.has_keyboard(id, w, cx),
    })
}

pub(super) async fn run(shell: &WeakEntity<Shell>, cx: &mut AsyncWindowContext) -> Result<()> {
    ensure!(std::env::args_os()
        .nth(1)
        .is_some_and(|a| a == "--temporary"));
    let port: u16 = std::env::var("ZEPHIUM_OVERLAY_PORT")?.parse()?;
    let cycles: u32 = std::env::var("ZEPHIUM_OVERLAY_CYCLES")?.parse()?;
    ensure!((1..=20).contains(&cycles) && port > 0);
    let baseline_ms: u64 = std::env::var("ZEPHIUM_OVERLAY_BASELINE_MS")
        .unwrap_or_else(|_| "360".into())
        .parse()?;
    ensure!((360..=1500).contains(&baseline_ms));
    let scale = match std::env::var("ZEPHIUM_OVERLAY_SCALE")?.as_str() {
        "native" => None,
        "100" => Some(1.),
        "125" => Some(1.25),
        "150" => Some(1.5),
        _ => anyhow::bail!("unsupported test scale"),
    };
    let (window, native) = cx.update(|w, _| {
        let native = w.scale_factor();
        if let Some(scale) = scale {
            w.set_scale_factor(scale);
        }
        (w.window_handle().window_id(), native)
    })?;
    let url = format!("http://127.0.0.1:{port}/overlay");
    open(shell, &url, cx).await?;
    shell.update_in(cx, |s, w, cx| {
        if s.keeps_card() {
            s.command(Command::Sidebar, w, cx);
        } else {
            s.go_in(cx);
        }
    })?;
    if !until(shell, cx, |s| {
        matches!(s.place, Place::Open(_))
            && s.open_page_id().is_some_and(|id| {
                s.store.address(id).is_some_and(|u| u == url) && s.pages.borrow().presented(id)
            })
    })
    .await?
    {
        return Err(rejected("fixture"));
    }
    if !until(shell, cx, |s| {
        !s.keeps_card() && !s.card_out() && !s.tools.kept.moving() && !s.tools.out.moving()
    })
    .await?
    {
        return Err(rejected("sidebar"));
    }
    let id = shell
        .read_with(cx, |s, _| s.open_page_id())?
        .ok_or_else(|| rejected("fixture"))?;
    focus_page(shell, id, cx).await?;
    // Let the document observe focus before sampling its animation frames.
    pause(cx, 500).await;
    let (stage, initial) = shell
        .read_with(cx, |s, _| {
            let pages = s.pages.borrow();
            let (stage, surface) = pages.measured_surface(id)?;
            Some((stage, surface.overlay_state()?))
        })?
        .ok_or_else(|| rejected("controller"))?;
    if !initial.live {
        return Err(rejected("controller"));
    }
    if initial.keyboard == "background" {
        return Err(rejected("foreground"));
    }
    if initial.keyboard != "page" {
        return Err(rejected("focus"));
    }
    if initial.dpi != f64::from(scale.unwrap_or(native)) {
        return Err(rejected("scale"));
    }
    let bounds = initial.bounds;
    // Keep the synthetic return point inside the physical client even if
    // the test scale makes the logical viewport extend beyond it.
    let visible = (native / scale.unwrap_or(native)).min(1.);
    // The closed field and the caption sit above this page. Release any
    // stack left over from navigation before the fixture takes ownership.
    shell.update(cx, |s, _| s.field.frame = None)?;
    let (small, radius) = dimensions(false);
    cx.update(|w, cx| -> Result<()> {
        let card = MaterialCard::new(w, cx).map_err(|_| rejected("backdrop"))?;
        card.prepare(w, small, radius)
            .map_err(|_| rejected("mask"))?;
        cx.set_global(Fixture {
            window,
            card,
            floating: false,
            slide: Spring::new(0.),
            return_page: None,
            expanded: false,
            failed: Cell::default(),
            moves: Cell::default(),
            recipient: Cell::new("card"),
            agent: None,
            tooltip: false,
        });
        Ok(())
    })??;
    shell.update(cx, |s, cx| gpui::App::notify(cx, s.side.layer.entity_id()))?;
    tick(cx).await?;
    tick(cx).await?;
    let (width, height, sensor) = cx.update(|w, _| {
        let size = w.viewport_size();
        (
            f32::from(size.width) * visible,
            f32::from(size.height) * visible,
            hit_edge(w),
        )
    })?;
    let sidebar = f32::from(small.right());
    let right = width.min((bounds.x + bounds.width) as f32);
    let bottom = height.min((bounds.y + bounds.height) as f32);
    if sensor <= 0. || sensor >= sidebar {
        return Err(rejected("sensor"));
    }
    if right <= sidebar + 24.
        || bounds.y <= 0.
        || bottom <= f32::from(dimensions(true).0.bottom())
        || bounds.y as f32 + 24. >= f32::from(small.bottom())
    {
        return Err(rejected("geometry"));
    }
    let away = (sidebar + right) * 0.5;
    let y = (bounds.y as f32 + f32::from(small.bottom())) * 0.5;
    let lower = f32::from(small.bottom() + dimensions(true).0.bottom()) * 0.5;
    let _trace = Trace(gpui::set_trace_enabled(true));
    let start = cx.background_executor().now();
    let epoch = ms(SystemTime::now().duration_since(UNIX_EPOCH)?);
    let at = |t: Instant| epoch + ms(t.saturating_duration_since(start));
    println!("MEASURE window {} {native} {}", initial.hwnd, initial.dpi);
    let mut collector = FrameTimingCollector::new();
    let mut previous = None;
    let mut pending = None;
    // Keep every timed trip free of screen readback, including the first.
    // The final instrumented trip still records and checks both frame streams.
    for step in 0..=(cycles + 1) * 2 {
        let capture = step > cycles * 2;
        let entering = step % 2 == 1;
        let phase = if step == 0 {
            "baseline"
        } else if entering {
            "in"
        } else {
            "out"
        };
        let begin = Instant::now();
        let mut rows = Vec::new();
        let mut resized = false;
        let mut tall = false;
        let mut rest = false;
        let mut settled = None;
        let mut open_shot = None;
        let mut shots = [0.18, 0.52, 0.76].into_iter().peekable();
        let mut edge = sensor;
        let mut waiting_for_leave = false;
        loop {
            let elapsed = begin.elapsed();
            let mut resize_ms = None;
            if entering
                && !resized
                && elapsed >= Duration::from_millis(460)
                && (!capture
                    || open_shot
                        .is_some_and(|at: Instant| at.elapsed() >= Duration::from_millis(100)))
                && cx.update(|_, cx| {
                    let probe = cx.global::<Fixture>();
                    probe.floating && !probe.slide.moving()
                })?
            {
                resize_ms = Some(at(cx.background_executor().now()));
                shell.update(cx, |s, cx| {
                    let fixture = cx.global_mut::<Fixture>();
                    fixture.expanded = !fixture.expanded;
                    gpui::App::notify(cx, s.side.layer.entity_id());
                })?;
                resized = true;
                settled = None;
            }
            let progress = (elapsed.as_secs_f32() / 0.2).min(1.);
            let (target, x, y) = if entering && rows.is_empty() {
                ("edge", sensor * 0.5, y)
            } else if entering
                && tall
                && (elapsed < Duration::from_millis(380)
                    || (resized && resize_ms.is_none() && elapsed >= Duration::from_millis(580)))
            {
                // Reach into the extra rows, then leave that area before
                // shrinking. A stale short hit region sends this to the page.
                ("extra", sidebar * 0.5, lower)
            } else if entering {
                ("card", (sensor + 70. * progress).min(edge * 0.75), y)
            } else if step != 0 && rows.is_empty() {
                ("leave", away, y)
            } else if waiting_for_leave {
                ("hold", away, y)
            } else if step != 0 && edge == sensor && elapsed >= Duration::from_millis(500) {
                ("return", sidebar * 0.5, y)
            } else {
                ("page", away + 10. * progress, y)
            };
            let dispatched = at(cx.background_executor().now());
            // A single native move must suffice. Do not prod a stuck hover.
            let pointer = if waiting_for_leave {
                "held"
            } else {
                move_pointer(shell, id, x, y, cx)?
            };
            tick(cx).await?;
            let mut frames = Vec::new();
            for event in collector.collect_unseen() {
                match event {
                    FrameEvent::Draw(d) if d.window_id == window => pending = Some(d),
                    FrameEvent::Present(p) if p.window_id == window => {
                        let d = pending.take().ok_or_else(|| rejected("draw"))?;
                        let interval = previous
                            .replace(p.present_end)
                            .map(|last| ms(p.present_end.duration_since(last)));
                        // The profiler's budget has a floor at 120 Hz. Keep
                        // overruns against the actual refresh interval too.
                        let work = d.work(p.present_start);
                        let over = work
                            .zip(d.refresh_interval)
                            .map(|(work, refresh)| ms(work.saturating_sub(refresh)));
                        frames.push(json!({
                            "start_ms": at(d.draw_start), "end_ms": at(p.present_end),
                            "signal_ms": d.signal_at.map(at), "dirty_ms": d.dirty_at.map(at),
                            "draw_ms": ms(d.draw_duration()), "present_ms": ms(p.present_duration()),
                            "interval_ms": interval, "refresh_ms": d.refresh_interval.map(ms),
                            "work_ms": work.map(ms), "budget_ms": ms(d.budget()), "over_refresh_ms": over,
                            "late": d.is_late(p.present_start), "missed": d.missed_refreshes(p.present_start),
                        }));
                    }
                    _ => {}
                }
            }
            let now = cx.background_executor().now();
            let state = cx.update(|w, cx| {
                shell.read_with(cx, |s, cx| sample(s, id, stage, initial.generation, w, cx))
            })??;
            edge = state["edge_dip"].as_f64().unwrap_or_default() as f32;
            tall = state["card"][3]
                .as_f64()
                .is_some_and(|h| h > f64::from(lower))
                && edge > sidebar * 0.75;
            waiting_for_leave = phase == "out" && state["floating"] == true;
            let position = state["progress"].as_f64().unwrap_or_default();
            let travel = if entering { position } else { 1. - position };
            if state["failed"] == true {
                return Err(rejected("mask"));
            }
            if capture
                && !frames.is_empty()
                && travel < 0.95
                && shots.next_if(|&t| travel >= t).is_some()
            {
                println!("MEASURE shot {phase} {} {}", rows.len(), at(now));
            }
            // Let DWM display the final frame without another animation
            // commit. Check both resting heights and the uncovered page.
            if capture && !rest && travel == 1. && state["moving"] == false {
                let since = settled.get_or_insert(now);
                let dwell = if resized { 160 } else { 80 };
                if now.duration_since(*since) >= Duration::from_millis(dwell) {
                    if entering && open_shot.is_none() {
                        println!("MEASURE shot open {} {}", rows.len(), at(now));
                        open_shot = Some(now);
                    } else if !entering || resized {
                        let name = if entering { "rest" } else { "closed" };
                        println!("MEASURE shot {name} {} {}", rows.len(), at(now));
                        rest = true;
                    }
                }
            }
            rows.push(json!({
                "capture_trip": capture, "resize_ms": resize_ms,
                "cycle": step.div_ceil(2), "phase": phase, "input_ms": dispatched, "sample_ms": at(now),
                "target": target, "x": x, "y": y, "pointer": pointer, "state": state, "frames": frames,
            }));
            if begin.elapsed()
                >= Duration::from_millis(if step == 0 {
                    baseline_ms
                } else if capture && entering {
                    1050
                } else if entering {
                    850
                } else if capture {
                    800
                } else {
                    650
                })
            {
                break;
            }
            ensure!(rows.len() < 512, "unexpected frame rate");
        }
        for row in rows {
            println!("MEASURE tick {row}");
        }
    }
    // Keep multi-surface input and readback out of the timed sequence.
    let tip = tip_bounds(small);
    let agent = gpui::Bounds::new(
        point(
            px(right) - space::s8() - size::sidebar(),
            px(bounds.y as f32) + space::s8(),
        ),
        gpui::size(size::sidebar(), space::s16() * 2. + size::row() * 3.),
    );
    if agent.left() <= tip.right() + space::s16()
        || agent.bottom() >= px(bottom)
        || tip.top() <= px(bounds.y as f32)
    {
        return Err(rejected("geometry"));
    }
    shell.update(cx, |s, cx| {
        let probe = cx.global_mut::<Fixture>();
        probe.expanded = false;
        probe.agent = Some(agent);
        gpui::App::notify(cx, s.side.layer.entity_id());
    })?;
    tick(cx).await?;
    let row_y = tip.top() + size::row() * 0.5;
    let agent_point = agent.center();
    for (name, pos) in [
        ("edge", point(px(sensor * 0.5), row_y + size::row())),
        ("row", point(small.center().x, row_y)),
        ("overlap", point(tip.left() + size::row() * 0.5, row_y)),
        (
            "corner",
            tip.origin + point(space::s2() * 0.5, space::s2() * 0.5),
        ),
        ("extension", tip.center()),
        ("agent", agent_point),
        ("retained", agent_point),
        (
            "outside",
            agent.origin + point(space::s2() * 0.5, space::s2() * 0.5),
        ),
        ("released", agent_point),
    ] {
        if name == "released" {
            shell.update(cx, |s, cx| {
                cx.global_mut::<Fixture>().agent = None;
                gpui::App::notify(cx, s.side.layer.entity_id());
            })?;
            tick(cx).await?;
            tick(cx).await?;
        }
        let (x, y) = (f32::from(pos.x), f32::from(pos.y));
        let input = at(cx.background_executor().now());
        let pointer = move_pointer(shell, id, x, y, cx)?;
        if name == "edge" {
            // Follow the moving body off the sensor before its inset clears
            // the pointer. Stay one row below the tooltip trigger.
            pause(cx, 80).await;
            let follow = move_pointer(shell, id, f32::from(space::s16()), y, cx)?;
            if follow != "card" {
                return Err(rejected("entry"));
            }
        }
        // Let the real spring and the native focus handoff settle. The
        // report rejects a snapshot if either is still in flight.
        pause(
            cx,
            if matches!(name, "edge" | "agent") {
                650
            } else {
                160
            },
        )
        .await;
        let state = cx.update(|w, cx| {
            shell.read_with(cx, |s, cx| sample(s, id, stage, initial.generation, w, cx))
        })??;
        let now = at(cx.background_executor().now());
        let row = json!({"target": name, "x": x, "y": y, "pointer": pointer,
            "input_ms": input, "sample_ms": now, "state": state});
        println!("MEASURE stack {row}");
        match name {
            "extension" => {
                println!("MEASURE shot stack 0 {now}");
                println!("MEASURE shot right 0 {now}");
            }
            "retained" => println!("MEASURE shot retained 0 {now}"),
            "released" => println!("MEASURE shot released 0 {now}"),
            _ => continue,
        }
        pause(cx, 250).await;
    }
    // Leave the fixture alive through its final bounded telemetry batch.
    pause(cx, 650).await;
    shell.update(cx, |s, cx| {
        drop(cx.remove_global::<Fixture>());
        gpui::App::notify(cx, s.side.layer.entity_id());
    })?;
    println!("MEASURE overlay");
    Ok(())
}
