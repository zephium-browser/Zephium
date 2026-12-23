//! The start of a workspace: on the first day, after a day of reading, and
//! among thirty others.

use super::*;
use crate::model::Ask;
use crate::shell::downloads::{Downloading, Got};

/// What was read: whether it followed from the one before, its address, its
/// title and its picture.
const READ: [(bool, &str, &str, &str); 8] = [
    (
        false,
        "https://en.wikipedia.org/wiki/Warsaw",
        "Warsaw",
        "warsaw",
    ),
    (
        false,
        "https://doc.rust-lang.org/book/",
        "The Rust Programming Language",
        "rust",
    ),
    (
        true,
        "https://github.com/rust-lang/rustlings",
        "rust-lang/rustlings",
        "rustlings",
    ),
    (
        true,
        "https://exercism.org/tracks/rust",
        "Rust on Exercism",
        "exercism",
    ),
    (
        true,
        "https://google.github.io/comprehensive-rust/",
        "Comprehensive Rust",
        "comprehensive",
    ),
    (
        false,
        "https://en.wikipedia.org/wiki/Whiplash_(2014_film)",
        "Whiplash (2014 film)",
        "wiki-whiplash",
    ),
    (
        true,
        "https://letterboxd.com/film/whiplash-2014/",
        "Whiplash, on Letterboxd",
        "letterboxd",
    ),
    (
        true,
        "https://en.wikipedia.org/wiki/Damien_Chazelle",
        "Damien Chazelle",
        "chazelle",
    ),
];

fn read(shots: &mut Shots, what: &[(bool, &str, &str, &str)]) -> anyhow::Result<()> {
    let dir = PathBuf::from(std::env::var("ZEPHIUM_PAGES").unwrap_or_default());
    let mut root = None;
    for (follows, url, title, file) in what {
        let before: Vec<_> = shots
            .bench
            .read(|s| s.cards().iter().map(|c| c.id).collect());
        let origin = root
            .filter(|_| *follows)
            .map_or(Origin::Field, Origin::Card);
        shots.bench.update(|s, _, _| {
            let content = Open::Page {
                url: (*url).into(),
                title: (*title).into(),
            };
            s.enqueue(Ask::Edit(Intent::Open { content, origin }));
        })?;
        shots
            .bench
            .settle(|_| true, |s| s.cards().len() > before.len())?;
        let new = shots.bench.read(|s| {
            let mut cards = s.cards().iter().map(|c| c.id);
            cards.find(|id| !before.contains(id))
        });
        if !follows {
            root = new;
        }
        let picture = std::fs::read(dir.join(format!("{file}.png"))).ok();
        let picture = picture.and_then(|bytes| media::decode(&bytes, 640));
        if let (Some(id), Some(picture)) = (new, picture) {
            shots.bench.update(|s, _, cx| {
                s.board
                    .borrow_mut()
                    .media
                    .set_picture(id, picture.into(), cx);
            })?;
        }
    }
    Ok(())
}

fn workspace(shots: &mut Shots, name: &str) -> anyhow::Result<()> {
    let before = shots.bench.read(|s| s.workspace());
    shots.bench.update(|s, _, _| {
        let edit = Ask::Edit(Intent::CreateWorkspace(name.into()));
        s.then(edit, Shell::switched);
    })?;
    shots.bench.settle(
        |_| true,
        |s| s.workspace() != before && s.waiting_edits.borrow().is_empty(),
    )
}

fn three(shots: &mut Shots, when: &str) -> anyhow::Result<()> {
    for (n, name) in [(1, "piles"), (2, "laid"), (3, "edge")] {
        shots.bench.update(|s, _, cx| {
            s.blank.idea = n;
            s.quiet(cx);
            cx.notify();
        })?;
        shots.rest()?;
        shots.take(&format!("{when}-{name}"))?;
    }
    Ok(())
}

pub(super) fn scenes(shots: &mut Shots) -> anyhow::Result<()> {
    workspace(shots, "")?;
    three(shots, "0-first")?;
    let today = shots.bench.read(|s| {
        let mut rows = s.store.state.places.active.iter();
        rows.find(|row| row.day.is_some()).map(|row| row.id)
    });
    let today = today.ok_or_else(|| anyhow::anyhow!("no day"))?;
    shots
        .bench
        .update(|s, w, cx| s.switch_workspace(today, w, cx))?;
    shots.bench.settle(|_| true, |s| s.is_today())?;
    read(shots, &READ)?;
    workspace(shots, "Reading in the evening")?;
    read(
        shots,
        &[(
            false,
            "https://www.amazon.com/kindle",
            "Kindle Paperwhite",
            "kindle",
        )],
    )?;
    shots.bench.update(|s, _, _| {
        s.new_note("# What matters\n\nLight enough to hold in one hand, warm light, no buttons that click at night.".into())
    })?;
    shots
        .bench
        .settle(|_| true, |s| s.waiting_edits.borrow().is_empty())?;
    shots.bench.update(|s, _, cx| {
        s.set_downloads(
            vec![Downloading {
                at: 1,
                id: "1".into(),
                name: "Tickets to Warsaw.pdf".into(),
                site: "intercity.pl".into(),
                received: 0,
                total: None,
                got: Got::Done,
                insecure: false,
            }],
            cx,
        )
    })?;
    workspace(shots, "")?;
    three(shots, "1-day")?;
    for n in 0..28 {
        workspace(shots, &format!("Project {}", n + 1))?;
    }
    workspace(shots, "")?;
    three(shots, "2-thirty")
}
