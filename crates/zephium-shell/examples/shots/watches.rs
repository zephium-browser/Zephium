use super::*;

const PAGES: [(Site, &str, &str); 8] = [
    (
        Site::Product,
        "Espresso machine",
        "https://shop.example/espresso",
    ),
    (Site::Code, "Export tables", "https://code.example/pull/42"),
    (
        Site::Docs,
        "Studio for desktop",
        "https://studio.example/releases",
    ),
    (
        Site::Shop,
        "Coffee grinder",
        "https://market.example/grinder",
    ),
    (
        Site::Wiki,
        "Entry requirements for a long stay in Portugal and the islands",
        "https://guide.example/lisbon",
    ),
    (
        Site::News,
        "Spring concert",
        "https://music.example/tickets",
    ),
    (
        Site::Video,
        "Field recording",
        "https://courses.example/audio",
    ),
    (
        Site::Mail,
        "Shipping updates",
        "https://post.example/status",
    ),
];

pub(super) async fn pages(seed: &mut Seed, name: &str) -> anyhow::Result<()> {
    for &(site, title, url) in PAGES.iter().take(if name == "many" { 8 } else { 1 }) {
        seed.page(site, title, url, None).await?;
    }
    Ok(())
}

pub(super) async fn carbon(profile: &Profile) -> anyhow::Result<()> {
    use zephium_core::preferences::{Preference, PreferenceValue};
    use zephium_host::settings::SettingChange;
    use zephium_ui::recipe::{Density, Library, Type, THEMES};
    let (_, mut recipe) = THEMES
        .into_iter()
        .find(|(name, _)| *name == "Carbon")
        .ok_or_else(|| anyhow::anyhow!("missing Carbon"))?;
    recipe.text = Type::Large;
    recipe.density = Density::Spacious;
    let raw = Library::new(recipe)
        .encode()
        .ok_or_else(|| anyhow::anyhow!("invalid Carbon"))?;
    profile
        .settings
        .ask(SettingChange::Set(
            Preference::Styles,
            PreferenceValue::Text(raw),
        ))
        .map_err(anyhow::Error::msg)?
        .await?
        .map_err(anyhow::Error::msg)?;
    Ok(())
}

#[cfg(debug_assertions)]
pub(super) fn rows(
    scope: Scope,
    pages: &[(CardId, Site)],
    name: &str,
) -> anyhow::Result<
    Vec<(
        zephium_host::watching::Watching,
        zephium_host::watching::Waiting,
    )>,
> {
    use zephium_host::{product::PagePlace, watching::*};
    let data = [
        ("this is under $300", "349 USD", "279 USD"),
        ("this is merged", "In review", "Merged"),
        ("they release 2.0", "1.8", "2.0"),
        ("under £150", "175 GBP", "139 GBP"),
        ("this changes", "Updated in October", "Updated in December"),
        ("it says Available", "Sold out", "Available"),
        ("it says Open", "Closed", "Open"),
        ("this changes", "In transit", "In transit"),
    ];
    let now = jiff::Timestamp::now().as_millisecond();
    let mut rows = vec![];
    for (i, &(card, _)) in pages.iter().enumerate() {
        let (words, before, after) = match name {
            "card" => ("this is under $250", "279 USD", "279 USD"),
            "sheet" => ("this is under $900", "949 USD", "849 USD"),
            _ => data[i],
        };
        let at = now - (i as i64 / 3) * 86_400_000 - i as i64 * 1_200_000;
        let mut row = Watching::preview(
            scope,
            Options {
                at: PagePlace {
                    url: PAGES[i].2.into(),
                    selector: "main".into(),
                    quote: String::new(),
                },
                card,
                words: words.into(),
                minutes: LOCAL_MINUTES,
                until: None,
                signed: false,
                urgent: false,
                account: None,
                complete: None,
            },
            now,
        )
        .ok_or_else(|| anyhow::anyhow!("invalid sample watch"))?;
        let matched = i < 7 && name != "card";
        let price = matches!(row.target, Target::Price { .. });
        row.history.push(Sample {
            captured_ms: at,
            method: if price {
                Method::Price(PriceReading::ProductPage)
            } else {
                Method::PublicPlace
            },
            value: if matched { after } else { before }.into(),
            url: None,
            matched,
        });
        row.last_look_ms = Some(at);
        row.paused = i == 7;
        if matched && let Some(p) = &mut row.plan {
            p.findings.push(Finding {
                id: i.to_string(),
                before: Some(before.into()),
                after: after.into(),
                at,
                seen: false,
                task: None,
            });
        }
        let wait = row.waiting(now, true);
        rows.push((row, wait));
    }
    Ok(rows)
}
