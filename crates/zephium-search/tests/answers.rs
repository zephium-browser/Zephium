use std::collections::BTreeMap;
use zephium_core::search::SearchEngine::Google;
use zephium_search::form::{Computer, Form, Sort};
use zephium_search::{
    answers::{read_answers, Answer, ConversionKind, PanelKind, TemperatureUnit},
    inspect_results, Access, Error, HiddenPage, Mode, PageFailure, Reading, Request, ResultsPage,
    ResultsSource, Sheet, Source, Wall,
};

const EN: &str = include_str!("fixtures/answers/en.json");
const FR: &str = include_str!("fixtures/answers/fr.json");
/// Rows as an engine builds them today, with other words in them.
const ROWS: &str = include_str!("fixtures/answers/rows.json");

fn fixtures(lang: &str) -> BTreeMap<String, String> {
    serde_json::from_str(lang).unwrap()
}

fn page(html: &str) -> ResultsPage {
    ResultsPage {
        url: Google.search("example").unwrap(),
        html: html.into(),
        truncated: false,
    }
}

fn answers(html: &str) -> Vec<Answer> {
    read_answers(&page(html), "example").unwrap()
}

#[test]
fn the_visible_unit_and_local_clock_stay_with_the_forecast() {
    for (lang, place, unit, now, clock, hourly, range) in [
        (
            EN,
            "London",
            TemperatureUnit::Fahrenheit,
            50,
            "9:17 AM",
            52,
            (39, 57),
        ),
        (
            FR,
            "Londres",
            TemperatureUnit::Celsius,
            -2,
            "09:17",
            -1,
            (4, 14),
        ),
    ] {
        let pages = fixtures(lang);
        let [Answer::Weather(w)] = &answers(&pages["weather"])[..] else {
            panic!("missing weather")
        };
        assert_eq!(w.place, place);
        assert_eq!(w.unit, unit);
        assert_eq!(w.temperature, now);
        assert_eq!(w.hourly.len(), 2);
        assert_eq!(w.hourly[0].temperature, hourly);
        assert_eq!((w.days[0].low, w.days[0].high), range);
        assert!(matches!(&answers(&pages["time"])[..],
            [Answer::Time(answer)] if answer.clock == clock && answer.place == place));
    }
}

#[test]
fn weather_checks_the_current_clock_and_local_time_keeps_only_a_date() {
    for (lang, at, bad, date, clock) in [
        (EN, "9:00 AM", "13:00 PM", "Monday 21 December", "9:17 AM"),
        (FR, "09:00", "09:60", "Lundi 21 décembre", "09:17"),
    ] {
        let pages = fixtures(lang);
        assert!(answers(&pages["weather"].replace(at, bad)).is_empty());
        assert!(matches!(&answers(&pages["time"])[..],
            [Answer::Time(t)] if t.date.as_deref() == Some(date)));
        assert!(matches!(&answers(&pages["time"].replace(date, clock))[..],
            [Answer::Time(t)] if t.clock == clock && t.date.is_none()));
    }
}

#[test]
fn localized_quantities_are_not_rounded_or_converted_twice() {
    for (lang, distance, rate, word) in [
        (EN, "8.047", "0.94", "island"),
        (FR, "8,047", "0,94", "île"),
    ] {
        let pages = fixtures(lang);
        for (case, expected, kind) in [
            ("units", distance, ConversionKind::Units),
            ("currency", rate, ConversionKind::Currency),
        ] {
            assert!(matches!(&answers(&pages[case])[..],
                [Answer::Conversion(c)] if c.to == expected && c.kind == kind && c.to_unit != c.from_unit));
        }
        assert!(matches!(&answers(&pages["sum"])[..],
            [Answer::Calculation(c)] if c.result == "4" && c.expression.ends_with('=')));
        assert!(matches!(&answers(&pages["definition"])[..],
            [Answer::Definition(d)] if d.word == word && d.meanings.len() == 1));
    }
}

#[test]
fn panels_use_subject_metadata_and_offers_keep_the_sellers_product() {
    for lang in [EN, FR] {
        let pages = fixtures(lang);
        for (case, kind) in [
            ("movie", PanelKind::Movie),
            ("show", PanelKind::Show),
            ("person", PanelKind::Person),
            ("place", PanelKind::Place),
            ("company", PanelKind::Company),
        ] {
            let [Answer::Panel(panel)] = &answers(&pages[case])[..] else {
                panic!("missing {case}")
            };
            assert_eq!(panel.kind, kind);
            assert!(panel.picture.is_some());
            assert_eq!(panel.facts.len(), 1);
            if kind == PanelKind::Movie {
                assert_eq!(panel.rating.as_deref(), Some("8/10"));
                assert_eq!(panel.watch[0].url.host_str(), Some("player.example"));
            }
            if kind == PanelKind::Company {
                assert_eq!(
                    panel.official_site.as_ref().and_then(url::Url::host_str),
                    Some("atelier.example")
                );
            }
        }
        let [Answer::Product(product)] = &answers(&pages["product"])[..] else {
            panic!("missing product")
        };
        assert_eq!(product.name, "Coast 2");
        assert_eq!(product.offers.len(), 2);
        assert_eq!(product.pictures.len(), 1);
        assert_eq!(product.offers[1].shop, "West");
        assert_eq!(product.offers[1].url.host_str(), Some("market.example"));
        assert!(matches!(
            product.offers[1].price.as_str(),
            "$499.99" | "499,99 €"
        ));
        assert!(matches!(&answers(&pages["media"])[..],
            [Answer::Video(v), Answer::TopStory(s), Answer::RelatedQuestion(q)]
            if v.duration.as_deref() == Some("2:20") && s.publisher == "Daily" && !q.contains("Sponsored")));
        assert!(matches!(&answers(&pages["video-card"])[..],
            [Answer::Video(video)] if video.url.path() == "/watch" && video.publisher.is_some()));
    }
}

#[test]
fn retail_results_exclude_installments_and_article_links() {
    let pages = fixtures(EN);
    let found = answers(&pages["archive-retail"]);
    let [Answer::Product(product), questions @ ..] = &found[..] else {
        panic!("expected a retail offer and the four visible questions");
    };
    assert_eq!(product.name, "Handset One unlocked");
    assert_eq!(product.offers.len(), 1);
    assert_eq!(product.offers[0].shop, "Retailer");
    assert_eq!(product.offers[0].price, "$500.00");
    assert_eq!(product.offers[0].url.host_str(), Some("retailer.example"));
    assert_eq!(
        questions,
        [
            Answer::RelatedQuestion("What is the battery life?".into()),
            Answer::RelatedQuestion("Can the storage be expanded?".into()),
            Answer::RelatedQuestion("Which charger fits?".into()),
            Answer::RelatedQuestion("What colours are offered?".into()),
        ]
    );
}

#[test]
fn refuse_bad_values_truncated_snapshots_and_other_origins() {
    let pages = fixtures(EN);
    let mut sample = page(&pages["time"]);
    sample.truncated = true;
    assert!(read_answers(&sample, "example").unwrap().is_empty());
    sample.truncated = false;
    assert!(read_answers(&sample, "other").unwrap().is_empty());
    for (key, value) in [("q", "unrelated"), ("udm", "2"), ("tbm", "vid")] {
        let mut tab = page(&pages["time"]);
        tab.url.query_pairs_mut().append_pair(key, value);
        assert!(read_answers(&tab, "example").unwrap().is_empty());
    }
    sample.url.set_host(Some("www.google.com.example")).unwrap();
    assert!(read_answers(&sample, "example").unwrap().is_empty());
    for bad in [
        "<main>Weather in London 32°</main>".into(),
        pages["time"].replace("9:17 AM", "25:71"),
        format!("<!--loading-->{}", pages["time"]),
        format!("{}{}", pages["sum"], pages["time"]),
        pages["units"].replace("8.047", "8.0.47"),
        pages["currency"].replace("0.94", "0,9.4"),
        pages["sum"].replace("\"result\":\"4\"", "\"result\":\"4+++\""),
        pages["sum"].replace("\"result\":\"4\"", "\"result\":\"5\""),
        pages["sum"].replace("1.5 + 2.5 =", "4 / 0 ="),
        pages["sum"].replace("1.5 + 2.5 =", "unrelated 1 ="),
        pages["weather"].replace("°F", "°X"),
        pages["company"].replace("kc:/organization/", "other/"),
        pages["sum"].replace("<!--answers:", "<!--changed:"),
        pages["sum"].replace("-->", ""),
        pages["sum"].replace("1.5 + 2.5 =", &"1".repeat(70_000)),
        pages["product"].replace("https://", "javascript:"),
        pages["product"].replace("https://", "https://user@"),
        pages["product"].replace("$499.", "save $499."),
        "<main></main><!--answers:[{\"kind\":\"other\"}]-->".into(),
        "<main></main><!--answers:[{\"kind\":\"sum\",\"result\":3}]-->".into(),
    ] {
        assert!(answers(&bad).is_empty());
    }
}

struct Snapshot(String);

impl ResultsSource for Snapshot {
    fn load(&self, url: url::Url) -> Reading<Result<ResultsPage, PageFailure>> {
        let html = self.0.clone();
        Box::pin(async move {
            Ok(ResultsPage {
                html,
                url,
                truncated: false,
            })
        })
    }
}

#[tokio::test]
async fn answer_only_pages_finish_and_consent_never_becomes_an_answer() {
    for (lang, language, query) in [(EN, "en-GB", "weather"), (FR, "fr-FR", "météo à Lyon")] {
        let pages = fixtures(lang);
        let weather = &pages["weather"];
        assert!(!inspect_results(&page(weather), Google, "example").pending);
        let mut request = Request::new(query, Mode::Everything);
        request.language = language.into();
        let subject = HiddenPage {
            engine: Google,
            reader: &Snapshot(weather.clone()),
        }
        .search(request.clone(), Access::Private, |_| {})
        .await
        .unwrap();
        assert!(matches!(subject.answers(), [Answer::Weather(_)]));
        let consent = HiddenPage {
            engine: Google,
            reader: &Snapshot(pages["consent"].clone()),
        }
        .search(request, Access::Private, |_| {})
        .await;
        assert!(matches!(consent, Err(Error::Wall(Wall::Consent))));
    }
    let mut redirected = page(&fixtures(EN)["product"]);
    redirected.url = url::Url::parse("https://consent.google.com/m").unwrap();
    assert_eq!(
        read_answers(&redirected, "example"),
        Err(Error::Wall(Wall::Consent))
    );
}

#[test]
fn score_stays_with_its_team_when_the_teams_appear_in_reverse_order() {
    let pages = fixtures(include_str!("fixtures/answers/pl.json"));
    let [Answer::Panel(score)] = &answers(&pages["sport"])[..] else {
        panic!("missing scoreboard")
    };
    assert_eq!(score.kind, PanelKind::Sport);
    assert_eq!(score.facts[0].label, "Kraków");
    assert_eq!(score.facts[0].value, "2");
    assert_eq!(score.facts[1].label, "Gdańsk");
    assert_eq!(score.facts[1].value, "1");
    assert!(matches!(&answers(&pages["music"])[..],
        [Answer::Panel(p)] if p.kind == PanelKind::Music && p.facts[0].value == "Fala"));
}

/// A page says of itself how far it has come, so nobody is sent to it while
/// it is still on its way.
#[test]
fn a_page_is_waited_for_until_it_is_all_there() {
    use zephium_search::{come, Come};
    const ROWS: &str = r#"<main><article><h2><a href="https://a.example/">A</a></h2></article>"#;
    for (html, want) in [
        // A first visit, before the engine loads the real page.
        ("<!--loading--><main><p></p></main>", Come::Nothing),
        (&format!("<!--filling-->{ROWS}"), Come::Filling),
        (ROWS, Come::Whole),
        ("<!--settled--><main><p>News</p></main>", Come::Unknown),
        ("<main><p>Before you continue</p></main>", Come::Nothing),
    ] {
        assert_eq!(come(html), want, "{html}");
    }
    // What came is read, even if the rest never does.
    let html =
        r#"<!--filling--><main></main><!--answers:[{"kind":"question","question":"Why?"}]-->"#;
    assert_eq!(answers(html).len(), 1);
}

#[tokio::test]
async fn related_questions_alone_never_hide_a_page_that_could_not_be_read() {
    let html = "<main></main><!--answers:[{\"kind\":\"question\",\"question\":\"Why?\"}]-->";
    assert_eq!(answers(html).len(), 1);
    assert!(inspect_results(&page(html), Google, "example").pending);
    let read = HiddenPage {
        engine: Google,
        reader: &Snapshot(html.into()),
    }
    .search(
        Request::new("example", Mode::Everything),
        Access::Private,
        |_| {},
    )
    .await;
    assert!(matches!(read, Err(Error::Wall(Wall::Unreadable))));
}

#[test]
fn a_weather_box_named_only_for_itself_is_about_the_place_that_was_asked() {
    let rows = fixtures(ROWS);
    let place = |query: &str| {
        let mut page = page(&rows["forecast"]);
        page.url = Google.search(query).unwrap();
        let read = read_answers(&page, query).unwrap();
        let [Answer::Weather(w)] = &read[..] else {
            panic!("missing weather in {read:?}")
        };
        w.place.clone()
    };
    assert_eq!(place("weather in new york tomorrow"), "New York");
    assert_eq!(place("weather"), "");
    let read = answers(&rows["forecast"]);
    let [Answer::Weather(w)] = &read[..] else {
        panic!("missing weather")
    };
    assert_eq!(w.unit, TemperatureUnit::Fahrenheit);
    assert_eq!((w.rain, w.humidity), (Some(15), Some(81)));
    assert_eq!(w.wind.as_deref(), Some("7 mph"));
    // What is said in the other unit, and a day with half its numbers, are
    // left out.
    let hours: Vec<_> = w.hourly.iter().map(|h| (h.day, h.temperature)).collect();
    assert_eq!(hours, [(0, 40), (0, 43), (1, 39)]);
    // Rain belongs to the hour it names, or to none. Wind is told for some
    // hours only and holds for those beside them.
    let rain: Vec<_> = w.hourly.iter().map(|h| h.rain).collect();
    assert_eq!(rain, [Some(15), Some(60), None]);
    let wind = w.hourly.iter().map(|h| h.wind.as_ref());
    let wind: Vec<_> = wind
        .map(|w| w.map(|w| (w.speed.as_str(), w.turned)))
        .collect();
    let south = Some(("7 mph", Some(270)));
    assert_eq!(wind, [south, south, Some(("9 mph", None))]);
    assert_eq!(w.days.len(), 1);
    assert_eq!((w.days[0].low, w.days[0].high), (38, 46));
}

async fn sheet_of(name: &str) -> Sheet {
    sheet_for("the long shore", name).await
}

async fn sheet_for(query: &str, name: &str) -> Sheet {
    sheet_from(query, fixtures(ROWS)[name].clone()).await
}

async fn sheet_from(query: &str, html: String) -> Sheet {
    let page = HiddenPage {
        engine: Google,
        reader: &Snapshot(html),
    };
    let request = Request::new(query, Mode::Everything);
    let search = page.search(request, Access::Private, |_| {});
    Sheet::new(&search.await.unwrap())
}

#[tokio::test]
async fn films_lead_only_where_the_engine_put_one_among_its_first() {
    let still = "data:image/jpeg;base64,/9j/4AAQSkZJRgABAQ==";
    let film = |n: u8| {
        format!(
            "<article><h2><a href=\"https://video.example/{n}\" data-result-kind=\"video\" \
             data-result-line=\"Video Place · Shore Films\" data-result-duration=\"2:24\" \
             data-result-still=\"{still}\">The Long Shore, part {n}</a></h2></article>"
        )
    };
    let page = |n: u8| {
        format!(
            "<article><h2><a href=\"https://words.example/{n}\">About the long shore, {n}</a></h2>\
             <p>What there is to know about it.</p></article>"
        )
    };
    let first = format!("<main>{}{}{}</main>", page(1), film(1), film(2));
    let sheet = sheet_from("the long shore", first).await;
    assert!(sheet.films_lead);
    assert_eq!(sheet.clips.len(), 2);
    assert!(sheet.clips.iter().all(|clip| clip.site == "Video Place"));
    let later = format!("<main>{}{}{}{}</main>", page(1), page(2), film(1), film(2));
    assert!(!sheet_from("the long shore", later).await.films_lead);
}

#[tokio::test]
async fn a_row_keeps_everything_the_page_says_of_it() {
    let sheet = sheet_of("page").await;
    let [film, bare] = &sheet.pages[..] else {
        panic!("{} pages", sheet.pages.len())
    };
    assert_eq!(film.site, "Shore Films");
    assert_eq!(
        film.text.as_deref(),
        Some("Two sisters walk the whole coast in one summer.")
    );
    assert_eq!(film.rating, Some(("8.1/10".to_owned(), 2900)));
    assert_eq!(
        film.at.as_ref().unwrap().as_str(),
        "https://films.example.org/"
    );
    assert_eq!(
        film.picture.as_ref().unwrap().url.as_str(),
        "https://encrypted-tbn0.gstatic.com/images?q=one"
    );
    // Nothing hidden is said, and nothing is made up.
    assert_eq!((&bare.text, &bare.rating), (&None, &None));
    assert!(bare.picture.is_none());

    let sheet = sheet_of("video").await;
    let [clip] = &sheet.clips[..] else {
        panic!("{} videos", sheet.clips.len())
    };
    assert_eq!(clip.title, "The Long Shore, first look");
    assert_eq!(
        (&*clip.by, clip.length.as_deref()),
        ("Shore Films", Some("2:24"))
    );
    assert_eq!(clip.when.as_deref(), Some("Dec 3, 2013"));
    assert!(clip.picture.is_some());

    // Two of one list are enough.
    let sheet = sheet_of("post").await;
    let first = &sheet.pages.iter().chain(&sheet.voices).collect::<Vec<_>>()[..];
    assert_eq!(first.len(), 2);
    assert_eq!(
        (&*first[0].site, first[0].by.as_deref()),
        ("Pages", Some("A Reader"))
    );
    assert_eq!(first[0].when.as_deref(), Some("2 weeks ago"));
}

#[test]
fn a_panel_says_who_plays_and_where_it_can_be_seen() {
    let [Answer::Panel(film)] = &answers(&fixtures(ROWS)["film"])[..] else {
        panic!("missing film")
    };
    assert_eq!(film.subtitle.as_deref(), Some("PG · 2010 · Drama · 1h 51m"));
    assert!(film.text.as_deref().unwrap().starts_with("Two sisters"));
    // "See more" stands among them, and plays nobody.
    assert_eq!(film.people.len(), 1);
    assert_eq!(film.people[0].role.as_deref(), Some("Mara"));
    // One without its label says nothing.
    assert_eq!(film.facts.len(), 1);
    assert_eq!(film.facts[0].label, "Director");
    assert_eq!(film.watch.len(), 1);
    assert_eq!(film.watch[0].terms.as_deref(), Some("From $3.99"));
    assert_eq!(film.profiles.len(), 1);
}

#[test]
fn hours_that_were_never_drawn_are_there_all_the_same() {
    let read = answers(&fixtures(ROWS)["unseen"]);
    let [Answer::Weather(w)] = &read[..] else {
        panic!("missing weather in {read:?}")
    };
    let hours = w.hourly.iter().map(|h| (h.temperature, h.rain));
    assert_eq!(hours.collect::<Vec<_>>(), [(4, Some(15)), (-2, Some(60))]);
    let wind = w.hourly[1].wind.as_ref().map(|w| (&*w.speed, w.turned));
    assert_eq!(wind, Some(("14 km/h", None)));
}

#[test]
fn a_shop_is_told_by_what_it_is_not_by_its_reviews() {
    let read = answers(&fixtures(ROWS)["shop"]);
    let [Answer::Panel(shop)] = &read[..] else {
        panic!("missing panel in {read:?}")
    };
    let said = shop.subtitle.as_deref();
    assert_eq!(said, Some("Sporting goods store in Harbour City"));
}

#[test]
fn pictures_of_the_thing_come_with_their_size_and_films_stay_out() {
    let read = answers(&fixtures(ROWS)["pictures"]);
    let [Answer::Pictures(all)] = &read[..] else {
        panic!("missing pictures in {read:?}")
    };
    let [first, near] = &all[..] else {
        panic!("{} pictures", all.len())
    };
    assert_eq!(first.name.as_deref(), Some("The sisters on the shore"));
    assert_eq!(first.size, Some((1200, 800)));
    let page = first.page.as_ref().map(url::Url::as_str);
    assert_eq!(page, Some("https://films.example.org/stills"));
    assert!(near.size.is_none() && near.page.is_none());
}

#[test]
fn a_picture_among_results_leads_to_the_page_it_is_from() {
    let read = answers(&fixtures(ROWS)["place"]);
    let [Answer::Pictures(all)] = &read[..] else {
        panic!("missing pictures in {read:?}")
    };
    let [own, pier] = &all[..] else {
        panic!("{} pictures", all.len())
    };
    assert_eq!(pier.name.as_deref(), Some("The \"old\" pier in winter"));
    assert_eq!(pier.size, Some((271, 204)));
    let page = pier.page.as_ref().map(url::Url::as_str);
    assert_eq!(page, Some("https://piers.example.org/winter"));
    assert!(own.size.is_none() && own.page.is_none());
}

#[test]
fn hours_that_are_still_to_come_are_waited_for() {
    let waits = |case: &str| fixtures(ROWS)[case].starts_with("<!--filling-->");
    assert!(waits("waits"));
    assert!(!waits("spot") && !waits("shop"));
}

#[test]
fn a_shop_says_where_it_is_and_when_it_is_open() {
    let read = answers(&fixtures(ROWS)["spot"]);
    let [Answer::Panel(shop)] = &read[..] else {
        panic!("missing panel in {read:?}")
    };
    let Some(spot) = &shop.spot else {
        panic!("missing spot")
    };
    assert_eq!(spot.address.as_deref(), Some("1 Pier Street, Harbour City"));
    assert_eq!(spot.phone.as_deref(), Some("+48 000 000 000"));
    assert!(spot.hours.is_some());
}

#[tokio::test]
async fn words_in_another_language_are_the_answer() {
    let read = answers(&fixtures(ROWS)["translation"]);
    let [Answer::Translation(one)] = &read[..] else {
        panic!("missing translation in {read:?}")
    };
    assert_eq!(one.said, "Ta sola!");
    assert_eq!(one.asked.as_deref(), Some("see you tomorrow"));
    assert_eq!(one.language.as_deref(), Some("Islandish"));
    assert!(one.sound.is_none());
    assert_eq!(one.others.len(), 2);
    let sheet = sheet_for("translate see you tomorrow to islandish", "translation").await;
    let said = sheet.said.unwrap();
    assert_eq!(
        (&*said.asked, &*said.said),
        ("See you tomorrow", "Ta sola!")
    );
    assert_eq!(said.note, "Islandish · Also means until tomorrow");
}

#[tokio::test]
async fn flights_name_their_days_and_marks_of_the_engine_alone() {
    let read = answers(&fixtures(ROWS)["flights"]);
    let [Answer::Flights(flights)] = &read[..] else {
        panic!("missing flights in {read:?}")
    };
    let [gull, tern] = &flights.all[..] else {
        panic!("{} flights", flights.all.len())
    };
    assert_eq!((&*gull.airline, &*gull.price), ("Gull Air", "$380"));
    assert_eq!(gull.stops.as_deref(), Some("Non-stop"));
    assert_eq!(gull.time.as_deref(), Some("4h 20m"));
    assert!(gull.logo.is_some() && tern.logo.is_none());
    let sheet = sheet_for("flights harbour island", "flights").await;
    assert_eq!(sheet.led, 2);
    let days = "There on January 9, 2027, back on January 16, 2027";
    assert_eq!(sheet.about.as_deref(), Some(days));
    assert_eq!(
        sheet.pages[0].text.as_deref(),
        Some("Non-stop, from 4h 20m")
    );
    // The airlines' own rows, where the engine has not filled in its own.
    let sheet = sheet_for("flights harbour island", "airlines").await;
    assert_eq!((sheet.led, sheet.about.as_deref()), (2, Some(days)));
    let gull = &sheet.pages[0];
    assert_eq!((&*gull.site, &*gull.title), ("gullair.example", "Gull Air"));
    assert_eq!(gull.text.as_deref(), Some("Nonstop, from 4h 20m"));
    let mark = "https://ssl.gstatic.com/flights/airline_logos/70px/dark/GU.png";
    assert_eq!(gull.icon.as_ref().map(|icon| icon.as_str()), Some(mark));
    assert!(sheet.pages[1].icon.is_none());
    // One that lay in the page is seen on any ground: what was clear is white.
    let drawn = |three: &str| format!("data:application/x-zephium-rgba32;base64,{three}");
    let page = fixtures(ROWS)["airlines"].replace(
        "https://ssl.gstatic.com/flights/airline_logos/70px/GU.png",
        &drawn("AAAAAAAAAAAAAAAA"),
    );
    let read = answers(&page);
    let [Answer::Flights(flights)] = &read[..] else {
        panic!("missing flights in {read:?}")
    };
    let logo = flights.all[0].logo.as_ref().map(url::Url::as_str);
    assert_eq!(logo, Some(&*drawn("////////////////")));
    // Nobody but the engine is asked for them.
    let away = fixtures(ROWS)["flights"].replace("www.google.com", "flights.example");
    assert!(answers(&away).is_empty());
}

#[tokio::test]
async fn an_answer_to_other_words_says_so() {
    let sheet = sheet_for("habour musuem", "mended").await;
    assert_eq!(sheet.name, "Harbour Museum");
    assert_eq!(sheet.note.as_deref(), Some("You typed “habour musuem”."));
    let sheet = sheet_for("\"old harbour lamp\"", "loosened").await;
    let close = "Nothing has exactly these words. This comes close.";
    assert_eq!(sheet.note.as_deref(), Some(close));
    assert!(!sheet.thing);
    assert_eq!(sheet_for("harbour pizza", "places").await.note, None);
}

#[tokio::test]
async fn places_near_by_stand_first_and_are_found_by_name_and_street() {
    let read = answers(&fixtures(ROWS)["places"]);
    let [Answer::Places(all)] = &read[..] else {
        panic!("missing places in {read:?}")
    };
    // Without a rating and without hours it is no place.
    let [pier, tide] = &all[..] else {
        panic!("{} places", all.len())
    };
    assert_eq!(pier.rating.as_deref(), Some("4.6"));
    assert_eq!(pier.raters.as_deref(), Some("1.3K"));
    assert_eq!(pier.kind.as_deref(), Some("Pizza"));
    assert_eq!(pier.costs.as_deref(), Some("$10–20"));
    assert_eq!(pier.words, "Harbour Pizza 1 Pier Street");
    assert!(tide.street.is_none() && tide.open.is_some());
    let sheet = sheet_for("pizza near me", "places").await;
    assert_eq!(sheet.led, 2);
    assert_eq!(sheet.pages[0].rated().as_deref(), Some("4.6 (1.3K)"));
    let about = "Pizza · $10–20 · 1 Pier Street, Harbour City";
    assert_eq!(sheet.pages[0].text.as_deref(), Some(about));
}

#[tokio::test]
async fn a_company_is_not_one_of_its_places() {
    let pages = fixtures(ROWS);
    let places = pages["places"].split_once("<!--answers:[").unwrap().1;
    let html = |about: &str| {
        format!(
            "<main><article><h2><a href='https://www.harbour.com/'>Harbour</a></h2>\
             <p>All of it.</p></article></main><!--answers:[{{\"kind\":\"panel\",\
             \"name\":\"Harbour\",\"subtitle\":\"{about}\",\"facts\":[]}},{places}"
        )
    };
    let maker = sheet_from("harbour", html("Electric vehicle manufacturer")).await;
    assert_eq!(maker.panel, Some(PanelKind::Company));
    assert!(maker.near.is_none() && maker.nearby.len() == 2 && maker.thing);
    let shop = sheet_from("harbour", html("Pizza restaurant")).await;
    assert_eq!(shop.near.unwrap().name, "Harbour Pizza");
    // The engine says nothing of it, and only its places are found.
    let only = format!(
        "<main><article><h2><a href='https://www.tesla.com/'>Tesla</a></h2>\
         <p>All of it.</p></article></main><!--answers:[{}",
        places.replace("Harbour Pizza", "Tesla Supercharger")
    );
    let tesla = sheet_from("tesla", only).await;
    assert!(tesla.near.is_none() && tesla.nearby.len() == 2);
    let form = Form::of(&tesla, Computer::Mac);
    assert_eq!(form.sort, Sort::Company);
    assert_eq!(form.crest(), Some(0));
}

#[tokio::test]
async fn what_is_sold_has_a_price_and_was_nobodys_before() {
    let read = answers(&fixtures(ROWS)["goods"]);
    let [Answer::Wares(all)] = &read[..] else {
        panic!("missing wares in {read:?}")
    };
    let told: Vec<_> = all.iter().map(|one| (&*one.name, &*one.price)).collect();
    let coast = ("Coast 2 Headphones", "1.099 zł");
    assert_eq!(told, [coast, ("Shore 3 Earbuds", "$199")]);
    assert!(all[0].picture.is_some() && all[1].picture.is_none());
    // Whoever asks what one thing costs is not shown another.
    let pages = fixtures(ROWS);
    let goods = pages["goods"].split_once("</main>").unwrap().1;
    let html = format!("{}{goods}", pages["page"]);
    let costs = sheet_from("coast 2 price", html.clone()).await;
    let [ware] = &costs.wares[..] else {
        panic!("{} wares", costs.wares.len())
    };
    assert_eq!(ware.ask.as_deref(), Some("Coast 2 Headphones"));
    assert_eq!(ware.rated().as_deref(), Some("4,5 (4.9K)"));
    let best = sheet_from("best headphones", html.clone()).await;
    assert_eq!(best.wares.len(), 2);
    // Nor something that is more than they want to pay.
    for (most, left) in [
        ("under 300", 1),
        ("under $300", 1),
        ("up to 300 zł", 0),
        ("max 2000", 2),
    ] {
        let sheet = sheet_from(&format!("headphones {most}"), html.clone()).await;
        assert_eq!(sheet.wares.len(), left, "{most}");
    }
}

#[test]
fn a_match_has_two_sides_and_badges_of_the_engine_alone() {
    let read = answers(&fixtures(ROWS)["match"]);
    let [Answer::Meets(all)] = &read[..] else {
        panic!("missing match in {read:?}")
    };
    let [last, next] = &all[..] else {
        panic!("{} matches", all.len())
    };
    assert!(last.has_begun() && last.won(0) && !last.won(1));
    assert!(last.sides[0].badge.is_some());
    // Nobody else learns what is searched for.
    assert!(last.sides[1].badge.is_none());
    assert_eq!(last.stands(), "Full time");
    assert!(!next.has_begun());
    assert_eq!(next.day.as_deref(), Some("May 9, 2027"));
}

#[test]
fn what_is_told_of_a_thing_most_says_what_it_is() {
    let fact = |id: &str, n: usize| {
        format!(r#"{{"id":"kc:/{id}:{n}","label":"Fact {n}","value":"Something"}}"#)
    };
    let of = |facts: &[String]| {
        let panel = format!(
            r#"{{"kind":"panel","name":"A Church","subtitle":"In a town","facts":[{}]}}"#,
            facts.join(",")
        );
        match answers(&format!("<main></main><!--answers:[{panel}]-->")).pop() {
            Some(Answer::Panel(panel)) => (panel.kind, panel.facts.len()),
            _ => panic!("missing panel"),
        }
    };
    let (grave, wall) = ("people/place_of_interment", "architecture/structure");
    let facts = [fact(grave, 1), fact(wall, 2), fact(wall, 3)];
    assert_eq!(of(&facts), (PanelKind::Place, 3));
    assert_eq!(of(&facts[..2]).0, PanelKind::Person);
}

#[test]
fn news_redirects_cannot_supply_artwork_or_open_ads() {
    let news = &fixtures(FR)["news-article"];
    let coded = "/goto?url=CAESsecond";
    let story = news.replace(
        r#""publisher""#,
        r#""picture":"https://www.google.com/goto?url=CAESsecond","publisher""#,
    );
    assert!(matches!(&answers(&story)[..], [Answer::TopStory(s)] if
        zephium_search::is_result_redirect(&s.url) && s.picture.is_none()));
    for url in [
        "/aclk?url=CAESsecond",
        "/goto?url=CAESsecond&adurl=paid",
        "https://www.googleadservices.com/aclk?url=CAESsecond",
    ] {
        let changed = news.replace(coded, url);
        assert!(answers(&changed).is_empty());
    }
}
