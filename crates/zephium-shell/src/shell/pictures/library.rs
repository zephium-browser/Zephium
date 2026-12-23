//! History, downloads and bookmarks of somebody who has browsed for years,
//! read from the made-up browser that `ZEPHIUM_MADE_UP_BROWSERS` names.

use super::*;
use crate::shell::downloads::{Downloading, Got};
use crate::shell::places::Panel;
use std::sync::Arc;
use zephium_host::bookmarks::BookmarkAsk;
use zephium_host::contract::Ask as Wish;
use zephium_host::history::HistoryAsk;

fn chrome() -> (zephium_host::bookmarks::Browser, String) {
    (zephium_host::bookmarks::Browser::Chrome, "Default".into())
}

fn page_dir() -> PathBuf {
    PathBuf::from(std::env::var("ZEPHIUM_PAGES").unwrap_or_default())
}

fn wait(shots: &mut Shots, done: impl Fn(&Shell) -> bool) -> anyhow::Result<()> {
    for _ in 0..200 {
        shots.rest()?;
        if shots.bench.read(&done) {
            return Ok(());
        }
    }
    anyhow::bail!("it never came")
}

fn bring(shots: &mut Shots) -> anyhow::Result<()> {
    field::pages(shots)?;
    let (browser, profile) = chrome();
    let marks = BookmarkAsk::Browser {
        browser,
        profile: profile.clone(),
    };
    let visits = HistoryAsk::Browser { browser, profile };
    shots.bench.update(|s, w, cx| {
        use zephium_core::preferences::{Preference::FirstStart, PreferenceValue::Text};
        s.quiet(cx);
        s.set(FirstStart, Text("done".into()), cx);
        s.skip_start();
        s.browse(Wish::Bookmarks(marks), cx);
        s.browse(Wish::History(visits), cx);
        if let Some(card) = s.cards().first().map(|c| c.id) {
            s.open_card(card, w, cx);
        }
    })?;
    wait(shots, |s| {
        let view = s.everyday.view.as_ref();
        view.is_some_and(|v| {
            v.history.value.imported.is_some() && !v.bookmarks.value.rows.is_empty()
        })
    })?;
    shots.bench.update(|s, _, cx| {
        let icons = std::fs::read_dir(page_dir())
            .into_iter()
            .flatten()
            .flatten();
        for file in icons {
            let name = file.file_name().to_string_lossy().into_owned();
            let site = name.strip_prefix("f-").and_then(|n| n.strip_suffix(".png"));
            if let Some(site) = site
                && let Some(icon) = std::fs::read(file.path())
                    .ok()
                    .and_then(|b| media::decode(&b, 64))
            {
                let mut board = s.board.borrow_mut();
                board.media.set_site_icon(site.into(), Arc::new(icon), cx);
            }
        }
    })
}

/// Pictures of the kept pages, as they are taken when a page is seen.
fn picture(shots: &mut Shots) -> anyhow::Result<()> {
    let made = std::env::var("ZEPHIUM_MADE_UP_BROWSERS")?;
    let pages = std::fs::read(PathBuf::from(made).join("pages.json"))?;
    let pages: Vec<(String, String)> = serde_json::from_slice(&pages)?;
    let tasks = shots.bench.read(|s| {
        let kept = pages.into_iter().map(|(url, name)| {
            let file = page_dir().join(format!("{name}.png"));
            tokio::spawn(
                s.store
                    .link
                    .keep_page_picture(url, move || media::pixels(&std::fs::read(file).ok()?, 960)),
            )
        });
        kept.collect::<Vec<_>>()
    });
    let kept = tokio::runtime::Handle::current().block_on(async {
        let mut kept = 0;
        for task in tasks {
            kept += usize::from(task.await.unwrap_or(false));
        }
        kept
    });
    println!("{kept} pictures kept");
    Ok(())
}

fn show(shots: &mut Shots, panel: Panel) -> anyhow::Result<()> {
    shots.bench.update(|s, _, cx| s.show_panel(Some(panel), cx))
}

fn write(shots: &mut Shots, words: &str) -> anyhow::Result<()> {
    shots
        .bench
        .update(|s, w, cx| s.write_in_place(words, w, cx))
}

pub(super) fn history(shots: &mut Shots) -> anyhow::Result<()> {
    bring(shots)?;
    // Two pages of the workspace are closed.
    let ids: Vec<_> = shots
        .bench
        .read(|s| s.cards().iter().skip(3).map(|c| c.id).collect());
    shots.bench.update(|s, w, cx| s.remove(ids, w, cx))?;
    shots.rest()?;
    show(shots, Panel::History)?;
    shots.take("01-list")?;
    shots.point(gpui::point(700., 330.).map(gpui::Pixels::from))?;
    shots.take("02-hover")?;
    shots.bench.update(|s, _, cx| {
        s.pretend_filter("", true);
        cx.notify();
    })?;
    shots.take("03-month")?;
    shots.bench.update(|s, _, cx| {
        s.pretend_filter("", false);
        cx.notify();
    })?;
    write(shots, "carbonara yesterday")?;
    shots.take("04-day")?;
    write(shots, "git")?;
    shots.take("05-site")?;
    write(shots, "nothing like it")?;
    shots.take("06-none")?;
    write(shots, "")?;
    shots.rest()?;
    // To the end of everything, a part at a time.
    let mut slowest = Duration::ZERO;
    let began = std::time::Instant::now();
    loop {
        let (more, rows) = shots.bench.update(|s, _, cx| {
            let rows = s.run_to_end(cx);
            let view = s.everyday.view.as_ref();
            (view.is_some_and(|v| v.history.value.more), rows)
        })?;
        let b = &mut *shots.bench;
        b.cx.run_until_parked();
        b.cx.update_window(b.window, |_, w, cx| {
            w.simulate_next_frame(cx);
            let began = std::time::Instant::now();
            w.draw(cx).clear(cx);
            slowest = slowest.max(began.elapsed());
        })?;
        if !more {
            println!(
                "{rows} rows in {:?}, slowest frame {slowest:?}",
                began.elapsed()
            );
            break;
        }
        anyhow::ensure!(began.elapsed() < Duration::from_secs(60), "it never ended");
        std::thread::yield_now();
    }
    let (rows, took) = shots.bench.update(|s, _, _| s.time_lines())?;
    println!("{rows} lines made again in {took:?}");
    shots.film("07-end", 3)
}

pub(super) fn downloads(shots: &mut Shots) -> anyhow::Result<()> {
    bring(shots)?;
    show(shots, Panel::Downloads)?;
    shots.take("00-nothing")?;
    let day = 86_400;
    let rows = [
        (
            "9",
            "Lisbon photos.zip",
            "photos.example",
            1_240_000_000,
            Got::Coming,
            0,
        ),
        ("8", "setup.dmg", "tools.example", 4_200_000, Got::Held, 0),
        (
            "7",
            "Catalogue proofs.pdf",
            "ateliernord.com",
            18_400_000,
            Got::Done,
            0,
        ),
        (
            "6",
            "pier-at-low-tide.png",
            "photos.example",
            3_100_000,
            Got::Done,
            day,
        ),
        (
            "5",
            "talk.mp4",
            "video.example",
            720_000_000,
            Got::Failed("The connection broke".into()),
            day,
        ),
        (
            "4",
            "invoice-2026-12.pdf",
            "shop.example",
            212_000,
            Got::Done,
            3 * day,
        ),
        (
            "3",
            "contract.docx",
            "mail.example",
            88_000,
            Got::Done,
            9 * day,
        ),
        (
            "2",
            "fonts.zip",
            "example.org",
            9_800_000,
            Got::Stopped,
            40 * day,
        ),
    ];
    let now = jiff::Timestamp::now().as_second();
    let rows = rows.map(|(id, name, site, total, got, ago)| Downloading {
        id: id.into(),
        name: name.into(),
        site: site.into(),
        received: total * 2 / 5,
        total: Some(total),
        got,
        insecure: id == "4",
        at: now - ago - 1200,
    });
    shots.bench.update(|s, _, cx| {
        s.set_downloads(rows.to_vec(), cx);
        for (id, name) in [("7", "ob-pricing"), ("6", "poster"), ("4", "rustorg")] {
            let file = std::fs::read(page_dir().join(format!("{name}.png")));
            if let Some(image) = file.ok().and_then(|b| media::decode(&b, 128)) {
                s.pretend_face(id, image, false);
            }
        }
        cx.notify();
    })?;
    shots.take("01-list")?;
    write(shots, "pdf")?;
    shots.take("02-found")?;
    Ok(())
}

pub(super) fn bookmarks(shots: &mut Shots) -> anyhow::Result<()> {
    bring(shots)?;
    picture(shots)?;
    show(shots, Panel::Bookmarks)?;
    shots.take("01-list")?;
    shots.point(gpui::point(620., 480.).map(gpui::Pixels::from))?;
    shots.take("02-hover")?;
    let folder = shots.bench.read(|s| {
        let rows = s.kept_pages();
        rows.iter().find(|n| n.is_folder()).map(|n| n.id)
    });
    shots
        .bench
        .update(|s, _, cx| s.browse(Wish::Bookmarks(BookmarkAsk::Folder(folder)), cx))?;
    shots.take("03-folder")?;
    write(shots, "whiplash")?;
    shots.take("04-found")
}
