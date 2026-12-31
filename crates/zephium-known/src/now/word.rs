//! What a word means, from the Wiktionary of the language it was asked in
//! (CC BY-SA). The English one answers in pieces; the Polish and German ones
//! as plain pages, whose list of meanings is read out.

use serde::Deserialize;
use serde_json::Value;
use zephium_core::thing::{Credit, Fact};

use crate::{
    net::{self, Failed, Net},
    say::Tongue,
    wiki::{clip, plain},
};

use super::MAX_ROWS;

const MAX_MEANING: usize = 300;
const SHORT: usize = 60;

pub(super) async fn meaning(net: &Net, word: &str, language: &str) -> Result<Option<Fact>, Failed> {
    let asked = Tongue::of(language);
    let (word, senses) = match asked {
        Tongue::En => english(net, word).await?,
        Tongue::Pl | Tongue::De => paged(net, word, asked).await?,
    };
    let Some((part, first)) = senses.first().cloned() else {
        return Ok(None);
    };
    let base = format!("https://{}.wiktionary.org/wiki", asked.code());
    let url = String::from(net::under(&base, &word.replace(' ', "_"))?);
    Ok(Some(Fact {
        name: word,
        is: first,
        also: part,
        rows: senses.into_iter().take(MAX_ROWS).collect(),
        from: vec![Credit::new("Wiktionary, CC BY-SA 4.0", url.clone())],
        url,
        ..Fact::default()
    }))
}

/// The page of a word, and each meaning with its part of speech.
type Senses = (String, Vec<(String, String)>);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
    #[serde(default)]
    part_of_speech: String,
    #[serde(default)]
    definitions: Vec<Definition>,
}

#[derive(Deserialize)]
struct Definition {
    #[serde(default)]
    definition: String,
}

async fn english(net: &Net, word: &str) -> Result<Senses, Failed> {
    let base = "https://en.wiktionary.org/api/rest_v1/page/definition";
    let lower = word.to_lowercase();
    for written in [word, &lower] {
        let url = net::under(base, &written.replace(' ', "_"))?;
        let Some(mut found) = net.json::<serde_json::Map<String, Value>>(&url).await? else {
            if written == lower {
                break;
            }
            continue;
        };
        // English where the word is one, else the first language that has it.
        let key = ["en".to_owned()]
            .into_iter()
            .chain(found.keys().filter(|k| *k != "other").cloned())
            .find(|key| found.contains_key(key));
        let entries: Vec<Entry> = key
            .and_then(|key| found.remove(&key))
            .and_then(|entries| serde_json::from_value(entries).ok())
            .unwrap_or_default();
        let senses = entries
            .iter()
            .flat_map(|entry| {
                let part = clip(&entry.part_of_speech, SHORT).to_lowercase();
                entry
                    .definitions
                    .iter()
                    .map(move |d| (part.clone(), clip(&plain(&d.definition), MAX_MEANING)))
            })
            .filter(|(_, meaning)| !meaning.is_empty())
            .collect();
        return Ok((written.to_owned(), senses));
    }
    Ok((String::new(), Vec::new()))
}

#[derive(Deserialize)]
struct Reply {
    query: Pages,
}

#[derive(Deserialize)]
struct Pages {
    pages: Vec<Page>,
}

#[derive(Deserialize)]
struct Page {
    title: String,
    #[serde(default)]
    extract: String,
}

async fn paged(net: &Net, word: &str, language: Tongue) -> Result<Senses, Failed> {
    // German writes its nouns with a capital, however they were typed.
    let mut chars = word.chars();
    let capital: String = chars
        .next()
        .map(|c| c.to_uppercase().chain(chars).collect())
        .unwrap_or_default();
    let lower = word.to_lowercase();
    let titles = format!("{lower}|{capital}");
    let url = net::url(
        &format!("https://{}.wiktionary.org/w/api.php", language.code()),
        &[
            ("action", "query"),
            ("format", "json"),
            ("formatversion", "2"),
            ("prop", "extracts"),
            ("explaintext", "1"),
            ("titles", &titles),
        ],
    )?;
    let reply: Reply = net.json(&url).await?.ok_or(Failed)?;
    let mut pages = reply.query.pages;
    pages.sort_by_key(|page| page.title != word);
    Ok(pages
        .into_iter()
        .map(|page| {
            let senses = senses(&page.extract, language);
            (page.title, senses)
        })
        .find(|(_, senses)| !senses.is_empty())
        .unwrap_or_default())
}

/// The list of meanings of the page's section for its own language, else of
/// the first section that has one.
fn senses(extract: &str, language: Tongue) -> Vec<(String, String)> {
    let own = language.pick("", "(język polski)", "(Deutsch)");
    let opens = language.pick("", "znaczenia:", "Bedeutungen:");
    let mut sections: Vec<&str> = extract.split("\n== ").collect();
    sections.sort_by_key(|section| !section.lines().next().is_some_and(|l| l.contains(own)));
    sections
        .into_iter()
        .map(|section| {
            let mut lines = section.lines().map(str::trim);
            let mut part = String::new();
            // German names the part of speech in the heading above.
            for line in lines.by_ref() {
                if let Some(head) = line.strip_prefix("=== ") {
                    part = clip(head.trim_end_matches(" ==="), SHORT);
                }
                if line == opens {
                    break;
                }
            }
            let mut senses = Vec::new();
            for line in lines.filter(|line| !line.is_empty()) {
                let numbered = line.starts_with(['(', '[']);
                if let Some((_, meaning)) = line.split_once([')', ']']).filter(|_| numbered) {
                    senses.push((part.clone(), clip(meaning, MAX_MEANING)));
                } else if language == Tongue::Pl && !line.ends_with(':') {
                    part = clip(line, SHORT);
                } else {
                    break;
                }
            }
            senses
        })
        .find(|senses| !senses.is_empty())
        .unwrap_or_default()
}
