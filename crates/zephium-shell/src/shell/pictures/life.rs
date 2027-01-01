//! The window after a month of use: run with `ZEPHIUM_LIFE=month`.
use super::*;
use crate::model::Title as _;
use crate::shell::places::Panel;
use std::sync::Arc;
use zephium_host::contract::PAGE_WIDE;

/// The list of downloads comes from the web engine, which scenes do not have.
#[cfg(debug_assertions)]
fn downloads(shots: &mut Shots) -> anyhow::Result<()> {
    use crate::shell::downloads::{Downloading, Got};
    let now = jiff::Timestamp::now().as_second();
    let rows = zephium_host::life::FETCHED.iter().enumerate();
    let rows = rows.map(|(n, (name, source, bytes, ago))| Downloading {
        id: n.to_string().into(),
        name: (*name).into(),
        site: source.trim_start_matches("https://").to_owned().into(),
        received: if n == 0 { bytes / 3 } else { *bytes },
        total: Some(*bytes),
        got: match n {
            0 => Got::Paused,
            7 => Got::Stopped,
            _ => Got::Done,
        },
        insecure: false,
        at: now - i64::from(*ago) * 86_400 - 1800 - n as i64 * 60,
    });
    let mut rows: Vec<_> = rows.collect();
    rows.sort_by_key(|row| std::cmp::Reverse(row.at));
    shots.bench.update(|s, _, cx| s.set_downloads(rows, cx))
}

/// Pages show what was seen of them: scenes have no web engine.
pub(super) fn seen_pages(shots: &mut Shots) -> anyhow::Result<()> {
    let runtime = tokio::runtime::Handle::current();
    let pages = shots.bench.read(|s| {
        let of = |card: &std::sync::Arc<crate::model::Card>| {
            let url = s.store.address(card.id)?.to_owned();
            Some((card.id, s.store.link.page_picture(url, PAGE_WIDE)))
        };
        s.cards().iter().filter_map(of).collect::<Vec<_>>()
    });
    for (id, picture) in pages {
        let Some(picture) = runtime.block_on(picture) else {
            continue;
        };
        let picture = std::sync::Arc::new(crate::media::render(picture));
        shots
            .bench
            .update(|s, _, _| s.pages.borrow_mut().pictures.insert(id, picture))?;
    }
    Ok(())
}

/// A page on the canvas that is being used, and the choice of what stands
/// beside it.
pub(super) fn in_hand(shots: &mut Shots) -> anyhow::Result<()> {
    workspace(shots, "Pottery", "01-film")?;
    shots.bench.update(|s, w, cx| {
        let is_page = |c: &&std::sync::Arc<crate::model::Card>| {
            matches!(c.kind, crate::model::CardKind::Page(_))
        };
        // One in a row that rests has no place of its own.
        let pages = s.cards().iter().filter(is_page);
        let mut pages = pages.map(|c| (c.id, s.view_at(crate::shell::canvas_id(c.id))));
        let (page, near) = pages.find_map(|(id, at)| Some((id, at?))).unwrap();
        s.canvas.update(cx, |c, cx| c.set_camera(near, cx));
        s.close_covers(true, cx);
        s.use_here(Some(page), w, cx);
    })?;
    shots.rest()?;
    seen_pages(shots)?;
    shots.take("02-used")?;
    shots.bench.update(|s, w, cx| {
        let page = s.board.borrow().in_use.unwrap();
        let at = s.area().free.center();
        let at = gpui::point(gpui::px(at.x), gpui::px(at.y));
        s.open_menu(crate::shell::menu::Subject::Beside(page), at, w, cx);
    })?;
    shots.rest()?;
    shots.take("03-beside")
}

/// Several things are chosen, and become a table.
pub(super) fn chosen(shots: &mut Shots) -> anyhow::Result<()> {
    use crate::model::{CardId, CardKind};
    workspace(shots, "Pottery", "00-there")?;
    let choose = |shots: &mut Shots, many: usize| -> anyhow::Result<()> {
        shots.bench.update(|s, _, cx| {
            s.close_covers(true, cx);
            let pages = s.cards().iter();
            let pages = pages.filter(|c| matches!(c.kind, CardKind::Page(_)));
            let ids: Vec<_> = pages
                .take(many)
                .map(|c| crate::shell::canvas_id(c.id))
                .collect();
            if let Some(first) = ids.first().and_then(|id| s.view_at(*id)) {
                let first = zephium_canvas::model::Camera::new(first.center, 0.5);
                s.canvas.update(cx, |c, cx| c.set_camera(first, cx));
            }
            s.canvas.update(cx, |c, cx| c.choose(ids, cx));
        })?;
        shots.rest()?;
        seen_pages(shots)
    };
    choose(shots, 2)?;
    shots.take("01-two")?;
    choose(shots, 4)?;
    shots.take("02-four")?;
    let before = shots.bench.read(|s| s.cards().len());
    shots.bench.update(|s, w, cx| {
        let chosen: Vec<CardId> = s.several();
        s.make_table(&chosen, w, cx);
    })?;
    shots.bench.settle(|_| true, |s| s.cards().len() > before)?;
    shots.rest()?;
    shots.take("03-table")?;
    // A note goes along with the hand.
    let at = shots.bench.read(|s| {
        let is_note = |c: &&std::sync::Arc<crate::model::Card>| {
            matches!(c.kind, CardKind::Note(_)) && c.title.starts_with("Shot")
        };
        let note = s.cards().iter().find(is_note).map(|c| c.id)?;
        let at = s.rows.laid.things.get(&crate::shell::canvas_id(note))?;
        Some(at.center())
    });
    let at = at.expect("the list of shots");
    shots.bench.update(|s, _, cx| {
        let near = zephium_canvas::model::Camera::new(at, 1.);
        s.canvas.update(cx, |c, cx| c.set_camera(near, cx));
    })?;
    shots.rest()?;
    let middle = shots.bench.update(|s, _, _| s.area().view.center())?;
    let from = gpui::point(gpui::px(middle.x), gpui::px(middle.y));
    super::tools::hand(shots, from, true)?;
    for step in 1..=6 {
        let by = gpui::px(step as f32 * 24.);
        super::tools::carry(shots, from + gpui::point(by, by))?;
    }
    shots.take("04-carried")?;
    super::tools::hand(shots, from, false)
}

/// What nobody was at for a week, and one of it opened.
pub(super) fn aged(shots: &mut Shots) -> anyhow::Result<()> {
    workspace(shots, "Pottery", "00-there")?;
    shots.bench.update(|s, _, cx| {
        s.close_covers(true, cx);
        let rests = s.rows.laid.rows.iter().filter(|row| row.rests);
        let rests: Vec<_> = rests.map(|row| row.rect).collect();
        println!("{} of {} rest", rests.len(), s.rows.laid.rows.len());
        for row in &s.rows.laid.rows {
            println!("{:?}", row.rect);
        }
        if let Some(all) = rests.into_iter().reduce(zephium_canvas::model::Rect::union) {
            let area = s.area();
            let zoom = 0.56;
            let down = area.free.size.y / zoom / 2.;
            let at = zephium_canvas::model::Point::new(
                all.origin.x + area.free.size.x / zoom / 2.,
                all.origin.y + down,
            );
            let view = zephium_canvas::model::Camera::new(at, zoom);
            s.canvas.update(cx, |c, cx| c.set_camera(view, cx));
        }
    })?;
    shots.rest()?;
    shots.take("01-rest")?;
    shots.bench.update(|s, _, cx| {
        let rests: Vec<_> = (s.rows.laid.rows.iter())
            .filter(|row| row.rests)
            .map(|row| row.id)
            .collect();
        if let Some(row) = rests.get(1) {
            s.open_aged(*row, cx);
        }
    })?;
    shots.film("02-opens", 12)?;
    shots.rest()?;
    seen_pages(shots)?;
    shots.take("03-open")
}

/// The workspace as they left it on another day.
pub(super) fn earlier(shots: &mut Shots) -> anyhow::Result<()> {
    workspace(shots, "Pottery", "00-there")?;
    shots.bench.update(|s, _, cx| {
        s.close_covers(true, cx);
        let now = s.store.link.current().canvas.clone();
        let rows: Vec<_> = now.groups.iter().map(|group| group.id).collect();
        let kept = &rows[..rows.len() * 2 / 3];
        let cards = now.cards.iter().filter(|card| kept.contains(&card.group));
        let position = zephium_core::product::PagePosition {
            scroll: 0,
            zoom_percent: 100,
        };
        let pages = now.addresses.iter().map(|(card, url)| {
            let page = zephium_core::product::PageMetadata {
                document: None,
                url: url.clone(),
                position,
                anonymous: false,
            };
            (*card, page)
        });
        let canvas = zephium_core::product::Canvas {
            used: Default::default(),
            pages: pages.collect(),
            outline: now.outline.to_vec(),
            workspace: now.workspace.clone(),
            cards: cards.map(|card| (**card).clone()).collect(),
            groups: (*now.groups).clone(),
            connections: vec![],
            removed_since_open: vec![],
            tasks_changed_since_open: vec![],
        };
        let hour = 3_600_000;
        let now = jiff::Timestamp::now().as_millisecond();
        let left = [26, 20, 9, 5, 3]
            .map(|days| now - days * 24 * hour)
            .to_vec();
        let was = zephium_core::product::Earlier {
            at: left[3],
            canvas,
            left,
        };
        s.show_past(was, cx);
    })?;
    shots.rest()?;
    shots.take("01-then")
}

/// A table and a document somebody writes in, from near and from afar.
pub(super) fn sheets(shots: &mut Shots) -> anyhow::Result<()> {
    const TABLE: &str = "# Cameras for the film\n\n\
        | Camera | Price | Weight | Battery | What speaks for it |\n\
        | --- | --- | --- | --- | --- |\n\
        | Sony FX30 | $1,798 | 646 g | 2 h | The colour holds up next to the older footage |\n\
        | Fujifilm X-S20 | $1,299 | 491 g | 3.5 h | Light enough for the wheel |\n\
        | Panasonic GH6 | $1,698 | 823 g | 2.5 h | Fan, so it never stops by itself |\n\
        | Canon R7 | $1,499 | 612 g | 4 h |  |\n\
        | Borrow from Maya | $0 |  |  | Only until the 20th |\n";
    const DOCUMENT: &str = "# The film about the pottery\n\n\
        Twelve minutes, one workshop, one day. It begins before anybody \
        speaks: the kiln is opened, and you hear it cool.\n\n\
        ## What it is about\n\n\
        Her hands know more than she can say. The film is the attempt to \
        say it anyway, and it is allowed to fail.\n\n\
        ## What is still open\n\n\
        - Who speaks first, Maya or her father\n\
        - Whether there is music at all\n\
        - The last shot: the shelf, or the door\n\n\
        ## The day\n\n\
        We have one. Rain is fine, wind is not.";
    shots.bench.update(|s, _, cx| s.quiet(cx))?;
    workspace(shots, "Pottery", "00-there")?;
    shots.bench.update(|s, _, cx| {
        s.close_covers(true, cx);
        s.new_note(TABLE.to_owned());
    })?;
    let holds = |words: &'static str| {
        move |s: &crate::shell::Shell| {
            let mut all = s.cards().iter();
            all.any(|card| card.title == words) && s.focus_note.is_none()
        }
    };
    shots
        .bench
        .settle(|_| true, holds("Cameras for the film"))?;
    shots.rest()?;
    shots.take("01-table")?;
    let key = gpui::Keystroke::parse("down")?;
    let window = shots.bench.window;
    shots
        .bench
        .cx
        .update_window(window, |_, w, cx| w.dispatch_keystroke(key, cx))?;
    shots.rest()?;
    shots.take("02-chosen")?;
    shots.bench.update(|s, w, cx| {
        s.focus_canvas(w, cx);
        let text = DOCUMENT.to_owned();
        s.lay_note(crate::model::Ask::Paper(text), false);
    })?;
    shots
        .bench
        .settle(|_| true, holds("The film about the pottery"))?;
    shots.rest()?;
    shots.take("03-document")?;
    shots.bench.update(|s, w, cx| {
        s.focus_canvas(w, cx);
        s.new_table();
    })?;
    shots.bench.settle(|_| true, holds("Table"))?;
    shots.rest()?;
    shots.take("04-empty")?;
    shots.bench.update(|s, w, cx| {
        s.focus_canvas(w, cx);
        s.canvas.update(cx, |c, cx| {
            let center = c.camera().center;
            c.set_camera(zephium_canvas::model::Camera::new(center, 0.34), cx);
        });
    })?;
    shots.rest()?;
    shots.take("05-afar")
}

/// A subject that was there on two days before, becomes a workspace, and
/// goes back.
pub(super) fn returning(shots: &mut Shots) -> anyhow::Result<()> {
    use crate::model::{Open, Origin};
    const PAGES: [(&str, &str); 3] = [
        ("https://www.apple.com/macbook-air/", "MacBook Air"),
        ("https://frame.work/laptop13", "Framework Laptop 13"),
        ("https://en.wikipedia.org/wiki/Laptop", "Laptop - Wikipedia"),
    ];
    shots.bench.update(|s, _, cx| s.quiet(cx))?;
    let (here, days) = shots.bench.read(|s| {
        let days = s.store.state.places.days.iter().take(2);
        let days: Vec<_> = days.map(|day| day.workspace).collect();
        (s.workspace(), days)
    });
    let all = days.into_iter().rev().chain(here);
    for (day, (url, title)) in all.zip(PAGES) {
        shots
            .bench
            .update(|s, w, cx| s.enter_workspace(day, w, cx))?;
        shots.rest()?;
        let search = search::ask(shots.bench, "best-laptop-for-students", None)?;
        let page = Open::Page {
            url: url.into(),
            title: title.into(),
        };
        shots.bench.opens(page, Origin::Card(search))?;
        shots.rest()?;
    }
    let look = |shots: &mut Shots, step: &str| -> anyhow::Result<()> {
        shots.bench.update(|s, _, cx| {
            s.quiet(cx);
            s.close_covers(true, cx);
            let row = s.rows.laid.rows.last().map(|row| row.rect);
            if let Some(row) = row {
                let view = crate::shell::camera::fit(row, s.area(), 0.6, 1.);
                s.canvas.update(cx, |c, cx| c.set_camera(view, cx));
            }
        })?;
        shots.rest()?;
        shots.rest()?;
        shots.take(step)
    };
    look(shots, "01-offered")?;
    shots.bench.update(|s, w, cx| s.make_offered(w, cx))?;
    shots.rest()?;
    shots.take("02-made")?;
    // Into the last thing of it. What it began with is left of it.
    shots.bench.update(|s, _, cx| {
        let of = s.rows.order.last().map(|row| row.id);
        s.leave_covers(of, cx);
    })?;
    shots.rest()?;
    shots.bench.update(|s, _, cx| {
        let row = s.rows.laid.rows.last().map(|row| (row.rect, row.id));
        let last = row.and_then(|(row, id)| {
            let things = &s.rows.order.iter().find(|row| row.id == id)?.things;
            let last = s.rows.laid.things.get(&things.last()?.id)?;
            let high = row.size.y;
            Some(Rect::new(last.origin.x, row.origin.y, last.size.x, high))
        });
        if let Some(last) = last {
            let view = crate::shell::camera::fit(last, s.area(), 0.4, 1.);
            s.canvas.update(cx, |c, cx| c.set_camera(view, cx));
        }
    })?;
    shots.rest()?;
    shots.take("02-into")?;
    shots.bench.update(|s, w, cx| s.undo(w, cx))?;
    shots.rest()?;
    shots.take("03-back")
}

/// Comes back to a workspace, looks at all of it and goes into one subject.
pub(super) fn returns(shots: &mut Shots) -> anyhow::Result<()> {
    shots.bench.update(|s, _, cx| s.quiet(cx))?;
    seen_pages(shots)?;
    shots.take("01-today")?;
    shots.bench.update(|s, _, cx| {
        s.quiet(cx);
        s.show_all(cx);
    })?;
    shots.rest()?;
    shots.take("02-today-all")?;
    days(shots)?;
    for (name, step) in [
        ("Pottery", "03-film"),
        ("Flat", "04-flat"),
        ("Dad", "05-few"),
        ("Lamp", "06-one"),
    ] {
        workspace(shots, name, step)?;
        if name == "Pottery" {
            far_right(shots)?;
            asked_there(shots)?;
        }
        if name == "Dad" {
            asked_from_anywhere(shots)?;
        }
    }
    let known: Vec<String> = shots.bench.read(|s| {
        let pages = s.cards().iter();
        pages
            .filter_map(|c| Some(s.store.address(c.id)?.to_owned()))
            .collect()
    });
    shots.bench.update(|s, w, cx| s.create_workspace(w, cx))?;
    shots.rest()?;
    shots.take("07-new")?;
    // One page after the other by its address, each time back to the canvas.
    for (n, url) in known.into_iter().take(3).enumerate() {
        shots
            .bench
            .update(|s, _, _| s.open_page(url, crate::model::Origin::Field))?;
        shots.rest()?;
        shots.bench.update(|s, w, cx| s.go_back(w, cx))?;
        shots.rest()?;
        seen_pages(shots)?;
        shots.take(&format!("08-opened-{}", n + 1))?;
    }
    // They slide away under the top of the canvas.
    for (n, by) in [-60., -40., -90., -160.].into_iter().enumerate() {
        shots.bench.update(|s, _, cx| {
            s.canvas.update(cx, |canvas, cx| {
                let mut to = canvas.heading();
                let left = if n == 0 { 120. } else { 0. };
                to.pan(zephium_canvas::model::Point::new(left, by));
                canvas.set_camera(to, cx);
            });
        })?;
        shots.rest()?;
        shots.take(&format!("09-under-{}", n + 1))?;
    }
    Ok(())
}

/// At the right end of the longest row.
fn far_right(shots: &mut Shots) -> anyhow::Result<()> {
    shots.bench.update(|s, _, cx| {
        s.leave_covers(None, cx);
        let rows = s.rows.order.iter();
        let row = rows.max_by_key(|row| row.things.len());
        let last = row.and_then(|row| row.things.last()).map(|thing| thing.id);
        if let Some(to) = last.and_then(|id| s.view_at(id)) {
            s.canvas.update(cx, |canvas, cx| canvas.set_camera(to, cx));
        }
    })?;
    shots.rest()?;
    seen_pages(shots)?;
    shots.take("03-film-right")
}

/// The morning after: nothing stands on Today yet. Run with
/// `ZEPHIUM_AFTER=22`.
pub(super) fn new_day(shots: &mut Shots) -> anyhow::Result<()> {
    let days = |s: &Shell, cx: &gpui::App| s.only_day(cx) && s.has_days(cx);
    for _ in 0..40 {
        shots.rest()?;
        if shots.bench.update(|s, _, cx| days(s, cx))? {
            break;
        }
    }
    shots.take("00-now")?;
    let is_empty = shots.bench.update(|s, _, cx| days(s, cx))?;
    anyhow::ensure!(is_empty, "something stands on Today");
    shots.rest()?;
    shots.take("01-morning")?;
    shots.bench.update(|s, _, cx| {
        s.walk_days("down", cx);
        s.walk_days("down", cx);
        s.walk_days("down", cx);
    })?;
    shots.rest()?;
    shots.take("02-older")?;
    shots.bench.update(|s, _, cx| s.walk_days("enter", cx))?;
    shots.rest()?;
    seen_pages(shots)?;
    shots.take("03-there")
}

/// A run that was stopped with two pages read, and a workspace of nothing but
/// notes.
pub(super) fn stopped(shots: &mut Shots) -> anyhow::Result<()> {
    use std::sync::Arc;
    shots.bench.update(|s, _, cx| s.quiet(cx))?;
    workspace(shots, "Pottery", "00-there")?;
    let run = shots.bench.update(|s, _, cx| {
        s.close_covers(true, cx);
        let canvas = &s.store.state.canvas;
        let runs = canvas
            .run_cards
            .values()
            .filter_map(|card| match card.kind {
                CardKind::AgentSession(run) => Some((card.clone(), run)),
                _ => None,
            });
        let runs = runs.filter(|(_, run)| {
            let row = s.store.state.runs.entries.get(run);
            row.is_some_and(|row| !row.live)
        });
        let (session, run) = runs.max_by_key(|(card, _)| card.changed)?;
        let pages = canvas.cards.iter();
        let pages = pages.filter(|card| matches!(card.kind, CardKind::Page(_)));
        let pages: Vec<_> = pages.rev().take(2).map(|card| card.id).collect();
        let state = Arc::make_mut(&mut s.store.state);
        let canvas = Arc::make_mut(&mut state.canvas);
        let mut cards = canvas.cards.to_vec();
        for card in cards.iter_mut().filter(|card| pages.contains(&card.id)) {
            let card = Arc::make_mut(card);
            card.origin = crate::model::Origin::Agent(session.id);
            card.group = session.group;
            Arc::make_mut(&mut canvas.bindings)
                .anonymous
                .insert(card.id);
        }
        canvas.cards = cards.into();
        let row = Arc::make_mut(&mut state.runs).entries.get_mut(&run);
        let row = Arc::make_mut(row?);
        (row.asks, row.answer, row.document) = (None, None, None);
        row.state = zephium_core::product::TaskState::Waiting;
        s.follow_stands(cx);
        s.settle_rows(cx);
        Some(super::super::canvas_id(session.id))
    })?;
    let run = run.ok_or_else(|| anyhow::anyhow!("no run is known here"))?;
    shots.rest()?;
    shots.bench.update(|s, _, cx| {
        if let Some(to) = s.view_at(run) {
            s.canvas.update(cx, |canvas, cx| canvas.set_camera(to, cx));
        }
    })?;
    shots.rest()?;
    seen_pages(shots)?;
    shots.take("01-stopped")?;
    shots.bench.update(|s, w, cx| s.create_workspace(w, cx))?;
    shots.rest()?;
    shots.bench.update(|s, _, _| {
        for n in 0..NOTES.len() * 3 {
            let note = NOTES[n % NOTES.len()];
            s.new_note(note.to_owned());
        }
    })?;
    for _ in 0..6 {
        shots.rest()?;
    }
    shots.take("02-notes")?;
    shots.bench.update(|s, _, cx| s.show_all(cx))?;
    for _ in 0..3 {
        shots.rest()?;
    }
    shots.take("03-notes-all")
}

const NOTES: [&str; 7] = [
    "Follow-up video",
    "Things to cut\n\nThe second take of the wheel, and everything after the kiln opens. Nobody waits four minutes for a door.",
    "# Recording setup\n\n- Camera left of the wheel, a hand over the clay\n- The small microphone under the apron\n- No window behind",
    "Ask Dad about the **blue glaze** before Sunday",
    "Lighting",
    "Upload checklist\n\n- [x] Title\n- [ ] Chapters\n- [ ] The picture with the cracked bowl\n- [ ] Ask Ada whether her name may be on it",
    "0:14 wrong colour\n2:31 the sound drops\n6:02 too long",
];

/// Two days back, and one on again.
fn days(shots: &mut Shots) -> anyhow::Result<()> {
    shots.bench.update(|s, _, cx| s.close_covers(true, cx))?;
    shots.rest()?;
    for (n, before) in [true, true, false].into_iter().enumerate() {
        anyhow::ensure!(shots.bench.update(|s, w, cx| s.turn_day(before, w, cx))?);
        shots.rest()?;
        seen_pages(shots)?;
        shots.take(&format!("02-day-{}", n + 1))?;
    }
    Ok(())
}

/// Every question that was asked there, with what came of it.
fn asked_there(shots: &mut Shots) -> anyhow::Result<()> {
    let runs = shots.bench.read(|s| {
        let cards = s.run_cards().values();
        let runs = cards.filter(|c| matches!(c.kind, CardKind::AgentSession(_)));
        runs.map(|card| super::super::canvas_id(card.id))
            .collect::<Vec<_>>()
    });
    for (n, id) in runs.into_iter().enumerate() {
        let is_there = shots.bench.update(|s, _, cx| {
            let to = s.view_at(id);
            if let Some(to) = to {
                s.canvas.update(cx, |canvas, cx| canvas.set_camera(to, cx));
            }
            to.is_some()
        })?;
        if is_there {
            shots.rest()?;
            seen_pages(shots)?;
            shots.take(&format!("03-film-asked-{}", n + 1))?;
        }
    }
    Ok(())
}

/// From all of it and from an open page a press leads to the question, and
/// where it is seen the press is free for the rest.
fn asked_from_anywhere(shots: &mut Shots) -> anyhow::Result<()> {
    anyhow::ensure!(shots.bench.update(|s, w, cx| s.go_to_asking(w, cx))?);
    shots.rest()?;
    anyhow::ensure!(!shots.bench.update(|s, w, cx| s.go_to_asking(w, cx))?);
    shots.bench.update(|s, w, cx| {
        let mut cards = s.cards().iter();
        let page = cards.find(|c| matches!(c.kind, CardKind::Page(_)));
        if let Some(page) = page.map(|card| card.id) {
            s.show_page(page, w, cx);
        }
    })?;
    shots.rest()?;
    anyhow::ensure!(shots.bench.read(|s| s.place.card().is_some()));
    anyhow::ensure!(shots.bench.update(|s, w, cx| s.go_to_asking(w, cx))?);
    shots.rest()?;
    shots.take("05-few-asked")
}

/// The way out to all of it, and the way into one subject.
pub(super) fn far(shots: &mut Shots) -> anyhow::Result<()> {
    shots.bench.update(|s, w, cx| {
        let rows = &s.store.state.places.active;
        let found = rows
            .iter()
            .rev()
            .find(|row| row.title().starts_with("Flat"));
        if let Some(id) = found.map(|row| row.id) {
            s.enter_workspace(id, w, cx);
        }
    })?;
    shots.rest()?;
    seen_pages(shots)?;
    shots.rest()?;
    shots.bench.update(|s, _, cx| {
        s.quiet(cx);
        s.show_all(cx);
    })?;
    shots.film("out", 12)?;
    shots.take("out-rests")?;
    shots.bench.update(|s, _, cx| {
        let rows = &s.rows.laid.rows;
        let to = rows.iter().rev().nth(3).map(|row| row.id);
        s.leave_covers(to, cx);
    })?;
    shots.film("in", 12)?;
    shots.take("in-rests")
}

/// Goes to the newest workspace whose name begins so, and shows all that lies
/// there.
fn workspace(shots: &mut Shots, name: &str, step: &str) -> anyhow::Result<()> {
    shots.bench.update(|s, w, cx| {
        let rows = &s.store.state.places.active;
        let found = rows.iter().rev().find(|row| row.title().starts_with(name));
        if let Some(id) = found.map(|row| row.id) {
            s.show_panel(None, cx);
            s.enter_workspace(id, w, cx);
        }
    })?;
    shots.rest()?;
    seen_pages(shots)?;
    shots.bench.update(|s, _, cx| s.quiet(cx))?;
    shots.take(step)?;
    shots.bench.update(|s, _, cx| s.show_all(cx))?;
    shots.rest()?;
    shots.take(&format!("{step}-all"))
}

pub(super) fn screens(shots: &mut Shots) -> anyhow::Result<()> {
    #[cfg(debug_assertions)]
    if std::env::var("ZEPHIUM_LIFE").is_ok_and(|size| !size.is_empty()) {
        downloads(shots)?;
    }
    shots.bench.update(|s, _, cx| s.quiet(cx))?;
    seen_pages(shots)?;
    shots.take("01-opens")?;
    shots.bench.update(|s, _, cx| {
        s.quiet(cx);
        s.show_all(cx);
    })?;
    shots.take("02-today-all")?;
    workspace(shots, "Pottery", "03-film")?;
    workspace(shots, "Flat", "04-flat")?;
    workspace(shots, "Tidepool", "04-project")?;
    for (step, panel) in [
        ("05-tasks", Panel::Tasks),
        ("06-notes", Panel::Notes),
        ("07-time", Panel::Time),
        ("08-bookmarks", Panel::Bookmarks),
        ("09-history", Panel::History),
        ("10-downloads", Panel::Downloads),
    ] {
        shots
            .bench
            .update(|s, _, cx| s.show_panel(Some(panel), cx))?;
        shots.take(step)?;
    }
    shots.bench.update(|s, w, cx| {
        s.show_panel(Some(Panel::Tasks), cx);
        s.show_runs(w, cx);
    })?;
    shots.take("11-agents-work")?;
    shots.bench.update(|s, _, cx| {
        s.show_panel(Some(Panel::Time), cx);
        s.show_time_spent(true, cx);
    })?;
    shots.rest()?;
    shots.take("12-time-spent")?;
    Ok(())
}

/// The left side as it stands after some use: run with `ZEPHIUM_LIFE`.
/// Agents that work: scenes have none that could.
fn working(shots: &mut Shots) -> anyhow::Result<()> {
    let steps = [
        ("Reproduce the crash", "Exporting a three hour file"),
        ("Check whether the desk lamp", "Reading the shop in Kraków"),
        ("Watch the price", "Comparing 4 shops"),
    ];
    shots.bench.update(|s, _, cx| {
        for task in &mut s.places.tasks.tasks {
            let step = steps.iter().find(|(name, _)| task.title.starts_with(name));
            if let Some((_, step)) = step {
                task.state = crate::shell::places::TaskState::Running;
                task.detail = (*step).into();
            }
        }
        cx.notify();
    })
}

pub(super) fn home(shots: &mut Shots) -> anyhow::Result<()> {
    working(shots)?;
    shots.take("01-today")?;
    for (name, step) in [("Pottery", "02-film"), ("Flat", "03-flat")] {
        shots.bench.update(|s, w, cx| {
            let rows = &s.store.state.places.active;
            let found = rows.iter().find(|row| row.title().starts_with(name));
            if let Some(id) = found.map(|row| row.id) {
                s.enter_workspace(id, w, cx);
            }
        })?;
        shots.rest()?;
        working(shots)?;
        shots.take(step)?;
    }
    shots.bench.update(|s, _, cx| {
        s.side.pretends = vec![(0, "news"), (2, "open"), (1, "open")];
        s.side.tells = vec![
            (
                0,
                "Ada Nowak: the proofs came back from the printer",
                "10:12",
            ),
            (2, "zephium/zephium: review asked for by Tom", "09:40"),
        ];
        cx.notify();
    })?;
    shots.take("04-told")?;
    shots.bench.update(|s, _, cx| {
        s.side.top = true;
        cx.notify();
    })?;
    shots.take("05-top")?;
    shots.bench.update(|s, w, cx| {
        s.side.top = false;
        let past = s.store.state.places.days.get(1).map(|day| day.workspace);
        if let Some(id) = past {
            s.enter_workspace(id, w, cx);
        }
    })?;
    shots.rest()?;
    shots.take("06-past-day")?;
    shots.bench.update(|s, _, cx| {
        s.side.list.scroll_to_bottom();
        cx.notify();
    })?;
    shots.take("07-end")?;
    shots.bench.update(|s, _, cx| s.show_bell(cx))?;
    shots.rest()?;
    shots.take("08-bell")
}

/// Every tool in the card before anything is in it, on the first day or, with
/// `ZEPHIUM_LIFE`, with what the person could keep.
pub(super) fn empties(shots: &mut Shots) -> anyhow::Result<()> {
    shots.bench.update(|s, _, cx| s.picture_browsers(cx))?;
    shots.take("00-home")?;
    for (step, panel) in [
        ("01-tasks", Panel::Tasks),
        ("02-notes", Panel::Notes),
        ("03-time", Panel::Time),
        ("04-bookmarks", Panel::Bookmarks),
        ("05-history", Panel::History),
        ("06-downloads", Panel::Downloads),
        ("07-extensions", Panel::Extensions),
    ] {
        shots.bench.update(|s, _, cx| s.bring(panel, cx))?;
        shots.rest()?;
        shots.take(step)?;
    }
    shots.bench.update(|s, _, cx| {
        s.turn_card_to(crate::shell::tools::Tool::Passwords, cx);
    })?;
    shots.rest()?;
    shots.take("08-passwords")
}

/// What the hand meets on the left side: a look into a pinned place and into
/// a subject, and a subject on its way into another workspace.
pub(super) fn looks(shots: &mut Shots) -> anyhow::Result<()> {
    use gpui::{point, MouseButton, Pixels, PlatformInput, Point};
    let hand = |shots: &mut Shots, event: PlatformInput| {
        let window = shots.bench.window;
        shots.bench.cx.update_window(window, |_, w, cx| {
            w.dispatch_event(event, cx);
        })
    };
    let moves = |to: Point<Pixels>, held: bool| {
        PlatformInput::MouseMove(gpui::MouseMoveEvent {
            position: to,
            pressed_button: held.then_some(MouseButton::Left),
            ..Default::default()
        })
    };
    shots.bench.update(|s, w, cx| {
        let rows = &s.store.state.places.active;
        let found = rows.iter().find(|row| row.title().starts_with("Flat"));
        if let Some(id) = found.map(|row| row.id) {
            s.enter_workspace(id, w, cx);
        }
        s.side.tells = vec![(2, "zephium/zephium: review asked for by Tom", "09:40")];
    })?;
    shots.rest()?;
    // Some of them were left alone for weeks.
    shots.bench.update(|s, _, cx| {
        let places = Arc::make_mut(&mut Arc::make_mut(&mut s.store.state).places);
        let mut visits = (*places.visits).clone();
        let old = ["Lamp", "Balcony", "Running", "A lighter"];
        for row in &mut places.active {
            if old.iter().any(|name| row.title().starts_with(name)) {
                row.opened_ms = Some(0);
                visits.remove(&row.id);
            }
        }
        places.visits = visits.into();
        cx.notify();
    })?;
    shots.rest()?;
    let subject = point(197., 323.).map(Pixels::from);
    let tile = point(230., 824.).map(Pixels::from);
    for (step, at) in [("01-subject", subject), ("02-pin", tile)] {
        hand(shots, moves(at, false))?;
        shots.rest()?;
        shots.take(step)?;
    }
    hand(shots, moves(subject, false))?;
    hand(
        shots,
        PlatformInput::MouseDown(gpui::MouseDownEvent {
            position: subject,
            button: MouseButton::Left,
            click_count: 1,
            ..Default::default()
        }),
    )?;
    for y in [340., 420., 540.] {
        hand(shots, moves(point(190., y).map(Pixels::from), true))?;
    }
    shots.rest()?;
    shots.take("03-carried")
}
