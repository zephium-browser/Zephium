//! The field, from closed to every state it has.

use zephium_ui::tokens::{radius, space};

use super::*;
use crate::model::{Ask, Intent, Open, Origin};
use zephium_core::work::model::{WorkModelProvider as Maker, WorkModelReasoning as Level};
use zephium_host::settings::account::Model;

/// Pages a person could have open: their address, title and a picture of
/// them, looked for in the directory `ZEPHIUM_PAGES` names.
const PAGES: [(&str, &str, &str); 5] = [
    (
        "https://doc.rust-lang.org/book/",
        "The Rust Programming Language",
        "rust",
    ),
    ("https://www.apple.com/iphone/", "iPhone", "apple"),
    (
        "https://en.wikipedia.org/wiki/Whiplash_(2014_film)",
        "Whiplash (2014 film)",
        "wiki-whiplash",
    ),
    (
        "https://github.com/rust-lang/rustlings",
        "rust-lang/rustlings",
        "rustlings",
    ),
    ("https://en.wikipedia.org/wiki/Warsaw", "Warsaw", "warsaw"),
];

pub(super) fn models() -> Vec<Model> {
    use Level::*;
    let all = || vec![Low, Medium, High, XHigh, Max];
    let model = |id: &str, name: &str, maker, about: &str, plan: &str, recommended, levels| Model {
        id: format!("zephium/{id}"),
        name: name.into(),
        maker,
        about: Some(about.into()),
        plan: Some(plan.to_owned()).filter(|p| !p.is_empty()),
        recommended,
        levels,
    };
    vec![
        model(
            "luna",
            "GPT-6 Luna",
            Maker::OpenAi,
            "Fast and light",
            "",
            true,
            all(),
        ),
        model(
            "sol",
            "GPT-6.1 Sol",
            Maker::OpenAi,
            "Strong at long work",
            "",
            true,
            all(),
        ),
        model(
            "astra",
            "GPT-6 Astra",
            Maker::OpenAi,
            "The most capable",
            "max",
            false,
            all(),
        ),
        model(
            "sonnet",
            "Claude Sonnet 5.5",
            Maker::Anthropic,
            "Balanced for everyday work",
            "",
            true,
            all(),
        ),
        model(
            "opus",
            "Claude Opus 5.5",
            Maker::Anthropic,
            "Careful with hard problems",
            "",
            false,
            all(),
        ),
        model(
            "fable",
            "Claude Fable 5.1",
            Maker::Anthropic,
            "The most capable",
            "max",
            true,
            all(),
        ),
        model(
            "haiku",
            "Claude Haiku 5.5",
            Maker::Anthropic,
            "Quick answers",
            "",
            false,
            all(),
        ),
        model(
            "flash",
            "Gemini 3.8 Flash",
            Maker::Google,
            "Fast, reads long pages",
            "",
            true,
            vec![Low, Medium, High],
        ),
        model(
            "grok",
            "Grok 4.7",
            Maker::XAi,
            "Quick with the news",
            "",
            false,
            vec![Low, Medium, High, XHigh],
        ),
        model(
            "mistral",
            "Mistral Medium",
            Maker::Mistral,
            "Good in European languages",
            "",
            false,
            vec![],
        ),
        model(
            "deepseek",
            "DeepSeek V4 Pro",
            Maker::DeepSeek,
            "Strong at code",
            "",
            false,
            vec![Low, High],
        ),
    ]
}

pub(super) fn pages(shots: &mut Shots) -> anyhow::Result<()> {
    shots
        .bench
        .update(|s, _, cx| s.set_travel(Duration::ZERO, cx))?;
    for (n, (url, title, _)) in PAGES.iter().enumerate() {
        shots.bench.update(|s, _, _| {
            s.then(
                Ask::Edit(Intent::Open {
                    content: Open::Page {
                        url: (*url).into(),
                        title: (*title).into(),
                    },
                    origin: Origin::Field,
                }),
                |s, done, _, _| {
                    if let Some(id) = done.and_then(|d| d.card) {
                        s.touch(id);
                    }
                },
            );
        })?;
        shots.bench.settle(
            |_| true,
            |s| s.cards().len() == n + 1 && s.waiting_edits.borrow().is_empty(),
        )?;
    }
    let dir = PathBuf::from(std::env::var("ZEPHIUM_PAGES").unwrap_or_default());
    shots.bench.update(|s, _, cx| {
        let mut cards = Vec::new();
        for card in s.cards() {
            let url = s.store.address(card.id).map(str::to_owned);
            let page = PAGES.iter().find(|p| Some(p.0) == url.as_deref());
            if let Some(bytes) = page
                .and_then(|p| std::fs::read(dir.join(format!("{}.png", p.2))).ok())
                .and_then(|b| media::decode(&b, 640))
            {
                cards.push((card.id, bytes));
            }
        }
        for (id, picture) in cards {
            s.board
                .borrow_mut()
                .media
                .set_picture(id, picture.into(), cx);
        }
        s.field.models.know(Some(models()));
    })?;
    Ok(())
}

const LONG: &str = "how do I move a whole house of furniture from Warsaw to Lisbon in January without paying for storage twice, and what has to be declared";

/// What the service could offer.
fn offers(left: &str) -> Option<zephium_search::Offers> {
    let told = format!(
        r#"{{"credit_units":"1000","credits_remaining":"{left}","sources":[
        {{"id":"products","parts":["product"],"units":"15000"}},
        {{"id":"companies","parts":["organization"],"units":"7000"}},
        {{"id":"papers","parts":["paper"],"units":"1000"}},
        {{"id":"media","parts":["image","video","news","discussion"],"units":"30000"}}]}}"#
    );
    zephium_search::Offers::read(told.as_bytes()).ok()
}

/// Opens it anew, with what the service offers.
fn open(shots: &mut Shots, left: &str) -> anyhow::Result<()> {
    shots.bench.update(|s, w, cx| {
        s.field.close(w, cx);
        s.new_field(w, cx);
    })?;
    // The pointer lies on none of it.
    shots.point(gpui::Point::default())?;
    shots.rest()?;
    let offers = offers(left);
    shots.bench.update(|s, _, cx| {
        s.field.offers = offers;
        gpui::App::notify(cx, s.window_layer.entity_id());
    })
}

/// Presses the left or the right thing on the piece.
fn press(shots: &mut Shots, right: bool) -> anyhow::Result<()> {
    shots.rest()?;
    let at = shots.bench.read(|s| s.field_bounds);
    // In a narrow window it only keeps clear of the line's corners.
    let corners = radius::window() + radius::field_turn();
    let first = ((at.size.width - size::field_piece().0) / 2.).max(corners);
    // On the first from the left; at the right on the one before the last.
    let aside = first + space::s8() + size::control_m() * 1.5;
    let y = at.bottom() - size::field_piece().1 / 2.;
    let x = if right {
        at.right() - aside
    } else {
        at.left() + aside
    };
    super::bar::click(shots, gpui::point(x, y))
}

pub(super) fn scenes(shots: &mut Shots) -> anyhow::Result<()> {
    use crate::shell::Preference as P;
    use zephium_core::preferences::PreferenceValue as V;
    use zephium_search::Extra;
    shots.bench.update(|s, w, cx| {
        s.draw_searches(true);
        s.quiet(cx);
        s.new_field(w, cx);
    })?;
    shots.take("00-first-use")?;
    shots.bench.update(|s, w, cx| s.field.close(w, cx))?;
    pages(shots)?;
    shots.bench.update(|s, w, cx| {
        s.go_back(w, cx);
        s.quiet(cx);
        s.show_all(cx);
    })?;
    shots.take("01-closed")?;
    open(shots, "412000")?;
    shots.take("02-search")?;
    for (step, words) in [
        ("03-typing", "whip"),
        ("04-direct", "youtube.com"),
        ("05-named", "github"),
        ("06-two", "github copilot price"),
        ("07-sum", "18% of 240"),
        ("08-money", "120 mi in km"),
        ("09-long", LONG),
    ] {
        shots
            .bench
            .update(|s, w, cx| s.type_in_field(words, w, cx))?;
        shots.take(step)?;
    }
    shots.bench.update(|s, w, cx| s.type_in_field("", w, cx))?;
    press(shots, false)?;
    shots.take("10-where")?;
    press(shots, false)?;
    open(shots, "412000")?;
    shots.bench.update(|s, w, cx| {
        s.turn_site(Some("youtube".into()), w, cx);
        s.type_in_field("whiplash caravan scene", w, cx);
    })?;
    shots.take("11-one-site")?;
    open(shots, "412000")?;
    press(shots, true)?;
    shots.take("12-sources")?;
    press(shots, true)?;
    open(shots, "412000")?;
    shots.bench.update(|s, w, cx| {
        s.type_in_field("products ", w, cx);
        s.site_typed(w, cx);
    })?;
    shots
        .bench
        .update(|s, w, cx| s.type_in_field("headphones for a small head", w, cx))?;
    shots.take("13-source")?;
    press(shots, true)?;
    shots.take("14-source-again")?;
    press(shots, true)?;
    // Prices may grow, and one may cost nothing.
    open(shots, "1250400000")?;
    shots.bench.update(|s, w, cx| {
        let told = r#"{"credit_units":"1000","credits_remaining":"1250400000","sources":[
            {"id":"products","parts":["product"],"units":"1500500"},
            {"id":"papers","parts":["paper"],"units":"0"}]}"#;
        s.field.offers = zephium_search::Offers::read(told.as_bytes()).ok();
        s.turn_extra(Some(Extra::Products), w, cx);
        s.type_in_field("headphones for a small head", w, cx);
    })?;
    press(shots, true)?;
    shots.take("14-large-numbers")?;
    press(shots, true)?;
    open(shots, "8000")?;
    shots.bench.update(|s, w, cx| {
        s.turn_extra(Some(Extra::Products), w, cx);
        s.type_in_field("headphones for a small head", w, cx);
    })?;
    shots.take("15-too-few")?;
    open(shots, "412000")?;
    shots.bench.update(|s, w, cx| s.turn_agent(true, w, cx))?;
    shots.take("20-agent")?;
    shots.bench.update(|s, w, cx| {
        s.set(P::AnswerModel, V::Text("zephium/sonnet".into()), cx);
        s.set(P::Thinking, V::Text("medium".into()), cx);
        s.type_in_field("Compare these two and tell me where to start", w, cx);
    })?;
    press(shots, true)?;
    shots.take("21-attach")?;
    press(shots, true)?;
    open(shots, "412000")?;
    shots.bench.update(|s, w, cx| {
        s.turn_agent(true, w, cx);
        s.type_in_field("Compare these two and tell me where to start", w, cx);
        let ids = s.glances();
        s.turn_along(ids[1], w, cx);
        s.turn_along(ids[2], w, cx);
    })?;
    shots.take("22-asked-about")?;
    shots.bench.update(|s, w, cx| s.open_models(false, w, cx))?;
    shots.take("23-models")?;
    shots.bench.update(|s, w, cx| {
        s.close_models(w, cx);
        s.set(P::AnswerModel, V::Text("zephium/opus".into()), cx);
        s.set(P::Thinking, V::Text("max".into()), cx);
        s.set(P::Models, V::Text("zephium/opus\nzephium/luna".into()), cx);
        s.open_models(false, w, cx);
    })?;
    shots.take("24-models-maker")?;
    shots.bench.update(|s, w, cx| {
        s.field.models.know(None);
        s.close_models(w, cx);
        s.open_models(false, w, cx)
    })?;
    shots.take("25-models-out")?;
    // Opening asks for the list again, so the failure comes after that answer.
    shots.bench.update(|s, _, cx| {
        s.field.models.fail("You seem to be offline.");
        gpui::App::notify(cx, s.window_layer.entity_id());
    })?;
    shots.take("26-models-failed")?;
    shots.bench.update(|s, w, cx| {
        s.close_models(w, cx);
        s.field.models.know(Some(models()));
        s.field.close(w, cx);
    })?;

    over_a_page(shots)?;
    searching(shots)?;
    shots.bench.update(|s, w, cx| {
        s.field.close(w, cx);
        s.store.link.private = true;
        s.new_field(w, cx);
    })?;
    shots.take("50-private")
}

/// Over a page: its address at rest, a very long one, and the agent.
fn over_a_page(shots: &mut Shots) -> anyhow::Result<()> {
    let page = |shots: &mut Shots, url: &str| -> anyhow::Result<()> {
        let id = shots.bench.read(|s| {
            let cards = s.cards();
            let mut cards = cards.iter();
            cards
                .find(|c| s.store.address(c.id) == Some(url))
                .map(|c| c.id)
        });
        let id = id.ok_or_else(|| anyhow::anyhow!("no page"))?;
        shots.bench.update(|s, w, cx| s.open_card(id, w, cx))?;
        shots.rest()?;
        shots.bench.update(|s, _, cx| {
            let state = zephium_host::contract::PageState {
                url: url.into(),
                ..Default::default()
            };
            let frame = std::sync::Arc::make_mut(&mut s.store.state);
            std::sync::Arc::make_mut(&mut frame.pages)
                .cards
                .insert(id, state.into());
            s.quiet(cx);
            cx.notify();
        })
    };
    page(shots, PAGES[2].0)?;
    shots.take("30-page")?;
    shots.bench.update(|s, w, cx| s.edit_field(w, cx))?;
    let offers = offers("412000");
    shots.bench.update(|s, _, _| s.field.offers = offers)?;
    shots.take("31-its-address")?;
    shots.bench.update(|s, w, cx| {
        s.type_in_field("Who wrote the music?", w, cx);
        s.turn_agent(true, w, cx);
    })?;
    shots.take("32-page-comes-along")?;
    shots.bench.update(|s, w, cx| s.field.close(w, cx))?;
    let long = "https://www.booking.com/searchresults.en-gb.html?ss=Lisbon&checkin=2027-01-14&checkout=2027-01-21&group_adults=2&no_rooms=1&group_children=0&nflt=ht_id%3D204%3Breview_score%3D80";
    let count = shots.bench.read(|s| s.cards().len());
    shots.bench.update(|s, _, _| {
        let content = Open::Page {
            url: long.into(),
            title: "Lisbon: 1,204 places found".into(),
        };
        let origin = Origin::Field;
        s.then(Ask::Edit(Intent::Open { content, origin }), |_, _, _, _| ());
    })?;
    shots.bench.settle(
        |_| true,
        |s| s.cards().len() > count && s.waiting_edits.borrow().is_empty(),
    )?;
    page(shots, long)?;
    shots.take("33-long-address")?;
    shots.bench.update(|s, w, cx| s.edit_field(w, cx))?;
    shots.take("34-long-address-open")?;
    shots.bench.update(|s, w, cx| {
        s.field.close(w, cx);
        s.go_back(w, cx);
    })
}

/// A search on its way, one that could not connect, and one that failed.
fn searching(shots: &mut Shots) -> anyhow::Result<()> {
    use zephium_search::Error;
    let row = [
        "https://www.rtings.com/headphones",
        "Headphones",
        "Measured and compared.",
    ];
    let subject = super::search::named("headphones for a small head", &[row.map(String::from)])?;
    let search = crate::shell::connect::maps::asked(&subject);
    shots.rest()?;
    shots
        .bench
        .update(|s, _, cx| s.begin_search(search.clone(), cx))?;
    shots.rest()?;
    shots.take("40-running")?;
    for (step, error) in [
        ("41-no-network", Error::Offline),
        ("42-failed", Error::Unavailable),
    ] {
        shots.bench.update(|s, _, cx| {
            s.search.update(cx, |l, cx| l.finish(Some(error), cx));
        })?;
        shots.take(step)?;
        open(shots, "412000")?;
        shots.take(&format!("{step}-field"))?;
        shots.bench.update(|s, w, cx| {
            s.field.close(w, cx);
            s.begin_search(search.clone(), cx);
        })?;
    }
    Ok(())
}

/// A free search with what was added to it.
pub(super) fn added(shots: &mut Shots) -> anyhow::Result<()> {
    use zephium_search::{Extra, Mode, Request};
    shots.bench.update(|s, _, cx| {
        s.draw_searches(true);
        s.quiet(cx);
        s.set_travel(Duration::ZERO, cx)
    })?;
    let query = "headphones for a small head";
    let rows = [
        [
            "https://www.rtings.com/headphones/reviews/best/small-heads",
            "The best headphones for small heads",
            "We measured clamping force and the smallest size of 120 models.",
        ],
        [
            "https://www.reddit.com/r/headphones/comments/small_head",
            "Anything that doesn’t slide off a small head?",
            "Most over-ear pairs are loose on me even at the smallest setting.",
        ],
        [
            "https://www.soundguys.com/headphone-fit-guide",
            "How headphones should fit",
            "Clamp, weight and the depth of the cups decide more than the size.",
        ],
        [
            "https://www.whathifi.com/best-buys/headphones",
            "Best headphones of the year, tested by our reviewers",
            "From wireless pairs for the train to open ones for the desk.",
        ],
    ];
    let rows = rows.map(|row| row.map(String::from));
    // Its kind, title, site, date, and what else is known of it.
    let item = |kind: &str,
                title: &str,
                site: &str,
                date: Option<&str>,
                facts: &[(&str, serde_json::Value)]| {
        let id: String = title.chars().filter(char::is_ascii_alphanumeric).collect();
        let url = format!("https://{}.example.com/", id.to_lowercase());
        let fact = |(name, value): &(&str, serde_json::Value)| serde_json::json!({"name": name, "value": value, "source": url});
        serde_json::json!({
            "id": id, "kind": kind, "url": url, "site": {"name": site}, "title": title,
            "keep": "session", "published": date,
            "facts": facts.iter().map(fact).collect::<Vec<_>>(),
        })
    };
    let product = |title: &str, shop: &str, amount: &str, rating: f32, by: u32| {
        let price = serde_json::json!({"amount": amount, "currency": "USD"});
        let facts = [
            ("Price", price),
            ("Rating", rating.into()),
            ("Reviews", by.into()),
        ];
        item("product", title, shop, None, &facts)
    };
    let paper = |title: &str, author: &str, date: &str, cited: u32| {
        let facts = [("Author", author.into()), ("Citations", cited.into())];
        item("paper", title, "Journal", Some(date), &facts)
    };
    let company = |title: &str, people: u32, round: &str| {
        let facts = [
            ("Industry", "Consumer electronics".into()),
            ("Employees", people.into()),
            ("Latest round", round.into()),
        ];
        item("organization", title, title, None, &facts)
    };
    let all = [
        (
            Extra::Products,
            "product",
            vec![
                product("Sony WH-1000XM6", "Sony", "449.99", 4.6, 1310),
                product(
                    "Koss KPH40 Utility on-ear headphones",
                    "Koss",
                    "49.99",
                    4.7,
                    208,
                ),
                product("Bose QuietComfort Ultra", "Bose", "429.00", 4.5, 2904),
                product("AIAIAI Tracks", "AIAIAI", "60.00", 4.1, 57),
            ],
        ),
        (
            Extra::Papers,
            "paper",
            vec![
                paper(
                    "Clamping force and comfort in circumaural headphones",
                    "J. Weber",
                    "2021-05-01",
                    48,
                ),
                paper(
                    "Head size and headphone fit: a survey of 1,204 listeners",
                    "A. Kim",
                    "2024-02-11",
                    7,
                ),
            ],
        ),
        (
            Extra::Companies,
            "organization",
            vec![
                company("Grell Audio", 14, "Seed"),
                company("AIAIAI", 52, "Series A"),
            ],
        ),
    ];
    for (extra, part, items) in all {
        let mut subject = super::search::named(query, &rows)?;
        let mut paid = Request::new(query, Mode::Everything);
        paid.parts = extra.parts().to_vec();
        let start = serde_json::json!({"search": "one", "expect": [part]});
        let page = serde_json::json!({"part": part, "items": items});
        let body = format!(
            "event: start\ndata: {start}\n\nevent: items\ndata: {page}\n\n\
             event: done\ndata: {{\"cost\":{{}}}}\n\n"
        );
        subject.join(zephium_search::replay(paid, [body.as_bytes()], |_| {})?);
        super::search::show(shots.bench, query, subject, None, false)?;
        shots.take(extra.id())?;
    }
    Ok(())
}

/// Opening, turning to the agent and back, and closing, picture by picture.
pub(super) fn film(shots: &mut Shots) -> anyhow::Result<()> {
    pages(shots)?;
    shots.bench.update(|s, w, cx| {
        s.draw_searches(true);
        s.go_back(w, cx);
        s.quiet(cx);
        s.show_all(cx);
    })?;
    shots.rest()?;
    let every = Duration::from_secs(1) / 60;
    shots.film_every("a-rest", 20, every)?;
    shots.bench.update(|s, w, cx| s.new_field(w, cx))?;
    let offers = offers("412000");
    shots.bench.update(|s, _, _| s.field.offers = offers)?;
    shots.film_every("b-open", 40, every)?;
    for (n, end) in ["w", "wh", "whi", "whip"].iter().enumerate() {
        shots.bench.update(|s, w, cx| s.type_in_field(end, w, cx))?;
        shots.film_every(&format!("c-type{n}"), 8, every)?;
    }
    shots.film_every("d-found", 20, every)?;
    shots.bench.update(|s, w, cx| s.turn_agent(true, w, cx))?;
    shots.film_every("e-agent", 40, every)?;
    shots.bench.update(|s, w, cx| s.turn_agent(false, w, cx))?;
    shots.film_every("f-search", 40, every)?;
    shots.bench.update(|s, w, cx| {
        s.field.close(w, cx);
        s.return_focus(w, cx);
        cx.notify();
    })?;
    shots.film_every("g-close", 40, every)
}
