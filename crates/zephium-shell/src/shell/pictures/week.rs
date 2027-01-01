//! A workspace after a week of use, every thing of it done at its own hour:
//! kept searches, pages as they really look, two runs, notes and a table. Run
//! it with `ZEPHIUM_LIFE=week`, the kept searches of `search.rs`, and
//! `ZEPHIUM_WEEK`, a folder with what each page looks like.

use std::path::PathBuf;

use anyhow::Context as _;
use zephium_host::life::{clock, Left, Question};

use super::super::*;
use super::{life, search, Shots};
use crate::model::{Ask, Open, Title as _};

enum Does {
    Search(&'static str),
    /// Opens this from the search before it: a picture, an address, a title.
    Opens(&'static str, &'static str, &'static str),
    Page(&'static str, &'static str, &'static str),
    Asks(
        &'static str,
        &'static str,
        &'static [(&'static str, &'static str)],
    ),
    Writes(&'static str),
}
use Does::{Asks, Opens, Page, Search, Writes};

const TODO: &str = "# Ola moves to Kraków\n\nLectures begin on 22 February.\n\n\
    - [x] Accept the place\n\
    - [x] Ask what the faculty wants on a laptop\n\
    - [ ] See the room in Dębniki\n\
    - [ ] Desk, lamp, something for the coffee\n\
    - [ ] Student card, and the tram on it";
const LANDLORD: &str = "# Questions for the landlord\n\n\
    1. Who pays for the yearly boiler check?\n\
    2. Is the internet hers or the house's?\n\
    3. Can the bed go, if she brings her own?\n\n\
    He answers fastest before nine.";
const COSTS: &str = "# What it costs\n\n\
    | What | Price | From | Decided |\n\
    | --- | --- | --- | --- |\n\
    | MacBook Air 13 | 4,799 zł | Student price | Yes |\n\
    | Headphones | 1,649 zł | Anywhere | After Christmas |\n\
    | Desk | 599 zł | IKEA | Yes |\n\
    | Moka pot | 129 zł | The shop on the corner | |\n\
    | Two months' deposit | 3,600 zł | | If the room is right |\n";
const QUIET: &str = "Sony WH-1000XM6 is the one to take for a shared room: it folds, and it \
    keeps voices out better than the others. Soundcore Space One costs a third \
    of it, and its cushions leave room for thin glasses.";
const WEEKEND: &str = "Take the 7:12 on Friday and a room near Karmelicka. Both of you come to \
    1,276 zł for two nights, and the room in Dębniki is twelve minutes away by \
    tram.";

const NAME: &str = "Ola moves to Kraków";

/// Days before the last one, the hour and the minute.
type At = (i64, i64, i64);

const WEEK: &[(At, Does)] = &[
    ((8, 18, 5), Writes(TODO)),
    ((8, 18, 20), Search("best-laptop-for-students")),
    (
        (8, 18, 31),
        Opens(
            "air",
            "https://www.apple.com/shop/buy-mac/macbook-air",
            "Buy MacBook Air",
        ),
    ),
    (
        (7, 8, 40),
        Page(
            "uj",
            "https://en.uj.edu.pl/en_GB/start",
            "Jagiellonian University",
        ),
    ),
    ((7, 20, 10), Search("iphone-17-vs-16")),
    ((6, 19, 0), Search("krakow")),
    (
        (6, 19, 6),
        Opens(
            "wawel",
            "https://en.wikipedia.org/wiki/Krak%C3%B3w",
            "Kraków",
        ),
    ),
    (
        (5, 9, 30),
        Asks(
            "Headphones for a shared room, she wears glasses and wants to fold them",
            QUIET,
            &[
                (
                    "https://www.nytimes.com/wirecutter/reviews/best-noise-cancelling-headphones/",
                    "These Are the Best Headphones for Blocking Out Noise",
                ),
                (
                    "https://www.cnet.com/tech/mobile/best-noise-canceling-headphones/",
                    "Best Noise Cancelling Headphones of 2026, Tested",
                ),
                (
                    "https://en.wikipedia.org/wiki/Sony_WH-1000XM5",
                    "Sony WH-1000XM5",
                ),
            ],
        ),
    ),
    ((5, 9, 50), Search("sony-wh-1000xm5")),
    (
        (4, 16, 15),
        Page(
            "ikea",
            "https://www.ikea.com/us/en/cat/desks-computer-desks-20649/",
            "Desks & Computer Desks",
        ),
    ),
    ((4, 17, 0), Writes(LANDLORD)),
    ((3, 11, 0), Writes(COSTS)),
    ((2, 10, 20), Search("espresso")),
    (
        (2, 10, 31),
        Opens(
            "espresso",
            "https://en.wikipedia.org/wiki/Espresso_machine",
            "Espresso machine",
        ),
    ),
    ((2, 21, 0), Search("obsidian")),
    (
        (2, 21, 4),
        Opens("obsidian", "https://obsidian.md/", "Sharpen your thinking"),
    ),
    (
        (1, 18, 30),
        Asks(
            "A weekend in Kraków in January for two, to see the room, from Warsaw by train",
            WEEKEND,
            &[
                ("https://www.intercity.pl/en/", "Buy a ticket"),
                ("https://en.wikipedia.org/wiki/Krak%C3%B3w", "Kraków"),
            ],
        ),
    ),
    (
        (1, 18, 52),
        Page("trains", "https://www.intercity.pl/en/", "Buy a ticket"),
    ),
    (
        (1, 21, 15),
        Page(
            "notion",
            "https://www.ikea.com/us/en/rooms/home-office/",
            "Home Office Furniture, Storage & Accessories",
        ),
    ),
];

/// As the app keeps the top of a page.
fn look(name: &str) -> anyhow::Result<Vec<u8>> {
    let folder = PathBuf::from(std::env::var("ZEPHIUM_WEEK")?);
    let whole = image::open(folder.join(format!("{name}.png")))?;
    let top = whole.crop_imm(0, 0, whole.width(), whole.width() * 3 / 4);
    let small = top.thumbnail(480, 360).to_rgb8();
    let mut out = Vec::new();
    let jpeg = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 84);
    small.write_with_encoder(jpeg)?;
    Ok(out)
}

fn does(shots: &mut Shots, at: i64, does: &Does, last: &mut Option<CardId>) -> anyhow::Result<()> {
    let runtime = tokio::runtime::Handle::current();
    let product = shots.bench.product.clone();
    let product = product.ok_or_else(|| anyhow::anyhow!("no product"))?;
    let refused = |e| anyhow::anyhow!("{e:?}");
    match does {
        Search(name) => *last = Some(search::ask(shots.bench, name, None)?),
        Opens(name, url, title) | Page(name, url, title) => {
            // A question of its site lay over this one, and that isn't kept.
            if *name != "uj" {
                let seen = product.seen((*url).into(), at / 1000, look(name)?);
                runtime.block_on(seen).map_err(refused)?;
            }
            let from = match (does, *last) {
                (Opens(..), Some(search)) => Origin::Card(search),
                _ => Origin::Field,
            };
            let page = Open::Page {
                url: (*url).into(),
                title: (*title).into(),
            };
            shots.bench.opens(page, from)?;
        }
        Asks(words, says, pages) => {
            let scope = shots.bench.read(|s| s.store.scope().0);
            let pages = pages.iter().map(|(url, title)| {
                let (url, title) = (*url, *title);
                (url.to_owned(), title.to_owned())
            });
            let question = Question {
                words,
                left: Left::Answered,
                says,
                pages: pages.collect(),
            };
            runtime.block_on(product.asks(scope, question))?;
        }
        Writes(words) => {
            let many = shots.bench.read(|s| s.cards().len());
            shots.bench.update(|s, w, cx| {
                s.new_note((*words).to_owned());
                s.focus_canvas(w, cx);
            })?;
            shots.bench.settle(|_| true, |s| s.cards().len() > many)?;
        }
    }
    // What was open is put away before the next hour comes.
    shots.bench.update(|s, w, cx| {
        s.focus_canvas(w, cx);
        s.quiet(cx);
    })?;
    for _ in 0..40 {
        shots.rest()?;
        let (scope, here) = shots.bench.read(|s| s.store.scope());
        let kept = runtime.block_on(product.snapshot(scope)).map_err(refused)?;
        if kept.revision == here {
            return Ok(());
        }
    }
    anyhow::bail!("it is not kept")
}

pub(super) fn week(shots: &mut Shots) -> anyhow::Result<()> {
    // The interface counts from the day it is.
    let midnight = jiff::Zoned::now().start_of_day()?.timestamp();
    let midnight = midnight.as_millisecond();
    let end = midnight + (10 * 60 + 40) * 60_000;
    let at = |(ago, hour, minute): At| midnight - ago * 86_400_000 + (hour * 60 + minute) * 60_000;
    clock::set(at((8, 18, 0)));
    let make = Ask::Edit(Intent::CreateWorkspace(NAME.into()));
    shots
        .bench
        .update(|s, _, _| s.then(make, Shell::switched))?;
    shots.bench.settle(
        |_| true,
        |s| {
            let here = &s.store.state.canvas.workspace;
            here.name == NAME && s.waiting_edits.borrow().is_empty()
        },
    )?;
    let folder = PathBuf::from(std::env::var("ZEPHIUM_WEEK")?);
    for file in std::fs::read_dir(folder)?.flatten() {
        let name = file.file_name().to_string_lossy().into_owned();
        let site = name
            .strip_prefix("mark-")
            .and_then(|n| n.strip_suffix(".png"));
        let site = site.and_then(|host| crate::media::site(&format!("https://{host}/")));
        let Some(site) = site else { continue };
        let mark = crate::media::decode(&std::fs::read(file.path())?, 64);
        shots.bench.update(|s, _, cx| {
            if let Some(mark) = mark {
                let mut board = s.board.borrow_mut();
                board
                    .media
                    .set_site_icon(site, std::sync::Arc::new(mark), cx);
            }
        })?;
    }
    let mut last = None;
    for (when, what) in WEEK {
        clock::set(at(*when));
        does(shots, at(*when), what, &mut last)
            .with_context(|| format!("day {}, {}:{}", when.0, when.1, when.2))?;
    }
    // The evening before they were at the last of it.
    shots.bench.update(|s, _, cx| {
        let last = s.cards().last().map(|card| card.id);
        if let Some(near) = last.and_then(|id| s.view_at(crate::shell::canvas_id(id))) {
            s.canvas.update(cx, |c, cx| c.set_camera(near, cx));
        }
    })?;
    shots.rest()?;
    clock::set(end);
    // Something else was looked at since. What came and wasn't seen is where
    // one arrives, and the next time where one was.
    for to in ["01-there", "01-there-later"] {
        for name in ["Pottery", NAME] {
            shots.bench.update(|s, w, cx| {
                let rows = &s.store.state.places.active;
                let found = rows.iter().find(|row| row.title().starts_with(name));
                if let Some(id) = found.map(|row| row.id) {
                    s.enter_workspace(id, w, cx);
                }
            })?;
            shots.rest()?;
        }
        life::seen_pages(shots)?;
        shots.bench.update(|s, _, cx| s.quiet(cx))?;
        shots.rest()?;
        shots.take(to)?;
        shots.bench.update(|s, _, cx| {
            let page = s.rows.laid.rows.last().map(|row| row.rect);
            if let Some(page) = page {
                // Between two of them, as somebody leaves it.
                let at = page.origin + zephium_canvas::model::Point::new(300., -40.);
                let view = zephium_canvas::model::Camera::new(at, 1.);
                s.canvas.update(cx, |c, cx| c.set_camera(view, cx));
            }
        })?;
        shots.rest()?;
    }
    // From the first thing to the last, as somebody goes down it.
    let rows = shots.bench.read(|s| s.rows.laid.rows.len());
    println!("{rows} rows");
    for row in (0..rows).step_by(2) {
        shots.bench.update(|s, _, cx| {
            let Some(row) = s.rows.laid.rows.get(row) else {
                return;
            };
            let (at, free) = (row.rect.origin, s.area().free.size);
            let middle =
                at + zephium_canvas::model::Point::new(free.x / 2. - 32., free.y / 2. - 24.);
            let view = zephium_canvas::model::Camera::new(middle, 1.);
            s.canvas.update(cx, |c, cx| c.set_camera(view, cx));
        })?;
        life::seen_pages(shots)?;
        shots.rest()?;
        shots.take(&format!("02-row-{row:02}"))?;
    }
    // As far away as there are still words, a step before its covers.
    shots.bench.update(|s, _, cx| {
        let Some(all) = s.all_of_it() else { return };
        let middle = all.center();
        let view = zephium_canvas::model::Camera::new(middle, s.least_read() * 1.02);
        s.canvas.update(cx, |c, cx| c.set_camera(view, cx));
    })?;
    shots.rest()?;
    shots.take("03-before-all")?;
    shots.bench.update(|s, _, cx| s.show_all(cx))?;
    shots.rest()?;
    shots.take("03-all")?;
    // What it has come to, at its head.
    shots.bench.update(|s, _, cx| {
        s.leave_covers(None, cx);
        s.work.unfolds += 1;
        cx.notify();
    })?;
    shots.rest()?;
    shots.take("03-so-far")?;
    // And after the app was closed: nothing is left of what was only seen.
    for name in ["Pottery", NAME] {
        shots.bench.update(|s, w, cx| {
            s.found = Default::default();
            s.rows.seen.clear();
            let rows = &s.store.state.places.active;
            let found = rows.iter().find(|row| row.title().starts_with(name));
            if let Some(id) = found.map(|row| row.id) {
                s.enter_workspace(id, w, cx);
            }
        })?;
        shots.rest()?;
    }
    life::seen_pages(shots)?;
    shots.bench.update(|s, _, cx| {
        s.quiet(cx);
        s.show_all(cx)
    })?;
    shots.rest()?;
    shots.take("04-again-all")?;
    for row in [1, 3, 5] {
        shots.bench.update(|s, _, cx| {
            s.close_covers(true, cx);
            let Some(row) = s.rows.laid.rows.get(row) else {
                return;
            };
            let (at, free) = (row.rect.origin, s.area().free.size);
            let middle =
                at + zephium_canvas::model::Point::new(free.x / 2. - 32., free.y / 2. - 24.);
            let view = zephium_canvas::model::Camera::new(middle, 1.);
            s.canvas.update(cx, |c, cx| c.set_camera(view, cx));
        })?;
        life::seen_pages(shots)?;
        shots.rest()?;
        shots.take(&format!("05-again-{row:02}"))?;
    }
    Ok(())
}
