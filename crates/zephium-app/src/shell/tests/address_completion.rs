use super::*;
use zephium_core::address_completion::{AddressCompletion, CompletionKind};

fn browsed() -> (Shell, Arc<FakeEngine>, Screen, Arc<FakeStore>) {
    let store = Arc::new(FakeStore::default());
    let (mut shell, engine, screen) = setup_with(store.clone());
    shell.handle(Command::Bootstrap);
    (shell, engine, screen, store)
}

fn complete(shell: &mut Shell, request_id: u32, query: &str) -> Option<AddressCompletion> {
    let answer = Arc::new(std::sync::Mutex::new(None));
    let slot = answer.clone();
    shell.handle(Command::AddressComplete {
        request_id,
        query: query.into(),
        done: crate::AddressCompletionCompletion::new(move |completion| {
            *slot.lock().unwrap() = completion;
        }),
    });
    let result = answer.lock().unwrap().clone();
    result
}

#[test]
fn popular_fallback_completes_brand_prefixes_without_any_history() {
    let (mut shell, _engine, _screen, store) = browsed();
    let completion = complete(&mut shell, 1, "ins").expect("popular completion");
    assert_eq!(completion.kind, CompletionKind::Url);
    assert_eq!(completion.completion_text, "instagram.com");
    assert_eq!(completion.suffix, "tagram.com");
    assert_eq!(completion.target, "https://instagram.com");

    let typed = complete(&mut shell, 2, "insta").expect("popular completion");
    assert_eq!(typed.suffix, "gram.com");

    assert!(complete(&mut shell, 3, "i").is_none());
    assert!(complete(&mut shell, 4, "").is_none());
    assert!(complete(&mut shell, 5, "  ins").is_none());
    assert_eq!(
        store
            .completion_reads
            .load(std::sync::atomic::Ordering::Acquire),
        3,
        "valid lookups ask the store; empty, short and padded inputs do not"
    );
}

#[test]
fn user_history_and_submitted_searches_outrank_the_popular_list() {
    let store = Arc::new(FakeStore {
        history: vec![zephium_core::ports::store::HistoryHit {
            url: "https://inspector.example/docs".into(),
            title: "Inspector".into(),
            last_visit: 1_800_000_000,
        }],
        completion_searches: vec![zephium_core::ports::store::CompletionHit {
            value: "instagram login".into(),
            count: 40,
            last_used: 1_800_000_000,
        }],
        ..FakeStore::default()
    });
    let (mut shell, _engine, _screen) = setup_with(store);
    shell.handle(Command::Bootstrap);

    // A visited custom site beats the popular fallback.
    let visited = complete(&mut shell, 1, "insp").expect("history completion");
    assert_eq!(visited.kind, CompletionKind::Url);
    assert_eq!(visited.target, "https://inspector.example");
    assert_eq!(visited.completion_text, "inspector.example");

    // A search phrase used far more often than the brand prefix completes as
    // a search, while the popular domain still wins ordinary prefixes.
    let searched = complete(&mut shell, 2, "insta").expect("search completion");
    assert_eq!(searched.kind, CompletionKind::Search);
    assert_eq!(searched.completion_text, "instagram login");
    assert_eq!(searched.target, "instagram login");
    let popular = complete(&mut shell, 3, "you").expect("popular completion");
    assert_eq!(popular.kind, CompletionKind::Url);
    assert_eq!(popular.target, "https://youtube.com");
}

#[test]
fn inline_searches_record_the_phrase_but_private_sessions_do_not() {
    let (mut shell, _engine, screen, store) = browsed();
    let regular = active_id(&screen);
    shell.handle(Command::Navigate {
        id: regular,
        input: "rust borrow checker".into(),
    });
    let recorded = store.recorded_searches.lock().unwrap().clone();
    assert_eq!(recorded.len(), 1);
    assert_eq!(recorded[0].1, "rust borrow checker");
    assert!(recorded[0].2.contains("rust+borrow+checker"));

    shell.handle(Command::Run("window.newPrivate".into()));
    let private = active_id(&screen);
    shell.handle(Command::Navigate {
        id: private,
        input: "private secret query".into(),
    });
    let recorded = store.recorded_searches.lock().unwrap().clone();
    assert_eq!(
        recorded.len(),
        1,
        "a private submission must never reach durable search history"
    );
}

#[test]
fn private_sessions_only_see_the_offline_popular_list() {
    let store = Arc::new(FakeStore {
        history: vec![zephium_core::ports::store::HistoryHit {
            url: "https://inspector.example/docs".into(),
            title: "Inspector".into(),
            last_visit: 1_800_000_000,
        }],
        completion_searches: vec![zephium_core::ports::store::CompletionHit {
            value: "instagram private".into(),
            count: 50,
            last_used: 1_800_000_000,
        }],
        ..FakeStore::default()
    });
    let (mut shell, _engine, _screen) = setup_with(store.clone());
    shell.handle(Command::Bootstrap);
    shell.handle(Command::Run("window.newPrivate".into()));

    let popular = complete(&mut shell, 1, "ins").expect("popular completion");
    assert_eq!(popular.kind, CompletionKind::Url);
    assert_eq!(popular.target, "https://instagram.com");
    assert_eq!(
        store
            .completion_reads
            .load(std::sync::atomic::Ordering::Acquire),
        0,
        "a private session never reads the regular profile's history"
    );

    // Regular-profile-only data cannot surface in the private field.
    assert!(complete(&mut shell, 2, "insp").is_none());
    assert_eq!(
        store
            .completion_reads
            .load(std::sync::atomic::Ordering::Acquire),
        0
    );
}

#[test]
fn turning_autocomplete_off_stops_answers_live_and_back_on_resumes() {
    let (mut shell, _engine, _screen, _store) = browsed();
    assert!(complete(&mut shell, 1, "ins").is_some());

    shell.handle(Command::SetAppSetting {
        key: "search.autocomplete".into(),
        value: "false".into(),
    });
    assert!(complete(&mut shell, 2, "ins").is_none());

    shell.handle(Command::SetAppSetting {
        key: "search.autocomplete".into(),
        value: "true".into(),
    });
    assert!(complete(&mut shell, 3, "ins").is_some());
}
