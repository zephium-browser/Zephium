//! Living answers, from recorded ones only, but for the last.

use jiff::civil::date;
use zephium_core::thing::Fact;

use crate::{
    about::{about, About},
    tests::{asked, known, NOW},
    Known,
};

macro_rules! recorded {
    ($name:literal) => {
        include_str!(concat!("../../tests/data/", $name))
    };
}

fn rows(fact: &Fact) -> Vec<(&str, &str)> {
    fact.rows
        .iter()
        .map(|(a, b)| (a.as_str(), b.as_str()))
        .collect()
}

fn days_off(country: &str, year: Option<i16>) -> About {
    About::Holidays {
        country: country.into(),
        region: String::new(),
        year,
    }
}

#[tokio::test]
async fn the_next_day_off_is_told_and_kept() {
    let known = known(vec![(
        &["openholidaysapi.org/PublicHolidays", "countryIsoCode=PL"],
        recorded!("holidays-pl.json"),
    )]);
    let question = about("dni wolne od pracy", "pl", "pl").unwrap();
    assert_eq!(question, days_off("PL", None));
    let fact = known.fact(&question, "pl").await.unwrap();
    assert_eq!(fact.name, "Nowy Rok, Polska");
    assert_eq!(fact.is, "1 stycznia 2027");
    assert_eq!(fact.also, "jutro");
    assert_eq!(fact.days[0], ("2027-01-01".into(), "Nowy Rok".into()));
    assert!(fact.days.len() <= 12);
    assert_eq!(rows(&fact)[0].0, "Sklepy");
    assert_eq!(fact.from[0].name, "OpenHolidays API, ODbL");
    assert_eq!(fact.asked, NOW);
    assert_eq!(known.fact(&question, "pl").await.unwrap(), fact);
    assert_eq!(asked(&known).len(), 1);
}

#[tokio::test]
async fn a_year_that_was_asked_for_is_told_whole() {
    let known = known(vec![(
        &["openholidaysapi.org/PublicHolidays"],
        recorded!("holidays-pl.json"),
    )]);
    let fact = known.fact(&days_off("PL", Some(2027)), "en").await.unwrap();
    assert_eq!(fact.name, "Public holidays in Poland 2027");
    assert_eq!(fact.is, "14 days off");
    // The ones on a Sunday give way, and are still named.
    assert!(fact.days.len() <= 12);
    assert_eq!(rows(&fact)[0].0, "On Sundays");
}

#[tokio::test]
async fn bank_holidays_of_the_kingdom_come_from_its_government() {
    let known = known(vec![(
        &["www.gov.uk/bank-holidays.json"],
        recorded!("holidays-gb.json"),
    )]);
    let question = about("bank holidays scotland 2027", "PL", "en").unwrap();
    let fact = known.fact(&question, "en").await.unwrap();
    assert_eq!(fact.name, "Public holidays in Scotland 2027");
    assert!(fact.days.iter().any(|(_, name)| name.contains("Andrew")));
    assert!(fact.from[0].name.contains("Open Government Licence"));
}

#[tokio::test]
async fn school_holidays_are_told_as_one_says_them() {
    let known = known(vec![(
        &[
            "openholidaysapi.org/SchoolHolidays",
            "subdivisionCode=PL-MZ",
        ],
        recorded!("school-mz.json"),
    )]);
    let question = about("ferie zimowe mazowieckie", "PL", "pl").unwrap();
    let fact = known.fact(&question, "en").await.unwrap();
    assert_eq!(fact.name, "Winter Holidays in Mazowieckie");
    assert_eq!(fact.is, "1 to 14 February 2027");
    assert_eq!(fact.also, "in 32 days");
    assert_eq!(fact.days[0].0, "2027-02-01/2027-02-14");
}

#[tokio::test]
async fn trading_sundays_need_nobody_to_be_asked() {
    let known = known(Vec::new());
    let question = about("czy w niedzielę sklepy otwarte", "PL", "pl").unwrap();
    let fact = known.fact(&question, "pl").await.unwrap();
    assert_eq!(fact.name, "Najbliższa niedziela handlowa");
    assert_eq!(fact.is, "31 stycznia 2027");
    assert_eq!(fact.also, "za 31 dni");
    assert!(asked(&known).is_empty());
    // As the government lists them for 2026.
    let listed = [
        (1, 25),
        (3, 29),
        (4, 26),
        (6, 28),
        (8, 30),
        (12, 6),
        (12, 13),
        (12, 20),
    ];
    let ours = super::shops::trading(2026);
    assert_eq!(ours, listed.map(|(m, d)| date(2026, m, d)));
    assert_eq!(super::shops::easter(2027), Some(date(2027, 3, 28)));
}

#[tokio::test]
async fn what_must_not_leave_is_not_asked_about() {
    let known = known(Vec::new());
    for words in [
        "jan.kowalski@example.com",
        "600 100 200",
        "ul. Długa 5 Kraków",
        "00-950 Warszawa",
        "https://example.com/a",
    ] {
        assert_eq!(about(words, "PL", "pl"), None, "{words}");
        let question = About::Word {
            word: words.into(),
            language: "en".into(),
        };
        assert_eq!(known.fact(&question, "en").await, None, "{words}");
    }
    assert!(asked(&known).is_empty());
}

#[tokio::test]
async fn a_question_in_code_is_answered_with_its_author_and_licence() {
    let mut known = known(vec![
        (&["/search/advanced"], recorded!("stack-search.json")),
        (&["/answers"], recorded!("stack-answers.json")),
    ]);
    let question = about("rust borrowed value does not live long enough", "PL", "en").unwrap();
    // Off until the site's agreement is accepted: nothing is sent.
    assert_eq!(known.fact(&question, "en").await, None);
    assert!(asked(&known).is_empty());
    known.asks_stack = true;
    let fact = known.fact(&question, "en").await.unwrap();
    assert_eq!(fact.name, "Rust: Borrowed value does not live long enough");
    assert_eq!(fact.also, "accepted answer, score 4");
    assert_eq!(fact.url, "https://stackoverflow.com/a/1");
    assert_eq!(fact.from[0].name, "Jane Ö, CC BY-SA 4.0");
    let steps: Vec<(&str, bool)> = fact
        .steps
        .iter()
        .map(|s| (s.text.as_str(), s.code))
        .collect();
    assert_eq!(
        steps,
        [
            ("The value is dropped at the end of the block.", false),
            ("let x;\n{\n    let y = 5;\n    x = &y; // <- here\n}", true),
            ("Move y out.", false),
        ]
    );
}

#[test]
fn an_error_line_leaves_without_what_is_of_this_machine() {
    let line = "TypeError: x is not a function at /Users/someone/app/index.js:3 on 192.168.1.20 token sk-abc123def456";
    let Some(About::Trouble { words }) = about(line, "PL", "en") else {
        panic!("not taken");
    };
    assert_eq!(words, "TypeError: x is not a function at on token");
}

#[tokio::test]
async fn a_word_is_told_by_the_wiktionary_of_the_language_it_was_asked_in() {
    let known = known(vec![
        (
            &["en.wiktionary.org", "/definition/serendipity"],
            recorded!("word-en.json"),
        ),
        (&["pl.wiktionary.org"], recorded!("word-pl.json")),
        (
            &["de.wiktionary.org", "titles=feierabend|Feierabend"],
            recorded!("word-de.json"),
        ),
    ]);
    for (words, language, name, part, first) in [
        (
            "what does serendipity mean",
            "en",
            "serendipity",
            "noun",
            "The phenomenon",
        ),
        (
            "co znaczy dzień",
            "pl",
            "dzień",
            "rzeczownik, rodzaj męskorzeczowy",
            "okres od świtu",
        ),
        (
            "was bedeutet feierabend",
            "de",
            "Feierabend",
            "Substantiv, m",
            "Zeitspanne oder",
        ),
    ] {
        let question = about(words, "PL", language).unwrap();
        let fact = known.fact(&question, language).await.unwrap();
        assert_eq!(fact.name, name);
        assert_eq!(fact.also, part);
        assert!(fact.is.starts_with(first), "{}", fact.is);
        assert_eq!(fact.from[0].name, "Wiktionary, CC BY-SA 4.0");
        assert!(fact
            .url
            .starts_with(&format!("https://{language}.wiktionary.org/wiki/")));
    }
}

#[tokio::test]
async fn a_food_is_told_by_its_code_or_name() {
    let known = known(vec![
        (
            &["search.openfoodfacts.org", "q=ptasie mleczko"],
            recorded!("food-search.json"),
        ),
        (&["/api/v2/product/"], recorded!("food-product.json")),
    ]);
    let question = about("3017620422003", "PL", "pl").unwrap();
    let fact = known.fact(&question, "pl").await.unwrap();
    assert_eq!(fact.is, "539 kcal w 100 g");
    assert_eq!(rows(&fact)[1], ("Tłuszcz", "30,9 g"));
    assert_eq!(rows(&fact)[7], ("Alergeny", "mleko, orzechy, soja"));
    assert_eq!(
        fact.url,
        "https://world.openfoodfacts.org/product/3017620422003"
    );
    assert_eq!(fact.from[0].name, "Open Food Facts, ODbL");
    assert!(fact
        .picture
        .starts_with("https://images.openfoodfacts.org/"));
    assert_eq!(asked(&known).len(), 1);

    let question = about("ile kalorii ma ptasie mleczko", "PL", "pl").unwrap();
    assert!(known.fact(&question, "pl").await.is_some());
    let requests = asked(&known);
    assert!(requests[1].contains("search.openfoodfacts.org"));
    assert!(requests[2].contains("/api/v2/product/5901588058665.json"));
}

#[tokio::test]
async fn a_long_number_that_is_no_bar_code_stays_here() {
    let known = known(Vec::new());
    for words in ["3017620422004", "kalorie 600100200", "48600100200"] {
        assert_eq!(about(words, "PL", "pl"), None, "{words}");
        let question = About::Food {
            name_or_code: words.into(),
        };
        assert_eq!(known.fact(&question, "pl").await, None);
    }
    assert!(asked(&known).is_empty());
}

#[tokio::test]
async fn how_long_a_release_is_supported_is_told_from_the_list_of_them() {
    let known = known(vec![
        (&["/products/ubuntu"], recorded!("support-ubuntu.json")),
        (
            &["endoflife.date/api/v1/products"],
            recorded!("support-list.json"),
        ),
    ]);
    let question = about("ubuntu 24.04 end of life", "PL", "en").unwrap();
    let fact = known.fact(&question, "en").await.unwrap();
    assert_eq!(fact.name, "Ubuntu 24.04 'Noble Numbat' (LTS)");
    assert_eq!(fact.is, "support until 31 May 2029");
    assert_eq!(fact.also, "in 882 days");
    assert_eq!(fact.days.len(), 1);

    let question = about("do kiedy wsparcie ubuntu 25.04", "PL", "pl").unwrap();
    let fact = known.fact(&question, "pl").await.unwrap();
    assert_eq!(fact.is, "wsparcie skończyło się 15 stycznia 2026");
    assert!(fact.also.ends_with("dni temu"), "{}", fact.also);

    // The count is to the answer's own day, not to the next one still ahead.
    assert!(!fact.also.starts_with("za "));

    // Without a version: the ones still looked after.
    let question = about("ubuntu eol", "PL", "en").unwrap();
    let fact = known.fact(&question, "en").await.unwrap();
    assert!(fact.rows.len() > 1);
    assert_eq!(fact.rows[0].1, "until 15 July 2027");
    let lists = asked(&known);
    assert_eq!(lists.iter().filter(|r| r.ends_with("/products")).count(), 1);
}

#[tokio::test]
async fn the_newest_release_of_a_name_is_of_its_best_known_repository() {
    let known = known(vec![
        (
            &["/search/repositories", "q=ripgrep in:name"],
            recorded!("release-search.json"),
        ),
        (
            &["/repos/BurntSushi/ripgrep/releases/latest"],
            recorded!("release-latest.json"),
        ),
    ]);
    let question = about("ripgrep latest release", "PL", "en").unwrap();
    let fact = known.fact(&question, "en").await.unwrap();
    assert_eq!(fact.name, "ripgrep");
    assert_eq!(rows(&fact)[0], ("Repository", "BurntSushi/ripgrep"));
    assert!(fact.rows.len() > 1 && fact.rows.len() <= 8);
    assert!(fact
        .url
        .starts_with("https://github.com/BurntSushi/ripgrep/releases/"));
    assert!(fact.also.starts_with("released "));

    // Nobody well known goes by this name.
    let question = about("latest version of ripgrp", "PL", "en").unwrap();
    assert_eq!(known.fact(&question, "en").await, None);
}

#[test]
fn what_changed_is_read_as_whole_plain_lines() {
    let body = "## Fixes\n* [#12](https://x), [#13](https://y):\n  Reads `a` file\n  whole again.\n- io: stop early ([#14])\n\nThanks.";
    assert_eq!(
        super::release::changes(body),
        ["Reads a file whole again.", "io: stop early"]
    );
}

#[tokio::test]
async fn the_known_holes_of_a_version_are_listed_with_what_fixes_them() {
    let empty = r#"{}"#;
    let known = known(vec![
        (
            &["api.osv.dev", r#""ecosystem":"npm""#, "lodash"],
            recorded!("weak-lodash.json"),
        ),
        (&["api.osv.dev"], empty),
    ]);
    let question = about("lodash 4.17.15 vulnerability", "PL", "en").unwrap();
    let fact = known.fact(&question, "en").await.unwrap();
    assert_eq!(fact.name, "lodash 4.17.15");
    assert_eq!(fact.is, "5 known vulnerabilities");
    assert_eq!(fact.also, "all of them fixed in 4.18.0");
    // The worst stand first.
    assert_eq!(fact.rows[0].0, "CVE-2021-23337");
    assert!(
        fact.rows[0].1.ends_with("(fixed in 4.17.21)"),
        "{}",
        fact.rows[0].1
    );
    assert_eq!(asked(&known).len(), 3);
    assert_eq!(fact.from.len(), 2);

    // With the store named only that one is asked; none found tells nothing.
    let question = about("pip lodash@4.17.15 cve", "PL", "en").unwrap();
    assert_eq!(known.fact(&question, "en").await, None);
    assert_eq!(asked(&known).len(), 4);
}

#[tokio::test]
async fn the_air_is_the_nearest_stations_last_hour() {
    let known = known(vec![
        (&["/stations/json"], recorded!("air-stations.json")),
        (
            &["/airquality/json", "date_from=2026-12-30"],
            recorded!("air-berlin.json"),
        ),
    ]);
    let question = about("air quality berlin", "DE", "en").unwrap();
    let fact = known.fact(&question, "en").await.unwrap();
    assert_eq!(fact.name, "Air: Berlin");
    assert_eq!(fact.is, "good");
    assert!(
        fact.also.starts_with("measured at 15:00, Berlin "),
        "{}",
        fact.also
    );
    assert_eq!(rows(&fact)[0], ("PM2.5", "3 µg/m³, very good"));
    assert_eq!(fact.from[0].name, "Umweltbundesamt, dl-de/by-2-0");
}

#[tokio::test]
async fn old_air_is_not_told_and_polands_is_not_asked_for_yet() {
    let mut known = known(vec![
        (&["/stations/json"], recorded!("air-stations.json")),
        (&["/airquality/json"], recorded!("air-old.json")),
        (&["/station/findAll"], recorded!("air-gios-stations.json")),
        (&["/aqindex/getIndex/"], recorded!("air-gios.json")),
    ]);
    let berlin = about("feinstaub berlin", "DE", "de").unwrap();
    assert_eq!(known.fact(&berlin, "de").await, None);
    // Two stations are tried, no more.
    assert_eq!(asked(&known).len(), 3);

    let krakow = about("jakość powietrza w krakowie", "PL", "pl").unwrap();
    assert_eq!(
        krakow,
        About::Air {
            place: "Kraków".into()
        }
    );
    assert_eq!(known.fact(&krakow, "pl").await, None);
    assert_eq!(asked(&known).len(), 3);

    known.asks_gios = true;
    // Asked for in another language, so that the silence just kept is not told.
    let fact = known.fact(&krakow, "en").await.unwrap();
    assert_eq!(fact.is, "good");
    assert_eq!(fact.from[0].name, "GIOŚ");
    assert_eq!(rows(&fact)[0], ("PM2.5", "very good"));
}

#[tokio::test]
async fn a_teams_next_match_is_told_in_the_hours_of_who_asks() {
    let known = known(vec![
        (
            &["/getmatchesbyteam/FC%20Bayern%20M%C3%BCnchen/0/8"],
            recorded!("match-bayern.json"),
        ),
        (&["/2026-27/en.1.json"], recorded!("match-arsenal.json")),
    ]);
    let question = about("kiedy gra bayern", "PL", "pl").unwrap();
    let fact = known.fact(&question, "pl").await.unwrap();
    assert_eq!(
        fact.name,
        "Borussia Mönchengladbach – FC Bayern München, 17:30"
    );
    assert_eq!(fact.is, "9 stycznia 2027");
    assert_eq!(fact.also, "za 9 dni");
    // The women's side is another team.
    assert!(fact.days.iter().all(|(_, pair)| !pair.contains("Frauen")));
    assert_eq!(fact.from[0].name, "OpenLigaDB, ODbL");

    let question = about("when do arsenal play", "GB", "en").unwrap();
    let fact = known.fact(&question, "en").await.unwrap();
    assert!(fact.name.contains("Arsenal FC"));
    assert!(fact.days.len() == 3 && fact.days[0].0.as_str() > "2026-12-31");
    assert_eq!(fact.from[0].name, "openfootball, CC0");
}

#[tokio::test]
async fn what_to_see_is_the_guides_listings_each_with_a_line() {
    let known = known(vec![
        (
            &["en.wikivoyage.org", "page=Porto"],
            recorded!("todo-porto.json"),
        ),
        (
            &["en.wikivoyage.org", "page=Kraków"],
            recorded!("todo-krakow.json"),
        ),
    ]);
    let question = about("things to do in porto", "PL", "en").unwrap();
    let fact = known.fact(&question, "en").await.unwrap();
    assert_eq!(fact.name, "What to see in Porto");
    assert_eq!(rows(&fact)[0].0, "Palácio da Bolsa");
    assert_eq!(
        rows(&fact)[0].1,
        "It was built in the 19th century on the grounds of the destroyed old cloisters of the adjacent São Francisco church."
    );
    assert_eq!(fact.from[0].name, "Wikivoyage, CC BY-SA 4.0");

    // A large city lists its places as markers inside sentences.
    let question = about("co zobaczyć w Krakowie", "PL", "pl").unwrap();
    let fact = known.fact(&question, "pl").await.unwrap();
    assert_eq!(fact.name, "Co zobaczyć: Kraków");
    let names: Vec<&str> = fact.rows.iter().map(|row| row.0.as_str()).collect();
    assert_eq!(names[..3], ["Wawel", "Main Market Square", "Kazimierz"]);
    assert!(rows(&fact)[2].1.starts_with("was the Jewish quarter"));
    assert!(!names.contains(&"Not this"));
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "asks the real sources"]
async fn live() {
    let routes = zephium_public_fetch::RouteSource::new(&tokio::runtime::Handle::current());
    routes.set_app_proxy(None);
    let known = Known::new(routes, None);
    for (words, language) in LIVE {
        let question = about(words, "PL", language);
        let started = std::time::Instant::now();
        let fact = match &question {
            Some(question) => known.fact(question, language).await,
            None => None,
        };
        println!("\n{words} {question:?} in {:?}", started.elapsed());
        if let Some(fact) = fact {
            println!("  {} | {} | {}", fact.name, fact.is, fact.also);
            println!("  rows {:?}", fact.rows);
            println!("  days {:?}", fact.days.iter().take(3).collect::<Vec<_>>());
            println!("  steps {}  url {}", fact.steps.len(), fact.url);
            println!(
                "  from {:?}",
                fact.from.iter().map(|c| &c.name).collect::<Vec<_>>()
            );
        }
    }
}

const LIVE: &[(&str, &str)] = &[
    ("dni wolne od pracy", "pl"),
    ("bank holidays uk 2027", "en"),
    ("ferie zimowe mazowieckie", "pl"),
    ("niedziele handlowe", "pl"),
    ("what does serendipity mean", "en"),
    ("co znaczy dzień", "pl"),
    ("was bedeutet Feierabend", "de"),
    ("3017620422003", "pl"),
    ("ile kalorii ma ptasie mleczko", "pl"),
    ("nutella nutrition", "en"),
    ("ubuntu 24.04 end of life", "en"),
    ("do kiedy wsparcie windows 10", "pl"),
    ("iphone 12 end of support", "en"),
    ("node 20 eol", "en"),
    ("ripgrep latest release", "en"),
    ("tokio-rs/tokio releases", "en"),
    ("lodash 4.17.15 vulnerability", "en"),
    ("django 4.2.0 podatności", "pl"),
    ("air quality berlin", "en"),
    ("luftqualität münchen", "de"),
    ("kiedy gra bayern", "pl"),
    ("when do arsenal play", "en"),
    ("mecz realu madryt", "pl"),
    ("things to do in porto", "en"),
    ("co zobaczyć w Krakowie", "pl"),
];
