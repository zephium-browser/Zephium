//! The start of a workspace: on the first day, after a day of reading, and
//! among thirty others.

use super::*;
use crate::model::Ask;
use crate::shell::downloads::{Downloading, Got};

/// What was read: whether it followed from the one before, its address, its
/// title and its picture.
const READ: [(bool, &str, &str, &str); 5] = [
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
];
/// What was opened from one question.
const ASKED: &str = "Films about music";
const FOUND: [(bool, &str, &str, &str); 3] = [
    (
        true,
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

const WRITTEN: &str = "The old town in the morning, before the groups come. Then over the river to Praga, where the workshops are, and back along the water when the lights go on.\n\nThe museum of the uprising needs three hours, not one. Go there on Thursday, when it is open until eight.\n\nMilk bar near Nowy Świat for lunch\nTram 4 across the bridge\nThe roof garden of the university library";

/// A question that was asked, as a search leaves it.
fn ask(shots: &mut Shots, words: &str) -> anyhow::Result<CardId> {
    let scope = shots.bench.read(|s| s.store.scope());
    let product = shots.bench.product.as_ref();
    let product = product.ok_or_else(|| anyhow::anyhow!("no throwaway profile"))?;
    let open = zephium_host::product::CanvasEdit::Intent(Intent::Open {
        content: Open::Search(words.into()),
        origin: Origin::Field,
    });
    let opened = tokio::runtime::Handle::current()
        .block_on(product.edit(scope.0, scope.1, open))
        .map_err(|e| anyhow::anyhow!("{e:?}"))?;
    let card = opened.changes.iter().find_map(|change| match change {
        zephium_core::product::Change::Card(_, id) => Some(*id),
        _ => None,
    });
    let card = card.ok_or_else(|| anyhow::anyhow!("no card"))?;
    shots.bench.settle(|_| true, |s| s.card(card).is_some())?;
    Ok(card)
}

fn read(
    shots: &mut Shots,
    what: &[(bool, &str, &str, &str)],
    from: Option<CardId>,
) -> anyhow::Result<()> {
    let dir = PathBuf::from(std::env::var("ZEPHIUM_PAGES").unwrap_or_default());
    let mut root = from.map(Origin::Search);
    for (follows, url, title, file) in what {
        let before: Vec<_> = shots
            .bench
            .read(|s| s.cards().iter().map(|c| c.id).collect());
        let origin = root.filter(|_| *follows).unwrap_or(Origin::Field);
        shots.bench.update(|s, _, _| {
            let content = Open::Page {
                url: (*url).into(),
                title: (*title).into(),
            };
            // What was found is opened as a set, even when it is one.
            let content = match origin {
                Origin::Search(_) => Open::Batch(vec![(content, None)]),
                _ => content,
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
            root = new.map(Origin::Card);
        }
        let picture = std::fs::read(dir.join(format!("{file}.png"))).ok();
        let picture = picture.and_then(|bytes| media::decode(&bytes, 640));
        if let (Some(id), Some(picture)) = (new, picture) {
            shots.bench.update(|s, _, cx| {
                let media = &mut s.board.borrow_mut().media;
                media.set_picture(id, picture.into(), cx);
                media.set_clear(id, true);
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

/// The papers make room for a field at the bottom, and come back.
fn makes_room(shots: &mut Shots, name: &str) -> anyhow::Result<()> {
    let agent = zephium_host::cards::outside::protocol::Provider::Claude;
    let turn = |shots: &mut Shots| {
        let agent = agent.clone();
        shots.bench.update(|s, w, cx| s.begin_session(agent, w, cx))
    };
    turn(shots)?;
    shots.film_every(&format!("{name}-sinks"), 8, frame() * 3)?;
    shots.rest()?;
    shots.take(&format!("{name}-sunk"))?;
    // The same press closes it.
    turn(shots)?;
    shots.film_every(&format!("{name}-returns"), 8, frame() * 3)?;
    shots.rest()?;
    shots.take(&format!("{name}-back"))
}

pub(super) fn scenes(shots: &mut Shots) -> anyhow::Result<()> {
    workspace(shots, "")?;
    shots.bench.settle(|_| true, |s| s.brings())?;
    shots.rest()?;
    shots.take("0-first")?;
    makes_room(shots, "8-first")?;
    shots.bench.update(|s, w, cx| s.focus_canvas(w, cx))?;
    tools::press(shots, tools::keys("down", 1))?;
    tools::press(shots, tools::keys("enter", 1))?;
    shots.film_every("5-rise", 14, frame() * 2)?;
    shots.rest()?;
    let written = shots
        .bench
        .read(|s| (s.paper_rises(), s.notes.len(), s.focus_note.is_some()));
    anyhow::ensure!(written == (false, 1, false), "the paper: {written:?}");
    shots.take("5-written")?;
    shots.bench.update(|s, w, cx| {
        let (note, _) = s.notes.values().next().expect("the note");
        note.clone().update(cx, |note, cx| {
            note.write("What to see first".into(), w, cx);
            note.write_words(WRITTEN, w, cx);
        })
    })?;
    shots.rest()?;
    shots
        .bench
        .settle(|_| true, |s| s.waiting_edits.borrow().is_empty())?;
    shots.rest()?;
    shots.take("6-grown")?;
    shots.bench.update(|s, w, cx| s.undo(w, cx))?;
    shots.bench.settle(|_| true, |s| s.cards().is_empty())?;
    let state = shots.bench.update(|s, w, cx| {
        s.store.link.private = true;
        s.wait_in_field(w, cx);
        let here = s.workspace();
        let all = s.store.state.clone();
        let state = std::sync::Arc::make_mut(&mut s.store.state);
        let places = std::sync::Arc::make_mut(&mut state.places);
        places.active.retain(|row| Some(row.id) == here);
        all
    })?;
    shots.rest()?;
    shots.take("7-private")?;
    shots.bench.update(|s, _, _| {
        s.store.link.private = false;
        s.store.state = state;
    })?;
    let today = shots.bench.read(|s| {
        let mut rows = s.store.state.places.active.iter();
        rows.find(|row| row.day.is_some()).map(|row| row.id)
    });
    let today = today.ok_or_else(|| anyhow::anyhow!("no day"))?;
    shots
        .bench
        .update(|s, w, cx| s.switch_workspace(today, w, cx))?;
    shots.bench.settle(|_| true, |s| s.is_today())?;
    read(shots, &READ, None)?;
    let asked = ask(shots, ASKED)?;
    read(shots, &FOUND, Some(asked))?;
    workspace(shots, "Reading in the evening")?;
    read(
        shots,
        &[(
            false,
            "https://www.amazon.com/kindle",
            "Kindle Paperwhite",
            "kindle",
        )],
        None,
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
    shots.rest()?;
    shots.take("1-day")?;
    makes_room(shots, "9-day")?;
    for n in 0..28 {
        workspace(shots, &format!("Project {}", n + 1))?;
    }
    workspace(shots, "")?;
    shots.rest()?;
    shots.take("2-thirty")?;
    shots.bench.update(|s, w, cx| s.focus_canvas(w, cx))?;
    tools::press(shots, tools::keys("down", 1))?;
    shots.rest()?;
    shots.take("3-walked")?;
    tools::press(shots, tools::keys("enter", 1))?;
    shots.bench.settle(|_| true, |s| s.cards().len() == 3)?;
    let name = shots
        .bench
        .read(|s| s.store.state.canvas.workspace.name.clone());
    anyhow::ensure!(name == ASKED, "the workspace is called {name}");
    shots.rest()?;
    shots.take("4-taken")
}
