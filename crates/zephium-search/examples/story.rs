//! Tells the story of recorded searches: `story MODE QUERY FILE [read]`.
//! With `read`, the pages behind the results are read as the app reads them.
use zephium_public_fetch::{PublicReader, RouteSource};
use zephium_search::*;

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [mode, query, file, rest @ ..] = args.as_slice() else {
        eprintln!("story MODE QUERY FILE [read]");
        return;
    };
    let mode = match mode.as_str() {
        "shopping" => Mode::Shopping,
        "companies" => Mode::Companies,
        "people" => Mode::People,
        "finance" => Mode::Finance,
        "research" => Mode::Research,
        _ => Mode::Everything,
    };
    let Ok(bytes) = std::fs::read(file) else {
        eprintln!("cannot read {file}");
        return;
    };
    let mut first = None;
    let subject = match replay(Request::new(query, mode), [bytes.as_slice()], |s| {
        if !s.hits().is_empty() && first.is_none() {
            first = Some(Story::new(s, &Details::default()).about.name);
        }
    }) {
        Ok(subject) => subject,
        Err(e) => {
            eprintln!("{e}");
            return;
        }
    };
    let mut details = Details::default();
    let mut story = Story::new(&subject, &details);
    if !rest.is_empty() {
        let routes = RouteSource::new(&tokio::runtime::Handle::current());
        routes.set_app_proxy(None);
        let mut ready = routes.changed();
        let _ = tokio::time::timeout(std::time::Duration::from_secs(3), ready.changed()).await;
        let pages = Pictures::new(&PublicReader::new(Default::default(), routes));
        for url in story.wants.clone() {
            details.insert(url.clone(), pages.detail(&url).await.ok());
        }
        let before = story;
        story = Story::new(&subject, &details);
        story.follow(&before);
    }
    let a = &story.about;
    println!(
        "# {} <- {:?} at first {first:?}",
        a.name,
        a.url.as_ref().map(|u| u.as_str())
    );
    println!("  from {:?}\n  {:?}", a.source, a.text);
    for (n, v) in &a.facts {
        println!("  {n}: {v}");
    }
    println!(
        "  parts {:?}",
        a.parts.iter().map(|p| &p.name).collect::<Vec<_>>()
    );
    println!(
        "  places {:?}",
        a.places.iter().map(|p| &p.name).collect::<Vec<_>>()
    );
    for p in a.pictures.iter().take(4) {
        println!("  picture {:?}x{:?} {}", p.width, p.height, p.url);
    }
    for branch in &story.branches {
        println!("## {} ({})", branch.topic.name(), branch.entries.len());
        for e in branch.entries.iter().take(branch.topic.first() + 2) {
            println!(
                "  - {} | {:?} | {:?} | {} pics | {:?} {:?}",
                e.title,
                e.source,
                e.when,
                e.pictures.len(),
                e.price.as_ref().map(price),
                e.text
            );
        }
    }
}
