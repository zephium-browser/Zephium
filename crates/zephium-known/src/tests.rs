//! From recorded answers only, but for the last, which is run by hand.

use std::sync::{
    atomic::{AtomicBool, Ordering},
    Mutex,
};

use jiff::civil::{date, Date};
use url::Url;
use zephium_core::thing::{Credit, Kind, Sky, Thing, Weather};

use crate::{
    kept::Kept,
    net::{Answer, Failed, Net},
    Ask, Known,
};

macro_rules! recorded {
    ($name:literal) => {
        include_str!(concat!("../tests/data/", $name))
    };
}

/// Answers each address that holds all of its marks. What is not recorded is
/// nothing the encyclopedia or a registry knows.
#[derive(Default)]
pub(crate) struct Recorded {
    answers: Vec<(&'static [&'static str], &'static str)>,
    asked: Mutex<Vec<String>>,
    wait: AtomicBool,
}

/// The source asks to wait, where this stands for an answer.
const WAIT: &str = "429";

impl Recorded {
    pub fn get(&self, url: &Url, _since: Option<&str>) -> Result<Answer, Failed> {
        let written: String = url
            .query_pairs()
            .map(|(name, value)| format!("&{name}={value}"))
            .collect();
        let address = format!(
            "{}{}{written}",
            url.host_str().unwrap_or_default(),
            url.path()
        );
        self.answer(address)
    }

    /// What was sent stands after the address, to be matched with it.
    pub fn post(&self, url: &Url, body: &serde_json::Value) -> Result<Answer, Failed> {
        let host = url.host_str().unwrap_or_default();
        self.answer(format!("{host}{}{body}", url.path()))
    }

    fn answer(&self, address: String) -> Result<Answer, Failed> {
        let wikipedia = address.split('/').next().unwrap_or_default();
        let wikipedia = wikipedia.ends_with("wikipedia.org");
        let found = self
            .answers
            .iter()
            .find(|(marks, _)| marks.iter().all(|mark| address.contains(mark)));
        self.asked.lock().unwrap().push(address);
        if found.is_some_and(|(_, body)| *body == WAIT) {
            self.wait.store(true, Ordering::Relaxed);
            return Err(Failed);
        }
        let (status, body) = match found {
            Some((_, body)) => (200, *body),
            None if wikipedia => (200, "{}"),
            None => (404, ""),
        };
        Ok(Answer {
            status,
            body: body.as_bytes().to_vec(),
            ..Answer::default()
        })
    }

    pub fn closed(&self) -> bool {
        self.wait.load(Ordering::Relaxed)
    }
}

/// The last day of 2026, at three in the afternoon in London.
pub(crate) const NOW: i64 = 1_798_729_200;

pub(crate) fn known(answers: Vec<(&'static [&'static str], &'static str)>) -> Known {
    let recorded = Recorded {
        answers,
        ..Recorded::default()
    };
    let mut known = Known::over(Net::Recorded(recorded), None);
    known.clock = Some(NOW);
    known
}

pub(crate) fn asked(known: &Known) -> Vec<String> {
    match &known.net {
        Net::Recorded(recorded) => recorded.asked.lock().unwrap().clone(),
        Net::Live(_) => Vec::new(),
    }
}

fn sources(thing: &Thing) -> Vec<&str> {
    thing.from.iter().map(|c| c.name.as_str()).collect()
}

fn facts(thing: &Thing) -> Vec<(&str, &str)> {
    thing
        .facts
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect()
}

#[tokio::test]
async fn the_right_thing_is_told_once_and_kept() {
    let known = known(vec![
        (
            &["en.wikipedia", "titles=Marie Curie"],
            recorded!("curie.json"),
        ),
        (&["wikidata", "wd:Q7186"], recorded!("curie-facts.json")),
        (
            &["commons.wikimedia", "File:Marie_Curie"],
            recorded!("curie-whose.json"),
        ),
    ]);
    let ask = || known.thing("Marie Curie", Kind::Person, "", "en");
    let (first, second) = tokio::join!(ask(), ask());
    let thing = first.unwrap();
    assert_eq!(second.as_ref(), Some(&thing));
    assert_eq!(ask().await.as_ref(), Some(&thing));
    assert_eq!(asked(&known).len(), 3);
    assert_eq!(thing.name, "Marie Curie");
    assert!(thing.pictures[0].starts_with("https://upload.wikimedia.org/"));
    assert!(!thing.pictures[0].contains('?'));
    assert_eq!(facts(&thing)[0], ("Born", "7 November 1867"));
    assert_eq!(sources(&thing), ["Wikipedia, CC BY-SA 4.0", "Wikidata"]);
    let page = "https://commons.wikimedia.org/wiki/File:Marie_Curie_c._1920s.jpg";
    assert_eq!(
        thing.shown_by,
        [Credit::new("Henri Manuel, Public domain", page)]
    );
}

#[tokio::test]
async fn a_picture_whose_file_cannot_be_asked_leads_to_its_page() {
    let known = known(vec![
        (&["titles=Marie Curie"], recorded!("curie.json")),
        (&["wikidata"], recorded!("curie-facts.json")),
    ]);
    let thing = known
        .thing("Marie Curie", Kind::Person, "", "en")
        .await
        .unwrap();
    let page = "https://commons.wikimedia.org/wiki/File:Marie_Curie_c._1920s.jpg";
    assert_eq!(thing.shown_by, [Credit::new("Wikimedia Commons", page)]);
}

#[test]
fn a_makers_name_is_read_out_of_its_markup() {
    use crate::wiki::plain;
    let link = r#"<bdi><a href="x" title="y"><span title="z">Diego Delso</span></a></bdi>"#;
    assert_eq!(plain(link), "Diego Delso");
    let hidden = r#"<span lang="en">Unknown author</span><span style="display: none;"><b>Unknown</b> author</span>"#;
    assert_eq!(plain(hidden), "Unknown author");
    assert_eq!(
        plain("A &amp; B &#233;&#x41; &unknown; <br/>C <"),
        "A & B éA &unknown;  C "
    );
    assert_eq!(plain(&"é".repeat(5000)).chars().count(), 2000);
}

#[tokio::test]
async fn a_place_no_page_is_named_after_is_the_one_in_town_that_shares_its_name() {
    for (name, near, search, told) in [
        (
            "Clérigos Tower",
            "Porto",
            recorded!("clerigos-search.json"),
            Some("Clérigos Church"),
        ),
        (
            "Livraria Lello e Irmão",
            "Porto",
            recorded!("lello-search.json"),
            Some("Livraria Lello"),
        ),
        // Its names hold the one asked for; its title holds none of it.
        (
            "Golden Pavilion",
            "Kyoto",
            recorded!("pavilion-search.json"),
            Some("Kinkaku-ji"),
        ),
        // The market has no page; the stop named after it is not the market.
        (
            "Mercado do Bolhão",
            "Porto",
            recorded!("bolhao-search.json"),
            None,
        ),
        // The church is not in this town.
        (
            "Clérigos Tower",
            "Lisbon",
            recorded!("clerigos-search.json"),
            None,
        ),
    ] {
        let known = known(vec![(&["gsrsearch="], search)]);
        let thing = known.thing(name, Kind::Place, near, "en").await;
        assert_eq!(thing.map(|t| t.name).as_deref(), told, "{name}, {near}");
    }
}

#[test]
fn a_stop_is_taken_only_where_a_stop_is_asked_for() {
    use crate::words::alike;
    let stop = |asked| {
        let what = "Light rail station in Porto";
        alike(
            asked,
            "Porto",
            "Bolhão station",
            what,
            "Bolhão is a station.",
        )
    };
    assert!(stop("Bolhão metro station"));
    assert!(!stop("Mercado do Bolhão"));
    // Words that many places share set none apart.
    assert!(!alike(
        "Old Town Market",
        "Porto",
        "Fish Market",
        "",
        "It is one."
    ));
    // A name told after the verb is a neighbour's, not the subject's.
    let opening = "Casa Azul is a house beside the Golden Pavilion.";
    assert!(!alike("Golden Pavilion", "Kyoto", "Casa Azul", "", opening));
}

#[tokio::test]
async fn a_library_is_not_the_city_of_its_name() {
    let known = known(vec![
        (&["titles=tokio"], recorded!("tokio-title.json")),
        (&["gsrsearch=tokio rust"], recorded!("tokio-search.json")),
        (&["crates.io", "/tokio"], recorded!("tokio-crate.json")),
    ]);
    let thing = known
        .thing("tokio", Kind::Program, "rust", "en")
        .await
        .unwrap();
    assert_eq!(sources(&thing), ["crates.io"]);
    assert_eq!(thing.home, "https://tokio.rs");
    assert!(thing.pictures.is_empty());
    assert_eq!(facts(&thing)[1], ("Released", "27 December 2026"));
    assert!(!asked(&known)
        .iter()
        .any(|a| a.starts_with("registry.npmjs")));
}

#[tokio::test]
async fn a_film_is_found_past_the_page_that_lists_its_namesakes() {
    let known = known(vec![
        (&["titles=Whiplash"], recorded!("whiplash-title.json")),
        (
            &["gsrsearch=Whiplash film"],
            recorded!("whiplash-search.json"),
        ),
        (
            &["wikidata", "wd:Q15648198"],
            recorded!("whiplash-facts.json"),
        ),
    ]);
    let thing = known.thing("Whiplash", Kind::Film, "", "en").await.unwrap();
    assert_eq!(thing.name, "Whiplash");
    assert_eq!(thing.what, "2014 film by Damien Chazelle");
    let facts = facts(&thing);
    assert!(facts.contains(&("Year", "2014")));
    assert!(facts.contains(&("Runs", "1 h 46 min")));
    assert!(facts.contains(&("By", "Damien Chazelle")));
}

#[tokio::test]
async fn a_book_is_told_by_the_encyclopedia_and_the_facts_alone() {
    const PAGE: &str = r#"{"query":{"pages":[{"title":"The Last Wish","description":"1993 book by Andrzej Sapkowski",
        "extract":"A collection of stories.","fullurl":"https://en.wikipedia.org/wiki/The_Last_Wish",
        "pageprops":{"wikibase_item":"Q1"}}]}}"#;
    const FACTS: &str = r#"{"results":{"bindings":[
        {"item":{"value":"http://www.wikidata.org/entity/Q1"},"p":{"value":"http://www.wikidata.org/prop/direct/P50"},"v":{"value":"x"},"vLabel":{"value":"Andrzej Sapkowski"}},
        {"item":{"value":"http://www.wikidata.org/entity/Q1"},"p":{"value":"http://www.wikidata.org/prop/direct/P577"},"v":{"value":"1993-01-01T00:00:00Z"},"prec":{"value":"9"}},
        {"item":{"value":"http://www.wikidata.org/entity/Q1"},"p":{"value":"http://www.wikidata.org/prop/direct/P1104"},"v":{"value":"+288"},"unitLabel":{"value":"1"}},
        {"item":{"value":"http://www.wikidata.org/entity/Q1"},"p":{"value":"http://www.wikidata.org/prop/direct/P179"},"v":{"value":"x"},"vLabel":{"value":"The Witcher"}}]}}"#;
    let known = known(vec![
        (&["titles=The Last Wish"], PAGE),
        (&["wikidata"], FACTS),
    ]);
    let thing = known
        .thing("The Last Wish", Kind::Book, "Andrzej Sapkowski", "en")
        .await
        .unwrap();
    assert_eq!(
        facts(&thing),
        [
            ("By", "Andrzej Sapkowski"),
            ("Year", "1993"),
            ("Pages", "288"),
            ("Series", "The Witcher")
        ]
    );
    assert!(thing.pictures.is_empty());
    assert_eq!(asked(&known).len(), 2);
}

#[tokio::test]
async fn a_series_has_the_guides_facts_and_no_poster() {
    const PAGE: &str = r#"{"query":{"pages":[{"title":"Severance","description":"American television series (2022–present)",
        "extract":"A series of 2022.","pageprops":{}}]}}"#;
    const SHOW: &str = r#"{"url":"https://www.tvmaze.com/shows/44933/severance","name":"Severance",
        "premiered":"2022-02-18","averageRuntime":49,"webChannel":{"name":"Apple TV"},
        "image":{"medium":"https://static.tvmaze.com/uploads/a.jpg"},"summary":"<p>Mark leads a team.</p>"}"#;
    let known = known(vec![
        (&["titles=Severance"], PAGE),
        (&["api.tvmaze.com", "q=Severance"], SHOW),
    ]);
    let thing = known
        .thing("Severance", Kind::Film, "", "en")
        .await
        .unwrap();
    assert!(thing.pictures.is_empty());
    assert!(facts(&thing).contains(&("On", "Apple TV")));
    assert_eq!(sources(&thing), ["Wikipedia, CC BY-SA 4.0", "TVmaze"]);
}

#[tokio::test]
async fn another_makers_machine_is_not_the_one_asked_for() {
    let known = known(vec![
        (&["titles=De'Longhi Dedica"], recorded!("dedica-title.json")),
        (
            &["gsrsearch=De'Longhi Dedica"],
            recorded!("dedica-search.json"),
        ),
    ]);
    let ask = || known.thing("De'Longhi Dedica", Kind::Ware, "", "en");
    assert_eq!(ask().await, None);
    let requests = asked(&known).len();
    // That nobody knows it is kept too.
    assert_eq!(ask().await, None);
    assert_eq!(asked(&known).len(), requests);
}

#[tokio::test]
async fn one_model_of_a_family_has_only_what_the_family_is() {
    let known = known(vec![(&["titles=RTX 5090"], recorded!("rtx.json"))]);
    let thing = known.thing("RTX 5090", Kind::Ware, "", "en").await.unwrap();
    assert_eq!(thing.name, "RTX 5090");
    assert_eq!(thing.what, "Series of GPUs by Nvidia");
    assert!(thing.words.is_empty() && thing.pictures.is_empty() && thing.facts.is_empty());
    assert_eq!(asked(&known).len(), 1);
}

#[tokio::test]
async fn a_program_is_not_the_stone_it_is_named_after() {
    const STONE: &str = r#"{"query":{"pages":[{"title":"Obsidian",
        "description":"Naturally occurring volcanic glass","pageprops":{}}]}}"#;
    let known = known(vec![
        (&["titles=Obsidian"], STONE),
        (
            &["gsrsearch=Obsidian software"],
            recorded!("obsidian-search.json"),
        ),
    ]);
    let thing = known
        .thing("Obsidian", Kind::Program, "", "en")
        .await
        .unwrap();
    assert_eq!(thing.what, "Knowledge base and note-taking software");
}

const IN_PORTO: [&str; 4] = [
    "Church of São Francisco",
    "Livraria Lello",
    "Dom Luís I Bridge",
    "Porto",
];

fn in_porto(names: &[&'static str]) -> Vec<Ask<'static>> {
    let ask = |name| Ask {
        name,
        kind: Kind::Place,
        near: "Porto",
    };
    names.iter().copied().map(ask).collect()
}

#[tokio::test]
async fn several_things_cost_one_request_and_one_for_their_facts() {
    let known = known(vec![
        (&["titles=Church"], recorded!("porto-titles.json")),
        (&["wikidata"], recorded!("porto-facts.json")),
        (&["commons.wikimedia"], recorded!("porto-whose.json")),
    ]);
    let things = known.things(&in_porto(&IN_PORTO), "en").await;
    let told: Vec<&Thing> = things.iter().flatten().collect();
    assert_eq!(told.len(), 4);
    assert_eq!(told[0].what, "Church in Porto, Portugal");
    assert!(facts(told[2]).contains(&("Opened", "1886")));
    // The town stands where the list of towns says.
    assert_eq!(told[3].at, Some((41.15, -8.61)));
    for thing in &told {
        assert_eq!(thing.shown_by.len(), thing.pictures.len());
    }
    assert_eq!(told[1].shown_by[0].name, "Bene Riobó, CC BY-SA 4.0");
    // One request for the pages, one for the facts, one for whose the
    // pictures are.
    let requests = asked(&known);
    assert_eq!(requests.len(), 3);
    assert!(requests[0].contains("Church of São Francisco, Porto"));
    assert!(requests.iter().any(|r| r.contains("VALUES ?item {")));
    assert!(requests
        .iter()
        .any(|r| r.contains("File:Livraria_Lello,_Porto.jpg|")
            || r.contains("|File:Livraria_Lello,_Porto.jpg")));
    // Each is kept on its own.
    assert!(known.things(&in_porto(&["Livraria Lello"]), "en").await[0].is_some());
    assert_eq!(asked(&known).len(), 3);
}

#[tokio::test]
async fn a_source_that_asks_to_wait_is_not_waited_for() {
    let known = known(vec![
        (&["titles=Marie Curie"], recorded!("curie.json")),
        (&["wikidata"], recorded!("curie-facts.json")),
        (&["titles=Church"], WAIT),
    ]);
    let ask = || known.thing("Marie Curie", Kind::Person, "", "en");
    assert!(ask().await.is_some());
    let things = known.things(&in_porto(&IN_PORTO), "en").await;
    assert!(things.iter().all(Option::is_none));
    let requests = asked(&known).len();
    // What is kept is still told, the rest is not asked for, and nothing of it
    // was taken to be unknown.
    assert!(ask().await.is_some());
    assert!(known.things(&in_porto(&IN_PORTO), "en").await[0].is_none());
    assert_eq!(asked(&known).len(), requests);
}

#[tokio::test]
async fn only_a_few_names_are_searched_for_one_by_one() {
    let names = [
        "One", "Two", "Three", "Four", "Five", "Six", "Seven", "Eight",
    ];
    let known = known(Vec::new());
    assert!(known
        .things(&in_porto(&names), "en")
        .await
        .iter()
        .all(Option::is_none));
    // And a few of them by their names there.
    assert_eq!(asked(&known).len(), 11);
    // The two that were not searched for are asked for again.
    known.things(&in_porto(&names), "en").await;
    assert_eq!(asked(&known).len(), 17);
}

#[tokio::test]
async fn a_photograph_of_what_is_only_drawn_here_comes_from_another_language() {
    let page = |picture: &str, item: &str, file: &str| {
        let body = format!(
            r#"{{"query":{{"pages":[{{"title":"IPhone 16","description":"smartphone by Apple",
            "extract":"The iPhone 16 and iPhone 16 Plus are smartphones.",
            "fullurl":"https://en.wikipedia.org/wiki/IPhone_16","pageimage":"{file}",
            "thumbnail":{{"source":"https://upload.wikimedia.org/wikipedia/commons/{picture}","width":500}},
            "pageprops":{{"wikibase_item":"{item}"}}}}]}}}}"#
        );
        &*Box::leak(body.into_boxed_str())
    };
    let drawn = page("a/a1/V.svg/500px-V.svg.png", "Q1", "V.svg");
    let other = page("a/a2/Plus.jpg", "Q2", "Plus.jpg");
    let taken = page("a/a3/Rear.jpg", "Q1", "Rear.jpg");
    let known = known(vec![
        (&["en.wikipedia"], drawn),
        (&["pl.wikipedia"], other),
        (&["de.wikipedia"], taken),
    ]);
    let thing = known.thing("iphone 16", Kind::Ware, "", "en").await;
    let thing = thing.expect("it is known");
    assert_eq!(thing.name, "iPhone 16");
    // Never that of another thing of the same name.
    assert_eq!(
        thing.pictures,
        ["https://upload.wikimedia.org/wikipedia/commons/a/a3/Rear.jpg"]
    );
    assert!(!thing.shown_by.is_empty());
}

#[tokio::test]
async fn what_is_not_certain_is_not_told() {
    use crate::words::{another, certain, fits, Match};
    assert_eq!(
        certain("C#", "C (programming language)", None, false),
        Match::No
    );
    assert_eq!(
        certain("Dune", "Dune Messiah Chronicles", None, false),
        Match::No
    );
    let full = Some("Rust programming language");
    let rust = "Rust (programming language)";
    assert_eq!(
        certain("Rust programming language", rust, full, false),
        Match::Same
    );
    let dedica = certain(
        "De'Longhi Dedica",
        "De'Longhi",
        Some("De'Longhi Dedica"),
        false,
    );
    assert_eq!(dedica, Match::Family);
    assert!(another(Kind::Ware, "2014 film by Damien Chazelle", "en"));
    assert!(!another(Kind::Ware, "Home video game console", "en"));
    assert!(!fits(
        Kind::Person,
        "American television series (2022–present)",
        "en"
    ));
    // A name of several things, and nothing to say which of them is meant.
    let known = known(vec![(&["titles=tokio"], recorded!("tokio-title.json"))]);
    assert_eq!(known.thing("tokio", Kind::Thing, "", "en").await, None);
    assert_eq!(asked(&known).len(), 1);
}

fn days(weather: &Weather) -> Vec<&str> {
    weather.days.iter().map(|d| d.date.as_str()).collect()
}

#[tokio::test]
async fn the_forecast_is_told_by_the_places_own_days() {
    let mut known = known(vec![(
        &["met.no", "lat=51.5100&lon=-0.1300"],
        recorded!("london-forecast.json"),
    )]);
    known.forecast = true;
    let weather = known
        .weather("London", date(2026, 12, 31), date(2027, 1, 4))
        .await
        .unwrap();
    assert!(!weather.usual);
    assert_eq!(weather.place, "London");
    assert_eq!(weather.from.name, "MET Norway");
    assert_eq!(
        days(&weather),
        [
            "2026-12-31",
            "2027-01-01",
            "2027-01-02",
            "2027-01-03",
            "2027-01-04"
        ]
    );
    for day in &weather.days {
        assert!(day.low <= day.high && day.high < 25.0 && day.low > -20.0);
        assert!(day.rain.is_some_and(|r| (0.0..=1.0).contains(&r)));
    }
    // Other days of the same forecast ask nothing again.
    let one = date(2027, 1, 2);
    assert!(known.weather("london", one, one).await.is_some());
    assert_eq!(asked(&known).len(), 1);
}

#[tokio::test]
async fn with_the_forecast_off_near_days_are_as_the_years_before() {
    let known = known(vec![(&["power.larc"], recorded!("london-years.json"))]);
    let day = date(2027, 1, 1);
    let weather = known.weather("London", day, day).await.unwrap();
    assert!(weather.usual);
    assert_eq!(weather.from.name, "NASA POWER");
    let requests = asked(&known);
    assert!(requests.iter().all(|url| !url.contains("met.no")));
}

#[tokio::test]
async fn days_beyond_the_forecast_are_as_the_years_before_over_a_years_end() {
    let known = known(vec![(
        &["power.larc", "start=20151225"],
        recorded!("london-years.json"),
    )]);
    let weather = known
        .weather("London", date(2027, 12, 30), date(2028, 1, 2))
        .await
        .unwrap();
    assert!(weather.usual);
    assert_eq!(weather.from.name, "NASA POWER");
    assert_eq!(
        days(&weather),
        ["2027-12-30", "2027-12-31", "2028-01-01", "2028-01-02"]
    );
    for day in &weather.days {
        assert!((0.0..10.0).contains(&day.low) && day.low < day.high && day.high < 14.0);
        assert!(day.rain.is_some_and(|r| (0.1..0.9).contains(&r)));
        assert_eq!(day.sky, Sky::Broken);
    }
    assert!(known
        .weather("London", date(2027, 1, 1), date(2027, 1, 17))
        .await
        .is_none());
}

/// The two requests for a town's climate table, as recorded.
macro_rules! table {
    ($asked:literal, $title:literal, $section:literal, $file:literal) => {
        [
            (
                &[concat!("page=", $asked, "&prop=sections")][..],
                include_str!(concat!("../tests/data/climate-", $file, "-page.json")),
            ),
            (
                &[concat!("page=", $title, "&prop=text&section=", $section)][..],
                include_str!(concat!("../tests/data/climate-", $file, "-climate.json")),
            ),
        ]
    };
}

async fn usually(known: &Known, place: &str, from: Date, to: Date) -> Weather {
    let weather = known.weather(place, from, to).await.unwrap();
    assert!(weather.usual);
    weather
}

fn numbers(weather: &Weather) -> Vec<(f32, f32, f32)> {
    let of = |d: &zephium_core::thing::Day| (d.low, d.high, (d.rain.unwrap() * 100.0).round());
    weather.days.iter().map(of).collect()
}

#[tokio::test]
async fn what_is_usual_is_read_from_the_towns_climate_table() {
    let known = known(table!("Lisbon", "Lisbon", "11", "lisbon").to_vec());
    let march = |day| date(2027, 3, day);
    let weather = usually(&known, "Lisbon", march(12), march(15)).await;
    assert_eq!(
        weather.from,
        Credit::new(
            "Wikipedia, CC BY-SA 4.0",
            "https://en.wikipedia.org/wiki/Lisbon"
        )
    );
    assert_eq!(
        days(&weather),
        ["2027-03-12", "2027-03-13", "2027-03-14", "2027-03-15"]
    );
    assert_eq!(numbers(&weather)[0], (10.7, 18.6, 25.0));
    assert_eq!(weather.days[0].sky, Sky::Broken);
    // The middle of the month has the month's own numbers, its ends lean to
    // the months beside it. Other days ask nothing again.
    for (day, told) in [
        (1, (10.0, 17.6, 26.0)),
        (16, (11.0, 18.9, 25.0)),
        (28, (11.5, 19.5, 25.0)),
    ] {
        let weather = usually(&known, "Lisbon", march(day), march(day)).await;
        assert_eq!(numbers(&weather), [told], "{day} March");
    }
    assert_eq!(asked(&known).len(), 2);
}

#[tokio::test]
async fn a_table_in_fahrenheit_is_told_in_celsius() {
    let answers = table!("Boston, Massachusetts", "Boston", "13", "boston");
    let known = known(answers.to_vec());
    let day = date(2027, 3, 16);
    let weather = usually(&known, "Boston", day, day).await;
    assert_eq!(numbers(&weather), [(-0.5, 7.5, 37.0)]);
    assert_eq!(asked(&known).len(), 2);
}

#[tokio::test]
async fn south_of_the_equator_the_year_is_turned_round() {
    let known = known(table!("Cape Town", "Cape Town", "11", "cape-town").to_vec());
    let day = date(2027, 7, 16);
    let winter = usually(&known, "Cape Town", day, day).await;
    assert_eq!(numbers(&winter), [(7.4, 17.9, 29.0)]);
    // Over a year's end December goes over into January.
    let summer = usually(&known, "Cape Town", date(2027, 12, 31), date(2028, 1, 1)).await;
    for (low, high, _) in numbers(&summer) {
        assert!((15.6..16.6).contains(&low) && (25.8..27.0).contains(&high));
    }
}

#[tokio::test]
async fn a_winter_below_zero_is_read_from_the_towns_first_table() {
    let known = known(table!("Kraków", "Kraków", "8", "krakow").to_vec());
    let day = date(2027, 1, 16);
    let weather = usually(&known, "Kraków", day, day).await;
    // The observatory's, which stands above the airport's.
    assert_eq!(numbers(&weather), [(-3.5, 2.3, 55.0)]);
    assert_eq!(weather.days[0].sky, Sky::Rain);
}

#[tokio::test]
async fn a_page_without_a_table_leaves_it_to_the_years_before() {
    const PAGE: &str = r#"{"parse":{"title":"London","sections":[{"index":"12","line":"Climate"}],
        "headhtml":"RLCONF={\"wgCoordinates\":{\"lat\":51.507,\"lon\":-0.128}};"}}"#;
    let known = known(vec![
        (&["page=London&prop=sections"], PAGE),
        (
            &["page=London&prop=text&section=12"],
            recorded!("climate-glastonbury-climate.json"),
        ),
        (&["power.larc"], recorded!("london-years.json")),
    ]);
    let day = date(2027, 1, 1);
    let weather = usually(&known, "London", day, day).await;
    assert_eq!(weather.from.name, "NASA POWER");
    assert_eq!(asked(&known).len(), 3);
    // That there is no table is kept too.
    let next = date(2027, 1, 2);
    usually(&known, "London", next, next).await;
    assert_eq!(asked(&known).len(), 4);
}

#[tokio::test]
async fn a_page_that_stands_elsewhere_is_not_the_towns() {
    let known = known(vec![
        (
            &["page=London&prop=sections"],
            recorded!("climate-lisbon-page.json"),
        ),
        (&["power.larc"], recorded!("london-years.json")),
    ]);
    let day = date(2027, 1, 1);
    let weather = usually(&known, "London", day, day).await;
    assert_eq!(weather.from.name, "NASA POWER");
    assert_eq!(asked(&known).len(), 2);
}

#[test]
fn towns_are_found_by_their_spellings_and_the_largest_wins() {
    let country = |name: &str| crate::place(name).map(|p| (p.name, p.country));
    let found = |name: &str, town: &str, land: &str| {
        assert_eq!(country(name), Some((town.into(), land.into())), "{name}");
    };
    found("Paris", "Paris", "France");
    found("Paris, Texas", "Paris", "United States");
    found("paris,  TX", "Paris", "United States");
    found("Porto, Portugal", "Porto", "Portugal");
    // Another spelling of a larger town does not take a town's own name.
    found("Porto", "Porto", "Portugal");
    found("Venice", "Venice", "Italy");
    for spelling in ["Kraków", "Krakow", "Cracow"] {
        found(spelling, "Kraków", "Poland");
    }
    found("Warszawa", "Warsaw", "Poland");
    found("Київ", "Kyiv", "Ukraine");
    for spelling in ["Lwów", "Lviv", "Львів"] {
        found(spelling, "Lviv", "Ukraine");
    }
    assert_eq!(crate::place("Warszawa").unwrap().zone, "Europe/Warsaw");
    assert_eq!(country("Paris, Narnia"), None);
    assert_eq!(country("Xqzzyville"), None);
    assert_eq!(country(""), None);
}

#[test]
fn kept_answers_are_hashed_files_and_the_oldest_leave_first() {
    let folder = std::env::temp_dir().join(format!("zephium-known-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let kept = Kept::bounded(Some(folder.clone()), 4000);
    let keys: Vec<String> = (0..6)
        .map(|n| crate::kept::key(&("a secret name", n)))
        .collect();
    for key in &keys {
        kept.put(key, &"x".repeat(900), 10);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(kept.get::<String>(&keys[0], 0).is_none());
    assert_eq!(
        kept.get::<String>(&keys[5], 0).map(|(_, fresh)| fresh),
        Some(true)
    );
    assert_eq!(
        kept.get::<String>(&keys[5], 10).map(|(_, fresh)| fresh),
        Some(false)
    );
    let files: Vec<_> = std::fs::read_dir(&folder).unwrap().flatten().collect();
    let size: u64 = files.iter().map(|f| f.metadata().unwrap().len()).sum();
    assert!(size <= 4000);
    for file in files {
        let name = file.file_name().into_string().unwrap();
        assert!(name.len() == 64 && name.bytes().all(|b| b.is_ascii_hexdigit()));
    }
    std::fs::remove_dir_all(folder).unwrap();
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "asks the real sources for places, by name and with | between them"]
async fn live_places() {
    let routes = zephium_public_fetch::RouteSource::new(&tokio::runtime::Handle::current());
    routes.set_app_proxy(None);
    let known = Known::new(routes, None);
    let names = std::env::var("KNOWN_PLACES").unwrap();
    for name in names.split('|') {
        let thing = known.thing(name, Kind::Place, "", "en").await;
        let told = thing.map(|t| (t.name, t.what, t.at, t.pictures.len()));
        println!("{name}: {told:?}");
    }
}

#[tokio::test]
#[ignore = "asks the real sources"]
async fn live() {
    let routes = zephium_public_fetch::RouteSource::new(&tokio::runtime::Handle::current());
    routes.set_app_proxy(None);
    let known = Known::new(routes, None);
    for (name, kind, near, language) in [
        ("Marie Curie", Kind::Person, "", "en"),
        ("Kraków", Kind::Place, "", "pl"),
        ("Eiffel Tower", Kind::Place, "Paris", "en"),
        ("Whiplash", Kind::Film, "", "en"),
        ("Severance", Kind::Film, "series", "en"),
        ("tokio", Kind::Program, "rust", "en"),
        ("Obsidian", Kind::Program, "notes app", "en"),
        ("RTX 5090", Kind::Ware, "graphics card", "en"),
        ("De'Longhi Dedica", Kind::Ware, "espresso machine", "en"),
        ("Solaris", Kind::Book, "Stanisław Lem", "pl"),
    ] {
        let started = std::time::Instant::now();
        let thing = known.thing(name, kind, near, language).await;
        println!("\n{name} ({kind:?}, {language}) in {:?}", started.elapsed());
        // A client that names no contact is allowed about ten a minute.
        let pause = tokio::time::sleep(std::time::Duration::from_secs(15));
        match thing {
            None => println!("  nothing"),
            Some(t) => println!(
                "  {} | {}\n  {}\n  pictures {:?}\n  home {} rating {} at {:?}\n  facts {:?}\n  from {:?}",
                t.name,
                t.what,
                t.words.chars().take(120).collect::<String>(),
                t.pictures,
                t.home,
                t.rating,
                t.at,
                t.facts,
                sources(&t),
            ),
        }
        pause.await;
    }
    let started = std::time::Instant::now();
    let names = [
        "Church of São Francisco",
        "Livraria Lello",
        "Clérigos Church",
        "Dom Luís I Bridge",
        "Porto Cathedral",
        "Porto",
    ];
    let together = known.things(&in_porto(&names), "en").await;
    println!("\nsix in Porto at once in {:?}", started.elapsed());
    for (name, thing) in names.iter().zip(together) {
        match thing {
            None => println!("  {name}: nothing"),
            Some(t) => println!(
                "  {name}: {} | {} | at {:?} | {} picture | {} facts",
                t.name,
                t.what,
                t.at,
                t.pictures.len(),
                t.facts.len()
            ),
        }
    }
    let today: Date = jiff::Zoned::now().date();
    let on = |days: i64| today.checked_add(jiff::Span::new().days(days)).unwrap();
    for (place, from, to) in [
        ("Kraków", on(1), on(5)),
        ("London", on(0), on(3)),
        ("Porto, Portugal", on(160), on(164)),
    ] {
        let started = std::time::Instant::now();
        let weather = known.weather(place, from, to).await;
        println!("\n{place} {from}..{to} in {:?}", started.elapsed());
        match weather {
            None => println!("  nothing"),
            Some(w) => {
                println!("  {} usual={} from {}", w.place, w.usual, w.from.name);
                for d in w.days {
                    println!(
                        "  {} {:>5} {:>5} rain {:?} {:?}",
                        d.date, d.low, d.high, d.rain, d.sky
                    );
                }
            }
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "asks the real sources"]
async fn live_usual() {
    let routes = zephium_public_fetch::RouteSource::new(&tokio::runtime::Handle::current());
    routes.set_app_proxy(None);
    let known = Known::new(routes, None);
    for place in ["Lisbon", "Porto", "Kraków", "Boston", "Reykjavík"] {
        let started = std::time::Instant::now();
        let (from, to) = (date(2027, 3, 12), date(2027, 3, 15));
        let weather = known.weather(place, from, to).await;
        println!("\n{place} in {:?}", started.elapsed());
        match weather {
            None => println!("  nothing"),
            Some(w) => {
                println!("  usual={} from {} {}", w.usual, w.from.name, w.from.url);
                for d in w.days {
                    println!(
                        "  {} {:>5} {:>5} rain {:?} {:?}",
                        d.date, d.low, d.high, d.rain, d.sky
                    );
                }
            }
        }
    }
}
