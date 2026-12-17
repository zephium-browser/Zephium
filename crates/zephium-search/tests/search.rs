use std::collections::BTreeMap;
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
                title: "Lume".into(),
                address: "https://lume.example.org/".into(),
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
    assert_eq!(read("LUME"), Action::Switch(target.clone()));
    assert_eq!(read("lume.example.org"), Action::Switch(target));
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
    assert_eq!(field.understand(2.into(), "lume"), Err(Error::Refused));
    let web = WebSuggestions::parse(
        profile,
        "lu",
        br#"["lu",["luminous","/morning","javascript:alert(1)"]]"#,
    )
    .unwrap();
    let other = Field::new(2.into(), []);
    assert!(other
        .suggest(2.into(), "lu", Some(&web))
        .unwrap()
        .is_empty());
    let hits = field.suggest(profile, "lu", Some(&web)).unwrap();
    assert!(matches!(hits[0].action, Action::Switch(_)));
    assert_eq!(hits.len(), 2);
    assert_eq!(field.suggest(profile, "lum", Some(&web)).unwrap().len(), 1);
}

const START: &str = "event: start\r\ndata: {\"search\":\"s\",\"expect\":[\"web\"]}\r\n\r\n";
const DONE: &str = "event: done\ndata: {\"cost\":{}}\n\n";
const SHOP: &[u8] = include_bytes!("../examples/recordings/shopping.sse");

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
    let rows = result
        .compare(&["product0", "product1", "product2"])
        .unwrap();
    let width = rows.iter().find(|r| r.name == "Width").unwrap();
    assert!(width.values[1].is_none());
    assert_eq!(width.values[2].unwrap().source.path(), "/product2");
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

#[test]
fn no_arrival_moves_a_box_even_when_the_entity_or_an_earlier_paper_arrives_last() {
    for mode in [
        Mode::Everything,
        Mode::Shopping,
        Mode::Research,
        Mode::Finance,
        Mode::Companies,
        Mode::People,
    ] {
        let mut positions = BTreeMap::new();
        let mut data = String::from(START);
        for bytes in [
            include_bytes!("../examples/recordings/everything.sse").as_slice(),
            SHOP,
            include_bytes!("../examples/recordings/finance.sse"),
            include_bytes!("../examples/recordings/research.sse"),
            include_bytes!("../examples/recordings/companies.sse"),
        ] {
            for event in std::str::from_utf8(bytes).unwrap().split("\n\n") {
                if !event.starts_with("event: items") {
                    continue;
                }
                let (_, payload) = event.split_once("data: ").unwrap();
                let block: serde_json::Value = serde_json::from_str(payload).unwrap();
                for item in block["items"].as_array().unwrap() {
                    let id = item["id"].as_str().unwrap();
                    if !data.contains(&format!("\"{id}\"")) {
                        let one = serde_json::json!({"part":item["kind"],"items":[item]});
                        data += &format!("event: items\ndata: {one}\n\n");
                    }
                }
            }
        }
        let entity = include_str!("../examples/recordings/companies.sse")
            .split("event: entity")
            .nth(1)
            .unwrap();
        let (entity, _) = entity.split_once("event: done").unwrap();
        let at = if mode == Mode::Finance || mode == Mode::Companies {
            START.len()
        } else {
            data.len()
        };
        data.insert_str(at, &format!("event: entity{entity}"));
        data += DONE;
        let mut result = replay(
            Request::new("Lume", mode),
            data.as_bytes().chunks(43),
            |s| {
                let map = layout(s).unwrap();
                let mut now = BTreeMap::new();
                for c in map.layout.groups().iter().flat_map(|g| &g.cards) {
                    assert!(c.rect.valid());
                    assert!(
                        now.values().all(|other| !c.rect.overlaps(*other)),
                        "{mode:?} {:?}",
                        c.rect
                    );
                    now.insert(c.id, c.rect);
                }
                for (id, rect) in &positions {
                    assert_eq!(now.get(id), Some(rect));
                }
                positions = now;
            },
        )
        .unwrap();
        assert_eq!(
            result.recognition(result.find("web0").unwrap()).unwrap().0,
            Role::Official
        );
        result.fold(true);
        assert_eq!(layout(&result).unwrap().layout.groups().len(), 1);
        result.fold(false);
        for c in layout(&result)
            .unwrap()
            .layout
            .groups()
            .iter()
            .flat_map(|g| &g.cards)
        {
            assert_eq!(positions[&c.id], c.rect);
        }
    }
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
async fn page_hits_are_available_before_the_complete_map() {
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
    assert_eq!(sizes[1], 1);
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
