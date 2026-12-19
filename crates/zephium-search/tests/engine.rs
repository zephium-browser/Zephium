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
            fixture!("search/duckduckgo-pictures"),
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
        assert_eq!(found.hits().len(), 2);
        let shore = &found
            .at_address("https://coast.example.org/walk")
            .unwrap()
            .first
            .item;
        assert_eq!(shore.picture.as_ref().unwrap().url.path(), "/shore.jpg");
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
