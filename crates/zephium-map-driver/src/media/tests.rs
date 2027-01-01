use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
    time::Duration,
};

use url::Url;
use zephium_map::{
    robots::Robots,
    session::{Failure, FetchResult},
};

use super::*;
use crate::io::{FetchRequest, Fetcher, Raster, RasterFetcher, RasterRequest, Reading};

fn url(raw: &str) -> Url {
    Url::parse(raw).unwrap()
}

#[derive(Default)]
struct Web {
    robots: BTreeMap<String, Result<&'static str, Failure>>,
    rasters: BTreeMap<String, Result<(String, usize), Failure>>,
    asked: Mutex<Vec<String>>,
}

impl Web {
    fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
    }
}

struct Pages(Arc<Web>);
struct Images(Arc<Web>);

impl Fetcher for Pages {
    fn fetch(&self, request: FetchRequest) -> Reading<Result<FetchResult, Failure>> {
        let web = Arc::clone(&self.0);
        Box::pin(async move {
            assert_eq!(request.expect, zephium_map::session::Expect::Text);
            assert_eq!(request.timeout, ROBOTS_READ_TIMEOUT);
            web.asked.lock().unwrap().push(request.url.to_string());
            let text = web
                .robots
                .get(request.url.as_str())
                .cloned()
                .unwrap_or(Err(Failure::Missing))?;
            Ok(FetchResult {
                final_url: request.url,
                content_type: "text/plain".into(),
                charset: None,
                bytes: text.as_bytes().to_vec(),
                truncated: false,
            })
        })
    }
}

impl RasterFetcher for Images {
    fn raster(&self, request: RasterRequest) -> Reading<Result<Raster, Failure>> {
        let web = Arc::clone(&self.0);
        Box::pin(async move {
            web.asked.lock().unwrap().push(request.url.to_string());
            let (landed, size) = web
                .rasters
                .get(request.url.as_str())
                .cloned()
                .unwrap_or(Err(Failure::Missing))?;
            Ok(Raster {
                final_url: url(&landed),
                bytes: vec![7; size],
            })
        })
    }
}

fn web(
    robots: &[(&str, Result<&'static str, Failure>)],
    rasters: &[(&str, &str, usize)],
) -> Arc<Web> {
    Arc::new(Web {
        robots: robots
            .iter()
            .map(|(at, text)| ((*at).to_owned(), *text))
            .collect(),
        rasters: rasters
            .iter()
            .map(|(at, landed, size)| ((*at).to_owned(), Ok(((*landed).to_owned(), *size))))
            .collect(),
        asked: Mutex::default(),
    })
}

async fn read(
    web: &Arc<Web>,
    book: &RobotsBook,
    at: &str,
    max: usize,
) -> Result<usize, MediaRefusal> {
    read_raster(
        &Pages(Arc::clone(web)),
        &Images(Arc::clone(web)),
        book,
        &url(at),
        max,
        ICON_READ_TIMEOUT,
    )
    .await
    .map(|bytes| bytes.len())
}

#[test]
fn only_public_named_https_addresses_are_admitted() {
    for refused in [
        "https://127.0.0.1/a.png",
        "https://10.0.0.1/a.png",
        "https://192.168.1.4/a.png",
        "https://[::1]/a.png",
        "https://localhost/a.png",
        "https://printer.local/a.png",
        "https://user:pw@example.com/a.png",
        "https://example.com:8443/a.png",
        "http://example.com/a.png",
        "data:image/png;base64,iVBORw0KGgo=",
        "file:///etc/hosts",
    ] {
        assert!(!admitted(&url(refused)), "{refused}");
        assert_eq!(icon_origin(&url(refused)), None, "{refused}");
    }
    assert!(admitted(&url("https://images.example.com/a.png")));
    let long = format!(
        "https://example.com/{}",
        "a".repeat(zephium_map::key::MAX_URL_BYTES)
    );
    assert!(!admitted(&url(&long)));
    let at_limit = format!(
        "https://example.com/{}",
        "a".repeat(zephium_map::key::MAX_URL_BYTES - "https://example.com/".len())
    );
    assert!(admitted(&url(&at_limit)));
}

#[test]
fn an_icon_is_the_linked_one_then_the_hosts_favicon_and_never_an_inward_one() {
    let page = url("https://www.example.com/shop?q=1");
    assert_eq!(
        icon_candidates(&page, Some(&url("https://cdn.example.net/i.png"))),
        [
            url("https://cdn.example.net/i.png"),
            url("https://www.example.com/favicon.ico")
        ]
    );
    assert_eq!(
        icon_candidates(&page, Some(&url("https://www.example.com/favicon.ico"))),
        [url("https://www.example.com/favicon.ico")]
    );
    for inward in [
        "https://10.0.0.1/i.png",
        "https://user:pw@example.net/i.png",
        "data:image/png;base64,iVBORw0KGgo=",
    ] {
        assert_eq!(
            icon_candidates(&page, Some(&url(inward))),
            [url("https://www.example.com/favicon.ico")],
            "{inward}"
        );
    }
    assert!(icon_candidates(&url("https://127.0.0.1/"), None).is_empty());
    assert!(icon_candidates(&page, None).len() <= MAX_ICON_CANDIDATES);
}

#[test]
fn a_search_asks_each_host_once_and_no_more_than_its_bound() {
    let mut plan = MediaPlan::default();
    let ask = |node, host: usize| IconAsk {
        node,
        origin: format!("https://h{host}.example.com"),
        candidates: vec![url(&format!("https://h{host}.example.com/favicon.ico"))],
    };
    let fresh = Planned {
        bind: true,
        fetch: true,
    };
    let nodes: Vec<HomeNode> = (0..HOME_PLACE_SLOTS)
        .map(HomeNode::Place)
        .chain((0..MAX_HOME_DESTINATIONS).map(HomeNode::Also))
        .collect();
    assert_eq!(nodes.len(), MAX_ICON_HOSTS_PER_SEARCH);
    for (host, node) in nodes.iter().enumerate() {
        assert_eq!(plan.icon(&mut ask(*node, host)), Ok(fresh));
    }
    assert_eq!(plan.hosts(), MAX_ICON_HOSTS_PER_SEARCH);
    assert_eq!(
        plan.icon(&mut ask(HomeNode::Place(0), 0)),
        Ok(Planned::default())
    );
    assert_eq!(
        plan.icon(&mut ask(HomeNode::Place(0), 3)),
        Ok(Planned {
            bind: true,
            fetch: false
        }),
        "a known host on a new node is bound, not read again"
    );
    assert_eq!(
        plan.icon(&mut ask(HomeNode::Place(1), MAX_ICON_HOSTS_PER_SEARCH)),
        Err(MediaRefusal::Bound),
        "a place read anew from another site past the bound reads no icon"
    );
    assert_eq!(plan.hosts(), MAX_ICON_HOSTS_PER_SEARCH);
    let mut empty = IconAsk {
        candidates: Vec::new(),
        ..ask(HomeNode::Place(1), 1)
    };
    assert_eq!(plan.icon(&mut empty), Err(MediaRefusal::NotPublic));
}

#[test]
fn a_search_reads_one_picture_per_place_and_never_an_inward_one() {
    let mut plan = MediaPlan::default();
    for slot in 0..MAX_PICTURES_PER_SEARCH {
        let slot = u8::try_from(slot).unwrap();
        let at = url(&format!("https://example.com/{slot}.jpg"));
        assert_eq!(plan.picture(slot, &at), Ok(true));
        assert_eq!(plan.picture(slot, &at), Ok(false));
    }
    assert_eq!(
        plan.picture(24, &url("https://example.com/24.jpg")),
        Err(MediaRefusal::Bound)
    );
    for inward in [
        "https://127.0.0.1/og.jpg",
        "https://10.1.2.3/og.jpg",
        "https://user:pw@example.com/og.jpg",
        "data:image/jpeg;base64,/9j/4AAQ",
    ] {
        assert_eq!(
            plan.picture(0, &url(inward)),
            Err(MediaRefusal::NotPublic),
            "{inward}"
        );
    }
}

#[tokio::test]
async fn a_page_where_the_rules_should_be_forbids_nothing() {
    let at = "https://a.example.com/icon.png";
    for (rules, may) in [(Failure::ContentType, true), (Failure::Server, false)] {
        let web = web(
            &[("https://a.example.com/robots.txt", Err(rules))],
            &[(at, at, 10)],
        );
        let read = read(&web, &RobotsBook::default(), at, 100).await;
        assert_eq!(read.is_ok(), may, "{rules:?}");
    }
}

#[tokio::test]
async fn a_raster_is_read_only_where_robots_allow_it() {
    let web = web(
        &[
            (
                "https://a.example.com/robots.txt",
                Ok("User-agent: *\nDisallow: /private\n"),
            ),
            ("https://b.example.com/robots.txt", Err(Failure::Server)),
            ("https://c.example.com/robots.txt", Err(Failure::Client)),
        ],
        &[
            (
                "https://a.example.com/icon.png",
                "https://a.example.com/icon.png",
                10,
            ),
            (
                "https://a.example.com/private/i.png",
                "https://a.example.com/private/i.png",
                10,
            ),
            (
                "https://b.example.com/icon.png",
                "https://b.example.com/icon.png",
                10,
            ),
            (
                "https://c.example.com/icon.png",
                "https://c.example.com/icon.png",
                10,
            ),
        ],
    );
    let book = RobotsBook::default();
    assert_eq!(
        read(&web, &book, "https://a.example.com/icon.png", 64).await,
        Ok(10)
    );
    assert_eq!(
        read(&web, &book, "https://a.example.com/private/i.png", 64).await,
        Err(MediaRefusal::Robots)
    );
    assert_eq!(
        read(&web, &book, "https://b.example.com/icon.png", 64).await,
        Err(MediaRefusal::Robots),
        "rules that cannot be read refuse"
    );
    assert_eq!(
        read(&web, &book, "https://c.example.com/icon.png", 64).await,
        Ok(10),
        "missing rules allow"
    );
    assert_eq!(
        web.asked(),
        [
            "https://a.example.com/robots.txt",
            "https://a.example.com/icon.png",
            "https://b.example.com/robots.txt",
            "https://c.example.com/robots.txt",
            "https://c.example.com/icon.png",
        ],
        "each origin's rules are read once and a refused raster is never asked"
    );
}

#[tokio::test]
async fn rules_the_map_already_read_are_kept_and_a_landing_is_checked_too() {
    let web = web(
        &[(
            "https://cdn.example.net/robots.txt",
            Ok("User-agent: *\nDisallow: /\n"),
        )],
        &[
            (
                "https://www.example.com/og.jpg",
                "https://cdn.example.net/og.jpg",
                10,
            ),
            (
                "https://www.example.com/blocked.jpg",
                "https://www.example.com/blocked.jpg",
                10,
            ),
        ],
    );
    let book = RobotsBook::default();
    book.learn(&BTreeMap::from([(
        "https://www.example.com".to_owned(),
        Robots::parse("User-agent: *\nDisallow: /blocked\n"),
    )]));
    assert_eq!(
        read(&web, &book, "https://www.example.com/blocked.jpg", 64).await,
        Err(MediaRefusal::Robots)
    );
    assert_eq!(
        read(&web, &book, "https://www.example.com/og.jpg", 64).await,
        Err(MediaRefusal::Robots),
        "a redirect onto a disallowed path is not kept"
    );
    assert_eq!(
        web.asked(),
        [
            "https://www.example.com/og.jpg",
            "https://cdn.example.net/robots.txt"
        ]
    );
}

#[tokio::test]
async fn an_inward_address_is_refused_before_anything_is_asked() {
    let web = web(&[], &[]);
    let book = RobotsBook::default();
    for inward in [
        "https://127.0.0.1/og.jpg",
        "https://192.168.0.2/og.jpg",
        "https://[::1]/og.jpg",
        "https://localhost/og.jpg",
        "https://user:pw@example.com/og.jpg",
        "http://example.com/og.jpg",
        "data:image/png;base64,iVBORw0KGgo=",
    ] {
        assert_eq!(
            read(&web, &book, inward, 64).await,
            Err(MediaRefusal::NotPublic),
            "{inward}"
        );
    }
    assert!(web.asked().is_empty());
}

#[tokio::test]
async fn a_raster_over_its_bound_is_refused_and_one_at_it_is_kept() {
    let web = web(
        &[],
        &[
            (
                "https://example.com/at.png",
                "https://example.com/at.png",
                MAX_ICON_BYTES,
            ),
            (
                "https://example.com/over.png",
                "https://example.com/over.png",
                MAX_ICON_BYTES + 1,
            ),
        ],
    );
    let book = RobotsBook::default();
    assert_eq!(
        read(&web, &book, "https://example.com/at.png", MAX_ICON_BYTES).await,
        Ok(MAX_ICON_BYTES)
    );
    assert_eq!(
        read(&web, &book, "https://example.com/over.png", MAX_ICON_BYTES).await,
        Err(MediaRefusal::Read(Failure::Limit))
    );
    assert_eq!(
        read(&web, &book, "https://example.com/gone.png", MAX_ICON_BYTES).await,
        Err(MediaRefusal::Read(Failure::Missing))
    );
}

struct Never;

impl RasterFetcher for Never {
    fn raster(&self, _: RasterRequest) -> Reading<Result<Raster, Failure>> {
        Box::pin(std::future::pending())
    }
}

#[tokio::test(start_paused = true)]
async fn a_raster_that_never_answers_ends_at_its_timeout() {
    let pages = Pages(web(&[], &[]));
    let book = RobotsBook::default();
    let at = url("https://example.com/slow.png");
    let read = read_raster(
        &pages,
        &Never,
        &book,
        &at,
        MAX_ICON_BYTES,
        Duration::from_secs(1),
    );
    assert_eq!(read.await, Err(MediaRefusal::Read(Failure::Timeout)));
}

#[tokio::test]
async fn a_search_holds_no_more_robots_rules_than_its_bound() {
    let web = web(&[], &[]);
    let book = RobotsBook::default();
    let pages = Pages(Arc::clone(&web));
    for host in 0..MAX_ROBOTS_ORIGINS {
        assert!(
            book.allows(&pages, &url(&format!("https://h{host}.example.com/i.png")))
                .await
        );
    }
    assert!(
        !book
            .allows(&pages, &url("https://over.example.com/i.png"))
            .await
    );
    assert!(
        book.allows(&pages, &url("https://h0.example.com/i.png"))
            .await
    );
    assert_eq!(web.asked().len(), MAX_ROBOTS_ORIGINS);
}

#[tokio::test]
async fn quick_look_checks_the_page_and_each_requested_image() {
    struct Article(&'static str);
    impl Fetcher for Article {
        fn fetch(&self, request: FetchRequest) -> Reading<Result<FetchResult, Failure>> {
            assert_eq!(request.expect, Expect::Html);
            assert_eq!(
                request.max_bytes,
                zephium_map::DocLimits::ARTICLE.input_bytes
            );
            let content_type = self.0.to_owned();
            Box::pin(async move {
                Ok(FetchResult {
                    final_url: request.url,
                    bytes: format!(
                        "<main><p>{}</p><img src='/private.png'><img srcset='/tiny.png 32w, /fox.png 640w'></main>",
                        "Foxes live here. ".repeat(45)
                    )
                    .into_bytes(),
                    content_type,
                    charset: None,
                    truncated: false,
                })
            })
        }
    }
    let book = RobotsBook::default();
    let page = url("https://guide.com/article");
    book.learn_origin(&page, &Robots::parse("User-agent: *\nDisallow: /private"));
    assert!(!book.permits_redirect(&url("https://guide.com/private.png")));
    assert!(!book.permits_redirect(&url("https://cdn.guide.com/fox.png")));
    assert!(book.permits_redirect(&url("https://guide.com/fox.png")));
    assert!(matches!(
        read_article(
            &Article("text/html"),
            &book,
            &url("http://guide.com/article")
        )
        .await,
        Err(Failure::External)
    ));
    assert!(matches!(
        read_article(
            &Article("text/html"),
            &book,
            &url("https://guide.com/private")
        )
        .await,
        Err(Failure::Robots)
    ));
    assert!(matches!(
        read_article(&Article("image/png"), &book, &page).await,
        Err(Failure::ContentType)
    ));
    let reading = read_article(&Article("text/html"), &book, &page)
        .await
        .unwrap();
    let web = web(
        &[],
        &[("https://guide.com/fox.png", "https://guide.com/fox.png", 10)],
    );
    let fetch = Pages(web.clone());
    let images = Images(web.clone());
    assert_eq!(reading.lead_picture, Some(0));
    assert_eq!(
        read_article_image(&fetch, &images, &book, &reading, 7).await,
        Err(MediaRefusal::Bound)
    );
    assert_eq!(
        read_article_image(&fetch, &images, &book, &reading, 1).await,
        Err(MediaRefusal::Robots)
    );
    assert_eq!(
        read_article_image(
            &fetch,
            &images,
            &book,
            &reading,
            reading.lead_picture.unwrap()
        )
        .await
        .unwrap()
        .len(),
        10
    );
    assert_eq!(web.asked(), ["https://guide.com/fox.png"]);
}
