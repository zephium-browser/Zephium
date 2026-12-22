use super::*;
use zephium_core::search::SearchEngine::{DuckDuckGo, Google};
use zephium_search::{
    Access, HiddenPage, Kind, PageFailure, Reading, Request, ResultsPage, ResultsSource, Source,
};

#[test]
fn modes_follow_the_words() {
    assert_eq!(Mode::guess("macbook air m5 price"), Some(Mode::Shopping));
    // Nothing is offered that has nothing to show.
    assert_eq!(Mode::guess("Apple stock"), None);
    assert_eq!(
        Mode::guess("espresso machine under 300"),
        Some(Mode::Shopping)
    );
    assert_eq!(Mode::guess("gpui"), None);
}

struct Pages(&'static str, &'static str);

impl ResultsSource for Pages {
    fn load(&self, url: url::Url) -> Reading<Result<ResultsPage, PageFailure>> {
        let html = match url
            .query_pairs()
            .find(|(k, _)| k == "udm" || k == "ia")
            .map(|(_, v)| v.into_owned())
            .as_deref()
        {
            Some("images") => {
                let tiles = include_str!(
                    "../../../../zephium-map/tests/fixtures/results/duckduckgo-pictures.html"
                );
                let tiles = tiles
                    .trim()
                    .trim_start_matches("<main>")
                    .trim_end_matches("</main>");
                let mut html = String::from("<main>");
                for n in 0..6 {
                    html.push_str(
                        &tiles
                            .replace("coast", &format!("coast{n}"))
                            .replace("dune", &format!("dune{n}")),
                    );
                }
                html.push_str("</main>");
                html
            }
            Some("videos") => include_str!(
                "../../../../zephium-map/tests/fixtures/results/duckduckgo-videos.html"
            )
            .to_owned(),
            Some("2") => {
                include_str!("../../../../zephium-map/tests/fixtures/results/google-pictures.html")
                    .to_owned()
            }
            Some("7") => {
                include_str!("../../../../zephium-map/tests/fixtures/results/google-videos.html")
                    .to_owned()
            }
            _ => self.0.to_owned(),
        };
        // The layout exercises both media arms. Give the shared tile fixtures
        // captions for this search, so the relevance filter can admit them.
        let html = html
            .replace("Coastal cliffs", &format!("{} in pictures", self.1))
            .replace("Shore path", &format!("{} gallery", self.1))
            .replace("Dunes from above", &format!("A closer look at {}", self.1))
            .replace("Dunes", &format!("{} photos", self.1))
            .replace("5 Best Shore Walks", &format!("A guide to {}", self.1))
            .replace("I Need a Holiday", &format!("{} explained", self.1));
        Box::pin(async move {
            Ok(ResultsPage {
                url,
                html,
                truncated: false,
            })
        })
    }
}

#[test]
fn full_maps_fit_what_arrived_and_keep_keyboard_targets() -> anyhow::Result<()> {
    const GUIDE: &str = "<main><article><h2><a href='https://blog.example.org/guide'>Weekend guide</a></h2><p>1 day agoHere are the best ways to spend the weekend with friends.</p></article></main>";
    const PROJECT: &str = "<main><article><h2><a href='https://www.gpui.rs/'>GPUI</a></h2></article><article><h2><a href='https://docs.rs/gpui'>Library documentation</a></h2></article></main>";
    const PERSON: &str = "<main><article><h2><a href='https://en.wikipedia.org/wiki/Ada_Lovelace'>Ada Lovelace - Wikipedia</a></h2></article><article><h2><a href='https://history.example.org/letters'>Letters</a></h2></article></main>";
    const CITY: &str = "<main><article><h2><a href='https://en.wikipedia.org/wiki/Lisbon'>Lisbon - Wikipedia</a></h2></article><article><h2><a href='https://city.example.org/trains'>Rail connections</a></h2></article></main>";
    super::super::tests::with_map(|layer, cx| {
        for (words, html, site) in [
            (
                "sony a7c ii",
                include_str!("../../../../zephium-search/tests/fixtures/camera.html"),
                Some("electronics.sony.com"),
            ),
            ("best espresso machine under 500", GUIDE, None),
            ("lisbon weekend", GUIDE, None),
            ("rust gpui", PROJECT, Some("www.gpui.rs")),
            ("ada lovelace", PERSON, Some("en.wikipedia.org")),
            ("lisbon", CITY, Some("en.wikipedia.org")),
        ] {
            let pages = Pages(html, words);
            let engine = if words == "rust gpui" {
                Google
            } else {
                DuckDuckGo
            };
            let page = || HiddenPage {
                engine,
                reader: &pages,
            };
            let mode = if words.starts_with("best") {
                zephium_search::Mode::Shopping
            } else {
                zephium_search::Mode::Everything
            };
            let rt = tokio::runtime::Handle::current();
            let subject = Arc::new(rt.block_on(page().search(
                Request::new(words, mode),
                Access::Ordinary,
                |_| {},
            ))?);
            let with_images = rt.block_on(page().media(&subject, Kind::Image))?;
            let with_videos = rt.block_on(page().media(&subject, Kind::Video))?;
            let full = Arc::new(rt.block_on(page().media(&with_images, Kind::Video))?);
            for narrow in [false, true] {
                let width = if narrow { 650. } else { 970. };
                layer.set_room(narrow, Point::new(width, 640.), cx);
                layer.begin(
                    super::super::connect::maps::asked(&subject),
                    Point::default(),
                    narrow,
                    cx,
                );
                layer.fill(None, subject.clone(), Default::default(), cx);
                layer.finish(None, cx);
                let first = &layer.laid.map.arms[0];
                assert_eq!(
                    first.head.origin.x,
                    layer.laid.map.subject.end().x + zephium_canvas::model::search::GUTTER
                );
                if site.is_none() {
                    assert!(layer.query_only());
                    assert!(
                        layer.laid.map.subject.size.y
                            <= f32::from(zephium_ui::tokens::text::title().line) * 2.
                    );
                    let Spot::Cell(a, i) = layer.first_page() else {
                        panic!("no default page for {words}")
                    };
                    assert_eq!(
                        layer.entry(a, i).unwrap().url.as_ref().unwrap().path(),
                        "/guide"
                    );
                    layer.go(Spot::Cell(a, i), cx);
                }
                let before = layer.laid.map.clone();
                let origin = layer.rect(Spot::Subject).unwrap().origin;
                assert_eq!(origin, before.subject.origin, "{words}");
                if words == "sony a7c ii" {
                    let story = Story::new(&with_videos, &Default::default());
                    let mut reads = reads::Reads::default();
                    reads.assign(&story);
                    let url = reads.picture(key("subject")).unwrap().url.clone();
                    assert_eq!(url.path(), "/vi/abcdefghijk/hqdefault.jpg");
                    assert_eq!(reads.credit, Some(("Video still", "youtube.com".into())));
                    reads.prime(url.clone(), 42);
                    let first = &story.branch(Topic::Videos).unwrap().entries[0];
                    assert_eq!(reads.look(key(&first.id), false), reads::Seen::Ready(url));
                }
                let pictures = || {
                    full.hits()
                        .iter()
                        .filter_map(|h| h.first.item.picture.as_ref())
                };
                for (n, picture) in pictures().enumerate() {
                    layer.reads.prime(picture.url.clone(), n as u8);
                }
                layer.media_started();
                let first_tab = if narrow { &with_images } else { &with_videos };
                layer.add_media(Arc::new(first_tab.clone()), cx);
                if site.is_some() {
                    assert_eq!(layer.rect(Spot::Subject).unwrap().origin, origin, "{words}");
                }
                let placed: Vec<_> = layer
                    .laid
                    .arms
                    .iter()
                    .zip(&layer.laid.map.arms)
                    .map(|(arm, place)| (arm.topic, place.head))
                    .collect();
                layer.add_media(full.clone(), cx);
                for (topic, head) in placed {
                    let i = layer
                        .laid
                        .arms
                        .iter()
                        .position(|a| a.topic == topic)
                        .unwrap();
                    assert_eq!(layer.laid.map.arms[i].head, head, "{words} {topic:?}");
                }
                layer.media_done(cx);
                if site.is_none() {
                    assert_eq!(layer.laid.map, before);
                    layer.revisit(cx);
                }
                // The same photo is also offered by every article.
                let picture = full
                    .hits()
                    .iter()
                    .find_map(|h| h.first.item.picture.clone());
                let detail = zephium_search::Detail {
                    picture,
                    ..Default::default()
                };
                for url in layer.now.as_ref().unwrap().story.wants.clone() {
                    layer.receive_detail(url, Some(detail.clone()), cx);
                }
                layer.settle(cx);
                if site.is_some() {
                    assert_eq!(layer.laid.map.subject.origin, origin, "{words}");
                    assert_eq!(layer.rect(Spot::Subject).unwrap().origin, origin, "{words}");
                }
                let first = layer.first_view().unwrap();
                if mode == zephium_search::Mode::Everything {
                    let zoom = (width / first.size.x).clamp(0.6, 1.);
                    assert!(first.size.y * zoom <= 641., "{words} {first:?}");
                    for (a, arm) in layer.laid.arms.iter().enumerate() {
                        if arm.hidden > 0 {
                            assert!(layer.laid.map.rect(Spot::More(a)).is_some());
                        }
                    }
                }
                // With enough height, check every original row, including
                // the photos behind More on the shorter screen.
                layer.set_room(narrow, Point::new(width, 2200.), cx);
                let now = layer.now.as_ref().unwrap();
                assert_eq!(
                    now.story.about.url.as_ref().and_then(|u| u.host_str()),
                    site,
                    "{words}"
                );
                if site.is_none() {
                    assert_eq!(now.story.about.name, words);
                    assert!(now.story.about.pictures.is_empty());
                } else {
                    assert!(layer.subject_picture().is_some());
                }
                for topic in [Topic::Views, Topic::Pictures, Topic::Videos] {
                    let i = layer
                        .laid
                        .arms
                        .iter()
                        .position(|a| a.topic == topic)
                        .unwrap();
                    let arm = &layer.laid.map.arms[i];
                    assert!(!arm.cells.is_empty());
                    if topic == Topic::Videos && engine == DuckDuckGo {
                        let entry = layer.entry(i, 0).unwrap();
                        let poster = layer.reads.picture(key(&entry.id)).unwrap();
                        assert_eq!(poster.url.host_str(), Some("i.ytimg.com"));
                        assert_eq!(poster.url.path(), "/vi/abcdefghijk/hqdefault.jpg");
                        assert!(arm.cells[0].size.y > arm.cells[0].size.x / 2.);
                    }
                    if topic == Topic::Pictures && engine == DuckDuckGo {
                        assert!((4..=6).contains(&arm.cells.len()));
                        for cell in 0..arm.cells.len() {
                            let entry = layer.entry(i, cell).unwrap();
                            assert!(entry
                                .url
                                .as_ref()
                                .unwrap()
                                .host_str()
                                .unwrap()
                                .ends_with(".example.org"));
                            assert!(matches!(layer.entry_seen(entry), reads::Seen::Ready(_)));
                        }
                        assert!(!arm.bounds().overlaps(layer.laid.map.subject));
                        assert!(!layer
                            .laid
                            .map
                            .parts
                            .iter()
                            .any(|r| r.overlaps(arm.bounds())));
                    }
                    if topic == Topic::Pictures && site.is_none() {
                        assert!(arm.head.origin.y > layer.laid.map.subject.end().y);
                        assert_eq!(arm.head.end().x, layer.laid.map.subject.end().x);
                        assert!(layer.has_page(Spot::Cell(i, 0)));
                    }
                }
                let mut seen = HashSet::new();
                if let reads::Seen::Ready(url) = layer.subject_seen() {
                    seen.insert(url);
                }
                for spot in layer.spots() {
                    if let Spot::Cell(a, i) = spot
                        && let reads::Seen::Ready(url) =
                            layer.entry_seen(layer.entry(a, i).unwrap())
                    {
                        assert!(seen.insert(url));
                    }
                }
                if engine == Google {
                    assert_eq!(seen.len(), 2);
                } else {
                    assert!(seen.len() >= 5);
                }
                // No usable photographs on the next visit. The subject and
                // the gallery must give up their space together.
                let pictured = layer.laid.map.subject.size.y;
                // Identical pixels served from different addresses use one slot.
                for picture in pictures() {
                    layer.reads.prime(picture.url.clone(), 0);
                }
                layer.reads.assign(&layer.now.as_ref().unwrap().story);
                let repeated = layer
                    .spots()
                    .filter(|spot| match *spot {
                        Spot::Subject => layer.subject_picture().is_some(),
                        Spot::Cell(a, i) => matches!(
                            layer.entry_seen(layer.entry(a, i).unwrap()),
                            reads::Seen::Ready(_)
                        ),
                        _ => false,
                    })
                    .count();
                assert_eq!(repeated, 1, "{words}");
                layer.reads.clear(None, cx);
                layer.media_started();
                assert!(!layer.settle(cx));
                layer.media_done(cx);
                assert!(layer.settle(cx));
                assert!(!layer.settle(cx));
                assert!(!layer.laid.arms.iter().any(|a| a.topic == Topic::Pictures));
                if site.is_some() {
                    assert!(layer.laid.map.subject.size.y < pictured);
                } else {
                    let map = &layer.laid.map;
                    assert!(map.subject.size.x < before.subject.size.x);
                    assert!(map.arms[0].head.size.x > before.arms[0].head.size.x);
                    assert_eq!(
                        map.arms[0].head.origin.x,
                        map.subject.end().x + zephium_canvas::model::search::GUTTER
                    );
                }
            }
        }
        Ok(())
    })
}

#[test]
fn shared_address_does_not_transfer_a_press_between_targets() -> anyhow::Result<()> {
    use zephium_search::{Branch, Entry, Part};
    super::super::tests::with_map(|layer, cx| {
        let url = url::Url::parse("https://github.com/")?;
        let link = Part {
            name: "GitHub".into(),
            url: url.clone(),
        };
        let mut previous = HashSet::new();
        let prior = Arc::new(zephium_search::replay(
            Request::new(
                "rust programming language",
                zephium_search::Mode::Everything,
            ),
            [include_bytes!("../../../../zephium-search/tests/fixtures/rust.sse").as_slice()],
            |_| {},
        )?);
        for round in 0..2 {
            layer.begin(
                Search {
                    query: "GitHub".into(),
                    mode: Mode::Everything,
                },
                Point::default(),
                false,
                cx,
            );
            let story = Arc::make_mut(&mut layer.now.as_mut().unwrap().story);
            story.about.parts.push(link.clone());
            story.about.places.push(link.clone());
            story.branches.push(Branch {
                topic: Topic::Views,
                entries: (0..8)
                    .map(|i| Entry {
                        id: if i == 0 {
                            url.to_string()
                        } else {
                            i.to_string()
                        },
                        title: format!("Link {i}"),
                        url: Some(url.clone()),
                        ..Default::default()
                    })
                    .collect(),
            });
            layer.lay(cx);
            let spots = layer.laid.spots.clone();
            let ids: HashMap<_, _> = spots.iter().copied().collect();
            assert!(ids.contains_key(&Spot::More(0)));
            assert_eq!(ids.contains_key(&Spot::Past(0)), round == 1);
            for target in [Spot::Part(0), Spot::Part(1), Spot::Cell(0, 0)] {
                assert!(ids.contains_key(&target));
            }
            assert!(ids.values().all(|id| previous.insert(*id)));
            // A late local link shifts the account by one row.
            Arc::make_mut(&mut layer.now.as_mut().unwrap().story)
                .about
                .parts
                .push(Part {
                    name: "Docs".into(),
                    url: url.join("docs")?,
                });
            layer.lay(cx);
            let next: HashMap<_, _> = layer.laid.spots.iter().copied().collect();
            assert_eq!(ids[&Spot::Part(1)], next[&Spot::Part(2)]);
            assert_ne!(ids[&Spot::Part(1)], next[&Spot::Part(1)]);
            layer.press(Spot::More(0), cx);
            assert!(layer
                .laid
                .spots
                .contains(&(Spot::More(0), ids[&Spot::More(0)])));
            layer.fill(None, prior.clone(), Default::default(), cx);
        }
        Ok(())
    })
}

#[test]
fn returning_to_a_map_reuses_only_its_own_visible_pictures() -> anyhow::Result<()> {
    super::super::tests::with_map(|layer, cx| {
        let subject = Arc::new(zephium_search::replay(
            Request::new("Lume", zephium_search::Mode::Everything),
            [
                include_bytes!("../../../../zephium-search/examples/recordings/everything.sse")
                    .as_slice(),
            ],
            |_| {},
        )?);
        let first = CardId::generate();
        let other = CardId::generate();
        let shown = url::Url::parse("https://lume.example.org/a")?;
        let hidden = url::Url::parse("https://lume.example.org/b")?;
        let mut original = None;
        for (i, card) in [first, other, first].into_iter().enumerate() {
            layer.begin(
                Search {
                    query: "Lume".into(),
                    mode: Mode::Everything,
                },
                Point::default(),
                false,
                cx,
            );
            layer.fill(Some(card), subject.clone(), Default::default(), cx);
            if i == 2 {
                let image = layer.reads.ready(&shown).unwrap().0;
                assert_eq!(Some(image.id), original);
                assert!(layer.reads.ready(&hidden).is_none());
                break;
            }
            assert!(layer.reads.ready(&shown).is_none());
            layer.reads.prime(shown.clone(), i as u8);
            layer.reads.prime(hidden.clone(), 42);
            layer.reads.show(&shown);
            original.get_or_insert(layer.reads.ready(&shown).unwrap().0.id);
            layer.leave(cx);
        }
        Ok(())
    })
}
