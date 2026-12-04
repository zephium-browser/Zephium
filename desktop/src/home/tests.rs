use super::results::{Budgets, MAX_RESULTS_REREADS, RESULTS_READ_TIMEOUT};
use super::*;
use zephium_app::home::{HomePage, ResultsDocument, ResultsRefusal};
use zephium_core::home::{PageRow, Search};
use zephium_core::ids::{ItemId, SpaceId};
use zephium_core::ports::engine::PageHtml;
use zephium_core::search::SearchEngine;
use zephium_map::session::Failure;
use zephium_map_driver::wire::{MapAlso, MapAlsoKind, MapEntry, MapNetwork, MapNotes, MapPlace};
use zephium_map_driver::{Reading, ResultsPage, ResultsSource};

fn place(seq: u32, slot: u8, title: &str) -> MapChange {
    MapChange::Place {
        seq,
        slot,
        place: MapPlace {
            title: title.into(),
            site: "Acme".into(),
            host: "acme.example".into(),
            sections: vec![entry(
                "aaaaaaaaaaaaaaaa",
                vec![entry("bbbbbbbbbbbbbbbb", Vec::new())],
            )],
            focus: None,
            social: vec![MapNetwork::GitHub],
            notes: MapNotes::default(),
        },
        stale: false,
        confidence: wire::MapConfidence::High,
        complete: true,
    }
}

fn entry(id: &str, children: Vec<MapEntry>) -> MapEntry {
    MapEntry {
        id: id.into(),
        tier: wire::MapTier::Primary,
        label: "Pricing".into(),
        role: None,
        group: None,
        off_site: false,
        menu_only: false,
        open: false,
        host: None,
        path: "/pricing".into(),
        read: None,
        children,
        more: false,
    }
}

fn first_layer(seq: u32, also: usize) -> MapChange {
    MapChange::FirstLayer {
        seq,
        official: None,
        social: Vec::new(),
        organic: 3,
        also: (0..also)
            .map(|index| MapAlso {
                title: format!("Also {index}"),
                host: "other.example".into(),
                kind: MapAlsoKind::Page,
            })
            .collect(),
    }
}

fn end(seq: u32) -> MapChange {
    MapChange::End {
        seq,
        outcome: wire::MapOutcome::Done,
        elapsed_ms: 10,
    }
}

#[test]
fn a_map_keeps_the_newest_change_of_each_kind_in_the_order_sent() {
    let mut folded = Folded::default();
    assert!(folded.fold(&first_layer(1, 0)));
    assert!(folded.fold(&place(2, 0, "Acme")));
    assert!(folded.fold(&place(3, 1, "Other")));
    assert!(folded.fold(&place(4, 0, "Acme again")));
    assert!(
        !folded.fold(&place(4, 0, "a repeat")),
        "a sequence is kept once"
    );
    assert!(
        !folded.fold(&first_layer(2, 1)),
        "an older change never wins"
    );
    assert!(!folded.ended());
    assert!(folded.fold(&end(5)));
    assert!(folded.ended());
    let seqs: Vec<u32> = folded.changes().iter().map(MapChange::seq).collect();
    assert_eq!(seqs, vec![1, 3, 4, 5]);
    assert_eq!(folded.seq(), Some(5));
    assert!(matches!(
        &folded.changes()[2],
        MapChange::Place { place, .. } if place.title == "Acme again"
    ));
    assert!(folded.fold(&place(9, 7, "no such slot")));
    assert_eq!(
        folded.changes().len(),
        4,
        "a slot the map has not is never kept"
    );
}

#[test]
fn every_page_a_map_offers_is_resolved_once_and_outlives_its_driver() {
    let mut targets = Targets::default();
    let lookup = |slot: u8, target: &MapTarget| -> Option<tauri::Url> {
        let path = match target {
            MapTarget::Destination { .. } | MapTarget::Sub { .. } => return None,
            MapTarget::Entry { id } if id == "bbbbbbbbbbbbbbbb" => return None,
            MapTarget::Entry { id } => format!("entry/{id}"),
            MapTarget::Site => "site".into(),
            MapTarget::Social { .. } => "social".into(),
            MapTarget::Also { index } => format!("also/{index}"),
        };
        tauri::Url::parse(&format!("https://slot{slot}.example/{path}")).ok()
    };
    targets.resolve(&place(1, 0, "Acme"), lookup);
    targets.resolve(&first_layer(2, 2), lookup);
    let entry = MapTarget::Entry {
        id: "aaaaaaaaaaaaaaaa".into(),
    };
    assert_eq!(
        targets.get(0, &entry).unwrap().as_str(),
        "https://slot0.example/entry/aaaaaaaaaaaaaaaa"
    );
    assert_eq!(targets.get(1, &entry), None, "a page belongs to its slot");
    assert_eq!(
        targets.get(
            0,
            &MapTarget::Entry {
                id: "bbbbbbbbbbbbbbbb".into()
            }
        ),
        None,
        "a page the map offers no address for stays closed"
    );
    assert!(targets.get(0, &MapTarget::Site).is_some());
    assert!(targets
        .get(
            0,
            &MapTarget::Social {
                network: MapNetwork::GitHub
            }
        )
        .is_some());
    assert!(targets.get(1, &MapTarget::Also { index: 1 }).is_some());
    assert_eq!(targets.get(0, &MapTarget::Also { index: 2 }), None);

    targets.resolve(
        &MapChange::PlaceFailed {
            seq: 3,
            slot: 0,
            failure: wire::MapFailure::Unavailable,
        },
        lookup,
    );
    assert_eq!(targets.get(0, &entry), None);
    assert!(targets.get(0, &MapTarget::Also { index: 0 }).is_some());
    assert_eq!(entry_of(&entry), "aaaaaaaaaaaaaaaa");
    assert!(entry_of(&MapTarget::Social {
        network: MapNetwork::GitHub
    })
    .starts_with("social-"));
}

fn records(title: &str, host: &str, text: &str) -> HomeRecords {
    let profile = ProfileId::generate();
    let space = SpaceId::generate();
    let tab = ItemId::generate();
    HomeRecords {
        desk: None,
        unsaved: Vec::new(),
        profile,
        space,
        searches: vec![Search {
            id: SearchId(0x1f),
            text: text.into(),
            at_ms: 1_700_000_000_000,
            kind: SearchKind::Place,
            engine: SearchEngine::default(),
            profile,
            space,
            map: Some(MapId(7)),
            results: Some(tab),
            results_url: Some("https://duckduckgo.com/?q=acme".into()),
            results_seen: false,
            pages: Vec::new(),
        }],
        pages: vec![vec![HomePage {
            tab: Some(tab),
            row: Some(PageRow {
                slot: 0,
                entry: "aaaaaaaaaaaaaaaa".into(),
            }),
            open: true,
            title: title.into(),
            host: host.into(),
            picture: None,
        }]],
        marks: Vec::new(),
    }
}

fn idle_host() -> Arc<Host> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    Host::new(
        Arc::new(|_| true),
        Arc::new(|_, _| {}),
        runtime.handle().clone(),
        None,
    )
}

#[test]
fn a_snapshot_names_no_address_whatever_the_pages_call_themselves() {
    let host = idle_host();
    let hostile = [
        (
            "Visit https://evil.example/login now",
            "WWW.Acme.Example.",
            "acme",
        ),
        (
            "<script>x</script>\u{202e}Title\n\twith\u{0}breaks",
            "evil.example/path",
            "acme\nhttp://x",
        ),
        ("www.phish.example", "a b", "q=1 ://"),
    ];
    for (title, host_name, text) in hostile {
        let shot = snapshot(&host, records(title, host_name, text), &Default::default());
        let json = serde_json::to_string(&shot).unwrap();
        let page = &shot.searches[0].pages[0];
        assert!(!page.title.contains('\n') && !page.title.contains('\u{0}'));
        assert!(!json.contains("duckduckgo.com"), "{json}");
        if text.contains("://") || text.contains("http") {
            continue;
        }
        assert!(!json.contains("http"), "{json}");
        assert!(!json.contains("://"), "{json}");
    }
    let shot = snapshot(
        &host,
        records("Acme pricing", "WWW.Acme.Example.", "acme"),
        &Default::default(),
    );
    assert_eq!(shot.searches[0].engine, SearchEngine::default());
    let json = serde_json::to_value(&shot).unwrap();
    assert_eq!(json["searches"][0]["engine"], "duckduckgo");
    let mut custom = records("Acme pricing", "acme.example", "acme");
    custom.searches[0].engine = SearchEngine::Custom;
    custom.searches[0].results_url = Some("https://search.example/find?q=acme".into());
    let json = serde_json::to_string(&snapshot(&host, custom, &Default::default())).unwrap();
    assert!(json.contains("\"engine\":\"custom\""), "{json}");
    assert!(
        !json.contains("search.example") && !json.contains("://") && !json.contains("http"),
        "{json}"
    );
    assert_eq!(shot.searches[0].pages[0].host, "acme.example");
    assert_eq!(shot.searches[0].pages[0].title, "Acme pricing");
    assert!(shot.searches[0].results_open);
    assert_eq!(shot.searches[0].map, None, "a map the host no longer has");
    assert_eq!(shot.searches[0].id, "000000000000001f");
}

#[test]
fn all_searches_except_instant_answers_are_maps() {
    assert_eq!(map_kind("stripe"), Ok(MapKind::Place));
    assert_eq!(map_kind("figma versus sketch"), Ok(MapKind::Compare));
    for words in ["how", "or stripe", "best books about typography"] {
        assert_eq!(map_kind(words), Ok(MapKind::Destinations));
    }
    for words in [
        "2 + 2",
        "example.com/path",
        "file:///private/test",
        "",
        &"x".repeat(5000),
    ] {
        assert_eq!(map_kind(words), Err(MapRefusal::NotAMap), "{words:?}");
    }
    let host = idle_host();
    let start = MapStart {
        custom_template: String::new(),
        map: MapId(1),
        search: SearchId(1),
        window: 1,
        profile: ProfileId::generate(),
        private: false,
        engine: SearchEngine::default(),
        query: "stripe".into(),
        page: None,
    };
    assert_eq!(
        HostPort(host).start(start),
        Err(MapRefusal::Unavailable),
        "nothing to read pages through"
    );
}

struct Offline;
impl zephium_map_driver::Fetcher for Offline {
    fn fetch(
        &self,
        _: zephium_map_driver::FetchRequest,
    ) -> Reading<Result<zephium_map::session::FetchResult, Failure>> {
        Box::pin(async { Err(Failure::Unavailable) })
    }
}

#[test]
fn a_full_window_refuses_a_map_until_one_has_finished() {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let never: Dispatch = Arc::new(|_| false);
    let mut maps = HashMap::new();
    for id in 1..=MAX_LIVE_MAPS_PER_WINDOW as u64 {
        assert!(Host::make_room(&mut maps, 1));
        let io = Io {
            results: Arc::new(source(never.clone(), RESULTS_READ_TIMEOUT)),
            fetch: Arc::new(Offline),
            memo: Arc::new(MemoryMemo::new()),
            clock: Arc::new(SystemClock::new()),
        };
        let request = MapRequest {
            query: "stripe".into(),
            engine: SearchEngine::DuckDuckGo,
            session_id: id,
            profile: "p".into(),
            private: false,
            page: None,
        };
        let (driver, _changes) = Driver::start(request, io, runtime.handle()).unwrap();
        maps.insert(
            MapId(id),
            LiveMap {
                private: false,
                spread: false,
                search: SearchId(id),
                window: 1,
                profile: ProfileId::generate(),
                driver: Some(driver),
                folded: Folded::default(),
                targets: Targets::default(),
                ledger: Arc::default(),
                media: None,
            },
        );
    }
    assert!(!Host::make_room(&mut maps, 1), "four maps still running");
    assert!(Host::make_room(&mut maps, 2), "another window has room");
    maps.get_mut(&MapId(2)).unwrap().folded.fold(&end(1));
    maps.get_mut(&MapId(3)).unwrap().folded.fold(&end(1));
    assert!(Host::make_room(&mut maps, 1));
    assert!(
        maps[&MapId(2)].driver.is_none(),
        "the oldest finished map gives way"
    );
    assert!(maps[&MapId(3)].driver.is_some());
    assert_eq!(maps.len(), MAX_LIVE_MAPS_PER_WINDOW, "its view stays");
}

type Answers = Arc<Mutex<Vec<Result<ResultsDocument, ResultsRefusal>>>>;

/// A shell that answers each read with the next canned answer and records
/// the commands it was sent.
fn shell(answers: Answers, sent: Arc<Mutex<Vec<&'static str>>>) -> Dispatch {
    let unanswered = Arc::new(Mutex::new(Vec::new()));
    Arc::new(move |command| {
        let Command::Home(command) = command else {
            return false;
        };
        let (name, done) = match *command {
            HomeCommand::ReadResults { ready, done, .. } => {
                ready.finish(());
                ("results", Some(done))
            }
            HomeCommand::ReadAgain { done, .. } => ("again", Some(done)),
            HomeCommand::ReadAbandoned { .. } => ("abandoned", None),
            _ => ("other", None),
        };
        sent.lock().unwrap().push(name);
        if let Some(done) = done {
            let mut answers = answers.lock().unwrap();
            if answers.is_empty() {
                unanswered.lock().unwrap().push(done);
            } else {
                done.finish(answers.remove(0));
            }
        }
        true
    })
}

fn document(html: &str) -> Result<ResultsDocument, ResultsRefusal> {
    Ok(ResultsDocument {
        url: tauri::Url::parse("https://duckduckgo.com/?q=acme").unwrap(),
        html: PageHtml(html.into()),
        truncated: false,
    })
}

fn source(dispatch: Dispatch, timeout: Duration) -> ShellResults {
    ShellResults {
        desk: None,
        dispatch,
        map: MapId(3),
        engine: SearchEngine::DuckDuckGo,
        query: "acme".into(),
        budgets: Budgets {
            read: timeout,
            interval: Duration::from_millis(1),
            ..Budgets::default()
        },
        stats: Arc::default(),
    }
}

fn run<T>(future: impl std::future::Future<Output = T>) -> T {
    tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap()
        .block_on(future)
}

#[test]
fn a_results_page_is_read_again_until_it_has_drawn_its_results() {
    let drawn = "<main><article><h2><a href='https://acme.com/'>Acme</a></h2></article></main>";
    let answers: Answers = Arc::new(Mutex::new(vec![
        document("<main></main>"),
        document("<main><p>Loading…</p></main>"),
        document(drawn),
    ]));
    let sent = Arc::new(Mutex::new(Vec::new()));
    let results = source(shell(answers, sent.clone()), RESULTS_READ_TIMEOUT);
    let url = tauri::Url::parse("https://duckduckgo.com/?q=acme").unwrap();
    let page = run(results.load(url.clone())).unwrap();
    assert_eq!(page.html, drawn);
    assert_eq!(
        *sent.lock().unwrap(),
        vec!["results", "again", "again", "abandoned"]
    );

    // A page that says it has nothing, or asks for consent, is final.
    let answers: Answers = Arc::new(Mutex::new(vec![document(
        "<main><p>No results found for acme.</p></main>",
    )]));
    let sent = Arc::new(Mutex::new(Vec::new()));
    let results = source(shell(answers, sent.clone()), RESULTS_READ_TIMEOUT);
    assert!(run(results.load(url.clone())).is_ok());
    assert_eq!(*sent.lock().unwrap(), vec!["results", "abandoned"]);

    let answers: Answers = Arc::new(Mutex::new(vec![Err(ResultsRefusal::Redirected)]));
    let results = source(shell(answers, Arc::default()), RESULTS_READ_TIMEOUT);
    assert_eq!(run(results.load(url.clone())).err(), Some(Failure::Consent));

    let answers: Answers = Arc::new(Mutex::new(vec![Err(ResultsRefusal::Unknown)]));
    let results = source(shell(answers, Arc::default()), RESULTS_READ_TIMEOUT);
    assert_eq!(run(results.load(url)).err(), Some(Failure::Unavailable));
}

#[test]
fn an_unanswered_read_times_out_and_tells_the_shell() {
    let sent = Arc::new(Mutex::new(Vec::new()));
    let results = source(
        shell(Arc::default(), sent.clone()),
        Duration::from_millis(20),
    );
    let url = tauri::Url::parse("https://duckduckgo.com/?q=acme").unwrap();
    assert_eq!(run(results.load(url)).err(), Some(Failure::Timeout));
    assert_eq!(*sent.lock().unwrap(), vec!["results", "abandoned"]);

    let refused: Dispatch = Arc::new(|_| false);
    let results = source(refused, RESULTS_READ_TIMEOUT);
    let url = tauri::Url::parse("https://duckduckgo.com/?q=acme").unwrap();
    assert_eq!(run(results.load(url)).err(), Some(Failure::Unavailable));
}

#[test]
fn two_identical_loading_draws_can_still_hydrate() {
    let answers = Arc::new(Mutex::new(vec![
        document("<main><p>Loading…</p><script>change(1)</script></main>"),
        document("<main><p>Loading…</p><script>change(2)</script></main>"),
        document("<main><article><h2><a href='https://acme.com/'>Acme</a></h2></article></main>"),
    ]));
    let sent = Arc::new(Mutex::new(Vec::new()));
    let results = source(shell(answers, sent.clone()), RESULTS_READ_TIMEOUT);
    let url = tauri::Url::parse("https://duckduckgo.com/?q=acme").unwrap();
    assert!(run(results.load(url)).is_ok());
    assert_eq!(
        *sent.lock().unwrap(),
        ["results", "again", "again", "abandoned"]
    );
    let stats = results.stats.lock().unwrap();
    assert_eq!((stats.asked, stats.answered, stats.rereads), (3, 3, 2));
}

#[test]
fn changing_draws_stop_at_the_retry_limit() {
    let answers = Arc::new(Mutex::new(
        (0..=MAX_RESULTS_REREADS)
            .map(|n| document(&format!("<main><p>Loading {n}</p></main>")))
            .collect(),
    ));
    let sent = Arc::new(Mutex::new(Vec::new()));
    let results = source(shell(answers.clone(), sent), RESULTS_READ_TIMEOUT);
    let url = tauri::Url::parse("https://duckduckgo.com/?q=acme").unwrap();
    assert!(run(results.load(url)).is_ok());
    assert!(answers.lock().unwrap().is_empty());
    let stats = results.stats.lock().unwrap();
    assert_eq!(stats.rereads, MAX_RESULTS_REREADS);
    assert_eq!(stats.asked, MAX_RESULTS_REREADS + 1);
}

#[test]
fn a_native_refusal_returns_its_class_without_waiting_or_retrying() {
    use zephium_core::ports::engine::DocumentReadRefusal;

    let answers = Arc::new(Mutex::new(vec![Err(ResultsRefusal::Document(
        DocumentReadRefusal::CallbackDropped,
    ))]));
    let sent = Arc::new(Mutex::new(Vec::new()));
    let results = source(shell(answers, sent.clone()), RESULTS_READ_TIMEOUT);
    let url = tauri::Url::parse("https://duckduckgo.com/?q=acme").unwrap();
    assert_eq!(run(results.load(url)).err(), Some(Failure::Unavailable));
    assert_eq!(*sent.lock().unwrap(), ["results", "abandoned"]);
    let stats = results.stats.lock().unwrap();
    assert_eq!((stats.asked, stats.answered, stats.rereads), (1, 0, 0));
    assert_eq!(stats.dropped, [("callback_dropped", 1)].into());
}

#[test]
fn load_and_read_timeouts_have_independent_budgets() {
    let url = tauri::Url::parse("https://duckduckgo.com/?q=acme").unwrap();
    let retained = Arc::new(Mutex::new(Vec::new()));
    let silent: Dispatch = Arc::new(move |command| {
        retained.lock().unwrap().push(command);
        true
    });
    let mut results = source(silent, RESULTS_READ_TIMEOUT);
    results.budgets.load = Duration::from_millis(20);
    assert_eq!(run(results.load(url.clone())).err(), Some(Failure::Timeout));
    {
        let stats = results.stats.lock().unwrap();
        assert_eq!(stats.asked, 0);
        assert_eq!(stats.dropped, [("load_timeout", 1)].into());
    }

    let slow: Dispatch = Arc::new(move |command| {
        if let Command::Home(command) = command {
            if let HomeCommand::ReadResults { ready, done, .. } = *command {
                tokio::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(25)).await;
                    ready.finish(());
                    tokio::time::sleep(Duration::from_secs(1)).await;
                    done.finish(document("<main></main>"));
                });
            }
        }
        true
    });
    let results = source(slow, Duration::from_millis(10));
    assert_eq!(run(results.load(url)).err(), Some(Failure::Timeout));
    let stats = results.stats.lock().unwrap();
    assert_eq!(stats.asked, 1);
    assert_eq!(stats.dropped, [("read_timeout", 1)].into());
}

#[test]
fn a_retry_cannot_start_after_the_read_budget() {
    let answers = Arc::new(Mutex::new(vec![document("<main></main>")]));
    let sent = Arc::new(Mutex::new(Vec::new()));
    let mut results = source(shell(answers, sent.clone()), Duration::from_millis(250));
    results.budgets.interval = Duration::from_secs(1);
    let url = tauri::Url::parse("https://duckduckgo.com/?q=acme").unwrap();
    assert_eq!(run(results.load(url)).err(), Some(Failure::Timeout));
    assert_eq!(*sent.lock().unwrap(), ["results", "abandoned"]);
    assert_eq!(
        results.stats.lock().unwrap().dropped,
        [("retry_timeout", 1)].into()
    );
}

#[test]
fn malformed_ids_never_name_a_search() {
    for raw in [
        "",
        "1f",
        "000000000000001F",
        "0000000000000000",
        "000000000000001f0",
        "zzzzzzzzzzzzzzzz",
    ] {
        assert_eq!(search_id(raw), None, "{raw:?}");
    }
    assert_eq!(search_id("000000000000001f"), Some(SearchId(0x1f)));
    for host in ["", "a b", "evil.example/path", "x:y", &"a".repeat(300)] {
        assert_eq!(shown_host(host), "", "{host:?}");
    }
}

#[test]
fn the_frame_listens_for_every_home_event_by_name() {
    let events = crate::frame_sources::SRC_SHARED_IPC_NATIVE_EVENTS_TS;
    for name in [EVENT_HOME_MAP_CHANGED, EVENT_HOME_CHANGED, EVENT_HOME_SHOW] {
        assert!(events.contains(&format!("\"{name}\"")), "{name}");
    }
}

#[test]
fn only_the_main_window_may_ask_for_home() {
    assert!(caller_allowed(HOME_POLICY, MAIN_LABEL));
    for label in [
        crate::overlay::PANEL_LABEL,
        "mini-1",
        "01M83E1GK2ZKG7ZHYG7HSW1VC0",
        "content",
        "",
    ] {
        assert!(!caller_allowed(HOME_POLICY, label), "{label:?}");
    }
    let source = include_str!("../home.rs");
    for (module, expected) in [(source, 11), (include_str!("reading.rs"), 4)] {
        let commands: Vec<&str> = module.split("#[tauri::command]").skip(1).collect();
        assert_eq!(commands.len(), expected);
        for command in commands {
            let body = &command[..command.find("\n}\n").unwrap()];
            assert!(
                body.contains("authorize(&caller, HOME_POLICY,")
                    || body.contains("home_intent(")
                    || body.contains("open_target(&caller, &app, &shell,"),
                "{body}"
            );
        }
    }
    assert!(source.contains("if !authorize(caller, HOME_POLICY, \"home_open_target\") {"));
    assert!(source.contains("if !authorize(caller, HOME_POLICY, name) {"));
    assert_eq!(source.matches("CallerPolicy::").count(), 1);
}

#[test]
fn a_persisted_page_row_cannot_project_its_address_as_an_entry() {
    use zephium_core::home::PageRow;
    for entry in ["https://example.com/?text=sensitive", "../file", ""] {
        let row = PageRow {
            slot: 0,
            entry: entry.into(),
        };
        assert_eq!(super::shown_row(Some(&row)), (None, None));
    }
    let row = PageRow {
        slot: SLOTS - 1,
        entry: "a".repeat(zephium_core::work::desk::MAX_DESK_ROW_ENTRY_BYTES),
    };
    assert_eq!(super::shown_row(Some(&row)).0, Some(SLOTS - 1));
    let too_long = PageRow {
        slot: row.slot,
        entry: format!("{}a", row.entry),
    };
    assert_eq!(super::shown_row(Some(&too_long)), (None, None));
}

#[test]
fn a_malformed_request_names_no_search_and_no_entry() {
    let search = "000000000000001f";
    let entry = "0123456789abcdef";
    let named = Some(SearchId(0x1f));
    let at = |id: &str| MapTarget::Entry { id: id.into() };
    assert_eq!(target_request(search, 0, &at(entry)), named);
    assert_eq!(target_request(search, 1, &MapTarget::Site), named);
    assert_eq!(
        target_request(
            search,
            0,
            &MapTarget::Also {
                index: (wire::MAX_ALSO - 1) as u8
            }
        ),
        named
    );
    let long_search = format!("{search}0");
    let long_entry = format!("{entry}0");
    for (search, slot, target) in [
        (long_search.as_str(), 0, at(entry)),
        ("000000000000001F", 0, at(entry)),
        ("0000000000000000", 0, at(entry)),
        (search, SLOTS, at(entry)),
        (search, u8::MAX, MapTarget::Site),
        (search, 0, at(&long_entry)),
        (search, 0, at("0123456789ABCDEF")),
        (search, 0, at("0123456789abcdeg")),
        (search, 0, at("")),
        (
            search,
            0,
            MapTarget::Also {
                index: wire::MAX_ALSO as u8,
            },
        ),
    ] {
        assert_eq!(target_request(search, slot, &target), None, "{target:?}");
    }

    assert_eq!(inside_request(search, 1, entry), Ok(SearchId(0x1f)));
    for (search, slot, entry, refusal) in [
        (
            long_search.as_str(),
            0,
            entry,
            HomeInsideRefusalV1::SearchUnknown,
        ),
        (
            "not a search id!",
            0,
            entry,
            HomeInsideRefusalV1::SearchUnknown,
        ),
        (search, SLOTS, entry, HomeInsideRefusalV1::UnknownEntry),
        (
            search,
            0,
            long_entry.as_str(),
            HomeInsideRefusalV1::UnknownEntry,
        ),
        (
            search,
            0,
            "0123456789ABCDEF",
            HomeInsideRefusalV1::UnknownEntry,
        ),
    ] {
        assert_eq!(inside_request(search, slot, entry), Err(refusal));
    }
}

#[test]
fn a_private_search_asks_the_driver_for_a_private_map() {
    for private in [false, true] {
        let request = map_request(&MapStart {
            custom_template: String::new(),
            map: MapId(7),
            search: SearchId(9),
            window: 1,
            profile: ProfileId::generate(),
            private,
            engine: SearchEngine::default(),
            query: "coffee near shibuya".into(),
            page: None,
        });
        assert_eq!(request.private, private);
        assert_eq!(request.session_id, 7);
    }
}

#[test]
fn the_show_event_names_the_row_only_when_there_is_one() {
    let row = HomeShowV1 {
        search: "000000000000001f".into(),
        slot: Some(1),
        entry: Some("0123456789abcdef".into()),
    };
    assert_eq!(
        serde_json::to_value(&row).unwrap(),
        serde_json::json!({"search": "000000000000001f", "slot": 1, "entry": "0123456789abcdef"})
    );
    let title = HomeShowV1 {
        search: "000000000000001f".into(),
        slot: None,
        entry: None,
    };
    assert_eq!(
        serde_json::to_value(&title).unwrap(),
        serde_json::json!({"search": "000000000000001f", "slot": null, "entry": null})
    );
}

fn destinations(seq: u32, count: u8, official: u8) -> MapChange {
    MapChange::Destinations {
        seq,
        destinations: (0..count)
            .map(|rank| wire::MapDestination {
                id: format!("{rank:016x}"),
                rank,
                kind: wire::MapKind::Page,
                title: format!("Page {rank}"),
                host: format!("site{rank}.example"),
                site: format!("Site {rank}"),
                official: rank == official,
                snippet: Some("a long snippet".into()),
                subpages: vec![wire::MapSub {
                    id: "00000000000000aa".into(),
                    label: "Docs".into(),
                }],
            })
            .collect(),
        more: true,
    }
}

fn glance(seq: u32, rank: u8) -> MapChange {
    MapChange::Glance {
        seq,
        id: format!("{rank:016x}"),
        glance: wire::MapGlance {
            title: Some(format!("Headline {rank}")),
            site: None,
            text: Some("the page's opening paragraph".into()),
            text_source: wire::MapTextSource::Lead,
            published: Some("2026-01-02".into()),
            author: Some("someone".into()),
            kind: None,
            facts: vec![wire::MapFact::InStock { value: true }],
            picture: true,
            readable: true,
            social: vec![MapNetwork::GitHub],
        },
    }
}

#[test]
fn a_folded_map_keeps_its_first_destinations_bare_their_headlines_and_its_end() {
    let mut folded = Folded::default();
    folded.fold(&first_layer(1, 3));
    folded.fold(&place(2, 0, "Acme"));
    folded.fold(&destinations(3, 12, 9));
    for rank in 0..12 {
        folded.fold(&glance(4 + u32::from(rank), rank));
    }
    folded.fold(&end(20));
    let light = folded
        .light()
        .expect("a map naming destinations has a light form");
    assert!(light.windows(2).all(|pair| pair[0].seq() < pair[1].seq()));
    assert!(!light
        .iter()
        .any(|change| matches!(change, MapChange::Place { .. })));
    let Some(MapChange::Destinations {
        destinations, more, ..
    }) = light
        .iter()
        .find(|change| matches!(change, MapChange::Destinations { .. }))
    else {
        panic!("its destinations are kept");
    };
    let ranks: Vec<u8> = destinations.iter().map(|d| d.rank).collect();
    assert_eq!(
        ranks,
        vec![0, 1, 2, 3, 9],
        "the official site stays wherever it ranks"
    );
    assert!(!more);
    assert!(destinations
        .iter()
        .all(|d| d.snippet.is_none() && d.subpages.is_empty()));
    let glances: Vec<&wire::MapGlance> = light
        .iter()
        .filter_map(|change| match change {
            MapChange::Glance { glance, .. } => Some(glance),
            _ => None,
        })
        .collect();
    assert_eq!(glances.len(), 5, "only the kept destinations' glances");
    assert!(glances.iter().all(|g| g.title.is_some()
        && g.text.is_none()
        && g.facts.is_empty()
        && g.social.is_empty()
        && g.author.is_none()));
    assert!(light.iter().any(|change| matches!(
        change,
        MapChange::FirstLayer { also, social, organic: 3, .. } if also.is_empty() && social.is_empty()
    )));
    assert!(matches!(light.last(), Some(MapChange::End { seq: 20, .. })));
    assert!(
        serde_json::to_string(&light).unwrap().len() * 3
            < serde_json::to_string(&folded.changes()).unwrap().len()
    );

    let mut place_only = Folded::default();
    place_only.fold(&place(1, 0, "Acme"));
    assert!(
        place_only.light().is_none(),
        "a map without destinations is sent whole"
    );
}

#[test]
fn a_snapshot_sends_open_and_running_maps_whole_and_folded_finished_ones_light() {
    let host = idle_host();
    let mut done = live(1, None);
    done.folded.fold(&destinations(1, 8, 0));
    done.folded.fold(&end(2));
    host.maps().insert(MapId(1), done);
    let light = host.view(MapId(1), true).unwrap();
    assert!(light.light);
    assert_eq!(
        light.seq,
        Some(2),
        "a light map still names the seq it stands at"
    );
    let whole = host.view(MapId(1), false).unwrap();
    assert!(!whole.light);
    assert_eq!(whole.changes.len(), 2);
    let json = serde_json::to_value(&whole).unwrap();
    assert!(
        json.get("light").is_none(),
        "a whole map says nothing of it"
    );
    assert!(host.view(MapId(9), true).is_none());

    let ids = [
        "zz".to_owned(),
        SearchId(3).to_string(),
        SearchId(4).to_string(),
    ];
    let open = open_maps(Some(&ids));
    assert_eq!(open.len(), 2, "a malformed id names no search");
    let many: Vec<String> = (0..20).map(|n| SearchId(n).to_string()).collect();
    assert_eq!(open_maps(Some(&many)).len(), MAX_OPEN_MAPS);
    assert!(open_maps(None).is_empty());
}

fn live_runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap()
}

fn live(search: u64, driver: Option<Driver>) -> LiveMap {
    LiveMap {
        private: false,
        spread: false,
        search: SearchId(search),
        window: 1,
        profile: ProfileId::generate(),
        driver,
        folded: Folded::default(),
        targets: Targets::default(),
        ledger: Arc::default(),
        media: None,
    }
}

#[test]
fn the_host_holds_a_map_while_it_keeps_its_driver() {
    let runtime = live_runtime();
    let never: Dispatch = Arc::new(|_| false);
    let host = Host::new(
        never.clone(),
        Arc::new(|_, _| {}),
        runtime.handle().clone(),
        None,
    );
    let io = Io {
        results: Arc::new(source(never, RESULTS_READ_TIMEOUT)),
        fetch: Arc::new(Offline),
        memo: Arc::new(MemoryMemo::new()),
        clock: Arc::new(SystemClock::new()),
    };
    let request = MapRequest {
        query: "stripe".into(),
        engine: SearchEngine::DuckDuckGo,
        session_id: 1,
        profile: "p".into(),
        private: false,
        page: None,
    };
    let (driver, _changes) = Driver::start(request, io, runtime.handle()).unwrap();
    host.maps().insert(MapId(1), live(1, Some(driver)));
    host.maps().insert(MapId(2), live(2, None));
    let port = HostPort(host.clone());
    assert!(port.holds(MapId(1)));
    assert!(!port.holds(MapId(2)), "its view stays, its driver is gone");
    assert!(!port.holds(MapId(3)));
    host.maps().get_mut(&MapId(1)).unwrap().folded.fold(&end(1));
    assert!(port.holds(MapId(1)), "a finished map is still held");
    port.forget(MapId(1));
    assert!(!port.holds(MapId(1)));
}

#[test]
fn a_map_cut_off_by_a_quit_restores_ended_unanswered_and_claims_nothing_unread() {
    use zephium_app::home::ResultsState;
    use zephium_core::work::desk::DeskSearchBody;
    let host = idle_host();
    let port = HostPort(host.clone());
    let restore = |map: u64, body: &str| {
        port.restore(MapRestore {
            map: MapId(map),
            search: SearchId(map),
            window: 1,
            profile: ProfileId::generate(),
            body: &DeskSearchBody::new(body.into()).unwrap(),
            spread: false,
        })
    };
    // Asked, then quit before anything was read; and read in part, then quit before it ended.
    let partial = serde_json::json!({"v": 2, "changes": [first_layer(0, 0)], "targets": []});
    assert!(restore(1, r#"{"v":1,"pending":true}"#));
    assert!(restore(2, &partial.to_string()));
    for map in [MapId(1), MapId(2)] {
        assert!(!port.holds(map), "nothing reads on after a restore");
        assert!(matches!(port.results_state(map), ResultsState::Failed));
        let view = host.view(map, false).unwrap();
        assert!(!view.live);
        assert!(matches!(
            view.changes.last(),
            Some(MapChange::End {
                outcome: wire::MapOutcome::Failed {
                    failure: wire::MapFailure::Unavailable
                },
                ..
            })
        ));
    }
    assert_eq!(host.view(MapId(1), false).unwrap().changes.len(), 1);
    assert!(matches!(
        host.view(MapId(2), false).unwrap().changes.as_slice(),
        [MapChange::FirstLayer { .. }, MapChange::End { .. }]
    ));
    // A search that was never a map, or a body that cannot be trusted, restores no map.
    let ended = r#"{"type":"end","seq":0,"outcome":{"kind":"done"},"elapsed_ms":1}"#;
    for (map, body) in (3..).zip([
        r#"{"v":1}"#.to_owned(),
        r#"{"v":1,"pending":false}"#.to_owned(),
        r#"{"v":2,"pending":true}"#.to_owned(),
        r#"{"v":1,"pending":true,"changes":[]}"#.to_owned(),
        r#"{"v":1,"failed":true}"#.to_owned(),
        r#"{"v":2,"changes":[{"type":"first_layer","seq":0}],"targets":[]}"#.to_owned(),
        format!(r#"{{"v":2,"changes":[{ended},{ended}],"targets":[]}}"#),
    ]) {
        assert!(!restore(map, &body), "{body}");
        assert!(host.view(MapId(map), false).is_none());
    }
    // A body cut short is not one the store keeps.
    assert!(DeskSearchBody::new(r#"{"v":2,"changes":[{"type":"first_la"#.into()).is_err());
}

const ACME_RESULTS: &str =
    "<main><article><h2><a href='https://acme.com/'>Acme workshop</a></h2></article></main>";
const ACME_NAV: &str =
    "<title>Acme Workshop</title><nav><a href='/pricing'>Pricing</a><a href='/news'>News</a></nav>";

struct Canned;
impl ResultsSource for Canned {
    fn load(&self, url: tauri::Url) -> Reading<Result<ResultsPage, Failure>> {
        Box::pin(async move {
            Ok(ResultsPage {
                html: ACME_RESULTS.into(),
                url,
                truncated: false,
            })
        })
    }
}

struct Acme;
impl zephium_map_driver::Fetcher for Acme {
    fn fetch(
        &self,
        request: zephium_map_driver::FetchRequest,
    ) -> Reading<Result<zephium_map::session::FetchResult, Failure>> {
        let body = match (request.url.host_str(), request.url.path()) {
            (Some("acme.com"), "/") => Some(ACME_NAV),
            (Some("acme.com"), "/pricing") => {
                Some("<h2 id='tiers'>Tiers</h2><h2 id='teams'>Teams</h2>")
            }
            _ => None,
        };
        Box::pin(async move {
            match body {
                Some(body) => Ok(zephium_map::session::FetchResult {
                    final_url: request.url,
                    content_type: "text/html".into(),
                    charset: None,
                    bytes: body.as_bytes().to_vec(),
                    truncated: false,
                }),
                None => Err(Failure::Missing),
            }
        })
    }
}

fn wait_for(seen: &Mutex<Vec<MapChange>>, done: impl Fn(&[MapChange]) -> bool) {
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while !done(&seen.lock().unwrap()) {
        assert!(std::time::Instant::now() < deadline, "the stream stalled");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn section<'a>(change: &'a MapChange, id: &str) -> Option<&'a MapEntry> {
    let MapChange::Place { place, .. } = change else {
        return None;
    };
    place.sections.iter().find(|entry| entry.id == id)
}

/// The driver sends no waiting mark for an inside it accepted: the first
/// change after admission already carries the section's content, so the
/// frame keeps its own waiting mark from the admission until then.
#[test]
fn an_accepted_inside_streams_its_content_with_no_waiting_mark_first() {
    let runtime = live_runtime();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let sink = seen.clone();
    let host = Host::new(
        Arc::new(|_| false),
        Arc::new(move |name, event: &HomeMapChangedV1| {
            assert_eq!(name, EVENT_HOME_MAP_CHANGED);
            sink.lock().unwrap().push(event.change.clone());
        }),
        runtime.handle().clone(),
        None,
    );
    let io = Io {
        results: Arc::new(Canned),
        fetch: Arc::new(Acme),
        memo: Arc::new(MemoryMemo::new()),
        clock: Arc::new(SystemClock::new()),
    };
    let request = MapRequest {
        query: "acme".into(),
        engine: SearchEngine::DuckDuckGo,
        session_id: 5,
        profile: "p".into(),
        private: false,
        page: None,
    };
    let (driver, changes) = Driver::start(request, io, runtime.handle()).unwrap();
    host.maps().insert(MapId(5), live(9, Some(driver)));
    host.pump(MapId(5), changes);
    wait_for(&seen, |changes| {
        changes.iter().any(|c| matches!(c, MapChange::End { .. }))
    });
    let pricing = {
        let changes = seen.lock().unwrap();
        let MapChange::Place { place, .. } = changes
            .iter()
            .rev()
            .find(|c| matches!(c, MapChange::Place { slot: 0, .. }))
            .expect("a place was drawn")
        else {
            unreachable!()
        };
        let pricing = place
            .sections
            .iter()
            .find(|entry| entry.label == "Pricing")
            .expect("pricing is a row");
        assert!(pricing.open && pricing.read.is_none() && pricing.children.is_empty());
        pricing.id.clone()
    };
    let admitted = seen.lock().unwrap().len();
    assert_eq!(host.open_inside(SearchId(9), 0, &pricing), Ok(()));
    wait_for(&seen, |changes| {
        changes[admitted..]
            .iter()
            .any(|c| matches!(c, MapChange::Opened { .. }))
    });
    let after = seen.lock().unwrap()[admitted..].to_vec();
    assert!(after
        .iter()
        .filter_map(|change| section(change, &pricing))
        .all(|entry| entry.read != Some(wire::MapRead::Queued)));
    let first = section(&after[0], &pricing).expect("the first change names the row");
    assert_eq!(first.read, Some(wire::MapRead::Read));
    assert!(!first.children.is_empty(), "its content comes with it");
    assert!(matches!(
        after.last(),
        Some(MapChange::Opened { id, .. }) if *id == pricing
    ));
    let folded = host.view(MapId(5), false).unwrap();
    assert_eq!(folded.seq, after.last().map(MapChange::seq));
}

#[test]
fn desk_arguments_are_bounded_before_owned_intent_decoding() {
    use super::decode_desk_intent;
    use serde_json::json;
    use zephium_core::work::{
        desk::MAX_DESK_FIND_QUERY_BYTES, environment::MAX_ENVIRONMENT_TITLE_BYTES, WorkError,
    };

    let space = SpaceId::from(0xabc).to_string();
    let id = zephium_core::work::WorkEnvironmentId::from(0xdef).to_string();
    for (mut intent, field) in [
        (
            json!({"kind":"create","title":"t".repeat(MAX_ENVIRONMENT_TITLE_BYTES)}),
            "title",
        ),
        (
            json!({"kind":"rename","id":id,"revision":"1","title":"é".repeat(MAX_ENVIRONMENT_TITLE_BYTES / 2)}),
            "title",
        ),
        (
            json!({"kind":"find","query":"q".repeat(MAX_DESK_FIND_QUERY_BYTES),"limit":1}),
            "query",
        ),
        (
            json!({"kind":"held_list","after":i64::MIN.to_string(),"limit":1}),
            "after",
        ),
        (
            json!({"kind":"held_delete","key":i64::MIN.to_string(),"confirmation":"1"}),
            "key",
        ),
        (
            json!({"kind":"held_move","key":"1","confirmation":"1","space":space}),
            "space",
        ),
        (json!({"kind":"list","after":id,"limit":1}), "after"),
        (json!({"kind":"open","id":id}), "id"),
        (json!({"kind":"open_page","desk":id,"page":id}), "page"),
        (
            json!({"kind":"delete","id":id,"confirmation":i64::MAX.to_string()}),
            "confirmation",
        ),
    ] {
        assert!(decode_desk_intent(Some(&intent)).is_ok(), "{field}");
        intent[field] = json!(format!("{}x", intent[field].as_str().unwrap()));
        assert!(
            matches!(decode_desk_intent(Some(&intent)), Err(WorkError::Capacity)),
            "{field}"
        );
    }
    assert!(decode_desk_intent(Some(&json!({"kind":"confirm_delete","id":id}))).is_ok());
    assert!(matches!(
        decode_desk_intent(Some(&json!({"kind":"confirm_deletex","id":id}))),
        Err(WorkError::Capacity)
    ));
    for intent in [
        json!({"kind":"open","id":id.to_ascii_lowercase()}),
        json!({"kind":"held_move","key":"1","confirmation":"1","space":space.to_ascii_lowercase()}),
        json!({"kind":"held_list","after":"01","limit":1}),
        json!({"kind":"held_list","after":"+1","limit":1}),
        json!({"kind":"held_delete","key":"-0","confirmation":"1"}),
        json!({"kind":"held_delete","key":"-9223372036854775809","confirmation":"1"}),
        json!({"kind":"create","title":[]}),
        json!({"kind":"create","title":"valid","extra":{}}),
    ] {
        assert!(matches!(
            decode_desk_intent(Some(&intent)),
            Err(WorkError::Invalid)
        ));
    }
}

#[test]
fn desk_title_decode_allows_an_unnamed_desk_for_create_and_rename() {
    use serde_json::json;
    use zephium_core::work::{environment::MAX_ENVIRONMENT_TITLE_BYTES, WorkError};
    use zephium_ipc::desk::DeskIntentV1 as Intent;

    let id = zephium_core::work::WorkEnvironmentId::from(0xdef).to_string();
    let limit = "é".repeat(MAX_ENVIRONMENT_TITLE_BYTES / 2);
    for (raw, expected) in [
        ("", Ok("")),
        (" \t\u{2003}\u{0}", Ok("")),
        (limit.as_str(), Ok(limit.as_str())),
        (&format!("{limit}x"), Err(WorkError::Capacity)),
    ] {
        let create = json!({"kind": "create", "title": raw});
        let rename = json!({"kind": "rename", "id": id, "revision": "1", "title": raw});
        for value in [create, rename] {
            let title = super::decode_desk_intent(Some(&value)).map(|intent| match intent {
                Intent::Create { title } | Intent::Rename { title, .. } => title,
                _ => panic!("expected a title intent"),
            });
            assert_eq!(title, expected.map(str::to_owned));
        }
    }
}

#[test]
fn the_snapshot_marks_an_unsaved_search_even_without_desk_contents() {
    let mut records = records("Page", "example.com", "Example");
    let host = idle_host();
    assert!(!snapshot(&host, records.clone(), &Default::default()).searches[0].unsaved);
    records.unsaved.push(records.searches[0].id);
    let projected = snapshot(&host, records, &Default::default());
    assert!(projected.desk.is_none());
    assert!(projected.searches[0].unsaved);
    assert!(!projected.searches[0].failed);
}

#[test]
fn desk_find_refuses_the_ninth_term_before_shell_admission() {
    use super::decode_desk_intent;
    use serde_json::json;
    use zephium_core::work::{desk::MAX_DESK_FIND_TERMS, WorkError};
    let maximum = "x ".repeat(MAX_DESK_FIND_TERMS);
    let check = |query| decode_desk_intent(Some(&json!({"kind":"find","query":query,"limit":1})));
    assert!(check(maximum.clone()).is_ok());
    assert!(matches!(
        check(format!("{maximum}x")),
        Err(WorkError::Capacity)
    ));
}

#[test]
fn desk_result_limits_are_checked_before_shell_admission() {
    use super::decode_desk_intent;
    use serde_json::json;
    use zephium_core::work::{
        desk::{MAX_DESK_FIND_RESULTS, MAX_HELD_DESK_RESULTS},
        WorkError, MAX_WORK_PAGE_SIZE,
    };
    let cases = [
        (json!({"kind":"find","query":"q"}), MAX_DESK_FIND_RESULTS),
        (json!({"kind":"list"}), MAX_WORK_PAGE_SIZE),
        (json!({"kind":"held_list"}), MAX_HELD_DESK_RESULTS),
        (
            json!({"kind":"desk_threads","desk":zephium_core::work::WorkEnvironmentId::generate()}),
            usize::from(zephium_core::work::threads::THREAD_PAGE_LIMIT),
        ),
    ];
    let mut admitted = Vec::new();
    for (mut intent, maximum) in cases {
        intent["limit"] = json!(0);
        assert!(matches!(
            decode_desk_intent(Some(&intent)),
            Err(WorkError::Invalid)
        ));
        intent["limit"] = json!(maximum);
        assert!(decode_desk_intent(Some(&intent)).is_ok());
        intent["limit"] = json!(maximum + 1);
        if decode_desk_intent(Some(&intent)).is_ok() {
            admitted.push(intent["kind"].clone());
        }
    }
    assert!(
        admitted.is_empty(),
        "admitted oversized result limits for {admitted:?}"
    );
}

#[test]
fn desk_canvas_decoder_accepts_the_toolbar_note_add_and_bounds_its_point() {
    use serde_json::json;
    use zephium_core::ids::ResourceId;
    use zephium_core::work::{
        desk::{DeskPoint, DeskThingKind},
        environment::MAX_WORK_COORDINATE,
        WorkCommandId, WorkEnvironmentId, WorkError,
    };
    use zephium_ipc::desk::DeskIntentV1;

    let desk = WorkEnvironmentId::from(1);
    let command = WorkCommandId::from(2);
    let resource = ResourceId::generate();
    let mut intent = json!({
        "kind": "add", "desk": desk, "command": command,
        "resource_kind": "note", "resource": resource,
        "at": {"x": MAX_WORK_COORDINATE, "y": -MAX_WORK_COORDINATE},
    });
    assert!(matches!(
        decode_desk_intent(Some(&intent)),
        Ok(DeskIntentV1::Add {
            desk: id, command: receipt, resource_kind: DeskThingKind::Note, resource: note,
            at: Some(DeskPoint { x: MAX_WORK_COORDINATE, y }),
        }) if (id, receipt, note, y) == (desk, command, resource, -MAX_WORK_COORDINATE)
    ));

    for at in [
        json!({"x": MAX_WORK_COORDINATE + 1, "y": 0}),
        json!({"x": 0, "y": -MAX_WORK_COORDINATE - 1}),
        json!({"x": 0, "y": 0, "extra": true}),
        json!({"x": 0}),
        json!({"x": 1.5, "y": 0}),
        json!({"x": i64::from(i32::MAX) + 1, "y": 0}),
        json!([0, 0]),
    ] {
        intent["at"] = at;
        assert!(matches!(
            decode_desk_intent(Some(&intent)),
            Err(WorkError::Invalid)
        ));
    }

    intent["at"] = json!(null);
    assert!(matches!(
        decode_desk_intent(Some(&intent)),
        Ok(DeskIntentV1::Add { at: None, .. })
    ));
}

#[test]
fn desk_canvas_decoder_bounds_batches_coordinates_and_exclusive_references() {
    use serde_json::json;
    use zephium_core::work::{
        desk::MAX_DESK_PLACEMENT_CHANGES, environment::MAX_WORK_COORDINATE, WorkError,
    };
    let desk = zephium_core::work::WorkEnvironmentId::from(1).to_string();
    let work = zephium_core::work::WorkId::from(2).to_string();
    let place = |changes| json!({"kind":"place","desk":desk,"expected":"1","changes":changes});
    let tidy = |things| json!({"kind":"tidy","desk":desk,"expected":"1","things":things});
    assert!(decode_desk_intent(Some(&tidy(json!([{"session":work}])))).is_ok());
    let thing = json!({"request":work});
    let change = json!({"thing":thing,"x":-MAX_WORK_COORDINATE,"y":MAX_WORK_COORDINATE});
    assert!(decode_desk_intent(Some(&place(json!(vec![
        change.clone();
        MAX_DESK_PLACEMENT_CHANGES
    ]))))
    .is_ok());
    assert!(decode_desk_intent(Some(&tidy(json!(vec![
        thing.clone();
        MAX_DESK_PLACEMENT_CHANGES
    ]))))
    .is_ok());
    for intent in [
        place(json!(vec![change; MAX_DESK_PLACEMENT_CHANGES + 1])),
        tidy(json!(vec![thing; MAX_DESK_PLACEMENT_CHANGES + 1])),
        tidy(json!([{"search":"f".repeat(17)}])),
        tidy(json!([{"request":"A".repeat(27)}])),
    ] {
        assert!(matches!(
            decode_desk_intent(Some(&intent)),
            Err(WorkError::Capacity)
        ));
    }
    for intent in [
        place(json!([])),
        place(json!([{"thing":{"request":work},"x":1.5,"y":0}])),
        place(json!([{"thing":{"request":work},"x":MAX_WORK_COORDINATE+1,"y":0}])),
        tidy(json!([{"request":work,"search":"0000000000000001"}])),
        tidy(json!([{"request":work,"extra":true}])),
        tidy(json!([{"page":[]} ])),
        tidy(json!([{"session":"bad"}])),
        tidy(json!([{"search":"0000000000000000"}])),
    ] {
        assert!(matches!(
            decode_desk_intent(Some(&intent)),
            Err(WorkError::Invalid)
        ));
    }
    assert!(decode_desk_intent(Some(&json!({"kind":"contents","desk":desk}))).is_ok());
    assert!(decode_desk_intent(Some(
        &json!({"kind":"add","desk":desk,"command":work,"resource_kind":"calendar","resource":work})
    ))
    .is_ok());
    assert!(decode_desk_intent(Some(
        &json!({"kind":"remove","desk":desk,"command":work,"element":work})
    ))
    .is_ok());
}

#[test]
fn durable_site_payload_uses_relative_paths_and_refuses_private_addresses() {
    let site = zephium_map::PlaceKey {
        host: "example.com".into(),
        tenant: None,
    };
    let body = serde_json::json!({"page":"https://example.com/folder","sections":["https://www.example.com/help"]});
    let cached = site_memo_bytes(&site, &serde_json::to_vec(&body).unwrap(), false).unwrap();
    assert!(!std::str::from_utf8(&cached).unwrap().contains("https://"));
    let restored = site_memo_bytes(&site, &cached, true).unwrap();
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&restored).unwrap(),
        body
    );
    for url in [
        "https://example.com/path?secret",
        "https://example.com/#token",
        "https://other.com/path",
        "https://user@example.com/",
        "https://example.com:8443/",
    ] {
        assert!(
            site_memo_bytes(&site, &serde_json::to_vec(url).unwrap(), false).is_none(),
            "{url}"
        );
    }
}

#[test]
fn colour_ignores_transparent_pixels_and_blends_the_dominant_bin() {
    let mut rgba = vec![0; zephium_core::icon::RGBA32_BYTES];
    assert_eq!(crate::raster::dominant_colour(&rgba), None);
    rgba[..12].copy_from_slice(&[41, 81, 120, 255, 43, 83, 122, 255, 250, 10, 10, 128]);
    assert_eq!(
        crate::raster::dominant_colour(&rgba).as_deref(),
        Some("#2a5279")
    );
    assert!(crate::raster::dominant_colour(&rgba[..4]).is_none());
}

#[test]
fn profile_cache_replays_the_original_glance_until_its_profile_is_retired() {
    use zephium_core::{
        ports::store::Store,
        profiles::ProfileKind,
        session::{PersistedProfile, SessionState},
    };
    use zephium_map::{destinations::DestinationId, glance::glance, Doc, DocLimits, PageKey};
    use zephium_map_driver::Memo;
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(zephium_store::SqliteStore::open(dir.path()).unwrap());
    let profile = ProfileId::from(1);
    store.save_session(SessionState {
        profiles: vec![PersistedProfile {
            id: profile,
            kind: ProfileKind::Default,
            name: "Test".into(),
        }],
        ..Default::default()
    });
    assert!(store.flush());
    let host = idle_host();
    let memo = ProfileMemo {
        profile,
        store: store.clone(),
        memory: host.memo(profile),
        host: Arc::downgrade(&host),
    };
    assert!(memo
        .destination_cache(&ProfileId::from(2).to_string())
        .is_none());
    let cache = memo.destination_cache(&profile.to_string()).unwrap();
    let url = tauri::Url::parse("https://example.org/article?private=query").unwrap();
    let id = DestinationId::from_key(&PageKey::from_url(&url).unwrap());
    let doc = Doc::from_html(&url, b"<title>Example</title><meta name='description' content='First edition'><meta property='og:image' content='/private.jpg'>", None, DocLimits::GLANCE).unwrap();
    cache.remember_glance(&id, 0, &glance(&doc));
    assert!(store.flush());
    let (at, read) = cache.glance(&id).unwrap();
    assert_eq!(read.text.as_deref(), Some("First edition"));
    assert!(read.picture.is_none());
    assert_eq!(cache.glance(&id).unwrap().0, at);
    let bytes = store
        .map_glance(
            profile,
            u64::from_str_radix(id.as_str(), 16).unwrap().to_be_bytes(),
        )
        .unwrap()
        .glance;
    assert!(!String::from_utf8(bytes).unwrap().contains("private"));
    HostPort(host.clone()).forget_profile(profile);
    assert!(cache.glance(&id).is_none());
}
