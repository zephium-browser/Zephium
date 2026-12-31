//! Until when a product is supported, from endoflife.date.

use jiff::civil::Date;
use serde::{Deserialize, Serialize};
use zephium_core::thing::{Credit, Fact};

use super::{MAX_DAYS, MAX_ROWS};
use crate::{
    kept,
    net::{self, Failed},
    say::Tongue,
    wiki::clip,
    words::fold,
    Known, DAY,
};

const API: &str = "https://endoflife.date/api/v1/products";
const PAGE: &str = "https://endoflife.date";
const SHORT: usize = 60;

#[derive(Deserialize)]
struct Reply<T> {
    result: T,
}

#[derive(Serialize, Deserialize)]
struct Listed {
    name: String,
    label: String,
    #[serde(default)]
    aliases: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Product {
    label: String,
    releases: Vec<Release>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Release {
    name: String,
    #[serde(default)]
    label: String,
    #[serde(default)]
    eol_from: Option<String>,
    #[serde(default)]
    is_maintained: bool,
}

/// The products there are, asked once a week.
async fn list(known: &Known) -> Result<Vec<Listed>, Failed> {
    let key = kept::key(&("list", API));
    let now = known.now();
    if let Some((list, true)) = known.kept.get::<Vec<Listed>>(&key, now) {
        return Ok(list);
    }
    let url = net::url(API, &[])?;
    let reply: Reply<Vec<Listed>> = known.net.json(&url).await?.ok_or(Failed)?;
    known.kept.put(&key, &reply.result, now + 7 * DAY);
    Ok(reply.result)
}

/// The product of these words, and the version that stands after its name.
fn named<'a>(list: &'a [Listed], words: &str) -> Option<(&'a Listed, String)> {
    let words: Vec<String> = words.split_whitespace().map(fold).collect();
    let version = |word: &String| {
        word.trim_start_matches('v')
            .starts_with(|c: char| c.is_ascii_digit())
    };
    // The last word that is a number is the version, unless the name needs it.
    let ends = [words.split_last().filter(|(last, _)| version(last)), None];
    for end in ends {
        let (last, name) = match end {
            Some((last, name)) => (last.trim_start_matches('v').to_owned(), name),
            None => (String::new(), &words[..]),
        };
        let written = [name.join("-"), name.join(""), name.join(" ")];
        let found = list.iter().find(|product| {
            std::iter::once(&product.name)
                .chain([&product.label])
                .chain(&product.aliases)
                .any(|one| written.contains(&fold(one)) || written.contains(&one.to_lowercase()))
        });
        if let Some(product) = found {
            return Some((product, last));
        }
    }
    None
}

pub(super) async fn until(
    known: &Known,
    words: &str,
    tongue: Tongue,
    today: Date,
) -> Result<Option<Fact>, Failed> {
    let list = list(known).await?;
    let Some((product, version)) = named(&list, words) else {
        return Ok(None);
    };
    let url = net::under(API, &product.name)?;
    let Some(reply) = known.net.json::<Reply<Product>>(&url).await? else {
        return Ok(None);
    };
    let product_page = format!("{PAGE}/{}", product.name);
    let Product { label, releases } = reply.result;
    let mut asked: Vec<&Release> = if version.is_empty() {
        releases.iter().filter(|r| r.is_maintained).collect()
    } else {
        let part = |name: &str| {
            name == version
                || name
                    .strip_prefix(&version)
                    .is_some_and(|rest| rest.starts_with(['.', '-']))
        };
        releases.iter().filter(|r| part(&r.name)).collect()
    };
    // "12" means the 12, not the 12 mini beside it.
    if asked.iter().any(|r| r.name == version) {
        asked.retain(|r| r.name == version);
    }
    let Some(first) = asked.first() else {
        return Ok(None);
    };
    let title = |release: &Release| {
        let written = if release.label.is_empty() {
            &release.name
        } else {
            &release.label
        };
        clip(written, SHORT)
    };
    let ends = |release: &Release| release.eol_from.as_deref()?.parse::<Date>().ok();
    let unknown = tongue.pick(
        "no end announced",
        "końca nie ogłoszono",
        "kein Ende angekündigt",
    );
    let says = |end: Option<Date>| match end {
        Some(end) if end >= today => {
            format!("{} {}", tongue.pick("until", "do", "bis"), tongue.date(end))
        }
        Some(end) => format!(
            "{} {}",
            tongue.pick("ended", "skończyło się", "endete am"),
            tongue.date(end)
        ),
        None => unknown.to_owned(),
    };
    let support = tongue.pick("support", "wsparcie", "Support");
    // The first day is the answer's own; without one there is none to count to.
    let days = asked
        .iter()
        .filter_map(|release| {
            let end = ends(release)?;
            Some((end.to_string(), title(release)))
        })
        .take(ends(first).map_or(0, |_| MAX_DAYS))
        .collect();
    Ok(Some(Fact {
        name: format!("{} {}", clip(&label, SHORT), title(first)),
        is: match ends(first) {
            Some(end) => format!("{support} {}", says(Some(end))),
            None => format!("{support}: {unknown}"),
        },
        rows: asked
            .iter()
            .take(MAX_ROWS)
            .map(|release| (title(release), says(ends(release))))
            .collect(),
        days,
        url: product_page.clone(),
        from: vec![Credit::new("endoflife.date", product_page)],
        ..Fact::default()
    }))
}
