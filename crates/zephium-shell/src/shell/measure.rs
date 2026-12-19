//! A fixed page sequence for memory measurement, one step per line on
//! standard input, each answered on standard output once settled.
use super::*;
use anyhow::{Context as _, Result};
use gpui::{AsyncWindowContext, Keystroke, WeakEntity};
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
