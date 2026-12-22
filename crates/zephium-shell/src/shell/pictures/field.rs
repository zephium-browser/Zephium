//! The field, from closed to every state it has.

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

fn models() -> Vec<Model> {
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

pub(super) fn scenes(shots: &mut Shots) -> anyhow::Result<()> {
    use crate::shell::Preference as P;
    use zephium_core::preferences::PreferenceValue as V;
    shots.bench.update(|s, w, cx| {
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
    shots.bench.update(|s, w, cx| s.new_field(w, cx))?;
    shots.film("02-opening", 7)?;
    shots.take("03-search")?;
    for (step, words) in [
        ("04-typing", "whip"),
        ("05-direct", "youtube.com"),
        ("06-named", "github"),
        ("07-two", "github copilot price"),
        ("08-sum", "18% of 240"),
        ("09-money", "120 mi in km"),
    ] {
        shots
            .bench
            .update(|s, w, cx| s.type_in_field(words, w, cx))?;
        shots.take(step)?;
    }
    shots.bench.update(|s, w, cx| {
        s.type_in_field("", w, cx);
        s.turn_site(Some("youtube".into()), w, cx);
        s.type_in_field("whiplash caravan scene", w, cx);
    })?;
    shots.take("10-one-site")?;
    shots.bench.update(|s, w, cx| {
        s.type_in_field("", w, cx);
        s.turn_agent(true, w, cx);
    })?;
    shots.film("11-turning", 5)?;
    shots.take("12-agent")?;
    shots.bench.update(|s, w, cx| {
        s.set(P::AnswerModel, V::Text("zephium/sonnet".into()), cx);
        s.set(P::Thinking, V::Text("medium".into()), cx);
        s.type_in_field("Compare these two and tell me where to start", w, cx);
        let ids = s.glances();
        s.press_glance(ids[1], w, cx);
        s.press_glance(ids[2], w, cx);
    })?;
    shots.take("13-asked-about")?;
    shots.bench.update(|s, w, cx| s.open_models(w, cx))?;
    shots.film("14-models", 6)?;
    shots.take("15-models")?;
    shots.bench.update(|s, w, cx| {
        s.close_models(w, cx);
        s.set(P::AnswerModel, V::Text("zephium/opus".into()), cx);
        s.set(P::Thinking, V::Text("max".into()), cx);
        s.set(P::Models, V::Text("zephium/opus\nzephium/luna".into()), cx);
        s.open_models(w, cx);
    })?;
    shots.take("16-models-maker")?;
    shots.bench.update(|s, w, cx| {
        s.field.models.know(None);
        s.close_models(w, cx);
        s.open_models(w, cx)
    })?;
    shots.take("17-models-out")?;
    shots.bench.update(|s, w, cx| {
        s.field.close(w, cx);
        s.return_focus(w, cx);
        cx.notify();
    })?;
    shots.film("18-closing", 5)?;
    shots.bench.update(|s, w, cx| {
        s.new_field(w, cx);
        s.turn_agent(true, w, cx);
        s.open_models(w, cx);
    })?;
    // Opening asks for the list again, so the failure comes after that answer.
    shots.take("19-models-failed")?;
    shots.bench.update(|s, _, cx| {
        s.field.models.fail("You seem to be offline.");
        gpui::App::notify(cx, s.window_layer.entity_id());
    })?;
    shots.take("19-models-failed")?;
    shots.bench.update(|s, w, cx| {
        s.close_models(w, cx);
        s.turn_agent(false, w, cx);
        s.type_in_field(LONG, w, cx);
    })?;
    shots.take("20-long")?;
    shots.bench.update(|s, w, cx| {
        s.store.link.private = true;
        s.type_in_field("", w, cx);
    })?;
    shots.take("21-private")?;
    Ok(())
}
