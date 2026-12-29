use zephium_core::{
    product::{CardId, Intent, Origin},
    search::SearchEngine,
};
use zephium_search::*;

#[test]
fn the_field_distinguishes_names_addresses_and_questions_without_leaking_a_profile() {
    let profile = 1.into();
    let target = FieldTarget::App(3.into());
    let field = Field::new(
        profile,
        [
            FieldEntry {
                target: target.clone(),
                title: "Luqme".into(),
                address: "https://luqme.example.org/".into(),
            },
            FieldEntry {
                target: FieldTarget::Card(1.into(), 2.into(), 3.into()),
                title: "https://gpui.rs/".into(),
                address: "https://other.example.org/".into(),
            },
        ],
    );
    let read = |s| field.understand(profile, s).unwrap();
    assert_eq!(
        read("gpui"),
        Action::Search("gpui".into(), Mode::Everything)
    );
    assert_eq!(
        read("gpui.rs"),
        Action::Address("https://gpui.rs/".parse().unwrap())
    );
    assert_eq!(read("LUQME"), Action::Switch(target.clone()));
    assert_eq!(read("luqme.example.org"), Action::Switch(target));
    assert!(matches!(read("how does it work"), Action::Question(_)));
    assert!(matches!(read("/morning"), Action::Command(_)));
    assert!(matches!(
        read("/shopping desk"),
        Action::Search(_, Mode::Shopping)
    ));
    for refused in [
        "/Users/person/Documents",
        "file:///notes",
        "https://user:pass@example.org",
        "javascript:alert(1)",
    ] {
        assert!(field.understand(profile, refused).is_err());
    }
    assert_eq!(field.understand(2.into(), "luqme"), Err(Error::Refused));
    let web = WebSuggestions::parse(
        profile,
        "luq",
        br#"["luq",["luqminous","/morning","javascript:alert(1)"]]"#,
    )
    .unwrap();
    let other = Field::new(2.into(), []);
    assert!(other
        .suggest(2.into(), "luq", Some(&web))
        .unwrap()
        .is_empty());
    let hits = field.suggest(profile, "luq", Some(&web)).unwrap();
    assert!(matches!(hits[0].action, Action::Switch(_)));
    assert_eq!(hits.len(), 2);
    assert_eq!(field.suggest(profile, "luqm", Some(&web)).unwrap().len(), 1);
}

const START: &str = "event: start\r\ndata: {\"search\":\"s\",\"expect\":[\"web\"]}\r\n\r\n";
const DONE: &str = "event: done\ndata: {\"cost\":{}}\n\n";
const SHOP: &[u8] = include_bytes!("fixtures/shopping.sse");

#[test]
fn partial_failures_and_split_utf8_keep_their_order_and_incomplete_streams_fail() {
    let req = || Request::new("desk", Mode::Shopping);
    let mut states = Vec::new();
    let text=std::str::from_utf8(SHOP).unwrap().replace("Ash 31","Café 31").replace("event: items\ndata: {\"part\":\"web\"","event: part_failed\ndata: {\"part\":\"news\",\"retry\":true}\n\nevent: items\ndata: {\"part\":\"web\"");
    let result = replay(req(), text.as_bytes().chunks(1), |s| {
        states.push((s.hits().len(), s.failures().len(), s.cost().is_some()))
    })
    .unwrap();
    assert_eq!(states[1], (5, 0, false));
    assert_eq!(states[2], (5, 1, false));
    assert_eq!(states.last(), Some(&(10, 1, true)));
    assert_eq!(result.hits()[0].first.item.title, "Café 31");
    for invalid in [
        DONE.to_owned(),
        START.into(),
        format!("{START}{START}{DONE}"),
        format!("{START}{DONE}{DONE}"),
        format!("{START}event: items\ndata: {{}}\n\n{DONE}"),
    ] {
        assert!(replay(req(), [invalid.as_bytes()], |_| {}).is_err());
    }
}

#[test]
fn tracking_and_syndication_join_but_different_stories_and_session_rights_survive() {
    let mut items = Vec::new();
    for (i, url) in [
        "https://example.org/a?utm_source=x",
        "https://www.example.org/a/",
        "https://mirror.example.com/reprint",
        "https://example.org/b",
    ]
    .iter()
    .enumerate()
    {
        items.push(serde_json::json!({"kind":"news","url":url,"id":i.to_string(),"facts":[],"site":{"name":"Lume"},
            "title":"The quiet lamp at the edge of town","text":if i==3{"Different text"}else{"Session detail that may never reach storage even when the titles match."},
            "keep":if i==3{"always"}else{"session"}}));
    }
    let body = serde_json::json!({"part":"news","items":items,"more":null});
    let text = format!("{START}event: items\ndata: {body}\n\n{DONE}");
    let result = replay(
        Request::new("lamp", Mode::Everything),
        text.as_bytes().chunks(7),
        |_| {},
    )
    .unwrap();
    assert_eq!(result.hits().len(), 2);
    assert_eq!(result.find("2").unwrap().records().count(), 3);
    assert!(result.recognition(&result.hits()[0]).is_none());
    let card = CardId::generate();
    assert!(
        matches!(result.keep(card,&[("2",None)]),Ok(Intent::Open{origin:Origin::Search(id),..}) if id==card)
    );
    let Intent::SearchFinished { results, .. } = result.archive(card).unwrap() else {
        panic!()
    };
    assert!(!results.contains("Session detail"));
    assert!(results.contains("Different text"));
    assert!(Subject::restore("lamp", &results).unwrap().folded());
}

struct RecordedPage;
impl ResultsSource for RecordedPage {
    fn load(&self, url: url::Url) -> Reading<std::result::Result<ResultsPage, PageFailure>> {
        Box::pin(async move {
            Ok(ResultsPage {
                url,
                truncated: false,
                html: r#"<main>
        <article><h2><a href="https://lume.com/">Lume home</a></h2>
        <p>Find Lume's products and read documentation.</p>
        <ul><li><a href="https://lume.com/docs">Documentation</a></li></ul></article>
        <article><h2><a href="https://example.org/review">Lume review</a></h2></article>
        </main>"#
                    .into(),
            })
        })
    }
}

#[tokio::test]
async fn a_page_of_results_is_handed_over_whole() {
    let mut sizes = Vec::new();
    let page = HiddenPage {
        reader: &RecordedPage,
        engine: SearchEngine::default(),
    };
    let result = page
        .search(
            Request::new("lume", Mode::Everything),
            Access::Ordinary,
            |s| sizes.push(s.hits().len()),
        )
        .await
        .unwrap();
    // Nothing is shown of it that could move when the rest follows.
    assert_eq!(sizes, [0, 3]);
    let web = WebSuggestions::from_subject(1.into(), &result).unwrap();
    let hits = Field::new(1.into(), [])
        .suggest(1.into(), "lume", Some(&web))
        .unwrap();
    assert!(matches!(&hits[0].action, Action::Search(title, _) if title == "Lume home"));
    assert_eq!(
        result.recognition(&result.hits()[0]).unwrap().0,
        Role::Official
    );
    assert!(result
        .hits()
        .iter()
        .any(|h| matches!(result.recognition(h), Some((Role::Independent, _)))));
}

#[test]
fn a_byte_order_mark_before_the_stream_loses_nothing() {
    let stream = format!("\u{feff}{START}{DONE}").into_bytes();
    for first in 1..6 {
        for second in first..6 {
            let pieces = [&stream[..first], &stream[first..second], &stream[second..]];
            let result = replay(Request::new("desk", Mode::Shopping), pieces, |_| {});
            assert!(result.is_ok(), "{first} {second}");
        }
    }
    assert!(replay(Request::new("desk", Mode::Shopping), [&stream[..]], |_| {}).is_ok());
    // The mark alone is an unfinished stream.
    let alone = replay(Request::new("desk", Mode::Shopping), [&stream[..3]], |_| {});
    assert!(alone.is_err());
}
