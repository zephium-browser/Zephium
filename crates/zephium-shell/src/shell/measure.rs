//! Headless draw costs and a real-window measurement sequence. Each step on
//! standard input gets a response on standard output once settled.
use super::*;
use anyhow::{Context as _, Result};
use gpui::{point, px, AsyncWindowContext, Keystroke, WeakEntity};
use std::time::Instant;

#[cfg(all(windows, feature = "measure-overlay"))]
pub(super) mod overlay;
mod saves;

pub async fn run(shell: WeakEntity<Shell>, cx: &mut AsyncWindowContext) -> Result<()> {
    let (tx, rx) = async_channel::bounded::<String>(8);
    std::thread::spawn(move || {
        for line in std::io::stdin().lines() {
            let Ok(line) = line else { break };
            if tx.send_blocking(line).is_err() {
                break;
            }
        }
    });
    if std::env::args_os().any(|a| a == "--measure-background") {
        shell.read_with(cx, |s, _| {
            if let Some(main) = &s.pages.borrow().main {
                main.borrow_mut().set_active(true);
            }
        })?;
    }
    println!("MEASURE ready");
    while let Ok(step) = rx.recv().await {
        match step.trim() {
            "opaque" | "sidebar" | "canvas" | "normal" => {
                let mode = step.trim();
                let enabled = cx.update(|window, cx| {
                    let Some(material) = cx.try_global::<Backdrop>() else {
                        return false;
                    };
                    let on = mode != "opaque";
                    material.view.enable(on, window);
                    material.canvas.set(mode == "canvas");
                    cx.set_global(zephium_ui::parts::field::MeasureField(
                        on && mode != "normal",
                    ));
                    zephium_ui::theme::set_material(on, cx);
                    window.refresh();
                    true
                })?;
                pause(cx, 600).await;
                println!("MEASURE {mode} available={enabled}");
            }
            "empty" => {
                fresh(&shell, cx).await?;
                back(&shell, cx).await?;
                println!("MEASURE empty");
            }
            #[cfg(target_os = "macos")]
            "renderers" => {
                let pids = shell.read_with(cx, |s, _| s.pages.borrow().measured_renderers())?;
                println!("MEASURE renderers {pids:?}");
            }
            "single" => {
                shell.update_in(cx, |s, w, cx| {
                    let first = s.cards().first().map(|card| card.id);
                    if let Some(id) = first {
                        s.open_card(id, w, cx);
                    }
                })?;
                pause(cx, 1100).await;
                println!("MEASURE single");
            }
            "panel" => {
                let before = cx.update(|w, _| w.frame_duration_snapshot())?;
                for show in [true, false, true, false] {
                    shell.update(cx, |s, cx| {
                        s.show_panel(show.then_some(places::Panel::Tasks), cx)
                    })?;
                    pause(cx, 600).await;
                }
                let stats = frame_stats(before, cx.update(|w, _| w.frame_duration_snapshot())?, 4)?;
                println!("MEASURE panel {stats}");
            }
            "scale" => {
                shell.update(cx, |s, cx| {
                    if let Some(card) = s.cards().first() {
                        let rect = card.bounds.rect();
                        let zoom = s.board.borrow().doc_width * 0.6 / rect.size.x;
                        s.canvas.update(cx, |c, cx| {
                            c.set_camera(Camera::new(rect.center(), zoom), cx)
                        });
                    }
                })?;
                pause(cx, 1200).await;
                println!("MEASURE scale");
            }
            "input" => {
                let base = std::env::var("ZEPHIUM_MEASURE_URL")?;
                let result = shell.read_with(cx, |s, _| {
                    let pages = s.pages.borrow();
                    s.cards().iter().find_map(|card| {
                        let url = s.store.address(card.id)?;
                        if !(0..2).any(|i| url == format!("{base}pair/{i}")) {
                            return None;
                        }
                        pages.measure_click(card.id).ok()
                    })
                })?;
                println!("MEASURE input scale={:.3}", result.unwrap_or_default());
            }
            "split" => {
                shell.update_in(cx, |s, w, cx| {
                    let ids = s.cards().iter().take(2).map(|c| c.id).collect::<Vec<_>>();
                    if let [a, b] = ids[..] {
                        if s.place.card().is_some() {
                            s.side_by_side(w, cx);
                        } else {
                            s.open_both(a, b, w, cx);
                        }
                    }
                })?;
                pause(cx, 1200).await;
                println!("MEASURE split");
            }
            "side-drag" | "split-drag" => {
                let frames = divider(&shell, step.trim() == "split-drag", cx).await?;
                println!("MEASURE {} {frames}", step.trim());
            }
            #[cfg(all(windows, feature = "measure-overlay"))]
            "overlay" => overlay::run(&shell, cx).await?,
            "saves" => saves::run(&shell, cx).await?,
            "frames" => frames(&shell, cx).await?,
            "open" => {
                let base = std::env::var("ZEPHIUM_MEASURE_URL")?;
                for i in 0..10 {
                    open(&shell, &format!("{base}page/{i}"), cx).await?;
                }
                pause(cx, 1500).await;
                println!("MEASURE opened");
            }
            "cards" => {
                cards(&shell, cx).await?;
                println!("MEASURE cards");
            }
            "pair" => {
                let base = std::env::var("ZEPHIUM_MEASURE_URL")?;
                let live = pair(&shell, &base, cx).await?;
                println!("MEASURE pair {live}");
            }
            "pan" | "zoom" => {
                let frames = motion(&shell, step.trim() == "zoom", cx).await?;
                println!("MEASURE {} {frames}", step.trim());
            }
            "draws" => {
                let n =
                    cx.update(|w, _| w.frame_duration_snapshot().draw_duration_histogram.len())?;
                println!("MEASURE draws {n}");
            }
            "far" => {
                shell.update(cx, |s, cx| {
                    s.canvas.update(cx, |c, cx| {
                        let to = Camera::new(c.camera().center, 0.1);
                        c.glide(to, cx)
                    })
                })?;
                pause(cx, 1500).await;
                println!("MEASURE far");
            }
            "away" => {
                shell.update(cx, |s, cx| {
                    s.canvas.update(cx, |c, cx| {
                        let now = c.camera().center;
                        let to = Camera::new(Point::new(now.x + 100_000., now.y), 1.);
                        c.glide(to, cx)
                    })
                })?;
                pause(cx, 1500).await;
                println!("MEASURE away");
            }
            "close" => {
                shell.update_in(cx, |s, w, cx| {
                    let ids = s.cards().iter().map(|c| c.id).collect();
                    s.remove(ids, w, cx)
                })?;
                let start = Instant::now();
                while shell.read_with(cx, |s, _| !s.cards().is_empty())? {
                    if start.elapsed() > Duration::from_secs(15) {
                        println!("MEASURE slow close");
                        break;
                    }
                    pause(cx, 50).await;
                }
                pause(cx, 1500).await;
                println!("MEASURE closed");
            }
            "quit" => return Ok(()),
            _ => println!("MEASURE unknown"),
        }
    }
    shell.read_with(cx, |_, _| ()).context("window closed")
}

/// Opens an address the way a person does, and waits until it has loaded.
async fn open(shell: &WeakEntity<Shell>, url: &str, cx: &mut AsyncWindowContext) -> Result<()> {
    shell.update_in(cx, |s, w, cx| s.type_in_field(url, w, cx))?;
    let key = Keystroke::parse("enter")?;
    cx.update(|w, cx| w.dispatch_keystroke(key, cx))?;
    let loaded = |s: &Shell| {
        s.cards().iter().any(|c| {
            s.store.address(c.id).is_some_and(|u| u == url)
                && s.store
                    .state
                    .pages
                    .cards
                    .get(&c.id)
                    .is_some_and(|i| i.url == url && !i.loading)
        })
    };
    if !until(shell, cx, loaded).await? {
        println!("MEASURE slow page");
    }
    pause(cx, 300).await;
    Ok(())
}

/// A canvas of its own for a scene.
async fn fresh(shell: &WeakEntity<Shell>, cx: &mut AsyncWindowContext) -> Result<()> {
    let before = shell.update_in(cx, |s, w, cx| {
        let before = s.workspace();
        s.create_workspace(w, cx);
        before
    })?;
    let made = until(shell, cx, |s| {
        s.workspace() != before && s.cards().is_empty()
    });
    anyhow::ensure!(made.await?, "no new canvas");
    shell.update_in(cx, |s, w, cx| s.escape(w, cx))
}

/// Lays the cards out in rows with a gap between them.
fn lay_out(s: &mut Shell, row: i32, cx: &mut Context<Shell>) {
    let mut places = Vec::new();
    for (n, c) in s.cards().iter().enumerate() {
        let n = n as i32;
        let at = m::Bounds {
            x: n % row * (i32::from(c.bounds.width) + 32),
            y: n / row * (i32::from(c.bounds.height) + 32),
            ..c.bounds
        };
        places.push((canvas_id(c.id), at.rect()));
    }
    s.canvas
        .update(cx, |_, cx| cx.emit(CanvasIntent::Place(places)));
}

async fn back(shell: &WeakEntity<Shell>, cx: &mut AsyncWindowContext) -> Result<()> {
    shell.update_in(cx, |s, w, cx| {
        if s.place != Place::Canvas {
            s.go_back(w, cx);
        }
    })?;
    let there = until(shell, cx, |s| s.place == Place::Canvas);
    anyhow::ensure!(there.await?, "not back on the canvas");
    pause(cx, 500).await;
    Ok(())
}

/// Forty notes, all of them in view.
async fn cards(shell: &WeakEntity<Shell>, cx: &mut AsyncWindowContext) -> Result<()> {
    fresh(shell, cx).await?;
    shell.update_in(cx, |s, _, _| {
        for n in 1..=40 {
            s.new_note(format!("Note {n}: what makes an interface feel fast"));
        }
    })?;
    let made = until(shell, cx, |s| s.cards().len() == 40);
    anyhow::ensure!(made.await?, "no forty cards");
    back(shell, cx).await?;
    shell.update_in(cx, |s, w, cx| {
        lay_out(s, 8, cx);
        s.focus_canvas(w, cx);
    })?;
    pause(cx, 500).await;
    shell.update(cx, |s, cx| s.show_all(cx))?;
    pause(cx, 1500).await;
    Ok(())
}

/// Two pages next to each other on the canvas. Says how many are live.
async fn pair(shell: &WeakEntity<Shell>, base: &str, cx: &mut AsyncWindowContext) -> Result<usize> {
    fresh(shell, cx).await?;
    for n in 0..2 {
        open(shell, &format!("{base}pair/{n}"), cx).await?;
        back(shell, cx).await?;
    }
    shell.update_in(cx, |s, w, cx| {
        lay_out(s, 2, cx);
        s.focus_canvas(w, cx);
    })?;
    pause(cx, 500).await;
    shell.update(cx, |s, cx| s.show_all(cx))?;
    pause(cx, 2500).await;
    shell.read_with(cx, |s, _| {
        let pages = s.pages.borrow();
        s.cards().iter().filter(|c| pages.presented(c.id)).count()
    })
}

/// Moves or zooms the canvas with the wheel for three seconds, one step for
/// each frame, and ends where it began. Says how the frames came out:
/// drawn, on time, late, refreshes missed, then draw times in microseconds
/// at the median, at 95 percent, and at most.
pub(super) async fn motion(
    shell: &WeakEntity<Shell>,
    zoom: bool,
    cx: &mut AsyncWindowContext,
) -> Result<String> {
    // Between the cards of a row, so that no page takes the wheel.
    let position = shell.read_with(cx, |s, cx| {
        let area = s.area().view;
        let canvas = s.canvas.read(cx).camera();
        let middle = area.center();
        let gap = s.cards().first().map_or(middle.x, |c| {
            let at = Point::new((c.bounds.x + i32::from(c.bounds.width) + 16) as f32, 0.);
            canvas.project(Rect::new(at.x, at.y, 1., 1.), area).origin.x
        });
        point(px(gap), px(middle.y))
    })?;
    let before = cx.update(|w, _| w.frame_duration_snapshot())?;
    let start = Instant::now();
    let (mut last, mut steps) = (0., 0);
    while start.elapsed() < Duration::from_secs(3) {
        // There and back twice, slowest at the turns, as a hand does it.
        let t = start.elapsed().as_secs_f32() / 3.;
        let at = (t * std::f32::consts::TAU * 2.).sin() * 300.;
        let delta = gpui::ScrollDelta::Pixels(point(px(0.), px(at - last)));
        last = at;
        let (tx, rx) = tokio::sync::oneshot::channel();
        cx.update(|w, cx| {
            let modifiers = gpui::Modifiers {
                control: zoom,
                ..Default::default()
            };
            let event = gpui::ScrollEvent {
                position,
                delta,
                modifiers,
                ..Default::default()
            };
            w.dispatch_event(gpui::PlatformInput::Scroll(event), cx);
            w.on_next_frame(move |_, _| {
                let _ = tx.send(());
            });
        })?;
        rx.await?;
        steps += 1;
    }
    pause(cx, 300).await;
    let after = cx.update(|w, _| w.frame_duration_snapshot())?;
    frame_stats(before, after, steps)
}

fn frame_stats(
    before: gpui::profiler::FrameDurationSnapshot,
    after: gpui::profiler::FrameDurationSnapshot,
    steps: usize,
) -> Result<String> {
    let count = |s: &gpui::profiler::FrameDurationSnapshot| {
        s.by_refresh_interval.iter().fold([0; 4], |n, f| {
            [
                n[0] + f.frames_drawn,
                n[1] + f.frames_on_time,
                n[2] + f.frames_late,
                n[3] + f.missed_refreshes,
            ]
        })
    };
    let (old, new) = (count(&before), count(&after));
    let mut draws = after.draw_duration_histogram;
    draws.subtract(&before.draw_duration_histogram)?;
    let at = |q| draws.value_at_quantile(q) / 1000;
    Ok(format!(
        "steps {steps} drawn {} on-time {} late {} missed {} draw {} {} {}",
        new[0] - old[0],
        new[1] - old[1],
        new[2] - old[2],
        new[3] - old[3],
        at(0.5),
        at(0.95),
        at(1.)
    ))
}

async fn until(
    shell: &WeakEntity<Shell>,
    cx: &AsyncWindowContext,
    met: impl Fn(&Shell) -> bool,
) -> Result<bool> {
    let start = Instant::now();
    while !shell.read_with(cx, |s, _| met(s))? {
        if start.elapsed() > Duration::from_secs(15) {
            return Ok(false);
        }
        pause(cx, 50).await;
    }
    Ok(true)
}

async fn pause(cx: &AsyncWindowContext, ms: u64) {
    cx.background_executor()
        .timer(Duration::from_millis(ms))
        .await;
}

use super::bench::{FIELD, SHELL, SIDE};
const STEPS: usize = 240;

fn step(from: Camera, zoom: bool, i: usize) -> Camera {
    let t = i as f32 * 0.05;
    if zoom {
        Camera::new(from.center, from.zoom() * (1. + 0.4 * t.sin()))
    } else {
        Camera::new(
            from.center + Point::new(300. * t.sin(), 200. * t.cos()),
            from.zoom(),
        )
    }
}

pub(super) fn stats(mut samples: Vec<f64>) -> Result<String> {
    let n = samples.len();
    anyhow::ensure!(n > 0, "no frames recorded");
    samples.sort_by(f64::total_cmp);
    Ok(format!(
        "n={n} median {:.3} p95 {:.3} worst {:.3} ms",
        samples[n / 2],
        samples[n * 95 / 100],
        samples[n - 1]
    ))
}

/// Headless, with system text and a throwaway store. No platform window.
pub fn canvas_cost() -> Result<()> {
    if std::env::var_os("ZEPHIUM_NOTE_COST").is_some() {
        return places::books::cost();
    }
    for (n, extra) in [
        (0, ""),
        (12, ""),
        (40, ""),
        (100, ""),
        (40, "map"),
        (100, "map"),
        (100, "answer"),
        (100, "dense"),
    ] {
        bench::run(|b| {
            b.update(|s, _, cx| {
                s.set_travel(Duration::ZERO, cx);
                for i in 0..n {
                    s.new_note(format!(
                        "Note {i} with a few words to lay out\nand a second line"
                    ));
                }
            })?;
            let draw = |b: &mut bench::Bench| {
                b.cx.update_window(b.window, |_, w, cx| w.draw(cx).clear(cx))
            };
            if n > 0 {
                b.settle(|_| true, |s| s.cards().len() == n)?;
                b.update(|s, w, cx| s.go_back(w, cx))?;
                draw(b)?;
                b.settle(|_| true, |s| s.place == Place::Canvas)?;
            }
            if matches!(extra, "map" | "dense") {
                use zephium_search::{
                    HiddenPage, PageFailure, Reading, ResultsPage, ResultsSource, Source as _,
                };
                struct Page(bool);
                impl ResultsSource for Page {
                    fn load(&self, url: url::Url) -> Reading<Result<ResultsPage, PageFailure>> {
                        let dense = self.0;
                        Box::pin(async move {
                            Ok(ResultsPage {
                                url,
                                html: if dense {
                                    let mut html = "<main>".to_owned();
                                    for i in 0..20 {
                                        html.push_str(&format!(r#"<article><h2><a href="/goto?url=CAES{i:0128}" data-result-site="Library" data-result-address="library.example › collection › volume {i}">Catalog of illustrated books and reference works, volume {i}</a></h2><p>Items in this volume include individual illustrations and a history of the collection.</p></article>"#));
                                    }
                                    html + "</main>"
                                } else {
                                    include_str!(
                                        "../../../zephium-map/tests/fixtures/results/google.html"
                                    )
                                    .into()
                                },
                                truncated: false,
                            })
                        })
                    }
                }
                let page = HiddenPage {
                    reader: &Page(extra == "dense"),
                    engine: zephium_core::search::SearchEngine::Google,
                };
                let request = zephium_search::Request::new(
                    if extra == "dense" {
                        "illustrated books"
                    } else {
                        "rust async runtime"
                    },
                    zephium_search::Mode::Everything,
                );
                let subject =
                    std::sync::Arc::new(tokio::runtime::Handle::current().block_on(
                        page.search(request, zephium_search::Access::Ordinary, |_| {}),
                    )?);
                b.update(|s, _, cx| {
                    s.search.update(cx, |layer, cx| {
                        layer.begin(
                            connect::maps::asked(&subject),
                            None,
                            None,
                            Point::new(1200., 800.),
                            cx,
                        );
                        layer.fill(None, subject.clone(), cx);
                        layer.finish(None, cx);
                    })
                })?;
            }
            if extra == "answer" {
                use answer::{AnswerView, Block, Part, Source};
                let detail = "The direct train saves twenty minutes each way and avoids the transfer at the central station.";
                let blocks = (1..=6)
                    .map(|id| Block {
                        id,
                        part: Part::Text {
                            title: format!("Route {id}").into(),
                            text: detail.into(),
                            sources: vec![id],
                            live: false,
                        },
                    })
                    .collect();
                let sources = (1..=6)
                    .map(|id| Source {
                        card: None,
                        site: "Timetable".into(),
                        icon: None,
                        title: format!("Service {id}").into(),
                        entered: false,
                        url: Some(format!("https://example.invalid/{id}").into()),
                        live: false,
                        picture: None,
                    })
                    .collect();
                let doc = AnswerView {
                    card: CardId::from(1u128),
                    asked: "Which route has the shortest travel time?".into(),
                    blocks,
                    sources,
                    next: None,
                    said: None,
                    stands: None,
                    made: None,
                    road: None,
                };
                b.update(|s, _, cx| {
                    s.answer_layer
                        .update(cx, |l, cx| l.set_answer(Some((doc, Point::default())), cx))
                })?;
            }
            if n > 0 {
                b.update(|s, _, cx| s.show_all(cx))?;
            }
            for _ in 0..10 {
                draw(b)?;
            }
            let from =
                b.cx.read_entity(&b.shell, |s, cx| s.canvas.read(cx).camera());
            let mut cases = vec![("pan", false, from), ("zoom", true, from)];
            if n == 100 && !extra.is_empty() {
                let near = Camera::new(Point::default(), 1.);
                cases.extend([("near-pan", false, near), ("near-zoom", true, near)]);
            }
            for (how, zoom, from) in cases {
                // Keep the original overview sweep intact. The close-up is
                // a separate pass, starting with the content already on screen.
                if how == "near-pan" {
                    b.update(|s, _, cx| s.canvas.update(cx, |c, cx| c.set_camera(from, cx)))?;
                    for _ in 0..10 {
                        draw(b)?;
                    }
                }
                let shaping = |b: &mut bench::Bench| {
                    b.cx.update_window(b.window, |_, w, _| w.text_system().shaping_stats())
                };
                b.cx.update_window(b.window, |_, w, _| w.text_system().reset_shaping_stats())?;
                let mut samples = Vec::with_capacity(STEPS);
                let mut renders = 0;
                let mut peak = 0;
                for count in [&SHELL, &SIDE, &FIELD] {
                    count.set(0);
                }
                for i in 0..STEPS {
                    let before = gpui::view_renders();
                    let start = Instant::now();
                    b.update(|s, _, cx| {
                        s.canvas
                            .update(cx, |c, cx| c.set_camera(step(from, zoom, i), cx))
                    })?;
                    draw(b)?;
                    samples.push(start.elapsed().as_secs_f64() * 1000.);
                    let views = gpui::view_renders() - before;
                    renders += views;
                    peak = peak.max(views);
                }
                let (count, took) = shaping(b)?;
                let per_step = STEPS as f64;
                let views = renders as f64 / per_step;
                let shapes = count as f64 / per_step;
                let ms = took.as_secs_f64() * 1000. / per_step;
                println!(
                    "{n:3} {extra:6} {how:9} start {:.2} {} views/step {views:.2} peak {peak} \
                     shell {} sidebar {} field {} shapes/step {shapes:.2} ({ms:.3} ms)",
                    from.zoom(),
                    stats(samples)?,
                    SHELL.get(),
                    SIDE.get(),
                    FIELD.get()
                );
            }
            Ok(())
        })?;
    }
    Ok(())
}

async fn frames(shell: &WeakEntity<Shell>, cx: &mut AsyncWindowContext) -> Result<()> {
    shell.update_in(cx, |s, w, cx| s.go_back(w, cx))?;
    let start = Instant::now();
    while !shell.read_with(cx, |s, cx| {
        s.place == Place::Canvas && !s.canvas.read(cx).travelling()
    })? {
        anyhow::ensure!(
            start.elapsed() < Duration::from_secs(10),
            "canvas did not settle"
        );
        pause(cx, 50).await;
    }
    let (canvas, from, id) = shell.update_in(cx, |s, w, cx| {
        (
            s.canvas.downgrade(),
            s.canvas.read(cx).camera(),
            w.window_handle().window_id(),
        )
    })?;
    struct Trace(bool);
    impl Drop for Trace {
        fn drop(&mut self) {
            if self.0 {
                gpui::set_trace_enabled(false);
            }
        }
    }
    let _trace = Trace(gpui::set_trace_enabled(true));
    for (how, zoom) in [("pan", false), ("zoom", true)] {
        let mut events = gpui::FrameTimingCollector::new();
        for i in 0..=STEPS {
            let (tx, rx) = tokio::sync::oneshot::channel();
            cx.update(|w, cx| {
                canvas.update(cx, |c, cx| c.move_camera(step(from, zoom, i), cx))?;
                w.on_next_frame(move |_, _| {
                    let _ = tx.send(());
                });
                Ok::<_, anyhow::Error>(())
            })??;
            let timeout = cx.background_executor().timer(Duration::from_secs(5));
            match futures_util::future::select(rx, timeout).await {
                futures_util::future::Either::Left((arrived, _)) => arrived?,
                futures_util::future::Either::Right(_) => {
                    anyhow::bail!("no display frame in five seconds")
                }
            }
        }
        let mut last = None;
        let mut samples = Vec::new();
        for event in events.collect_unseen() {
            if let gpui::FrameEvent::Present(p) = event
                && p.window_id == id
                && let Some(prev) = last.replace(p.present_end)
            {
                samples.push(p.present_end.duration_since(prev).as_secs_f64() * 1000.);
            }
        }
        println!("MEASURE {how} presentation {}", stats(samples)?);
    }
    canvas.update(cx, |c, cx| c.set_camera(from, cx))?;
    println!("MEASURE frames");
    Ok(())
}

struct Backdrop {
    view: std::rc::Rc<crate::material::Material>,
    canvas: std::cell::Cell<bool>,
    field: std::cell::Cell<Option<gpui::Bounds<gpui::Pixels>>>,
}
impl gpui::Global for Backdrop {}

pub fn register(view: std::rc::Rc<crate::material::Material>, cx: &mut gpui::App) {
    cx.set_global(Backdrop {
        view,
        canvas: Default::default(),
        field: Default::default(),
    });
}

pub(super) fn field(bounds: gpui::Bounds<gpui::Pixels>, cx: &gpui::App) {
    if let Some(b) = cx.try_global::<Backdrop>() {
        b.field.set(Some(bounds));
    }
}

// On the empty canvas leave the field open to the same system layer as the sidebar.
pub(super) fn material_ground(
    area: gpui::Bounds<gpui::Pixels>,
    pan: gpui::Point<gpui::Pixels>,
    zoom: f32,
    window: &mut Window,
    cx: &gpui::App,
) -> bool {
    use gpui::Bounds;

    let Some(b) = cx.try_global::<Backdrop>() else {
        return false;
    };
    if !cx
        .try_global::<zephium_ui::parts::field::MeasureField>()
        .is_some_and(|m| m.0)
    {
        return false;
    }
    let Some(f) = b.field.get() else {
        return false;
    };
    let tone = zephium_ui::tokens::ActiveLook::look(cx)
        .tone
        .well
        .opacity(if b.canvas.get() { 0.92 } else { 1. });
    for bounds in [
        Bounds::from_corners(area.origin, point(f.left(), f.bottom())),
        Bounds::from_corners(
            point(f.right(), area.top()),
            point(area.right(), f.bottom()),
        ),
        Bounds::from_corners(point(area.left(), f.bottom()), area.bottom_right()),
    ] {
        window.with_content_mask(Some(gpui::ContentMask { bounds }), |window| {
            window.paint_quad(
                gpui::fill(area, tone).corner_radii(zephium_ui::tokens::radius::well()),
            );
            zephium_ui::parts::ground::paint_dots(area, pan, zoom, window, cx);
        });
    }
    true
}

async fn divider(
    shell: &WeakEntity<Shell>,
    split: bool,
    cx: &mut AsyncWindowContext,
) -> Result<String> {
    let before = cx.update(|w, _| w.frame_duration_snapshot())?;
    let kept = shell.read_with(cx, |s, _| s.keeps_card())?;
    let start = Instant::now();
    let mut steps = 0;
    while start.elapsed() < Duration::from_secs(3) {
        let part = (start.elapsed().as_secs_f32() * std::f32::consts::TAU / 3.).sin();
        let (tx, rx) = tokio::sync::oneshot::channel();
        let moved = shell.update_in(cx, |s, w, cx| {
            if split {
                if !s.measure_split(Some(0.5 + f64::from(part) * 0.12), cx) {
                    return false;
                }
            } else {
                // It turns round on its way, as a person does who changes their mind.
                let keep = (start.elapsed().as_millis() / 400).is_multiple_of(2);
                if keep != s.keeps_card() {
                    s.keep_card(keep, cx);
                }
            }
            w.on_next_frame(move |_, _| {
                let _ = tx.send(());
            });
            true
        })?;
        anyhow::ensure!(moved, "missing split");
        rx.await?;
        steps += 1;
    }
    shell.update(cx, |s, cx| {
        if split {
            s.measure_split(None, cx);
        } else {
            s.keep_card(kept, cx);
        }
    })?;
    pause(cx, 500).await;
    frame_stats(
        before,
        cx.update(|w, _| w.frame_duration_snapshot())?,
        steps,
    )
}
