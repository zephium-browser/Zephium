use zephium_search::{Action, Field, FieldEntry, FieldTarget, WebSuggestions};

#[test]
fn short_prefixes_only_offer_plausible_destinations() {
    let profile = 1.into();
    for locale in ["en-US", "pl-PL", "de-DE"] {
        let field = Field::new(profile, []).with_locale(locale);
        let destinations = |prefix| {
            let rows = field.suggest(profile, prefix, None).unwrap();
            assert_eq!(
                rows[0].action,
                field.understand(profile, prefix).unwrap(),
                "{locale} {prefix}"
            );
            rows.into_iter()
                .filter_map(|s| match s.action {
                    Action::Address(url) => {
                        Some(url.domain().unwrap().trim_start_matches("www.").to_owned())
                    }
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        for (prefix, host) in [
            ("yo", "youtube.com"),
            ("you", "youtube.com"),
            ("yout", "youtube.com"),
            ("not", "notion.com"),
            ("doc", "docs.google.com"),
            ("wiki", "wikipedia.org"),
            ("tel", "telegram.org"),
            ("har", "harvard.edu"),
            ("mit", "mit.edu"),
            ("le mo", "lemonde.fr"),
            ("python", "python.org"),
            ("react", "react.dev"),
        ] {
            assert_eq!(destinations(prefix), [host], "{locale} {prefix}");
        }
        assert!(destinations("kor").is_empty());
        assert_eq!(destinations("arc")[0], "arc.net");
        assert_eq!(destinations("rust")[0], "rust-lang.org");
        assert_eq!(destinations("swift")[0], "swift.org");
        if locale == "pl-PL" {
            for (prefix, host) in [
                ("alle", "allegro.pl"),
                ("alleg", "allegro.pl"),
                ("allegro", "allegro.pl"),
                ("one", "onet.pl"),
                ("mba", "mbank.pl"),
                ("inpo", "inpost.pl"),
                ("pkp", "pkp.pl"),
                ("play", "play.pl"),
            ] {
                assert_eq!(destinations(prefix), [host], "{prefix}");
            }
            for q in ["uni", "uniwersytet"] {
                let hits = destinations(q);
                assert_eq!(hits[0], "uw.edu.pl");
                assert!(hits.iter().all(|h| h.ends_with(".pl")));
                assert!(field.suggest(profile, q, None).unwrap()[1]
                    .title
                    .starts_with("Uniwersytet"));
            }
        } else {
            assert_eq!(destinations("play"), ["playstation.com"]);
        }
        if locale == "de-DE" {
            for (prefix, host) in [
                ("ott", "otto.de"),
                ("db", "bahn.de"),
                ("spa", "sparkasse.de"),
            ] {
                assert_eq!(destinations(prefix), [host]);
            }
        }
    }
}

#[test]
fn personal_rows_win_once_and_web_completions_cannot_move_them() {
    let profile = 1.into();
    let app = FieldTarget::App(1.into());
    let card = FieldTarget::Card(1.into(), 2.into(), 3.into());
    let workspace = FieldTarget::Workspace(1.into(), 2.into());
    let field = Field::new(
        profile,
        [
            FieldEntry {
                title: "GitHub home".into(),
                address: "https://www.github.com/".into(),
                target: FieldTarget::History,
            },
            FieldEntry {
                title: "GitHub".into(),
                address: "https://github.com/".into(),
                target: app.clone(),
            },
            FieldEntry {
                title: "GitHub review".into(),
                address: "https://github.com/".into(),
                target: FieldTarget::Card(1.into(), 2.into(), 4.into()),
            },
            FieldEntry {
                title: "Git reference".into(),
                address: "https://example.org/ref".into(),
                target: card.clone(),
            },
            FieldEntry {
                title: "Git notes".into(),
                address: String::new(),
                target: workspace.clone(),
            },
            FieldEntry {
                title: "Git guide".into(),
                address: "https://example.org/guide".into(),
                target: FieldTarget::History,
            },
        ],
    );
    let local = field.suggest(profile, "git", None).unwrap();
    let web = WebSuggestions::parse(profile, "git", br#"["git",["git news","git tips"]]"#).unwrap();
    let later = field.suggest(profile, "git", Some(&web)).unwrap();
    assert!(later.len() > local.len());
    assert!(local.iter().zip(&later).all(|(a, b)| a.action == b.action));
    assert_eq!(local[0].action, field.understand(profile, "git").unwrap());
    assert_eq!(local.len(), 6);
    assert!(matches!(&local[5].action,Action::Address(u) if u.domain()==Some("git-scm.com")));
    for target in [app.clone(), card, workspace] {
        assert!(local[1..5]
            .iter()
            .any(|r| r.action == Action::Switch(target.clone())));
    }
    let full = field.suggest(profile, "github", None).unwrap();
    assert_eq!(full[0].action, Action::Switch(app));
    assert_eq!(full.len(), 2);
    assert!(matches!(full[1].action, Action::Search(..)));

    let field = Field::new(
        profile,
        [
            FieldEntry {
                title: "GitHub plans".into(),
                address: String::new(),
                target: FieldTarget::Workspace(1.into(), 2.into()),
            },
            FieldEntry {
                title: "My issues".into(),
                address: "https://github.com/issues".into(),
                target: FieldTarget::History,
            },
        ],
    );
    for prefix in ["gith", "githu"] {
        let rows = field.suggest(profile, prefix, None).unwrap();
        assert_eq!(rows[0].action, field.understand(profile, prefix).unwrap());
        assert!(matches!(rows[0].action, Action::Search(..)));
        assert!(matches!(
            rows[1].action,
            Action::Switch(FieldTarget::Workspace(..))
        ));
        assert!(matches!(&rows[2].action, Action::Address(u) if u.path() == "/issues"));
        assert_eq!(rows.len(), 3);
    }
    let rows = field.suggest(profile, "github", None).unwrap();
    assert!(matches!(&rows[0].action, Action::Address(u) if u.as_str() == "https://github.com/"));
    assert!(matches!(rows[1].action, Action::Search(..)));
    assert!(matches!(
        rows[2].action,
        Action::Switch(FieldTarget::Workspace(..))
    ));
    assert!(matches!(&rows[3].action, Action::Address(u) if u.path() == "/issues"));
}

#[test]
fn exact_sites_prefer_personal_homes_but_never_a_lookalike_or_page_title() {
    let profile = 1.into();
    let visit = |address: &str| FieldEntry {
        target: FieldTarget::History,
        title: "GitHub".into(),
        address: address.into(),
    };
    let field = Field::new(
        profile,
        [
            visit("https://www.github.com.evil.example/"),
            visit("https://gіthub.com/"),
            visit("https://github.com:8080/"),
            visit("http://github.com/"),
            visit("https://github.com/settings"),
            visit("https://youtube.com/"),
            visit("https://www.mywork.example/"),
        ],
    );
    for (input, home) in [
        ("  GiThUb", "https://github.com/"),
        ("youtube", "https://youtube.com/"),
        ("amazon", "https://www.amazon.com/"),
        ("mywork", "https://www.mywork.example/"),
        (
            "github.com.evil.example",
            "https://github.com.evil.example/",
        ),
    ] {
        let rows = field.suggest(profile, input, None).unwrap();
        assert!(
            matches!(&rows[0].action, Action::Address(url) if url.as_str() == home),
            "{input}"
        );
        assert_ne!(rows[0].kind, Some("Site search"), "{input}");
    }
    for input in ["gіthub", "yoսtube", "amazоn", "уt dogs", "githu"] {
        assert!(
            matches!(field.understand(profile, input), Ok(Action::Search(..))),
            "{input}"
        );
    }
    assert_eq!(
        field.understand(2.into(), "mywork"),
        Err(zephium_search::Error::Refused)
    );
}

#[test]
fn shortcuts_use_the_selected_destination_and_only_the_query_words() {
    let profile = 1.into();
    let field = Field::new(profile, []);
    let words = "café & thé #3";
    for (key, destination) in [
        ("gi", "www.google.com/search?tbm=isch&q="),
        ("!maps", "www.google.com/maps/search/"),
        ("gv", "www.google.com/search?tbm=vid&q="),
        ("!VIDEOS", "www.google.com/search?tbm=vid&q="),
        ("  yt", "www.youtube.com/results?search_query="),
        ("gh", "github.com/search?q="),
        ("!r", "www.reddit.com/search/?q="),
        ("w", "en.wikipedia.org/w/index.php?search="),
        ("!a", "www.amazon.com/s?k="),
    ] {
        let rows = field
            .suggest(profile, &format!("{key} {words}"), None)
            .unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].shortcut_query.as_deref(), Some(words));
        let expected = format!("https://{destination}caf%C3%A9%20%26%20th%C3%A9%20%233");
        assert!(
            matches!(&rows[0].action, Action::Address(url) if url.as_str() == expected),
            "{key}"
        );
    }
    let suffix = field.suggest(profile, "tacos !maps", None).unwrap();
    assert_eq!(suffix[0].shortcut_query.as_deref(), Some("tacos"));
    for text in [
        "a cat",
        "gm everyone",
        "videos of kittens",
        "maps of Europe",
    ] {
        assert!(field.shortcut(profile, text).is_none());
    }
}

#[test]
fn rejected_shortcut_queries_cannot_fall_back_to_an_ordinary_search() {
    let profile = 1.into();
    let field = Field::new(profile, []);
    for input in [
        "",
        "  ",
        "gv /Users/me/Documents",
        "!maps C:\\notes",
        "yt file:///notes",
        "gh a\0b",
        &"yt ".repeat(10_000),
    ] {
        assert!(matches!(
            field.suggest(profile, input, None),
            Err(zephium_search::Error::Invalid)
        ));
    }
}

#[test]
fn a_workspace_named_like_a_site_still_opens_by_its_name() {
    let profile = 1.into();
    let workspace = FieldTarget::Workspace(1.into(), 2.into());
    let field = Field::new(
        profile,
        [FieldEntry {
            title: "GitHub".into(),
            address: String::new(),
            target: workspace.clone(),
        }],
    );
    assert_eq!(
        field.understand(profile, "github"),
        Ok(Action::Switch(workspace))
    );
}
