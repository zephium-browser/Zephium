use super::*;
use crate::home::{
    HomeCommand, HomeMaps, HomeMapsAttachment, MapKind, MapRefusal, MapStart, Reply,
    ResultsDocument, ResultsRefusal, ResultsState,
};
use zephium_core::home::{HomeMode, MapId, Origin, SearchId, SearchKind, MAX_SEARCHES_PER_PROFILE};
use zephium_core::ports::engine::{
    DocumentReadId, DocumentReadRefusal, DocumentSnapshot, PageHtml,
};
use zephium_core::search::SearchEngine;

#[derive(Default)]
pub(in crate::shell) struct FakeMaps {
    answer: Mutex<Option<Result<MapKind, MapRefusal>>>,
    started: Mutex<Vec<MapStart>>,
    results: Mutex<Option<ResultsState>>,
    forgotten: Mutex<Vec<MapId>>,
    profiles: Mutex<Vec<ProfileId>>,
    /// Maps whose driver the host has given up.
    dropped: Mutex<Vec<MapId>>,
}

impl HomeMaps for FakeMaps {
    fn start(&self, start: MapStart) -> Result<MapKind, MapRefusal> {
        self.started.lock().unwrap().push(start);
        self.answer
            .lock()
            .unwrap()
            .unwrap_or(Err(MapRefusal::NotAMap))
    }
    fn results_state(&self, _: MapId) -> ResultsState {
        self.results
            .lock()
            .unwrap()
            .unwrap_or(ResultsState::Reading)
    }
    fn holds(&self, map: MapId) -> bool {
        self.started.lock().unwrap().iter().any(|s| s.map == map)
            && !self.dropped.lock().unwrap().contains(&map)
            && !self.forgotten.lock().unwrap().contains(&map)
    }
    fn forget(&self, map: MapId) {
        self.forgotten.lock().unwrap().push(map);
    }
    fn forget_profile(&self, profile: ProfileId) {
        self.profiles.lock().unwrap().push(profile);
    }
}

pub(in crate::shell) type Seen = Arc<Mutex<Vec<Projection>>>;

pub(in crate::shell) fn home_shell(
    answer: Result<MapKind, MapRefusal>,
) -> (Shell, Arc<FakeEngine>, Arc<FakeMaps>, Seen) {
    home_shell_with_store(
        answer,
        Arc::new(FakeStore {
            desk_selection_absent: true,
            ..Default::default()
        }),
    )
}

fn home_shell_with_store(
    answer: Result<MapKind, MapRefusal>,
    store: crate::SharedStore,
) -> (Shell, Arc<FakeEngine>, Arc<FakeMaps>, Seen) {
    home_shell_with_map(answer, store, true)
}

fn home_shell_with_map(
    answer: Result<MapKind, MapRefusal>,
    store: crate::SharedStore,
    map: bool,
) -> (Shell, Arc<FakeEngine>, Arc<FakeMaps>, Seen) {
    let seen: Seen = Arc::new(Mutex::new(Vec::new()));
    let sink = seen.clone();
    let engine = Arc::new(FakeEngine::default());
    let mut shell = Shell::new(
        engine.clone(),
        store,
        Arc::new(FakeChrome),
        Box::new(move |projection| sink.lock().unwrap().push(projection)),
    );
    shell.handle(Command::SetWindowSize(Size::new(1200.0, 800.0)));
    shell.handle(Command::Bootstrap);
    assert!(
        shell.store.flush(),
        "fixture profile and Space must be durable before Home opens"
    );
    shell.tab_preferences.home_mode = HomeMode::Home;
    // Most of these tests drive the search map, which a search draws only where it is turned on.
    if map {
        assert!(shell
            .store
            .set_app_setting("search.map".into(), "on".into()));
    }
    let maps = Arc::new(FakeMaps::default());
    *maps.answer.lock().unwrap() = Some(answer);
    shell.handle(Command::Home(Box::new(HomeCommand::Attach(
        HomeMapsAttachment::new(maps.clone()),
    ))));
    (shell, engine, maps, seen)
}

/// A store that keeps nothing of the desk, standing in mid-test, with the map still on.
fn map_store() -> Arc<FakeStore> {
    let store = FakeStore::default();
    store
        .settings
        .lock()
        .unwrap()
        .insert("search.map".into(), "on".into());
    Arc::new(store)
}

fn durable_home_shell(
    answer: Result<MapKind, MapRefusal>,
) -> (
    tempfile::TempDir,
    Shell,
    Arc<FakeEngine>,
    Arc<FakeMaps>,
    Seen,
) {
    let directory = tempfile::tempdir().unwrap();
    let store = Arc::new(zephium_store::SqliteStore::open(directory.path()).unwrap());
    let (shell, engine, maps, seen) = home_shell_with_store(answer, store);
    (directory, shell, engine, maps, seen)
}

fn private_home_shell() -> (Shell, Arc<FakeEngine>, Arc<FakeMaps>, Seen) {
    let (mut shell, engine, maps, seen) = home_shell(Ok(MapKind::Place));
    shell.handle(Command::Run("window.newPrivate".into()));
    (shell, engine, maps, seen)
}

fn front(shell: &Shell) -> ItemId {
    shell.windows.focused().unwrap().active.unwrap()
}

fn context(shell: &Shell, tab: ItemId) -> zephium_ipc::SearchContext {
    let window = shell.windows.focused().unwrap();
    zephium_ipc::SearchContext {
        window_id: window.id.to_string(),
        profile_id: window.profile.to_string(),
        space_id: window.space.to_string(),
        session_id: format!("newtab:{tab}:1"),
        request_id: "request-1".into(),
        source_moment: None,
        plain: None,
    }
}

/// Types `query` into Home's field and runs the row of `kind`.
fn run_from_home(shell: &mut Shell, query: &str, kind: &str, plain: bool) -> OperationDisposition {
    let tab = front(shell);
    let mut context = context(shell, tab);
    shell.handle(Command::SearchScoped {
        mini: false,
        query: query.into(),
        context: Box::new(context.clone()),
    });
    let action = shell
        .search
        .results
        .iter()
        .find(|result| result.kind == kind)
        .map(|result| result.action.clone())
        .expect("the row is offered");
    context.plain = plain.then_some(true);
    shell.handle_operation(Command::RunSearchAction {
        context: Box::new(context),
        action,
        background: false,
        replace: None,
        new_mini: false,
    })
}

fn only_search(shell: &Shell) -> zephium_core::home::Search {
    let records = shell.home_records().unwrap();
    assert_eq!(records.searches.len(), 1);
    records.searches[0].clone()
}

fn shown(seen: &Seen) -> Vec<String> {
    seen.lock()
        .unwrap()
        .iter()
        .filter_map(|projection| match projection {
            Projection::HomeShow { search, .. } => Some(search.clone()),
            _ => None,
        })
        .collect()
}

fn read(
    shell: &mut Shell,
    command: impl FnOnce(Reply<Result<ResultsDocument, ResultsRefusal>>) -> HomeCommand,
) -> std::sync::mpsc::Receiver<Result<ResultsDocument, ResultsRefusal>> {
    let (send, receive) = std::sync::mpsc::channel();
    shell.handle(Command::Home(Box::new(command(Reply::new(
        move |answer| {
            let _ = send.send(answer);
        },
    )))));
    receive
}

fn reads(engine: &FakeEngine) -> Vec<String> {
    engine
        .calls()
        .into_iter()
        .filter(|call| call.starts_with("read "))
        .collect()
}

fn engine_url(text: &str) -> url::Url {
    SearchEngine::default().search(text).unwrap()
}

fn read_id(engine: &FakeEngine, at: usize) -> DocumentReadId {
    DocumentReadId(
        reads(engine)[at]
            .rsplit(' ')
            .next()
            .unwrap()
            .parse()
            .unwrap(),
    )
}

fn loaded(shell: &mut Shell, tab: ItemId, url: &str) {
    commit_url(shell, tab, url);
    shell.handle(Command::Engine(EngineEvent::LoadingChanged {
        id: tab,
        loading: false,
    }));
}

fn answered(shell: &mut Shell, tab: ItemId, read: DocumentReadId, url: &str, html: &str) {
    shell.handle(Command::Engine(EngineEvent::DocumentRead {
        id: tab,
        read,
        result: Ok(DocumentSnapshot {
            url: url.into(),
            html: PageHtml(html.into()),
            truncated: false,
        }),
    }));
}

fn open_page(shell: &mut Shell, search: SearchId, entry: &str) -> ItemId {
    let opened = shell.handle_operation(Command::Home(Box::new(HomeCommand::OpenPage {
        background: false,
        search,
        slot: 0,
        entry: entry.into(),
        url: Some(url::Url::parse(&format!("https://{entry}.example/")).unwrap()),
    })));
    let profile = shell.windows.focused().unwrap().profile;
    let expected = if shell.incognito_profile(profile) {
        OperationOutcome::OpenedNotKept {
            refusal: zephium_ipc::DeskSaveRefusal::Unavailable,
        }
    } else {
        OperationOutcome::Applied
    };
    assert_eq!(opened.outcome, expected);
    front(shell)
}

fn today(shell: &Shell) -> Vec<ItemId> {
    let space = shell.windows.focused().unwrap().space;
    shell
        .items
        .roots(Placement::Space {
            space,
            section: SpaceSection::Today,
        })
        .to_vec()
}

fn homes(shell: &Shell) -> Vec<ItemId> {
    let space = shell.windows.focused().unwrap().space;
    shell
        .regular_tabs(space)
        .into_iter()
        .filter(|id| shell.is_home_tab(*id))
        .collect()
}

fn navigations(engine: &FakeEngine, tab: ItemId) -> usize {
    let prefix = format!("navigate {tab} ");
    engine
        .calls()
        .iter()
        .filter(|call| call.starts_with(&prefix))
        .count()
}

fn search_of(shell: &Shell, text: &str) -> zephium_core::home::Search {
    shell
        .home_records()
        .unwrap()
        .searches
        .into_iter()
        .find(|search| search.text == text)
        .expect("the search is kept")
}

#[test]
fn a_destination_opened_behind_keeps_home_in_front_and_its_row_on_the_page() {
    let (_dir, mut shell, _, _, _) = durable_home_shell(Ok(MapKind::Destinations));
    let home = front(&shell);
    assert_eq!(
        run_from_home(&mut shell, "typography books", "search", false).reason,
        OperationReason::HomeMapStarted
    );
    let search = only_search(&shell);
    assert_eq!(search.kind, SearchKind::Other);
    let row = "123456789abcdef0";
    let opened = shell.home_intent(HomeCommand::OpenPage {
        background: true,
        search: search.id,
        entry: row.into(),
        slot: 0,
        url: Some(url::Url::parse("https://books.example.com/").unwrap()),
    });
    assert_eq!(opened.outcome, OperationOutcome::Applied);
    assert_eq!(front(&shell), home);
    let page = only_search(&shell).pages.pop().unwrap();
    assert_eq!(page.row.unwrap().entry, row);
    assert!(shell.desk_current_binding(page.tab).is_some());
}

#[test]
fn a_place_stays_on_home_as_a_map() {
    let (mut shell, engine, maps, seen) = home_shell(Ok(MapKind::Place));
    let home = front(&shell);
    assert!(shell.is_home_tab(home));
    let ran = run_from_home(&mut shell, "coffee near shibuya", "search", false);
    assert_eq!(ran.reason, OperationReason::HomeMapStarted);
    assert_eq!(front(&shell), home);
    assert!(shell.is_home_tab(home), "Home did not navigate");
    assert!(!engine
        .calls()
        .iter()
        .any(|call| call.starts_with("navigate")));
    let search = only_search(&shell);
    assert_eq!(search.kind, SearchKind::Place);
    assert_eq!(search.text, "coffee near shibuya");
    let started = maps.started.lock().unwrap().clone();
    assert_eq!(started.len(), 1);
    assert_eq!(Some(started[0].map), search.map);
    assert!(!started[0].private);
    assert_eq!(shown(&seen), vec![search.id.to_string()]);

    // The same words again show the same map, without a second.
    run_from_home(&mut shell, "Coffee  near Shibuya", "search", false);
    assert_eq!(maps.started.lock().unwrap().len(), 1);
    assert_eq!(only_search(&shell).id, search.id);
}

#[test]
fn a_search_opens_its_results_page_unless_the_map_is_turned_on() {
    let (mut shell, _engine, maps, _seen) = home_shell_with_map(
        Ok(MapKind::Place),
        Arc::new(FakeStore {
            desk_selection_absent: true,
            ..Default::default()
        }),
        false,
    );
    let home = front(&shell);
    let ran = run_from_home(&mut shell, "coffee near shibuya", "search", false);
    assert_ne!(ran.outcome, OperationOutcome::Rejected);
    assert_ne!(ran.reason, OperationReason::HomeMapStarted);
    assert!(maps.started.lock().unwrap().is_empty(), "no map was drawn");
    assert!(
        !shell.is_home_tab(home),
        "the tab left Home for its results page"
    );
    assert_eq!(only_search(&shell).results, Some(home));
}

#[test]
fn a_results_tab_that_goes_on_to_a_site_is_listed_as_that_page() {
    let (mut shell, _engine, _maps, _seen) = home_shell(Err(MapRefusal::NotAMap));
    let home = front(&shell);
    run_from_home(&mut shell, "mechanical keyboards", "search", false);
    let search = only_search(&shell);
    let results = search
        .engine
        .configured_search(&search.text, &shell.search.custom_url)
        .unwrap();
    loaded(&mut shell, home, results.as_str());
    assert!(shell.home_tab_search(home).unwrap().results);
    loaded(&mut shell, home, "https://example.com/keyboards");
    let view = shell.home_tab_search(home).unwrap();
    assert!(
        !view.results,
        "the site is a page of the search, not its results"
    );
    assert_eq!(view.id, search.id.to_string());
}

#[test]
fn a_search_that_is_no_map_loads_its_results_as_before_and_is_recorded() {
    let (mut shell, _engine, _maps, _seen) = home_shell(Err(MapRefusal::NotAMap));
    let home = front(&shell);
    let ran = run_from_home(&mut shell, "rust lifetimes", "search", false);
    assert_ne!(ran.outcome, OperationOutcome::Rejected);
    assert_ne!(ran.reason, OperationReason::HomeMapStarted);
    assert!(
        !shell.is_home_tab(home),
        "the tab left Home for its results"
    );
    let search = only_search(&shell);
    assert_eq!(search.kind, SearchKind::Other);
    assert_eq!(search.results, Some(home));
    let view = shell.home_tab_search(home).unwrap();
    assert_eq!(view.id, search.id.to_string());
    assert!(view.results);
    assert_eq!(view.engine, Some(search.engine));
}

#[test]
fn a_plain_run_and_classic_mode_never_start_a_map() {
    let (mut shell, _engine, maps, _seen) = home_shell(Ok(MapKind::Place));
    run_from_home(&mut shell, "coffee near shibuya", "search", true);
    assert!(maps.started.lock().unwrap().is_empty());
    assert_eq!(only_search(&shell).kind, SearchKind::Other);

    let (mut shell, _engine, maps, _seen) = home_shell(Ok(MapKind::Place));
    shell.tab_preferences.home_mode = HomeMode::Classic;
    let home = front(&shell);
    assert!(!shell.is_home_tab(home));
    run_from_home(&mut shell, "coffee near shibuya", "search", false);
    assert!(maps.started.lock().unwrap().is_empty());
    assert!(shell.home_records().is_none());
    assert!(shell.home_tab_search(home).is_none());
}

#[test]
fn an_address_from_home_is_kept_without_a_map() {
    let (mut shell, _engine, maps, _seen) = home_shell(Ok(MapKind::Place));
    let home = front(&shell);
    run_from_home(&mut shell, "docs.rs", "url", false);
    assert!(maps.started.lock().unwrap().is_empty());
    let search = only_search(&shell);
    assert_eq!(search.kind, SearchKind::Address);
    assert_eq!(search.text, "docs.rs");
    assert_eq!(search.map, None);
    assert_eq!(search.pages.len(), 1);
    assert_eq!(search.pages[0].tab, home);
    assert_eq!(search.pages[0].host, "docs.rs");
}

#[test]
fn control_plain_search_reads_its_scoped_background_results_without_a_map() {
    let (_directory, mut shell, engine, _, _) = durable_home_shell(Ok(MapKind::Place));
    let home = front(&shell);
    let window = shell.windows.focused().unwrap();
    let owner = crate::ImportDestination {
        profile: window.profile,
        space: window.space,
    };
    let query = "ordinary words";
    let (search, map) = shell.control_search(owner, query).unwrap();
    let url = engine_url(query);
    let request = |owner, done| HomeCommand::ReadDeskResults {
        reread: false,
        search,
        owner,
        map,
        url: url.clone(),
        ready: Reply::new(|_| {}),
        done,
    };
    let other = crate::ImportDestination {
        profile: ProfileId::generate(),
        ..owner
    };
    let refused = read(&mut shell, |done| request(other, done));
    assert_eq!(refused.try_recv().unwrap(), Err(ResultsRefusal::Unknown));
    assert!(only_search(&shell).results.is_none());
    let result = read(&mut shell, |done| request(owner, done));
    let tab = only_search(&shell).results.unwrap();
    assert!(only_search(&shell).map.is_none());
    assert_eq!(front(&shell), home);
    commit_url(&mut shell, tab, url.as_str());
    shell.handle(Command::Engine(EngineEvent::LoadingChanged {
        id: tab,
        loading: false,
    }));
    let calls = reads(&engine);
    let id = calls
        .last()
        .unwrap()
        .rsplit(' ')
        .next()
        .unwrap()
        .parse()
        .unwrap();
    answered(
        &mut shell,
        tab,
        DocumentReadId(id),
        url.as_str(),
        "<main>result</main>",
    );
    assert_eq!(result.try_recv().unwrap().unwrap().url, url);
}

#[test]
fn results_are_read_from_a_background_tab_once_it_has_loaded() {
    let (_directory, mut shell, engine, _maps, _seen) = durable_home_shell(Ok(MapKind::Place));
    let home = front(&shell);
    run_from_home(&mut shell, "coffee near shibuya", "search", false);
    let search = only_search(&shell);
    let map = search.map.unwrap();
    let url = engine_url("coffee near shibuya");

    let other = read(&mut shell, |done| HomeCommand::ReadResults {
        map,
        ready: Reply::new(|_| {}),
        url: engine_url("tea near shibuya"),
        done,
    });
    assert_eq!(other.try_recv().unwrap(), Err(ResultsRefusal::Unknown));
    let unknown = read(&mut shell, |done| HomeCommand::ReadResults {
        map: MapId(map.0 + 99),
        ready: Reply::new(|_| {}),
        url: url.clone(),
        done,
    });
    assert_eq!(unknown.try_recv().unwrap(), Err(ResultsRefusal::Unknown));

    let answer = read(&mut shell, |done| HomeCommand::ReadResults {
        map,
        ready: Reply::new(|_| {}),
        url: url.clone(),
        done,
    });
    assert_eq!(front(&shell), home, "the results load behind Home");
    let tab = only_search(&shell).results.unwrap();
    assert_ne!(tab, home);
    assert!(shell.discard_protected_leaves().contains(&tab));
    assert!(reads(&engine).is_empty(), "nothing is read while it loads");
    commit_url(&mut shell, tab, url.as_str());
    shell.handle(Command::Engine(EngineEvent::LoadingChanged {
        id: tab,
        loading: false,
    }));
    let asked = reads(&engine);
    assert_eq!(asked.len(), 1);
    let id: u64 = asked[0].rsplit(' ').next().unwrap().parse().unwrap();

    shell.handle(Command::Engine(EngineEvent::DocumentRead {
        id: tab,
        read: DocumentReadId(id + 1),
        result: Err(DocumentReadRefusal::CallbackDropped),
    }));
    assert!(answer.try_recv().is_err());
    let mut rewritten = url;
    rewritten.query_pairs_mut().append_pair("source", "history");
    answered(
        &mut shell,
        tab,
        DocumentReadId(id),
        rewritten.as_str(),
        "<main>results</main>",
    );
    let document = answer.try_recv().unwrap().unwrap();
    assert_eq!(document.url, rewritten);
    assert_eq!(document.html.0, "<main>results</main>");
    assert_ne!(front(&shell), tab);
    assert!(
        !shell.discard_protected_leaves().contains(&tab),
        "protected only while a read waits"
    );

    // Read again as the page is now, in the same tab.
    let again = read(&mut shell, |done| HomeCommand::ReadAgain { map, done });
    assert_eq!(reads(&engine).len(), 2);
    let id: u64 = reads(&engine)[1]
        .rsplit(' ')
        .next()
        .unwrap()
        .parse()
        .unwrap();
    shell.handle(Command::Engine(EngineEvent::DocumentRead {
        id: tab,
        read: DocumentReadId(id),
        result: Ok(DocumentSnapshot {
            url: "https://consent.google.com/ml?continue=x".into(),
            html: PageHtml("<form></form>".into()),
            truncated: false,
        }),
    }));
    assert_eq!(again.try_recv().unwrap(), Err(ResultsRefusal::Redirected));

    let refused = read(&mut shell, |done| HomeCommand::ReadAgain { map, done });
    shell.handle(Command::Engine(EngineEvent::DocumentRead {
        id: tab,
        read: read_id(&engine, 2),
        result: Err(DocumentReadRefusal::CallbackDropped),
    }));
    assert_eq!(
        refused.try_recv().unwrap(),
        Err(ResultsRefusal::Document(
            DocumentReadRefusal::CallbackDropped
        ))
    );
    assert!(shell.home.reads.is_empty());
}

#[test]
fn a_results_tab_closed_or_failed_before_it_reads_answers_unavailable() {
    let (_directory, mut shell, _engine, _maps, _seen) = durable_home_shell(Ok(MapKind::Place));
    run_from_home(&mut shell, "coffee near shibuya", "search", false);
    let map = only_search(&shell).map.unwrap();
    let url = engine_url("coffee near shibuya");
    let answer = read(&mut shell, |done| HomeCommand::ReadResults {
        map,
        ready: Reply::new(|_| {}),
        url: url.clone(),
        done,
    });
    let tab = only_search(&shell).results.unwrap();
    let _ = shell.handle_operation(Command::Close(tab));
    assert_eq!(answer.try_recv().unwrap(), Err(ResultsRefusal::Unavailable));
    assert_eq!(only_search(&shell).results, None);

    let abandoned = read(&mut shell, |done| HomeCommand::ReadResults {
        map,
        ready: Reply::new(|_| {}),
        url,
        done,
    });
    shell.handle(Command::Home(Box::new(HomeCommand::ReadAbandoned { map })));
    assert!(shell.home.reads.is_empty());
    assert!(abandoned.try_recv().is_err());
}

#[test]
fn a_page_opened_from_a_map_returns_to_home_when_closed() {
    let (_directory, mut shell, _engine, _maps, seen) = durable_home_shell(Ok(MapKind::Place));
    let home = front(&shell);
    run_from_home(&mut shell, "coffee near shibuya", "search", false);
    let search = only_search(&shell).id;
    let opened = shell.handle_operation(Command::Home(Box::new(HomeCommand::OpenPage {
        background: false,
        search,
        slot: 0,
        entry: "a1".into(),
        url: Some(url::Url::parse("https://cafe.example/").unwrap()),
    })));
    assert_eq!(opened.outcome, OperationOutcome::Applied);
    let page = front(&shell);
    assert_ne!(page, home);
    assert_eq!(shell.home_origin(page).unwrap().search, search);
    let record = only_search(&shell);
    assert_eq!(record.pages.len(), 1);
    assert_eq!(record.pages[0].row.as_ref().unwrap().entry, "a1");

    seen.lock().unwrap().clear();
    let _ = shell.handle_operation(Command::Close(page));
    assert_eq!(front(&shell), home);
    assert_eq!(shown(&seen), vec![search.to_string()]);
    let record = only_search(&shell);
    assert!(!record.pages[0].open);
    assert_eq!(record.pages[0].host, "cafe.example");

    // Only an https page is opened, for a search of this space.
    for (search, url) in [
        (search, "http://cafe.example/"),
        (SearchId(search.0 + 7), "https://cafe.example/"),
    ] {
        let refused = shell.handle_operation(Command::Home(Box::new(HomeCommand::OpenPage {
            background: false,
            search,
            slot: 0,
            entry: "a1".into(),
            url: Some(url::Url::parse(url).unwrap()),
        })));
        assert_eq!(refused.outcome, OperationOutcome::Rejected);
    }
}

#[test]
fn a_page_opened_from_a_desk_map_is_projected_under_its_search() {
    let (_directory, mut shell, _engine, _maps, seen) = durable_home_shell(Ok(MapKind::Place));
    run_from_home(&mut shell, "coffee near shibuya", "search", false);
    let search = only_search(&shell).id;
    seen.lock().unwrap().clear();
    let page = open_page(&mut shell, search, "a1");
    assert_eq!(shell.home_tab_search(page).unwrap().id, search.to_string());
    let projected = seen
        .lock()
        .unwrap()
        .iter()
        .rev()
        .find_map(|projection| match projection {
            Projection::Tab(view) if view.id == page.to_string() => Some(view.clone()),
            _ => None,
        });
    let view = projected.expect("the opened page is projected");
    assert_eq!(
        view.search.map(|search| search.id),
        Some(search.to_string())
    );
}

#[test]
fn escape_on_a_map_page_returns_to_its_moment_and_back_steps_moments_on_the_desk() {
    let (_directory, mut shell, _engine, _maps, seen) = durable_home_shell(Ok(MapKind::Place));
    let home = front(&shell);
    let map_page = |seen: &Seen| {
        seen.lock()
            .unwrap()
            .iter()
            .rev()
            .find_map(|projection| match projection {
                Projection::MapPage(shown) => Some(*shown),
                _ => None,
            })
    };
    let commands = |seen: &Seen| {
        seen.lock()
            .unwrap()
            .iter()
            .filter_map(|projection| match projection {
                Projection::UiCommand(id) => Some(id.clone()),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    run_from_home(&mut shell, "coffee near shibuya", "search", false);
    let search = only_search(&shell).id;
    assert_eq!(front(&shell), home);

    seen.lock().unwrap().clear();
    for command in ["nav.back", "nav.forward"] {
        let stepped = shell.handle_operation(Command::Run(command.into()));
        assert_eq!(stepped.outcome, OperationOutcome::Applied, "{command}");
    }
    assert_eq!(commands(&seen), ["desk.previousMoment", "desk.nextMoment"]);
    let none = shell.handle_operation(Command::Run("desk.returnToMoment".into()));
    assert_eq!(none.outcome, OperationOutcome::NoOp);

    let page = open_page(&mut shell, search, "a1");
    assert_ne!(page, home);
    assert_eq!(map_page(&seen), Some(true));
    seen.lock().unwrap().clear();
    let back = shell.handle_operation(Command::Run("nav.back".into()));
    assert_ne!(back.outcome, OperationOutcome::Applied);
    assert!(commands(&seen).is_empty());

    let returned = shell.handle_operation(Command::Run("desk.returnToMoment".into()));
    assert_ne!(returned.outcome, OperationOutcome::Rejected);
    assert_eq!(front(&shell), home);
    assert_eq!(shown(&seen), vec![search.to_string()]);
    assert_eq!(map_page(&seen), Some(false));
}

#[test]
fn home_stays_open_and_a_new_tab_shows_it() {
    let (mut shell, _engine, _maps, _seen) = home_shell(Err(MapRefusal::NotAMap));
    let home = front(&shell);
    let shown = shell.handle_operation(Command::Run("tab.new".into()));
    assert_ne!(shown.outcome, OperationOutcome::Rejected);
    assert_eq!(front(&shell), home, "one Home per space");
    assert_eq!(
        shell
            .regular_tabs(shell.windows.focused().unwrap().space)
            .len(),
        1
    );

    navigate_and_commit(&mut shell, home, "example.com");
    let _ = shell.handle_operation(Command::Run("tab.new".into()));
    let fresh = front(&shell);
    assert_ne!(fresh, home);
    assert!(shell.is_home_tab(fresh));
    let _ = shell.handle_operation(Command::Close(fresh));
    assert!(
        shell.items.tab(fresh).is_some(),
        "Home is not closed beside other tabs"
    );
}

#[test]
fn forgetting_a_search_ends_its_map_and_leaves_its_tabs_open() {
    let (mut shell, _engine, maps, _seen) = home_shell(Ok(MapKind::Place));
    run_from_home(&mut shell, "coffee near shibuya", "search", false);
    let search = only_search(&shell);
    let _ = shell.handle_operation(Command::Home(Box::new(HomeCommand::OpenPage {
        background: false,
        search: search.id,
        slot: 0,
        entry: "a1".into(),
        url: Some(url::Url::parse("https://cafe.example/").unwrap()),
    })));
    let page = front(&shell);
    let forgot = shell.handle_operation(Command::Home(Box::new(HomeCommand::ForgetSearch {
        search: search.id,
    })));
    assert_eq!(forgot.outcome, OperationOutcome::Applied);
    assert!(shell.items.tab(page).is_some());
    assert!(shell.home_origin(page).is_none());
    assert_eq!(*maps.forgotten.lock().unwrap(), vec![search.map.unwrap()]);
    assert!(shell.home_records().unwrap().searches.is_empty());
    let again = shell.handle_operation(Command::Home(Box::new(HomeCommand::ForgetSearch {
        search: search.id,
    })));
    assert_eq!(again.reason, OperationReason::HomeSearchUnknown);
}

#[test]
fn a_profile_gone_takes_its_searches_and_memo_with_it() {
    let (mut shell, _engine, maps, _seen) = home_shell(Ok(MapKind::Place));
    run_from_home(&mut shell, "coffee near shibuya", "search", false);
    let search = only_search(&shell);
    shell.home_forget_profile(search.profile);
    assert!(shell.home_records().unwrap().searches.is_empty());
    assert_eq!(*maps.profiles.lock().unwrap(), vec![search.profile]);
    assert_eq!(*maps.forgotten.lock().unwrap(), vec![search.map.unwrap()]);
}

#[test]
fn a_row_dragged_away_from_its_search_no_longer_names_it() {
    let (mut shell, _engine, _maps, _seen) = private_home_shell();
    let home = front(&shell);
    run_from_home(&mut shell, "coffee near shibuya", "search", false);
    let search = only_search(&shell).id;
    let mut pages = Vec::new();
    for entry in ["a1", "a2"] {
        let _ = shell.handle_operation(Command::Home(Box::new(HomeCommand::OpenPage {
            background: false,
            search,
            slot: 0,
            entry: entry.into(),
            url: Some(url::Url::parse(&format!("https://{entry}.example/")).unwrap()),
        })));
        pages.push(front(&shell));
    }
    let space = shell.windows.focused().unwrap().space;
    let today = Placement::Space {
        space,
        section: SpaceSection::Today,
    };
    let roots = shell.items.roots(today).to_vec();
    let at = roots.iter().position(|id| *id == pages[0]).unwrap();
    assert_eq!(
        roots.get(at + 1),
        Some(&pages[1]),
        "a search's rows stay together"
    );

    // A tab dropped between them moves past them.
    let _ = shell.handle_operation(Command::SetTabEssential {
        id: home,
        essential: false,
        before: Some(pages[1]),
    });
    let roots = shell.items.roots(today).to_vec();
    let position = |id: ItemId| roots.iter().position(|root| *root == id).unwrap();
    assert_eq!(position(pages[1]), position(pages[0]) + 1);
    assert_eq!(position(home), position(pages[1]) + 1);
    assert!(shell.home_origin(home).is_none());

    // One dragged away from them no longer names the search.
    let _ = shell.handle_operation(Command::SetTabEssential {
        id: pages[1],
        essential: false,
        before: None,
    });
    let roots = shell.items.roots(today).to_vec();
    assert_eq!(roots.last(), Some(&pages[1]));
    assert_ne!(roots[roots.len() - 2], pages[0]);
    assert!(shell.home_origin(pages[1]).is_none());
    assert!(shell.home_origin(pages[0]).is_some());
}

#[test]
fn a_page_the_map_offers_no_address_for_opens_nothing() {
    let (mut shell, _engine, _maps, _seen) = home_shell(Ok(MapKind::Place));
    let home = front(&shell);
    run_from_home(&mut shell, "coffee near shibuya", "search", false);
    let search = only_search(&shell).id;
    let refused = shell.handle_operation(Command::Home(Box::new(HomeCommand::OpenPage {
        background: false,
        search,
        slot: 0,
        entry: "a1".into(),
        url: None,
    })));
    assert_eq!(refused.reason, OperationReason::HomeTargetUnavailable);
    assert_eq!(front(&shell), home);
    shell.tab_preferences.home_mode = HomeMode::Classic;
    let off = shell.handle_operation(Command::Home(Box::new(HomeCommand::FocusSearch { search })));
    assert_eq!(off.reason, OperationReason::HomeUnavailable);
}

#[test]
fn a_space_left_with_home_in_front_shows_home_on_return() {
    let (mut shell, _engine, _maps, _seen) = home_shell(Err(MapRefusal::NotAMap));
    let first = shell.windows.focused().unwrap().space;
    let page = front(&shell);
    navigate_and_commit(&mut shell, page, "example.com");
    let _ = shell.handle_operation(Command::Run("tab.new".into()));
    assert!(shell.is_home_tab(front(&shell)));

    let _ = shell.handle_operation(Command::Space(Box::new(crate::api::SpaceCommand::Create {
        name: "Second".into(),
        look: zephium_core::spaces::SpaceLook::default(),
    })));
    let second = shell.windows.focused().unwrap().space;
    assert_ne!(second, first);
    let switch = |shell: &mut Shell, space| {
        shell.handle_operation(Command::Space(Box::new(crate::api::SpaceCommand::Switch(
            space,
        ))))
    };
    let _ = switch(&mut shell, first);
    assert!(shell.is_home_tab(front(&shell)));
    let _ = switch(&mut shell, second);
    let _ = switch(&mut shell, first);
    assert!(shell.is_home_tab(front(&shell)), "Home is back in front");

    shell.handle(Command::Engine(EngineEvent::TitleChanged {
        id: page,
        title: "Example".into(),
    }));
    let _ = shell.handle_operation(Command::Activate(page));
    let _ = switch(&mut shell, second);
    let _ = switch(&mut shell, first);
    assert_eq!(front(&shell), page, "the page left in front comes back");
}

#[test]
fn home_commands_and_documents_log_no_address() {
    let url = engine_url("coffee near shibuya");
    let command = HomeCommand::ReadResults {
        map: MapId(1),
        ready: Reply::new(|_| {}),
        url: url.clone(),
        done: Reply::new(|_| {}),
    };
    let document = ResultsDocument {
        url,
        html: PageHtml("<a href='https://cafe.example/'>Cafe</a>".into()),
        truncated: false,
    };
    for logged in [
        format!("{:?}", Command::Home(Box::new(command))),
        format!("{document:?}"),
    ] {
        assert!(
            !logged.contains("http") && !logged.contains("coffee"),
            "{logged}"
        );
    }
}

#[test]
fn every_way_to_a_new_tab_shows_the_one_home_of_its_space() {
    let (mut shell, _engine, _maps, _seen) = home_shell(Err(MapRefusal::NotAMap));
    let first_space = shell.windows.focused().unwrap().space;
    let home = front(&shell);
    for _ in 0..2 {
        let _ = shell.handle_operation(Command::Run("tab.new".into()));
        assert_eq!(front(&shell), home);
        let _ = shell.handle_operation(Command::Open);
        assert_eq!(front(&shell), home);
    }
    assert_eq!(shell.regular_tabs(first_space), vec![home]);

    let _ = shell.handle_operation(Command::Space(Box::new(crate::api::SpaceCommand::Create {
        name: "Second".into(),
        look: zephium_core::spaces::SpaceLook::default(),
    })));
    let second = front(&shell);
    assert!(shell.is_home_tab(second));
    let _ = shell.handle_operation(Command::Run("tab.new".into()));
    assert_eq!(front(&shell), second);
    assert_eq!(homes(&shell), vec![second]);
    let _ = shell.handle_operation(Command::Space(Box::new(crate::api::SpaceCommand::Switch(
        first_space,
    ))));
    // A blank tab left behind is not kept; the space gets one Home again.
    assert_eq!(shell.regular_tabs(first_space), vec![front(&shell)]);
    assert_eq!(homes(&shell), vec![front(&shell)]);

    let before: Vec<_> = shell.profiles.iter().map(|profile| profile.id).collect();
    let created = shell.handle_operation(Command::CreateProfile {
        name: "Work".into(),
        avatar: zephium_core::profiles::ProfileAvatar {
            style: zephium_core::profiles::ProfileAvatarStyle::Symbol,
            color: 2,
            symbol: 5,
            revision: 0,
        },
        photo: None,
        switch: false,
    });
    assert_eq!(created.outcome, OperationOutcome::Applied);
    let work = shell
        .profiles
        .iter()
        .map(|profile| profile.id)
        .find(|id| !before.contains(id))
        .unwrap();
    let personal = shell.windows.focused().unwrap().profile;
    let _ = shell.handle_operation(Command::SwitchProfile(work));
    let work_home = front(&shell);
    assert!(shell.is_home_tab(work_home));
    let _ = shell.handle_operation(Command::Run("tab.new".into()));
    assert_eq!(front(&shell), work_home);
    assert_eq!(homes(&shell), vec![work_home]);
    let _ = shell.handle_operation(Command::SwitchProfile(personal));
    assert_eq!(homes(&shell), vec![front(&shell)]);

    shell.handle(Command::Run("window.newPrivate".into()));
    let private = front(&shell);
    assert!(shell.is_home_tab(private));
    let _ = shell.handle_operation(Command::Run("tab.new".into()));
    assert_eq!(front(&shell), private);
    assert_eq!(homes(&shell), vec![private]);
}

#[test]
fn a_new_tab_page_setting_opens_that_page_and_leaves_home_to_private() {
    let (mut shell, engine, _maps, _seen) = home_shell(Err(MapRefusal::NotAMap));
    let space = shell.windows.focused().unwrap().space;
    let first = front(&shell);
    let destination = "https://start.example/";
    shell.handle(Command::SetAppSetting {
        key: "tabs.new-page".into(),
        value: destination.into(),
    });
    assert!(!shell.is_home_tab(first));
    let mut opened = Vec::new();
    for _ in 0..2 {
        let _ = shell.handle_operation(Command::Run("tab.new".into()));
        let tab = front(&shell);
        assert!(!opened.contains(&tab) && tab != first);
        assert!(engine
            .calls()
            .iter()
            .any(|call| call.contains(&tab.to_string()) && call.contains(destination)));
        opened.push(tab);
    }
    assert_eq!(shell.regular_tabs(space).len(), 3);
    assert!(homes(&shell).is_empty());

    shell.handle(Command::Run("window.newPrivate".into()));
    let private = front(&shell);
    assert!(shell.is_home_tab(private), "a private new tab is Home");
    let _ = shell.handle_operation(Command::Run("tab.new".into()));
    assert_eq!(front(&shell), private);
}

#[test]
fn a_private_search_keeps_its_map_private_and_ends_with_the_session() {
    let (mut shell, _engine, maps, _seen) = home_shell(Ok(MapKind::Place));
    let regular = shell.windows.focused().unwrap().profile;
    shell.handle(Command::Run("window.newPrivate".into()));
    let private = shell.windows.focused().unwrap().profile;
    assert_ne!(private, regular);
    assert!(shell.is_home_tab(front(&shell)));
    run_from_home(&mut shell, "coffee near shibuya", "search", false);
    let search = only_search(&shell);
    assert_eq!(search.profile, private);
    let started = maps.started.lock().unwrap().clone();
    assert_eq!(started.len(), 1);
    assert!(started[0].private, "the map reads and writes no memo");
    assert_eq!(started[0].profile, private);

    // ⌘W on the lone private Home ends the session, and its searches go.
    let _ = shell.handle_operation(Command::Run("tab.close".into()));
    assert_eq!(shell.windows.focused().unwrap().profile, regular);
    assert_eq!(*maps.profiles.lock().unwrap(), vec![private]);
    assert_eq!(*maps.forgotten.lock().unwrap(), vec![search.map.unwrap()]);
    assert!(shell.home_records().unwrap().searches.is_empty());
}

#[test]
fn home_alone_in_a_regular_space_stays_on_close() {
    let (mut shell, _engine, _maps, _seen) = home_shell(Err(MapRefusal::NotAMap));
    let home = front(&shell);
    let space = shell.windows.focused().unwrap().space;
    for _ in 0..2 {
        let _ = shell.handle_operation(Command::Run("tab.close".into()));
        assert_eq!(front(&shell), home);
        assert_eq!(shell.regular_tabs(space), vec![home]);
    }

    // Beside another tab, ⌘W on Home does nothing either.
    navigate_and_commit(&mut shell, home, "example.com");
    let _ = shell.handle_operation(Command::Run("tab.new".into()));
    let fresh = front(&shell);
    assert!(shell.is_home_tab(fresh));
    let _ = shell.handle_operation(Command::Run("tab.close".into()));
    assert_eq!(front(&shell), fresh);
    assert_eq!(shell.regular_tabs(space).len(), 2);
}

#[test]
fn a_link_from_a_page_of_a_search_joins_its_run_and_closing_returns_to_its_opener() {
    let (mut shell, _engine, _maps, seen) = private_home_shell();
    let home = front(&shell);
    run_from_home(&mut shell, "coffee near shibuya", "search", false);
    let search = only_search(&shell).id;
    let first = open_page(&mut shell, search, "a1");
    commit_url(&mut shell, first, "https://a1.example/");
    let second = open_page(&mut shell, search, "a2");
    let _ = shell.handle_operation(Command::Activate(first));
    let before = today(&shell);
    shell.handle(Command::Engine(EngineEvent::NewWindowRequested {
        id: first,
        url: "https://menu.example/".into(),
    }));
    let link = today(&shell)
        .into_iter()
        .find(|id| !before.contains(id))
        .expect("the link opened a tab");
    assert_eq!(
        shell.home_origin(link),
        Some(Origin {
            search,
            opener: Some(first),
        })
    );
    assert_eq!(shell.home_tab_search(link).unwrap().id, search.to_string());
    let roots = today(&shell);
    let at = roots.iter().position(|id| *id == first).unwrap();
    assert_eq!(roots[at..at + 3], [first, second, link], "after its run");

    let _ = shell.handle_operation(Command::Activate(link));
    seen.lock().unwrap().clear();
    let _ = shell.handle_operation(Command::Close(link));
    assert_eq!(front(&shell), first, "the opener takes over");
    assert!(shown(&seen).is_empty());

    // Opened from Home itself: Home takes over, at the search.
    let _ = shell.handle_operation(Command::Close(first));
    assert_eq!(front(&shell), home);
    assert_eq!(shown(&seen), vec![search.to_string()]);

    // An opener closed first is no longer one.
    let _ = shell.handle_operation(Command::Activate(second));
    shell.handle(Command::Engine(EngineEvent::NewWindowRequested {
        id: second,
        url: "https://menu.example/".into(),
    }));
    let orphan = *today(&shell).last().unwrap();
    assert_eq!(shell.home_origin(orphan).unwrap().opener, Some(second));
    let _ = shell.handle_operation(Command::Close(second));
    assert_eq!(shell.home_origin(orphan).unwrap().opener, None);
    let _ = shell.handle_operation(Command::Activate(orphan));
    seen.lock().unwrap().clear();
    let _ = shell.handle_operation(Command::Close(orphan));
    assert_eq!(front(&shell), home);
    assert_eq!(shown(&seen), vec![search.to_string()]);
}

#[test]
fn a_tab_not_opened_from_home_follows_tabs_after_close() {
    for preference in ["next", "previous"] {
        let (mut shell, _engine, _maps, seen) = home_shell(Err(MapRefusal::NotAMap));
        shell.operation_set_app_setting("tabs.after-close".into(), preference.into());
        let mut pages = Vec::new();
        for host in ["one.example", "two.example", "three.example"] {
            let _ = shell.handle_operation(Command::Run("tab.new".into()));
            let tab = front(&shell);
            navigate_and_commit(&mut shell, tab, host);
            pages.push(tab);
        }
        let window = shell.windows.focused().unwrap();
        let pool = shell.successor_pool(window);
        assert_eq!(pool.len(), 3, "{preference}");
        let middle = pool[1];
        let expected = match preference {
            "next" => pool[2],
            _ => pool[0],
        };
        let _ = shell.handle_operation(Command::Activate(middle));
        seen.lock().unwrap().clear();
        let _ = shell.handle_operation(Command::Close(middle));
        assert_eq!(front(&shell), expected, "{preference}");
        assert!(shown(&seen).is_empty(), "{preference}");
        assert!(homes(&shell).is_empty(), "{preference}");
    }
}

/// Runs `text` from Home as a map and opens one page from it, so the next
/// search does not let it go, then brings Home back to the front.
fn kept_search(shell: &mut Shell, home: ItemId, text: &str) -> zephium_core::home::Search {
    let _ = shell.handle_operation(Command::Activate(home));
    run_from_home(shell, text, "search", false);
    let search = search_of(shell, text);
    open_page(shell, search.id, "a1");
    let _ = shell.handle_operation(Command::Activate(home));
    search_of(shell, text)
}

fn results_tab(shell: &mut Shell, map: MapId, text: &str) -> ItemId {
    let _answer = read(shell, |done| HomeCommand::ReadResults {
        map,
        ready: Reply::new(|_| {}),
        url: engine_url(text),
        done,
    });
    shell
        .home
        .searches
        .by_map(map)
        .and_then(|search| search.results)
        .expect("a results tab opened")
}

#[test]
fn the_thirty_third_search_lets_go_of_the_oldest_and_its_tabs() {
    let (mut shell, _engine, maps, _seen) = private_home_shell();
    let home = front(&shell);
    let oldest = kept_search(&mut shell, home, "query 0");
    let page = oldest.pages[0].tab;
    assert!(shell.home_tab_search(page).is_some());
    let unseen = results_tab(&mut shell, oldest.map.unwrap(), "query 0");
    for n in 1..=MAX_SEARCHES_PER_PROFILE {
        kept_search(&mut shell, home, &format!("query {n}"));
        assert_eq!(front(&shell), home);
    }
    let kept = shell.home_records().unwrap().searches;
    assert_eq!(kept.len(), MAX_SEARCHES_PER_PROFILE);
    assert!(kept.iter().all(|search| search.id != oldest.id));
    assert!(kept.iter().any(|search| search.text == "query 1"));
    assert!(shell.items.tab(page).is_some(), "its pages stay open");
    assert!(shell.home_origin(page).is_none());
    assert!(shell.home_tab_search(page).is_none());
    assert!(
        shell.items.tab(unseen).is_none(),
        "a results tab never in front closes with it"
    );
    assert_eq!(*maps.forgotten.lock().unwrap(), vec![oldest.map.unwrap()]);
}

#[test]
fn at_most_eight_results_reads_wait_at_once() {
    use super::super::home::MAX_PENDING_READS;
    let (mut shell, _engine, _maps, _seen) = private_home_shell();
    let home = front(&shell);
    let mut waiting = Vec::new();
    for n in 0..MAX_PENDING_READS {
        let text = format!("query {n}");
        let map = kept_search(&mut shell, home, &text).map.unwrap();
        waiting.push(read(&mut shell, |done| HomeCommand::ReadResults {
            map,
            ready: Reply::new(|_| {}),
            url: engine_url(&text),
            done,
        }));
    }
    let tabs = today(&shell).len();
    let text = format!("query {MAX_PENDING_READS}");
    let map = kept_search(&mut shell, home, &text).map.unwrap();
    let tabs = tabs + 1;
    let refused = read(&mut shell, |done| HomeCommand::ReadResults {
        map,
        ready: Reply::new(|_| {}),
        url: engine_url(&text),
        done,
    });
    assert_eq!(
        refused.try_recv().unwrap(),
        Err(ResultsRefusal::Unavailable)
    );
    assert_eq!(today(&shell).len(), tabs, "no tab opens for it");
    assert_eq!(search_of(&shell, &text).results, None);
    assert_eq!(shell.home.reads.len(), MAX_PENDING_READS);
    assert!(waiting.iter().all(|answer| answer.try_recv().is_err()));
}

#[test]
fn asking_the_same_search_again_reads_its_results_tab_and_opens_no_other() {
    let (_directory, mut shell, engine, _maps, _seen) = durable_home_shell(Ok(MapKind::Place));
    run_from_home(&mut shell, "coffee near shibuya", "search", false);
    let map = only_search(&shell).map.unwrap();
    let url = engine_url("coffee near shibuya");
    let rewritten = format!("{url}&ia=web");
    let first = read(&mut shell, |done| HomeCommand::ReadResults {
        map,
        ready: Reply::new(|_| {}),
        url: url.clone(),
        done,
    });
    let tab = only_search(&shell).results.unwrap();
    loaded(&mut shell, tab, &rewritten);
    answered(
        &mut shell,
        tab,
        read_id(&engine, 0),
        &rewritten,
        "<main>one</main>",
    );
    assert_eq!(
        first.try_recv().unwrap().unwrap().html.0,
        "<main>one</main>"
    );
    let tabs = today(&shell).len();
    let navigated = navigations(&engine, tab);

    // The engine rewrote the address: the same tab is read as it is.
    let again = read(&mut shell, |done| HomeCommand::ReadResults {
        map,
        ready: Reply::new(|_| {}),
        url: url.clone(),
        done,
    });
    assert_eq!(only_search(&shell).results, Some(tab));
    assert_eq!(today(&shell).len(), tabs);
    assert_eq!(navigations(&engine, tab), navigated);
    assert_eq!(reads(&engine).len(), 2, "read at once");
    answered(
        &mut shell,
        tab,
        read_id(&engine, 1),
        &rewritten,
        "<main>two</main>",
    );
    assert_eq!(
        again.try_recv().unwrap().unwrap().html.0,
        "<main>two</main>"
    );

    // The person took the tab elsewhere: that tab is sent back.
    navigate_and_commit(&mut shell, tab, "example.com");
    let navigated = navigations(&engine, tab);
    let back = read(&mut shell, |done| HomeCommand::ReadResults {
        map,
        ready: Reply::new(|_| {}),
        url: url.clone(),
        done,
    });
    assert_eq!(only_search(&shell).results, Some(tab));
    assert_eq!(today(&shell).len(), tabs);
    assert_eq!(navigations(&engine, tab), navigated + 1);
    assert_eq!(reads(&engine).len(), 2, "nothing is read while it loads");
    loaded(&mut shell, tab, url.as_str());
    answered(
        &mut shell,
        tab,
        read_id(&engine, 2),
        url.as_str(),
        "<main>three</main>",
    );
    assert_eq!(
        back.try_recv().unwrap().unwrap().html.0,
        "<main>three</main>"
    );

    // Only once it is closed does another tab open.
    let _ = shell.handle_operation(Command::Close(tab));
    let _fresh = read(&mut shell, |done| HomeCommand::ReadResults {
        map,
        ready: Reply::new(|_| {}),
        url: url.clone(),
        done,
    });
    let fresh = only_search(&shell).results.unwrap();
    assert_ne!(fresh, tab);
    assert_eq!(today(&shell).len(), tabs);
}

#[test]
fn a_results_tab_showing_another_page_is_never_read() {
    let (_directory, mut shell, engine, _maps, _seen) = durable_home_shell(Ok(MapKind::Place));
    let home = front(&shell);
    run_from_home(&mut shell, "coffee near shibuya", "search", false);
    let map = only_search(&shell).map.unwrap();
    let url = engine_url("coffee near shibuya");
    let elsewhere = [
        engine_url("tea near shibuya").to_string(),
        SearchEngine::Bing
            .search("coffee near shibuya")
            .unwrap()
            .to_string(),
        "https://consent.google.com/ml?continue=x".to_owned(),
    ];
    let mut tab = None;
    for (at, shown) in elsewhere.iter().enumerate() {
        let answer = read(&mut shell, |done| HomeCommand::ReadResults {
            map,
            ready: Reply::new(|_| {}),
            url: url.clone(),
            done,
        });
        let results = only_search(&shell).results.unwrap();
        assert_eq!(*tab.get_or_insert(results), results, "one tab, case {at}");
        assert!(shell.discard_protected_leaves().contains(&results));
        loaded(&mut shell, results, shown);
        assert_eq!(
            answer.try_recv().unwrap(),
            Err(ResultsRefusal::Redirected),
            "case {at}"
        );
        assert!(reads(&engine).is_empty(), "never asked, case {at}");
        assert_ne!(front(&shell), results);
        assert!(!shell.discard_protected_leaves().contains(&results));
    }
    let tab = tab.unwrap();
    assert_eq!(front(&shell), home);

    // Read again on a tab that no longer shows the results: refused unread.
    let again = read(&mut shell, |done| HomeCommand::ReadAgain { map, done });
    assert_eq!(again.try_recv().unwrap(), Err(ResultsRefusal::Redirected));
    assert!(reads(&engine).is_empty());

    // A document that comes back as another search's is not this one's.
    let answer = read(&mut shell, |done| HomeCommand::ReadResults {
        map,
        ready: Reply::new(|_| {}),
        url: url.clone(),
        done,
    });
    loaded(&mut shell, tab, url.as_str());
    assert_eq!(reads(&engine).len(), 1);
    answered(
        &mut shell,
        tab,
        read_id(&engine, 0),
        engine_url("tea near shibuya").as_str(),
        "<main>tea</main>",
    );
    assert_eq!(answer.try_recv().unwrap(), Err(ResultsRefusal::Redirected));
    assert!(shell.home.reads.is_empty());
}

#[test]
fn a_map_can_only_reread_results_the_person_opened() {
    let (_directory, mut shell, engine, _maps, _seen) =
        durable_home_shell(Ok(MapKind::Destinations));
    run_from_home(&mut shell, "coffee near shibuya", "search", false);
    let map = only_search(&shell).map.unwrap();
    let unopened = read(&mut shell, |done| HomeCommand::ReadOpenedResults {
        map,
        done,
    });
    assert_eq!(
        unopened.try_recv().unwrap(),
        Err(ResultsRefusal::Unavailable)
    );
    assert!(only_search(&shell).results.is_none());
    assert!(reads(&engine).is_empty());
}

#[test]
fn a_rejected_top_up_leaves_the_first_results_tab_intact() {
    let (_directory, mut shell, engine, _maps, _seen) =
        durable_home_shell(Ok(MapKind::Destinations));
    let query = "coffee near shibuya";
    run_from_home(&mut shell, query, "search", false);
    let search = only_search(&shell);
    let map = search.map.unwrap();
    let first = engine_url(query);
    let initial = read(&mut shell, |done| HomeCommand::ReadResults {
        map,
        ready: Reply::new(|_| {}),
        url: first.clone(),
        done,
    });
    let tab = only_search(&shell).results.unwrap();
    loaded(&mut shell, tab, first.as_str());
    answered(
        &mut shell,
        tab,
        read_id(&engine, 0),
        first.as_str(),
        "<main>one</main>",
    );
    assert_eq!(initial.try_recv().unwrap().unwrap().url, first);
    let mut next = url::Url::parse("https://html.duckduckgo.com/html/").unwrap();
    next.query_pairs_mut()
        .append_pair("q", query)
        .append_pair("s", "10");
    let refused = read(&mut shell, |done| HomeCommand::ReadResults {
        map,
        ready: Reply::new(|_| {}),
        url: next.clone(),
        done,
    });
    assert_eq!(refused.try_recv().unwrap(), Err(ResultsRefusal::Unknown));
    assert_eq!(only_search(&shell).results, Some(tab));
    assert_eq!(shell.items.tab(tab).unwrap().url.as_ref(), Some(&first));
    assert_eq!(reads(&engine).len(), 1);
}

#[test]
fn view_source_still_works_while_home_reads_a_results_page() {
    let (_directory, mut shell, engine, _maps, _seen) = durable_home_shell(Ok(MapKind::Place));
    let home = front(&shell);
    run_from_home(&mut shell, "coffee near shibuya", "search", false);
    let map = only_search(&shell).map.unwrap();
    let url = engine_url("coffee near shibuya");
    let answer = read(&mut shell, |done| HomeCommand::ReadResults {
        map,
        ready: Reply::new(|_| {}),
        url: url.clone(),
        done,
    });
    let tab = only_search(&shell).results.unwrap();
    loaded(&mut shell, tab, url.as_str());
    present_committed(&mut shell, tab, url.as_str());
    assert_eq!(reads(&engine).len(), 1);
    let extract = |tab: ItemId| {
        Command::Engine(EngineEvent::HtmlExtracted {
            id: tab,
            html: "<html>source</html>".into(),
            truncated: false,
        })
    };

    // Another tab's source, while the read waits.
    navigate_and_commit(&mut shell, home, "docs.example");
    let asked = shell.handle_operation(Command::Run("page.viewSource".into()));
    assert_eq!(asked.outcome, OperationOutcome::Deferred);
    shell.handle(extract(home));
    let source = front(&shell);
    assert_ne!(source, home);
    assert!(shell.items.tab(source).unwrap().url.is_none());
    assert!(answer.try_recv().is_err(), "the read still waits");

    // The results tab's own source, while the read waits on it.
    let _ = shell.handle_operation(Command::Activate(tab));
    let asked = shell.handle_operation(Command::Run("page.viewSource".into()));
    assert_eq!(asked.outcome, OperationOutcome::Deferred);
    shell.handle(extract(tab));
    let own = front(&shell);
    assert!(own != tab && own != source);
    assert!(
        answer.try_recv().is_err(),
        "the source answer is not the read"
    );

    answered(
        &mut shell,
        tab,
        read_id(&engine, 0),
        url.as_str(),
        "<main>results</main>",
    );
    assert_eq!(
        answer.try_recv().unwrap().unwrap().html.0,
        "<main>results</main>"
    );
    assert_eq!(front(&shell), own, "the read opens nothing");
}

fn shown_rows(seen: &Seen) -> Vec<(String, Option<u8>, Option<String>)> {
    seen.lock()
        .unwrap()
        .iter()
        .filter_map(|projection| match projection {
            Projection::HomeShow {
                search,
                slot,
                entry,
            } => Some((search.clone(), *slot, entry.clone())),
            _ => None,
        })
        .collect()
}

#[test]
fn asking_again_restarts_a_map_whose_driver_is_gone_and_reuses_one_still_held() {
    let (mut shell, _engine, maps, seen) = home_shell(Ok(MapKind::Place));
    run_from_home(&mut shell, "coffee near shibuya", "search", false);
    let search = only_search(&shell);
    let first = search.map.unwrap();

    // Held, finished or not: shown again, nothing started.
    let again = run_from_home(&mut shell, "coffee near shibuya", "search", false);
    assert_eq!(again.reason, OperationReason::HomeMapStarted);
    assert_eq!(maps.started.lock().unwrap().len(), 1);
    assert_eq!(only_search(&shell).map, Some(first));

    // The host gave up its driver: a new map for the same search.
    let waiting = read(&mut shell, |done| HomeCommand::ReadResults {
        map: first,
        ready: Reply::new(|_| {}),
        url: engine_url("coffee near shibuya"),
        done,
    });
    maps.dropped.lock().unwrap().push(first);
    seen.lock().unwrap().clear();
    let restarted = run_from_home(&mut shell, "coffee near shibuya", "search", false);
    assert_eq!(restarted.reason, OperationReason::HomeMapStarted);
    let started = maps.started.lock().unwrap().clone();
    assert_eq!(started.len(), 2);
    let second = started[1].map;
    assert_ne!(second, first);
    assert_eq!(started[1].search, search.id);
    let record = only_search(&shell);
    assert_eq!(record.id, search.id);
    assert_eq!(record.map, Some(second));
    assert_eq!(record.kind, SearchKind::Place);
    assert_eq!(*maps.forgotten.lock().unwrap(), vec![first]);
    assert_eq!(waiting.try_recv().unwrap(), Err(ResultsRefusal::Unknown));
    assert_eq!(shown(&seen), vec![search.id.to_string()]);

    // The new map is held: asked again, it is shown, not started.
    run_from_home(&mut shell, "coffee near shibuya", "search", false);
    assert_eq!(maps.started.lock().unwrap().len(), 2);
}

#[test]
fn home_is_shown_at_the_row_a_closed_page_was_opened_from() {
    let (mut shell, _engine, _maps, seen) = private_home_shell();
    let home = front(&shell);
    run_from_home(&mut shell, "coffee near shibuya", "search", false);
    let search = only_search(&shell).id;
    let opened = shell.handle_operation(Command::Home(Box::new(HomeCommand::OpenPage {
        background: false,
        search,
        slot: 1,
        entry: "0123456789abcdef".into(),
        url: Some(url::Url::parse("https://cafe.example/menu").unwrap()),
    })));
    assert_eq!(
        opened.outcome,
        OperationOutcome::OpenedNotKept {
            refusal: zephium_ipc::DeskSaveRefusal::Unavailable,
        }
    );
    let page = front(&shell);
    seen.lock().unwrap().clear();
    let _ = shell.handle_operation(Command::Close(page));
    assert_eq!(front(&shell), home);
    assert_eq!(
        shown_rows(&seen),
        vec![(
            search.to_string(),
            Some(1),
            Some("0123456789abcdef".to_owned())
        )]
    );

    // The results page has no row.
    let _ = shell.handle_operation(Command::Home(Box::new(HomeCommand::OpenResults { search })));
    let results = front(&shell);
    assert_ne!(results, home);
    seen.lock().unwrap().clear();
    let _ = shell.handle_operation(Command::Close(results));
    assert_eq!(shown_rows(&seen), vec![(search.to_string(), None, None)]);

    // Nor has a click on the group's title.
    seen.lock().unwrap().clear();
    let _ = shell.handle_operation(Command::Home(Box::new(HomeCommand::FocusSearch { search })));
    assert_eq!(shown_rows(&seen), vec![(search.to_string(), None, None)]);

    // Nor an address.
    run_from_home(&mut shell, "docs.rs", "url", false);
    let address = search_of(&shell, "docs.rs").id;
    let docs = front(&shell);
    let _ = shell.handle_operation(Command::Run("tab.new".into()));
    let _ = shell.handle_operation(Command::Activate(docs));
    seen.lock().unwrap().clear();
    let _ = shell.handle_operation(Command::Close(docs));
    assert_eq!(shown_rows(&seen), vec![(address.to_string(), None, None)]);
}

fn projected_home(seen: &Seen) -> bool {
    seen.lock()
        .unwrap()
        .iter()
        .rev()
        .find_map(|projection| match projection {
            Projection::Items(state) => Some(state.home),
            _ => None,
        })
        .expect("the items were projected")
}

#[test]
fn the_items_say_whether_a_new_tab_here_is_home() {
    let (mut shell, _engine, _maps, seen) = home_shell(Err(MapRefusal::NotAMap));
    shell.project_items();
    assert!(projected_home(&seen));
    let set = |shell: &mut Shell, key: &str, value: &str| {
        shell.handle(Command::SetAppSetting {
            key: key.into(),
            value: value.into(),
        });
    };

    set(&mut shell, "home.mode", "classic");
    assert!(!projected_home(&seen), "classic");
    set(&mut shell, "home.mode", "home");
    assert!(projected_home(&seen));

    set(&mut shell, "tabs.new-page", "https://start.example/");
    assert!(!projected_home(&seen), "a custom new-tab page");
    shell.handle(Command::Run("window.newPrivate".into()));
    assert!(projected_home(&seen), "private keeps Home");
    let _ = shell.handle_operation(Command::Run("tab.close".into()));
    assert!(!shell.incognito_profile(shell.windows.focused().unwrap().profile));
    assert!(!projected_home(&seen), "back to the custom page");
    set(&mut shell, "tabs.new-page", "");
    assert!(projected_home(&seen));
}

#[test]
fn showing_a_search_keeps_its_place_and_asking_it_again_moves_it() {
    let (mut shell, _engine, _maps, _seen) = private_home_shell();
    let home = front(&shell);
    let older = kept_search(&mut shell, home, "query a");
    kept_search(&mut shell, home, "query b");
    let order = |shell: &Shell| -> Vec<String> {
        shell
            .home_records()
            .unwrap()
            .searches
            .into_iter()
            .map(|search| search.text)
            .collect()
    };
    assert_eq!(order(&shell), ["query b", "query a"]);
    let focused = shell.handle_operation(Command::Home(Box::new(HomeCommand::FocusSearch {
        search: older.id,
    })));
    assert_ne!(focused.outcome, OperationOutcome::Rejected);
    assert_eq!(order(&shell), ["query b", "query a"]);
    assert_eq!(search_of(&shell, "query a").at_ms, older.at_ms);

    let _ = shell.handle_operation(Command::Activate(home));
    run_from_home(&mut shell, "query a", "search", false);
    assert_eq!(order(&shell), ["query a", "query b"]);
}

#[test]
fn a_new_search_lets_go_of_the_ones_nothing_came_of_in_its_space() {
    let (mut shell, engine, maps, _seen) = private_home_shell();
    let home = front(&shell);
    let opened = kept_search(&mut shell, home, "opened");

    // A results page loaded in place was in front.
    *maps.answer.lock().unwrap() = Some(Err(MapRefusal::NotAMap));
    run_from_home(&mut shell, "rust lifetimes", "search", false);
    let in_place = search_of(&shell, "rust lifetimes");
    assert_eq!(in_place.results, Some(home));
    assert!(in_place.results_seen);
    let _ = shell.handle_operation(Command::Run("tab.new".into()));
    let home = front(&shell);
    assert!(shell.is_home_tab(home));
    *maps.answer.lock().unwrap() = Some(Ok(MapKind::Place));

    // A background results tab the person looked at.
    run_from_home(&mut shell, "looked at", "search", false);
    let looked = search_of(&shell, "looked at");
    let looked_tab = results_tab(&mut shell, looked.map.unwrap(), "looked at");
    let _ = shell.handle_operation(Command::Activate(looked_tab));
    let _ = shell.handle_operation(Command::Activate(home));
    assert!(search_of(&shell, "looked at").results_seen);

    run_from_home(&mut shell, "docs.rs", "url", false);
    let _ = shell.handle_operation(Command::Run("tab.new".into()));

    let home = front(&shell);
    assert!(shell.is_home_tab(home));

    // A results tab behind Home that was never in front.
    run_from_home(&mut shell, "unseen", "search", false);
    let unseen = search_of(&shell, "unseen");
    let unseen_tab = results_tab(&mut shell, unseen.map.unwrap(), "unseen");
    assert_eq!(front(&shell), home);
    let forgotten = maps.forgotten.lock().unwrap().len();

    run_from_home(&mut shell, "next", "search", false);
    let texts: Vec<String> = shell
        .home_records()
        .unwrap()
        .searches
        .into_iter()
        .map(|search| search.text)
        .collect();
    assert_eq!(
        texts,
        ["next", "docs.rs", "looked at", "rust lifetimes", "opened"]
    );
    assert!(shell.items.tab(unseen_tab).is_none(), "its tab closed");
    assert!(shell.items.tab(looked_tab).is_some());
    assert!(shell.items.tab(opened.pages[0].tab).is_some());
    let gone = maps.forgotten.lock().unwrap()[forgotten..].to_vec();
    assert_eq!(gone, vec![unseen.map.unwrap()]);
    assert!(!engine.calls().iter().any(|call| call.starts_with("read ")));

    // A search with no results tab at all leaves too.
    run_from_home(&mut shell, "after", "search", false);
    assert!(shell
        .home
        .searches
        .get(search_of(&shell, "after").id)
        .is_some());
    assert!(shell
        .home_records()
        .unwrap()
        .searches
        .iter()
        .all(|search| search.text != "next"));
}

#[test]
fn forgetting_a_search_closes_its_results_tab_only_if_never_in_front() {
    let (mut shell, _engine, _maps, _seen) = private_home_shell();
    let home = front(&shell);
    let unseen = kept_search(&mut shell, home, "unseen");
    let map = unseen.map.unwrap();
    let answer = read(&mut shell, |done| HomeCommand::ReadResults {
        map,
        ready: Reply::new(|_| {}),
        url: engine_url("unseen"),
        done,
    });
    let unseen_tab = search_of(&shell, "unseen").results.unwrap();
    let forgot = shell.handle_operation(Command::Home(Box::new(HomeCommand::ForgetSearch {
        search: unseen.id,
    })));
    assert_eq!(forgot.outcome, OperationOutcome::Applied);
    assert!(shell.items.tab(unseen_tab).is_none());
    assert_eq!(
        answer.try_recv().unwrap(),
        Err(ResultsRefusal::Unavailable),
        "settled as for a removed tab"
    );
    assert!(shell.home.reads.is_empty());
    assert!(shell.items.tab(unseen.pages[0].tab).is_some(), "pages stay");
    assert_eq!(front(&shell), home);

    let looked = kept_search(&mut shell, home, "looked");
    let looked_tab = results_tab(&mut shell, looked.map.unwrap(), "looked");
    let _ = shell.handle_operation(Command::Activate(looked_tab));
    let _ = shell.handle_operation(Command::Activate(home));
    let _ = shell.handle_operation(Command::Home(Box::new(HomeCommand::ForgetSearch {
        search: looked.id,
    })));
    assert!(shell.items.tab(looked_tab).is_some(), "a seen one stays");
    assert!(shell.home_origin(looked_tab).is_none());

    // One in front now stays too, whatever its flag says.
    let front_now = kept_search(&mut shell, home, "in front");
    let tab = results_tab(&mut shell, front_now.map.unwrap(), "in front");
    shell
        .home
        .searches
        .get_mut(front_now.id)
        .unwrap()
        .results_seen = false;
    let window = shell.windows.focused_mut().unwrap();
    window.active = Some(tab);
    let _ = shell.handle_operation(Command::Home(Box::new(HomeCommand::ForgetSearch {
        search: front_now.id,
    })));
    assert!(shell.items.tab(tab).is_some());
}

#[test]
fn replacing_an_idle_search_leaves_another_spaces_search_alone() {
    let (mut shell, _, _, _) = home_shell(Ok(MapKind::Place));
    let first = shell.windows.focused().unwrap().space;
    run_from_home(&mut shell, "first space", "search", false);
    let initial = only_search(&shell).id;
    shell.handle(Command::Space(Box::new(crate::SpaceCommand::Create {
        name: "Second".into(),
        look: Default::default(),
    })));
    run_from_home(&mut shell, "second space", "search", false);
    let other = only_search(&shell).id;
    shell.handle(Command::Space(Box::new(crate::SpaceCommand::Switch(first))));
    run_from_home(&mut shell, "replacement", "search", false);
    assert!(shell.home.searches.get(initial).is_none());
    assert!(shell.home.searches.get(other).is_some());
}

fn untouched(shell: &Shell) -> Vec<ItemId> {
    let space = shell.windows.focused().unwrap().space;
    shell
        .regular_tabs(space)
        .into_iter()
        .filter(|id| shell.is_untouched_new_tab(*id))
        .collect()
}

#[test]
fn one_home_is_left_per_space_when_home_turns_on_or_after_restore() {
    let store = Arc::new(FakeStore::default());
    store.settings.lock().unwrap().extend([
        ("tabs.startup".to_owned(), "continue".to_owned()),
        ("home.mode".to_owned(), "classic".to_owned()),
    ]);
    let attach = |shell: &mut Shell| {
        shell.handle(Command::Home(Box::new(HomeCommand::Attach(
            HomeMapsAttachment::new(Arc::new(FakeMaps::default())),
        ))));
    };
    let (mut classic, _engine, _screen) = setup_with(store.clone());
    classic.handle(Command::Bootstrap);
    attach(&mut classic);
    classic.handle(Command::Open);
    classic.handle(Command::Open);
    let tabs = untouched(&classic);
    assert_eq!(tabs.len(), 3, "classic opens a blank tab each time");
    let _ = classic.handle_operation(Command::Activate(tabs[1]));
    attach(&mut classic);
    assert_eq!(untouched(&classic), tabs, "classic keeps them all");
    assert!(tabs.iter().all(|id| !classic.is_home_tab(*id)));

    // Turning Home on keeps the one in front.
    classic.handle(Command::SetAppSetting {
        key: "home.mode".into(),
        value: "home".into(),
    });
    assert_eq!(untouched(&classic), vec![tabs[1]]);
    assert_eq!(homes(&classic), vec![tabs[1]]);
    assert_eq!(front(&classic), tabs[1]);
    drop(classic);

    // A blank tab is never saved, so a restore brings back one Home.
    let (mut restored, _engine, _screen) = setup_with(store.clone());
    restored.handle(Command::Bootstrap);
    attach(&mut restored);
    assert_eq!(homes(&restored).len(), 1);
    assert_eq!(untouched(&restored).len(), 1);
    drop(restored);

    // Home mode before anything hosts it: blank tabs gather until Home is
    // attached, then the first is kept when none of them is in front.
    *store.saved.lock().unwrap() = None;
    let (mut early, _engine, _screen) = setup_with(store);
    early.handle(Command::Bootstrap);
    early.handle(Command::Open);
    early.handle(Command::Open);
    let tabs = untouched(&early);
    assert_eq!(tabs.len(), 3);
    navigate_and_commit(&mut early, tabs[0], "example.com");
    let blank = untouched(&early);
    assert_eq!(blank, tabs[1..]);
    let _ = early.handle_operation(Command::Activate(tabs[0]));
    attach(&mut early);
    assert_eq!(homes(&early), vec![blank[0]]);
    assert_eq!(untouched(&early), vec![blank[0]]);
    assert_eq!(front(&early), tabs[0]);
}

fn picture_of(shell: &mut Shell, key: crate::home::PictureKey) -> Option<Vec<u8>> {
    let (send, receive) = std::sync::mpsc::channel();
    shell.handle(Command::Home(Box::new(HomeCommand::ReadPicture {
        key,
        done: Reply::new(move |bytes| {
            let _ = send.send(bytes);
        }),
    })));
    receive.try_recv().unwrap()
}

fn key_of(
    shell: &Shell,
    search: SearchId,
    picture: crate::home::PictureRef,
) -> crate::home::PictureKey {
    crate::home::PictureKey {
        profile: shell.windows.focused().unwrap().profile,
        search,
        node: picture.node,
        revision: picture.revision,
    }
}

fn marks(shell: &mut Shell, map: MapId, icons: Vec<(HomeNode, &str)>) -> Vec<String> {
    let (send, receive) = std::sync::mpsc::channel();
    shell.handle(Command::Home(Box::new(HomeCommand::Marks {
        map,
        icons: icons
            .into_iter()
            .map(|(node, origin)| (node, origin.to_owned()))
            .collect(),
        done: Reply::new(move |requests: crate::home::MarkRequests| {
            let _ = send.send(requests.wanted);
        }),
    })));
    receive.try_recv().unwrap()
}

use zephium_core::home::{HomeNode, HOME_PLACE_SLOTS, MAX_HOME_ALSO, MAX_HOME_PICTURE_BYTES};

#[test]
fn the_results_page_read_for_a_map_is_kept_as_its_picture() {
    let (mut shell, engine, maps, _seen) = private_home_shell();
    let queue = CommandQueue::new();
    shell.self_queue = Some(queue.clone());
    run_from_home(&mut shell, "coffee near shibuya", "search", false);
    let search = only_search(&shell);
    let map = search.map.unwrap();
    let url = engine_url("coffee near shibuya");
    let _answer = read(&mut shell, |done| HomeCommand::ReadResults {
        map,
        ready: Reply::new(|_| {}),
        url: url.clone(),
        done,
    });
    let tab = only_search(&shell).results.unwrap();
    loaded(&mut shell, tab, url.as_str());
    answered(
        &mut shell,
        tab,
        read_id(&engine, 0),
        url.as_str(),
        "<main>r</main>",
    );
    *maps.results.lock().unwrap() = Some(ResultsState::Finished);
    shell.handle(Command::Home(Box::new(HomeCommand::ResultsFinished {
        map,
    })));
    let captures = engine
        .calls()
        .iter()
        .filter(|call| **call == format!("capture-preview {tab}"))
        .count();
    assert_eq!(captures, 1);
    let done = engine.tab_preview_completions.lock().unwrap().remove(0);
    done(Some(vec![4, 2]));
    while let Some(command) = queue.try_recv() {
        shell.handle(command);
    }
    assert!(shell.items.tab(tab).is_none());
    let records = shell.home_records().unwrap();
    let held = records.marks[0].results.expect("the results are pictured");
    assert_eq!(held.node, HomeNode::Results);
    let key = key_of(&shell, search.id, held);
    assert_eq!(picture_of(&mut shell, key), Some(vec![4, 2]));
    for wrong in [
        crate::home::PictureKey {
            revision: key.revision + 1,
            ..key
        },
        crate::home::PictureKey {
            profile: ProfileId::generate(),
            ..key
        },
        crate::home::PictureKey {
            search: SearchId(search.id.0 + 1),
            ..key
        },
        crate::home::PictureKey {
            node: HomeNode::Place(0),
            ..key
        },
    ] {
        assert_eq!(picture_of(&mut shell, wrong), None, "{wrong:?}");
    }
}

#[test]
fn a_frame_taken_under_a_consent_banner_never_becomes_the_picture() {
    let (mut shell, engine, maps, _seen) = private_home_shell();
    let queue = CommandQueue::new();
    shell.self_queue = Some(queue.clone());
    engine
        .veiled_pages
        .store(true, std::sync::atomic::Ordering::Relaxed);
    run_from_home(&mut shell, "coffee near shibuya", "search", false);
    let search = only_search(&shell);
    let map = search.map.unwrap();
    let url = engine_url("coffee near shibuya");
    let _answer = read(&mut shell, |done| HomeCommand::ReadResults {
        map,
        ready: Reply::new(|_| {}),
        url: url.clone(),
        done,
    });
    let tab = only_search(&shell).results.unwrap();
    loaded(&mut shell, tab, url.as_str());
    answered(
        &mut shell,
        tab,
        read_id(&engine, 0),
        url.as_str(),
        "<main>r</main>",
    );
    *maps.results.lock().unwrap() = Some(ResultsState::Finished);
    shell.handle(Command::Home(Box::new(HomeCommand::ResultsFinished {
        map,
    })));
    let calls = engine.calls();
    let read = calls
        .iter()
        .position(|call| *call == format!("read-frame {tab}"))
        .expect("the page is read before its frame is taken");
    let capture = calls
        .iter()
        .position(|call| *call == format!("capture-preview {tab}"))
        .expect("the frame is still taken for the tab switcher");
    assert!(read < capture);
    let done = engine.tab_preview_completions.lock().unwrap().remove(0);
    done(Some(vec![4, 2]));
    while let Some(command) = queue.try_recv() {
        shell.handle(command);
    }
    let records = shell.home_records().unwrap();
    assert_eq!(
        records.marks[0].results, None,
        "a banner's frame is never kept as the page's picture"
    );
}

#[test]
fn a_page_keeps_its_last_picture_after_it_closes_until_its_search_goes() {
    let (mut shell, _engine, _maps, _seen) = private_home_shell();
    let home = front(&shell);
    run_from_home(&mut shell, "coffee near shibuya", "search", false);
    let search = only_search(&shell);
    let page = open_page(&mut shell, search.id, "a1");
    shell.home_preview_taken(page, &[1]);
    shell.home_preview_taken(page, &[2]);
    shell.home_preview_taken(home, &[3]);
    let _ = shell.handle_operation(Command::Close(page));
    let records = shell.home_records().unwrap();
    let held = records.pages[0][0].picture.expect("kept after close");
    assert!(!records.pages[0][0].open);
    assert_eq!(held.node, HomeNode::Page(page));
    let key = key_of(&shell, search.id, held);
    assert_eq!(picture_of(&mut shell, key), Some(vec![2]));
    assert_eq!(records.marks[0].results, None, "Home is no page of it");
    shell.home_preview_taken(page, &[9]);
    assert_eq!(
        shell.home_records().unwrap().pages[0][0].picture,
        Some(held),
        "a closed page is not captured again"
    );
    shell.home_preview_taken(page, &vec![1; MAX_HOME_PICTURE_BYTES + 1]);
    let _ = shell.handle_operation(Command::Home(Box::new(HomeCommand::ForgetSearch {
        search: search.id,
    })));
    assert_eq!(picture_of(&mut shell, key), None);
}

#[test]
fn a_node_wears_only_an_icon_fetched_for_the_origin_it_was_bound_to() {
    let (mut shell, _engine, _maps, _seen) = home_shell(Ok(MapKind::Place));
    run_from_home(&mut shell, "coffee near shibuya", "search", false);
    let map = only_search(&shell).map.unwrap();
    let long = format!("https://{}.example", "a".repeat(260));
    let wanted = marks(
        &mut shell,
        map,
        vec![
            (HomeNode::Place(0), "https://acme.com"),
            (HomeNode::Also(1), "https://other.example"),
            (HomeNode::Also(2), "https://acme.com"),
            (HomeNode::Results, "https://results.example"),
            (HomeNode::Place(HOME_PLACE_SLOTS), "https://slot.example"),
            (HomeNode::Also(MAX_HOME_ALSO), "https://index.example"),
            (HomeNode::Also(3), "https://acme.com/path"),
            (HomeNode::Also(4), "http://plain.example"),
            (HomeNode::Also(5), "https://port.example:8443"),
            (HomeNode::Also(6), "https://user@creds.example"),
        ],
    );
    assert_eq!(wanted, ["https://acme.com", "https://other.example"]);
    assert!(marks(&mut shell, map, vec![(HomeNode::Also(7), &long)]).is_empty());
    let rgba = vec![7; zephium_core::icon::RGBA32_BYTES];
    for (origin, rgba) in [
        ("https://evil.example", rgba.clone()),
        ("https://other.example", vec![7; 10]),
        ("https://acme.com", rgba.clone()),
    ] {
        shell.handle(Command::Home(Box::new(HomeCommand::Icon {
            from_results_page: false,
            map,
            origin: origin.into(),
            rgba,
        })));
    }
    let profile = shell.windows.focused().unwrap().profile;
    for (origin, held) in [
        ("https://acme.com", true),
        ("https://evil.example", false),
        ("https://other.example", false),
    ] {
        assert_eq!(
            shell
                .favicons
                .icon_values
                .contains_key(&(profile, origin.to_owned())),
            held,
            "{origin}"
        );
    }
    let marked = shell.home_records().unwrap().marks[0].clone();
    assert_eq!(marked.places.len(), usize::from(HOME_PLACE_SLOTS));
    assert_eq!(
        marked.places[0]
            .icon
            .as_ref()
            .map(|icon| icon.origin.as_str()),
        Some("https://acme.com")
    );
    assert_eq!(marked.also.len(), 3);
    assert!(marked.also[1].icon.is_none());
    assert!(marked.also[2].icon.is_some());
    assert_eq!(
        marks(
            &mut shell,
            map,
            vec![(HomeNode::Place(0), "https://acme.com")]
        ),
        Vec::<String>::new(),
        "a held icon is not fetched again"
    );
    let too_many = (0..=HOME_PLACE_SLOTS as usize + MAX_HOME_ALSO as usize)
        .map(|_| (HomeNode::Place(1), "https://more.example"))
        .collect();
    assert!(marks(&mut shell, map, too_many).is_empty());
    assert!(marks(
        &mut shell,
        MapId(map.0 + 9),
        vec![(HomeNode::Place(0), "https://x.example")]
    )
    .is_empty());
}

#[test]
fn a_place_keeps_the_picture_it_names_and_a_profile_gone_takes_it() {
    let (mut shell, _engine, _maps, _seen) = home_shell(Ok(MapKind::Place));
    run_from_home(&mut shell, "coffee near shibuya", "search", false);
    let search = only_search(&shell);
    let map = search.map.unwrap();
    for (node, bytes) in [
        (HomeNode::Results, vec![1]),
        (HomeNode::Page(ItemId::generate()), vec![1]),
        (HomeNode::Place(HOME_PLACE_SLOTS), vec![1]),
        (HomeNode::Place(1), vec![1; MAX_HOME_PICTURE_BYTES + 1]),
        (HomeNode::Place(1), Vec::new()),
        (HomeNode::Place(0), vec![5; MAX_HOME_PICTURE_BYTES]),
    ] {
        shell.handle(Command::Home(Box::new(HomeCommand::Picture {
            map,
            node,
            bytes,
        })));
    }
    let marked = shell.home_records().unwrap().marks[0].clone();
    assert_eq!(marked.results, None);
    assert!(marked.places[1].picture.is_none());
    let held = marked.places[0].picture.expect("the place is pictured");
    let key = key_of(&shell, search.id, held);
    assert_eq!(
        picture_of(&mut shell, key).map(|bytes| bytes.len()),
        Some(MAX_HOME_PICTURE_BYTES)
    );
    let profile = shell.windows.focused().unwrap().profile;
    shell.home_forget_profile(profile);
    assert_eq!(
        shell.home.pictures.revision(search.id, HomeNode::Place(0)),
        None
    );
}

#[test]
fn a_private_search_fetches_no_media_and_wears_only_icons_of_pages_it_opened() {
    let (mut shell, _engine, _maps, _seen) = home_shell(Ok(MapKind::Place));
    shell.handle(Command::Run("window.newPrivate".into()));
    let private = shell.windows.focused().unwrap().profile;
    run_from_home(&mut shell, "coffee near shibuya", "search", false);
    let search = only_search(&shell);
    let map = search.map.unwrap();
    let page = open_page(&mut shell, search.id, "a1");
    commit_url(&mut shell, page, "https://a1.example/");
    present_committed(&mut shell, page, "https://a1.example/");
    shell.handle(Command::Engine(EngineEvent::FaviconPixels {
        id: page,
        page_url: "https://a1.example/".into(),
        rgba: vec![3; zephium_core::icon::RGBA32_BYTES],
    }));
    assert!(shell
        .favicons
        .icon_values
        .contains_key(&(private, "https://a1.example".to_owned())));
    let wanted = marks(
        &mut shell,
        map,
        vec![
            (HomeNode::Place(0), "https://a1.example"),
            (HomeNode::Place(1), "https://never.example"),
        ],
    );
    assert!(wanted.is_empty(), "a private map asks for no icon");
    let rgba = vec![7; zephium_core::icon::RGBA32_BYTES];
    shell.handle(Command::Home(Box::new(HomeCommand::Icon {
        from_results_page: false,
        map,
        origin: "https://never.example".into(),
        rgba,
    })));
    shell.handle(Command::Home(Box::new(HomeCommand::Picture {
        map,
        node: HomeNode::Place(1),
        bytes: vec![5; 8],
    })));
    assert!(!shell
        .favicons
        .icon_values
        .contains_key(&(private, "https://never.example".to_owned())));
    let marked = shell.home_records().unwrap().marks[0].clone();
    assert_eq!(
        marked.places[0]
            .icon
            .as_ref()
            .map(|icon| icon.origin.as_str()),
        Some("https://a1.example"),
        "an icon already in this window's memory is shown"
    );
    assert!(marked.places[1].icon.is_none());
    assert!(marked.places[1].picture.is_none());
    shell.home_preview_taken(page, &[1]);
    let held = shell.home_records().unwrap().pages[0][0]
        .picture
        .expect("a page opened in the window is still captured locally");
    let key = key_of(&shell, search.id, held);
    assert_eq!(picture_of(&mut shell, key), Some(vec![1]));
    shell.handle(Command::Home(Box::new(HomeCommand::Icon {
        map,
        origin: "https://never.example".into(),
        rgba: vec![7; zephium_core::icon::RGBA32_BYTES],
        from_results_page: true,
    })));
    assert!(shell
        .favicons
        .icon_values
        .contains_key(&(private, "https://never.example".to_owned())));
}

#[test]
fn a_picture_key_for_another_profile_reads_nothing_from_this_window() {
    let (mut shell, _engine, _maps, _seen) = home_shell(Ok(MapKind::Place));
    let regular = shell.windows.focused().unwrap().profile;
    run_from_home(&mut shell, "coffee near shibuya", "search", false);
    let search = only_search(&shell);
    shell.handle(Command::Home(Box::new(HomeCommand::Picture {
        map: search.map.unwrap(),
        node: HomeNode::Place(0),
        bytes: vec![4; 8],
    })));
    let held = shell.home_records().unwrap().marks[0].places[0]
        .picture
        .expect("the place is pictured");
    let theirs = key_of(&shell, search.id, held);
    assert_eq!(theirs.profile, regular);
    assert_eq!(picture_of(&mut shell, theirs), Some(vec![4; 8]));

    shell.handle(Command::Run("window.newPrivate".into()));
    let private = shell.windows.focused().unwrap().profile;
    assert_ne!(private, regular);
    run_from_home(&mut shell, "tea near ginza", "search", false);
    let mine = shell.home_records().unwrap().searches[0].id;
    let page = open_page(&mut shell, mine, "b1");
    shell.home_preview_taken(page, &[6]);
    let own = shell.home_records().unwrap().pages[0][0].picture.unwrap();
    let own = key_of(&shell, mine, own);
    assert_eq!(own.profile, private);
    assert_eq!(picture_of(&mut shell, own), Some(vec![6]));
    assert_eq!(
        picture_of(&mut shell, theirs),
        None,
        "a well-formed key of another profile is refused"
    );
    assert_eq!(
        picture_of(
            &mut shell,
            crate::home::PictureKey {
                profile: private,
                ..theirs
            }
        ),
        None,
        "nor is its search read under this profile"
    );
}

fn fixture_png() -> Vec<u8> {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD
        .decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+aVt8AAAAASUVORK5CYII=")
        .unwrap()
}

#[test]
fn durable_desk_restart_rebuilds_origins_keeps_closed_pages_and_checks_picture_scope() {
    use zephium_core::work::desk::{DeskPictureName, DeskPictureNode, MAX_DESK_FIND_TERMS};
    use zephium_ipc::desk::{DeskIntentV1, DeskResponseV1};
    use zephium_ipc::work::WorkFailureV1;

    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let store = Arc::new(zephium_store::SqliteStore::open(root).unwrap());
    let (mut shell, _, _, _) = home_shell_with_store(Ok(MapKind::Place), store.clone());
    assert!(shell.bootstrapped);
    let window = shell.windows.focused().unwrap();
    let profile = window.profile;
    let DeskResponseV1::Selected { id: desk } = shell.desk_intent(DeskIntentV1::Create {
        title: "Example places".into(),
    }) else {
        panic!("desk creation failed");
    };
    assert_eq!(
        run_from_home(&mut shell, "example place", "search", false).outcome,
        OperationOutcome::Applied
    );
    let search = shell.home_records().unwrap().searches[0].id;
    let open = |shell: &mut Shell, label| {
        let url = url::Url::parse("https://example.com/place").unwrap();
        assert_eq!(
            shell
                .home_intent(HomeCommand::OpenPage {
                    background: false,
                    search,
                    slot: 0,
                    entry: label,
                    url: Some(url),
                })
                .outcome,
            OperationOutcome::Applied
        );
        front(shell)
    };
    let first = open(&mut shell, "site".into());
    loaded(&mut shell, first, "https://example.com/place");
    let closed = open(&mut shell, "also-0".into());
    loaded(&mut shell, closed, "https://example.com/place");
    shell.home_frame_taken(closed, &fixture_png(), Some(421));
    shell.close_in_any_space(closed);
    assert!(shell.items.tab(closed).is_none());
    shell.persist();
    assert!(store.flush());
    let before = shell.desk_projection().unwrap();
    let closed_page = before
        .pages
        .iter()
        .find(|page| page.closed_ms.is_some())
        .unwrap();
    let name = DeskPictureName::of(&DeskPictureNode::Page {
        page: closed_page.id,
    })
    .unwrap();
    assert!(before.pictures.iter().any(|entry| entry.name == name));
    drop(shell);
    drop(store);

    let store = Arc::new(zephium_store::SqliteStore::open(root).unwrap());
    let (mut shell, engine, _, _) = home_shell_with_store(Err(MapRefusal::NotAMap), store);
    assert_eq!(shell.home_origin(first).unwrap().search, search);
    let rebuilt = shell.desk_projection().unwrap();
    assert_eq!(before.pages, rebuilt.pages);
    assert_eq!(before.pictures, rebuilt.pictures);
    // The pending-map envelope is valid store JSON, while the map port cannot restore it.
    assert_eq!(rebuilt.failed, vec![search]);
    assert_eq!(shell.home_records().unwrap().searches[0].id, search);
    let read_picture = |profile, name: DeskPictureName| {
        let (send, receive) = std::sync::mpsc::channel();
        (
            HomeCommand::DeskPicture {
                profile,
                desk,
                name,
                done: Reply::new(move |reply| send.send(reply).unwrap()),
            },
            receive,
        )
    };
    let (command, receive) = read_picture(profile, name.clone());
    shell.home_command(command);
    assert_eq!(receive.recv().unwrap().unwrap().1, fixture_png());
    let (command, receive) = read_picture(ProfileId::generate(), name.clone());
    shell.home_command(command);
    assert!(receive.recv().unwrap().is_none());

    assert_eq!(closed_page.scroll, 421);
    assert!(matches!(
        shell.desk_intent(DeskIntentV1::PageRestore {
            desk,
            page: closed_page.id
        }),
        DeskResponseV1::Applied
    ));
    let restored = front(&shell);
    let nav = NavigationPresentationId::from_raw(71);
    loaded(&mut shell, restored, &closed_page.url);
    shell.handle(Command::Engine(presentation_ready(
        restored,
        nav,
        &closed_page.url,
    )));
    assert!(engine
        .calls()
        .contains(&format!("restore-scroll {restored} 71 421")));

    let DeskResponseV1::Confirmation { confirmation, .. } =
        shell.desk_intent(DeskIntentV1::ConfirmDelete { id: desk })
    else {
        panic!("missing confirmation");
    };
    let DeskResponseV1::Listed { desks, .. } = shell.desk_intent(DeskIntentV1::List {
        after: None,
        limit: 1,
    }) else {
        panic!("missing desk");
    };
    assert!(matches!(
        shell.desk_intent(DeskIntentV1::Rename {
            id: desk,
            revision: desks[0].revision,
            title: "Renamed".into(),
        }),
        DeskResponseV1::Renamed { .. }
    ));
    assert!(matches!(
        shell.desk_intent(DeskIntentV1::Delete {
            id: desk,
            confirmation
        }),
        DeskResponseV1::Error {
            error: WorkFailureV1::Conflict
        }
    ));
    assert!(matches!(
        shell.desk_intent(DeskIntentV1::Find {
            query: "place ".repeat(MAX_DESK_FIND_TERMS + 1),
            limit: 1,
        }),
        DeskResponseV1::Error {
            error: WorkFailureV1::Capacity
        }
    ));
    let (command, receive) = read_picture(profile, name.clone());
    shell.home_command(command);
    assert!(receive.recv().unwrap().is_some());
    let DeskResponseV1::Confirmation { confirmation, .. } =
        shell.desk_intent(DeskIntentV1::ConfirmDelete { id: desk })
    else {
        panic!("missing fresh confirmation");
    };
    assert!(matches!(
        shell.desk_intent(DeskIntentV1::Delete {
            id: desk,
            confirmation
        }),
        DeskResponseV1::Erased { .. }
    ));
    let (command, receive) = read_picture(profile, name);
    shell.home_command(command);
    assert!(receive.recv().unwrap().is_none());
}

#[test]
fn a_private_home_does_not_admit_a_durable_desk() {
    use zephium_ipc::{
        desk::{DeskIntentV1, DeskResponseV1},
        work::WorkFailureV1,
    };
    let directory = tempfile::tempdir().unwrap();
    let store = Arc::new(zephium_store::SqliteStore::open(directory.path()).unwrap());
    let (mut shell, _, _, _) = home_shell_with_store(Ok(MapKind::Place), store.clone());
    shell.handle(Command::Run("window.newPrivate".into()));
    let profile = shell.windows.focused().unwrap().profile;
    assert!(shell.incognito_profile(profile));
    assert!(shell.is_home_tab(front(&shell)));
    shell.desk_refresh_selection(profile);
    assert_eq!(shell.items_snapshot().unwrap().selected_desk_id, None);
    assert!(matches!(
        shell.desk_intent(DeskIntentV1::Create {
            title: "Private".into()
        }),
        DeskResponseV1::Error {
            error: WorkFailureV1::ProfileUnavailable
        }
    ));
    let _ = run_from_home(&mut shell, "secret place", "search", false);
    let bytes = fixture_png();
    let tab = front(&shell);
    shell.home_preview_taken(tab, &bytes);
    assert!(shell.desk_projection().is_none());
    assert!(store.flush());
    assert!(!directory.path().join("desk-pictures").exists());
    assert!(!directory
        .path()
        .join(format!("profile-{profile}.sqlite"))
        .exists());
}

#[test]
fn desk_ipc_replies_preserve_deletion_refusals() {
    use zephium_core::work::{WorkEnvironmentId, WorkError, WorkRevision};
    use zephium_ipc::desk::DeskIntentV1;

    let store = Arc::new(FakeStore::default());
    let (mut shell, _, _, _) = home_shell_with_store(Err(MapRefusal::NotAMap), store.clone());
    let confirmation = WorkRevision::new(1).unwrap();
    let ordinary = DeskIntentV1::Delete {
        id: WorkEnvironmentId::from(1),
        confirmation,
    };
    let held = DeskIntentV1::HeldDelete {
        key: "1".into(),
        confirmation,
    };
    for (intent, refusal, wire) in [
        (ordinary.clone(), WorkError::Running, "running"),
        (held.clone(), WorkError::Running, "running"),
        (ordinary, WorkError::Conflict, "conflict"),
        (held.clone(), WorkError::Capacity, "capacity"),
        (held, WorkError::CorruptRun, "corrupt_run"),
    ] {
        *store.desk_delete_refusal.lock().unwrap() = Some(refusal);
        let (send, receive) = std::sync::mpsc::channel();
        shell.home_command(HomeCommand::Desk {
            intent: Box::new(intent),
            done: Reply::new(move |reply| send.send(reply).unwrap()),
        });
        assert_eq!(
            serde_json::to_value(receive.recv().unwrap()).unwrap(),
            serde_json::json!({ "kind": "error", "error": wire })
        );
    }
}

#[test]
fn a_running_work_reaches_the_desk_delete_reply() {
    use zephium_core::work::{environment::*, port::*, runtime::*, *};
    use zephium_ipc::{desk::DeskIntentV1, desk::DeskResponseV1, work::WorkFailureV1};

    let directory = tempfile::tempdir().unwrap();
    let store = Arc::new(zephium_store::SqliteStore::open(directory.path()).unwrap());
    let (mut shell, _, _, _) = home_shell_with_store(Err(MapRefusal::NotAMap), store.clone());
    let profile = shell.windows.focused().unwrap().profile;
    let DeskResponseV1::Selected { id: desk } = shell.desk_intent(DeskIntentV1::Create {
        title: "Research".into(),
    }) else {
        panic!("desk creation failed");
    };
    let apply = |request| {
        let (send, receive) = std::sync::mpsc::channel();
        store
            .work_document(
                profile,
                request,
                Box::new(move |reply| send.send(reply).unwrap()),
            )
            .unwrap();
        receive
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap()
            .unwrap()
    };
    let id = WorkId::generate();
    let WorkReply::Snapshot(work) = apply(WorkRequest::Create {
        id,
        objective: "Summarize research".into(),
        author: WorkAuthor::User,
    }) else {
        panic!("work creation failed");
    };
    apply(WorkRequest::Environment {
        call: WorkEnvironmentCall::Command {
            command: WorkCommandId::generate(),
            intent: WorkEnvironmentIntent::Edit {
                id: desk,
                expected: WorkRevision::new(1).unwrap(),
                edit: WorkEnvironmentEdit::Add {
                    reference: WorkEnvironmentReference::Objective { objective: id },
                    area: None,
                },
            },
        },
        space_available: true,
        browser_available: false,
        note_available: false,
    });
    let node = WorkPlanNodeId::generate();
    let WorkReply::Snapshot(work) = apply(WorkRequest::Edit {
        id,
        expected: work.revision,
        author: WorkAuthor::User,
        edit: WorkEdit::ReplaceDraft {
            draft: WorkPlanDraft {
                id: WorkPlanId::generate(),
                nodes: vec![WorkPlanNode {
                    id: node,
                    objective: "Summarize sources".into(),
                    dependencies: vec![],
                    outputs: vec![WorkExpectedOutput {
                        name: "summary".into(),
                        description: "Cited findings".into(),
                        review: WorkOutputReview::SourceMappedNeedsReview,
                    }],
                }],
            },
        },
    }) else {
        panic!("draft update failed");
    };
    let limits = WorkExecutionLimits {
        model_tokens: 8000,
        cost_micro_usd: 10000,
        operations: 32,
        timeout_seconds: 300,
        max_workers: 1,
    };
    apply(WorkRequest::RuntimeCommand {
        id,
        expected: work.revision,
        command: WorkCommandId::generate(),
        intent: WorkRuntimeIntent::Approve {
            spec: WorkExecutionSpec {
                request: None,
                context: None,
                plan_revision: work.plan.as_ref().unwrap().revision,
                limits,
                nodes: vec![WorkNodeExecutionSpec {
                    node,
                    parent: None,
                    capability: WorkCapability::Synthesize,
                    limits,
                }],
            },
        },
    });
    let DeskResponseV1::Confirmation { confirmation, .. } =
        shell.desk_intent(DeskIntentV1::ConfirmDelete { id: desk })
    else {
        panic!("missing confirmation");
    };
    assert!(matches!(
        shell.desk_intent(DeskIntentV1::Delete {
            id: desk,
            confirmation
        }),
        DeskResponseV1::Error {
            error: WorkFailureV1::Running
        }
    ));
    let WorkReply::Environment(WorkEnvironmentReply::Snapshot { snapshot }) =
        apply(WorkRequest::Environment {
            call: WorkEnvironmentCall::Read { id: desk },
            space_available: false,
            browser_available: false,
            note_available: false,
        })
    else {
        panic!("missing desk after running refusal");
    };
    assert!(matches!(
        shell.desk_intent(DeskIntentV1::Rename {
            id: desk,
            revision: snapshot.revision,
            title: "Current research".into(),
        }),
        DeskResponseV1::Renamed { .. }
    ));
    assert!(matches!(
        shell.desk_intent(DeskIntentV1::Delete {
            id: desk,
            confirmation
        }),
        DeskResponseV1::Error {
            error: WorkFailureV1::Conflict
        }
    ));
    assert!(matches!(
        shell.desk_intent(DeskIntentV1::ConfirmDelete { id: desk }),
        DeskResponseV1::Confirmation { confirmation: current, .. } if current != confirmation
    ));
    let scope = shell.desk_agent_scope(desk).unwrap();
    for _ in 0..2 {
        let stop = zephium_ipc::desk_agent::DeskAgentIntentV1::Stop {
            desk,
            request: id,
            command: WorkCommandId::generate(),
        };
        assert!(matches!(
            shell.desk_agent(scope, stop.clone(), &[], Ok(())),
            Ok(crate::home::DeskAgentResult::Applied)
        ));
        assert!(matches!(
            shell.desk_agent(scope, stop, &[], Ok(())),
            Ok(crate::home::DeskAgentResult::Replay(
                zephium_core::work::desk::DeskAgentReceipt::Applied
            ))
        ));
    }
    let WorkReply::Runtime(projected) = apply(WorkRequest::RuntimeRead { id }) else {
        panic!("missing cancelled work");
    };
    assert_eq!(
        projected.executions[0].status,
        WorkExecutionStatus::Cancelled
    );
}

#[test]
fn deleting_a_space_erases_only_its_desks_after_the_session_removes_it() {
    use crate::SpaceCommand;
    use zephium_core::work::desk::{DeskCall, DeskReply};
    use zephium_core::work::port::{WorkReply, WorkRequest};
    use zephium_core::work::WorkError;
    use zephium_ipc::desk::{DeskIntentV1, DeskResponseV1};

    let directory = tempfile::tempdir().unwrap();
    let store = Arc::new(zephium_store::SqliteStore::open(directory.path()).unwrap());
    let (mut shell, _, _, _) = home_shell_with_store(Ok(MapKind::Place), store.clone());
    let profile = shell.windows.focused().unwrap().profile;
    let create = |shell: &mut Shell| {
        let DeskResponseV1::Selected { id } = shell.desk_intent(DeskIntentV1::Create {
            title: "Example".into(),
        }) else {
            panic!("desk creation failed");
        };
        assert_eq!(
            run_from_home(shell, "example place", "search", false).outcome,
            OperationOutcome::Applied
        );
        id
    };
    let kept = create(&mut shell);
    assert_ne!(
        shell
            .handle_operation(Command::Space(Box::new(SpaceCommand::Create {
                name: "Studio".into(),
                look: Default::default(),
            })))
            .outcome,
        OperationOutcome::Rejected
    );
    let space = shell.windows.focused().unwrap().space;
    let removed = create(&mut shell);
    assert_ne!(
        shell
            .handle_operation(Command::Space(Box::new(SpaceCommand::Delete {
                id: space,
                disposal: zephium_core::areas::AreaDisposal::Trash
            })))
            .outcome,
        OperationOutcome::Rejected
    );
    assert!(shell.spaces.get(space).is_none());

    let lookup = |id| {
        let (send, receive) = std::sync::mpsc::channel();
        store
            .work_document(
                profile,
                WorkRequest::Desk {
                    call: DeskCall::Contents { id },
                    space_available: false,
                },
                Box::new(move |value| send.send(value).unwrap()),
            )
            .unwrap();
        receive
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap()
    };
    assert!(
        matches!(lookup(kept), Ok(WorkReply::Desk(DeskReply::Contents(desk))) if desk.searches.len() == 1)
    );
    assert!(matches!(lookup(removed), Err(WorkError::NotFound)));
}

fn review_desk_with_search() -> (
    tempfile::TempDir,
    Shell,
    zephium_core::work::WorkEnvironmentId,
    SearchId,
) {
    use zephium_ipc::desk::{DeskIntentV1, DeskResponseV1};
    let directory = tempfile::tempdir().unwrap();
    let store = Arc::new(zephium_store::SqliteStore::open(directory.path()).unwrap());
    let (mut shell, _, _, _) = home_shell_with_store(Ok(MapKind::Place), store);
    let id = match shell.desk_intent(DeskIntentV1::Create {
        title: "Places".into(),
    }) {
        DeskResponseV1::Selected { id } => id,
        DeskResponseV1::Error { error } => panic!("fixture desk creation refused: {error:?}"),
        _ => panic!("unexpected fixture desk reply"),
    };
    assert_eq!(
        run_from_home(&mut shell, "example place", "search", false).outcome,
        OperationOutcome::Applied
    );
    let search = only_search(&shell).id;
    (directory, shell, id, search)
}

fn review_open_search_page(
    shell: &mut Shell,
    search: SearchId,
    address: &str,
) -> OperationDisposition {
    shell.home_intent(HomeCommand::OpenPage {
        background: false,
        search,
        slot: 0,
        entry: "site".into(),
        url: Some(url::Url::parse(address).unwrap()),
    })
}

fn open_page_on_second_desk(shell: &mut Shell) -> (zephium_core::work::WorkEnvironmentId, ItemId) {
    use zephium_ipc::desk::{DeskIntentV1, DeskResponseV1};
    let DeskResponseV1::Selected { id } = shell.desk_intent(DeskIntentV1::Create {
        title: "Second desk".into(),
    }) else {
        panic!("could not create second desk");
    };
    assert_eq!(
        run_from_home(shell, "other place", "search", false).outcome,
        OperationOutcome::Applied
    );
    let search = only_search(shell).id;
    let address = "https://example.com/second";
    assert_eq!(
        review_open_search_page(shell, search, address).outcome,
        OperationOutcome::Applied
    );
    let page = front(shell);
    loaded(shell, page, address);
    (id, page)
}

#[test]
fn moving_a_page_changes_one_durable_claim_and_refusal_preserves_it() {
    let (_directory, mut shell, first_desk, search) = review_desk_with_search();
    let tab = open_page(&mut shell, search, "site");
    loaded(&mut shell, tab, "https://example.com/first");
    let (second_desk, _) = open_page_on_second_desk(&mut shell);
    let before = shell.desk_current_binding(tab).unwrap();
    assert_eq!(before.desk, first_desk);
    let unknown = zephium_core::work::WorkEnvironmentId::generate();
    assert_eq!(
        shell
            .handle_operation(Command::set_tab_desk(tab, Some(unknown)))
            .outcome,
        OperationOutcome::Rejected
    );
    assert_eq!(shell.desk_current_binding(tab), Some(before));
    assert_eq!(
        shell
            .handle_operation(Command::set_tab_desk(tab, Some(second_desk)))
            .outcome,
        OperationOutcome::Applied
    );
    let moved = shell.desk_current_binding(tab).unwrap();
    assert_eq!(moved.desk, second_desk);
    assert_ne!(moved.page, before.page);
    assert_eq!(
        shell
            .handle_operation(Command::set_tab_desk(tab, Some(second_desk)))
            .outcome,
        OperationOutcome::NoOp
    );
    assert_eq!(
        shell
            .handle_operation(Command::Run(format!("tab.desk={tab}/invalid")))
            .outcome,
        OperationOutcome::Rejected
    );
    assert_eq!(shell.desk_current_binding(tab), Some(moved));
    assert_eq!(
        shell
            .handle_operation(Command::set_tab_desk(tab, None))
            .outcome,
        OperationOutcome::Applied
    );
    shell.desk_reconcile(before.profile);
    assert!(shell.desk_current_binding(tab).is_none());
    assert!(shell.items.tab(tab).unwrap().desk.is_none());
    shell.handle(Command::Run("window.newPrivate".into()));
    let private_tab = front(&shell);
    navigate_and_commit(&mut shell, private_tab, "private.example");
    for id in [private_tab, tab] {
        assert_eq!(
            shell
                .handle_operation(Command::set_tab_desk(id, Some(second_desk)))
                .reason,
            OperationReason::InvalidScope
        );
        assert!(shell.items.tab(id).unwrap().desk.is_none());
    }
}

#[test]
fn tab_movement_uses_the_selected_desks_order() {
    use zephium_ipc::desk::{DeskIntentV1, DeskResponseV1};
    let (_directory, mut shell, first_desk, search) = review_desk_with_search();
    let first = open_page(&mut shell, search, "site");
    loaded(&mut shell, first, "https://example.com/first");
    let (second_desk, second) = open_page_on_second_desk(&mut shell);
    let home = shell.open_home_tab().unwrap();
    let space = shell.windows.focused().unwrap().space;
    let kept = ItemId::generate();
    let pinned = ItemId::generate();
    let address = url::Url::parse("https://example.com/").unwrap();
    assert!(shell.items.insert_unloaded_tab(
        kept,
        Placement::Favorites { space },
        address.clone(),
        "Kept"
    ));
    assert!(shell.items.insert_unloaded_tab(
        pinned,
        Placement::Space {
            space,
            section: SpaceSection::Pinned
        },
        address,
        "Pinned"
    ));
    let order = |shell: &Shell| shell.visible_tab_order(shell.windows.focused().unwrap());
    assert_eq!(order(&shell), [home, kept, pinned, second]);
    let roster = shell.space_tab_order(space);

    for (position, expected) in [kept, home, pinned, second].into_iter().enumerate() {
        shell.handle(Command::Run(format!("tab.select.{}", position + 1)));
        assert_eq!(front(&shell), expected);
    }
    for position in 5..=8 {
        assert_eq!(
            shell
                .handle_operation(Command::Run(format!("tab.select.{position}")))
                .outcome,
            OperationOutcome::NoOp
        );
    }
    for (command, expected) in [
        ("tab.next", home),
        ("tab.below", kept),
        ("tab.above", home),
        ("tab.previous", second),
        ("tab.select.1", kept),
        ("tab.select.last", second),
    ] {
        shell.handle(Command::Run(command.into()));
        assert_eq!(front(&shell), expected, "{command}");
    }
    assert_eq!(shell.recent_tab_order().first(), Some(&second));
    assert!(!shell.recent_tab_order().contains(&first));
    shell.begin_tab_switcher(1, false, false);
    shell.tab_switcher_action(
        1,
        zephium_ipc::TabSwitcherAction::Activate {
            tab_id: first.to_string(),
        },
    );
    assert_eq!(front(&shell), second);
    assert_eq!(
        shell
            .handle_operation(Command::ActivateVisible(first))
            .outcome,
        OperationOutcome::Rejected
    );
    for reverse in [false, true] {
        shell.operation_recent_tab(reverse);
        assert_ne!(front(&shell), first);
    }
    assert!(matches!(
        shell.desk_intent(DeskIntentV1::Open { id: first_desk }),
        DeskResponseV1::Selected { .. }
    ));
    assert_eq!(order(&shell), [home, kept, pinned, first]);
    assert!(matches!(
        shell.desk_intent(DeskIntentV1::Open { id: second_desk }),
        DeskResponseV1::Selected { .. }
    ));
    assert_eq!(order(&shell), [home, kept, pinned, second]);
    assert_eq!(shell.space_tab_order(space), roster);
    assert!(shell.items.tab(first).unwrap().has_view());
    assert!(shell.items.tab(second).unwrap().has_view());
}

#[test]
fn numbered_movement_keeps_a_desks_search_pages_together() {
    let (_directory, mut shell, _, search) = review_desk_with_search();
    let first = open_page(&mut shell, search, "first");
    let window = shell.windows.focused().unwrap();
    let ordinary = shell
        .open_page_tab(
            window.profile,
            window.space,
            None,
            "https://example.com/ordinary",
            false,
        )
        .unwrap();
    let second = open_page(&mut shell, search, "second");
    let home = shell.open_home_tab().unwrap();
    let placement = shell.items.get(ordinary).unwrap().placement;
    assert!(shell
        .items
        .move_tab_to_root(ordinary, placement, Some(second)));
    assert_eq!(
        shell.space_tab_order(shell.windows.focused().unwrap().space),
        [home, first, ordinary, second]
    );
    assert_eq!(
        shell.visible_tab_order(shell.windows.focused().unwrap()),
        [home, first, second, ordinary]
    );
    shell.handle(Command::Run("tab.select.2".into()));
    assert_eq!(front(&shell), first);
    shell.handle(Command::Run("tab.next".into()));
    assert_eq!(front(&shell), second);
    shell.handle(Command::Run("tab.select.last".into()));
    assert_eq!(front(&shell), ordinary);
}

#[test]
fn bulk_close_keeps_pages_on_another_desk_open() {
    let (_directory, mut shell, _, search) = review_desk_with_search();
    let hidden = open_page(&mut shell, search, "site");
    loaded(&mut shell, hidden, "https://example.com/first");
    let (_, kept) = open_page_on_second_desk(&mut shell);
    let window = shell.windows.focused().unwrap();
    let ordinary = shell
        .open_page_tab(
            window.profile,
            window.space,
            None,
            "https://example.com/ordinary",
            true,
        )
        .unwrap();
    assert_eq!(front(&shell), ordinary);
    let before = shell.handle_operation(Command::TabAction {
        id: hidden,
        action: crate::TabAction::CloseOthers,
    });
    assert_eq!(before.outcome, OperationOutcome::Rejected);
    let _ = shell.handle_operation(Command::TabAction {
        id: kept,
        action: crate::TabAction::CloseBelow,
    });
    assert!(shell.items.tab(ordinary).is_none());
    assert!(shell.items.tab(hidden).unwrap().has_view());
    assert_eq!(front(&shell), kept);
    let no_other_visible_page = shell.handle_operation(Command::TabAction {
        id: kept,
        action: crate::TabAction::CloseOthers,
    });
    assert_eq!(no_other_visible_page.outcome, OperationOutcome::NoOp);
}

#[test]
fn returning_to_media_cannot_bring_another_desks_page_forward() {
    use zephium_ipc::desk::{DeskIntentV1, DeskResponseV1};
    let (_directory, mut shell, desk, search) = review_desk_with_search();
    let hidden = open_page(&mut shell, search, "site");
    loaded(&mut shell, hidden, "https://example.com/first");
    open_page_on_second_desk(&mut shell);
    let before = front(&shell);
    assert_eq!(
        shell.show_media_tab(hidden).outcome,
        OperationOutcome::Rejected
    );
    assert_eq!(front(&shell), before);
    shell.handle(Command::Space(Box::new(crate::SpaceCommand::Create {
        name: "Studio".into(),
        look: Default::default(),
    })));
    assert_eq!(
        shell.show_media_tab(hidden).outcome,
        OperationOutcome::Rejected
    );
    assert_ne!(front(&shell), hidden);
    assert!(matches!(
        shell.desk_intent(DeskIntentV1::Open { id: desk }),
        DeskResponseV1::Selected { .. }
    ));
    assert_ne!(
        shell.show_media_tab(hidden).outcome,
        OperationOutcome::Rejected
    );
    assert_eq!(front(&shell), hidden);
}

#[test]
fn closing_the_last_visible_page_returns_to_the_desk() {
    let (_directory, mut shell, _, search) = review_desk_with_search();
    let hidden = open_page(&mut shell, search, "site");
    loaded(&mut shell, hidden, "https://example.com/first");
    let (desk, last) = open_page_on_second_desk(&mut shell);
    let home = shell.open_home_tab().unwrap();
    shell.remove_tab_quietly(home);
    assert_eq!(
        shell.visible_tab_order(shell.windows.focused().unwrap()),
        [last]
    );

    shell.handle(Command::Run("tab.close".into()));
    assert!(shell.is_home_tab(front(&shell)));
    assert!(shell.items.tab(hidden).unwrap().has_view());
    assert!(shell.items.tab(last).is_none());
    assert_eq!(shell.desk_projection().unwrap().id, desk);
}

#[test]
fn private_tab_movement_keeps_the_full_private_order() {
    let (_directory, mut shell, _, search) = review_desk_with_search();
    let regular = open_page(&mut shell, search, "site");
    shell.handle(Command::Run("window.newPrivate".into()));
    let first = front(&shell);
    navigate_and_commit(&mut shell, first, "private-one.example");
    shell.handle(Command::Run("tab.new".into()));
    let second = front(&shell);
    navigate_and_commit(&mut shell, second, "private-two.example");
    assert_eq!(
        shell.visible_tab_order(shell.windows.focused().unwrap()),
        [first, second]
    );
    shell.handle(Command::Run("tab.next".into()));
    assert_eq!(front(&shell), first);
    shell.handle(Command::Run("tab.previous".into()));
    assert_eq!(front(&shell), second);
    shell.handle(Command::Run("tab.select.1".into()));
    assert_eq!(front(&shell), first);
    shell.handle(Command::Run("tab.select.last".into()));
    assert_eq!(front(&shell), second);
    shell.handle(Command::Run("tab.close".into()));
    assert_eq!(front(&shell), first);
    shell.handle(Command::Run("tab.close".into()));
    assert_eq!(front(&shell), regular);
}

#[test]
fn a_focused_tab_that_loses_its_desk_binding_keeps_its_place() {
    use zephium_core::work::{desk::DeskCall, port::WorkRequest};
    let (_directory, mut shell, desk, search) = review_desk_with_search();
    let first = open_page(&mut shell, search, "site");
    let address = "https://example.com/first";
    loaded(&mut shell, first, address);
    let (_, second) = open_page_on_second_desk(&mut shell);
    // Simulate the old focus surviving a desk change before a tab event arrives.
    let effects = shell.focus_tab(first);
    shell.commit(effects);
    let binding = shell.desk_current_binding(first).unwrap();
    assert!(!shell
        .visible_tab_order(shell.windows.focused().unwrap())
        .contains(&first));
    desk_fixture_call(
        shell.store.as_ref(),
        binding.profile,
        WorkRequest::Desk {
            call: DeskCall::PageDetach {
                environment: desk,
                page: binding.page,
                tab: first,
                closed_ms: 0,
            },
            space_available: false,
        },
    )
    .unwrap();
    shell.desk_titled(first);
    assert_eq!(front(&shell), first);
    assert_ordinary_tab(&shell, first, address);
    let home = shell.open_home_tab().unwrap();
    assert_eq!(
        shell.visible_tab_order(shell.windows.focused().unwrap()),
        [home, first, second]
    );
    shell.handle(Command::Run("tab.next".into()));
    assert_eq!(front(&shell), second);
    shell.handle(Command::Run("tab.previous".into()));
    assert_eq!(front(&shell), first);
}

#[test]
fn sidebar_projects_open_tabs_from_both_desks_in_the_focused_space() {
    use zephium_ipc::desk::{DeskIntentV1, DeskResponseV1};
    let directory = tempfile::tempdir().unwrap();
    let store = Arc::new(zephium_store::SqliteStore::open(directory.path()).unwrap());
    let (mut shell, _, _, seen) = home_shell_with_store(Ok(MapKind::Place), store);
    let profile = shell.windows.focused().unwrap().profile;
    let add_page = |shell: &mut Shell, title: &str, address: &str| {
        let DeskResponseV1::Selected { id } = shell.desk_intent(DeskIntentV1::Create {
            title: title.into(),
        }) else {
            panic!("could not create desk");
        };
        assert_eq!(
            run_from_home(shell, title, "search", false).outcome,
            OperationOutcome::Applied
        );
        let search = only_search(shell).id;
        assert_eq!(
            review_open_search_page(shell, search, address).outcome,
            OperationOutcome::Applied
        );
        let tab = front(shell);
        assert!(seen.lock().unwrap().iter().any(|projection| {
            matches!(projection, Projection::Tab(view) if view.id == tab.to_string() && view.desk_id == Some(id))
        }));
        loaded(shell, tab, address);
        (tab, id)
    };
    let first = add_page(&mut shell, "First desk", "https://example.com/first");
    let second = add_page(&mut shell, "Second desk", "https://example.com/second");
    assert_ne!(first.1, second.1);
    let assert_membership = |shell: &Shell| {
        let snapshot = shell.items_snapshot().unwrap();
        let members: Vec<_> = snapshot
            .tabs
            .iter()
            .filter_map(|tab| {
                tab.desk_id
                    .map(|desk| (ItemId::parse(&tab.id).unwrap(), desk))
            })
            .collect();
        assert_eq!(members.len(), 2);
        assert!(members.contains(&first));
        assert!(members.contains(&second));
    };
    assert_membership(&shell);

    assert_ne!(
        shell
            .handle_operation(Command::CreateProfile {
                name: "Work".into(),
                avatar: zephium_core::profiles::ProfileAvatar::initial(ProfileId::from(9)),
                photo: None,
                switch: true,
            })
            .outcome,
        OperationOutcome::Rejected
    );
    assert_ne!(shell.windows.focused().unwrap().profile, profile);
    let foreign = add_page(&mut shell, "Work desk", "https://example.com/work");
    assert!(shell
        .items_snapshot()
        .unwrap()
        .tabs
        .iter()
        .all(|tab| { tab.id != first.0.to_string() && tab.id != second.0.to_string() }));
    shell.handle(Command::SwitchProfile(profile));
    assert_membership(&shell);
    assert!(shell.items.tab(foreign.0).is_some());
    assert!(shell
        .items_snapshot()
        .unwrap()
        .tabs
        .iter()
        .all(|tab| tab.id != foreign.0.to_string()));

    shell.handle(Command::Run("window.newPrivate".into()));
    let private = shell.items_snapshot().unwrap();
    assert_eq!(
        private.profile.unwrap().kind,
        zephium_ipc::ProfileKindView::Incognito
    );
    assert!(private
        .tabs
        .iter()
        .any(|tab| tab.id == front(&shell).to_string()));
    assert!(private
        .tabs
        .iter()
        .all(|tab| { serde_json::to_value(tab).unwrap().get("desk_id").is_none() }));
}

fn review_page_and_destination(shell: &mut Shell, search: SearchId) -> (ItemId, SpaceId) {
    use crate::SpaceCommand;
    let source = shell.windows.focused().unwrap().space;
    let space_command = |shell: &mut Shell, intent| {
        assert_ne!(
            shell
                .handle_operation(Command::Space(Box::new(intent)))
                .outcome,
            OperationOutcome::Rejected
        );
    };
    space_command(
        shell,
        SpaceCommand::Create {
            name: "Studio".into(),
            look: Default::default(),
        },
    );
    let destination = shell.windows.focused().unwrap().space;
    space_command(shell, SpaceCommand::Switch(source));
    let address = "https://example.com/place";
    assert_eq!(
        review_open_search_page(shell, search, address).outcome,
        OperationOutcome::Applied
    );
    let tab = front(shell);
    loaded(shell, tab, address);
    (tab, destination)
}

#[test]
fn a_kept_desk_page_stands_at_the_foot_on_every_desk() {
    use zephium_ipc::desk::{DeskIntentV1, DeskResponseV1};
    let (_directory, mut shell, desk, search) = review_desk_with_search();
    let address = "https://example.com/kept";
    assert_eq!(
        review_open_search_page(&mut shell, search, address).outcome,
        OperationOutcome::Applied
    );
    let tab = front(&shell);
    loaded(&mut shell, tab, address);
    let tab_id = tab.to_string();
    let desk_of = |shell: &Shell| {
        shell
            .items_snapshot()
            .unwrap()
            .tabs
            .into_iter()
            .find(|view| view.id == tab_id)
            .map(|view| view.desk_id)
    };
    assert_eq!(desk_of(&shell), Some(Some(desk)));
    shell.handle(Command::SetTabEssential {
        id: tab,
        essential: true,
        before: None,
    });
    assert_eq!(desk_of(&shell), Some(None));
    let DeskResponseV1::Selected { id: other } = shell.desk_intent(DeskIntentV1::Create {
        title: "Other".into(),
    }) else {
        panic!("could not create the other desk");
    };
    assert_eq!(
        shell.items_snapshot().unwrap().selected_desk_id,
        Some(other)
    );
    assert_eq!(desk_of(&shell), Some(None));
    assert!(shell.tab_on_selected_desk(shell.windows.focused().unwrap(), tab));
}

#[test]
fn moving_a_desk_page_detaches_the_search_projection_in_its_old_space() {
    let (_directory, mut shell, desk, search) = review_desk_with_search();
    let source = shell.windows.focused().unwrap().space;
    let (tab, space) = review_page_and_destination(&mut shell, search);
    let tab_id = tab.to_string();
    assert!(shell
        .items_snapshot()
        .unwrap()
        .tabs
        .iter()
        .any(|view| { view.id == tab_id && view.desk_id == Some(desk) }));
    shell.handle(Command::Space(Box::new(crate::SpaceCommand::MoveTab {
        tab,
        space,
    })));
    assert!(shell.is_home_tab(front(&shell)));
    assert!(!shell
        .visible_tab_order(shell.windows.focused().unwrap())
        .contains(&tab));
    assert!(shell
        .desk_projection()
        .unwrap()
        .pages
        .iter()
        .all(|page| page.tab != Some(tab)));
    let records = shell.home_records().unwrap();
    assert_eq!(records.space, source);
    assert!(
        records
            .pages
            .iter()
            .flatten()
            .all(|page| page.tab != Some(tab)),
        "the old Space still projects the moved tab as a live search page"
    );
    assert!(shell
        .items_snapshot()
        .unwrap()
        .tabs
        .iter()
        .all(|view| view.id != tab_id));
    shell.handle(Command::Space(Box::new(crate::SpaceCommand::Switch(space))));
    let snapshot = shell.items_snapshot().unwrap();
    let moved = snapshot.tabs.iter().find(|view| view.id == tab_id).unwrap();
    assert!(serde_json::to_value(moved)
        .unwrap()
        .get("desk_id")
        .is_none());
    let visible = shell.visible_tab_order(shell.windows.focused().unwrap());
    let position = visible.iter().position(|id| *id == tab).unwrap() + 1;
    shell.handle(Command::Run(format!("tab.select.{position}")));
    assert_eq!(front(&shell), tab);
}

#[test]
fn opening_a_search_page_reports_a_full_desk() {
    use zephium_core::work::desk::{DeskCall, DeskPage, DeskReply, MAX_DESK_PAGES};
    use zephium_core::work::port::{WorkReply, WorkRequest};
    use zephium_core::work::DeskPageId;
    use zephium_ipc::DeskSaveRefusal;

    let (_directory, mut shell, desk, search) = review_desk_with_search();
    let profile = shell.windows.focused().unwrap().profile;
    let address = "https://example.com/place";
    for id in 0..MAX_DESK_PAGES {
        let page = DeskPage {
            pinned: false,
            scroll: 0,
            agent: None,
            id: DeskPageId::from(id as u128),
            search: None,
            parent: None,
            row: None,
            tab: None,
            url: address.into(),
            title: String::new(),
            host: "example.com".into(),
            opened_ms: 1,
            closed_ms: Some(2),
        };
        let (done, reply) = std::sync::mpsc::channel();
        shell
            .store
            .work_document(
                profile,
                WorkRequest::Desk {
                    call: DeskCall::PageSave {
                        environment: desk,
                        page,
                    },
                    space_available: false,
                },
                Box::new(move |value| done.send(value).unwrap()),
            )
            .unwrap();
        assert!(matches!(
            reply
                .recv_timeout(std::time::Duration::from_secs(5))
                .unwrap(),
            Ok(WorkReply::Desk(DeskReply::Saved))
        ));
    }
    let before = shell.desk_projection().unwrap().pages;
    let previous = front(&shell);
    let outcome = review_open_search_page(&mut shell, search, address).outcome;
    assert_eq!(
        outcome,
        OperationOutcome::OpenedNotKept {
            refusal: DeskSaveRefusal::Capacity
        }
    );
    let tab = front(&shell);
    assert_ne!(tab, previous);
    loaded(&mut shell, tab, address);
    assert_ordinary_tab(&shell, tab, address);
    let pages = shell.desk_projection().unwrap().pages;
    assert!(pages == before);
    assert_eq!(pages.len(), MAX_DESK_PAGES);
    assert!(pages.iter().all(|page| page.search != Some(search)));
    assert_ne!(
        outcome,
        OperationOutcome::Applied,
        "the desk acknowledged a new search page after its durable roster was full"
    );

    shell.home_intent(HomeCommand::FocusSearch { search });
    let home = front(&shell);
    assert!(shell.is_home_tab(home));
    let query = "another example place";
    let results_url = shell.search.engine.search(query).unwrap();
    assert_eq!(
        run_from_home(&mut shell, query, "search", true).outcome,
        OperationOutcome::OpenedNotKept {
            refusal: DeskSaveRefusal::Capacity
        }
    );
    assert_eq!(front(&shell), home);
    loaded(&mut shell, home, results_url.as_str());
    assert_ordinary_tab(&shell, home, results_url.as_str());
    assert!(shell.desk_projection().unwrap().pages == before);
}

#[test]
fn opening_search_results_with_an_unavailable_store_keeps_an_ordinary_tab() {
    use zephium_ipc::DeskSaveRefusal;

    let (_directory, mut shell, _, search) = review_desk_with_search();
    let address = "https://example.com/place";
    assert_eq!(
        review_open_search_page(&mut shell, search, address).outcome,
        OperationOutcome::Applied
    );
    let previous = front(&shell);
    loaded(&mut shell, previous, address);
    let before = shell.desk_projection().unwrap().pages;
    let record = shell.home.searches.get(search).unwrap();
    let results_url = record.engine.search(&record.text).unwrap();

    let real = std::mem::replace(&mut shell.store, map_store());
    let result = shell.home_intent(HomeCommand::OpenResults { search });
    shell.store = real;

    assert_eq!(
        result.outcome,
        OperationOutcome::OpenedNotKept {
            refusal: DeskSaveRefusal::Unavailable
        }
    );
    let tab = front(&shell);
    assert_ne!(tab, previous);
    loaded(&mut shell, tab, results_url.as_str());
    assert_ordinary_tab(&shell, tab, results_url.as_str());
    assert!(shell.desk_projection().unwrap().pages == before);
    assert!(shell.home.searches.get(search).unwrap().results.is_none());
}

fn assert_ordinary_tab(shell: &Shell, tab: ItemId, address: &str) {
    let item = shell.items.tab(tab).unwrap();
    assert_eq!(item.content, zephium_core::item::TabContent::Web);
    assert_eq!(item.url.as_ref().map(url::Url::as_str), Some(address));
    assert!(shell.desk_current_binding(tab).is_none());
    assert!(!shell.home.origins.contains_key(&tab));
}

#[test]
fn a_regular_desk_reports_when_its_new_search_cannot_be_saved() {
    let (_directory, mut shell, _, _) = review_desk_with_search();
    shell.store = map_store();
    let result = run_from_home(&mut shell, "another example place", "search", false);
    assert_ne!(
        result.outcome,
        OperationOutcome::Applied,
        "the store returned Unavailable and the new request was reported as applied"
    );
}

#[test]
fn a_failed_page_detach_stops_writing_navigation_to_the_previous_space() {
    let (_directory, mut shell, _, search) = review_desk_with_search();
    let (tab, space) = review_page_and_destination(&mut shell, search);
    let store = std::mem::replace(&mut shell.store, map_store());
    shell.handle(Command::Space(Box::new(crate::SpaceCommand::MoveTab {
        tab,
        space,
    })));
    shell.store = store;
    if matches!(shell.items.get(tab).unwrap().placement, Placement::Space { space: owner, .. } if owner == space)
    {
        let address = "https://example.com/studio";
        loaded(&mut shell, tab, address);
        assert!(shell.desk_projection().unwrap().pages.iter().all(|page| page.url != address),
            "the durable record in the old Space followed the moved tab's navigation after a refused detach");
    }
}

#[test]
fn a_restored_folder_cannot_stand_in_for_an_open_desk_page() {
    use zephium_ipc::desk::{DeskIntentV1, DeskResponseV1};
    let (directory, mut shell, desk, search) = review_desk_with_search();
    let address = "https://example.com/place";
    assert_eq!(
        review_open_search_page(&mut shell, search, address).outcome,
        OperationOutcome::Applied
    );
    let tab = front(&shell);
    loaded(&mut shell, tab, address);
    let page = shell
        .desk_projection()
        .unwrap()
        .pages
        .into_iter()
        .find(|page| page.tab == Some(tab))
        .unwrap()
        .id;
    shell.persist();
    assert!(shell.store.flush());
    let SessionLoad::Loaded { mut state, .. } = shell.store.load_session() else {
        panic!("missing fixture session");
    };
    state
        .items
        .iter_mut()
        .find(|item| item.id == tab)
        .unwrap()
        .kind = PersistedKind::Folder {
        name: "Folder".into(),
    };
    state.active_item = None;
    shell.store.save_session(state);
    assert!(shell.store.flush());
    drop(shell);
    let store = Arc::new(zephium_store::SqliteStore::open(directory.path()).unwrap());
    let (mut shell, _, _, _) = home_shell_with_store(Ok(MapKind::Place), store);
    assert!(shell
        .items
        .get(tab)
        .is_some_and(|item| item.tab().is_none()));
    let snapshot = shell.items_snapshot().unwrap();
    let tab_id = tab.to_string();
    assert!(snapshot.tabs.iter().all(|view| view.id != tab_id));
    assert!(snapshot.nodes.iter().any(|node| {
        node.id == tab_id && matches!(node.kind, zephium_ipc::SidebarNodeKindView::Folder { .. })
    }));
    assert!(matches!(
        shell.desk_intent(DeskIntentV1::OpenPage { desk, page }),
        DeskResponseV1::Applied
    ));
    let reopened = shell
        .desk_projection()
        .unwrap()
        .pages
        .into_iter()
        .find(|stored| stored.id == page)
        .unwrap();
    assert!(
        reopened
            .tab
            .is_some_and(|live| shell.items.tab(live).is_some()),
        "open_page acknowledged a folder as the live tab and left the saved page inaccessible"
    );
}

#[test]
fn every_tab_page_writer_rechecks_placement_profile_and_tab_kind() {
    use zephium_core::item::{Item, ItemKind};
    use zephium_ipc::desk::{DeskIntentV1, DeskResponseV1};

    let (_directory, mut shell, desk, search) = review_desk_with_search();
    let profile = shell.windows.focused().unwrap().profile;
    let other = ProfileId::generate();
    let private = ProfileId::generate();
    for (id, kind) in [
        (other, ProfileKind::Named),
        (private, ProfileKind::Incognito),
    ] {
        assert!(shell.profiles.insert(Profile {
            id,
            kind,
            name: "Other".into()
        }));
    }
    let destinations = [profile, other, private].map(|profile| {
        let space = SpaceId::generate();
        assert!(shell.spaces.insert(Space {
            id: space,
            profile,
            name: "Elsewhere".into(),
            look: Default::default(),
        }));
        Placement::Space {
            space,
            section: SpaceSection::Today,
        }
    });
    let saved_url = "https://example.com/saved";
    let changed = url::Url::parse("https://example.com/unrelated").unwrap();
    for invalid in ["moved", "folder", "another profile", "private"] {
        for writer in ["navigate", "title", "close", "preview", "reopen"] {
            assert_eq!(
                review_open_search_page(&mut shell, search, saved_url).outcome,
                OperationOutcome::Applied
            );
            let tab = front(&shell);
            loaded(&mut shell, tab, saved_url);
            let page = shell
                .desk_projection()
                .unwrap()
                .pages
                .into_iter()
                .find(|page| page.tab == Some(tab))
                .unwrap();
            match invalid {
                "moved" => assert!(shell.items.move_tab_to_root(tab, destinations[0], None)),
                "another profile" => {
                    assert!(shell.items.move_tab_to_root(tab, destinations[1], None))
                }
                "private" => assert!(shell.items.move_tab_to_root(tab, destinations[2], None)),
                "folder" => {
                    let placement = shell.items.get(tab).unwrap().placement;
                    shell.items.remove(tab);
                    assert!(shell.items.insert(Item {
                        id: tab,
                        parent: None,
                        placement,
                        kind: ItemKind::Folder {
                            name: "Folder".into()
                        },
                    }));
                }
                _ => unreachable!(),
            }
            shell.items.set_title(tab, "Unrelated title".into());
            assert!(shell
                .home_records()
                .unwrap()
                .pages
                .iter()
                .flatten()
                .all(|page| page.tab != Some(tab)));
            match writer {
                "navigate" => shell.desk_navigated(tab, &changed),
                "title" => shell.desk_titled(tab),
                "close" => shell.desk_end_tab(tab),
                "preview" => assert!(!shell.desk_page_picture(tab, &fixture_png())),
                "reopen" => assert!(matches!(
                    shell.desk_intent(DeskIntentV1::OpenPage {
                        desk,
                        page: page.id
                    }),
                    DeskResponseV1::Applied
                )),
                _ => unreachable!(),
            }
            let projected = shell.desk_projection().unwrap();
            let retained = projected
                .pages
                .iter()
                .find(|candidate| candidate.id == page.id)
                .unwrap();
            assert_eq!(retained.url, page.url, "{invalid}: {writer}");
            assert_eq!(retained.title, page.title, "{invalid}: {writer}");
            assert_ne!(retained.tab, Some(tab), "{invalid}: {writer}");
            assert_eq!(retained.tab.is_some(), writer == "reopen");
            assert!(!projected.pictures.iter().any(|picture| picture.node
                == zephium_core::work::desk::DeskPictureNode::Page { page: page.id }));
        }
    }
}

#[test]
fn a_refused_search_stays_unsaved_on_a_write_or_tick_and_is_discarded_on_leaving() {
    use zephium_ipc::desk::{DeskIntentV1, DeskResponseV1};

    for plain in [false, true] {
        let (_directory, mut shell, desk, _) = review_desk_with_search();
        let real = std::mem::replace(&mut shell.store, map_store());
        let result = run_from_home(&mut shell, "unsaved desk search", "search", plain);
        assert_eq!(result.outcome, OperationOutcome::Deferred);
        let unsaved = shell.home_records().unwrap().unsaved;
        assert_eq!(unsaved.len(), 1);
        assert!(shell.desk_projection().is_none());
        shell.store = real;
        if !plain {
            let map = shell.home.searches.get(unsaved[0]).unwrap().map.unwrap();
            let body = zephium_core::work::desk::DeskSearchBody::new(r#"{"v":1}"#.into()).unwrap();
            shell.desk_folded(map, &body);
        }
        if plain {
            shell.handle(Command::Tick);
        } else {
            use zephium_core::work::{
                environment::{WorkEnvironmentCall, WorkEnvironmentReply},
                port::{WorkReply, WorkRequest},
            };
            let profile = shell.windows.focused().unwrap().profile;
            let (done, result) = std::sync::mpsc::channel();
            shell
                .store
                .work_document(
                    profile,
                    WorkRequest::Environment {
                        call: WorkEnvironmentCall::Read { id: desk },
                        space_available: true,
                        browser_available: false,
                        note_available: false,
                    },
                    Box::new(move |value| done.send(value).unwrap()),
                )
                .unwrap();
            let WorkReply::Environment(WorkEnvironmentReply::Snapshot { snapshot }) = result
                .recv_timeout(std::time::Duration::from_secs(5))
                .unwrap()
                .unwrap()
            else {
                panic!("expected a desk")
            };
            assert!(matches!(
                shell.desk_intent(DeskIntentV1::Rename {
                    id: desk,
                    revision: snapshot.revision,
                    title: "Retried".into()
                }),
                DeskResponseV1::Renamed { .. }
            ));
        }
        assert_eq!(shell.home_records().unwrap().unsaved, unsaved);
        assert!(!shell.desk_search_is_durable(unsaved[0]));
    }

    let (_directory, mut shell, _, _) = review_desk_with_search();
    let source = shell.windows.focused().unwrap().space;
    shell.handle(Command::Space(Box::new(crate::SpaceCommand::Create {
        name: "Other".into(),
        look: Default::default(),
    })));
    let destination = shell.windows.focused().unwrap().space;
    shell.handle(Command::Space(Box::new(crate::SpaceCommand::Switch(
        source,
    ))));
    let real = std::mem::replace(&mut shell.store, map_store());
    assert_eq!(
        run_from_home(&mut shell, "discarded search", "search", false).outcome,
        OperationOutcome::Deferred
    );
    let id = shell.home_records().unwrap().unsaved[0];
    shell.store = real;
    shell.handle(Command::Space(Box::new(crate::SpaceCommand::Switch(
        destination,
    ))));
    assert_eq!(shell.windows.focused().unwrap().space, destination);
    assert!(shell.home.searches.get(id).is_none());
    shell.handle(Command::Tick);
    assert!(!shell.desk_search_is_durable(id));
}

#[test]
fn an_existing_page_reopens_its_search_row_and_retains_its_id() {
    use zephium_ipc::desk::{DeskIntentV1, DeskResponseV1};
    let (_directory, mut shell, desk, search) = review_desk_with_search();
    let address = "https://example.com/place";
    assert_eq!(
        review_open_search_page(&mut shell, search, address).outcome,
        OperationOutcome::Applied
    );
    let old = front(&shell);
    loaded(&mut shell, old, address);
    shell.close_in_any_space(old);
    let page = shell.desk_projection().unwrap().pages[0].id;
    assert!(!shell.home_records().unwrap().pages[0][0].open);
    assert!(matches!(
        shell.desk_intent(DeskIntentV1::OpenPage { desk, page }),
        DeskResponseV1::Applied
    ));
    let new = front(&shell);
    assert_ne!(new, old);
    let records = shell.home_records().unwrap();
    assert_eq!(records.pages[0].len(), 1);
    assert_eq!(records.pages[0][0].tab, Some(new));
    assert!(records.pages[0][0].open);
    assert_eq!(shell.desk_projection().unwrap().pages[0].id, page);
    let before = shell.desk_projection().unwrap().pages;
    assert!(matches!(
        shell.desk_intent(DeskIntentV1::OpenPage { desk, page }),
        DeskResponseV1::Selected { id } if id == desk
    ));
    assert_eq!(front(&shell), new);
    assert!(shell.desk_projection().unwrap().pages == before);
}

#[test]
fn unnamed_desk_intents_use_the_same_title_limit_for_create_and_rename() {
    use zephium_core::work::environment::MAX_ENVIRONMENT_TITLE_BYTES;
    use zephium_ipc::{
        desk::{DeskIntentV1 as Intent, DeskResponseV1 as Response},
        work::WorkFailureV1,
    };

    let (_directory, mut shell, _, _, _) = durable_home_shell(Ok(MapKind::Place));
    let limit = "é".repeat(MAX_ENVIRONMENT_TITLE_BYTES / 2);
    let mut current = None;
    for (title, expected) in [
        ("", ""),
        (" \t\u{2003}\u{0}", ""),
        (limit.as_str(), limit.as_str()),
    ] {
        let Response::Selected { id } = shell.desk_intent(Intent::Create {
            title: title.into(),
        }) else {
            panic!("expected a desk to be selected");
        };
        assert_eq!(shell.items_snapshot().unwrap().selected_desk_id, Some(id));
        let summary = shell.desk_projection().unwrap().summary.unwrap();
        assert_eq!(summary.title, expected);
        assert!(summary.empty);
        current = Some(id);
    }
    let id = current.unwrap();
    let revision = |shell: &mut Shell| shell.desk_projection().unwrap().summary.unwrap().revision;
    let oversized = format!("{limit}x");
    assert!(matches!(
        shell.desk_intent(Intent::Create {
            title: oversized.clone()
        }),
        Response::Error {
            error: WorkFailureV1::Capacity
        }
    ));
    let at_limit = revision(&mut shell);
    assert!(matches!(
        shell.desk_intent(Intent::Rename {
            id,
            revision: at_limit,
            title: oversized
        }),
        Response::Error {
            error: WorkFailureV1::Capacity
        }
    ));
    assert_eq!(revision(&mut shell), at_limit);
    for (title, expected) in [
        ("", ""),
        (limit.as_str(), limit.as_str()),
        (" \t\u{2003}\u{0}", ""),
    ] {
        let revision = revision(&mut shell);
        assert!(matches!(
            shell.desk_intent(Intent::Rename { id, revision, title: title.into() }),
            Response::Renamed { id: renamed, .. } if renamed == id
        ));
        assert_eq!(
            shell.desk_projection().unwrap().summary.unwrap().title,
            expected
        );
    }
}

#[test]
fn bootstrap_prepares_a_desk_when_home_is_already_attached() {
    let directory = tempfile::tempdir().unwrap();
    let store = Arc::new(zephium_store::SqliteStore::open(directory.path()).unwrap());
    let mut shell = Shell::new(
        Arc::new(FakeEngine::default()),
        store,
        Arc::new(FakeChrome),
        Box::new(|_| {}),
    );
    shell.handle(Command::SetWindowSize(Size::new(1200.0, 800.0)));
    shell.handle(Command::Home(Box::new(HomeCommand::Attach(
        HomeMapsAttachment::new(Arc::new(FakeMaps::default())),
    ))));
    shell.handle(Command::Bootstrap);

    assert!(shell.is_home_tab(front(&shell)));
    assert!(shell.items_snapshot().unwrap().selected_desk_id.is_some());
}

#[test]
fn showing_home_creates_and_projects_one_desk_for_the_space() {
    use zephium_core::work::{
        environment::{WorkEnvironmentCall, WorkEnvironmentReply},
        port::{WorkReply, WorkRequest},
    };

    let (mut shell, _, _, seen) = home_shell_with_store(
        Ok(MapKind::Place),
        Arc::new(zephium_store::SqliteStore::in_memory().unwrap()),
    );
    let first_space = shell.windows.focused().unwrap().space;
    let first_desk = shell.items_snapshot().unwrap().selected_desk_id.unwrap();
    let set_home = |mode: HomeMode| Command::SetAppSetting {
        key: "home.mode".into(),
        value: mode.as_setting().into(),
    };
    shell.handle(set_home(HomeMode::Classic));
    shell.handle(Command::Space(Box::new(crate::SpaceCommand::Create {
        name: "Other".into(),
        look: Default::default(),
    })));
    let window = shell.windows.focused().unwrap();
    let (profile, space) = (window.profile, window.space);
    assert_ne!(space, first_space);
    let list = |shell: &Shell| {
        let WorkReply::Environment(WorkEnvironmentReply::Page {
            works,
            next: None,
            selected,
            held: 0,
        }) = desk_fixture_call(
            shell.store.as_ref(),
            profile,
            WorkRequest::Environment {
                call: WorkEnvironmentCall::List {
                    space,
                    after: None,
                    limit: 2,
                },
                space_available: true,
                browser_available: false,
                note_available: false,
            },
        )
        .unwrap()
        else {
            panic!("expected a complete desk list");
        };
        (works, selected)
    };

    assert!(shell.store.flush());
    shell.desk_refresh_selection(profile);
    assert_eq!(shell.items_snapshot().unwrap().selected_desk_id, None);
    assert_eq!(list(&shell), (Vec::new(), None));

    shell.handle(Command::OpenUrl {
        input: "https://example.com".into(),
        new_tab: true,
    });
    shell.handle(set_home(HomeMode::Home));
    assert!(!shell.is_home_tab(front(&shell)));
    shell.desk_refresh_selection(profile);
    assert_eq!(list(&shell), (Vec::new(), None));

    seen.lock().unwrap().clear();
    shell.handle(Command::Open);
    assert!(shell.is_home_tab(front(&shell)));
    let desk = shell.items_snapshot().unwrap().selected_desk_id.unwrap();
    assert_ne!(desk, first_desk);
    assert!(seen.lock().unwrap().iter().any(|event| {
        matches!(event, Projection::Items(snapshot) if snapshot.selected_desk_id == Some(desk))
    }));
    shell.desk_refresh_selection(profile);
    for destination in [first_space, space] {
        shell.handle(Command::Space(Box::new(crate::SpaceCommand::Switch(
            destination,
        ))));
    }
    shell.handle(Command::Open);
    assert_eq!(shell.items_snapshot().unwrap().selected_desk_id, Some(desk));
    let (works, selected) = list(&shell);
    assert_eq!(selected, Some(desk));
    assert_eq!(works.len(), 1);
    assert_eq!(works[0].id, desk);
    assert!(works[0].empty);
}

#[test]
fn the_first_saved_search_names_the_prepared_desk_in_both_projections() {
    use zephium_ipc::desk::{DeskIntentV1 as Intent, DeskResponseV1 as Response};

    let (_directory, mut shell, _, _, seen) = durable_home_shell(Ok(MapKind::Place));
    let prepared = shell.desk_projection().unwrap();
    assert!(prepared.summary.unwrap().empty);
    seen.lock().unwrap().clear();

    let tab = front(&shell).to_string();
    let query = "library opening hours";
    let result = run_from_home(&mut shell, query, "search", true);
    assert_eq!(
        (result.outcome, result.reason),
        (
            OperationOutcome::Deferred,
            OperationReason::NativeWorkPending
        )
    );

    let (send, receive) = std::sync::mpsc::channel();
    shell.handle(Command::Home(Box::new(HomeCommand::Records {
        done: Reply::new(move |records| send.send(records).unwrap()),
    })));
    let records = receive.try_recv().unwrap().unwrap();
    assert!(records.unsaved.is_empty());
    let desk = records.desk.unwrap();
    assert_eq!(desk.id, prepared.id);
    let summary = desk.summary.unwrap();
    assert_eq!(summary.id, desk.id);
    assert!(summary.title.is_empty());
    assert_eq!(summary.requests, vec![query.to_owned()]);
    assert!(!summary.empty);
    assert_eq!(summary.searches, 1);
    assert_eq!(summary.pages, 1);
    {
        let events = seen.lock().unwrap();
        let binding = events
            .iter()
            .position(|event| {
                matches!(event, Projection::Items(snapshot)
                if snapshot.selected_desk_id == Some(desk.id)
                    && snapshot.tabs.iter().any(|view| {
                        view.id == tab && view.desk_id == Some(desk.id)
                    }))
            })
            .expect("the sidebar snapshot includes the selected desk and its results tab");
        let profile_id = records.profile.to_string();
        let space_id = records.space.to_string();
        assert!(
            events[binding + 1..].iter().any(|event| {
                matches!(event, Projection::HomeChanged { profile, space }
                if profile == &profile_id && space == &space_id)
            }),
            "saving the search must notify Home after the desk contains the results tab"
        );
    }

    let Response::Listed {
        desks, selected, ..
    } = shell.desk_intent(Intent::List {
        after: None,
        limit: 1,
    })
    else {
        panic!("expected a list");
    };
    assert_eq!(selected, Some(desk.id));
    assert_eq!(desks, vec![summary]);
}

#[test]
fn desk_intents_propagate_refusal_and_invalid_create_never_publishes() {
    use zephium_core::work::{environment::MAX_ENVIRONMENT_TITLE_BYTES, WorkRevision};
    use zephium_ipc::desk::{DeskIntentV1 as Intent, DeskResponseV1 as Response};
    use zephium_ipc::work::WorkFailureV1;

    let (_directory, mut shell, id, _) = review_desk_with_search();
    let fake = Arc::new(FakeStore::default());
    shell.store = fake.clone();
    let space = shell.windows.focused().unwrap().space.to_string();
    let revision = WorkRevision::INITIAL;
    assert!(matches!(
        shell.desk_intent(Intent::Create {
            title: "x".repeat(MAX_ENVIRONMENT_TITLE_BYTES + 1)
        }),
        Response::Error { .. }
    ));
    assert!(fake.saved.lock().unwrap().is_none());
    for intent in [
        Intent::List {
            after: None,
            limit: 1,
        },
        Intent::Create {
            title: "Valid".into(),
        },
        Intent::Open { id },
        Intent::Rename {
            id,
            revision,
            title: "Valid".into(),
        },
        Intent::ConfirmDelete { id },
        Intent::Delete {
            id,
            confirmation: revision,
        },
        Intent::Find {
            query: "desk".into(),
            limit: 1,
        },
        Intent::HeldList {
            after: None,
            limit: 1,
        },
        Intent::HeldDelete {
            key: "1".into(),
            confirmation: revision,
        },
        Intent::HeldMove {
            key: "1".into(),
            confirmation: revision,
            space,
        },
        Intent::OpenPage {
            desk: id,
            page: 1_u128.into(),
        },
    ] {
        assert!(matches!(
            shell.desk_intent(intent),
            Response::Error {
                error: WorkFailureV1::Unavailable
            }
        ));
    }
}

#[test]
fn a_malformed_address_search_projects_failed_when_loaded() {
    use zephium_core::work::{
        desk::{DeskCall, DeskReply, DeskSearch, DeskSearchBody},
        port::{WorkReply, WorkRequest},
    };
    use zephium_ipc::desk::{DeskIntentV1, DeskResponseV1};

    let (_directory, mut shell, desk, _) = review_desk_with_search();
    let profile = shell.windows.focused().unwrap().profile;
    let id = SearchId::generate();
    let (done, result) = std::sync::mpsc::channel();
    shell
        .store
        .work_document(
            profile,
            WorkRequest::Desk {
                call: DeskCall::SearchSave {
                    environment: desk,
                    search: DeskSearch {
                        id,
                        text: "example.com".into(),
                        kind: SearchKind::Address,
                        engine: SearchEngine::default(),
                        asked_ms: 1,
                        body: DeskSearchBody::new(r#"{"v":1,"unexpected":true}"#.into()).unwrap(),
                    },
                },
                space_available: true,
            },
            Box::new(move |value| done.send(value).unwrap()),
        )
        .unwrap();
    assert!(matches!(
        result
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap(),
        Ok(WorkReply::Desk(DeskReply::Saved))
    ));
    assert!(matches!(
        shell.desk_intent(DeskIntentV1::Create {
            title: "Another".into()
        }),
        DeskResponseV1::Selected { .. }
    ));
    assert!(matches!(
        shell.desk_intent(DeskIntentV1::Open { id: desk }),
        DeskResponseV1::Selected { .. }
    ));
    assert!(shell.desk_projection().unwrap().failed.contains(&id));
    assert!(shell
        .home_records()
        .unwrap()
        .searches
        .iter()
        .any(|search| search.id == id));
}

#[test]
fn bootstrap_selection_and_reopen_respect_roster_withheld_ownership() {
    use zephium_ipc::desk::{DeskIntentV1, DeskResponseV1};

    let (_directory, mut shell, desk, search) = review_desk_with_search();
    let address = "https://example.com/place";
    assert_eq!(
        review_open_search_page(&mut shell, search, address).outcome,
        OperationOutcome::Applied
    );
    let tab = front(&shell);
    loaded(&mut shell, tab, address);
    assert!(shell.desk_current_binding(tab).is_some());
    let page = shell.desk_projection().unwrap().pages[0].id;
    shell.persist();
    assert!(shell.store.flush());
    let SessionLoad::Loaded { state, .. } = shell.store.load_session() else {
        panic!("expected session");
    };
    let filtered = Arc::new(FakeStore {
        saved: Mutex::new(Some(state)),
        desk_store_without_live_tab: Some((shell.store.clone(), tab)),
        ..Default::default()
    });
    let (mut restored, _, _, _) = home_shell_with_store(Ok(MapKind::Place), filtered);
    assert!(restored.items.tab(tab).is_some());
    assert!(restored.desk_current_binding(tab).is_none());
    assert!(restored
        .items_snapshot()
        .unwrap()
        .tabs
        .iter()
        .any(|view| { view.id == tab.to_string() && view.desk_id.is_none() }));
    assert_eq!(restored.desk_projection().unwrap().pages[0].tab, None);

    assert!(matches!(
        restored.desk_intent(DeskIntentV1::Create {
            title: "Other".into()
        }),
        DeskResponseV1::Selected { .. }
    ));
    assert!(matches!(
        restored.desk_intent(DeskIntentV1::Open { id: desk }),
        DeskResponseV1::Selected { .. }
    ));
    assert!(restored.desk_current_binding(tab).is_none());
    assert!(restored
        .items_snapshot()
        .unwrap()
        .tabs
        .iter()
        .any(|view| { view.id == tab.to_string() && view.desk_id.is_none() }));
    assert_eq!(restored.desk_projection().unwrap().pages[0].tab, None);

    assert!(matches!(
        restored.desk_intent(DeskIntentV1::OpenPage { desk, page }),
        DeskResponseV1::Applied
    ));
    let reopened = restored.desk_projection().unwrap().pages.remove(0);
    assert_eq!(reopened.id, page);
    assert_ne!(reopened.tab, Some(tab));
    assert_eq!(reopened.tab, Some(front(&restored)));
}

#[test]
fn revoking_a_moved_page_does_not_emit_its_tab_details_to_the_source_space() {
    let (_directory, mut shell, _, search) = review_desk_with_search();
    let (tab, destination) = review_page_and_destination(&mut shell, search);
    let source = shell.windows.focused().unwrap().space;
    let sent = Arc::new(Mutex::new(Vec::new()));
    let sink = sent.clone();
    shell.emit = Box::new(move |event| {
        sink.lock().unwrap().push(event);
    });
    shell.handle(Command::Space(Box::new(crate::SpaceCommand::MoveTab {
        tab,
        space: destination,
    })));
    assert_eq!(shell.windows.focused().unwrap().space, source);
    assert!(!shell.item_in_focused_scope(tab));
    let events = sent.lock().unwrap();
    assert!(events
        .iter()
        .filter_map(|event| match event {
            Projection::Tab(view) => Some(view),
            _ => None,
        })
        .all(|view| view.id != tab.to_string() || (view.url.is_none() && view.title.is_empty())));
    assert!(events
        .iter()
        .any(|event| matches!(event, Projection::Items(snapshot)
        if snapshot.active_space_id.as_deref() == Some(source.to_string().as_str())
            && snapshot.tabs.iter().all(|view| view.id != tab.to_string()))));
}

#[test]
fn returning_an_ordinary_tab_to_its_old_space_does_not_rebind_it_after_restart() {
    use crate::SpaceCommand;
    let (directory, mut shell, _, search) = review_desk_with_search();
    let source = shell.windows.focused().unwrap().space;
    let (tab, destination) = review_page_and_destination(&mut shell, search);
    let real = std::mem::replace(&mut shell.store, map_store());
    shell.handle(Command::Space(Box::new(SpaceCommand::MoveTab {
        tab,
        space: destination,
    })));
    shell.handle(Command::Space(Box::new(SpaceCommand::Switch(destination))));
    assert!(shell.item_in_focused_scope(tab));
    let ordinary_address = "https://example.com/ordinary";
    loaded(&mut shell, tab, ordinary_address);
    shell.handle(Command::Space(Box::new(SpaceCommand::MoveTab {
        tab,
        space: source,
    })));
    shell.handle(Command::Space(Box::new(SpaceCommand::Switch(source))));
    assert!(shell.item_in_focused_scope(tab));
    assert!(shell.desk_current_binding(tab).is_none());
    shell.store = real;
    shell.persist();
    assert!(shell.store.flush());
    drop(shell);

    let store = Arc::new(zephium_store::SqliteStore::open(directory.path()).unwrap());
    let (mut restored, _, _, _) = home_shell_with_store(Ok(MapKind::Place), store);
    assert_eq!(
        restored
            .items
            .tab(tab)
            .unwrap()
            .url
            .as_ref()
            .unwrap()
            .as_str(),
        ordinary_address
    );
    let next = "https://example.com/after-restart";
    loaded(&mut restored, tab, next);
    assert!(restored
        .desk_projection()
        .unwrap()
        .pages
        .iter()
        .all(|page| { page.tab != Some(tab) && page.url != next }));
}

#[test]
fn an_unreadable_selection_in_a_regular_space_cannot_acknowledge_a_new_search() {
    use crate::SpaceCommand;
    use zephium_ipc::desk::{DeskIntentV1, DeskResponseV1};
    let (_directory, mut shell, _, _) = review_desk_with_search();
    let first = shell.windows.focused().unwrap().space;
    shell.handle(Command::Space(Box::new(SpaceCommand::Create {
        name: "Second".into(),
        look: Default::default(),
    })));
    assert!(matches!(
        shell.desk_intent(DeskIntentV1::Create {
            title: "Second desk".into()
        }),
        DeskResponseV1::Selected { .. }
    ));
    shell.store = map_store();
    shell.handle(Command::Space(Box::new(SpaceCommand::Switch(first))));
    assert_eq!(shell.windows.focused().unwrap().space, first);
    assert!(shell.is_home_tab(front(&shell)));
    let result = run_from_home(&mut shell, "new search during outage", "search", false);
    assert_ne!(result.outcome, OperationOutcome::Applied);
    assert_eq!(result.outcome, OperationOutcome::Rejected);

    let plain = run_from_home(&mut shell, "plain search during outage", "search", true);
    assert_eq!(
        plain.outcome,
        OperationOutcome::OpenedNotKept {
            refusal: zephium_ipc::DeskSaveRefusal::Unavailable,
        }
    );
    assert!(shell.home_records().unwrap().unsaved.is_empty());
}

#[test]
fn an_unsaved_search_never_saves_its_results() {
    let (_directory, mut shell, _, _) = review_desk_with_search();
    let real = std::mem::replace(&mut shell.store, map_store());
    let result = run_from_home(&mut shell, "queued plain search", "search", true);
    assert_eq!(result.outcome, OperationOutcome::Deferred);
    let search = shell.home_records().unwrap().unsaved[0];
    let tab = front(&shell);
    let original = shell.search.engine.search("queued plain search").unwrap();
    loaded(&mut shell, tab, original.as_str());
    let next = "https://example.com/follow-up";
    loaded(&mut shell, tab, next);
    assert_eq!(
        shell.items.tab(tab).unwrap().url.as_ref().unwrap().as_str(),
        next
    );
    shell.store = real;
    shell.handle(Command::Tick);
    assert!(!shell.desk_search_is_durable(search));
    assert_eq!(shell.home_records().unwrap().unsaved, [search]);
    assert!(shell
        .desk_projection()
        .unwrap()
        .pages
        .iter()
        .all(|page| page.search != Some(search)));
    assert_ordinary_tab(&shell, tab, next);
}

#[test]
fn an_unsaved_map_never_saves_an_explicitly_opened_result() {
    let (_directory, mut shell, _, _) = review_desk_with_search();
    let real = std::mem::replace(&mut shell.store, map_store());
    let query = "unsaved map results";
    assert_eq!(
        run_from_home(&mut shell, query, "search", false).outcome,
        OperationOutcome::Deferred
    );
    let search = shell.home_records().unwrap().unsaved[0];
    let opened = shell.home_intent(HomeCommand::OpenResults { search });
    assert_eq!(
        opened.outcome,
        OperationOutcome::OpenedNotKept {
            refusal: zephium_ipc::DeskSaveRefusal::Unavailable,
        }
    );
    let tab = front(&shell);
    let address = shell.search.engine.search(query).unwrap();
    loaded(&mut shell, tab, address.as_str());

    shell.store = real;
    shell.handle(Command::Tick);
    assert!(!shell.desk_search_is_durable(search));
    assert_eq!(shell.home_records().unwrap().unsaved, [search]);
    assert_ordinary_tab(&shell, tab, address.as_str());
    assert!(shell
        .desk_projection()
        .unwrap()
        .pages
        .iter()
        .all(|page| page.search != Some(search) && page.url != address.as_str()));
}

#[test]
fn a_link_from_the_selected_desk_is_kept_when_its_opener_closes_before_commit() {
    use zephium_ipc::desk::{DeskIntentV1, DeskResponseV1};
    let (_directory, mut shell, desk, search) = review_desk_with_search();
    let parent = open_page(&mut shell, search, "site");
    loaded(&mut shell, parent, "https://example.com/opener");
    shell.handle(Command::Activate(parent));
    let next = "https://example.com/child";
    shell.handle(Command::Engine(EngineEvent::NewWindowRequested {
        id: parent,
        url: next.into(),
    }));
    let child = front(&shell);
    assert_ne!(child, parent);
    assert_eq!(shell.home_origin(child).unwrap().opener, Some(parent));
    shell.handle(Command::Close(parent));
    assert!(shell.items.tab(parent).is_none());
    loaded(&mut shell, child, next);
    shell.handle(Command::Tick);
    assert!(matches!(
        shell.desk_intent(DeskIntentV1::Open { id: desk }),
        DeskResponseV1::Selected { .. }
    ));
    assert!(shell
        .desk_projection()
        .unwrap()
        .pages
        .iter()
        .any(|page| { page.tab == Some(child) && page.url == next }));
}

#[test]
fn a_foreign_claim_waits_for_its_own_profile_sweep() {
    use zephium_core::work::{
        desk::{DeskCall, DeskReply},
        port::{WorkReply, WorkRequest},
    };
    use zephium_ipc::desk::{DeskIntentV1, DeskResponseV1};
    let (directory, mut shell, desk, search) = review_desk_with_search();
    let tab = open_page(&mut shell, search, "site");
    loaded(&mut shell, tab, "https://example.com/page");
    let mut duplicate = shell.desk_projection().unwrap().pages.remove(0);
    let first = shell.windows.focused().unwrap().profile;
    shell.handle_operation(Command::CreateProfile {
        name: "Other".into(),
        avatar: zephium_core::profiles::ProfileAvatar::initial(ProfileId::from(9)),
        photo: None,
        switch: true,
    });
    let other = shell.windows.focused().unwrap().profile;
    assert_ne!(first, other);
    let DeskResponseV1::Selected { id } = shell.desk_intent(DeskIntentV1::Create {
        title: "Other desk".into(),
    }) else {
        panic!("missing other desk");
    };
    duplicate.id = zephium_core::work::DeskPageId::generate();
    duplicate.row = None;
    duplicate.search = None;
    let foreign_page = duplicate.id;
    let (done, reply) = std::sync::mpsc::channel();
    shell
        .store
        .work_document(
            other,
            WorkRequest::Desk {
                call: DeskCall::PageSave {
                    environment: id,
                    page: duplicate,
                },
                space_available: false,
            },
            Box::new(move |result| done.send(result).unwrap()),
        )
        .unwrap();
    assert!(matches!(
        reply
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap(),
        Ok(WorkReply::Desk(DeskReply::Saved))
    ));
    shell.handle(Command::SwitchProfile(first));
    shell.persist();
    assert!(shell.store.flush());
    drop(shell);

    let real = Arc::new(zephium_store::SqliteStore::open(directory.path()).unwrap());
    let SessionLoad::Loaded { state, .. } = real.load_session() else {
        panic!("expected saved session");
    };
    let store = Arc::new(FakeStore {
        saved: Mutex::new(Some(state)),
        desk_delegate: Some(real.clone()),
        ..Default::default()
    });
    let (mut restored, _, _, _) = home_shell_with_store(Ok(MapKind::Place), store.clone());
    restored.desk_maintenance();
    assert_eq!(restored.windows.focused().unwrap().profile, first);
    let projection = restored.desk_projection().unwrap();
    assert_eq!(projection.id, desk);
    assert!(restored.items.tab(tab).is_some());
    assert!(projection.pages.iter().any(|page| page.tab == Some(tab)));
    assert!(projection.pages.iter().all(|page| page.id != foreign_page));
    assert!(store
        .desk_delegate_profiles
        .lock()
        .unwrap()
        .iter()
        .all(|profile| *profile == first));

    assert!(
        matches!(desk_fixture_call(real.as_ref(), other, WorkRequest::Desk {
        call: DeskCall::TabPages { live: vec![tab], limit: 1 }, space_available: false,
    }), Ok(WorkReply::Desk(DeskReply::TabPages(roster))) if roster.pages.iter().any(|page|
        page.page.id == foreign_page && page.page.tab == Some(tab)))
    );
    restored.handle(Command::SwitchProfile(other));
    assert_eq!(restored.windows.focused().unwrap().profile, other);
    let WorkReply::Desk(DeskReply::Contents(record)) = desk_fixture_call(
        real.as_ref(),
        other,
        WorkRequest::Desk {
            call: DeskCall::Contents { id },
            space_available: false,
        },
    )
    .unwrap() else {
        panic!("expected foreign contents");
    };
    assert!(record
        .pages
        .iter()
        .any(|page| page.id == foreign_page && page.tab.is_none()));
    assert!(restored.desk_current_binding(tab).is_some());
}

#[test]
fn a_page_save_that_commits_after_timeout_reconciles_its_open_tab() {
    use zephium_core::work::{
        desk::{DeskCall, DeskReply},
        port::{WorkReply, WorkRequest},
    };
    let (_directory, mut shell, desk, search) = review_desk_with_search();
    let profile = shell.windows.focused().unwrap().profile;
    let (entered, ready) = std::sync::mpsc::channel();
    let (release, wait) = std::sync::mpsc::channel();
    shell
        .store
        .work_document(
            profile,
            WorkRequest::Desk {
                call: DeskCall::Read { id: desk },
                space_available: false,
            },
            Box::new(move |_| {
                entered.send(()).unwrap();
                let _ = wait.recv_timeout(std::time::Duration::from_secs(30));
            }),
        )
        .unwrap();
    ready
        .recv_timeout(std::time::Duration::from_secs(5))
        .unwrap();
    let result = review_open_search_page(&mut shell, search, "https://example.com/original");
    release.send(()).unwrap();
    assert_eq!(result.outcome, OperationOutcome::Rejected);
    assert_eq!(result.reason, OperationReason::StoreOutcomeUnknown);
    assert!(shell.store.flush());
    let tab = front(&shell);
    let saved_pages = |shell: &Shell| {
        let (done, reply) = std::sync::mpsc::channel();
        shell
            .store
            .work_document(
                profile,
                WorkRequest::Desk {
                    call: DeskCall::Contents { id: desk },
                    space_available: false,
                },
                Box::new(move |result| done.send(result).unwrap()),
            )
            .unwrap();
        let WorkReply::Desk(DeskReply::Contents(record)) = reply
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap()
            .unwrap()
        else {
            panic!("expected saved contents")
        };
        record.pages
    };
    assert!(saved_pages(&shell).iter().any(|page| page.tab == Some(tab)));
    shell.handle(Command::Tick);
    let next = "https://example.com/next";
    loaded(&mut shell, tab, next);
    let pages = saved_pages(&shell);
    assert!(pages.iter().all(|page| page.tab != Some(tab)));
    assert!(pages
        .iter()
        .any(|page| page.url == "https://example.com/original" && page.closed_ms.is_some()));
    assert_ordinary_tab(&shell, tab, next);
}

#[test]
fn a_pending_search_is_discarded_when_work_has_already_selected_another_desk() {
    use crate::work_authoring::{Pending, WorkDocumentSubmission};
    use zephium_core::work::{
        desk::{DeskCall, DeskReply},
        environment::{WorkEnvironmentCall, WorkEnvironmentReply},
        port::{WorkReply, WorkRequest},
    };
    use zephium_ipc::desk::{DeskIntentV1, DeskResponseV1};
    let (_directory, mut shell, first, _) = review_desk_with_search();
    let profile = shell.windows.focused().unwrap().profile;
    let DeskResponseV1::Selected { id: second } = shell.desk_intent(DeskIntentV1::Create {
        title: "Second desk".into(),
    }) else {
        panic!("missing second desk")
    };
    let real = std::mem::replace(&mut shell.store, map_store());
    assert_eq!(
        run_from_home(&mut shell, "local to second desk", "search", false).outcome,
        OperationOutcome::Deferred
    );
    let pending = shell.home_records().unwrap().unsaved[0];
    shell.store = real;
    let (open, receipt) = WorkDocumentSubmission::prepare_bound(
        &Pending::default(),
        WorkRequest::Environment {
            call: WorkEnvironmentCall::Open { id: first },
            space_available: true,
            browser_available: false,
            note_available: false,
        },
        Some(profile),
    )
    .unwrap();
    shell.handle(Command::WorkDocument(open));
    assert!(shell.store.flush());
    assert!(matches!(
        receipt.try_recv().unwrap().unwrap().reply,
        WorkReply::Environment(WorkEnvironmentReply::Snapshot { snapshot }) if snapshot.id == first
    ));
    // A maintenance tick already in the shell queue runs before WorkEnvironmentChanged.
    shell.handle(Command::Tick);
    let (done, reply) = std::sync::mpsc::channel();
    shell
        .store
        .work_document(
            profile,
            WorkRequest::Desk {
                call: DeskCall::Contents { id: second },
                space_available: false,
            },
            Box::new(move |result| done.send(result).unwrap()),
        )
        .unwrap();
    let WorkReply::Desk(DeskReply::Contents(record)) = reply
        .recv_timeout(std::time::Duration::from_secs(5))
        .unwrap()
        .unwrap()
    else {
        panic!("expected desk contents")
    };
    assert!(record.searches.iter().all(|stored| stored.id != pending));
}

fn desk_fixture_call(
    store: &dyn Store,
    profile: ProfileId,
    request: zephium_core::work::port::WorkRequest,
) -> Result<zephium_core::work::port::WorkReply, zephium_core::work::WorkError> {
    let (done, result) = std::sync::mpsc::channel();
    store.work_document(
        profile,
        request,
        Box::new(move |value| done.send(value).unwrap()),
    )?;
    result
        .recv_timeout(std::time::Duration::from_secs(5))
        .unwrap()
}

#[test]
fn a_restart_requires_both_records_in_either_write_order() {
    use zephium_core::work::{
        desk::{DeskCall, DeskReply},
        port::{WorkReply, WorkRequest},
    };
    use zephium_ipc::desk::{DeskIntentV1, DeskResponseV1};
    let address = "https://example.com/saved";
    for claim_first in [true, false] {
        let (directory, mut shell, desk, search) = review_desk_with_search();
        assert_eq!(
            review_open_search_page(&mut shell, search, address).outcome,
            OperationOutcome::Applied
        );
        let tab = front(&shell);
        loaded(&mut shell, tab, address);
        let profile = shell.windows.focused().unwrap().profile;
        let original = shell.desk_projection().unwrap().pages.remove(0);
        shell.persist();
        assert!(shell.store.flush());

        if claim_first {
            assert!(shell.items.set_tab_desk(tab, None));
            shell.persist();
            assert!(shell.store.flush());
        } else {
            assert!(matches!(
                desk_fixture_call(
                    shell.store.as_ref(),
                    profile,
                    WorkRequest::Desk {
                        call: DeskCall::PageDetach {
                            environment: desk,
                            page: original.id,
                            tab,
                            closed_ms: original.opened_ms
                        },
                        space_available: false,
                    }
                ),
                Ok(WorkReply::Desk(DeskReply::Saved))
            ));
        }
        drop(shell);

        let store = Arc::new(zephium_store::SqliteStore::open(directory.path()).unwrap());
        let (mut shell, _, _, _) = home_shell_with_store(Ok(MapKind::Place), store);
        let later = "https://example.com/later";
        loaded(&mut shell, tab, later);
        shell.items.set_title(tab, "Later".into());
        shell.desk_titled(tab);
        assert!(!shell.desk_page_picture(tab, &fixture_png()));
        assert_ordinary_tab(&shell, tab, later);
        let WorkReply::Desk(DeskReply::Contents(contents)) = desk_fixture_call(
            shell.store.as_ref(),
            profile,
            WorkRequest::Desk {
                call: DeskCall::Contents { id: desk },
                space_available: false,
            },
        )
        .unwrap() else {
            panic!("expected contents");
        };
        let kept = &contents.pages[0];
        assert_eq!(kept.id, original.id);
        assert_eq!(kept.url, address);
        assert_eq!(kept.title, original.title);
        assert!(kept.tab.is_none() && kept.closed_ms.is_some());

        assert!(matches!(
            shell.desk_intent(DeskIntentV1::OpenPage {
                desk,
                page: original.id
            }),
            DeskResponseV1::Applied
        ));
        let fresh = front(&shell);
        assert_ne!(fresh, tab);
        loaded(&mut shell, fresh, address);
        assert!(
            matches!(shell.desk_intent(DeskIntentV1::OpenPage { desk, page: original.id }),
            DeskResponseV1::Selected { id } if desk == id)
        );
        assert_eq!(front(&shell), fresh);
        assert!(matches!(
            desk_fixture_call(
                shell.store.as_ref(),
                profile,
                WorkRequest::Desk {
                    call: DeskCall::PageDetach {
                        environment: desk,
                        page: original.id,
                        tab: fresh,
                        closed_ms: original.opened_ms
                    },
                    space_available: false,
                }
            ),
            Ok(WorkReply::Desk(DeskReply::Saved))
        ));
        assert!(matches!(
            shell.desk_intent(DeskIntentV1::Open { id: desk }),
            DeskResponseV1::Selected { .. }
        ));
        assert!(shell.desk_current_binding(fresh).is_none());
    }
}

#[test]
fn an_unsaved_search_is_discarded_on_desk_exit_and_never_reappears() {
    use zephium_core::work::{
        desk::{DeskCall, DeskReply},
        environment::{WorkEnvironmentCall, WorkEnvironmentReply},
        port::{WorkReply, WorkRequest},
        WorkError,
    };
    use zephium_ipc::desk::{DeskIntentV1, DeskResponseV1};

    for tick in [false, true] {
        for deleted in [false, true] {
            let (_directory, mut shell, first, _) = review_desk_with_search();
            let window = shell.windows.focused().unwrap();
            let (profile, space) = (window.profile, window.space);
            let DeskResponseV1::Selected { id: second } = shell.desk_intent(DeskIntentV1::Create {
                title: "Second".into(),
            }) else {
                panic!("expected a second desk");
            };
            let real = std::mem::replace(&mut shell.store, map_store());
            assert_eq!(
                run_from_home(&mut shell, "pending search", "search", true).outcome,
                OperationOutcome::Deferred
            );
            let pending = shell.home_records().unwrap().unsaved[0];
            let results = front(&shell);
            shell.store = real.clone();

            let environment = |call| {
                desk_fixture_call(
                    real.as_ref(),
                    profile,
                    WorkRequest::Environment {
                        call,
                        space_available: true,
                        browser_available: false,
                        note_available: false,
                    },
                )
            };
            let desk_call = |call| {
                desk_fixture_call(
                    real.as_ref(),
                    profile,
                    WorkRequest::Desk {
                        call,
                        space_available: true,
                    },
                )
            };
            let WorkReply::Environment(WorkEnvironmentReply::Snapshot { snapshot }) =
                environment(WorkEnvironmentCall::Read { id: second }).unwrap()
            else {
                panic!("expected a snapshot");
            };
            assert!(environment(WorkEnvironmentCall::Open { id: first }).is_ok());
            if deleted {
                let WorkReply::Desk(DeskReply::Desk(record)) =
                    desk_call(DeskCall::Read { id: second }).unwrap()
                else {
                    panic!("expected a desk");
                };
                assert!(matches!(
                    desk_call(DeskCall::Delete {
                        space,
                        id: second,
                        expected: record.revision
                    }),
                    Ok(WorkReply::Desk(DeskReply::Erased(_)))
                ));
            }

            if tick {
                shell.handle(Command::Tick);
            } else {
                let _ = shell.desk_intent(DeskIntentV1::Rename {
                    id: second,
                    revision: snapshot.revision,
                    title: "Renamed".into(),
                });
            }
            assert!(shell.home.searches.get(pending).is_none());
            assert!(shell.items.tab(results).is_some());
            assert!(shell.desk_current_binding(results).is_none());
            if deleted {
                assert!(matches!(
                    desk_call(DeskCall::Contents { id: second }),
                    Err(WorkError::NotFound)
                ));
            } else {
                assert!(matches!(
                    shell.desk_intent(DeskIntentV1::Open { id: second }),
                    DeskResponseV1::Selected { .. }
                ));
                shell.handle(Command::Tick);
                let WorkReply::Desk(DeskReply::Contents(contents)) =
                    desk_call(DeskCall::Contents { id: second }).unwrap()
                else {
                    panic!("expected contents");
                };
                assert!(contents.searches.iter().all(|search| search.id != pending));
            }
        }
    }
}

#[test]
fn a_pending_child_loses_desk_admission_when_it_closes_or_moves_before_commit() {
    use crate::SpaceCommand;
    use zephium_ipc::desk::{DeskIntentV1, DeskResponseV1};
    let (_directory, mut shell, desk, search) = review_desk_with_search();
    let (parent, destination) = review_page_and_destination(&mut shell, search);
    let source = shell.windows.focused().unwrap().space;
    let next = "https://example.com/not-kept";
    for close in [true, false] {
        shell.handle(Command::Activate(parent));
        shell.handle(Command::Engine(EngineEvent::NewWindowRequested {
            id: parent,
            url: next.into(),
        }));
        let child = front(&shell);
        assert_ne!(child, parent);
        if close {
            shell.handle(Command::Close(child));
            assert!(shell.items.tab(child).is_none());
        } else {
            shell.handle(Command::Space(Box::new(SpaceCommand::MoveTab {
                tab: child,
                space: destination,
            })));
            shell.handle(Command::Space(Box::new(SpaceCommand::Switch(destination))));
            shell.handle(Command::Space(Box::new(SpaceCommand::MoveTab {
                tab: child,
                space: source,
            })));
            shell.handle(Command::Space(Box::new(SpaceCommand::Switch(source))));
        }
        loaded(&mut shell, child, next);
        assert!(shell.desk_current_binding(child).is_none());
        assert!(matches!(
            shell.desk_intent(DeskIntentV1::Open { id: desk }),
            DeskResponseV1::Selected { .. }
        ));
        assert!(shell
            .desk_projection()
            .unwrap()
            .pages
            .iter()
            .all(|page| page.url != next));
    }
}

#[test]
fn results_navigation_after_recovery_keeps_the_tab_ordinary_and_search_unsaved() {
    let (_directory, mut shell, _, _) = review_desk_with_search();
    let real = std::mem::replace(&mut shell.store, map_store());
    let query = "late results navigation";
    assert_eq!(
        run_from_home(&mut shell, query, "search", true).outcome,
        OperationOutcome::Deferred
    );
    let tab = front(&shell);
    let search = shell.home_records().unwrap().unsaved[0];
    shell.store = real;
    shell.handle(Command::Tick);
    assert!(!shell.desk_search_is_durable(search));
    assert_eq!(shell.home_records().unwrap().unsaved, [search]);
    let original = shell.search.engine.search(query).unwrap();
    let before = shell.desk_projection().unwrap().pages;
    assert!(before.iter().all(|p| p.search != Some(search)));
    loaded(&mut shell, tab, original.as_str());
    loaded(&mut shell, tab, "https://example.com/next");
    let after = shell.desk_projection().unwrap().pages;
    assert!(
        after.iter().all(|page| page.tab != Some(tab)),
        "a results tab became bound after storage recovered"
    );
    assert_eq!(after, before);
    assert!(shell.desk_current_binding(tab).is_none());
}

#[test]
fn a_failed_opener_lookup_cannot_assign_its_child_to_the_foreground_desk() {
    use zephium_ipc::desk::{DeskIntentV1, DeskResponseV1};
    let (_directory, mut shell, _, search) = review_desk_with_search();
    let parent = open_page(&mut shell, search, "parent");
    loaded(&mut shell, parent, "https://example.com/parent");
    let DeskResponseV1::Selected { id: other } = shell.desk_intent(DeskIntentV1::Create {
        title: "Other desk".into(),
    }) else {
        panic!("expected second desk");
    };
    assert!(shell.is_home_tab(front(&shell)));
    let real = std::mem::replace(&mut shell.store, map_store());
    let address = "https://example.com/child";
    shell.handle(Command::Engine(EngineEvent::NewWindowRequested {
        id: parent,
        url: address.into(),
    }));
    let child = front(&shell);
    assert_ne!(child, parent);
    shell.store = real;
    loaded(&mut shell, child, address);
    let foreground = shell.desk_projection().unwrap();
    assert_eq!(foreground.id, other);
    assert!(foreground.pages.iter().all(|p| p.url != address));
}

#[test]
fn committing_a_background_desks_child_leaves_it_ordinary_and_visible() {
    use zephium_ipc::desk::{DeskIntentV1, DeskResponseV1};
    let (_directory, mut shell, _, search) = review_desk_with_search();
    let parent = open_page(&mut shell, search, "parent");
    loaded(&mut shell, parent, "https://example.com/parent");
    assert!(matches!(
        shell.desk_intent(DeskIntentV1::Create {
            title: "Other desk".into()
        }),
        DeskResponseV1::Selected { .. }
    ));
    let address = "https://example.com/child";
    let ordinary = today(&shell);
    shell.handle(Command::Engine(EngineEvent::NewWindowRequested {
        id: parent,
        url: address.into(),
    }));
    let child = today(&shell)
        .into_iter()
        .find(|id| !ordinary.contains(id))
        .unwrap();
    loaded(&mut shell, child, address);
    assert_ordinary_tab(&shell, child, address);
    assert_eq!(front(&shell), child);
    let window = shell.windows.focused().unwrap();
    assert!(shell.visible_tab_order(window).contains(&front(&shell)));
}

#[test]
fn work_leaving_and_reselecting_before_maintenance_discards_the_pending_search() {
    use crate::work_authoring::{Pending, WorkDocumentSubmission};
    use zephium_core::work::{
        desk::{DeskCall, DeskReply},
        environment::{WorkEnvironmentCall, WorkEnvironmentReply},
        port::{WorkReply, WorkRequest},
    };
    use zephium_ipc::desk::{DeskIntentV1, DeskResponseV1};
    let (_directory, mut shell, first, _) = review_desk_with_search();
    let profile = shell.windows.focused().unwrap().profile;
    let DeskResponseV1::Selected { id: second } = shell.desk_intent(DeskIntentV1::Create {
        title: "Second".into(),
    }) else {
        panic!("expected second desk");
    };
    let real = std::mem::replace(&mut shell.store, map_store());
    assert_eq!(
        run_from_home(&mut shell, "before leaving", "search", false).outcome,
        OperationOutcome::Deferred
    );
    let search = shell.home_records().unwrap().unsaved[0];
    shell.store = real;
    for id in [first, second] {
        let (open, receipt) = WorkDocumentSubmission::prepare_bound(
            &Pending::default(),
            WorkRequest::Environment {
                call: WorkEnvironmentCall::Open { id },
                space_available: true,
                browser_available: false,
                note_available: false,
            },
            Some(profile),
        )
        .unwrap();
        shell.handle(Command::WorkDocument(open));
        assert!(shell.store.flush());
        assert!(matches!(receipt.try_recv().unwrap().unwrap().reply,
            WorkReply::Environment(WorkEnvironmentReply::Snapshot { snapshot }) if snapshot.id == id));
    }
    shell.handle(Command::Tick);
    let WorkReply::Desk(DeskReply::Contents(record)) = desk_fixture_call(
        shell.store.as_ref(),
        profile,
        WorkRequest::Desk {
            call: DeskCall::Contents { id: second },
            space_available: false,
        },
    )
    .unwrap() else {
        panic!("expected desk contents");
    };
    assert!(!shell.home_records().unwrap().unsaved.contains(&search));
    assert!(record.searches.iter().all(|stored| stored.id != search));
}

#[test]
fn maintenance_releases_a_live_tab_when_its_desk_delete_settled_after_timeout() {
    use zephium_core::work::{desk::DeskCall, port::WorkRequest, WorkError};
    use zephium_ipc::{
        desk::{DeskIntentV1, DeskResponseV1},
        work::WorkFailureV1,
    };
    let (_directory, mut shell, desk, search) = review_desk_with_search();
    let tab = open_page(&mut shell, search, "old");
    loaded(&mut shell, tab, "https://example.com/old");
    open_page_on_second_desk(&mut shell);
    let profile = shell.windows.focused().unwrap().profile;
    let DeskResponseV1::Confirmation { confirmation, .. } =
        shell.desk_intent(DeskIntentV1::ConfirmDelete { id: desk })
    else {
        panic!("expected a confirmation");
    };
    let (entered, ready) = std::sync::mpsc::channel();
    let (release, wait) = std::sync::mpsc::channel();
    let read = WorkRequest::Desk {
        call: DeskCall::Contents { id: desk },
        space_available: false,
    };
    shell
        .store
        .work_document(
            profile,
            read.clone(),
            Box::new(move |_| {
                entered.send(()).unwrap();
                let _ = wait.recv_timeout(std::time::Duration::from_secs(30));
            }),
        )
        .unwrap();
    ready
        .recv_timeout(std::time::Duration::from_secs(5))
        .unwrap();
    let reply = shell.desk_intent(DeskIntentV1::Delete {
        id: desk,
        confirmation,
    });
    release.send(()).unwrap();
    assert!(matches!(
        reply,
        DeskResponseV1::Error {
            error: WorkFailureV1::OutcomeUnknown
        }
    ));
    assert!(matches!(
        desk_fixture_call(shell.store.as_ref(), profile, read),
        Err(WorkError::NotFound)
    ));
    shell.handle(Command::Tick);
    let snapshot = shell.items_snapshot().unwrap();
    assert_eq!(
        snapshot
            .tabs
            .iter()
            .find(|view| view.id == tab.to_string())
            .unwrap()
            .desk_id,
        None
    );
    assert!(shell
        .visible_tab_order(shell.windows.focused().unwrap())
        .contains(&tab));
}

#[test]
fn an_unpresented_native_child_closed_in_another_space_releases_its_provenance() {
    use crate::SpaceCommand;
    use zephium_core::ports::engine::NativeTabAdoption;
    let (_directory, mut shell, _, search) = review_desk_with_search();
    let (parent, destination) = review_page_and_destination(&mut shell, search);
    let source = shell.windows.focused().unwrap().space;
    let child = ItemId::generate();
    shell.handle(Command::Engine(EngineEvent::NativeTabOpened {
        id: parent,
        child,
        foreground: false,
        adoption: NativeTabAdoption::new(|_| {}),
    }));
    assert!(shell.items.tab(child).is_some());
    shell.handle(Command::Space(Box::new(SpaceCommand::Switch(destination))));
    shell.handle(Command::Engine(EngineEvent::LinkedDownloadStarted {
        id: child,
    }));
    assert!(shell.items.get(child).is_none());
    shell.handle(Command::Space(Box::new(SpaceCommand::Switch(source))));
    // Reuse the retired key as a probe for an admission that should already be gone.
    let placement = Placement::Space {
        space: source,
        section: SpaceSection::Today,
    };
    assert!(shell.items.insert_tab(child, placement));
    loaded(&mut shell, child, "https://example.com/unrelated");
    assert!(shell.desk_current_binding(child).is_none());
}

#[test]
fn recovering_a_selected_desk_after_a_failed_startup_roster_keeps_other_desk_tabs_hidden() {
    use zephium_ipc::desk::{DeskIntentV1, DeskResponseV1};
    let (_directory, mut shell, _, search) = review_desk_with_search();
    let hidden = open_page(&mut shell, search, "hidden");
    loaded(&mut shell, hidden, "https://example.com/hidden");
    let (selected, visible) = open_page_on_second_desk(&mut shell);
    shell.persist();
    assert!(shell.store.flush());
    let real = shell.store.clone();
    let SessionLoad::Loaded { state, .. } = real.load_session() else {
        panic!("expected saved tabs");
    };
    drop(shell);
    let unavailable = Arc::new(FakeStore {
        saved: Mutex::new(Some(state)),
        ..Default::default()
    });
    let (mut shell, _, _, _) = home_shell_with_store(Ok(MapKind::Place), unavailable);
    assert!(shell
        .visible_tab_order(shell.windows.focused().unwrap())
        .contains(&hidden));
    let snapshot = shell.items_snapshot().unwrap();
    assert_eq!(
        snapshot
            .tabs
            .iter()
            .find(|view| view.id == hidden.to_string())
            .unwrap()
            .desk_id,
        None
    );
    shell.store = real;
    assert!(matches!(
        shell.desk_intent(DeskIntentV1::Open { id: selected }),
        DeskResponseV1::Selected { .. }
    ));
    assert_eq!(shell.desk_current_binding(visible).unwrap().desk, selected);
    assert!(shell.items.tab(hidden).unwrap().desk.is_some());
    shell.handle(Command::Tick);
    for _ in 0..today(&shell).len() {
        shell.handle(Command::Run("tab.next".into()));
        assert_ne!(front(&shell), hidden);
    }
}

#[test]
fn archiving_the_selected_desk_restores_the_whole_space_order() {
    use zephium_core::work::{
        environment::{
            WorkEnvironmentCall, WorkEnvironmentEdit, WorkEnvironmentIntent, WorkEnvironmentReply,
        },
        port::{WorkReply, WorkRequest},
        WorkCommandId, WorkLifecycle,
    };
    use zephium_ipc::desk::{DeskIntentV1, DeskResponseV1};
    let (_directory, mut shell, _, search) = review_desk_with_search();
    let first = open_page(&mut shell, search, "first");
    loaded(&mut shell, first, "https://example.com/first");
    let (second, _) = open_page_on_second_desk(&mut shell);
    let window = shell.windows.focused().unwrap();
    let (profile, space) = (window.profile, window.space);
    let DeskResponseV1::Listed {
        desks,
        selected: Some(id),
        ..
    } = shell.desk_intent(DeskIntentV1::List {
        after: None,
        limit: 2,
    })
    else {
        panic!("expected a selected desk");
    };
    assert_eq!(id, second);
    let revision = desks
        .iter()
        .find(|desk| desk.id == second)
        .unwrap()
        .revision;
    let archived = desk_fixture_call(
        shell.store.as_ref(),
        profile,
        WorkRequest::Environment {
            call: WorkEnvironmentCall::Command {
                command: WorkCommandId::generate(),
                intent: WorkEnvironmentIntent::Edit {
                    id: second,
                    expected: revision,
                    edit: WorkEnvironmentEdit::SetLifecycle {
                        lifecycle: WorkLifecycle::Archived,
                    },
                },
            },
            space_available: true,
            browser_available: false,
            note_available: false,
        },
    )
    .unwrap();
    assert!(
        matches!(archived, WorkReply::Environment(WorkEnvironmentReply::Applied { snapshot, .. }) if snapshot.lifecycle == WorkLifecycle::Archived)
    );
    shell.handle(Command::WorkEnvironmentChanged(
        zephium_ipc::work::WorkEnvironmentChangedV1 {
            profile: profile.to_string(),
            environment: second,
        },
    ));
    assert!(matches!(
        shell.desk_intent(DeskIntentV1::List {
            after: None,
            limit: 2
        }),
        DeskResponseV1::Listed { selected: None, .. }
    ));
    assert_eq!(
        shell.visible_tab_order(shell.windows.focused().unwrap()),
        shell.space_tab_order(space)
    );
}

#[test]
fn moving_the_last_visible_tab_at_session_capacity_keeps_a_visible_destination_in_front() {
    use crate::SpaceCommand;
    use zephium_ipc::desk::{DeskIntentV1, DeskResponseV1};
    let (_directory, mut shell, _, search) = review_desk_with_search();
    let (_, target) = review_page_and_destination(&mut shell, search);
    assert!(matches!(
        shell.desk_intent(DeskIntentV1::Create {
            title: "Other desk".into()
        }),
        DeskResponseV1::Selected { .. }
    ));
    let moving = front(&shell);
    assert!(shell.is_home_tab(moving));
    let address = "https://example.com/moving";
    shell.handle(Command::Navigate {
        id: moving,
        input: address.into(),
    });
    loaded(&mut shell, moving, address);
    let order = |shell: &Shell| shell.visible_tab_order(shell.windows.focused().unwrap());
    assert_eq!(order(&shell), [moving]);
    let placement = Placement::Space {
        space: target,
        section: SpaceSection::Today,
    };
    for _ in 0..zephium_core::session::MAX_SESSION_ITEMS {
        if !shell.items.insert_tab(ItemId::generate(), placement) {
            break;
        }
    }
    assert!(!shell.items.insert_tab(ItemId::generate(), placement));
    let disposition = shell.handle_operation(Command::Space(Box::new(SpaceCommand::MoveTab {
        tab: moving,
        space: target,
    })));
    assert_eq!(disposition.outcome, OperationOutcome::Rejected);
    assert_eq!(disposition.reason, OperationReason::ItemLimitReached);
    assert_eq!(front(&shell), moving);
    let active = shell.windows.focused().unwrap().active;
    assert!(
        active.is_some_and(|id| order(&shell).contains(&id)),
        "the move left no visible tab in front"
    );
}

#[test]
fn only_a_verified_opener_on_the_selected_desk_admits_its_child() {
    use zephium_ipc::desk::{DeskIntentV1, DeskResponseV1};

    for case in [
        "selected",
        "background",
        "unverified",
        "unavailable",
        "ordinary",
    ] {
        let (_directory, mut shell, _, search) = review_desk_with_search();
        let parent = open_page(&mut shell, search, "opener");
        loaded(&mut shell, parent, "https://example.com/parent");
        let profile = shell.windows.focused().unwrap().profile;
        match case {
            "background" => assert!(matches!(
                shell.desk_intent(DeskIntentV1::Create {
                    title: "Other".into()
                }),
                DeskResponseV1::Selected { .. }
            )),
            "unverified" => {
                let binding = shell.desk_current_binding(parent).unwrap();
                let request = zephium_core::work::port::WorkRequest::Desk {
                    call: zephium_core::work::desk::DeskCall::PageDetach {
                        environment: binding.desk,
                        page: binding.page,
                        tab: parent,
                        closed_ms: 0,
                    },
                    space_available: false,
                };
                desk_fixture_call(shell.store.as_ref(), profile, request).unwrap();
            }
            "unavailable" => shell.store = map_store(),
            "ordinary" => assert!(shell.items.set_tab_desk(parent, None)),
            _ => {}
        }
        shell.handle(Command::Engine(EngineEvent::NewWindowRequested {
            id: parent,
            url: "https://example.com/child".into(),
        }));
        let child = front(&shell);
        assert_ne!(child, parent, "{case}");
        assert_eq!(
            shell.items.tab(child).unwrap().desk_admission.is_some(),
            case == "selected",
            "{case}"
        );
    }
}

#[test]
fn ending_a_tab_releases_its_admission_on_every_lifecycle_path() {
    use crate::SpaceCommand;
    use zephium_core::ports::engine::NativeTabAdoption;

    for case in [
        "close",
        "native cleanup",
        "Space move",
        "catalog release",
        "profile",
        "quit",
    ] {
        let (_directory, mut shell, _, search) = review_desk_with_search();
        let (parent, target) = review_page_and_destination(&mut shell, search);
        let profile = shell.windows.focused().unwrap().profile;
        let child = ItemId::generate();
        shell.handle(Command::Engine(EngineEvent::NativeTabOpened {
            id: parent,
            child,
            foreground: false,
            adoption: NativeTabAdoption::new(|_| {}),
        }));
        assert!(
            shell.items.tab(child).unwrap().desk_admission.is_some(),
            "{case}"
        );
        match case {
            "close" => shell.handle(Command::Close(child)),
            "native cleanup" => {
                shell.handle(Command::Space(Box::new(SpaceCommand::Switch(target))));
                shell.handle(Command::Engine(EngineEvent::LinkedDownloadStarted {
                    id: child,
                }));
            }
            "Space move" => shell.handle(Command::Space(Box::new(SpaceCommand::MoveTab {
                tab: child,
                space: target,
            }))),
            "catalog release" => {
                assert!(shell.items.move_tab_to_root(
                    child,
                    Placement::Favorites {
                        space: shell.windows.focused().unwrap().space
                    },
                    None
                ));
                assert!(shell
                    .items
                    .set_committed_url_str(child, "https://github.com/"));
                shell.items.hibernate(child);
                shell.handle_operation(Command::ReleaseSite("github".into()));
                assert!(shell.items.tab(child).is_none());
            }
            "profile" => shell.apply_profile_tombstone(profile),
            "quit" => {
                let (ack, done) = std::sync::mpsc::sync_channel(1);
                shell.handle(Command::Shutdown {
                    deadline: std::time::Instant::now() + std::time::Duration::from_secs(5),
                    ack,
                });
                assert_eq!(done.try_recv().unwrap(), crate::ShutdownOutcome::Clean);
            }
            _ => unreachable!(),
        }
        assert!(
            shell
                .items
                .tab(child)
                .is_none_or(|tab| tab.desk_admission.is_none()),
            "{case}"
        );
        assert!(shell.desk_current_binding(child).is_none(), "{case}");
        assert!(shell.home_origin(child).is_none(), "{case}");
    }
}

#[test]
fn moving_the_active_tab_prepares_a_visible_successor_before_moving() {
    use crate::SpaceCommand;

    for existing in [false, true] {
        let (_directory, mut shell, _, search) = review_desk_with_search();
        let (page, target) = review_page_and_destination(&mut shell, search);
        let address = "https://example.com/moving";
        let successor = if existing {
            shell.open_home_tab()
        } else {
            let home = shell.open_home_tab().unwrap();
            shell.remove_tab_quietly(home);
            None
        };
        shell.handle(Command::Activate(page));
        loaded(&mut shell, page, address);
        let reply = shell.handle_operation(Command::Space(Box::new(SpaceCommand::MoveTab {
            tab: page,
            space: target,
        })));
        assert!(matches!(
            reply.outcome,
            OperationOutcome::Applied | OperationOutcome::Deferred
        ));
        let front = front(&shell);
        assert_ne!(front, page);
        assert!(successor.is_none_or(|successor| front == successor));
        assert!(shell
            .visible_tab_order(shell.windows.focused().unwrap())
            .contains(&front));
        assert!(shell.desk_current_binding(page).is_none());
    }
}

#[test]
fn a_search_after_leaving_classic_uses_the_desk_selected_in_work() {
    use crate::work_authoring::{Pending, WorkDocumentSubmission};
    use zephium_core::work::{
        desk::{DeskCall, DeskReply},
        environment::{WorkEnvironmentCall, WorkEnvironmentReply},
        port::{WorkReply, WorkRequest},
    };

    let (_directory, mut shell, selected_in_work, _) = review_desk_with_search();
    let (previous, _) = open_page_on_second_desk(&mut shell);
    shell.handle(Command::Open);
    assert!(shell.is_home_tab(front(&shell)));
    let profile = shell.windows.focused().unwrap().profile;
    shell.handle(Command::SetAppSetting {
        key: "home.mode".into(),
        value: "classic".into(),
    });
    let (open, receipt) = WorkDocumentSubmission::prepare_bound(
        &Pending::default(),
        WorkRequest::Environment {
            call: WorkEnvironmentCall::Open {
                id: selected_in_work,
            },
            space_available: true,
            browser_available: false,
            note_available: false,
        },
        Some(profile),
    )
    .unwrap();
    shell.handle(Command::WorkDocument(open));
    assert!(shell.store.flush());
    assert!(matches!(
        receipt.try_recv().unwrap().unwrap().reply,
        WorkReply::Environment(WorkEnvironmentReply::Snapshot { snapshot })
            if snapshot.id == selected_in_work
    ));
    shell.handle(Command::WorkEnvironmentChanged(
        zephium_ipc::work::WorkEnvironmentChangedV1 {
            profile: profile.to_string(),
            environment: selected_in_work,
        },
    ));
    shell.handle(Command::SetAppSetting {
        key: "home.mode".into(),
        value: "home".into(),
    });
    let query = "places after classic";
    let outcome = run_from_home(&mut shell, query, "search", false).outcome;
    let contains_search = |desk| {
        let WorkReply::Desk(DeskReply::Contents(contents)) = desk_fixture_call(
            shell.store.as_ref(),
            profile,
            WorkRequest::Desk {
                call: DeskCall::Contents { id: desk },
                space_available: false,
            },
        )
        .unwrap() else {
            panic!("expected desk contents")
        };
        contents.searches.iter().any(|entry| entry.text == query)
    };
    assert!(
        !contains_search(previous),
        "search was saved to the desk left in Work"
    );
    if outcome == OperationOutcome::Applied {
        assert!(contains_search(selected_in_work));
    }
}

#[test]
fn a_page_from_an_unsaved_map_cannot_report_kept_on_a_new_desk() {
    use zephium_ipc::desk::{DeskIntentV1, DeskResponseV1};

    let (_directory, mut shell, _, _) = review_desk_with_search();
    let real = std::mem::replace(&mut shell.store, map_store());
    let initial = run_from_home(&mut shell, "places near here", "search", false);
    assert_ne!(initial.outcome, OperationOutcome::Applied);
    let unsaved = shell.home_records().unwrap().unsaved;
    assert_eq!(unsaved.len(), 1);
    let search = unsaved[0];

    shell.store = real;
    let DeskResponseV1::Selected { id } = shell.desk_intent(DeskIntentV1::Create {
        title: "New desk".into(),
    }) else {
        panic!("expected a selected desk");
    };
    let address = "https://www.wikipedia.org/";
    let opened = review_open_search_page(&mut shell, search, address);
    let desk = shell.desk_projection().unwrap();
    assert_eq!(desk.id, id);
    assert!(desk.pages.iter().all(|page| page.url != address));
    assert_ne!(
        opened.outcome,
        OperationOutcome::Applied,
        "the selected desk has no such page after Home reported a successful keep"
    );
}

#[test]
fn returning_to_home_with_an_unreadable_selection_leaves_the_search_unkept() {
    use zephium_ipc::DeskSaveRefusal;

    let (_directory, mut shell, previous, _) = review_desk_with_search();
    let (profile, space) = shell
        .windows
        .focused()
        .map(|window| (window.profile, window.space))
        .unwrap();
    let real = shell.store.clone();
    shell.handle(Command::Open);
    for mode in ["classic", "home"] {
        if mode == "home" {
            shell.store = map_store();
        }
        shell.handle(Command::SetAppSetting {
            key: "home.mode".into(),
            value: mode.into(),
        });
    }
    assert!(shell.selected_desk(profile, space).is_none());
    let text = "query while selection is unavailable";
    let address = shell.search.engine.search(text).unwrap();
    let reply = run_from_home(&mut shell, text, "search", true);
    assert_eq!(
        reply.outcome,
        OperationOutcome::OpenedNotKept {
            refusal: DeskSaveRefusal::Unavailable,
        }
    );
    let tab = front(&shell);
    loaded(&mut shell, tab, address.as_str());
    assert_ordinary_tab(&shell, tab, address.as_str());
    shell.store = real;
    shell.handle(Command::Tick);
    assert_eq!(shell.selected_desk(profile, space), Some(previous));
    assert!(shell
        .home_records()
        .unwrap()
        .searches
        .iter()
        .all(|search| search.text != text));
}

#[test]
fn a_selection_seen_by_the_desk_list_is_used_for_the_next_home_search() {
    use zephium_core::work::{
        desk::{DeskCall, DeskReply},
        environment::{WorkEnvironmentCall, WorkEnvironmentReply},
        port::{WorkReply, WorkRequest},
    };
    use zephium_ipc::desk::{DeskIntentV1, DeskResponseV1};

    let (_directory, mut shell, first, _) = review_desk_with_search();
    let (second, _) = open_page_on_second_desk(&mut shell);
    let profile = shell.windows.focused().unwrap().profile;
    let WorkReply::Environment(WorkEnvironmentReply::Snapshot { snapshot }) = desk_fixture_call(
        shell.store.as_ref(),
        profile,
        WorkRequest::Environment {
            call: WorkEnvironmentCall::Open { id: first },
            space_available: true,
            browser_available: false,
            note_available: false,
        },
    )
    .unwrap() else {
        panic!("expected selected desk");
    };
    assert_eq!(snapshot.id, first);
    assert!(matches!(
        shell.desk_intent(DeskIntentV1::List { after: None, limit: 2 }),
        DeskResponseV1::Listed { selected: Some(id), .. } if id == first
    ));
    shell.handle(Command::Open);
    let query = "query after reading the selection";
    assert_ne!(
        run_from_home(&mut shell, query, "search", true).outcome,
        OperationOutcome::Rejected
    );
    for (desk, expected) in [(first, true), (second, false)] {
        let WorkReply::Desk(DeskReply::Contents(contents)) = desk_fixture_call(
            shell.store.as_ref(),
            profile,
            WorkRequest::Desk {
                call: DeskCall::Contents { id: desk },
                space_available: false,
            },
        )
        .unwrap() else {
            panic!("expected desk contents");
        };
        assert_eq!(
            contents.searches.iter().any(|search| search.text == query),
            expected
        );
    }
}

#[test]
fn an_unsaved_parent_leaves_every_opened_child_ordinary() {
    use zephium_ipc::DeskSaveRefusal;

    let (_directory, mut shell, _, _) = review_desk_with_search();
    let real = std::mem::replace(&mut shell.store, map_store());
    let text = "unsaved parent";
    assert_eq!(
        run_from_home(&mut shell, text, "search", false).outcome,
        OperationOutcome::Deferred
    );
    let parent = search_of(&shell, text);
    shell.store = real;
    shell.handle(Command::Tick);
    let address = "https://www.wikipedia.org/";
    let results = engine_url(text);
    let before = shell.desk_projection().unwrap().pages;
    for (command, address) in [
        (
            HomeCommand::OpenPage {
                background: false,
                search: parent.id,
                slot: 0,
                entry: "site".into(),
                url: Some(url::Url::parse(address).unwrap()),
            },
            address,
        ),
        (
            HomeCommand::OpenResults { search: parent.id },
            results.as_str(),
        ),
    ] {
        assert_eq!(
            shell.home_intent(command).outcome,
            OperationOutcome::OpenedNotKept {
                refusal: DeskSaveRefusal::Unavailable
            }
        );
        let child = front(&shell);
        loaded(&mut shell, child, address);
        assert_ordinary_tab(&shell, child, address);
        assert!(shell.items.tab(child).unwrap().desk_admission.is_none());
    }
    let map = parent.map.unwrap();
    let _answer = read(&mut shell, |done| HomeCommand::ReadResults {
        map,
        ready: Reply::new(|_| {}),
        url: results.clone(),
        done,
    });
    let read_tab = shell.home_reading_tabs().next().unwrap();
    loaded(&mut shell, read_tab, results.as_str());
    assert_ordinary_tab(&shell, read_tab, results.as_str());
    assert!(shell
        .home
        .searches
        .get(parent.id)
        .unwrap()
        .results
        .is_none());
    assert!(shell.home.searches.get(parent.id).unwrap().pages.is_empty());

    let address = "https://www.mozilla.org/";
    shell.handle(Command::Engine(EngineEvent::NewWindowRequested {
        id: front(&shell),
        url: address.into(),
    }));
    let child = front(&shell);
    loaded(&mut shell, child, address);
    assert_ordinary_tab(&shell, child, address);
    assert!(shell.items.tab(child).unwrap().desk_admission.is_none());
    assert!(shell.desk_projection().unwrap().pages == before);
}

#[test]
fn desk_agent_intents_share_current_window_and_desk_scope() {
    use crate::home::DeskAgentScope;
    use zephium_core::work::{WorkArtifactId, WorkCommandId, WorkExecutionId, WorkId, WorkStepId};
    use zephium_ipc::desk::{DeskIntentV1, DeskResponseV1};
    use zephium_ipc::desk_agent::{DeskAgentIntentV1 as Intent, DeskAgentRefusalV1 as Refusal};

    let (_directory, mut shell, id, _) = review_desk_with_search();
    let scope = shell.desk_agent_scope(id).unwrap();
    let wrong = DeskAgentScope {
        space: SpaceId::generate(),
        ..scope
    };
    let request = WorkId::generate();
    let visit = WorkStepId::generate();
    let command = WorkCommandId::generate();
    let intents = [
        Intent::Read { desk: id },
        Intent::ReadArtifact {
            desk: id,
            request,
            execution: WorkExecutionId::generate(),
            artifact: WorkArtifactId::generate(),
        },
        Intent::Ask {
            source_moment: None,
            desk: id,
            command,
            text: "Ask".into(),
            context: vec![],
            about: None,
        },
        Intent::Stop {
            desk: id,
            command,
            request,
        },
        Intent::Answer {
            desk: id,
            command,
            request,
            ask: visit,
            choice: None,
            option: Some(0),
        },
        Intent::Again {
            desk: id,
            command,
            request,
        },
        Intent::KeepGoing {
            desk: id,
            command,
            request,
        },
        Intent::OpenVisit {
            desk: id,
            request,
            visit,
        },
        Intent::Forget { desk: id, request },
    ];
    for intent in &intents {
        assert!(matches!(
            shell.desk_agent(wrong, intent.clone(), &[], Ok(())),
            Err(Refusal::NotFound)
        ));
    }
    assert!(matches!(
        shell.desk_intent(DeskIntentV1::Create { title: "Other desk".into() }),
        DeskResponseV1::Selected { id: other } if other != id
    ));
    for intent in &intents {
        assert!(matches!(
            shell.desk_agent(scope, intent.clone(), &[], Ok(())),
            Err(Refusal::NotFound)
        ));
    }
    shell.handle(Command::Run("window.newPrivate".into()));
    for intent in intents {
        assert!(matches!(
            shell.desk_agent(scope, intent, &[], Ok(())),
            Err(Refusal::Private)
        ));
    }
}

#[cfg(feature = "work-runtime")]
mod desk_agent_review {
    use super::*;
    use crate::home::{DeskAgentResult, DeskAgentScope};
    use zephium_core::work::{
        port::*, runtime::*, WorkCommandId, WorkEnvironmentId, WorkId, WorkRevision,
    };
    use zephium_ipc::desk_agent::{DeskAgentIntentV1 as Intent, DeskAgentRefusalV1 as Refusal};

    fn create(
        shell: &mut Shell,
        desk: WorkEnvironmentId,
    ) -> (DeskAgentScope, WorkId, WorkRevision, WorkCommandId) {
        let scope = shell.desk_agent_scope(desk).unwrap();
        let command = WorkCommandId::generate();
        let result = shell
            .desk_agent(
                scope,
                Intent::Ask {
                    source_moment: None,
                    desk,
                    command,
                    text: "Review notes".into(),
                    about: None,
                    context: vec![],
                },
                &[],
                Ok(()),
            )
            .unwrap();
        let DeskAgentResult::Start { work, revision, .. } = result else {
            panic!("expected admission");
        };
        (scope, work, revision, command)
    }

    #[tokio::test]
    async fn retrying_a_reserved_followup_keeps_its_original_request() {
        use crate::shell::work_planning_tests::drive;
        use crate::work_runtime::WorkRuntimeService;
        use crate::{actor::CommandQueue, Handle};

        let (_dir, mut shell, desk, _) = review_desk_with_search();
        let (scope, parent, expected, command) = create(&mut shell, desk);
        let followup = Intent::Ask {
            source_moment: None,
            desk,
            command: WorkCommandId::generate(),
            about: Some(parent),
            text: "Include the meeting date.".into(),
            context: vec![],
        };
        let DeskAgentResult::Start {
            work: child,
            replayed: false,
            started: false,
            ..
        } = shell
            .desk_agent(scope, followup.clone(), &[], Ok(()))
            .unwrap()
        else {
            panic!("expected a new follow-up request")
        };
        let WorkReply::AgentAdmitted {
            receipt,
            projection,
            ..
        } = desk_fixture_call(
            shell.store.as_ref(),
            scope.profile,
            WorkRequest::RuntimeCommand {
                id: parent,
                expected,
                command,
                intent: routine_agent_intent(),
            },
        )
        .unwrap()
        else {
            panic!("parent admission")
        };
        let queue = CommandQueue::new();
        let runtime = WorkRuntimeService::new(Handle::new(queue.clone()));
        let _attempt = drive(
            &mut shell,
            &queue,
            runtime.begin_node(
                scope.profile,
                parent,
                projection.work.revision,
                receipt.execution,
                projection.executions[0].spec.nodes[0].node,
            ),
        )
        .await
        .unwrap();

        let retry = shell.desk_agent(scope, followup, &[parent], Ok(()));
        let WorkReply::Runtime(state) = desk_fixture_call(
            shell.store.as_ref(),
            scope.profile,
            WorkRequest::RuntimeRead { id: child },
        )
        .unwrap() else {
            panic!("follow-up read")
        };
        assert!(state.executions.is_empty());
        let WorkReply::Runtime(state) = desk_fixture_call(
            shell.store.as_ref(),
            scope.profile,
            WorkRequest::RuntimeRead { id: parent },
        )
        .unwrap() else {
            panic!("parent read")
        };
        let steered = state.executions[0]
            .steps
            .iter()
            .any(|step| matches!(step.kind, WorkStepKindV1::Steer { .. }));
        let applied = matches!(retry, Ok(DeskAgentResult::Applied));
        assert_eq!(
            (applied, steered),
            (false, false),
            "retry of an unstarted follow-up"
        );
    }

    #[tokio::test]
    async fn command_replays_use_the_original_receipt_after_the_request_changes() {
        use crate::shell::work_planning_tests::drive;
        use crate::work_runtime::WorkRuntimeService;
        use crate::{actor::CommandQueue, Handle};
        use zephium_core::work::desk::DeskAgentReceipt;
        use zephium_ipc::desk::{DeskIntentV1, DeskResponseV1};

        let (_dir, mut shell, desk, _) = review_desk_with_search();
        let (scope, work, expected, command) = create(&mut shell, desk);
        let queue = CommandQueue::new();
        let runtime = WorkRuntimeService::new(Handle::new(queue.clone()));
        let apply = |shell: &Shell, request| {
            desk_fixture_call(shell.store.as_ref(), scope.profile, request).unwrap()
        };
        let read = |shell: &Shell| {
            let WorkReply::Runtime(state) = apply(shell, WorkRequest::RuntimeRead { id: work })
            else {
                panic!("request read");
            };
            state
        };
        let admit = |shell: &Shell, expected, command| {
            let WorkReply::AgentAdmitted {
                projection,
                receipt,
                ..
            } = apply(
                shell,
                WorkRequest::RuntimeCommand {
                    id: work,
                    expected,
                    command,
                    intent: routine_agent_intent(),
                },
            )
            else {
                panic!("request admission");
            };
            let run = projection
                .executions
                .iter()
                .find(|run| run.id == receipt.execution)
                .unwrap();
            (projection.work.revision, run.id, run.spec.nodes[0].node)
        };
        let update = |shell: &Shell, update| {
            apply(
                shell,
                WorkRequest::RuntimeUpdate {
                    id: work,
                    expected: read(shell).work.revision,
                    update,
                },
            )
        };

        let (revision, execution, node) = admit(&shell, expected, command);
        let attempt = drive(
            &mut shell,
            &queue,
            runtime.begin_node(scope.profile, work, revision, execution, node),
        )
        .await
        .unwrap();
        let ask = zephium_core::work::WorkStepId::generate();
        let publish_step = |shell: &Shell, step| {
            update(
                shell,
                WorkRuntimeUpdate::BeginStep {
                    execution,
                    attempt: attempt.attempt(),
                    step,
                    artifacts: vec![],
                    evidence: None,
                    file: None,
                },
            );
        };
        publish_step(&shell, serde_json::from_value(serde_json::json!({
            "id": ask, "turn": 1, "status": "running", "kind": {
                "kind": "ask", "purpose": "question", "prompt": "Which draft?", "options": ["First", "Second"]
            }
        })).unwrap());
        let DeskResponseV1::Selected { id: other } = shell.desk_intent(DeskIntentV1::Create {
            title: "Other desk".into(),
        }) else {
            panic!("other desk selection");
        };
        let other_scope = shell.desk_agent_scope(other).unwrap();
        let Ok(DeskAgentResult::Read { elsewhere, .. }) =
            shell.desk_agent(other_scope, Intent::Read { desk: other }, &[work], Ok(()))
        else {
            panic!("selected desk read");
        };
        assert!(
            matches!(elsewhere.as_slice(), [counts] if counts.desk == desk && counts.waiting == 1 && counts.working == 0)
        );
        assert!(matches!(
            shell.desk_intent(DeskIntentV1::Open { id: desk }),
            DeskResponseV1::Selected { id } if id == desk
        ));

        let steer = Intent::Ask {
            source_moment: None,
            desk,
            command: WorkCommandId::generate(),
            about: Some(work),
            text: "Include the date.".into(),
            context: vec![],
        };
        let answer = Intent::Answer {
            desk,
            command: WorkCommandId::generate(),
            request: work,
            ask,
            choice: None,
            option: Some(1),
        };
        for intent in [&steer, &answer] {
            assert!(matches!(
                shell.desk_agent(scope, intent.clone(), &[work], Ok(())),
                Ok(DeskAgentResult::Applied)
            ));
        }
        publish_step(&shell, serde_json::from_value(serde_json::json!({
            "id": zephium_core::work::WorkStepId::generate(), "turn": 2, "status": "succeeded", "kind": {
                "kind": "finish", "budget_ended": true, "followups": []
            }
        })).unwrap());
        update(
            &shell,
            WorkRuntimeUpdate::Settle {
                execution,
                attempt: attempt.attempt(),
                status: WorkAttemptStatus::Succeeded,
                usage: Some(WorkUsage::default()),
                artifacts: vec![],
                intervention: None,
            },
        );

        let again = Intent::Again {
            desk,
            command: WorkCommandId::generate(),
            request: work,
        };
        let child = match shell.desk_agent(scope, again.clone(), &[], Ok(())).unwrap() {
            DeskAgentResult::Start { work, .. } => work,
            _ => panic!("new child"),
        };
        let continuation = WorkCommandId::generate();
        let keep_going = Intent::KeepGoing {
            desk,
            command: continuation,
            request: work,
        };
        let DeskAgentResult::Start { revision, .. } = shell
            .desk_agent(scope, keep_going.clone(), &[], Ok(()))
            .unwrap()
        else {
            panic!("continue the request");
        };
        let (revision, continued, node) = admit(&shell, revision, continuation);
        let _continued = drive(
            &mut shell,
            &queue,
            runtime.begin_node(scope.profile, work, revision, continued, node),
        )
        .await
        .unwrap();
        let stop = Intent::Stop {
            desk,
            command: WorkCommandId::generate(),
            request: work,
        };
        assert!(matches!(
            shell.desk_agent(scope, stop.clone(), &[work], Ok(())),
            Ok(DeskAgentResult::Applied)
        ));
        let (_, pending, _, _) = create(&mut shell, desk);
        let stop_pending = Intent::Stop {
            desk,
            command: WorkCommandId::generate(),
            request: pending,
        };
        assert!(matches!(
            shell.desk_agent(scope, stop_pending.clone(), &[], Ok(())),
            Ok(DeskAgentResult::Applied)
        ));

        let root = Intent::Ask {
            source_moment: None,
            desk,
            command,
            text: "Review notes".into(),
            context: vec![],
            about: None,
        };
        let cases = [
            (root, Some((work, true))),
            (steer, None),
            (answer.clone(), None),
            (again, Some((child, false))),
            (keep_going, Some((work, true))),
            (stop, None),
            (stop_pending, None),
        ];
        let before = read(&shell);
        for (intent, expected) in cases {
            let DeskAgentResult::Replay(receipt) = shell
                .desk_agent(scope, intent, &[work], Err(Refusal::Model))
                .unwrap()
            else {
                panic!("expected only a replay");
            };
            match (receipt, expected) {
                (DeskAgentReceipt::Applied, None) => {}
                (DeskAgentReceipt::Start { work, started }, Some(expected)) => {
                    assert_eq!((work, started), expected);
                }
                _ => panic!("unexpected receipt"),
            }
        }
        let Intent::Answer { command, .. } = answer else {
            panic!("answer intent");
        };
        for changed in [
            Intent::Answer {
                desk,
                command,
                request: work,
                ask,
                choice: None,
                option: Some(0),
            },
            Intent::Stop {
                desk,
                command,
                request: work,
            },
        ] {
            assert!(matches!(
                shell.desk_agent(scope, changed, &[], Ok(())),
                Err(Refusal::Busy)
            ));
        }
        let after = read(&shell);
        assert_eq!(before.work.revision, after.work.revision);
        assert_eq!(after.executions.len(), 2);
        assert_eq!(after.executions[1].status, WorkExecutionStatus::Cancelled);
    }

    #[test]
    fn a_stop_acknowledgment_before_dispatch_must_prevent_the_pending_start() {
        let (_dir, mut shell, desk, _) = review_desk_with_search();
        let (scope, work, expected, command) = create(&mut shell, desk);
        let stop = shell.desk_agent(
            scope,
            Intent::Stop {
                desk,
                request: work,
                command: WorkCommandId::generate(),
            },
            &[],
            Ok(()),
        );
        match stop {
            Err(Refusal::Busy | Refusal::NotWaiting | Refusal::Unknown) => (),
            Ok(DeskAgentResult::Applied) => assert!(
                desk_fixture_call(
                    shell.store.as_ref(),
                    scope.profile,
                    WorkRequest::RuntimeCommand {
                        id: work,
                        expected,
                        command,
                        intent: routine_agent_intent()
                    }
                )
                .is_err(),
                "the desk acknowledged Stop while the pending start was still admissible"
            ),
            _ => panic!("unexpected stop disposition"),
        }
    }

    #[test]
    fn a_desk_can_forget_a_confirmed_same_process_orphan() {
        let (_dir, mut shell, desk, _) = review_desk_with_search();
        let (scope, work, expected, command) = create(&mut shell, desk);
        desk_fixture_call(
            shell.store.as_ref(),
            scope.profile,
            WorkRequest::RuntimeCommand {
                id: work,
                expected,
                command,
                intent: routine_agent_intent(),
            },
        )
        .unwrap();
        let DeskAgentResult::Read { records, .. } = shell
            .desk_agent(scope, Intent::Read { desk }, &[], Ok(()))
            .unwrap()
        else {
            panic!("read desk");
        };
        let record = &records.records[0];
        assert!(record
            .work
            .interrupted
            .contains(&record.work.executions[0].id));
        assert!(matches!(
            shell.desk_agent(
                scope,
                Intent::Forget {
                    desk,
                    request: work
                },
                &[],
                Ok(())
            ),
            Ok(DeskAgentResult::Applied)
        ));
    }

    #[test]
    fn again_requires_settlement_of_an_interrupted_inflight_read() {
        let (_dir, mut shell, desk, _) = review_desk_with_search();
        let (scope, work, expected, command) = create(&mut shell, desk);
        let apply = |req| desk_fixture_call(shell.store.as_ref(), scope.profile, req).unwrap();
        let WorkReply::AgentAdmitted {
            projection,
            receipt,
            ..
        } = apply(WorkRequest::RuntimeCommand {
            id: work,
            expected,
            command,
            intent: routine_agent_intent(),
        })
        else {
            panic!("agent admission");
        };
        let execution = receipt.execution;
        let node = projection.executions[0].spec.nodes[0].node;
        let attempt = zephium_core::work::WorkAttemptId::generate();
        apply(WorkRequest::RuntimeUpdate {
            id: work,
            expected: projection.work.revision,
            update: WorkRuntimeUpdate::Begin {
                execution,
                attempt,
                node,
            },
        });
        let WorkReply::Runtime(projection) = apply(WorkRequest::RuntimeRead { id: work }) else {
            panic!("run projection");
        };
        let step = serde_json::from_value(
            serde_json::json!({"id":zephium_core::work::WorkStepId::generate(),"turn":1,
            "status":"running","kind":{"kind":"read","url":"https://github.com/"}}),
        )
        .unwrap();
        apply(WorkRequest::RuntimeUpdate {
            id: work,
            expected: projection.work.revision,
            update: WorkRuntimeUpdate::BeginStep {
                execution,
                attempt,
                step,
                artifacts: vec![],
                evidence: None,
                file: None,
            },
        });
        let DeskAgentResult::Read { records, .. } = shell
            .desk_agent(scope, Intent::Read { desk }, &[], Ok(()))
            .unwrap()
        else {
            panic!("desk read");
        };
        assert!(records.records[0].work.interrupted.contains(&execution));
        assert!(matches!(
            shell.desk_agent(
                scope,
                Intent::Again {
                    desk,
                    request: work,
                    command: WorkCommandId::generate()
                },
                &[],
                Ok(())
            ),
            Err(Refusal::Unknown)
        ));
    }

    #[test]
    fn again_refuses_while_the_original_worker_is_starting() {
        let (_dir, mut shell, desk, _) = review_desk_with_search();
        let (scope, work, _, _) = create(&mut shell, desk);
        let again = shell.desk_agent(
            scope,
            Intent::Again {
                desk,
                request: work,
                command: WorkCommandId::generate(),
            },
            &[work],
            Ok(()),
        );
        assert!(matches!(
            again,
            Err(Refusal::Running | Refusal::Busy | Refusal::NotWaiting)
        ));
    }

    #[test]
    fn a_space_switch_revokes_delivery_of_the_old_desk_frame() {
        let (_dir, mut shell, desk, _) = review_desk_with_search();
        let (scope, work, _, _) = create(&mut shell, desk);
        assert!(shell.desk_live_frame_is_owned(scope.profile, work));
        shell.handle(Command::Space(Box::new(crate::SpaceCommand::Create {
            name: "Studio".into(),
            look: Default::default(),
        })));
        assert_ne!(shell.windows.focused().unwrap().space, scope.space);
        assert!(matches!(
            shell.desk_agent_scope(desk),
            Err(Refusal::NotFound)
        ));
        assert!(!shell.desk_live_frame_is_owned(scope.profile, work));
    }
}

#[test]
fn desk_canvas_publishes_only_after_a_fresh_settlement() {
    use zephium_core::work::desk::{DeskPlacementChange, DeskPoint, DeskThingRef};
    use zephium_ipc::desk::{DeskIntentV1 as Intent, DeskResponseV1 as Response};

    let (_dir, mut shell, _, _, seen) = durable_home_shell(Ok(MapKind::Place));
    let call = |shell: &mut Shell, intent| {
        let (send, reply) = sync_channel(1);
        shell.handle(Command::Home(Box::new(HomeCommand::Desk {
            intent: Box::new(intent),
            done: Reply::new(move |result| {
                send.send(result).unwrap();
            }),
        })));
        reply
            .recv_timeout(std::time::Duration::from_secs(1))
            .unwrap()
    };
    let Response::Selected { id: desk } = call(
        &mut shell,
        Intent::Create {
            title: "Desk".into(),
        },
    ) else {
        panic!("selected desk")
    };
    assert_eq!(
        run_from_home(&mut shell, "example place", "search", false).outcome,
        OperationOutcome::Applied
    );
    let Response::Contents { contents } = call(&mut shell, Intent::Contents { desk }) else {
        panic!("desk contents")
    };
    let intent = Intent::Place {
        desk,
        expected: contents.view_revision,
        changes: vec![DeskPlacementChange {
            thing: DeskThingRef::Search {
                search: contents.searches[0].search,
            },
            x: 21,
            y: -19,
        }],
    };
    seen.lock().unwrap().clear();
    assert!(matches!(
        call(&mut shell, intent.clone()),
        Response::CanvasApplied {
            replayed: false,
            ..
        }
    ));
    assert!(seen
        .lock()
        .unwrap()
        .iter()
        .any(|event| matches!(event, Projection::HomeChanged { .. })));
    seen.lock().unwrap().clear();
    assert!(matches!(
        call(&mut shell, intent),
        Response::CanvasApplied { replayed: true, .. }
    ));
    assert!(!seen
        .lock()
        .unwrap()
        .iter()
        .any(|event| matches!(event, Projection::HomeChanged { .. })));
    let Response::Contents { contents } = call(&mut shell, Intent::Contents { desk }) else {
        panic!("desk contents")
    };
    assert_eq!(
        contents.searches[0].placement,
        Some(DeskPoint { x: 21, y: -19 })
    );
}

#[test]
fn desk_canvas_uses_the_main_frame_when_it_has_no_focus() {
    use zephium_core::ids::ResourceId;
    use zephium_core::notes::{NoteCall, NoteDone, NoteResponse};
    use zephium_core::ports::notes::Notes;
    use zephium_core::work::desk::{DeskPlacementChange, DeskPoint, DeskThingKind, DeskThingRef};
    use zephium_core::work::WorkCommandId;
    use zephium_ipc::{
        desk::{DeskIntentV1 as Intent, DeskResponseV1 as Response},
        work::WorkFailureV1,
    };

    struct NoteTitles(std::sync::mpsc::SyncSender<(ProfileId, NoteCall, NoteDone)>);

    impl Notes for NoteTitles {
        fn call(&self, profile: ProfileId, call: NoteCall, done: NoteDone) {
            self.0.send((profile, call, done)).unwrap();
        }

        fn release(&self, _profile: ProfileId, done: Box<dyn FnOnce() + Send>) -> bool {
            done();
            true
        }
    }

    for other_window_focused in [false, true] {
        let (_dir, mut shell, _, _, _) = durable_home_shell(Ok(MapKind::Place));
        assert!(!shell.window_focused);
        let original = shell.windows.focused().unwrap();
        let (profile, space, size) = (original.profile, original.space, original.size);
        let Response::Selected { id: desk } = shell.desk_intent(Intent::Create {
            title: "Desk".into(),
        }) else {
            panic!("selected desk")
        };
        shell.windows = Windows::default();
        let main = shell
            .windows
            .create_unfocused(WindowKind::Main, profile, space, size);
        let other_space = SpaceId::generate();
        let focused = other_window_focused.then(|| {
            shell
                .windows
                .create(WindowKind::Mini, profile, other_space, size)
        });
        assert_eq!(shell.windows.focused().map(|window| window.id), focused);

        let queue = CommandQueue::new();
        shell.self_queue = Some(queue.clone());
        let (requested, titles) = sync_channel(1);
        shell.notes = Some(Arc::new(NoteTitles(requested)));
        let resource = ResourceId::generate();
        let submit = |shell: &mut Shell, intent| {
            let (send, reply) = sync_channel(1);
            shell.home_command(HomeCommand::Desk {
                intent: Box::new(intent),
                done: Reply::new(move |response| send.send(response).unwrap()),
            });
            reply
        };
        let settle_titles = |shell: &mut Shell| {
            let (called_profile, call, done) = titles.try_recv().unwrap();
            assert_eq!(called_profile, profile);
            assert!(matches!(call, NoteCall::DeskTitles { ids } if ids == [resource]));
            done(NoteResponse::DeskTitles {
                titles: [(resource, "New note".into())].into(),
            });
            shell.handle(queue.try_recv().unwrap());
        };
        let applied = |reply: std::sync::mpsc::Receiver<Response>| match reply.try_recv() {
            Ok(Response::CanvasApplied {
                view_revision,
                replayed: false,
            }) => view_revision,
            _ => panic!("expected a fresh canvas write"),
        };
        let at = DeskPoint { x: 21, y: -19 };
        let add = || Intent::Add {
            desk,
            command: WorkCommandId::generate(),
            resource_kind: DeskThingKind::Note,
            resource,
            at: Some(at),
        };
        let reply = submit(&mut shell, add());
        assert!(matches!(
            reply.try_recv(),
            Err(std::sync::mpsc::TryRecvError::Empty)
        ));
        settle_titles(&mut shell);
        applied(reply);

        let reply = submit(&mut shell, Intent::Contents { desk });
        settle_titles(&mut shell);
        let Ok(Response::Contents { contents }) = reply.try_recv() else {
            panic!("desk contents")
        };
        let [note] = &contents.things[..] else {
            panic!("one note on the desk")
        };
        assert_eq!(
            (note.resource, note.title.as_str(), note.placement),
            (resource, "New note", Some(at))
        );

        let thing = DeskThingRef::Element {
            element: note.element,
        };
        let view_revision = applied(submit(
            &mut shell,
            Intent::Place {
                desk,
                expected: contents.view_revision,
                changes: vec![DeskPlacementChange {
                    thing: thing.clone(),
                    x: 40,
                    y: 60,
                }],
            },
        ));
        applied(submit(
            &mut shell,
            Intent::Tidy {
                desk,
                expected: view_revision,
                things: vec![thing],
            },
        ));
        applied(submit(
            &mut shell,
            Intent::Remove {
                desk,
                command: WorkCommandId::generate(),
                element: note.element,
            },
        ));

        let reply = submit(&mut shell, add());
        shell.windows.get_mut(main).unwrap().space = other_space;
        settle_titles(&mut shell);
        assert!(matches!(
            reply.try_recv(),
            Ok(Response::Error {
                error: WorkFailureV1::NotFound
            })
        ));
        shell.windows.get_mut(main).unwrap().space = space;
        assert!(
            matches!(submit(&mut shell, Intent::Contents { desk }).try_recv(), Ok(Response::Contents { contents }) if contents.things.is_empty())
        );
    }
}

#[test]
fn private_window_refuses_system_resource_queries() {
    use zephium_core::resources::{ResourceCall, ResourceError, ResourceResponse};
    let (mut shell, _, _, _) = private_home_shell();
    let profile = shell.windows.focused().unwrap().profile;
    let (send, receive) = std::sync::mpsc::channel();
    shell.handle(Command::ResourceCall {
        panel_capture: false,
        expected_profile: profile,
        call: Arc::new(ResourceCall::TaskOverview {
            today: "2026-11-29".into(),
        }),
        done: crate::ResourceCompletion::new(move |r| send.send(r).unwrap()),
    });
    let reply = receive.try_recv().unwrap();
    assert!(reply.profile.is_none());
    assert!(matches!(
        reply.response,
        ResourceResponse::Error {
            error: ResourceError::Private
        }
    ));
}

#[test]
fn only_plain_panel_capture_can_reach_the_previous_persistent_profile() {
    use zephium_core::{
        capture::CaptureContext,
        ids::ResourceId,
        resources::{
            ResourceCall, ResourceCommand, ResourceError, ResourceIntent, ResourceResponse,
            TaskContext,
        },
    };
    let (_dir, mut shell, _, _, _) = durable_home_shell(Ok(MapKind::Place));
    let regular = shell.windows.focused().unwrap().profile;
    shell.handle(Command::Run("window.newPrivate".into()));
    assert!(shell.private_shown());
    let mut capture = |panel_capture, expected_profile, context| {
        let (send, receive) = std::sync::mpsc::channel();
        shell.handle(Command::ResourceCall {
            panel_capture,
            expected_profile,
            call: Arc::new(ResourceCall::Mutate {
                command: Box::new(ResourceCommand {
                    version: 1,
                    request_id: ResourceId::generate().to_string(),
                    intent: ResourceIntent::CaptureTask {
                        text: "Buy milk".into(),
                        today: crate::system::today(),
                        now: crate::system::now(),
                        context,
                    },
                }),
            }),
            done: crate::ResourceCompletion::new(move |r| send.send(r).unwrap()),
        });
        receive.try_recv().unwrap()
    };
    for (panel, profile, context) in [
        (false, regular, CaptureContext::default()),
        (true, ProfileId::from(89), CaptureContext::default()),
        (
            true,
            regular,
            CaptureContext {
                selection: Some("private text".into()),
                ..Default::default()
            },
        ),
        (
            true,
            regular,
            CaptureContext {
                page: Some(TaskContext {
                    title: "private".into(),
                    url: "https://private.example/".into(),
                }),
                ..Default::default()
            },
        ),
    ] {
        let reply = capture(panel, profile, context);
        assert!(reply.profile.is_none());
        assert!(matches!(
            reply.response,
            ResourceResponse::Error {
                error: ResourceError::Unavailable
            }
        ));
    }
    let saved = capture(true, regular, CaptureContext::default());
    assert_eq!(saved.profile, Some(regular.to_string()));
    assert!(matches!(saved.response, ResourceResponse::Applied { .. }));
}

#[test]
fn a_challenged_background_view_is_released_and_open_results_starts_at_the_normal_url() {
    for open_results in [false, true] {
        let (_dir, mut shell, engine, maps, _) = durable_home_shell(Ok(MapKind::Destinations));
        shell.search.engine = SearchEngine::Brave;
        let query = "rust async runtime";
        run_from_home(&mut shell, query, "search", false);
        let map = only_search(&shell).map.unwrap();
        let search = only_search(&shell).id;
        let url = SearchEngine::Brave.search(query).unwrap();
        let read = read(&mut shell, |done| HomeCommand::ReadResults {
            map,
            url: url.clone(),
            ready: Reply::new(|_| {}),
            done,
        });
        let hidden = only_search(&shell).results.unwrap();
        loaded(&mut shell, hidden, "https://search.brave.com/captcha");
        assert_eq!(read.try_recv().unwrap(), Err(ResultsRefusal::Challenge));
        assert!(reads(&engine).is_empty());
        *maps.results.lock().unwrap() = Some(ResultsState::NeedsPerson);
        assert_eq!(
            shell
                .home_intent(HomeCommand::RetryResults { search })
                .outcome,
            OperationOutcome::Rejected
        );
        shell.handle(Command::Home(Box::new(HomeCommand::ResultsFinished {
            map,
        })));
        assert!(shell.items.tab(hidden).is_none());
        assert!(only_search(&shell).results.is_none());
        let opened = open_results.then(|| {
            shell.handle(Command::Home(Box::new(HomeCommand::OpenResults { search })));
            let tab = only_search(&shell).results.unwrap();
            assert_ne!(tab, hidden);
            assert_eq!(front(&shell), tab);
            assert_eq!(
                only_search(&shell).results_url.as_deref(),
                Some(url.as_str()),
            );
            assert_eq!(only_search(&shell).map, Some(map));
            loaded(&mut shell, tab, url.as_str());
            assert_ne!(only_search(&shell).map, Some(map));
            assert_eq!(only_search(&shell).results, Some(tab));
            assert!(maps.forgotten.lock().unwrap().contains(&map));
            tab
        });
        let current = only_search(&shell).map.unwrap();
        *maps.results.lock().unwrap() = Some(ResultsState::Finished);
        shell.handle(Command::Home(Box::new(HomeCommand::ResultsFinished {
            map: current,
        })));
        assert_eq!(only_search(&shell).results, opened);
        if let Some(tab) = opened {
            assert!(shell.items.tab(tab).is_some());
        }
    }
}

#[test]
fn same_query_on_bing_never_reuses_a_google_search_or_its_root_picture() {
    let (_dir, mut shell, _, _, _) = durable_home_shell(Ok(MapKind::Destinations));
    let window = shell.windows.focused().unwrap();
    let owner = crate::ImportDestination {
        profile: window.profile,
        space: window.space,
    };
    shell.desk_hydrate();
    shell.search.engine = SearchEngine::Google;
    let (google, _) = shell.control_search(owner, "hello world").unwrap();
    shell.search.engine = SearchEngine::Bing;
    let (bing, _) = shell.control_search(owner, "hello world").unwrap();
    assert_ne!(google, bing);
    shell.home_intent(HomeCommand::OpenResults { search: bing });
    let tab = front(&shell);
    let google_url = SearchEngine::Google.search("hello world").unwrap();
    loaded(&mut shell, tab, google_url.as_str());
    assert!(!shell.desk_page_picture(tab, &fixture_png()));
    let bing_url = SearchEngine::Bing.search("hello world").unwrap();
    loaded(&mut shell, tab, bing_url.as_str());
    assert!(shell.desk_page_picture(tab, &fixture_png()));
}

#[test]
fn fourth_map_page_waits_for_the_oldest_safe_discard_and_restores_its_url() {
    let (_directory, mut shell, _, search) = review_desk_with_search();
    let mut tabs = Vec::new();
    for slot in 0..4 {
        let address = format!("https://example.com/destination-{slot}");
        shell.home_intent(HomeCommand::OpenPage {
            search,
            slot,
            entry: "site".into(),
            url: Some(url::Url::parse(&address).unwrap()),
            background: false,
        });
        let tab = front(&shell);
        tabs.push(tab);
        if slot < 3 {
            loaded(&mut shell, tab, &address);
        }
        let live = tabs
            .iter()
            .filter(|id| shell.items.tab(**id).unwrap().has_view())
            .count();
        assert_eq!(live, tabs.len().min(3));
    }
    let fourth = tabs[3];
    assert!(!shell.items.tab(fourth).unwrap().has_view());
    let (oldest, probe) = first_probing_discard(&shell);
    assert_eq!(oldest, tabs[0]);
    acknowledge_safe_discard(&mut shell, oldest, probe);
    assert!(!shell.items.tab(oldest).unwrap().has_view());
    assert!(shell.items.tab(fourth).unwrap().has_view());
    loaded(&mut shell, fourth, "https://example.com/destination-3");
    let binding = shell.desk_current_binding(oldest).unwrap();
    shell.desk_intent(zephium_ipc::desk::DeskIntentV1::PageRestore {
        desk: binding.desk,
        page: binding.page,
    });
    let (next, probe) = first_probing_discard(&shell);
    acknowledge_safe_discard(&mut shell, next, probe);
    assert!(shell.items.tab(oldest).unwrap().has_view());
    assert_eq!(
        shell
            .items
            .tab(oldest)
            .unwrap()
            .url
            .as_ref()
            .unwrap()
            .as_str(),
        "https://example.com/destination-0"
    );
}

#[test]
fn pins_open_a_separate_live_slot_and_unpin_preserves_the_ceiling() {
    use zephium_ipc::desk::{DeskIntentV1, DeskResponseV1};
    let (_dir, mut shell, _, search) = review_desk_with_search();
    let mut pinned = None;
    for slot in 0..4 {
        let url = format!("https://example.com/pinned-{slot}");
        shell.home_intent(HomeCommand::OpenPage {
            search,
            slot,
            entry: "site".into(),
            url: Some(url::Url::parse(&url).unwrap()),
            background: false,
        });
        let tab = front(&shell);
        loaded(&mut shell, tab, &url);
        assert!(shell.items.tab(tab).unwrap().has_view());
        if slot == 0 {
            let binding = shell.desk_current_binding(tab).unwrap();
            assert!(matches!(
                shell.desk_intent(DeskIntentV1::PagePin {
                    desk: binding.desk,
                    page: binding.page,
                    pinned: true
                }),
                DeskResponseV1::Applied
            ));
            pinned = Some(binding);
        }
    }
    let b = pinned.unwrap();
    let unpin = || DeskIntentV1::PagePin {
        desk: b.desk,
        page: b.page,
        pinned: false,
    };
    assert!(matches!(
        shell.desk_intent(unpin()),
        DeskResponseV1::Error {
            error: zephium_ipc::work::WorkFailureV1::Capacity
        }
    ));
    shell.close_in_any_space(front(&shell));
    assert!(matches!(
        shell.desk_intent(unpin()),
        DeskResponseV1::Applied
    ));
}

#[test]
fn the_launcher_offers_spread_only_with_a_page_in_front() {
    let (mut shell, _engine, _maps, seen) = home_shell(Ok(MapKind::Destinations));
    let offered = |shell: &mut Shell, request: &str| {
        let window = shell.windows.focused().unwrap();
        let context = zephium_ipc::SearchContext {
            window_id: window.id.to_string(),
            profile_id: window.profile.to_string(),
            space_id: window.space.to_string(),
            session_id: "panel-session".into(),
            request_id: request.into(),
            source_moment: None,
            plain: None,
        };
        shell.search_scoped("spread", context, false);
        seen.lock()
            .unwrap()
            .iter()
            .rev()
            .find_map(|projection| {
                match projection {
                Projection::Search(results) => Some(results.results.iter().any(|row| {
                    matches!(&row.action, SearchAction::RunCommand { id } if id == "page.spread")
                })),
                _ => None,
            }
            })
            .unwrap()
    };
    assert!(!offered(&mut shell, "desk"), "the desk is no page");
    run_from_home(&mut shell, "docs.rs", "url", false);
    let tab = front(&shell);
    loaded(&mut shell, tab, "https://docs.rs/");
    assert!(offered(&mut shell, "page"));
}

#[test]
fn a_spread_maps_the_page_a_tab_shows_and_reads_only_that_page() {
    let (mut shell, engine, maps, _seen) = home_shell(Ok(MapKind::Destinations));
    let refused = shell.handle_operation(Command::Run("page.spread".into()));
    assert_eq!(refused.outcome, OperationOutcome::Rejected, "Home itself");
    run_from_home(&mut shell, "docs.rs", "url", false);
    let tab = front(&shell);
    loaded(&mut shell, tab, "http://plain.example/");
    assert!(!shell.is_home_tab(tab));
    let refused = shell.handle_operation(Command::Run("page.spread".into()));
    assert_eq!(refused.outcome, OperationOutcome::Rejected, "not https");
    assert!(maps.started.lock().unwrap().is_empty());

    let url = url::Url::parse("https://garden.example/guides").unwrap();
    commit_url(&mut shell, tab, url.as_str());
    shell.handle(Command::Engine(EngineEvent::LoadingChanged {
        id: tab,
        loading: true,
    }));
    let refused = shell.handle_operation(Command::Run("page.spread".into()));
    assert_eq!(refused.outcome, OperationOutcome::Rejected, "still loading");
    loaded(&mut shell, tab, url.as_str());
    shell.handle(Command::Engine(EngineEvent::TitleChanged {
        id: tab,
        title: "Garden guides".into(),
    }));
    let spread = shell.handle_operation(Command::Run("page.spread".into()));
    assert_ne!(spread.outcome, OperationOutcome::Rejected);
    let started = maps.started.lock().unwrap().clone();
    assert_eq!(started.len(), 1);
    let page = started[0].page.clone().expect("a spread names its page");
    assert_eq!((page.tab, &page.url), (tab, &url));
    let search = shell
        .home_records()
        .unwrap()
        .searches
        .iter()
        .find(|search| search.kind == SearchKind::Spread)
        .cloned()
        .unwrap();
    assert_eq!(search.text, "Garden guides");
    let map = search.map.unwrap();

    let elsewhere = read(&mut shell, |done| HomeCommand::ReadPage {
        map,
        page: crate::home::SpreadPage {
            tab,
            url: url::Url::parse("https://garden.example/other").unwrap(),
        },
        done,
    });
    assert_eq!(
        elsewhere.try_recv().unwrap(),
        Err(ResultsRefusal::Redirected)
    );
    let unknown = read(&mut shell, |done| HomeCommand::ReadPage {
        map: MapId(map.0 + 99),
        page: page.clone(),
        done,
    });
    assert_eq!(unknown.try_recv().unwrap(), Err(ResultsRefusal::Unknown));
    assert!(reads(&engine).is_empty());

    let answer = read(&mut shell, |done| HomeCommand::ReadPage {
        map,
        page: page.clone(),
        done,
    });
    assert_eq!(reads(&engine).len(), 1, "the person's own tab is read once");
    answered(
        &mut shell,
        tab,
        read_id(&engine, 0),
        url.as_str(),
        "<main><a href=\"/soil\">Soil</a></main>",
    );
    assert_eq!(answer.try_recv().unwrap().unwrap().url, url);
}
