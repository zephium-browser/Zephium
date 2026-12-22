//! Tells what saved results pages hold: `captured FILE...`, each a `url` and
//! the `snapshot` the reader made of it.
use zephium_core::search::SearchEngine;
use zephium_search::*;

struct Page(String);
impl ResultsSource for Page {
    fn load(&self, url: url::Url) -> Reading<std::result::Result<ResultsPage, PageFailure>> {
        let html = self.0.clone();
        Box::pin(async move {
            Ok(ResultsPage {
                url,
                html,
                truncated: false,
            })
        })
    }
}

fn short(words: &str) -> String {
    words.chars().take(150).collect()
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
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
        let html = page["snapshot"]
            .as_str()
            .expect("snapshot")
            .trim_start_matches(|c: char| c.is_ascii_digit())
            .to_owned();
        let engine = if url.host_str().is_some_and(|h| h.contains("google")) {
            SearchEngine::Google
        } else {
            SearchEngine::DuckDuckGo
        };
        println!("\n=== {file}  \"{query}\"");
        let reader = Page(html);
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
        println!(
            "  [{}] official {} about {:?} facts {:?} said {:?}",
            sheet.name, sheet.official, sheet.about, sheet.facts, sheet.said
        );
        for (i, p) in sheet.pages.iter().enumerate() {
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
        for j in &sheet.jumps {
            println!("  jump {}", j.name);
        }
        for s in &sheet.shots {
            println!(
                "  picture {} of {:?}",
                short(&s.name),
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
