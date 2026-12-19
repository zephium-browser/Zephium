//! A fixed page sequence for memory measurement, one step per line on
//! standard input, each answered on standard output once settled.
use super::*;
use anyhow::{Context as _, Result};
use gpui::{point, px, AsyncWindowContext, Keystroke, WeakEntity};
use std::time::Instant;

pub async fn run(shell: WeakEntity<Shell>, cx: &mut AsyncWindowContext) -> Result<()> {
    let base = std::env::var("ZEPHIUM_MEASURE_URL")?;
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
            "open" => {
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
        println!("MEASURE slow {url}");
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
async fn motion(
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
