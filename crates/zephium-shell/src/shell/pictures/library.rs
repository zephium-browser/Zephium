//! What somebody kept, saw and fetched, in the card and whole. The pages are
//! made up of `ZEPHIUM_PAGES`: `<name>.png` as a page was seen, `o-<name>.png`
//! as it shows itself and `f-<name>.png` as its icon.

use super::*;
use crate::shell::downloads::{Downloading, Got};
use crate::shell::places::{listed::Of, Panel};
use crate::shell::tools::Tool;
use std::sync::Arc;
use zephium_core::ports::store::ImportedVisit;
use zephium_host::bookmarks::BookmarkAsk;
use zephium_host::contract::Ask as Wish;

fn page_dir() -> PathBuf {
    PathBuf::from(std::env::var("ZEPHIUM_PAGES").unwrap_or_default())
}

pub(super) const PAGES: &[(&str, &str, &str)] = &[
    (
        "lisbon",
        "https://en.wikivoyage.org/wiki/Lisbon",
        "Lisbon – Travel guide at Wikivoyage",
    ),
    (
        "belem",
        "https://en.wikipedia.org/wiki/Bel%C3%A9m_Tower",
        "Belém Tower",
    ),
    (
        "gulbenkian",
        "https://gulbenkian.pt/museu/en/",
        "Calouste Gulbenkian Museum",
    ),
    (
        "rtings",
        "https://www.rtings.com/headphones",
        "Headphones, measured",
    ),
    (
        "noise",
        "https://en.wikipedia.org/wiki/Noise-cancelling_headphones",
        "Noise-cancelling headphones",
    ),
    (
        "airpods",
        "https://www.apple.com/airpods-max/",
        "AirPods Max",
    ),
    (
        "sennheiser",
        "https://us.sennheiser-hearing.com/products/momentum-4",
        "Sennheiser MOMENTUM 4 Wireless",
    ),
    (
        "verge",
        "https://www.theverge.com/headphones",
        "The best headphones to buy right now",
    ),
    (
        "rustbook",
        "https://doc.rust-lang.org/book/",
        "The Rust Programming Language",
    ),
    (
        "tokio",
        "https://tokio.rs/tokio/tutorial",
        "Tutorial | Tokio",
    ),
    (
        "rustlings",
        "https://github.com/rust-lang/rustlings",
        "rust-lang/rustlings",
    ),
    ("linear", "https://linear.app/", "Linear"),
    (
        "teenage",
        "https://teenage.engineering/",
        "teenage engineering",
    ),
    ("stripe", "https://stripe.com/", "Stripe"),
    (
        "figma",
        "https://www.figma.com/",
        "Figma: The collaborative canvas",
    ),
    (
        "sourdough",
        "https://www.kingarthurbaking.com/recipes/rustic-sourdough",
        "Rustic Sourdough Bread",
    ),
    (
        "nyt",
        "https://cooking.nytimes.com/recipes/miso-ramen",
        "Easy Miso Ramen",
    ),
    (
        "carbonara",
        "https://www.bbcgoodfood.com/recipes/carbonara",
        "Ultimate spaghetti carbonara",
    ),
    (
        "hopper",
        "https://en.wikipedia.org/wiki/Nighthawks_(Hopper)",
        "Nighthawks",
    ),
    ("nasa", "https://www.nasa.gov/", "NASA"),
    (
        "moma",
        "https://www.moma.org/collection/",
        "The Collection | MoMA",
    ),
    (
        "tate",
        "https://www.tate.org.uk/visit/tate-britain",
        "Tate Britain",
    ),
    ("dezeen", "https://www.dezeen.com/", "Dezeen"),
    ("fonts", "https://fonts.google.com/", "Google Fonts"),
    (
        "mdn",
        "https://developer.mozilla.org/en-US/docs/Web/CSS/CSS_grid_layout",
        "CSS grid layout",
    ),
    ("obsidian", "https://obsidian.md/", "Obsidian"),
    ("ikea", "https://www.ikea.com/chairs/", "Chairs"),
    (
        "whiplash",
        "https://en.wikipedia.org/wiki/Whiplash_(2014_film)",
        "Whiplash",
    ),
];

fn page(name: &str) -> (&'static str, &'static str) {
    let found = PAGES.iter().find(|page| page.0 == name);
    found.map_or(("", ""), |page| (page.1, page.2))
}

fn ask(shots: &mut Shots, ask: BookmarkAsk) -> anyhow::Result<Option<i64>> {
    let done = std::rc::Rc::new(std::cell::Cell::new(false));
    let told = done.clone();
    shots.bench.update(|s, _, cx| {
        s.browse_then(
            Wish::Bookmarks(ask),
            move |_, result, _| {
                assert!(result.is_ok(), "a bookmark is kept");
                told.set(true);
            },
            cx,
        )
    })?;
    for _ in 0..400 {
        shots.bench.cx.run_until_parked();
        if done.get() {
            break;
        }
        std::thread::sleep(Duration::from_secs(1) / 500);
    }
    anyhow::ensure!(done.get(), "it was never kept");
    Ok(shots.bench.read(|s| {
        let view = s.everyday.view.as_ref()?;
        view.bookmarks.value.added
    }))
}

fn keep(shots: &mut Shots, name: &str, parent: Option<i64>, why: &str) -> anyhow::Result<i64> {
    let (url, title) = page(name);
    let add = BookmarkAsk::Add {
        parent,
        title: title.into(),
        url: url.into(),
    };
    let id = ask(shots, add)?.ok_or_else(|| anyhow::anyhow!("nothing was added"))?;
    if !why.is_empty() {
        let why = why.to_owned();
        ask(shots, BookmarkAsk::Why { id, why })?;
    }
    let own = std::fs::read(page_dir().join(format!("o-{name}.png")));
    if let Some(picture) = own.ok().and_then(|bytes| small(&bytes)) {
        let url = url.to_owned();
        let picture = Some(picture);
        ask(shots, BookmarkAsk::Pictured { url, picture })?;
    }
    Ok(id)
}

fn small(bytes: &[u8]) -> Option<Vec<u8>> {
    let image = image::load_from_memory(bytes).ok()?.thumbnail(480, 360);
    let mut out = std::io::Cursor::new(Vec::new());
    let jpeg = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 82);
    image.to_rgb8().write_with_encoder(jpeg).ok()?;
    Some(out.into_inner())
}

/// Past the first start, which a profile of its own begins with.
pub(super) fn ready(shots: &mut Shots) -> anyhow::Result<()> {
    shots.bench.update(|s, _, cx| {
        use zephium_core::preferences::{Preference::FirstStart, PreferenceValue::Text};
        s.quiet(cx);
        s.set(FirstStart, Text("done".into()), cx);
        s.skip_start();
    })
}

/// A person's collections, pages, days and searches.
pub(super) fn life(shots: &mut Shots) -> anyhow::Result<()> {
    field::pages(shots)?;
    tools::page(shots)?;
    ready(shots)?;
    let collections: &[(&str, &[(&str, &str)])] = &[
        (
            "Cooking",
            &[("sourdough", ""), ("carbonara", "Without cream")],
        ),
        (
            "Good interfaces",
            &[
                ("linear", ""),
                ("figma", ""),
                ("stripe", "The prices page, for ours"),
                ("teenage", "How they show one thing at a time"),
            ],
        ),
        (
            "Rust",
            &[("rustlings", ""), ("tokio", ""), ("rustbook", "")],
        ),
        (
            "New headphones",
            &[
                ("airpods", ""),
                ("noise", "How the cancelling works"),
                ("rtings", "The only ones who measure"),
            ],
        ),
        ("Paintings", &[("hopper", ""), ("moma", "")]),
        ("A chair for the desk", &[("ikea", ""), ("dezeen", "")]),
        ("Films", &[("whiplash", "")]),
        (
            "Lisbon in spring",
            &[
                ("lisbon", "Where to stay, by quarter"),
                ("gulbenkian", "Free after two on Sundays"),
                ("belem", "Tickets at eight, when they open"),
            ],
        ),
    ];
    for (name, pages) in collections {
        let title = (*name).to_owned();
        let folder = ask(
            shots,
            BookmarkAsk::NewFolder {
                parent: None,
                title,
            },
        )?;
        for (page, why) in *pages {
            keep(shots, page, folder, why)?;
        }
    }
    for page in ["nyt", "verge"] {
        let id = keep(shots, page, None, "")?;
        ask(shots, BookmarkAsk::Later { id, later: true })?;
    }
    keep(shots, "nasa", None, "")?;
    let gone = keep(shots, "tate", None, "")?;
    let checked = BookmarkAsk::Checked {
        pages: vec![(gone, false)],
        so_far: None,
    };
    ask(shots, checked)?;

    let now = jiff::Zoned::now();
    let day = now.start_of_day()?.timestamp().as_second();
    // The day of the pictures began long enough ago.
    let at = |days: i64, time: &str| {
        let (hour, minute) = time.split_once(':').expect("a time");
        let minutes = hour.parse::<i64>().unwrap() * 60 + minute.parse::<i64>().unwrap();
        day - days * 86_400 + minutes * 60
    };
    let plane = Some("quiet headphones for a plane");
    let tickets = Some("tickets belém tower");
    let ramen = Some("miso ramen without a broth");
    let monday = "The tower is closed on Monday and on the first of May. Tickets are sold at the \
                  door from eight in the morning.";
    let open = "Open every day but Monday, free after two on Sundays. The garden is open late.";
    let visits = [
        ("rtings", 1, "20:20", plane, ""),
        ("noise", 1, "20:26", plane, ""),
        ("airpods", 1, "20:31", plane, ""),
        ("sennheiser", 1, "20:34", plane, ""),
        ("verge", 1, "20:40", plane, ""),
        ("rtings", 1, "20:52", plane, ""),
        ("linear", 1, "19:05", None, ""),
        ("belem", 1, "18:48", tickets, monday),
        ("lisbon", 1, "18:55", tickets, ""),
        ("rustbook", 1, "17:31", None, ""),
        ("linear", 1, "11:05", None, ""),
        ("linear", 1, "09:15", None, ""),
        ("nasa", 1, "09:12", None, ""),
        ("nyt", 2, "19:40", ramen, ""),
        ("fonts", 2, "16:22", None, ""),
        ("stripe", 2, "16:02", None, ""),
        ("moma", 2, "15:10", None, ""),
        ("dezeen", 2, "14:36", None, ""),
        ("gulbenkian", 4, "12:10", tickets, open),
        (
            "tate",
            9,
            "12:00",
            None,
            "Late opening on the first Monday of the month.",
        ),
        ("mdn", 9, "11:00", None, ""),
        ("obsidian", 12, "10:00", None, ""),
    ];
    let seen = visits.map(|(name, days, time, search, words)| {
        let (url, title) = page(name);
        let visit = ImportedVisit {
            url: url.into(),
            title: title.into(),
            visited_at: at(days, time),
        };
        (visit, search.map(str::to_owned), words.to_owned())
    });
    shots
        .bench
        .update(|s, _, _| s.store.link.seed_visits(seen.to_vec()))?;
    seen_before(shots)
}

/// Every page with its icon and its picture, as if each was seen once.
fn seen_before(shots: &mut Shots) -> anyhow::Result<()> {
    shots.bench.update(|s, _, cx| {
        for (name, url, _) in PAGES {
            let icon = std::fs::read(page_dir().join(format!("f-{name}.png")));
            let icon = icon.ok().and_then(|bytes| media::decode(&bytes, 64));
            if let (Some(icon), Some(site)) = (icon, media::site(url)) {
                let mut board = s.board.borrow_mut();
                board.media.set_site_icon(site, Arc::new(icon), cx);
            }
        }
    })?;
    // As each was seen, for the days that show no picture of their own.
    let tasks = shots.bench.read(|s| {
        let kept = PAGES.iter().map(|(name, url, _)| {
            let file = page_dir().join(format!("{name}.png"));
            let read = move || media::pixels(&std::fs::read(file).ok()?, 960);
            tokio::spawn(s.store.link.keep_page_picture((*url).into(), read))
        });
        kept.collect::<Vec<_>>()
    });
    tokio::runtime::Handle::current().block_on(async {
        for task in tasks {
            let _ = task.await;
        }
    });
    Ok(())
}

fn beside(shots: &mut Shots, tool: Tool) -> anyhow::Result<()> {
    shots.bench.update(|s, _, cx| {
        s.show_panel(None, cx);
        s.tools.pins = vec![tool];
        s.turn_card_to(tool, cx);
    })
}

fn write(shots: &mut Shots, words: &str) -> anyhow::Result<()> {
    shots
        .bench
        .update(|s, w, cx| s.write_in_place(words, w, cx))
}

fn wants(step: &str) -> bool {
    let wanted = std::env::var("ZEPHIUM_DRAWN").unwrap_or_default();
    step.contains(&wanted)
}

pub(super) fn history(shots: &mut Shots) -> anyhow::Result<()> {
    life(shots)?;
    let ids: Vec<_> = shots
        .bench
        .read(|s| s.cards().iter().skip(3).map(|c| c.id).collect());
    shots.bench.update(|s, w, cx| s.remove(ids, w, cx))?;
    shots.rest()?;
    beside(shots, Tool::History)?;
    shots.take("1-list")?;
    shots.point(gpui::point(200., 480.).map(gpui::Pixels::from))?;
    shots.take("2-hover")?;
    if !wants("more") {
        return Ok(());
    }
    shots.bench.update(|s, _, cx| {
        s.pretend_filter("", true);
        cx.notify();
    })?;
    shots.take("3-month")?;
    shots.bench.update(|s, _, cx| {
        s.pretend_filter("", false);
        cx.notify();
    })?;
    write(shots, "monday")?;
    shots.take("4-words")?;
    write(shots, "on sundays")?;
    shots.take("4-text")?;
    write(shots, "nothing like it")?;
    shots.take("5-none")?;
    write(shots, "")?;
    shots
        .bench
        .update(|s, _, cx| s.show_panel(Some(Panel::History), cx))?;
    shots.take("6-whole")?;
    write(shots, "tower")?;
    shots.take("7-whole-words")?;
    write(shots, "")?;
    shots
        .bench
        .update(|s, _, cx| s.list_plainly(Of::History, cx))?;
    shots.take("8-whole-list")
}

/// Two years of pages, to the last of them: no frame may take long.
pub(super) fn long(shots: &mut Shots) -> anyhow::Result<()> {
    ready(shots)?;
    let now = jiff::Timestamp::now().as_second();
    let visits = (0..12_000_i64).map(|n| {
        let (_, url, title) = PAGES[n as usize % PAGES.len()];
        let visit = ImportedVisit {
            url: format!("{url}?{n}"),
            title: format!("{title} {n}"),
            visited_at: now - n * 5_000,
        };
        (
            visit,
            (n % 9 < 3).then(|| format!("words {}", n / 9)),
            String::new(),
        )
    });
    let visits = visits.collect();
    shots
        .bench
        .update(|s, _, _| s.store.link.seed_visits(visits))?;
    beside(shots, Tool::History)?;
    shots.rest()?;
    let mut slowest = Duration::ZERO;
    let began = std::time::Instant::now();
    loop {
        let (more, rows) = shots.bench.update(|s, _, cx| {
            let rows = s.run_to_end(cx);
            let view = s.everyday.view.as_ref();
            (view.is_none_or(|v| v.history.value.more), rows)
        })?;
        let b = &mut *shots.bench;
        b.cx.run_until_parked();
        b.cx.update_window(b.window, |_, w, cx| {
            w.simulate_next_frame(cx);
            let began = std::time::Instant::now();
            w.draw(cx).clear(cx);
            slowest = slowest.max(began.elapsed());
        })?;
        if !more && rows > 100 {
            let took = began.elapsed();
            println!("{rows} rows in {took:?}, slowest frame {slowest:?}");
            break;
        }
        anyhow::ensure!(
            began.elapsed() < Duration::from_secs(90),
            "it never ended, at {rows}"
        );
        std::thread::yield_now();
    }
    let (rows, took) = shots.bench.update(|s, _, _| s.time_lines())?;
    println!("{rows} lines made again in {took:?}");
    shots.take("end")?;
    // The same as pictures, with all of it read.
    shots
        .bench
        .update(|s, _, cx| s.show_panel(Some(Panel::History), cx))?;
    shots.rest()?;
    let mut slowest = Duration::ZERO;
    for _ in 0..20 {
        shots.bench.update(|s, _, cx| s.run_to_end(cx))?;
        let b = &mut *shots.bench;
        b.cx.run_until_parked();
        b.cx.update_window(b.window, |_, w, cx| {
            w.simulate_next_frame(cx);
            let began = std::time::Instant::now();
            w.draw(cx).clear(cx);
            slowest = slowest.max(began.elapsed());
        })?;
    }
    println!("as pictures: slowest frame {slowest:?}");
    shots.take("end-whole")
}

/// What moves: from one tool to another, into a collection and back, a month
/// that opens, and the card itself.
pub(super) fn moves(shots: &mut Shots) -> anyhow::Result<()> {
    life(shots)?;
    beside(shots, Tool::Bookmarks)?;
    shots.rest()?;
    let folder = shots.bench.read(|s| {
        s.kept_pages()
            .iter()
            .find(|n| n.url.is_none())
            .map(|n| n.id)
    });
    let collection = shots.bench.read(|s| {
        let view = s.everyday.view.as_ref()?;
        view.bookmarks.value.collections.first().map(|n| n.id)
    });
    if let Some(id) = folder.or(collection) {
        shots
            .bench
            .update(|s, w, cx| s.open_collection(id, w, cx))?;
        shots.film("1-into", 6)?;
        shots.rest()?;
        shots.bench.update(|s, w, cx| s.leave_collection(w, cx))?;
        shots.film("2-back", 6)?;
        shots.rest()?;
    }
    shots
        .bench
        .update(|s, _, cx| s.turn_card_to(Tool::History, cx))?;
    shots.film("3-tool", 8)?;
    shots.rest()?;
    shots.bench.update(|s, _, cx| {
        s.pretend_filter("", true);
        cx.notify();
    })?;
    shots.film("4-month", 10)
}

pub(super) fn downloads(shots: &mut Shots) -> anyhow::Result<()> {
    life(shots)?;
    beside(shots, Tool::Downloads)?;
    shots.take("0-nothing")?;
    let day = 86_400;
    let broke = Got::Failed("The connection was lost".into());
    let rows = [
        (
            "9",
            "Opening night, uncut.mov",
            "drive.google.com",
            504_000_000,
            Got::Coming,
            0,
        ),
        ("8", "setup.dmg", "github.com", 42_000_000, Got::Held, 0),
        (
            "a",
            "Printing course, part 2.zip",
            "archive.org",
            812_000_000,
            Got::PausedRestart,
            0,
        ),
        (
            "b",
            "Statement.pdf",
            "mail.google.com",
            3_000_000,
            Got::NeedsLink,
            0,
        ),
        (
            "7",
            "Proofs, second round.pdf",
            "mail.google.com",
            4_200_000,
            Got::Done,
            0,
        ),
        (
            "6",
            "Map of the quarters.jpg",
            "en.wikivoyage.org",
            2_800_000,
            Got::Done,
            0,
        ),
        (
            "5",
            "Fonts for the cards.zip",
            "fonts.google.com",
            9_800_000,
            broke,
            0,
        ),
        (
            "4",
            "Print costs.xlsx",
            "mail.google.com",
            38_000,
            Got::Done,
            day,
        ),
        (
            "3",
            "Invoice 2026-114.pdf",
            "stripe.com",
            112_000,
            Got::Done,
            day,
        ),
        (
            "2",
            "Poster draft.png",
            "www.figma.com",
            6_100_000,
            Got::Done,
            3 * day,
        ),
        (
            "1",
            "Voice of Mara.m4a",
            "mail.google.com",
            8_000_000,
            Got::Stopped,
            9 * day,
        ),
    ];
    let now = jiff::Timestamp::now().as_second();
    let rows = rows.map(|(id, name, site, total, got, ago)| Downloading {
        id: id.into(),
        name: name.into(),
        site: site.into(),
        received: total * 31 / 50,
        total: Some(total),
        got,
        insecure: false,
        at: now - ago - 60,
    });
    shots.bench.update(|s, _, cx| {
        s.set_downloads(rows.to_vec(), cx);
        for (id, name) in [("6", "lisbon"), ("2", "teenage")] {
            let file = std::fs::read(page_dir().join(format!("{name}.png")));
            let file = file.ok().and_then(|b| media::pixels(&b, 560));
            if let Some(file) = file {
                let (wide, high) = file.dimensions();
                let high = high.min(wide * 5 / 8);
                let top = image::imageops::crop_imm(&file, 0, 0, wide, high);
                s.pretend_face(id, media::render(top.to_image()), false);
            }
        }
        cx.notify();
    })?;
    shots.take("1-list")?;
    shots.point(gpui::point(200., 400.).map(gpui::Pixels::from))?;
    shots.take("2-hover")?;
    write(shots, "pdf")?;
    shots.take("3-found")?;
    write(shots, "")?;
    shots
        .bench
        .update(|s, _, cx| s.show_panel(Some(Panel::Downloads), cx))?;
    shots.take("4-whole")?;
    shots
        .bench
        .update(|s, _, cx| s.list_plainly(Of::Downloads, cx))?;
    shots.take("5-whole-list")
}

pub(super) fn passwords(shots: &mut Shots) -> anyhow::Result<()> {
    use zephium_core::sign_in::SignInSite;
    use zephium_host::passwords::{Lock, Login, Passwords};
    life(shots)?;
    let show = |shots: &mut Shots, step: &str, lock: Lock, some: &[(&str, &str)]| {
        let logins = some.iter().enumerate().map(|(n, (site, name))| Login {
            variant: None,
            id: n as u64 + 1,
            site: SignInSite::parse(site).unwrap(),
            name: (*name).into(),
            used: 0,
        });
        let logins: Vec<_> = logins.collect();
        let passwords = Arc::new(Passwords {
            lock,
            logins: logins.into(),
            ..Default::default()
        });
        shots.bench.update(|s, _, cx| {
            let mut view = (*s.store.link.latest()).clone();
            view.passwords = Arc::new(zephium_host::owner::State {
                revision: 1,
                value: passwords,
                error: None,
            });
            s.everyday.view = Some(Arc::new(view));
            cx.notify();
        })?;
        shots.take(step)
    };
    beside(shots, Tool::Passwords)?;
    let some = [
        ("https://www.apple.com", "maya@example.org"),
        ("https://cooking.nytimes.com", "maya@example.org"),
        ("https://www.figma.com", "maya@example.org"),
        ("https://github.com", "maya-ramos"),
        ("https://linear.app", "maya@example.org"),
        ("https://www.rtings.com", ""),
        ("https://stripe.com", "books@example.org"),
        ("https://stripe.com", "maya@example.org"),
    ];
    show(shots, "0-closed", Lock::Lost, &[])?;
    show(shots, "1-none", Lock::Open, &[])?;
    show(shots, "2-list", Lock::Open, &some)?;
    shots.point(gpui::point(200., 300.).map(gpui::Pixels::from))?;
    shots.take("3-hover")?;
    shots.bench.update(|s, _, cx| s.unfold_password(4, cx))?;
    shots.take("4-open")
}

const BACK: [&str; 3] = ["belem", "sourdough", "gulbenkian"];

/// Bookmarks at the end of the first week, before anything was kept.
pub(super) fn week(shots: &mut Shots) -> anyhow::Result<()> {
    ready(shots)?;
    // They still lie in their day, so their pictures are kept.
    shots.bench.update(|s, _, _| {
        for name in BACK {
            let (url, title) = page(name);
            s.enqueue(crate::model::Ask::Edit(crate::model::Intent::Open {
                content: crate::model::Open::Page {
                    url: url.into(),
                    title: title.into(),
                },
                origin: crate::model::Origin::Field,
            }));
        }
    })?;
    shots.rest()?;
    seen_before(shots)?;
    shots.bench.update(|s, _, _| {
        let back = BACK.map(|name| {
            let (url, title) = page(name);
            zephium_host::history::CameBack {
                url: url.into(),
                title: title.into(),
                days: 3,
            }
        });
        s.everyday.pretends_back = back.into();
    })?;
    beside(shots, Tool::Bookmarks)?;
    shots.take("1-side")?;
    shots
        .bench
        .update(|s, _, cx| s.show_panel(Some(Panel::Bookmarks), cx))?;
    shots.take("2-whole")
}

pub(super) fn bookmarks(shots: &mut Shots) -> anyhow::Result<()> {
    life(shots)?;
    beside(shots, Tool::Bookmarks)?;
    shots.take("1-front")?;
    shots
        .bench
        .update(|s, _, cx| s.show_panel(Some(Panel::Bookmarks), cx))?;
    shots.rest()?;
    shots.take("0-whole")?;
    beside(shots, Tool::Bookmarks)?;
    shots.rest()?;
    shots.point(gpui::point(200., 480.).map(gpui::Pixels::from))?;
    shots.take("2-hover")?;
    if !wants("more") {
        return Ok(());
    }
    shots.bench.update(|s, _, cx| s.keep_page(cx))?;
    shots.take("3-kept")?;
    write(shots, "tower")?;
    shots.take("4-found")?;
    write(shots, "")?;
    shots.bench.update(|s, w, cx| {
        let view = s.everyday.view.as_ref().map(|v| v.bookmarks.value.clone());
        let id = view.and_then(|v| v.collections.last().map(|n| n.id));
        if let Some(id) = id {
            s.open_collection(id, w, cx);
        }
    })?;
    shots.take("5-collection")?;
    shots
        .bench
        .update(|s, _, cx| s.show_panel(Some(Panel::Bookmarks), cx))?;
    shots.take("6-whole-collection")?;
    shots.bench.update(|s, w, cx| s.leave_collection(w, cx))?;
    shots.take("7-whole")
}
