//! Tells what saved results pages hold: `captured FILE...`, each a `url` and
//! the `snapshot` the reader made of it. `FILE.news.json` beside one is the
//! page of news to the same words.
use zephium_core::search::SearchEngine;
use zephium_search::*;

struct Page(String, Option<String>);
impl ResultsSource for Page {
    fn load(&self, url: url::Url) -> Reading<std::result::Result<ResultsPage, PageFailure>> {
        let html = match url.query_pairs().any(|(k, v)| k == "tbm" && v == "nws") {
            true => self.1.clone(),
            false => Some(self.0.clone()),
        };
        Box::pin(async move {
            Ok(ResultsPage {
                url,
                html: html.ok_or(PageFailure::External)?,
                truncated: false,
            })
        })
    }
}

fn short(words: &str) -> String {
    words
        .chars()
        .take(
            std::env::var("LONG")
                .ok()
                .and_then(|n| n.parse().ok())
                .unwrap_or(150),
        )
        .collect()
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let mut before: Option<Sheet> = None;
    for file in std::env::args().skip(1) {
        let bytes = std::fs::read(&file).expect("a file");
        let page: serde_json::Value = serde_json::from_slice(&bytes).expect("json");
        let url = url::Url::parse(page["url"].as_str().expect("url")).expect("an address");
        let query = url
            .query_pairs()
            .find(|(k, _)| k == "q")
            .expect("words")
            .1
            .to_string();
        let snapshot = |page: &serde_json::Value| {
            let html = page["snapshot"].as_str().expect("snapshot");
            html.trim_start_matches(|c: char| c.is_ascii_digit())
                .to_owned()
        };
        let html = snapshot(&page);
        let news = std::fs::read(file.replace(".json", ".news.json")).ok();
        let news = news.map(|news| snapshot(&serde_json::from_slice(&news).expect("json")));
        let engine = if url.host_str().is_some_and(|h| h.contains("google")) {
            SearchEngine::Google
        } else {
            SearchEngine::DuckDuckGo
        };
        println!("\n=== {file}  \"{query}\"");
        let reader = Page(html, news);
        let found = HiddenPage {
            engine,
            reader: &reader,
        }
        .search(
            Request::new(&query, Mode::Everything),
            Access::Private,
            |_| {},
        )
        .await;
        let subject = match found {
            Ok(s) => s,
            Err(e) => {
                println!("  {e:?}");
                continue;
            }
        };
        let sheet = Sheet::new(&subject);
        if let Some(before) = before.replace(sheet.clone()) {
            let pair = Pair::of(&before, &sheet);
            println!("  beside {}: {:?}", before.name, pair.both);
            for Held {
                name,
                values: [a, b],
                share,
                ..
            } in pair.rows
            {
                println!("  held {name} | {} | {} | {share:?}", a.value, b.value);
            }
        }
        println!(
            "  [{}] official {} about {:?} facts {:?} said {:?}",
            sheet.name, sheet.official, sheet.about, sheet.facts, sheet.said
        );
        println!(
            "  thing {} word {} town {} behind {}",
            sheet.thing, sheet.is_word, sheet.wants_town, sheet.behind
        );
        if let Some(i) = guide(&query, &sheet, |_| false) {
            println!(
                "  steps from {}: {}",
                sheet.pages[i].site, sheet.pages[i].title
            );
        }
        for meet in &sheet.meets {
            let [a, b] = &meet.sides;
            let told = (&meet.state, &meet.day, &meet.time, &meet.cup);
            println!(
                "  meet {} {:?} : {:?} {} {told:?}",
                a.name, a.score, b.score, b.name
            );
        }
        for p in &sheet.about_it {
            println!("  about it {} | {}", short(&p.title), p.site);
        }
        for (i, p) in sheet.pages.iter().enumerate() {
            if let Some(open) = &p.open {
                print!("  <{open}>");
            }
            println!(
                "  {}. {} | {} {:?} | {:?} {:?} {:?} | picture {} | {:?}",
                i + 1,
                short(&p.title),
                p.site,
                p.by,
                p.when,
                p.price,
                p.icon.is_some(),
                p.picture.is_some(),
                p.text.as_deref().map(short)
            );
        }
        for p in sheet.pages.iter().filter(|p| !p.good.title.is_empty()) {
            println!("  good {} | {:?}", p.site, p.good);
        }
        for hit in subject.hits() {
            let facts = hit.first.item.facts.iter();
            let text = |f: &Fact| match &f.value {
                Value::Text(text) => Some(format!("{} {text}", f.name)),
                _ => None,
            };
            let facts: Vec<_> = facts.filter_map(text).collect();
            println!("  told {} {facts:?}", hit.first.item.site.name);
        }
        println!("  words {:?}", sheet.words.as_deref().map(short));
        for f in &sheet.figures {
            println!("  figure {} | {}", f.value, f.note);
        }
        for j in &sheet.jumps {
            println!("  jump {} {:?}", j.name, j.note);
        }
        for v in &sheet.voices {
            println!(
                "  voice {} | {} {:?} {:?} | {:?}",
                short(&v.title),
                v.site,
                v.by,
                v.when,
                v.text.as_deref().map(short)
            );
        }
        for s in &sheet.shots {
            println!(
                "  picture {} {:?}x{:?} of {:?}",
                short(&s.name),
                s.picture.width.unwrap_or_default(),
                s.picture.height.unwrap_or_default(),
                s.page.as_ref().map(|p| &p.1)
            );
        }
        for c in &sheet.clips {
            println!(
                "  video {} | {} | {:?} {:?} picture {}",
                short(&c.title),
                c.by,
                c.when,
                c.length,
                c.picture.is_some()
            );
        }
        for a in &sheet.asks {
            println!("  ask {a}");
        }
    }
}
