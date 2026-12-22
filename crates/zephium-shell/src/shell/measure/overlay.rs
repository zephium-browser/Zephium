//! Drive the hidden sidebar's edge hitbox. No writes to hover state,
//! redraw requests, or replacement of a live page for a picture.
use super::*;
use anyhow::ensure;
use gpui::{FrameEvent, FrameTimingCollector, MouseMoveEvent, PlatformInput};
use serde_json::json;
use std::time::{SystemTime, UNIX_EPOCH};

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
            shell.read_with(cx, |s, _| {
                let pages = s.pages.borrow();
                Some((
                    pages.measured_surface(id)?.1.overlay_moves()?,
                    s.side.floating,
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
            (Some((a, _)), Some((b, _))) if b == a.wrapping_add(1) => "page",
            (Some((a, _)), Some((b, _))) if a != b => "duplicate",
            (Some((_, was)), Some((_, now))) if was != now || !result.propagate => "gpui",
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
    json!({
        "floating": s.side.floating, "edge_dip": hit_edge(w), "scale": w.scale_factor(),
        "progress": s.side.slide.value(), "moving": s.side.slide.moving(),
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
        if s.sidebar.target() != 0. {
            s.command(Command::Sidebar, w, cx);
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
        s.sidebar.value() == 0. && s.sidebar.target() == 0. && !s.sidebar.moving()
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
    let (width, height, sensor) = cx.update(|w, _| {
        let size = w.viewport_size();
        (
            f32::from(size.width) * visible,
            f32::from(size.height) * visible,
            hit_edge(w),
        )
    })?;
    let (sidebar, floating) =
        shell.read_with(cx, |s, _| (f32::from(s.side_width()), s.side.floating))?;
    let right = width.min((bounds.x + bounds.width) as f32);
    let bottom = height.min((bounds.y + bounds.height) as f32);
    if floating {
        return Err(rejected("floating"));
    }
    if sensor <= 0. || sensor >= sidebar {
        return Err(rejected("sensor"));
    }
    if right <= sidebar + 24. || bounds.y <= 0. || bottom <= bounds.y as f32 + 24. {
        return Err(rejected("geometry"));
    }
    let away = (sidebar + right) * 0.5;
    let y = (bounds.y as f32 + bottom) * 0.5;
    let _trace = Trace(gpui::set_trace_enabled(true));
    let start = cx.background_executor().now();
    let epoch = ms(SystemTime::now().duration_since(UNIX_EPOCH)?);
    let at = |t: Instant| epoch + ms(t.saturating_duration_since(start));
    println!("MEASURE window {} {native} {}", initial.hwnd, initial.dpi);
    let mut collector = FrameTimingCollector::new();
    let mut previous = None;
    let mut pending = None;
    // A baseline on the page, then N full trips. Keep sampling after a
    // one-frame change too. An idle tick is not a GPUI presentation.
    for step in 0..=cycles * 2 {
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
        let mut shots = [0.12, 0.45, 0.76].into_iter().peekable();
        let mut edge = sensor;
        let mut waiting_for_leave = false;
        loop {
            let elapsed = begin.elapsed();
            let progress = (elapsed.as_secs_f32() / 0.2).min(1.);
            let (target, x, y) = if entering && rows.is_empty() {
                ("edge", sensor * 0.5, y)
            } else if entering {
                ("card", (sensor + 70. * progress).min(edge * 0.75), y)
            } else if step != 0 && rows.is_empty() {
                ("leave", away, y)
            } else if waiting_for_leave {
                ("hold", away, y)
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
            waiting_for_leave = phase == "out" && state["floating"] == true;
            let position = state["progress"].as_f64().unwrap_or_default();
            let travel = if entering { position } else { 1. - position };
            if (1..=2).contains(&step)
                && !frames.is_empty()
                && travel < 0.95
                && shots.next_if(|&t| travel >= t).is_some()
            {
                println!("MEASURE shot {phase} {} {}", rows.len(), at(now));
            }
            rows.push(json!({
                "cycle": step.div_ceil(2), "phase": phase, "input_ms": dispatched, "sample_ms": at(now),
                "target": target, "x": x, "y": y, "pointer": pointer, "state": state, "frames": frames,
            }));
            if begin.elapsed() >= Duration::from_millis(if step == 0 { 360 } else { 650 }) {
                break;
            }
            ensure!(rows.len() < 512, "unexpected frame rate");
        }
        for row in rows {
            println!("MEASURE tick {row}");
        }
    }
    // Leave the fixture alive through its final bounded telemetry batch.
    pause(cx, 650).await;
    println!("MEASURE overlay");
    Ok(())
}
