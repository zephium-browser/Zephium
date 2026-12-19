//! Headless draw costs and a real-window measurement sequence. Each step on
//! standard input gets a response on standard output once settled.
use super::*;
use anyhow::{Context as _, Result};
use gpui::{AsyncWindowContext, Keystroke, WeakEntity};
use std::time::Instant;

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
    println!("MEASURE ready");
    while let Ok(step) = rx.recv().await {
        match step.trim() {
            "frames" => frames(&shell, cx).await?,
            "open" => {
                let base = std::env::var("ZEPHIUM_MEASURE_URL")?;
                for i in 0..10 {
                    let url = format!("{base}page/{i}");
                    let start = Instant::now();
                    shell.update_in(cx, |s, w, cx| s.type_in_field(&url, w, cx))?;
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
                    while !shell.read_with(cx, |s, _| loaded(s))? {
                        if start.elapsed() > Duration::from_secs(15) {
                            println!("MEASURE slow {i}");
                            break;
                        }
                        pause(cx, 50).await;
                    }
                    pause(cx, 300).await;
                }
                pause(cx, 1500).await;
                println!("MEASURE opened");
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

async fn pause(cx: &AsyncWindowContext, ms: u64) {
    cx.background_executor()
        .timer(Duration::from_millis(ms))
        .await;
}

use std::cell::Cell;

thread_local! {
    pub(super) static SHELL: Cell<u32> = const { Cell::new(0) };
    pub(super) static SIDE: Cell<u32> = const { Cell::new(0) };
    pub(super) static FIELD: Cell<u32> = const { Cell::new(0) };
}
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

fn stats(mut samples: Vec<f64>) -> Result<String> {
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
    for (n, extra) in [
        (0, ""),
        (12, ""),
        (40, ""),
        (100, ""),
        (40, "map"),
        (100, "map"),
        (100, "answer"),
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
            if extra == "map" {
                use zephium_search::{
                    HiddenPage, PageFailure, Reading, ResultsPage, ResultsSource, Source as _,
                };
                struct Page;
                impl ResultsSource for Page {
                    fn load(&self, url: url::Url) -> Reading<Result<ResultsPage, PageFailure>> {
                        Box::pin(async move {
                            Ok(ResultsPage {
                                url,
                                html: include_str!(
                                    "../../../zephium-map/tests/fixtures/results/google.html"
                                )
                                .into(),
                                truncated: false,
                            })
                        })
                    }
                }
                let page = HiddenPage {
                    reader: &Page,
                    engine: zephium_core::search::SearchEngine::Google,
                };
                let request = zephium_search::Request::new(
                    "rust async runtime",
                    zephium_search::Mode::Everything,
                );
                let subject =
                    std::sync::Arc::new(tokio::runtime::Handle::current().block_on(
                        page.search(request, zephium_search::Access::Ordinary, |_| {}),
                    )?);
                b.update(|s, _, cx| {
                    s.search.update(cx, |layer, cx| {
                        layer.begin(connect::maps::asked(&subject), Point::default(), false, cx);
                        layer.fill(None, subject.clone(), Default::default(), cx);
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
