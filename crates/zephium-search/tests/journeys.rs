use zephium_core::search::SearchEngine;
use zephium_search::*;
struct Saved(String);
impl ResultsSource for Saved {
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
// Controlled inputs for missing pages. These are not recordings.
fn controlled(query: &str) -> String {
    let rows: &[(&str, &str)] = match query {
        "Apple" => &[
            ("apple.com/kr/", "Apple 대한민국"),
            ("apple.com/", "Apple"),
            ("apple.com/cn/", "Apple 中国"),
        ],
        "ardia browser" | "przeglądarka Ardia" => &[
            ("ardia.example/", "Ardia Browser"),
            ("review.example/test", "Ardia browser review"),
            ("youtube.com/watch?v=1", "Ardia horse race"),
            ("youtube.com/watch?v=2", "Ardia browser review"),
        ],
        "Stripe" => &[
            ("stripe.com/", "Stripe"),
            ("stripe.com/pricing", "Stripe fees"),
            ("docs.stripe.com/", "Documentation"),
            ("stripe.com/pricing/us", "Pricing"),
        ],
        "Linear" => &[
            ("review.example/", "Linear"),
            ("linear.app/", "Linear"),
            ("linear.app/download", "Get Linear"),
            ("linear.app/docs", "Docs"),
        ],
        "Notion" => &[
            ("notion.com/", "Notion"),
            ("notion.com/login", "Log in"),
            ("notion.com/pricing", "Pricing"),
        ],
        "Figma" => &[
            ("figma.com/", "Figma"),
            ("figma.com/blog", "Blog"),
            ("help.figma.com/", "Help"),
        ],
        "Discord" => &[
            ("discord.com/", "Discord"),
            ("support.discord.com/", "Customer service"),
            ("discord.com/download", "Download"),
        ],
        "GitHub" => &[("github.com/", "GitHub"), ("x.com/github", "GitHub")],
        "Zephium" => &[("review.example/", "Zephium review")],
        _ => panic!(),
    };
    let mut html = String::from("<main>");
    for (url, title) in rows {
        html += &format!("<article><h2><a href='https://{url}'>{title}</a></h2></article>");
    }
    if query.contains("rdia") {
        html+="<a href='https://race.example/'><img src='https://race.example/a.png' alt='Ardia horse'></a><a href='https://ardia.example/'><img src='https://ardia.example/b.png' alt='Ardia Browser'></a>";
    }
    html + "</main>"
}
async fn map(query: &str) -> Story {
    let mut req = Request::new(query, Mode::Everything);
    req.language = "en".into();
    req.country = "PL".into();
    let saved = match query {
        "gpui" => Some(include_str!("fixtures/gpui.sse")),
        "rust programming language" => Some(include_str!("fixtures/rust.sse")),
        "lunar eclipse" => Some(include_str!("fixtures/lunar.sse")),
        _ => None,
    };
    let subject = if let Some(s) = saved {
        replay(req, [s.as_bytes()], |_| {}).unwrap()
    } else {
        let camera = query == "sony a7c II";
        let reader = Saved(if camera {
            include_str!("fixtures/camera.html").into()
        } else {
            controlled(query)
        });
        HiddenPage {
            engine: if camera {
                SearchEngine::Google
            } else {
                SearchEngine::DuckDuckGo
            },
            reader: &reader,
        }
        .search(req, Access::Private, |_| {})
        .await
        .unwrap()
    };
    Story::new(&subject, &Details::default())
}
#[tokio::test]
async fn journeys() {
    let profile = 1.into();
    let field = Field::new(
        profile,
        [
            FieldEntry {
                target: FieldTarget::App(1.into()),
                title: "GitHub".into(),
                address: "https://github.com/".into(),
            },
            FieldEntry {
                target: FieldTarget::History,
                title: "Figma".into(),
                address: "https://www.figma.com/".into(),
            },
            FieldEntry {
                target: FieldTarget::Card(1.into(), 2.into(), 3.into()),
                title: "apple.com/support".into(),
                address: "https://other.example.org/".into(),
            },
        ],
    );
    let now = "2026-12-19T12:00:00+01:00[Europe/Warsaw]".parse().unwrap();
    let rates = Rates::parse(include_bytes!("fixtures/rates.json")).unwrap();
    let list = include_str!("fixtures/journeys.tsv");
    assert_eq!(list.lines().skip(1).count(), 40);
    for (i, line) in list.lines().skip(1).enumerate() {
        let q = line.split_once('\t').unwrap().0;
        let start = std::time::Instant::now();
        let output = if i < 12 {
            let rows = field.suggest(profile, q, None).unwrap();
            assert_eq!(rows[0].action, field.understand(profile, q).unwrap());
            if i < 3 {
                assert_eq!(rows[1].action, Action::Search(q.into(), Mode::Everything));
            }
            match &rows[0].action {
                Action::Switch(FieldTarget::App(_)) if q == "github" => "app".to_owned(),
                Action::Address(url) => {
                    assert_eq!(
                        url.domain().unwrap(),
                        match q {
                            "apple" => "www.apple.com",
                            "notion" => "www.notion.com",
                            "linear" => "linear.app",
                            "amazon" => "www.amazon.com",
                            "stripe" => "stripe.com",
                            "youtube" | "yt gpui" => "www.youtube.com",
                            "figma" => "www.figma.com",
                            "apple.com/support" => "apple.com",
                            "w Warszawa" => "en.wikipedia.org",
                            "gh gpui kit" => "github.com",
                            _ => panic!(),
                        }
                    );
                    if i >= 9 {
                        assert!(url
                            .query_pairs()
                            .any(|(_, v)| v == q.split_once(' ').unwrap().1))
                    }
                    rows[0].title.clone()
                }
                _ => panic!("{q}"),
            }
        } else if i < 26 {
            let action = field
                .understand(profile, q)
                .unwrap_or_else(|e| panic!("{q}: {e:?}"));
            if currency_query(q) {
                assert!(matches!(action, Action::Search(..)), "{q}");
            } else {
                assert!(matches!(action, Action::Answer(_)), "{q}");
            }
            let answer = answer_at(q, Some(&rates), &now).unwrap();
            let shown = match answer {
                InstantAnswer::Time {
                    destination,
                    day_change,
                    ..
                } => format!("{} ({day_change:+})", destination.local),
                InstantAnswer::Measure { number, unit } => format!("{number} {unit}"),
                InstantAnswer::Sum(n) => n,
                InstantAnswer::Date(d) => d.to_string(),
                InstantAnswer::Days(d) => d.to_string(),
                InstantAnswer::Currency {
                    number,
                    code,
                    as_of,
                } => format!("{number} {code} ({as_of})"),
                _ => panic!("{q}"),
            };
            assert_eq!(
                shown,
                [
                    "2026-12-20 01:00 (+1)",
                    "2026-12-20 01:00 (+1)",
                    "2026-12-19 20:00 (+0)",
                    "2026-12-19 11:00 (+0)",
                    "2026-12-20 05:30 (+1)",
                    "36",
                    "19.312128 km",
                    "22.22222222 °C",
                    "2500 g",
                    "443.83 PLN (2026-12-18)",
                    "46.71 EUR (2026-12-18)",
                    "2027-01-02",
                    "13",
                    "80"
                ][i - 12],
                "{q}"
            );
            shown
        } else {
            let s = map(q).await;
            let parts = s
                .about
                .parts
                .iter()
                .map(|p| p.name.as_str())
                .collect::<Vec<_>>();
            for account in &s.about.places {
                assert!(
                    zephium_search::sites_starting_with(q)
                        .iter()
                        .flat_map(|x| x.accounts())
                        .any(|p| p == *account),
                    "{q}"
                );
            }
            match q {
                "Apple" => {
                    assert!(parts.is_empty());
                    assert_eq!(s.about.url.as_ref().unwrap().path(), "/");
                }
                "ardia browser" | "przeglądarka Ardia" => {
                    assert!(s
                        .about
                        .pictures
                        .iter()
                        .all(|p| p.url.domain() != Some("race.example")));
                    assert!(s.branches.iter().flat_map(|b| &b.entries).all(|e| !e
                        .title
                        .contains("horse")
                        && e.pictures
                            .iter()
                            .all(|p| p.url.domain() != Some("race.example"))));
                    if q == "ardia browser" {
                        assert!(!s.about.pictures.is_empty())
                    }
                }
                "gpui" => assert_eq!(s.about.url.as_ref().unwrap().domain(), Some("gpui.rs")),
                "rust programming language" => {
                    assert_eq!(s.about.url.as_ref().unwrap().domain(), Some("rust.dev"));
                }
                "GitHub" => assert!(
                    s.about.official
                        && s.branch(Topic::Views).is_some()
                        && s.about.places.iter().any(|p| p.name == "GitHub")
                ),
                "lunar eclipse" => assert!(!s.about.official),
                "sony a7c II" => assert!(parts.contains(&"Manual")),
                "Stripe" => assert_eq!(parts, ["Docs", "Pricing"]),
                "Linear" => assert_eq!(parts, ["Docs", "Download"]),
                "Notion" => assert_eq!(parts, ["Pricing", "Sign in"]),
                "Figma" => assert_eq!(parts, ["Support", "Blog"]),
                "Discord" => assert_eq!(parts, ["Download", "Support"]),
                "Zephium" => assert!(s.compact() && !s.about.official),
                _ => panic!("{q}"),
            }
            format!(
                "{:?} {parts:?} {:?} ({} pictures, {} reads)",
                s.about.url.as_ref().and_then(|u| u.domain()),
                s.topics().collect::<Vec<_>>(),
                s.about.pictures.len(),
                s.wants.len()
            )
        };
        println!("{q} | {output} | {:?}", start.elapsed());
    }
}

#[test]
fn uncertain_or_incomplete_inputs_do_not_guess() {
    let now = "2026-12-25T12:00:00+01:00[Europe/Warsaw]".parse().unwrap();
    let rates = Rates::parse(include_bytes!("fixtures/rates.json")).unwrap();
    for q in [
        "100 EUR to PLN",
        "1,000 kg to g",
        "1 kg to m",
        "-400 c to f",
        "5 / 0",
        "100 + 15%",
        "0.000001% of 100000000",
        "1 / 3000000",
        "1 / 3 * 3000000",
        "15% von",
        "2026-02-29 + 1 day",
        "12pm cst in poland",
        "2026-03-08 02:30 sf to berlin",
        "2026-11-01 01:30 sf to berlin",
        "4pm pst sf in poland tomorrow",
    ] {
        assert!(answer_at(q, Some(&rates), &now).is_none(), "{q}");
    }
    assert_eq!(
        instant("1 / 3", None),
        Some(InstantAnswer::Sum("≈ 0.333333".into()))
    );
    assert!(
        Rates::parse(br#"[{"date":"2026-12-19","base":"EUR","quote":"USD","rate":0}]"#).is_none()
    );
}

#[test]
fn shortcuts_keep_their_profile_and_cannot_override_a_typed_address() {
    use zephium_core::search::ShortcutRegistry;
    let profile = 1.into();
    let registry=ShortcutRegistry::from_setting(r#"[{"id":"custom:library","name":"Library","keywords":["lib"],"search_url":"https://books.example/search?q={query}","home_url":"https://books.example/","domain":"books.example","enabled":true}]"#).unwrap();
    let field = Field::new(
        profile,
        [FieldEntry {
            target: FieldTarget::App(1.into()),
            title: "Apple".into(),
            address: "https://apple.com.fake.example/".into(),
        }],
    )
    .with_shortcuts(registry);
    assert_eq!(field.shortcut(profile, "lib ").unwrap().title, "Library");
    assert!(field.shortcut(2.into(), "lib cats").is_none());
    assert!(field.shortcut(profile, "yt cats").is_none());
    assert!(field.shortcut(profile, "lib file:///etc/notes").is_none());
    let Action::Address(url) = field.understand(profile, "lib tea & coffee").unwrap() else {
        panic!()
    };
    assert_eq!(
        url.query_pairs().collect::<Vec<_>>(),
        [("q".into(), "tea & coffee".into())]
    );
    let Action::Address(url) = field.understand(profile, "apple").unwrap() else {
        panic!()
    };
    assert_eq!(url.domain(), Some("www.apple.com"));
}

#[test]
fn language_and_region_are_independent_on_the_default_engine() {
    let mut request = Request::new("C++ & tea", Mode::Everything);
    request.language = "en-GB".into();
    for (country, expected) in [("", "gb"), ("PL", "pl")] {
        request.country = country.into();
        let url = request.engine_page(SearchEngine::default()).unwrap();
        assert!(SearchEngine::Google.shows_results_for(&url, "C++ & tea"));
        assert!(url.query_pairs().any(|(k, v)| k == "hl" && v == "en"));
        assert!(url.query_pairs().any(|(k, v)| k == "gl" && v == expected));
    }
    request.language.clear();
    let url = request.engine_page(SearchEngine::default()).unwrap();
    assert!(url.query_pairs().any(|(k, v)| k == "gl" && v == "pl"));
    assert!(!url.query_pairs().any(|(k, _)| k == "hl"));
}

#[tokio::test]
async fn localized_results_preserve_distinct_products_and_the_original_query() {
    let mut req = Request::new("Apple", Mode::Everything);
    req.language = "pl".into();
    req.country = "PL".into();
    let engine = SearchEngine::default();
    let url = req.engine_page(engine).unwrap();
    assert!(engine.shows_results_for(&url, "Apple"));
    assert_eq!(engine, SearchEngine::Google);
    assert!(url.query_pairs().any(|(k, v)| k == "hl" && v == "pl"));
    assert!(url.query_pairs().any(|(k, v)| k == "gl" && v == "pl"));
    let alternative = req.engine_page(SearchEngine::DuckDuckGo).unwrap();
    assert!(alternative
        .query_pairs()
        .any(|(k, v)| k == "kl" && v == "pl-pl"));
    let reader=Saved("<main><article><h2><a href='https://apple.com/en/store?id=1'>Apple store</a></h2></article><article><h2><a href='https://apple.com/pl/store?id=1'>Apple sklep</a></h2></article><article><h2><a href='https://apple.com/pl/store?id=2'>Apple sklep 2</a></h2></article></main>".into());
    let subject = HiddenPage {
        engine,
        reader: &reader,
    }
    .search(req, Access::Private, |_| {})
    .await
    .unwrap();
    assert_eq!(subject.request().query, "Apple");
    assert_eq!(subject.hits().len(), 2);
    assert!(subject
        .hits()
        .iter()
        .all(|h| h.first.item.url.path() == "/pl/store"));
}

// First three web results per query on 2026-12-19, without snippets or tracking.
// The TSV preserves source order. The wrapper only adapts those fields to the parser.
#[tokio::test]
async fn newer_products_have_evidence_without_the_catalog() {
    for (q, domain) in [
        ("Cursor", "cursor.com"),
        ("Supabase", "supabase.com"),
        ("Cluely", "cluely.com"),
        ("Mintlify", "www.mintlify.com"),
        ("CodeRabbit", "www.coderabbit.ai"),
    ] {
        assert!(known_site(q).is_none());
        assert!(!sites_starting_with(q).iter().any(|s| s.address == domain));
        let mut html = "<main>".to_owned();
        for row in include_str!("fixtures/products.tsv").lines() {
            let cols: Vec<_> = row.split('\t').collect();
            if cols[0] == q {
                html += &format!(
                    "<article><h2><a href='{}'>{}</a></h2></article>",
                    cols[1],
                    cols[2].replace('&', "&amp;")
                )
            }
        }
        let subject = HiddenPage {
            engine: SearchEngine::default(),
            reader: &Saved(html + "</main>"),
        }
        .search(Request::new(q, Mode::Everything), Access::Private, |_| {})
        .await
        .unwrap();
        let about = Story::new(&subject, &Details::default()).about;
        assert!(about.official, "{q}");
        assert_eq!(about.url.unwrap().domain(), Some(domain), "{q}");
    }
}

#[test]
fn ambiguous_names_and_titles_never_grant_return() {
    let profile = 1.into();
    let f = Field::new(profile, []);
    let rows = f.suggest(profile, "rust", None).unwrap();
    assert!(matches!(rows[0].action, Action::Search(..)));
    assert_eq!(rows[1].kind, Some("Programming language"));
    assert!(rows[2].kind.unwrap().contains("video game"));
    assert_ne!(rows[1].action, rows[2].action);
    assert!(matches!(
        f.understand(profile, "pyth").unwrap(),
        Action::Search(..)
    ));
    assert!(
        matches!(f.understand(profile,"python").unwrap(),Action::Address(u) if u.domain()==Some("www.python.org"))
    );
    for name in ["Linear", "Arc", "Notion"] {
        let rows = f.suggest(profile, name, None).unwrap();
        let kinds: std::collections::HashSet<_> = rows
            .iter()
            .filter(|s| s.title == name)
            .filter_map(|s| s.kind)
            .collect();
        assert_eq!(kinds.len(), 2, "{name}");
    }
    assert!(sites_starting_with("a").is_empty());
}

#[tokio::test]
async fn catalog_profiles_need_a_matching_site_and_yield_to_its_own_links() {
    let story = map("Stripe").await;
    assert!(story.about.places.iter().any(|p| p.name == "GitHub"));
    let home = story.about.url.clone().unwrap();
    let doc = zephium_map::Doc::from_html(
        &home,
        br#"<nav><a href="https://github.com/new-name">Code</a></nav>"#,
        None,
        zephium_map::DocLimits::SITE_PAGE,
    )
    .unwrap();
    let mut story = story;
    story.fill_page(&home, Some(&detail(&doc)));
    let accounts: Vec<_> = story
        .about
        .places
        .iter()
        .filter(|p| p.name == "GitHub")
        .map(|p| p.url.path())
        .collect();
    assert_eq!(accounts, ["/new-name"]);
    let page = Saved(
        "<main><article><h2><a href='https://stripe.example/'>Stripe</a></h2></article></main>"
            .into(),
    );
    let subject = HiddenPage {
        reader: &page,
        engine: SearchEngine::default(),
    }
    .search(
        Request::new("Stripe", Mode::Everything),
        Access::Private,
        |_| {},
    )
    .await
    .unwrap();
    let about = Story::new(&subject, &Details::default()).about;
    assert!(!about.official && about.places.is_empty());
}

#[cfg(feature = "check-pages")]
#[tokio::test]
async fn capture_has_no_page_secrets_and_replays_offline() {
    let page=Saved("<main><article><h2><a href='https://stripe.com/'>Stripe</a></h2><p>secret@example.org</p></article><article><h2><a href='https://secret.stripe.com/pricing/secret?token=secret#secret'>Pricing for secret</a></h2></article></main>".into());
    let subject = HiddenPage {
        reader: &page,
        engine: SearchEngine::default(),
    }
    .search(
        Request::new("Stripe", Mode::Everything),
        Access::Ordinary,
        |_| {},
    )
    .await
    .unwrap();
    assert!(capture::save(&subject, "private query").is_none());
    let bytes = capture::save(&subject, "Stripe").unwrap();
    assert!(!std::str::from_utf8(&bytes).unwrap().contains("secret"));
    let (before, story) = capture::replay_page(&bytes, "Stripe").unwrap();
    assert_eq!(before, capture::summary(&story));
    assert!(story.about.official && story.about.parts.iter().any(|p| p.name == "Pricing"));
    assert!(capture::replay_page(&bytes, "Linear").is_err());
    assert!(capture::replay_page(&bytes[..bytes.len() / 2], "Stripe").is_err());
}

#[test]
fn whole_phrases_keep_precision_and_decline_ambiguous_units() {
    let now = "2026-12-19T12:00:00+01:00[Europe/Warsaw]".parse().unwrap();
    let profile = 1.into();
    let field = Field::new(profile, []);
    for (q, expected) in [
        ("time difference warsaw tokyo", "Tokyo +8 h · Warsaw"),
        ("how many days until christmas", "6 days"),
        ("18% tip on 64", "11.52 tip · 75.52 total"),
        ("5 ft 11 in cm", "180.3 cm"),
        ("1 cup in ml", "236.6 ml (US cup)"),
        ("3/4 of 260", "195"),
        ("what is 12 eur + 23%", "€14.76"),
    ] {
        assert_eq!(
            answer_at(q, None, &now).unwrap().display("en-US", false),
            expected,
            "{q}"
        );
        assert!(
            matches!(field.understand(profile, q), Ok(Action::Answer(_))),
            "{q}"
        );
    }
    let distance = answer_at("12 mi in km", None, &now).unwrap();
    assert_eq!(distance.display("pl-PL", false), "19,3 km");
    assert_eq!(distance.display("pl-PL", true), "19,312128 km");
    for q in ["5 ft 12 in cm", "3/0 of 260", "12 eur - 101%"] {
        assert!(answer_at(q, None, &now).is_none(), "{q}");
    }
}
