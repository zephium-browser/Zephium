use zephium_core::search::SearchEngine::{self, DuckDuckGo, Google};
use zephium_search::*;

struct Page(&'static str);

impl ResultsSource for Page {
    fn load(&self, url: url::Url) -> Reading<std::result::Result<ResultsPage, PageFailure>> {
        let html = self.0.into();
        Box::pin(async move {
            Ok(ResultsPage {
                url,
                html,
                truncated: false,
            })
        })
    }
}

macro_rules! fixture {
    ($file:literal) => {
        include_str!(concat!("../../zephium-map/tests/fixtures/", $file, ".html"))
    };
}

async fn read(engine: SearchEngine, html: &'static str, request: Request) -> Result<Subject> {
    HiddenPage {
        engine,
        reader: &Page(html),
    }
    .search(request, Access::Private, |_| {})
    .await
}

#[tokio::test]
async fn engine_pages_distinguish_results_pictures_walls_and_empty_searches() {
    for (engine, results, pictures, challenge, none) in [
        (
            DuckDuckGo,
            fixture!("search/duckduckgo"),
            fixture!("results/duckduckgo-pictures"),
            fixture!("search/duckduckgo-anomaly"),
            fixture!("search/duckduckgo-none"),
        ),
        (
            Google,
            fixture!("search/google"),
            fixture!("search/google-pictures"),
            fixture!("search/google-sorry"),
            fixture!("search/google-none"),
        ),
    ] {
        let ordinary = || Request::new("rust async runtime", Mode::Everything);
        let found = read(engine, results, ordinary()).await.unwrap();
        assert!(found.at_address("https://tokio.rs/").is_some());
        assert!(found.at_address("https://async.rs/").is_some());
        let mut images = Request::new("coast", Mode::Everything);
        images.parts = vec![Kind::Image];
        let found = read(engine, pictures, images).await.unwrap();
        assert_eq!(
            found.hits().len(),
            if engine == DuckDuckGo { 3 } else { 2 },
            "{engine:?}"
        );
        let shore = &found
            .at_address("https://coast.example.org/walk")
            .unwrap()
            .first
            .item;
        let src = &shore.picture.as_ref().unwrap().url;
        let zephium_core::product::Open::Page { url, title } = found.image_link(&shore.id).unwrap()
        else {
            panic!("expected a source page");
        };
        assert_eq!(url, shore.url.as_str());
        assert_ne!(url, src.as_str());
        assert_eq!(title, shore.title);
        if engine == DuckDuckGo {
            assert_eq!(src.host_str(), Some("external-content.duckduckgo.com"));
            assert_eq!(src.path(), "/iu/");
            let cliff = &found
                .at_address("https://cliffs.example.org/page")
                .unwrap()
                .first
                .item;
            assert_eq!(cliff.title, "Coastal cliffs");
            assert_eq!(cliff.site.name, "cliffs.example.org");
            let size = cliff.picture.as_ref().unwrap();
            assert_eq!((size.width, size.height), (Some(1200), Some(749)));
        } else {
            assert_eq!(src.path(), "/shore.jpg");
        }
        assert!(matches!(
            read(engine, challenge, ordinary()).await,
            Err(Error::Wall(Wall::Challenge))
        ));
        assert!(matches!(
            read(engine, "<main><h1>Sign in</h1></main>", ordinary()).await,
            Err(Error::Wall(Wall::LoginRequired))
        ));
        assert!(read(engine, none, ordinary())
            .await
            .unwrap()
            .hits()
            .is_empty());
    }
    assert!(matches!(
        read(
            Google,
            fixture!("search/google-consent"),
            Request::new("rust", Mode::Everything)
        )
        .await,
        Err(Error::Wall(Wall::Consent))
    ));
    for (address, wall) in [
        ("https://consent.google.com/m", PageFailure::Consent),
        ("https://www.google.com/sorry/index", PageFailure::Challenge),
        (
            "https://accounts.google.com/signin",
            PageFailure::LoginRequired,
        ),
        (
            "https://www.google.com/search?q=changed",
            PageFailure::External,
        ),
    ] {
        assert_eq!(
            check_results_url(Google, &address.parse().unwrap(), "rust"),
            Err(wall)
        );
    }
}

#[tokio::test]
async fn the_subject_keeps_its_own_links_and_independent_media() {
    let found = read(
        DuckDuckGo,
        fixture!("first-layer"),
        Request::new("acme", Mode::Everything),
    )
    .await
    .unwrap();
    let story = Story::new(&found, &Details::default());
    assert_eq!(
        story.about.url.as_ref().unwrap().host_str(),
        Some("acme.com")
    );
    assert!(story.about.parts.iter().any(|p| p.name == "Pricing"));
    assert!(story.about.places.is_empty());
    let home = story.about.url.clone().unwrap();
    let html = br#"<nav>
        <a href="https://x.com/acme">Follow</a>
        <a href="https://github.com/acme">Code</a>
        <a href="https://discord.gg/inviteCode">Chat</a>
        <a href="https://youtube.com/@acme">Watch</a>
        <a href="https://instagram.com/acme">Pictures</a>
        <a href="https://linkedin.com/company/acme">Company</a>
        <a href="/login">Log in</a>
        <a href="/pricing">Plans</a>
    </nav>"#;
    let doc =
        zephium_map::Doc::from_html(&home, html, None, zephium_map::DocLimits::SITE_PAGE).unwrap();
    let mut story = story;
    story.fill_page(&home, Some(&detail(&doc)));
    let mut accounts: Vec<_> = story.about.places.iter().map(|p| p.name.as_str()).collect();
    accounts.sort_unstable();
    assert_eq!(
        accounts,
        ["Discord", "GitHub", "Instagram", "LinkedIn", "X", "YouTube"]
    );
    assert_eq!(
        story
            .about
            .parts
            .iter()
            .filter(|p| p.name == "Pricing")
            .count(),
        1
    );
    assert!(story
        .about
        .places
        .iter()
        .any(|p| p.url.host_str() == Some("x.com")));
    assert!(story.branch(Topic::Videos).is_some());
    assert!(found
        .hits()
        .iter()
        .any(|h| h.first.item.kind == Kind::Image));
    let found = read(
        Google,
        fixture!("engine-groups"),
        Request::new("timer", Mode::Everything),
    )
    .await
    .unwrap();
    assert_eq!(
        found
            .at_address("https://sample.example/guide")
            .unwrap()
            .first
            .item
            .text
            .as_deref(),
        Some("The reset switch clears the saved timer.")
    );
    assert!(Story::new(&found, &Details::default())
        .branch(Topic::Discussions)
        .is_some());
}

#[tokio::test]
async fn late_prices_and_pictures_never_change_a_slot_or_start_more_reads() {
    let found = read(
        Google,
        fixture!("results/google"),
        Request::new("rust async runtime", Mode::Everything),
    )
    .await
    .unwrap();
    use zephium_core::product::{CardId, Intent};
    let Intent::SearchFinished { results, .. } = found.archive(CardId::generate()).unwrap() else {
        panic!()
    };
    let restored = Subject::restore("rust async runtime", &results).unwrap();
    assert_eq!(restored.engine(), Some(Google));
    assert!(Story::new(&restored, &Details::default()).wants.len() <= 5);
    let mut story = Story::new(&found, &Details::default());
    let slots = |s: &Story| {
        s.branches
            .iter()
            .flat_map(|b| {
                b.entries
                    .iter()
                    .enumerate()
                    .map(|(i, e)| (b.topic, i, e.id.clone(), e.url.clone()))
            })
            .collect::<Vec<_>>()
    };
    let before = slots(&story);
    let wanted = story.wants.clone();
    assert!(!wanted.is_empty() && wanted.len() <= 5);
    let picture = Picture {
        url: "https://images.example.org/cover.jpg".parse().unwrap(),
        width: Some(640),
        height: Some(480),
        shape: None,
    };
    let price = Money {
        amount: "12".into(),
        currency: "USD".into(),
    };
    let detail = Detail {
        picture: Some(picture),
        price: Some(price.clone()),
        rating: Some((46, None)),
        ..Default::default()
    };
    for url in wanted.iter().rev() {
        story.fill_page(url, Some(&detail));
        assert_eq!(slots(&story), before);
        assert_eq!(story.wants, wanted);
    }
    let entry = story
        .branches
        .iter()
        .flat_map(|b| &b.entries)
        .find(|e| e.price.is_some())
        .unwrap();
    assert_eq!(entry.price.as_ref(), Some(&price));
    assert_eq!(entry.rating, Some((46, None)));
    assert!(!entry.pictures.is_empty());
}

#[tokio::test]
async fn the_two_tabs_extend_the_original_in_order_and_a_wall_is_local() {
    struct Tab(&'static str, &'static str);
    impl ResultsSource for Tab {
        fn load(&self, url: url::Url) -> Reading<std::result::Result<ResultsPage, PageFailure>> {
            assert_eq!(url.query(), Some(self.0));
            Page(self.1).load(url)
        }
    }
    for (engine, images, videos, pictures, films) in [
        (
            Google,
            "q=coast&udm=2",
            "q=coast&udm=7",
            fixture!("results/google-pictures"),
            fixture!("results/google-videos"),
        ),
        (
            DuckDuckGo,
            "q=coast&ia=images&iax=images",
            "q=coast&ia=videos&iax=videos",
            fixture!("results/duckduckgo-pictures"),
            fixture!("results/duckduckgo-videos"),
        ),
    ] {
        let web = read(
            engine,
            "<main><article><h2><a href='https://coast.org/'>Coast</a></h2></article></main>",
            Request::new("coast", Mode::Everything),
        )
        .await
        .unwrap();
        assert_eq!(web.hits().len(), 1);
        let wall = HiddenPage {
            engine,
            reader: &Tab(images, fixture!("search/google-sorry")),
        };
        assert!(matches!(
            wall.media(&web, Kind::Image).await,
            Err(Error::Wall(Wall::Challenge))
        ));
        let page = HiddenPage {
            engine,
            reader: &Tab(videos, films),
        };
        let video = page.media(&web, Kind::Video).await.unwrap();
        let count = if engine == Google { 2 } else { 3 };
        assert_eq!(video.hits().len(), 1 + count);
        let tab = HiddenPage {
            engine,
            reader: &Tab(images, pictures),
        };
        let illustrated = tab.media(&web, Kind::Image).await.unwrap();
        let full = page.media(&illustrated, Kind::Video).await.unwrap();
        assert_eq!(full.hits().len(), 1 + 2 * count);
        let other_order = tab
            .read_tab(&web, Kind::Image)
            .await
            .unwrap()
            .extend(&video)
            .unwrap();
        assert_eq!(other_order.hits().len(), full.hits().len());
        for hit in full.hits() {
            let item = &hit.first.item;
            assert_eq!(other_order.find(&item.id).unwrap().first.item.url, item.url);
        }
        assert!(full.at_address("https://coast.example.org/dunes").is_some());
        assert_eq!(web.hits()[0].first.item.id, full.hits()[0].first.item.id);
        let mut story = Story::new(&full, &Details::default());
        assert_eq!(story.branch(Topic::Videos).unwrap().entries.len(), count);
        assert_eq!(
            story.branch(Topic::Pictures).unwrap().entries.len(),
            count - 1
        );
        let src = &story.about.pictures[0].url;
        assert_eq!(
            src.path(),
            if engine == Google {
                "/shore.jpg"
            } else {
                "/iu/"
            }
        );
        let clips = &story.branch(Topic::Videos).unwrap().entries;
        if engine == DuckDuckGo {
            assert_eq!(clips[2].title, "I Need a Holiday");
            assert_eq!(clips[2].seconds, Some(734));
            assert_eq!(clips[2].when.as_deref(), Some("1mo"));
            assert_eq!(clips[2].views.as_deref(), Some("19K views"));
            assert_eq!(clips[2].source.as_deref(), Some("YouTube"));
        }
        assert_eq!(clips[0].title, "5 Best Shore Walks");
        assert_eq!(clips[0].seconds, Some(515));
        assert_eq!(clips[0].source.as_deref(), Some("Coast TV"));
        assert_eq!(clips[0].when.as_deref(), Some("1 day ago"));
        assert_eq!(clips[1].title, "Dunes from above");
        assert_eq!(
            clips[1].seconds,
            Some(if engine == Google { 4334 } else { 882 })
        );
        // A keyword in a third-party address cannot vouch for a photograph.
        story.select_pictures(&full, &Details::default());
        assert!(story
            .branch(Topic::Videos)
            .unwrap()
            .entries
            .iter()
            .all(|e| e.pictures.is_empty()));
        assert!(story
            .branch(Topic::Pictures)
            .unwrap()
            .entries
            .iter()
            .filter(|e| e.title.starts_with("Dunes"))
            .all(|e| e.pictures.is_empty()));
    }
}

#[tokio::test]
async fn the_maker_keeps_its_pages_and_the_shops_and_forums_stand_apart() {
    let found = read(
        Google,
        include_str!("fixtures/camera.html"),
        Request::new("sony a7c ii", Mode::Everything),
    )
    .await
    .unwrap();
    let story = Story::new(&found, &Details::default());
    assert_eq!(
        story.about.url.as_ref().unwrap().host_str(),
        Some("electronics.sony.com")
    );
    assert_eq!(story.about.name, "Sony a7C II");
    assert!(story
        .about
        .parts
        .iter()
        .all(|p| p.url.path() != "/previous"));
    assert!(story.about.parts.iter().any(|p| p.name == "Manual"));
    assert!(story
        .about
        .parts
        .iter()
        .any(|p| p.url.host_str() == Some("en.wikipedia.org")));
    assert_eq!(story.branch(Topic::Shops).unwrap().entries.len(), 2);
    assert_eq!(story.branch(Topic::Discussions).unwrap().entries.len(), 2);
    let views = &story.branch(Topic::Views).unwrap().entries;
    assert_eq!(views.len(), 2);
    assert_eq!(views[1].url.as_ref().unwrap().path(), "/previous");
    assert_eq!(views[0].when.as_deref(), Some("May 12, 2026"));
    assert_eq!(
        views[0].text.as_deref(),
        Some("A city full of detail in a pocket-sized camera.")
    );
}

#[tokio::test]
async fn search_titles_keep_the_subjects_spelling_and_the_questioners_words() {
    let camera = read(
        DuckDuckGo,
        include_str!("fixtures/camera.html"),
        Request::new("sony a7c ii", Mode::Everything),
    )
    .await
    .unwrap();
    let card = zephium_core::product::CardId::generate();
    let zephium_core::product::Intent::SearchFinished { results, .. } =
        camera.archive(card).unwrap()
    else {
        panic!()
    };
    let restored = Subject::restore("sony a7c ii", &results).unwrap();
    assert_eq!(restored.display_name(), "Sony a7C II");
    for (query, subject, expected) in [
        ("ada lovelace", "Ada Lovelace", "Ada Lovelace"),
        (
            "who is ada lovelace?",
            "Ada Lovelace",
            "Who is ada lovelace?",
        ),
        (
            "best espresso machine under 500",
            "Espresso Machine",
            "Best espresso machine under 500",
        ),
        ("¿cuándo abre?", "Museo", "¿Cuándo abre?"),
        ("iphone", "iPhone", "iPhone"),
        ("kyoto", "", "Kyoto"),
    ] {
        assert_eq!(search_name(query, subject), expected);
    }
}

#[tokio::test]
async fn an_official_page_does_not_inherit_its_namesakes_description() {
    let found = read(
        DuckDuckGo,
        r#"<main>
        <article><h2><a href="https://linear.app/">Linear</a></h2><p>Work together on product development.</p></article>
        <article><h2><a href="https://en.wikipedia.org/wiki/Linear_(group)">Linear (group)</a></h2><p>Linear is an American freestyle pop group.</p></article>
        <article><h2><a href="https://www.merriam-webster.com/dictionary/linear">Linear Definition &amp; Meaning | Merriam-Webster</a></h2></article>
        <article><h2><a href="https://math.example.org/lesson">Linear algebra and equations</a></h2></article>
    </main>"#,
        Request::new("Linear", Mode::Everything),
    )
    .await
    .unwrap();
    let story = Story::new(&found, &Details::default());
    assert!(story.about.official);
    assert_eq!(
        story.about.text.as_deref(),
        Some("Work together on product development.")
    );
    assert_eq!(story.branch(Topic::Other).unwrap().entries.len(), 3);
    assert!(story.branch(Topic::Views).is_none());
}

#[tokio::test]
async fn a_maker_spelling_and_generation_control_the_model_and_its_prices() {
    let found = read(
        DuckDuckGo,
        r#"<main>
        <article><h2><a href="https://electronics.sony.com/camera">Sony Alpha 7C II - Full-frame interchangeable lens camera</a></h2><p>Compact and lightweight.</p></article>
        <article><h2><a href="https://www.amazon.com/dp/camera">Sony a7C II mirrorless camera</a></h2></article>
        <article><h2><a href="https://www.bhphotovideo.com/c/camera">Sony a7C II camera</a></h2></article>
        <article><h2><a href="https://www.bestbuy.com/old">Sony a7C camera</a></h2></article>
    </main>"#,
        Request::new("sony a7c II", Mode::Everything),
    )
    .await
    .unwrap();
    let mut story = Story::new(&found, &Details::default());
    assert!(story.about.model && story.about.official);
    assert_eq!(
        story.about.text.as_deref(),
        Some("Full-frame interchangeable lens camera")
    );
    let image = Picture {
        url: "https://electronics.sony.com/camera.jpg".parse().unwrap(),
        width: Some(640),
        height: Some(480),
        shape: None,
    };
    let mut details = Details::default();
    for (n, hit) in found.hits().iter().enumerate() {
        let detail = Detail {
            price: Some(Money {
                currency: "USD".into(),
                amount: ["900", "800", "950", "400"][n].into(),
            }),
            rating: Some((47, None)),
            picture: (n == 0).then(|| image.clone()),
            ..Default::default()
        };
        story.fill_page(&hit.first.item.url, Some(&detail));
        details.insert(hit.first.item.url.clone(), Some(detail));
    }
    assert!(
        story.about.facts.iter().any(|(_, v)| v == "$800 – $950"),
        "{:?}",
        story.about.facts
    );
    story.select_pictures(&found, &details);
    assert_eq!(
        story.about.pictures.first().map(|p| &p.url),
        Some(&image.url)
    );
    let end = story.about.end.unwrap();
    assert!(end.contains("4.7") && end.contains("electronics.sony.com"));
    // The maker refused the read. The seller's product, not its organisation
    // logo, can still illustrate the card. Do not mix in the older model.
    let mut story = Story::new(&found, &Details::default());
    let mut details = Details::default();
    let maker = story.about.url.clone().unwrap();
    story.fill_page(&maker, None);
    details.insert(maker, None);
    let shop = &found.hits()[1].first.item.url;
    let html = br#"<title>Store</title><script type="application/ld+json">
    [{"@type":"Organization","image":"/logo.png"},
    {"@type":"Product","name":"Sony Alpha 7C II","image":{"url":"/camera.jpg"},
    "offers":{"priceCurrency":"USD","price":"899"},
    "aggregateRating":{"ratingValue":4.8,"ratingCount":30}}]</script>"#;
    let page =
        zephium_map::Doc::from_html(shop, html, None, zephium_map::DocLimits::SITE_PAGE).unwrap();
    let product = detail(&page);
    let mut wrong = product.clone();
    wrong.title = Some("Sony a7C".into());
    story.fill_page(shop, Some(&wrong));
    assert!(story.about.pictures.is_empty());
    story.fill_page(shop, Some(&product));
    details.insert(shop.clone(), Some(product));
    story.select_pictures(&found, &details);
    assert_eq!(story.about.pictures[0].url.path(), "/camera.jpg");
    assert!(story.about.facts.iter().any(|(_, v)| v == "$899"));
    assert!(story.about.facts.iter().any(|(_, v)| v.contains("4.8")));
}

#[tokio::test]
async fn localized_query_and_incomplete_snippets_do_not_become_names() {
    let found = read(DuckDuckGo, r#"<main>
        <article><h2><a href="https://ardia.dev/">Ardia - Room to browse</a></h2></article>
        <article><h2><a href="https://github.com/owner/ardia">GitHub - owner/ardia: Free, open-source browser with ...</a></h2>
        <p>We would like to show you a description here but the site won't allow us.</p></article>
        <article><h2><a href="https://example.org/review">Ardia and ...</a></h2>
        <p>Hier sollte eine Beschreibung angezeigt werden, diese Seite lässt dies jedoch nicht zu.</p></article>
    </main>"#, Request::new("przeglądarka Ardia", Mode::Everything)).await.unwrap();
    let mut story = Story::new(&found, &Details::default());
    assert_eq!(story.about.name, "Ardia");
    assert!(story.about.official);
    let url = &found.hits()[2].first.item.url;
    story.fill_page(
        url,
        Some(&Detail {
            title: Some("Ardia and its sidebar".into()),
            ..Default::default()
        }),
    );
    let entries = &story.branch(Topic::Views).unwrap().entries;
    assert_eq!(entries[0].title, "owner/ardia");
    assert_eq!(entries[1].title, "Ardia and its sidebar");
    assert!(entries.iter().all(|e| e.text.is_none()));
}

#[tokio::test]
async fn only_an_unreadable_first_page_gets_a_second_chance() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    struct Filling(AtomicUsize, &'static str);
    impl ResultsSource for Filling {
        fn load(&self, url: url::Url) -> Reading<std::result::Result<ResultsPage, PageFailure>> {
            let first = self.0.fetch_add(1, Ordering::Relaxed) == 0;
            Page(if first {
                self.1
            } else {
                r#"<main>
                <h2><a href="https://one.example/">First</a></h2>
                <h2><a href="javascript:void(0)">Bad</a></h2>
                <h2><a href="https://two.example/">Last</a></h2></main>"#
            })
            .load(url)
        }
    }
    for (engine, html, tries) in [
        (DuckDuckGo, "<main>Loading</main>", 2),
        (DuckDuckGo, fixture!("search/duckduckgo-anomaly"), 1),
        (Google, "<!--settled--><main>Unknown layout</main>", 1),
    ] {
        let reader = Filling(AtomicUsize::new(0), html);
        let result = HiddenPage {
            reader: &reader,
            engine,
        }
        .search(
            Request::new("example", Mode::Everything),
            Access::Private,
            |_| {},
        )
        .await;
        assert_eq!(reader.0.load(Ordering::Relaxed), tries);
        if tries == 2 {
            assert_eq!(result.unwrap().hits().len(), 2);
        } else if engine == Google {
            assert!(matches!(result, Err(Error::Wall(Wall::Unreadable))));
        } else {
            assert!(matches!(result, Err(Error::Wall(Wall::Challenge))));
        }
    }
}

#[tokio::test]
async fn session_navigation_is_neither_a_preview_nor_a_saved_address() {
    use zephium_core::product::{CardId, Intent};
    const HTML: &str = r#"<main>
        <article><h2><a href="/goto?url=CAESfirst&amp;gsessionid=abc" data-result-site="Library" data-result-address="library.example › books">The complete collection of books</a></h2></article>
        <article><h2><a href="/goto?url=CAESother" data-result-site="Library" data-result-address="library.example › editions">The complete collection of books</a></h2></article>
        <article><h2><a href="/goto?url=CAESthird" data-result-direct="https://library.org/index">Index</a></h2></article>
        <article><h2><a href="/goto?url=CAESpaid&amp;adurl=extra">Paid</a></h2></article>
        <article><h2><a href="/aclk?url=CAESpaid">Advertisement</a></h2></article>
        <article><h2><a href="/goto?url=CAESpaid" data-result-direct="https://www.googleadservices.com/aclk">Paid again</a></h2></article>
    </main>"#;
    let found = read(Google, HTML, Request::new("book", Mode::Everything))
        .await
        .unwrap();
    assert_eq!(found.hits().len(), 3);
    let story = Story::new(&found, &Details::default());
    assert!(!story.wants.iter().any(is_result_redirect));
    let entries = story
        .branches
        .iter()
        .flat_map(|b| &b.entries)
        .filter(|e| e.url.as_ref().is_some_and(is_result_redirect))
        .collect::<Vec<_>>();
    assert_eq!(entries.len(), 2);
    assert_ne!(entries[0].source, entries[1].source);
    let card = CardId::generate();
    assert!(matches!(
        found.keep(card, &[(&entries[0].id, None)]),
        Err(Error::Refused)
    ));
    let Intent::SearchFinished { results, .. } = found.archive(card).unwrap() else {
        panic!()
    };
    assert!(results.contains("library.org/index"));
    assert!(!results.contains("CAES") && !results.contains("gsessionid"));
}

#[test]
fn redirects_must_end_at_an_external_public_page() {
    for unsafe_url in [
        "file:///etc/hosts",
        "https://user@example.com",
        "https://localhost/",
        "https://127.0.0.1/",
        "https://www.google.com/goto?url=CAESagain",
        "https://consent.google.com/m",
        "https://www.google.com/aclk?url=https://example.com/",
        "https://www.googleadservices.com/",
        "https://example.com:8080/x",
    ] {
        assert!(result_destination(unsafe_url).is_none());
    }
    assert!(result_destination("https://www.rust-lang.org/learn#book").is_some());
}
