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
    for prefix in ["gith", "githu", "github"] {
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
}
