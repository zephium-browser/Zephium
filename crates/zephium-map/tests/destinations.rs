use zephium_core::search::SearchEngine;
use zephium_map::{
    destinations::{destinations, Kind},
    read_query, read_results, Doc, DocLimits, FirstLayer, ResultsRead,
};

fn layer(engine: SearchEngine, html: &str) -> FirstLayer {
    let url = engine.search("garden design").unwrap();
    let doc = Doc::from_html(&url, html.as_bytes(), None, DocLimits::RESULTS).unwrap();
    match read_results(engine, None, &read_query("garden design").unwrap(), &doc) {
        ResultsRead::FirstLayer { layer } => layer,
        _ => panic!("expected results"),
    }
}
fn card(url: &str, title: &str) -> String {
    format!("<article><h2><a href='{url}'>{title}</a></h2></article>")
}

#[test]
fn engine_order_identity_video_and_site_diversity_survive_top_up() {
    for engine in [
        SearchEngine::Google,
        SearchEngine::Bing,
        SearchEngine::Brave,
        SearchEngine::DuckDuckGo,
    ] {
        let html = format!(
            "<main>{}<a href='https://youtu.be/abc'>Training video</a>{}{}{}{}{}</main>",
            card("https://news.example.com/first?utm_source=g", "First story"),
            card("https://news.example.com/first#skip", "Repeat"),
            card("https://example.com/second", "Second story"),
            card("https://another.com/", "https://untrusted.com/address"),
            card("https://blog.example.com/third", "Third story"),
            card("http://insecure.com/", "Refused")
        );
        let first = layer(engine, &html);
        let next = layer(
            engine,
            &format!(
                "<main>{}</main>",
                (0..20)
                    .map(|i| card(&format!("https://paper{i}.net/"), "Paper"))
                    .collect::<String>()
            ),
        );
        let items = destinations(&first, Some(&next));
        assert_eq!(items.len(), 20);
        assert_eq!(items[0].id.as_str(), "3bff198032db4d0c");
        assert_eq!(items[1].kind, Kind::Video);
        assert!(items[0].sublinks.iter().any(|s| s.title == "Third story"));
        assert_eq!(items[2].title, "another.com");
        assert_eq!(items.iter().filter(|d| d.site == "example.com").count(), 1);
        assert!(items
            .iter()
            .enumerate()
            .all(|(i, d)| d.rank as usize == i && d.url.scheme() == "https"));
        assert!(destinations(&first, Some(&next))
            .iter()
            .zip(items)
            .all(|(l, r)| l.id == r.id));
    }
}
#[test]
fn sponsored_generated_and_engine_results_never_enter_the_map() {
    for engine in [
        SearchEngine::Google,
        SearchEngine::Bing,
        SearchEngine::Brave,
        SearchEngine::DuckDuckGo,
    ] {
        let html = format!(
            "<main><div data-type='ad'>{}</div><div aria-label='AI overview'>{}</div>{}{}</main>",
            card("https://ad.com/", "Promoted"),
            card("https://generated.com/", "Summary"),
            card(engine.search("other").unwrap().as_str(), "Search"),
            card("https://news.com/story", "A story")
        );
        let items = destinations(&layer(engine, &html), None);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].host, "news.com");
    }
}

#[test]
fn engine_sitelinks_appear_as_native_links() {
    let text = include_str!("fixtures/first-layer.html");
    let results = layer(SearchEngine::Google, text);
    let list = destinations(&results, None);
    assert!(list
        .iter()
        .any(|item| item.sublinks.iter().any(|s| s.title == "Pricing")));
    assert!(list.iter().all(|item| item.sublinks.len() <= 4));
}

#[test]
fn the_names_of_links_are_no_passage() {
    let row = |passage: &str| {
        let links: String = [
            "Opening hours of the garden",
            "Tickets",
            "Plan of the paths",
        ]
        .iter()
        .enumerate()
        .map(|(i, name)| format!("<a href='https://garden.example/{i}'>{name}</a>"))
        .collect();
        let html = format!(
            "<main><article><h2><a href='https://garden.example/'>The garden</a></h2>\
             <p>{passage}</p>{links}</article></main>"
        );
        layer(SearchEngine::Google, &html).organic[0]
            .snippet
            .clone()
    };
    assert_eq!(row(""), None);
    let said = "A garden with nine rooms, open all year.";
    assert_eq!(row(said).as_deref(), Some(said));
}

#[test]
fn recorded_engines_agree_on_destination_ids_and_ranks() {
    for (engine, html) in [
        (
            SearchEngine::Google,
            include_str!("fixtures/search/google.html"),
        ),
        (
            SearchEngine::Bing,
            include_str!("fixtures/search/bing.html"),
        ),
        (
            SearchEngine::Brave,
            include_str!("fixtures/search/brave.html"),
        ),
        (
            SearchEngine::DuckDuckGo,
            include_str!("fixtures/search/duckduckgo.html"),
        ),
    ] {
        let items = destinations(&layer(engine, html), None);
        let ranked: Vec<_> = items
            .iter()
            .map(|d| (d.rank, d.id.as_str(), d.host.as_str()))
            .collect();
        assert_eq!(
            ranked,
            [
                (0, "912b585ca550a647", "tokio.rs"),
                (1, "8993098d6d11161e", "rust-lang.github.io"),
                (2, "1f40db29501d265d", "async.rs")
            ]
        );
    }
}

#[test]
fn a_full_first_page_keeps_its_sites_and_folds_later_hits_into_their_site() {
    let mut html = (0..19)
        .map(|i| card(&format!("https://source{i}.org/page"), "Source"))
        .collect::<String>();
    html.push_str(&card("https://shop.source0.org/desks", "Desks"));
    let items = destinations(
        &layer(SearchEngine::Brave, &format!("<main>{html}</main>")),
        None,
    );
    assert_eq!(items.len(), 19);
    assert_eq!(items[0].sublinks[0].title, "Desks");
    assert_eq!(items.last().unwrap().host, "source18.org");
}

#[test]
fn ranked_pages_displace_sitelinks_across_results_pages_at_the_public_suffix_boundary() {
    let first = layer(SearchEngine::Brave, "<main><article><h2><a href='https://shop.acme.co.uk/'>Shop</a></h2><a href='https://shop.acme.co.uk/a'>A</a><a href='https://shop.acme.co.uk/b'>B</a><a href='https://shop.acme.co.uk/c'>C</a><a href='https://shop.acme.co.uk/d'>D</a></article></main>");
    let hits = [
        ("https://other.co.uk", "Unrelated"),
        ("https://shop.acme.co.uk/b?utm_source=p", "Ranked B"),
        ("http://shop.acme.co.uk/bad", "Refused http"),
        ("https://shop.acme.co.uk:444/bad", "Refused port"),
        ("https://new.acme.co.uk/guide", "Guide"),
        ("https://a.github.io/", "First tenant"),
        ("https://b.github.io/", "Second tenant"),
        ("https://acme.co.uk/desk", "Desk"),
        ("https://acme.co.uk/chair", "Chair"),
        ("https://acme.co.uk/overflow", "Overflow"),
    ];
    let html = hits
        .iter()
        .map(|(url, title)| card(url, title))
        .collect::<String>();
    let next = layer(SearchEngine::Brave, &format!("<main>{html}</main>"));
    let list = destinations(&first, Some(&next));
    assert_eq!(
        list.iter().map(|d| d.site.as_str()).collect::<Vec<_>>(),
        ["acme.co.uk", "other.co.uk", "a.github.io", "b.github.io"]
    );
    assert_eq!(
        list[0]
            .sublinks
            .iter()
            .map(|s| s.title.as_str())
            .collect::<Vec<_>>(),
        ["Ranked B", "Guide", "Desk", "Chair"]
    );
}

#[test]
fn a_site_section_is_named_by_its_own_words_never_by_the_site_or_a_sentence() {
    let html = format!(
        "<main>{}{}{}{}{}{}{}{}</main>",
        card(
            "https://www.nvidia.com/en-us/",
            "World Leader in AI Computing | NVIDIA"
        ),
        card("https://www.nvidia.com/en-us/home/", "Home"),
        card(
            "https://www.nvidia.com/en-us/drivers/",
            "Download The Official NVIDIA Drivers | NVIDIA"
        ),
        card("https://www.nvidia.com/en-us/geforce/", "NVIDIA - GeForce"),
        card(
            "https://www.nvidia.com/en-us/about/2024/our-story-so-far.html",
            "The long story of how it all began"
        ),
        card(
            "https://www.nvidia.com/en-us/gpu/",
            "Graphics Cards by GeForce for every gamer"
        ),
        card(
            "https://www.nvidia.co.uk/drivers/",
            "Drivers - Download NVIDIA Drivers"
        ),
        card(
            "https://www.nvidia.in/drivers/",
            "Drivers - Download NVIDIA Drivers"
        ),
    );
    let items = destinations(&layer(SearchEngine::Brave, &html), None);
    let labels: Vec<_> = items[0].sublinks.iter().map(|s| s.title.as_str()).collect();
    assert_eq!(
        labels,
        [
            "Drivers",
            "GeForce",
            "The long story of how it all began",
            "GPU"
        ]
    );
    assert_eq!(
        items.len(),
        2,
        "a brand's same page in another country is one destination"
    );
    assert_eq!(items[1].site, "nvidia.co.uk");
}

#[test]
fn videos_and_threads_on_one_platform_stay_apart() {
    let html = format!(
        "<main>{}{}{}{}</main>",
        card(
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
            "First review"
        ),
        card(
            "https://www.youtube.com/watch?v=QCiB-zVlys4",
            "Second review"
        ),
        card(
            "https://www.reddit.com/r/hardware/comments/a/one/",
            "One thread"
        ),
        card(
            "https://www.reddit.com/r/hardware/comments/b/two/",
            "Another thread"
        ),
    );
    let items = destinations(&layer(SearchEngine::Brave, &html), None);
    assert_eq!(items.len(), 4);
    assert!(items.iter().all(|item| item.sublinks.is_empty()));
}

#[test]
fn an_engine_cut_title_loses_its_ellipsis_only() {
    let html = format!(
        "<main>{}{}{}</main>",
        card(
            "https://finance.yahoo.com/quote/NVDA/",
            "NVIDIA Corporation (NVDA) Stock Price, News, Quote & History - Yahoo ..."
        ),
        card("https://acme.com/", "Acme Inc."),
        card("https://example.com/", "Wait for it…"),
    );
    let items = destinations(&layer(SearchEngine::Brave, &html), None);
    let titles: Vec<_> = items.iter().map(|d| d.title.as_str()).collect();
    assert_eq!(
        titles,
        [
            "NVIDIA Corporation (NVDA) Stock Price, News, Quote & History - Yahoo",
            "Acme Inc.",
            "Wait for it"
        ]
    );
}
