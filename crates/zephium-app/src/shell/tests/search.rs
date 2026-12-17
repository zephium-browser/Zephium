use super::*;

fn search_sink() -> (Arc<Mutex<Vec<SearchResults>>>, EmitFn) {
    let seen: Arc<Mutex<Vec<SearchResults>>> = Arc::new(Mutex::new(Vec::new()));
    let sink = seen.clone();
    let emit: EmitFn = Box::new(move |p| {
        if let Projection::Search(r) = p {
            sink.lock().unwrap().push(r);
        }
    });
    (seen, emit)
}

fn scoped_search(
    shell: &mut Shell,
    query: &str,
    request: &str,
    newtab: bool,
) -> zephium_ipc::SearchContext {
    let window = shell.windows.focused().unwrap();
    let context = zephium_ipc::SearchContext {
        window_id: window.id.to_string(),
        profile_id: window.profile.to_string(),
        space_id: window.space.to_string(),
        session_id: if newtab {
            format!("newtab:{}:1", window.active.unwrap())
        } else {
            "panel-session".into()
        },
        request_id: request.into(),
        source_moment: None,
        plain: None,
    };
    shell.search_scoped(query, context.clone(), false);
    context
}

#[test]
fn blank_search_keeps_the_desk_empty_and_limits_panel_recents_to_five_pages() {
    let (mut shell, _, _) = setup();
    shell.handle(Command::Bootstrap);
    for index in 0..6 {
        shell.handle(Command::Open);
        let tab = shell.windows.focused().unwrap().active.unwrap();
        navigate_and_commit(&mut shell, tab, &format!("https://page{index}.example/"));
    }
    shell.handle(Command::Open);
    scoped_search(&mut shell, "   ", "blank-desk", true);
    assert!(shell.search.results.is_empty());
    scoped_search(&mut shell, "", "blank-panel", false);
    assert_eq!(shell.search.results.len(), 5);
    assert!(shell
        .search
        .results
        .iter()
        .all(|row| row.kind == "tab" && !row.detail.is_empty()));
}

#[test]
fn search_promotes_a_host_prefix_ahead_of_late_online_suggestions() {
    let (seen, emit) = search_sink();
    let mut shell = shell_with_pages(Vec::new(), Vec::new(), emit);
    let tab = shell.windows.focused().unwrap().active.unwrap();
    navigate_and_commit(&mut shell, tab, "https://www.github.com/rust-lang");
    let context = scoped_search(&mut shell, "git", "host-prefix", false);
    shell.search_additional(
        context,
        "git".into(),
        (0..4)
            .map(|index| SearchResult {
                kind: "suggestion".into(),
                title: format!("git example {index}"),
                detail: String::new(),
                icon: None,
                action: SearchAction::OpenUrl {
                    url: format!("https://duckduckgo.com/?q=git+example+{index}"),
                },
            })
            .collect(),
    );
    let seen = seen.lock().unwrap();
    let results = seen.last().unwrap();
    assert_eq!(results.completion.as_deref(), Some("github.com"));
    assert_eq!(
        results
            .results
            .iter()
            .map(|row| row.kind.as_str())
            .collect::<Vec<_>>(),
        ["search", "tab", "suggestion", "suggestion", "suggestion"]
    );
}

#[test]
fn desk_search_suggestions_are_ranked_capped_deduplicated_and_scoped() {
    use crate::home::HomeMapsAttachment;
    use zephium_core::home::HomeMode;
    use zephium_ipc::desk::{DeskIntentV1, DeskResponseV1};

    let directory = tempfile::tempdir().unwrap();
    let store = Arc::new(zephium_store::SqliteStore::open(directory.path()).unwrap());
    let (seen, emit) = search_sink();
    let mut shell = Shell::new(
        Arc::new(FakeEngine::default()),
        store.clone(),
        Arc::new(FakeChrome),
        emit,
    );
    shell.handle(Command::SetWindowSize(Size::new(1200.0, 800.0)));
    shell.handle(Command::Bootstrap);
    assert!(store.flush());
    shell.tab_preferences.home_mode = HomeMode::Home;
    shell.handle(Command::Home(Box::new(crate::home::HomeCommand::Attach(
        HomeMapsAttachment::new(Arc::new(super::home::FakeMaps::default())),
    ))));
    let queue = CommandQueue::new();
    let create = |shell: &mut Shell, title: &str| {
        let DeskResponseV1::Selected { id } = shell.desk_intent(DeskIntentV1::Create {
            title: title.into(),
        }) else {
            panic!("expected a selected desk");
        };
        id
    };
    let run = |shell: &mut Shell, context, action| {
        shell.operation_run_search_action(context, action, false, None, false)
    };
    let save = |shell: &mut Shell, query: &str| {
        let window = shell.windows.focused().unwrap();
        let owner = crate::ImportDestination {
            profile: window.profile,
            space: window.space,
        };
        shell.control_search(owner, query).unwrap();
    };
    let first = create(&mut shell, "desk topic notes");
    save(&mut shell, "first topic search");
    let second = create(&mut shell, "Topic reference");
    save(&mut shell, "second topic search");
    let selected = create(&mut shell, "Topic");
    for query in ["a topic guide", "topic examples", "topic tutorial", "TOPIC"] {
        save(&mut shell, query);
    }

    shell.self_queue = Some(queue.clone());
    for query in [
        "topic\0",
        "/Users/me/topic",
        "@tabs topic",
        &"topic ".repeat(900),
    ] {
        scoped_search(&mut shell, query, query, false);
        assert!(shell
            .search
            .results
            .iter()
            .all(|row| !row.kind.starts_with("desk")));
    }
    assert!(store.flush());
    assert!(queue.try_recv().is_none());
    let empty = scoped_search(&mut shell, "zebras", "no-match", false);
    assert!(store.flush());
    shell.handle(
        queue
            .try_recv()
            .expect("a desk lookup settles even without rows"),
    );
    shell.search_supplementary_finished(empty, "zebras".into());
    assert!(!seen.lock().unwrap().last().unwrap().pending);
    assert_eq!(
        shell
            .search
            .results
            .iter()
            .map(|row| row.kind.as_str())
            .collect::<Vec<_>>(),
        ["search"]
    );

    let context = scoped_search(&mut shell, " topic ", "ranked", false);
    assert!(store.flush());
    while let Some(command) = queue.try_recv() {
        shell.handle(command);
    }
    let last = seen.lock().unwrap().last().unwrap().clone();
    assert_eq!(
        last.results
            .iter()
            .filter(|row| matches!(row.kind.as_str(), "desk" | "desk_search"))
            .map(|row| (row.kind.as_str(), row.title.as_str()))
            .collect::<Vec<_>>(),
        [
            ("desk", "Topic"),
            ("desk", "Topic reference"),
            ("desk_search", "topic tutorial"),
            ("desk_search", "topic examples"),
        ],
    );
    let earlier = last
        .results
        .iter()
        .find(|row| row.kind == "desk_search")
        .unwrap()
        .action
        .clone();
    let open = SearchAction::OpenDesk { id: second };
    assert_eq!(
        run(
            &mut shell,
            context.clone(),
            SearchAction::OpenDesk { id: first }
        )
        .reason,
        OperationReason::InvalidScope
    );
    assert_ne!(
        run(&mut shell, context.clone(), earlier.clone()).outcome,
        OperationOutcome::Rejected
    );
    assert_eq!(
        run(&mut shell, context, open.clone()).reason,
        OperationReason::InvalidScope
    );

    let context = scoped_search(&mut shell, "topic", "open", false);
    assert!(store.flush());
    while let Some(command) = queue.try_recv() {
        shell.handle(command);
    }
    assert_eq!(
        run(&mut shell, context, open.clone()).outcome,
        OperationOutcome::Applied
    );
    let window = shell.windows.focused().unwrap();
    assert_eq!(
        shell.selected_desk(window.profile, window.space),
        Some(second)
    );
    assert_ne!(second, selected);

    let stale = scoped_search(&mut shell, "topic", "before-space-change", false);
    assert!(store.flush());
    let reply = queue.try_recv().expect("the desk lookup returned");
    assert_ne!(
        shell
            .handle_operation(Command::Space(Box::new(crate::SpaceCommand::Create {
                name: "Other Space".into(),
                look: Default::default(),
            })))
            .outcome,
        OperationOutcome::Rejected
    );
    let other = scoped_search(&mut shell, "topic", "other-space", false);
    shell.handle(reply);
    assert!(store.flush());
    while let Some(command) = queue.try_recv() {
        shell.handle(command);
    }
    assert!(shell
        .search
        .results
        .iter()
        .all(|row| !row.kind.starts_with("desk")));
    assert_eq!(
        run(&mut shell, stale, open.clone()).reason,
        OperationReason::InvalidScope
    );
    assert_eq!(
        run(&mut shell, other, earlier).reason,
        OperationReason::InvalidScope
    );

    let profile = shell.windows.focused().unwrap().profile;
    let created = shell.handle_operation(Command::CreateProfile {
        name: "Work".into(),
        avatar: zephium_core::profiles::ProfileAvatar {
            style: zephium_core::profiles::ProfileAvatarStyle::Symbol,
            color: 2,
            symbol: 5,
            revision: 0,
        },
        photo: None,
        switch: true,
    });
    assert_ne!(created.outcome, OperationOutcome::Rejected);
    assert_ne!(shell.windows.focused().unwrap().profile, profile);
    scoped_search(&mut shell, "topic", "other-profile", false);
    assert!(store.flush());
    while let Some(command) = queue.try_recv() {
        shell.handle(command);
    }
    assert!(shell
        .search
        .results
        .iter()
        .all(|row| !row.kind.starts_with("desk")));

    shell.handle(Command::Run("window.newPrivate".into()));
    assert!(shell.private_shown());
    let private = scoped_search(&mut shell, "topic", "private-search", false);
    assert!(store.flush());
    while let Some(command) = queue.try_recv() {
        assert!(!matches!(command, Command::SearchAdditional { .. }));
        shell.handle(command);
    }
    assert!(shell
        .search
        .results
        .iter()
        .all(|row| !row.kind.starts_with("desk")));
    assert_eq!(
        run(&mut shell, private, open).reason,
        OperationReason::InvalidScope
    );
}

#[test]
fn search_ranks_tabs_primary_action_commands_and_history() {
    let (seen, emit) = search_sink();
    let store = Arc::new(FakeStore {
        history: vec![zephium_core::ports::store::HistoryHit {
            url: "https://blog.example.com/".into(),
            title: "Example Blog".into(),
            last_visit: 1,
        }],
        ..Default::default()
    });
    let mut shell = Shell::new(
        Arc::new(FakeEngine::default()),
        store,
        Arc::new(FakeChrome),
        emit,
    );
    shell.handle(Command::SetWindowSize(Size::new(1200.0, 800.0)));
    shell.handle(Command::Bootstrap);
    let id = shell.windows.focused().and_then(|w| w.active).unwrap();
    shell.handle(Command::Navigate {
        id,
        input: "example.com".into(),
    });
    shell.handle(Command::Engine(EngineEvent::TitleChanged {
        id,
        title: "Example Site".into(),
    }));

    shell.handle(Command::Search("example".into()));
    let last = seen.lock().unwrap().last().unwrap().clone();
    assert_eq!(last.query, "example");
    // Sections hold a fixed order, and what the user typed is always the row
    // Enter runs. A prefix-matching tab title used to outrank it, so typing
    // two letters could switch tabs when the user meant to search.
    let kinds: Vec<&str> = last.results.iter().map(|r| r.kind.as_str()).collect();
    assert_eq!(kinds, ["search", "tab", "history"]);
    assert!(matches!(
        &last.results[0].action,
        SearchAction::OpenUrl { .. }
    ));
    assert!(matches!(
        &last.results[1].action,
        SearchAction::ActivateTab { id: tab } if *tab == id.to_string()
    ));
    // Page-derived image delivery stays absent until a sandboxed broker
    // exists; search projections must not recreate the old protocol URL.
    assert!(last.results[1].icon.is_none());

    shell.handle(Command::Search("reload".into()));
    let last = seen.lock().unwrap().last().unwrap().clone();
    assert!(last.results.iter().any(|r| r.kind == "command"
        && matches!(&r.action, SearchAction::RunCommand { id } if id == "nav.reload")));

    shell.handle(Command::Search("example.com".into()));
    let last = seen.lock().unwrap().last().unwrap().clone();
    assert!(last.results.iter().any(|r| r.kind == "url"));

    shell.handle(Command::Search("".into()));
    let last = seen.lock().unwrap().last().unwrap().clone();
    assert!(last.results.iter().all(|r| r.kind == "tab"));
}

fn kinds_and_urls(results: &SearchResults) -> Vec<(String, String)> {
    results
        .results
        .iter()
        .filter(|result| matches!(result.kind.as_str(), "bookmark" | "history"))
        .map(|result| (result.kind.clone(), result.detail.clone()))
        .collect()
}

fn hit(url: &str, title: &str) -> zephium_core::ports::store::HistoryHit {
    zephium_core::ports::store::HistoryHit {
        url: url.into(),
        title: title.into(),
        last_visit: 1,
    }
}

fn shell_with_pages(
    history: Vec<zephium_core::ports::store::HistoryHit>,
    saved_pages: Vec<(&'static str, &'static str)>,
    emit: EmitFn,
) -> Shell {
    let store = Arc::new(FakeStore {
        history,
        saved_pages,
        ..Default::default()
    });
    let mut shell = Shell::new(
        Arc::new(FakeEngine::default()),
        store,
        Arc::new(FakeChrome),
        emit,
    );
    shell.handle(Command::SetWindowSize(Size::new(1200.0, 800.0)));
    shell.handle(Command::Bootstrap);
    shell
}

#[test]
fn a_bookmark_leads_the_visited_page_it_matches_as_well_as() {
    let (seen, emit) = search_sink();
    let mut shell = shell_with_pages(
        vec![
            hit("https://rust-lang.org/", "Rust Programming"),
            hit("https://blog.example/rust", "Rust Blog"),
        ],
        vec![
            ("Rust Book", "https://doc.rust-lang.org/book/"),
            ("Learn Rust", "https://learn.example/"),
        ],
        emit,
    );
    shell.handle(Command::Search("rust".into()));
    let last = seen.lock().unwrap().last().unwrap().clone();
    let kinds: Vec<&str> = last.results.iter().map(|r| r.kind.as_str()).collect();
    // The bookmark whose title starts with the query goes ahead of the visits
    // that match it equally; the one that only contains it falls behind them.
    assert_eq!(
        kinds,
        ["search", "bookmark", "history", "history", "bookmark"]
    );
    assert_eq!(
        kinds_and_urls(&last)
            .into_iter()
            .map(|(_, url)| url)
            .collect::<Vec<_>>(),
        [
            "https://doc.rust-lang.org/book/",
            "https://rust-lang.org/",
            "https://blog.example/rust",
            "https://learn.example/",
        ]
    );
}

#[test]
fn an_address_both_saved_and_visited_is_listed_once_as_the_bookmark() {
    let (seen, emit) = search_sink();
    let mut shell = shell_with_pages(
        vec![hit("https://docs.example/", "Docs")],
        vec![("Docs", "https://docs.example/")],
        emit,
    );
    shell.handle(Command::Search("docs".into()));
    let last = seen.lock().unwrap().last().unwrap().clone();
    assert_eq!(
        kinds_and_urls(&last),
        [("bookmark".to_owned(), "https://docs.example/".to_owned())]
    );
}

#[test]
fn bookmarks_share_the_visit_allowance_and_do_not_lengthen_the_list() {
    let (seen, emit) = search_sink();
    let mut shell = shell_with_pages(
        (0..6)
            .map(|at| hit(&format!("https://visit{at}.example/"), "Topic visit"))
            .collect(),
        vec![
            ("Topic one", "https://one.example/"),
            ("Topic two", "https://two.example/"),
            ("Topic three", "https://three.example/"),
            ("Topic four", "https://four.example/"),
            ("Topic five", "https://five.example/"),
        ],
        emit,
    );
    shell.handle(Command::Search("topic".into()));
    let last = seen.lock().unwrap().last().unwrap().clone();
    let kinds = kinds_and_urls(&last);
    assert_eq!(kinds.len(), 4);
    assert!(kinds.iter().all(|(kind, _)| kind == "bookmark"));
    assert!(last.results.len() <= zephium_core::search::MAX_RESULTS);
}

#[test]
fn bookmarks_are_offered_with_history_suggestions_off_and_not_to_a_history_search() {
    let (seen, emit) = search_sink();
    let mut shell = shell_with_pages(
        vec![hit("https://visited.example/", "Notes visited")],
        vec![("Notes saved", "https://saved.example/")],
        emit,
    );
    shell.search.include_history = false;
    shell.handle(Command::Search("notes".into()));
    let last = seen.lock().unwrap().last().unwrap().clone();
    assert_eq!(
        kinds_and_urls(&last),
        [("bookmark".to_owned(), "https://saved.example/".to_owned())]
    );

    shell.handle(Command::Search("@history notes".into()));
    let last = seen.lock().unwrap().last().unwrap().clone();
    assert_eq!(
        kinds_and_urls(&last),
        [("history".to_owned(), "https://visited.example/".to_owned())]
    );
}

#[test]
fn a_bookmark_that_does_not_match_the_typing_is_dropped() {
    let (seen, emit) = search_sink();
    let mut shell = shell_with_pages(Vec::new(), Vec::new(), emit);
    shell.store_reads = Some(StoreReadQueue::new());
    let profile = shell.windows.focused().unwrap().profile;
    shell.handle(Command::Search("zzz".into()));
    let generation = shell.search.pending.as_ref().unwrap().generation;
    shell.handle(Command::StoreRead(StoreReadResult::History {
        generation,
        profile,
        query: "zzz".into(),
        hits: Vec::new(),
        bookmarks: vec![crate::store_reads::BookmarkHit {
            title: "Unrelated".into(),
            url: "https://other.example/".into(),
        }],
    }));
    let last = seen.lock().unwrap().last().unwrap().clone();
    assert!(kinds_and_urls(&last).is_empty());
}

#[test]
fn stale_history_reply_cannot_replace_a_newer_launcher_query() {
    let (seen, emit) = search_sink();
    let mut shell = Shell::new(
        Arc::new(FakeEngine::default()),
        Arc::new(FakeStore::default()),
        Arc::new(FakeChrome),
        emit,
    );
    shell.handle(Command::SetWindowSize(Size::new(1200.0, 800.0)));
    shell.handle(Command::Bootstrap);
    shell.store_reads = Some(StoreReadQueue::new());
    let profile = shell.windows.focused().unwrap().profile;

    shell.handle(Command::Search("old".into()));
    let old_generation = shell.search.pending.as_ref().unwrap().generation;
    shell.handle(Command::Search("new".into()));
    let new_generation = shell.search.pending.as_ref().unwrap().generation;
    shell.handle(Command::StoreRead(StoreReadResult::History {
        generation: old_generation,
        profile,
        query: "old".into(),
        hits: vec![zephium_core::ports::store::HistoryHit {
            url: "https://old.example/".into(),
            title: "Old".into(),
            last_visit: 1,
        }],
        bookmarks: Vec::new(),
    }));
    assert_eq!(
        shell
            .search
            .pending
            .as_ref()
            .map(|pending| pending.generation),
        Some(new_generation)
    );
    assert_eq!(seen.lock().unwrap().last().unwrap().query, "new");

    shell.handle(Command::StoreRead(StoreReadResult::History {
        generation: new_generation,
        profile,
        query: "new".into(),
        hits: vec![zephium_core::ports::store::HistoryHit {
            url: "https://new.example/".into(),
            title: "New".into(),
            last_visit: 2,
        }],
        bookmarks: Vec::new(),
    }));
    let last = seen.lock().unwrap().last().unwrap().clone();
    assert_eq!(last.query, "new");
    assert!(last.results.iter().any(|result| {
        matches!(&result.action, SearchAction::OpenUrl { url } if url == "https://new.example/")
    }));
    assert!(last.results.iter().all(|result| {
        !matches!(&result.action, SearchAction::OpenUrl { url } if url == "https://old.example/")
    }));
}

#[test]
fn newtab_search_cannot_execute_after_its_tab_has_navigated() {
    let (seen, emit) = search_sink();
    let mut shell = Shell::new(
        Arc::new(FakeEngine::default()),
        Arc::new(FakeStore::default()),
        Arc::new(FakeChrome),
        emit,
    );
    shell.handle(Command::SetWindowSize(Size::new(1200.0, 800.0)));
    shell.handle(Command::Bootstrap);
    let window = shell.windows.focused().unwrap();
    let id = window.active.unwrap();
    let context = zephium_ipc::SearchContext {
        window_id: window.id.to_string(),
        profile_id: window.profile.to_string(),
        space_id: window.space.to_string(),
        session_id: format!("newtab:{id}:1"),
        request_id: "request-1".into(),
        source_moment: None,
        plain: None,
    };
    shell.handle(Command::SearchScoped {
        mini: false,
        query: "example.com".into(),
        context: Box::new(context.clone()),
    });
    let action = seen.lock().unwrap().last().unwrap().results[0]
        .action
        .clone();
    shell.handle(Command::Navigate {
        id,
        input: "other.example".into(),
    });
    let disposition = shell.operation_run_search_action(context, action, false, None, false);
    assert_eq!(disposition.outcome, OperationOutcome::Rejected);
}

#[test]
fn local_scopes_never_offer_a_web_search() {
    let (seen, emit) = search_sink();
    let mut shell = Shell::new(
        Arc::new(FakeEngine::default()),
        Arc::new(FakeStore::default()),
        Arc::new(FakeChrome),
        emit,
    );
    shell.handle(Command::Bootstrap);
    for query in [
        "@notes private",
        "@tabs private",
        "@history private",
        "> reload",
    ] {
        shell.handle(Command::Search(query.into()));
        assert!(seen
            .lock()
            .unwrap()
            .last()
            .unwrap()
            .results
            .iter()
            .all(|result| result.kind != "search" && result.kind != "url"));
    }
}

#[test]
fn empty_local_scope_stays_pending_until_its_providers_finish() {
    let (seen, emit) = search_sink();
    let mut shell = Shell::new(
        Arc::new(FakeEngine::default()),
        Arc::new(FakeStore::default()),
        Arc::new(FakeChrome),
        emit,
    );
    shell.handle(Command::Bootstrap);
    let window = shell.windows.focused().unwrap();
    let context = zephium_ipc::SearchContext {
        window_id: window.id.to_string(),
        profile_id: window.profile.to_string(),
        space_id: window.space.to_string(),
        session_id: "panel-session".into(),
        request_id: "first".into(),
        source_moment: None,
        plain: None,
    };
    shell.handle(Command::SearchScoped {
        mini: false,
        query: "@notes first".into(),
        context: Box::new(context.clone()),
    });
    assert!(seen.lock().unwrap().last().unwrap().pending);
    let next = zephium_ipc::SearchContext {
        request_id: "second".into(),
        ..context.clone()
    };
    shell.handle(Command::SearchScoped {
        mini: false,
        query: "@notes second".into(),
        context: Box::new(next.clone()),
    });
    shell.search_supplementary_finished(context, "@notes first".into());
    assert!(seen.lock().unwrap().last().unwrap().pending);
    shell.search_supplementary_finished(next, "@notes second".into());
    let seen = seen.lock().unwrap();
    let result = seen.last().unwrap();
    assert!(!result.pending);
    assert!(result.results.is_empty());
    assert_eq!(result.query, "@notes second");
}

#[test]
fn late_providers_extend_their_own_section_without_reordering_the_list() {
    let (seen, emit) = search_sink();
    let store = Arc::new(FakeStore {
        history: vec![zephium_core::ports::store::HistoryHit {
            url: "https://blog.example.com/".into(),
            title: "Example Blog".into(),
            last_visit: 1,
        }],
        ..Default::default()
    });
    let mut shell = Shell::new(
        Arc::new(FakeEngine::default()),
        store,
        Arc::new(FakeChrome),
        emit,
    );
    shell.handle(Command::SetWindowSize(Size::new(1200.0, 800.0)));
    shell.handle(Command::Bootstrap);
    let id = shell.windows.focused().and_then(|w| w.active).unwrap();
    shell.handle(Command::Navigate {
        id,
        input: "example.com".into(),
    });
    shell.handle(Command::Engine(EngineEvent::TitleChanged {
        id,
        title: "Example Site".into(),
    }));
    let window = shell.windows.focused().unwrap();
    let context = zephium_ipc::SearchContext {
        window_id: window.id.to_string(),
        profile_id: window.profile.to_string(),
        space_id: window.space.to_string(),
        session_id: "panel-session".into(),
        request_id: "first".into(),
        source_moment: None,
        plain: None,
    };
    shell.handle(Command::SearchScoped {
        mini: false,
        query: "example".into(),
        context: Box::new(context.clone()),
    });
    let settled: Vec<String> = seen
        .lock()
        .unwrap()
        .last()
        .unwrap()
        .results
        .iter()
        .map(|result| result.kind.clone())
        .collect();

    // Notes and online suggestions arrive well after the local set. Each must
    // land in its own section; nothing already on screen may move relative to
    // anything else, because the user is reading and aiming at those rows.
    shell.handle(Command::SearchAdditional {
        context: Box::new(context.clone()),
        query: "example".into(),
        results: vec![SearchResult {
            kind: "note".into(),
            title: "Example note".into(),
            detail: "Note".into(),
            icon: None,
            action: SearchAction::OpenNote {
                id: "01ARZ3NDEKTSV4RRFFQ69G5FAV".into(),
            },
        }],
    });
    shell.handle(Command::SearchAdditional {
        context: Box::new(context),
        query: "example".into(),
        results: vec![SearchResult {
            kind: "suggestion".into(),
            title: "example domain".into(),
            detail: "DuckDuckGo".into(),
            icon: None,
            action: SearchAction::OpenUrl {
                url: "https://duckduckgo.com/?q=example+domain".into(),
            },
        }],
    });
    let merged: Vec<String> = seen
        .lock()
        .unwrap()
        .last()
        .unwrap()
        .results
        .iter()
        .map(|result| result.kind.clone())
        .collect();
    assert_eq!(merged, ["search", "suggestion", "tab", "history", "note"]);
    // Every row that was already visible kept both its identity and its
    // relative position.
    let retained: Vec<&String> = merged
        .iter()
        .filter(|kind| settled.contains(kind))
        .collect();
    assert_eq!(retained, settled.iter().collect::<Vec<_>>());
}

#[test]
fn one_talkative_provider_cannot_starve_the_other_sections() {
    let (seen, emit) = search_sink();
    let mut shell = Shell::new(
        Arc::new(FakeEngine::default()),
        Arc::new(FakeStore::default()),
        Arc::new(FakeChrome),
        emit,
    );
    shell.handle(Command::SetWindowSize(Size::new(1200.0, 800.0)));
    shell.handle(Command::Bootstrap);
    let window = shell.windows.focused().unwrap();
    let context = zephium_ipc::SearchContext {
        window_id: window.id.to_string(),
        profile_id: window.profile.to_string(),
        space_id: window.space.to_string(),
        session_id: "panel-session".into(),
        request_id: "first".into(),
        source_moment: None,
        plain: None,
    };
    shell.handle(Command::SearchScoped {
        mini: false,
        query: "example".into(),
        context: Box::new(context.clone()),
    });
    // Six admissible notes against a note capacity of two.
    shell.handle(Command::SearchAdditional {
        context: Box::new(context),
        query: "example".into(),
        results: (0..6)
            .map(|index| SearchResult {
                kind: "note".into(),
                title: format!("Example note {index}"),
                detail: "Note".into(),
                icon: None,
                action: SearchAction::OpenNote {
                    id: format!("01ARZ3NDEKTSV4RRFFQ69G5FA{index}"),
                },
            })
            .collect(),
    });
    let seen = seen.lock().unwrap();
    let last = seen.last().unwrap();
    assert_eq!(
        last.results.iter().filter(|r| r.kind == "note").count(),
        zephium_core::search::kind_capacity("note")
    );
    // The typed action survives a flood of late results.
    assert_eq!(last.results[0].kind, "search");
    assert!(last.results.len() <= zephium_core::search::MAX_RESULTS);
}

#[test]
fn new_tab_offers_places_to_go_and_leaves_commands_to_the_launcher() {
    let (seen, emit) = search_sink();
    let mut shell = Shell::new(
        Arc::new(FakeEngine::default()),
        Arc::new(FakeStore::default()),
        Arc::new(FakeChrome),
        emit,
    );
    shell.handle(Command::SetWindowSize(Size::new(1200.0, 800.0)));
    shell.handle(Command::Bootstrap);
    let window = shell.windows.focused().unwrap();
    let id = window.active.unwrap();
    let newtab = zephium_ipc::SearchContext {
        window_id: window.id.to_string(),
        profile_id: window.profile.to_string(),
        space_id: window.space.to_string(),
        session_id: format!("newtab:{id}:1"),
        request_id: "request-1".into(),
        source_moment: None,
        plain: None,
    };
    shell.handle(Command::SearchScoped {
        mini: false,
        query: "reload".into(),
        context: Box::new(newtab.clone()),
    });
    let last = seen.lock().unwrap().last().unwrap().clone();
    assert!(
        last.results.iter().all(|result| result.kind != "command"),
        "the field is an address bar, not a command palette: {:?}",
        last.results.iter().map(|r| &r.kind).collect::<Vec<_>>()
    );
    // The typed action is still offered, so the field always has a default.
    assert_eq!(
        last.results.first().map(|result| result.kind.as_str()),
        Some("search")
    );

    // The launcher is the surface built for commands and keeps them.
    let panel = zephium_ipc::SearchContext {
        session_id: "panel-session".into(),
        ..newtab
    };
    shell.handle(Command::SearchScoped {
        mini: false,
        query: "reload".into(),
        context: Box::new(panel),
    });
    let last = seen.lock().unwrap().last().unwrap().clone();
    assert!(last.results.iter().any(|result| result.kind == "command"
        && matches!(&result.action, SearchAction::RunCommand { id } if id == "nav.reload")));
}

/// Everything between the field and SQLite, with no doubles: a real profile
/// database, the real read queue, and the real worker loop. The pieces each
/// had coverage; the seam between them had none, and a history row has to
/// cross all of it.
#[test]
fn history_reaches_the_field_through_the_real_store_and_read_queue() {
    let directory = tempfile::tempdir().unwrap();
    let store = Arc::new(zephium_store::SqliteStore::open(directory.path()).unwrap());
    let (seen, emit) = search_sink();
    let mut shell = Shell::new(
        Arc::new(FakeEngine::default()),
        store.clone(),
        Arc::new(FakeChrome),
        emit,
    );
    shell.handle(Command::SetWindowSize(Size::new(1200.0, 800.0)));
    shell.handle(Command::Bootstrap);
    let profile = shell.windows.focused().unwrap().profile;
    store.record_visit(
        profile,
        "https://www.notion.so/workspace".into(),
        "Notion".into(),
    );
    // A loaded test machine can outlast the default barrier.
    assert!(store.flush_until(std::time::Instant::now() + std::time::Duration::from_secs(30)));

    let queue = crate::store_reads::StoreReadQueue::new();
    shell.store_reads = Some(queue.clone());
    // The scoped command is what both shipping surfaces send; `Search` is the
    // older unscoped entry point.
    let window = shell.windows.focused().unwrap();
    let id = window.active.unwrap();
    let context = zephium_ipc::SearchContext {
        window_id: window.id.to_string(),
        profile_id: window.profile.to_string(),
        space_id: window.space.to_string(),
        session_id: format!("newtab:{id}:1"),
        request_id: "request-1".into(),
        source_moment: None,
        plain: None,
    };
    shell.handle(Command::SearchScoped {
        mini: false,
        query: "notion".into(),
        context: Box::new(context),
    });

    // Drive the worker exactly as the actor's reader thread does, then hand
    // its reply back the way the command queue would.
    let reader_store: SharedStore = store.clone();
    let reader_queue = queue.clone();
    let (tx, rx) = std::sync::mpsc::channel();
    let worker = std::thread::spawn(move || {
        crate::store_reads::run_for_test(reader_store, reader_queue, tx);
    });
    let result = rx
        .recv_timeout(std::time::Duration::from_secs(5))
        .expect("the reader must answer a requested history search");
    queue.stop();
    worker.join().unwrap();
    shell.handle(Command::StoreRead(result));

    let last = seen.lock().unwrap().last().unwrap().clone();
    assert!(
        last.results.iter().any(|result| result.kind == "history"
            && matches!(&result.action, SearchAction::OpenUrl { url }
                if url == "https://www.notion.so/workspace")),
        "a visited address must be offered back: {:?}",
        last.results
            .iter()
            .map(|result| (&result.kind, &result.title))
            .collect::<Vec<_>>()
    );
}

/// Recorded searches and visited pages share the History section. Ranked
/// together under one cap, a browser that has been used for a while fills
/// every slot with its own past queries and stops offering pages entirely —
/// which reads as history search being broken.
#[test]
fn recorded_searches_cannot_crowd_visited_pages_out_of_the_list() {
    let (seen, emit) = search_sink();
    let store = Arc::new(FakeStore {
        history: (0..3)
            .map(|n| zephium_core::ports::store::HistoryHit {
                url: format!("https://duckduckgo.com/?q=note+taking+{n}"),
                title: format!("note taking {n}"),
                last_visit: 10 - n,
            })
            .chain((0..3).map(|n| zephium_core::ports::store::HistoryHit {
                url: format!("https://notes{n}.example.com/"),
                title: format!("Notes {n}"),
                last_visit: 5 - n,
            }))
            .collect(),
        ..Default::default()
    });
    let mut shell = Shell::new(
        Arc::new(FakeEngine::default()),
        store,
        Arc::new(FakeChrome),
        emit,
    );
    shell.handle(Command::SetWindowSize(Size::new(1200.0, 800.0)));
    shell.handle(Command::Bootstrap);
    shell.handle(Command::Search("note".into()));

    let last = seen.lock().unwrap().last().unwrap().clone();
    let visited = last
        .results
        .iter()
        .filter(|result| result.kind == "history")
        .count();
    assert!(
        visited >= 2,
        "a page the user actually visited must still be offered: {:?}",
        last.results
            .iter()
            .map(|result| (&result.kind, &result.title))
            .collect::<Vec<_>>()
    );
}

#[test]
fn shortcut_writes_and_projections_omit_retired_entries() {
    use zephium_core::search::ShortcutRegistry;
    let store = Arc::new(FakeStore::default());
    let (mut shell, _, _) = setup_with(store.clone());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let sink = seen.clone();
    shell.emit = Box::new(move |projection| {
        if let Projection::UiCommand(command) = projection {
            sink.lock().unwrap().push(command);
        }
    });
    let mut entries = ShortcutRegistry::default().entries().to_vec();
    entries[0].enabled = false;
    let expected = serde_json::to_string(&entries).unwrap();
    let mut retired = entries[0].clone();
    retired.id = "npm".into();
    entries.push(retired);
    let raw = serde_json::to_string(&entries).unwrap();
    shell.operation_set_app_setting("search.shortcuts".into(), raw);
    assert_eq!(
        store.app_setting("search.shortcuts"),
        Some(expected.clone())
    );
    assert_eq!(
        *seen.lock().unwrap(),
        vec![format!("preference.search.shortcuts={expected}")]
    );
    assert!(shell.search.shortcuts.get("npm").is_none());
    assert!(!shell.search.shortcuts.entries()[0].enabled);
    shell.operation_set_app_setting("search.shortcuts".into(), "not json".into());
    assert_eq!(store.app_setting("search.shortcuts"), Some(expected));
    assert_eq!(seen.lock().unwrap().len(), 1);
}

#[test]
fn near_limit_shortcut_write_remains_readable() {
    use zephium_core::search::{ShortcutRegistry, MAX_SHORTCUT_SETTINGS_BYTES};
    let mut entries: Vec<_> = (0..8)
        .map(|index| {
            serde_json::json!({
                "id": format!("custom:near-limit-{index}"),
                "name": "Near limit",
                "keywords": [format!("near{index}")],
                "search_url": format!("https://example.com/{}?q={{query}}", "s".repeat(2018)),
                "home_url": format!("https://example.com/{}", "h".repeat(2028)),
                "domain": "example.com",
                "enabled": false
            })
        })
        .collect();
    let excess = serde_json::to_string(&entries).unwrap().len() - (MAX_SHORTCUT_SETTINGS_BYTES - 1);
    let home = entries.last_mut().unwrap()["home_url"]
        .as_str()
        .unwrap()
        .to_owned();
    entries.last_mut().unwrap()["home_url"] = home[..home.len() - excess].into();
    let raw = serde_json::to_string(&entries).unwrap();
    assert_eq!(raw.len(), MAX_SHORTCUT_SETTINGS_BYTES - 1);
    let registry = ShortcutRegistry::from_setting(&raw).unwrap();
    let store = Arc::new(FakeStore::default());
    let (mut shell, _, _) = setup_with(store.clone());
    shell.operation_set_app_setting("search.shortcuts".into(), raw);
    let saved = store.app_setting("search.shortcuts").unwrap();
    assert!(saved.len() <= MAX_SHORTCUT_SETTINGS_BYTES);
    assert_eq!(
        ShortcutRegistry::from_setting(&saved).unwrap().entries(),
        registry.entries()
    );
    assert_eq!(shell.search.shortcuts.entries(), registry.entries());
}

#[test]
fn shortcuts_drive_typed_navigation_and_search_answers_after_settings_reload() {
    use zephium_core::search::ShortcutRegistry;
    let store = Arc::new(FakeStore::default());
    let mut entries = ShortcutRegistry::default().entries().to_vec();
    entries
        .iter_mut()
        .find(|entry| entry.id == "youtube")
        .unwrap()
        .keywords = vec!["video".into()];
    let stored = serde_json::to_string(&entries).unwrap();
    let (mut shell, _, _) = setup_with(store.clone());
    shell.handle(Command::Bootstrap);
    shell.operation_set_app_setting("search.shortcuts".into(), stored.clone());
    assert_eq!(store.app_setting("search.shortcuts"), Some(stored));
    drop(shell);
    let (seen, emit) = search_sink();
    let engine = Arc::new(FakeEngine::default());
    let mut shell = Shell::new_with_failure(
        engine.clone(),
        store.clone(),
        Arc::new(ImmediateAllowAllCompiler),
        Box::new(|_| {}),
        Arc::new(FakeChrome),
        emit,
    );
    shell.handle(Command::SetWindowSize(Size::new(1200.0, 800.0)));
    shell.handle(Command::Bootstrap);
    let id = shell.windows.focused().unwrap().active.unwrap();
    for (input, query) in [("video cats", "cats"), ("dogs !video", "dogs")] {
        shell.handle(Command::Navigate {
            id,
            input: input.into(),
        });
        let expected = format!("https://www.youtube.com/results?search_query={query}");
        assert!(engine
            .calls()
            .iter()
            .filter_map(|call| {
                call.strip_prefix(&format!("navigate {id} "))
                    .or_else(|| call.strip_prefix(&format!("create {id} ")))
                    .and_then(|rest| rest.split(' ').next())
            })
            .any(|url| url == expected));
        shell.handle(Command::Search(input.into()));
        let answer = seen.lock().unwrap().last().unwrap().clone();
        assert_eq!(answer.shortcut.as_deref(), Some("youtube"));
        let row = answer
            .results
            .iter()
            .find(|row| row.kind == "search")
            .unwrap();
        assert_eq!(row.title, query);
        assert_eq!(row.detail, "YouTube");
    }
    shell.handle(Command::Search("video ".into()));
    let answer = seen.lock().unwrap().last().unwrap().clone();
    assert!(
        matches!(&answer.results[0].action, SearchAction::OpenUrl { url } if url == "https://www.youtube.com/")
    );
    shell.operation_set_app_setting("search.shortcuts".into(), "".into());
    assert!(shell
        .search
        .shortcuts
        .get("youtube")
        .unwrap()
        .keywords
        .contains(&"yt".into()));
    assert_eq!(store.app_setting("search.engine"), None);
    let before = shell.search.shortcuts.entries().to_vec();
    shell.operation_set_app_setting("search.shortcuts".into(), "{bad}".into());
    assert_eq!(shell.search.shortcuts.entries(), before);
}

#[test]
fn the_desk_field_offers_no_blank_tab_or_command_for_a_letter() {
    let (mut shell, _, _, seen) = super::home::home_shell(Ok(crate::home::MapKind::Place));
    let last = |seen: &super::home::Seen| {
        seen.lock()
            .unwrap()
            .iter()
            .rev()
            .find_map(|projection| match projection {
                Projection::Search(results) => Some(results.clone()),
                _ => None,
            })
            .unwrap()
    };
    for (at, query) in ["n", "nv", "nvidia"].into_iter().enumerate() {
        scoped_search(&mut shell, query, &format!("letter-{at}"), true);
        let kinds: Vec<_> = last(&seen)
            .results
            .iter()
            .map(|row| row.kind.clone())
            .collect();
        assert_eq!(kinds, ["search"], "{query}: {kinds:?}");
    }
    scoped_search(&mut shell, "sett", "words", false);
    assert!(last(&seen).results.iter().any(|row| row.kind == "command"
        && matches!(&row.action, SearchAction::RunCommand { id } if id == "browser.settings")));
}
