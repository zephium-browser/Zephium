use zephium_core::search::SearchEngine;
use zephium_map::{
    read_query, read_results, results::ResultIcon, Doc, DocLimits, ResultsRead, Wall,
};

const ENGINES: [(SearchEngine, &str); 4] = [
    (
        SearchEngine::Google,
        include_str!("fixtures/results/google.html"),
    ),
    (
        SearchEngine::Bing,
        include_str!("fixtures/results/bing.html"),
    ),
    (
        SearchEngine::DuckDuckGo,
        include_str!("fixtures/results/duckduckgo.html"),
    ),
    (
        SearchEngine::Brave,
        include_str!("fixtures/results/brave.html"),
    ),
];

fn parse(engine: SearchEngine, html: &str) -> ResultsRead {
    parse_for(engine, "rust async runtime", html)
}

fn parse_for(engine: SearchEngine, query: &str, html: &str) -> ResultsRead {
    let doc = Doc::from_html(
        &engine.search(query).unwrap(),
        html.as_bytes(),
        None,
        DocLimits::RESULTS,
    )
    .unwrap();
    read_results(engine, None, &read_query(query).unwrap(), &doc)
}

#[test]
fn scoped_engine_pages_keep_titles_destinations_descriptions_and_icon_provenance() {
    for (engine, html) in ENGINES {
        let ResultsRead::FirstLayer { layer } = parse(engine, html) else {
            panic!("{engine:?}")
        };
        let hit = &layer.organic[0];
        assert_eq!(hit.title, "Tokio - An asynchronous Rust runtime");
        assert_eq!(hit.url.as_str(), "https://tokio.rs/");
        assert!(hit.snippet.as_deref().unwrap().contains("non-blocking I/O"));
        if engine != SearchEngine::DuckDuckGo {
            assert_eq!(hit.brand.site.as_deref(), Some("Tokio"));
        }
        let ResultIcon::Source(icon) = &hit.brand.icon else {
            panic!("{engine:?}")
        };
        match engine {
            SearchEngine::Google | SearchEngine::Bing => assert_eq!(icon.scheme(), "data"),
            SearchEngine::DuckDuckGo => assert_eq!(icon.host_str(), Some("icons.duckduckgo.com")),
            SearchEngine::Brave => assert_eq!(icon.host_str(), Some("imgs.search.brave.com")),
            _ => unreachable!(),
        }
        assert!(layer
            .organic
            .iter()
            .any(|r| r.url.as_str() == "https://async.rs/"));
        assert!(layer.organic.iter().all(|r| matches!(
            r.url.host_str(),
            Some("tokio.rs" | "rust-lang.github.io" | "async.rs")
        )));
    }
}

#[test]
fn each_engine_distinguishes_empty_malformed_and_person_only_pages() {
    for (engine, _) in ENGINES {
        for (html, expected) in [
            ("<main></main>", Wall::Unreadable),
            (
                "<main><article><h2><a href='javascript:void(0)'>Bad result</a>",
                Wall::Unreadable,
            ),
            ("<main>No results found</main>", Wall::NoResults),
            ("<main><p>Verify you are human</p></main>", Wall::Challenge),
            (
                "<main><p>Before you continue, accept all cookies</p></main>",
                Wall::Consent,
            ),
        ] {
            assert!(
                matches!(parse(engine, html), ResultsRead::Wall { wall } if wall == expected),
                "{engine:?} {expected:?}"
            );
        }
    }
}

#[test]
fn whoever_asks_about_cookies_has_not_met_a_wall() {
    let asked = "analytics without cookie consent";
    let page = |body: &str| {
        let html = format!("<title>{asked} at an engine</title><main>{body}</main>");
        parse_for(SearchEngine::DuckDuckGo, asked, &html)
    };
    // The page is on its way and says only what was asked.
    let wall = |read, expected| matches!(read, ResultsRead::Wall { wall } if wall == expected);
    assert!(wall(page(""), Wall::Unreadable));
    assert!(wall(page("<p>Before you continue</p>"), Wall::Consent));
}

#[test]
fn a_mark_comes_from_either_address_of_its_engine() {
    for host in ["icons", "external-content"] {
        let icon = format!("https://{host}.duckduckgo.com/ip3/www.reddit.com.ico");
        let html = format!("<main><article><h2><a href='https://www.reddit.com/r/rust/' data-result-icon='{icon}'>Rust on Reddit</a></h2></article></main>");
        let ResultsRead::FirstLayer { layer } = parse(SearchEngine::DuckDuckGo, &html) else {
            panic!()
        };
        assert!(
            matches!(&layer.organic[0].brand.icon, ResultIcon::Source(url) if url.as_str() == icon)
        );
    }
}

#[test]
fn mismatched_hosts_svg_and_oversize_engine_icons_do_not_enable_fallback() {
    for (engine, icon) in [
        (
            SearchEngine::DuckDuckGo,
            "https://icons.duckduckgo.com/ip3/unrelated.com.ico",
        ),
        (
            SearchEngine::DuckDuckGo,
            "https://external-content.duckduckgo.com/ip3/unrelated.com.ico",
        ),
        (
            SearchEngine::DuckDuckGo,
            "https://external-content.duckduckgo.com/iu/?u=www.reddit.com.ico",
        ),
        (
            SearchEngine::Brave,
            "https://imgs.search.brave.com.evil.example/favicon",
        ),
        (SearchEngine::Google, "data:image/svg+xml;base64,PHN2Zz4="),
        (
            SearchEngine::Bing,
            &format!("data:image/png;base64,{}", "A".repeat(17000)),
        ),
    ] {
        let html = format!("<main><article><h2><a href='https://www.reddit.com/r/rust/' data-result-icon='{icon}'>Rust on Reddit</a></h2></article></main>");
        let ResultsRead::FirstLayer { layer } = parse(engine, &html) else {
            panic!()
        };
        assert_eq!(layer.organic[0].brand.icon, ResultIcon::Unavailable);
    }
}
