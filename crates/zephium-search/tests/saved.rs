//! What saved results pages come to, for whoever judges it. They are other
//! people's words and pictures, so they are kept out of the repository:
//! `ZEPHIUM_CAPTURES` names their directory, `ZEPHIUM_ASKED` some of them.
use std::path::PathBuf;
use zephium_core::search::SearchEngine;
use zephium_search::{
    form::{Computer, Form},
    Access, HiddenPage, Mode, PageFailure, Reading, Request, ResultsPage, ResultsSource, Sheet,
    Source, Subject,
};

struct Saved(String);

impl ResultsSource for Saved {
    fn load(&self, url: url::Url) -> Reading<Result<ResultsPage, PageFailure>> {
        let html = self.0.clone();
        let is_news = url.query_pairs().any(|(k, v)| k == "tbm" && v == "nws");
        Box::pin(async move {
            if is_news {
                return Err(PageFailure::External);
            }
            Ok(ResultsPage {
                url,
                html,
                truncated: false,
            })
        })
    }
}

fn saved(name: &str) -> Option<(String, Subject)> {
    let dir: PathBuf = std::env::var_os("ZEPHIUM_CAPTURES")?.into();
    let file = std::fs::read(dir.join(format!("{name}.json"))).ok()?;
    let page: serde_json::Value = serde_json::from_slice(&file).ok()?;
    let url = url::Url::parse(page["url"].as_str()?).ok()?;
    let engine = SearchEngine::of_results_url(&url)?;
    let query = url
        .query_pairs()
        .find(|(key, _)| key == "q")?
        .1
        .into_owned();
    let html = page["snapshot"].as_str()?;
    let html = html.trim_start_matches(|c: char| c.is_ascii_digit());
    let reader = Saved(html.to_owned());
    let page = HiddenPage {
        reader: &reader,
        engine,
    };
    let request = Request::new(&query, Mode::Everything);
    let runtime = tokio::runtime::Runtime::new().ok()?;
    let found = runtime.block_on(page.search(request, Access::Private, |_| {}));
    match found {
        Ok(subject) => Some((query, subject)),
        Err(error) => {
            println!("{name}: {error:?}");
            None
        }
    }
}

fn cut(text: &str, most: usize) -> String {
    text.chars().take(most).collect()
}

fn tell(query: &str, sheet: &Sheet) {
    println!("\n=== {query} ===");
    println!(
        "name {:?} · about {:?} · thing {} · official {} · home {:?}",
        sheet.name,
        sheet.about,
        sheet.thing,
        sheet.official,
        sheet.home.as_ref().map(|u| u.as_str())
    );
    if let Some(said) = &sheet.said {
        println!("said {said:?}");
    }
    if let Some(words) = &sheet.words {
        println!("words {}", cut(words, 200));
    }
    for f in &sheet.figures {
        println!(
            "figure {} · {} · {:?}",
            f.value,
            f.note,
            f.of.as_ref().and_then(|u| u.host_str().map(str::to_owned))
        );
    }
    for (k, v) in sheet.facts.iter().chain(&sheet.more_facts) {
        println!("fact {k}: {}", cut(v, 90));
    }
    for j in &sheet.jumps {
        println!(
            "jump {} · {:?} · {:?}",
            j.name,
            j.note,
            j.at.as_ref().map(|u| u.as_str())
        );
    }
    println!("people {:?}", sheet.people);
    for (what, pages) in [
        ("page", &sheet.pages),
        ("voice", &sheet.voices),
        ("about", &sheet.about_it),
        ("ware", &sheet.wares),
        ("list", &sheet.list),
    ] {
        for p in pages {
            println!(
                "{what} [{}] {} | {:?} | at {:?} | when {:?} price {:?} rating {:?} pic {} | {}",
                p.site,
                cut(&p.title, 70),
                p.by,
                p.at.as_ref().map(|u| cut(u.as_str(), 60)),
                p.when,
                p.price,
                p.rating,
                p.picture.is_some(),
                cut(p.text.as_deref().unwrap_or("-"), 90)
            );
        }
    }
    for c in &sheet.clips {
        println!(
            "clip [{}] {} | {} | {:?} {:?} pic {}",
            c.site,
            cut(&c.title, 70),
            c.by,
            c.when,
            c.length,
            c.picture.is_some()
        );
    }
    for o in &sheet.offers {
        println!("offer {} {}", o.shop, o.price);
    }
    println!(
        "shots {}: {:?}",
        sheet.shots.len(),
        sheet
            .shots
            .iter()
            .take(12)
            .map(|s| (
                cut(s.picture.url.as_str(), 40),
                s.picture.width,
                s.picture.height,
                cut(&s.name, 30)
            ))
            .collect::<Vec<_>>()
    );
    let form = Form::of(sheet, Computer::Mac);
    println!(
        "FORM {:?} large {:?} · {} · words {}",
        form.sort,
        form.large,
        form.line.join(" · "),
        form.words.is_some()
    );
    println!(
        "  acts {:?}",
        form.acts
            .iter()
            .map(|a| (&*a.words, a.at))
            .collect::<Vec<_>>()
    );
    println!(
        "  by {:?} shared {:?} instead {:?} seek {:?} wonders {:?}",
        form.by,
        form.shared,
        form.instead,
        sheet.seek,
        form.wonders(sheet)
    );
    println!("  WORDS {}", form.words.as_deref().unwrap_or("-"));
    println!(
        "  marks {:?} facts {} figures {} reads {:?}",
        form.marks
            .iter()
            .map(|i| &*sheet.jumps[*i].name)
            .collect::<Vec<_>>(),
        form.facts.len(),
        form.figures.len(),
        form.reads
    );
    for b in &form.branches {
        println!(
            "  > {} ({:?}): {:?} {}",
            b.name,
            b.kind,
            b.items,
            b.quote.as_ref().map_or("", |(_, q)| q)
        );
    }
    println!(
        "asks {:?} meets {} weather {} near {} films_lead {} led {} word {}",
        sheet.asks,
        sheet.meets.len(),
        sheet.weather.is_some(),
        sheet.near.is_some(),
        sheet.films_lead,
        sheet.led,
        sheet.is_word
    );
}

#[test]
#[ignore = "reads pages that are kept out of the repository"]
fn saved_pages() {
    let asked = std::env::var("ZEPHIUM_ASKED").unwrap_or_default();
    for name in asked.split(',').filter(|n| !n.is_empty()) {
        if let Some((query, subject)) = saved(name) {
            tell(&query, &Sheet::new(&subject));
        }
    }
}
