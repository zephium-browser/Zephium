use super::*;
use crate::work::environment::WorkEnvironmentReference;

fn body_of(len: usize) -> String {
    let head = r#"{"v":1,"pad":""#;
    let tail = r#""}"#;
    format!("{head}{}{tail}", "x".repeat(len - head.len() - tail.len()))
}

fn search(text: &str) -> DeskSearch {
    DeskSearch {
        id: SearchId(7),
        text: text.into(),
        kind: SearchKind::Other,
        engine: SearchEngine::DuckDuckGo,
        asked_ms: 1,
        body: DeskSearchBody::new(r#"{"v":1}"#.into()).unwrap(),
    }
}

fn page() -> DeskPage {
    DeskPage {
        pinned: false,
        scroll: 0,
        agent: None,
        id: DeskPageId::from(1),
        search: Some(SearchId(7)),
        parent: None,
        row: Some(PageRow {
            slot: 2,
            entry: "official".into(),
        }),
        tab: Some(ItemId::from(9)),
        url: "https://example.com/".into(),
        title: "Example".into(),
        host: "example.com".into(),
        opened_ms: 10,
        closed_ms: None,
    }
}

#[test]
fn search_bodies_are_bounded_versioned_json_objects() {
    assert!(DeskSearchBody::new(body_of(MAX_DESK_SEARCH_BODY_BYTES)).is_ok());
    assert_eq!(
        DeskSearchBody::new(body_of(MAX_DESK_SEARCH_BODY_BYTES + 1)),
        Err(WorkError::Capacity)
    );
    for refused in [
        "",
        "[]",
        "{",
        r#"{"x":1}"#,
        r#"{"v":0}"#,
        r#"{"v":"1"}"#,
        r#"{"v":4294967296}"#,
        r#"{"v":1.5}"#,
        "[1]",
        "[1,{}]",
        "1",
        "null",
    ] {
        assert_eq!(
            DeskSearchBody::new(refused.into()),
            Err(WorkError::Invalid),
            "{refused}"
        );
    }
}

#[test]
fn search_text_is_one_bounded_line() {
    assert!(search(&"q".repeat(MAX_DESK_SEARCH_TEXT_BYTES))
        .validate()
        .is_ok());
    assert_eq!(
        search(&"q".repeat(MAX_DESK_SEARCH_TEXT_BYTES + 1)).validate(),
        Err(WorkError::Capacity)
    );
    for refused in ["", "   ", "a\nb", "a\u{0}b"] {
        assert_eq!(search(refused).validate(), Err(WorkError::Invalid));
    }
    let mut late = search("q");
    late.asked_ms = u64::MAX;
    assert_eq!(late.validate(), Err(WorkError::Invalid));
}

#[test]
fn pages_are_bounded_at_every_field() {
    assert!(page().validate().is_ok());
    let edge = |change: &dyn Fn(&mut DeskPage)| {
        let mut value = page();
        change(&mut value);
        value.validate()
    };
    let url = |len: usize| format!("https://example.com/{}", "a".repeat(len - 20));
    assert!(edge(&|p| p.url = url(MAX_DESK_PAGE_URL_BYTES)).is_ok());
    assert_eq!(
        edge(&|p| p.url = url(MAX_DESK_PAGE_URL_BYTES + 1)),
        Err(WorkError::Capacity)
    );
    assert!(edge(&|p| p.title = "t".repeat(MAX_DESK_PAGE_TITLE_BYTES)).is_ok());
    assert_eq!(
        edge(&|p| p.title = "t".repeat(MAX_DESK_PAGE_TITLE_BYTES + 1)),
        Err(WorkError::Capacity)
    );
    assert!(edge(&|p| p.host = "h".repeat(MAX_DESK_PAGE_HOST_BYTES)).is_ok());
    assert_eq!(
        edge(&|p| p.host = "h".repeat(MAX_DESK_PAGE_HOST_BYTES + 1)),
        Err(WorkError::Capacity)
    );
    let entry = |len: usize| {
        move |p: &mut DeskPage| {
            p.row = Some(PageRow {
                slot: 0,
                entry: "e".repeat(len),
            })
        }
    };
    assert!(edge(&entry(MAX_DESK_ROW_ENTRY_BYTES)).is_ok());
    assert_eq!(
        edge(&entry(MAX_DESK_ROW_ENTRY_BYTES + 1)),
        Err(WorkError::Capacity)
    );
    assert!(edge(&|p| {
        p.title.clear();
        p.host.clear();
    })
    .is_ok());
    for refused in [
        edge(&|p| p.url.clear()),
        edge(&|p| p.url = "not a url".into()),
        edge(&|p| p.url = "https://example.com/a b".into()),
        edge(&|p| p.title = "a\u{7}".into()),
        edge(&entry(0)),
        edge(&|p| p.search = None),
        edge(&|p| p.parent = Some(p.id)),
        edge(&|p| p.closed_ms = Some(p.opened_ms - 1)),
        edge(&|p| p.opened_ms = u64::MAX),
    ] {
        assert_eq!(refused, Err(WorkError::Invalid));
    }
    assert!(edge(&|p| p.closed_ms = Some(p.opened_ms)).is_ok());
}

#[test]
fn pictures_are_sniffed_bounded_and_named_by_their_node() {
    let node = DeskPictureNode::Row {
        search: SearchId(7),
        slot: 1,
        entry: "official".into(),
    };
    let key = DeskPictureKey {
        environment: 1.into(),
        node: node.clone(),
    };
    let png = |len: usize| {
        let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
        bytes.resize(len, 0);
        bytes
    };
    let put = |mime, bytes| DeskCall::PicturePut {
        key: key.clone(),
        mime,
        bytes,
    };
    assert!(put(DeskPictureMime::Png, png(MAX_DESK_PICTURE_BYTES))
        .validate()
        .is_ok());
    assert_eq!(
        put(DeskPictureMime::Png, png(MAX_DESK_PICTURE_BYTES + 1)).validate(),
        Err(WorkError::Capacity)
    );
    assert_eq!(
        put(DeskPictureMime::Png, vec![]).validate(),
        Err(WorkError::Invalid)
    );
    assert_eq!(
        put(DeskPictureMime::Jpeg, png(64)).validate(),
        Err(WorkError::Invalid)
    );
    assert_eq!(
        put(DeskPictureMime::Jpeg, vec![0xff, 0xd8, 0xff, 0xe0]).validate(),
        Ok(())
    );
    let name = DeskPictureName::of(&node).unwrap();
    assert_eq!(name, DeskPictureName::of(&node.clone()).unwrap());
    assert_eq!(name.as_str().len(), DeskPictureName::LEN);
    assert_eq!(DeskPictureName::parse(name.as_str()), Some(name.clone()));
    assert_ne!(
        name,
        DeskPictureName::of(&DeskPictureNode::Results {
            search: SearchId(7)
        })
        .unwrap()
    );
    for refused in [
        "",
        "0123456789abcdef0123456789abcde",
        "0123456789ABCDEF0123456789abcdef",
        "../123456789abcdef0123456789abcd",
    ] {
        assert!(DeskPictureName::parse(refused).is_none());
    }
    let wire = node.key().unwrap();
    assert!(wire.contains(r#""search":"0000000000000007""#), "{wire}");
    assert!(!format!("{key:?}").contains("official"));
}

#[test]
fn find_and_tidy_inputs_are_bounded() {
    let find = |query: String, limit| DeskCall::Find {
        space: 1.into(),
        query,
        limit,
    };
    assert!(find("q".repeat(MAX_DESK_FIND_QUERY_BYTES), 32)
        .validate()
        .is_ok());
    assert_eq!(
        find("q".repeat(MAX_DESK_FIND_QUERY_BYTES + 1), 1).validate(),
        Err(WorkError::Capacity)
    );
    assert_eq!(find("q".into(), 0).validate(), Err(WorkError::Invalid));
    assert_eq!(
        find("q".into(), MAX_DESK_FIND_RESULTS as u16 + 1).validate(),
        Err(WorkError::Invalid)
    );
    let keep = |count: usize| DeskCall::RemoveUntouched {
        keep: (0..count as u128).map(WorkEnvironmentId::from).collect(),
    };
    assert!(keep(MAX_DESKS_KEPT).validate().is_ok());
    assert_eq!(
        keep(MAX_DESKS_KEPT + 1).validate(),
        Err(WorkError::Capacity)
    );
}

#[test]
fn a_search_reference_uses_the_hex_wire_form_and_adds_nothing_to_old_bodies() {
    let reference = WorkEnvironmentReference::Search {
        search: SearchId(0xabc),
    };
    let wire = serde_json::to_string(&reference).unwrap();
    assert_eq!(wire, r#"{"kind":"search","search":"0000000000000abc"}"#);
    assert!(serde_json::from_str::<WorkEnvironmentReference>(&wire).unwrap() == reference);
    for refused in [
        r#"{"kind":"search","search":"abc"}"#,
        r#"{"kind":"search","search":"0000000000000000"}"#,
        r#"{"kind":"search","search":2748}"#,
    ] {
        assert!(serde_json::from_str::<WorkEnvironmentReference>(refused).is_err());
    }
    let objective = WorkEnvironmentReference::Objective {
        objective: 3.into(),
    };
    assert_eq!(
        serde_json::to_string(&objective).unwrap(),
        format!(
            r#"{{"kind":"objective","objective":"{}"}}"#,
            WorkId::from(3)
        )
    );
}

#[test]
fn desk_records_never_print_their_content() {
    let printed = format!(
        "{:?} {:?} {:?}",
        search("secret query"),
        page(),
        DeskCall::SearchSave {
            environment: 1.into(),
            search: search("secret query"),
        }
    );
    assert!(!printed.contains("secret"));
    assert!(!printed.contains("example.com"));
}

#[test]
fn live_roster_and_tab_page_reply_boundaries_are_independent() {
    for (live, limit) in [
        (MAX_DESK_TAB_PAGES, MAX_DESK_TAB_PAGES),
        (MAX_DESK_TAB_PAGES + 1, MAX_DESK_TAB_PAGES),
        (MAX_DESK_TAB_PAGES, MAX_DESK_TAB_PAGES + 1),
    ] {
        let request = DeskCall::TabPages {
            live: vec![ItemId::from(1); live],
            limit,
        };
        let expected = if live == MAX_DESK_TAB_PAGES && limit == MAX_DESK_TAB_PAGES {
            Ok(())
        } else {
            Err(WorkError::Capacity)
        };
        assert_eq!(request.validate(), expected);
    }
}

#[test]
fn a_claim_reconcile_refuses_more_than_the_session_roster() {
    let binding = TabDesk {
        profile: ProfileId::from(1),
        space: SpaceId::from(2),
        desk: WorkEnvironmentId::from(3),
        page: DeskPageId::from(4),
    };
    let agreements = |count| {
        (0..count)
            .map(|id| (ItemId::from(id as u128), binding))
            .collect()
    };
    assert_eq!(
        DeskCall::ReconcileTabClaims {
            agreements: agreements(MAX_DESK_TAB_PAGES),
        }
        .validate(),
        Ok(())
    );
    assert_eq!(
        DeskCall::ReconcileTabClaims {
            agreements: agreements(MAX_DESK_TAB_PAGES + 1),
        }
        .validate(),
        Err(WorkError::Capacity)
    );
}

#[test]
fn a_desk_preview_holds_unrepresentable_approval_text() {
    assert!(desk_exact_preview(
        &"x".repeat(MAX_DESK_AGENT_TEXT),
        MAX_DESK_AGENT_TEXT
    ));
    assert!(!desk_exact_preview(
        &"x".repeat(MAX_DESK_AGENT_TEXT + 1),
        MAX_DESK_AGENT_TEXT
    ));
    for text in ["one\ntwo", "one\u{202e}two", "https://example.com/"] {
        assert!(!desk_exact_preview(text, MAX_DESK_AGENT_TEXT));
    }
}

#[test]
fn local_desk_approval_requires_the_complete_operation_preview() {
    let mut step = runtime::WorkStepKindV1::WriteFile {
        path: "notes.txt".to_owned(),
        content: "Kept notes".to_owned(),
        decision: None,
    };
    let preview = desk_local_approval_preview(&step, |_| true).unwrap();
    assert_eq!(preview.exact, Some("Kept notes"));
    assert_eq!(preview.facts, vec![("File", "notes.txt")]);
    assert!(desk_local_approval_preview(&step, |text| text != "notes.txt").is_none());
    if let runtime::WorkStepKindV1::WriteFile { content, .. } = &mut step {
        *content = "x".repeat(MAX_DESK_AGENT_TEXT + 1);
    }
    assert!(desk_local_approval_preview(&step, |_| true).is_none());
}
