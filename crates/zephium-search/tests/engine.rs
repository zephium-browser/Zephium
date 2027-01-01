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

#[test]
fn a_page_that_is_open_counts_once_it_shows_what_was_asked_for() {
    let page = |url: &str, html: &str| ResultsPage {
        url: url.parse().unwrap(),
        html: html.into(),
        truncated: false,
    };
    let google = "https://www.google.com/search?q=rust";
    let rows = "<main><article><h3>Rust</h3></article></main>";
    for (engine, url, html, want) in [
        (Google, google, rows, Come::Whole),
        (
            Google,
            google,
            "<main><p>Before you continue</p></main>",
            Come::Nothing,
        ),
        // They looked for something else there, or are signing in.
        (
            Google,
            "https://www.google.com/search?q=go",
            rows,
            Come::Nothing,
        ),
        (
            Google,
            "https://accounts.google.com/signin?q=rust",
            rows,
            Come::Nothing,
        ),
        (
            DuckDuckGo,
            "https://duckduckgo.com/?q=rust",
            fixture!("search/duckduckgo"),
            Come::Whole,
        ),
        (
            DuckDuckGo,
            "https://duckduckgo.com/?q=rust",
            fixture!("search/duckduckgo-anomaly"),
            Come::Nothing,
        ),
    ] {
        assert_eq!(come_open(&page(url, html), engine, "rust"), want, "{url}");
    }
}

#[tokio::test]
async fn the_place_searched_for_stands_first_with_the_ways_into_it() {
    let found = read(
        DuckDuckGo,
        fixture!("first-layer"),
        Request::new("acme", Mode::Everything),
    )
    .await
    .unwrap();
    let sheet = Sheet::new(&found);
    assert!(sheet.official);
    assert_eq!(sheet.pages[0].url.host_str(), Some("acme.com"));
    assert!(sheet.jumps.iter().any(|j| j.name == "Pricing"));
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
}

#[tokio::test]
async fn a_kept_search_comes_back_as_the_same_sheet() {
    use zephium_core::product::{CardId, Intent};
    let query = "rust async runtime";
    let found = read(
        Google,
        fixture!("results/google"),
        Request::new(query, Mode::Everything),
    )
    .await
    .unwrap();
    let Intent::SearchFinished { results, .. } = found.archive(CardId::generate()).unwrap() else {
        panic!()
    };
    let restored = Subject::restore(query, &results).unwrap();
    assert_eq!(restored.engine(), Some(Google));
    let titles = |s: &Subject| {
        let sheet = Sheet::new(s);
        let titles = sheet.pages.iter().map(|p| p.title.clone());
        (sheet.name.clone(), titles.collect::<Vec<_>>())
    };
    assert!(!titles(&found).1.is_empty());
    assert_eq!(titles(&restored), titles(&found));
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
        let consent = HiddenPage {
            engine,
            reader: &Tab(images, "<main><p>Before you continue</p></main>"),
        };
        assert!(matches!(
            consent.spread(&web, Kind::Image).await,
            Err(Error::Wall(Wall::Consent))
        ));
        assert_eq!(web.spread_page(Kind::Image).unwrap().query(), Some(images));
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
        let sheet = Sheet::new(&full);
        let clips = &sheet.clips;
        assert_eq!(clips.len(), count);
        assert_eq!(clips[0].title, "5 Best Shore Walks");
        assert_eq!(clips[0].by, "Coast TV");
        assert_eq!(clips[0].when.as_deref(), Some("1 day ago"));
        assert_eq!(clips[1].title, "Dunes from above");
        assert!(sheet.shots.iter().all(|s| s.name.contains("oast")));
    }
}

#[tokio::test]
async fn a_tab_of_films_says_where_each_is_and_who_made_it() {
    let found = read(
        Google,
        "<main><article><h2><a href='https://coast.org/'>Coast</a></h2></article></main>",
        Request::new("coast", Mode::Everything),
    );
    let tab = HiddenPage {
        engine: Google,
        reader: &Page(
            "<main><article><h2><a href='/goto?url=CAESone' data-result-duration='24:37' \
             data-result-kind='video' data-result-line='YouTube · Shore Films · 2 months ago'>\
             The coast in 24 minutes</a></h2></article></main>",
        ),
    };
    let (all, _) = tab
        .spread(&found.await.unwrap(), Kind::Video)
        .await
        .unwrap();
    let clip = all.pieces[0].clip.as_ref().unwrap();
    assert_eq!((&*clip.site, &*clip.by), ("YouTube", "Shore Films"));
    assert_eq!(clip.when.as_deref(), Some("2 months ago"));
    assert_eq!(clip.length.as_deref(), Some("24:37"));
}

#[tokio::test]
async fn all_that_happened_of_late_is_read_where_the_engine_tells_it() {
    struct News(std::sync::Mutex<Option<String>>);
    impl ResultsSource for News {
        fn load(&self, url: url::Url) -> Reading<std::result::Result<ResultsPage, PageFailure>> {
            *self.0.lock().unwrap() = url.query().map(str::to_owned);
            Page(concat!(
                "<main><article><h2><a href='/goto?url=CAESone' data-result-kind='story' ",
                "data-result-still='data:image/jpeg;base64,/9j/4AAQSkZJRgABAQ=='>",
                "The coast moves back a metre</a></h2></article></main><!--answers:[",
                r#"{"kind":"story","title":"The coast moves back a metre","#,
                r#""publisher":"The Shore","published":"16 hours ago","#,
                r#""url":"/goto?url=CAESone"},"#,
                r#"{"kind":"story","title":"New walls against the sea","#,
                r#""publisher":"Coast","url":"https://coast.org/news/walls"}]-->"#,
            ))
            .load(url)
        }
    }
    const WEB: &str =
        "<main><article><h2><a href='https://coast.org/'>Coast</a></h2></article></main>";
    let coast = |engine| read(engine, WEB, Request::new("coast", Mode::Everything));
    let (found, elsewhere) = (coast(Google).await, coast(DuckDuckGo).await);
    let (found, elsewhere) = (found.unwrap(), elsewhere.unwrap());
    let reader = News(std::sync::Mutex::default());
    let page = |engine| HiddenPage {
        engine,
        reader: &reader,
    };
    let (all, after) = page(Google).spread(&found, Kind::News).await.unwrap();
    assert_eq!(reader.0.lock().unwrap().take().unwrap(), "q=coast&tbm=nws");
    let clip = |i: usize| all.pieces[i].clip.as_ref().unwrap();
    assert_eq!(all.pieces.len(), 2);
    // The small picture beside a row belongs to what is told there.
    assert!(clip(0).picture.is_some() && clip(1).picture.is_none());
    assert_eq!(clip(0).title, "The coast moves back a metre");
    assert_eq!(clip(0).site, "The Shore");
    assert_eq!(clip(0).when.as_deref(), Some("16 hours ago"));
    assert_eq!(clip(1).title, "New walls against the sea");
    assert_eq!(after.hits().len(), found.hits().len());
    // The other one has no such page, and is not asked.
    let none = page(DuckDuckGo).spread(&elsewhere, Kind::News).await;
    assert!(none.is_err() && reader.0.lock().unwrap().is_none());
}

#[tokio::test]
async fn pages_keep_the_engines_order_and_say_when_they_were_written() {
    let found = read(
        Google,
        include_str!("fixtures/camera.html"),
        Request::new("sony a7c ii", Mode::Everything),
    )
    .await
    .unwrap();
    let sheet = Sheet::new(&found);
    assert_eq!(sheet.name, "Sony a7C II");
    let hits = found.hits().iter().map(|h| &h.first.item.id);
    let mut rest = hits.clone();
    // What is left out never puts another page before its turn.
    for page in &sheet.pages[usize::from(sheet.official)..] {
        assert!(rest.any(|id| *id == page.id), "{}", page.title);
    }
    let review = sheet.pages.iter().find(|p| p.when.is_some()).unwrap();
    assert_eq!(review.when.as_deref(), Some("May 12, 2026"));
    assert_eq!(
        review.text.as_deref(),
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
    let sheet = Sheet::new(&found);
    assert!(sheet.official);
    assert_eq!(
        sheet.pages[0].text.as_deref(),
        Some("Work together on product development.")
    );
    assert_eq!(sheet.pages.len(), 4);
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
    let sheet = Sheet::new(&found);
    assert_eq!(sheet.name, "Przeglądarka Ardia");
    assert!(sheet.pages.iter().all(|p| p.text.is_none()));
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
        <article><h2><a href="/goto?url=CAESfirst&amp;gsessionid=abc" data-result-site="Library" data-result-address="library.example › books">The complete collection of books</a></h2><p>All of them in one place.</p></article>
        <article><h2><a href="/goto?url=CAESother" data-result-site="Library" data-result-address="library.example › editions">The complete collection of books</a></h2><p>All of them in one place.</p></article>
        <article><h2><a href="/goto?url=CAESthird" data-result-direct="https://library.org/index">Index</a></h2></article>
        <article><h2><a href="/goto?url=CAESpaid&amp;adurl=extra">Paid</a></h2></article>
        <article><h2><a href="/aclk?url=CAESpaid">Advertisement</a></h2></article>
        <article><h2><a href="/goto?url=CAESpaid" data-result-direct="https://www.googleadservices.com/aclk">Paid again</a></h2></article>
    </main>"#;
    let found = read(Google, HTML, Request::new("book", Mode::Everything))
        .await
        .unwrap();
    assert_eq!(found.hits().len(), 3);
    let sheet = Sheet::new(&found);
    let coded = |p: &&zephium_search::Page| is_result_redirect(&p.url);
    let entries: Vec<_> = sheet.pages.iter().filter(coded).collect();
    // The other says the same words at the same place.
    assert_eq!(entries.len(), 1);
    let at = entries[0].at.as_ref().unwrap();
    assert_eq!(at.as_str(), "https://library.example/");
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
    // Its name stays, and the engine finds it again by that.
    let later = Sheet::new(&Subject::restore("book", &results).unwrap());
    let page = later.pages.iter().find(|page| page.site == "Library");
    let page = page.unwrap();
    assert_eq!(page.title, entries[0].title);
    assert_eq!(page.at, entries[0].at);
    assert!(page.door.is_none());
    let words = Google.search("The complete collection of books Library");
    assert_eq!(Some(&page.url), words.as_ref());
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

/// A page the engine writes in a new way. Its rows are still found, and what
/// stands on every one of them is not.
struct Rewritten {
    html: String,
    noted: std::sync::Mutex<Vec<&'static str>>,
}

impl ResultsSource for Rewritten {
    fn load(&self, url: url::Url) -> Reading<std::result::Result<ResultsPage, PageFailure>> {
        let html = self.html.clone();
        Box::pin(async move {
            Ok(ResultsPage {
                url,
                html,
                truncated: false,
            })
        })
    }
    fn misread(&self, what: &'static str) {
        self.noted.lock().unwrap().push(what);
    }
}

/// `rows` rows as the page is projected, `bad` of them without `lost`.
fn projected(rows: usize, bad: usize, lost: &str) -> String {
    let row = |i: usize| {
        let gone = |what: &str| i < bad && lost == what;
        let part = |what: &str, text: String| match gone(what) {
            true => String::new(),
            false => text,
        };
        format!(
            r#"<article><h2><a href="/goto?url=CAES{i}x"{}{}{}>Harbour walk {i}</a></h2>{}</article>"#,
            part("site", format!(" data-result-site=\"Shore {i}\"")),
            part(
                "address",
                format!(" data-result-address=\"https://shore{i}.example.org › walk\"")
            ),
            if gone("page") {
                " data-result-kind=\"video\""
            } else {
                ""
            },
            part(
                "words",
                format!("<p>Where path number {i} meets the water.</p>")
            ),
        )
    };
    format!("<main>{}</main>", (0..rows).map(row).collect::<String>())
}

async fn rewritten(html: String) -> (Result<Subject>, Vec<&'static str>) {
    let reader = Rewritten {
        html,
        noted: Default::default(),
    };
    let found = HiddenPage {
        engine: Google,
        reader: &reader,
    }
    .search(
        Request::new("harbour walk", Mode::Everything),
        Access::Private,
        |_| {},
    )
    .await;
    (found, reader.noted.into_inner().unwrap())
}

async fn falls_back(lost: &str, note: &str) {
    // On all of them, and on most of them.
    for bad in [8, 5] {
        let (found, noted) = rewritten(projected(8, bad, lost)).await;
        assert!(
            matches!(found, Err(Error::Wall(Wall::Unreadable))),
            "{bad} rows without {lost}"
        );
        assert_eq!(noted, [note]);
    }
    // A few bare rows are how pages are.
    let (found, noted) = rewritten(projected(8, 3, lost)).await;
    assert_eq!(found.unwrap().hits().len(), 8, "{lost}");
    assert!(noted.is_empty());
}

#[tokio::test]
async fn names_alone_in_a_box_of_the_engine_say_nothing_of_the_rest() {
    let names: String = (0..6)
        .map(|i| {
            format!(
                "<article><h2><a href='https://box.example/{i}'>Name {i}</a></h2><p></p></article>"
            )
        })
        .collect();
    let html = projected(8, 0, "words").replace("</main>", &format!("{names}</main>"));
    let (found, noted) = rewritten(html).await;
    assert!(found.is_ok());
    assert!(noted.is_empty());
}

#[tokio::test]
async fn a_page_read_without_its_passages_is_not_shown() {
    falls_back("words", "Search page without passages").await;
}

#[tokio::test]
async fn a_page_read_without_the_names_of_its_sites_is_not_shown() {
    falls_back("site", "Search page without names").await;
}

#[tokio::test]
async fn a_page_read_without_its_addresses_is_not_shown() {
    falls_back("address", "Search page without addresses").await;
}

#[tokio::test]
async fn a_page_read_without_its_list_is_not_shown() {
    let (found, noted) = rewritten(projected(8, 8, "page")).await;
    assert!(matches!(found, Err(Error::Wall(Wall::Unreadable))));
    assert_eq!(noted, ["Search page without rows"]);
}

#[tokio::test]
async fn a_page_with_two_rows_is_shown_as_it_is() {
    let (found, noted) = rewritten(projected(2, 2, "words")).await;
    assert_eq!(found.unwrap().hits().len(), 2);
    assert!(noted.is_empty());
}

/// A page that can show the first of the pictures it is asked for.
struct Shop;

impl ResultsSource for Shop {
    fn load(&self, url: url::Url) -> Reading<std::result::Result<ResultsPage, PageFailure>> {
        Page(concat!(
            "<main><article><h2><a href='https://coast.org/'>Coast</a></h2></article></main>",
            r#"<!--answers:[{"kind":"goods","all":["#,
            r#"{"name":"Coast 2","price":"$199.00","picture":"https://encrypted-tbn1.gstatic.com/shopping?q=tbn:a"},"#,
            r#"{"name":"Coast 3","price":"$299.00","picture":"https://encrypted-tbn1.gstatic.com/shopping?q=tbn:b"}]}]-->"#,
        ))
        .load(url)
    }

    fn open(
        &self,
        url: url::Url,
        _: bool,
    ) -> Reading<std::result::Result<OpenResults, PageFailure>> {
        let page = self.load(url);
        Box::pin(async move {
            let shows: PagePictures = Box::new(|asked| {
                let tile = PageTile {
                    url: asked[0].clone(),
                    width: 1,
                    height: 1,
                    rgba: vec![0; 4],
                };
                Box::pin(async move { vec![tile] })
            });
            Ok(((page.await?, vec![]), Some(shows)))
        })
    }
}

#[tokio::test]
async fn the_words_of_a_shop_wait_for_none_of_its_pictures() {
    let page = HiddenPage {
        engine: Google,
        reader: &Shop,
    };
    let mut steps = Vec::new();
    let request = Request::new("coast", Mode::Everything);
    let mut found = page
        .search(request, Access::Private, |s| {
            steps.push((s.hits().len(), s.awaits().len()));
        })
        .await
        .unwrap();
    assert_eq!(steps.last(), Some(&(1, 2)));
    assert!(found.awaits().is_empty());
    let wares = Sheet::new(&found).wares;
    let came = found.take_tiles();
    let picture = |i: usize| wares[i].picture.as_ref().unwrap().url.clone();
    assert_eq!((came.len(), &came[0].url), (1, &picture(0)));
    // And nobody else is asked for the other one.
    assert!(only_page_shows(&picture(1)));
    // Where the page is not there to show them, none is promised.
    let bare = HiddenPage {
        engine: Google,
        reader: &Page(concat!(
            "<main><article><h2><a href='https://coast.org/'>Coast</a></h2></article></main>",
            r#"<!--answers:[{"kind":"goods","all":[{"name":"Coast 2","price":"$199.00","#,
            r#""picture":"https://encrypted-tbn1.gstatic.com/shopping?q=tbn:a"}]}]-->"#,
        )),
    };
    let request = Request::new("coast", Mode::Everything);
    let bare = bare.search(request, Access::Private, |_| {}).await.unwrap();
    assert!(Sheet::new(&bare).wares[0].picture.is_none());
}
