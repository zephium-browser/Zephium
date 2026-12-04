use std::collections::BTreeSet;
use std::sync::atomic::AtomicUsize;
use std::time::Duration;

use super::*;
use crate::home::{Folded, LiveMap, Targets};
use zephium_core::home::{MapId, SearchId};
use zephium_core::ids::ProfileId;
use zephium_core::search::SearchEngine;
use zephium_map::session::{Failure, FetchResult};
use zephium_map_driver::{
    FetchRequest, Io, MapRequest, MemoryMemo, Raster, RasterRequest, Reading, ResultsPage,
    ResultsSource, SystemClock,
};

const HOSTILE: &str = "secret words https://evil.example/?q=leak \u{202e}<script>";

fn png() -> Vec<u8> {
    let mut bytes = Vec::new();
    image::DynamicImage::ImageRgba8(image::RgbaImage::from_fn(320, 180, |x, y| {
        image::Rgba([x as u8, y as u8, 200, 255])
    }))
    .write_to(
        &mut std::io::Cursor::new(&mut bytes),
        image::ImageFormat::Png,
    )
    .unwrap();
    bytes
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap()
}

fn wait_for(done: impl Fn() -> bool) {
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while !done() {
        assert!(std::time::Instant::now() < deadline, "nothing settled");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_finished_search_is_one_line_of_classes_and_counts() {
    let line = SearchLine {
        outcome: MapOutcome::Failed {
            failure: MapFailure::Consent,
        },
        slots: [SlotClass::Stale, SlotClass::Failed(MapFailure::NoResults)],
        results: ResultDelivery::default(),
        session_ms: 4210,
        counts: Counts {
            fetches: 12,
            bytes: 48_211,
            render_unavailable: 1,
            anonymous_unavailable: 2,
            truncated_results: 0,
            over_ceiling: 0,
        },
    };
    let reads = ReadStats {
        results_ms: 812,
        asked: 1,
        dropped: [("callback_dropped", 1)].into(),
        parse_limits: [("node_text_bytes", 1)].into(),
        ..ReadStats::default()
    };
    let media = MarkOutcomes {
        destinations: 8,
        glances: 6,
        failed_glances: 2,
        icons: [(MarkClass::Held, 9), (MarkClass::Robots, 1)].into(),
        pictures: [(MarkClass::NoImageLink, 1), (MarkClass::Timeout, 1)].into(),
    };
    let text = line.text(&reads, &media);
    assert!(text.starts_with(
        "home: search outcome=failed failure=consent slots=stale,no_results results_ms=812 "
    ));
    for field in [
        " reads_dropped=callback_dropped:1 ",
        " parse_limits=node_text_bytes:1 ",
        " picture_outcomes=timeout:1,no_image_link:1 ",
        " destinations=8 glances=6 failed_glances=2 ",
        " icon_outcomes=held:9,robots:1 ",
    ] {
        assert!(text.contains(field), "{text}");
    }
    let done = SearchLine {
        outcome: MapOutcome::Done,
        slots: [SlotClass::Read, SlotClass::None],
        ..line
    };
    assert!(done
        .text(&reads, &media)
        .starts_with("home: search outcome=done failure=none slots=read,none "));
}

#[test]
fn the_line_waits_for_every_mark_and_is_written_once() {
    let lines = Arc::new(Mutex::new(Vec::new()));
    let sink = lines.clone();
    let log: Log = Arc::new(move |line| sink.lock().unwrap().push(line.to_owned()));
    let ledger = Arc::new(Ledger::default());
    let line = SearchLine {
        outcome: MapOutcome::Done,
        slots: [SlotClass::Read, SlotClass::None],
        results: ResultDelivery::default(),
        session_ms: 5,
        counts: Counts::default(),
    };
    let reading = Pending::new(&ledger, &log);
    ledger.reads.lock().unwrap().results_ms = 30;
    ledger.ended(line, &log);
    assert!(
        lines.lock().unwrap().is_empty(),
        "a mark is still being read"
    );
    ledger.icon_outcome(MarkClass::Fetched);
    drop(reading);
    ledger.ended(line, &log);
    let written = lines.lock().unwrap().clone();
    assert_eq!(written.len(), 1);
    assert!(written[0].contains(" results_ms=30 "), "{}", written[0]);
    assert!(
        written[0].ends_with(" pictures=0 icons=1"),
        "{}",
        written[0]
    );
}

struct Results(String);
impl ResultsSource for Results {
    fn load(&self, url: tauri::Url) -> Reading<Result<ResultsPage, Failure>> {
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

/// Acme's site, whose words and links are hostile; its pictures are fine.
struct Site {
    rasters: AtomicUsize,
}

impl Fetcher for Site {
    fn fetch(&self, request: FetchRequest) -> Reading<Result<FetchResult, Failure>> {
        if request.url.host_str() == Some("www.reddit.com") {
            assert_eq!(request.url.path(), "/robots.txt");
            return Box::pin(async move {
                Ok(FetchResult {
                    final_url: request.url,
                    content_type: "text/plain".into(),
                    charset: None,
                    bytes: b"User-agent: *\nDisallow: /\n".to_vec(),
                    truncated: false,
                })
            });
        }
        let body = match (request.url.host_str(), request.url.path()) {
            (Some("acme.com"), "/") => Some(format!(
                "<head><title>Acme {HOSTILE}</title>\
                 <link rel='icon' href='https://acme.com/i.png'>\
                 <meta property='og:image' content='https://acme.com/og.png'></head>\
                 <nav><a href='/pricing'>Pricing {HOSTILE}</a></nav>"
            )),
            _ => None,
        };
        Box::pin(async move {
            match body {
                Some(body) => Ok(FetchResult {
                    final_url: request.url,
                    content_type: "text/html".into(),
                    charset: None,
                    bytes: body.into_bytes(),
                    truncated: false,
                }),
                None => Err(Failure::Missing),
            }
        })
    }
}

impl RasterFetcher for Site {
    fn raster(&self, request: RasterRequest) -> Reading<Result<Raster, Failure>> {
        self.rasters.fetch_add(1, Ordering::AcqRel);
        Box::pin(async move {
            match request.url.path() {
                "/i.png" | "/og.png" => Ok(Raster {
                    final_url: request.url,
                    bytes: png(),
                }),
                _ => Err(Failure::Missing),
            }
        })
    }
}

type Sent = Arc<Mutex<Vec<(&'static str, Vec<String>)>>>;

/// A shell that wants every icon and records what it is sent.
fn shell(sent: Sent) -> Dispatch {
    Arc::new(move |command| {
        let Command::Home(command) = command else {
            return false;
        };
        match *command {
            HomeCommand::Marks { icons, done, .. } => {
                let origins: Vec<String> = icons.into_iter().map(|(_, origin)| origin).collect();
                sent.lock().unwrap().push(("marks", origins.clone()));
                done.finish(MarkRequests {
                    wanted: origins
                        .into_iter()
                        .collect::<BTreeSet<_>>()
                        .into_iter()
                        .collect(),
                    held: Vec::new(),
                });
            }
            HomeCommand::Icon { origin, rgba, .. } => {
                assert_eq!(rgba.len(), zephium_core::icon::RGBA32_BYTES);
                sent.lock().unwrap().push(("icon", vec![origin]));
            }
            HomeCommand::Picture { node, bytes, .. } => {
                assert!(bytes.len() <= crate::raster::MAX_PICTURE_BYTES);
                assert_eq!(
                    image::guess_format(&bytes).ok(),
                    Some(image::ImageFormat::Jpeg)
                );
                sent.lock()
                    .unwrap()
                    .push(("picture", vec![node.to_string()]));
            }
            _ => {}
        }
        true
    })
}

/// What the shell was sent, the lines written and the rasters read.
type Searched = (Vec<(&'static str, Vec<String>)>, Vec<String>, usize);

fn search_acme(query: &str, private: bool) -> Searched {
    let runtime = runtime();
    let sent: Sent = Arc::default();
    let lines = Arc::new(Mutex::new(Vec::<String>::new()));
    let sink = lines.clone();
    let host = Host::logged(
        shell(sent.clone()),
        Arc::new(|_, _| {}),
        runtime.handle().clone(),
        None,
        Arc::new(move |line| sink.lock().unwrap().push(line.to_owned())),
    );
    let site = start_acme(&host, query, private);
    wait_for(|| !lines.lock().unwrap().is_empty());
    std::thread::sleep(Duration::from_millis(50));
    let sent = sent.lock().unwrap().clone();
    let lines = lines.lock().unwrap().clone();
    (sent, lines, site.rasters.load(Ordering::Acquire))
}

fn start_acme(host: &Arc<Host>, query: &str, private: bool) -> Arc<Site> {
    start_search(host, query, private, SearchEngine::DuckDuckGo,
        format!("<main><article><h2><a href='https://acme.com/'>Acme {HOSTILE}</a></h2></article></main>"))
}

fn start_search(
    host: &Arc<Host>,
    query: &str,
    private: bool,
    engine: SearchEngine,
    html: String,
) -> Arc<Site> {
    let site = Arc::new(Site {
        rasters: AtomicUsize::new(0),
    });
    let ledger = Arc::new(Ledger::default());
    let io = Io {
        results: Arc::new(Results(html)),
        fetch: site.clone(),
        memo: Arc::new(MemoryMemo::new()),
        clock: Arc::new(SystemClock::new()),
    };
    let request = MapRequest {
        query: query.into(),
        engine,
        session_id: 11,
        profile: "p".into(),
        private,
        page: None,
    };
    let (driver, changes) = Driver::start(request, io, &host.runtime).unwrap();
    host.maps().insert(
        MapId(11),
        LiveMap {
            private,
            spread: false,
            search: SearchId(11),
            window: 1,
            profile: ProfileId::generate(),
            driver: Some(driver),
            folded: Folded::default(),
            targets: Targets::default(),
            ledger,
            media: Some(Arc::new(MapMedia::new(site.clone(), site.clone(), private))),
        },
    );
    host.pump(MapId(11), changes);
    site
}

#[test]
fn a_read_place_wears_its_icon_and_picture_and_its_line_carries_no_words() {
    let (sent, lines, rasters) = search_acme("acme", false);
    assert!(
        sent.contains(&("icon", vec!["https://acme.com".into()])),
        "{sent:?}"
    );
    assert!(
        sent.contains(&("picture", vec!["place-0".into()])),
        "{sent:?}"
    );
    assert!(sent.contains(&("picture", vec!["place-card-0".into()])));
    assert!(
        sent.contains(&("picture", vec!["destination-0".into()])),
        "{sent:?}"
    );
    assert!(
        sent.contains(&("picture", vec!["destination-card-0".into()])),
        "{sent:?}"
    );
    assert!(rasters >= 2);
    let line = lines[0].clone();
    assert!(
        line.starts_with("home: search outcome=done failure=none slots=read,"),
        "{line}"
    );
    assert!(line.ends_with(" pictures=2 icons=1"), "{line}");
    let keys: Vec<&str> = line
        .split(' ')
        .skip(2)
        .filter_map(|field| field.split_once('=').map(|(key, _)| key))
        .collect();
    assert_eq!(
        keys,
        [
            "outcome",
            "failure",
            "slots",
            "results_ms",
            "load_ms",
            "first_read_ms",
            "reads_asked",
            "reads_answered",
            "reads_dropped",
            "rereads",
            "parse_limits",
            "truncated_results",
            "results_found",
            "results_sent",
            "results_dropped",
            "session_ms",
            "fetches",
            "bytes",
            "anonymous_unavailable",
            "picture_outcomes",
            "destinations",
            "glances",
            "failed_glances",
            "icon_outcomes",
            "pictures",
            "icons"
        ]
    );
    for hostile in [
        "acme", "secret", "evil", "http", "://", "leak", "script", "\u{202e}", "?",
    ] {
        assert!(!line.contains(hostile), "{hostile}: {line}");
    }
    assert_eq!(lines.len(), 1);
}

#[test]
fn an_ordinary_search_reads_the_destinations_declared_icon_and_both_picture_sizes() {
    let (sent, lines, _) = search_acme("how to identify wild berries", false);
    assert!(sent.contains(&("icon", vec!["https://acme.com".into()])));
    for node in ["destination-0", "destination-card-0"] {
        assert!(sent.contains(&("picture", vec![node.into()])));
    }
    assert!(lines[0].contains("destinations=1 glances=1 failed_glances=0"));
}

#[test]
fn a_private_search_reads_no_icon_or_picture_and_still_binds_its_nodes() {
    let (sent, lines, rasters) = search_acme("acme", true);
    assert_eq!(rasters, 0, "no raster request leaves a private map");
    assert!(
        sent.contains(&("marks", vec!["https://acme.com".into()])),
        "{sent:?}"
    );
    assert!(sent.iter().all(|(kind, _)| *kind == "marks"), "{sent:?}");
    assert_eq!(lines.len(), 1);
    assert!(lines[0].ends_with(" pictures=0 icons=0"), "{}", lines[0]);
}

fn profile_store(dir: &std::path::Path, profile: ProfileId) -> zephium_store::SqliteStore {
    use zephium_core::{
        profiles::ProfileKind,
        session::{PersistedProfile, SessionState},
    };
    let store = zephium_store::SqliteStore::open(dir).unwrap();
    store.save_session(SessionState {
        profiles: vec![PersistedProfile {
            id: profile,
            kind: ProfileKind::Default,
            name: "Map".into(),
        }],
        ..Default::default()
    });
    assert!(store.flush());
    store
}

#[test]
fn a_restored_destination_replays_its_profile_raster_without_a_network_reader() {
    use crate::home::{durable, HomeMaps, HostPort, MapRestore};
    let runtime = runtime();
    let dispatch = shell(Arc::default());
    let body = Arc::new(Mutex::new(None));
    let saved = body.clone();
    let ended = Arc::new(AtomicBool::new(false));
    let done = ended.clone();
    let host = Host::logged(
        Arc::new(move |command| {
            if let Command::Home(home) = &command {
                if let HomeCommand::Folded { body, .. } = home.as_ref() {
                    *saved.lock().unwrap() = Some(body.clone());
                }
            }
            dispatch(command)
        }),
        Arc::new(|_, _| {}),
        runtime.handle().clone(),
        None,
        Arc::new(move |_| done.store(true, Ordering::Release)),
    );
    start_acme(&host, "how to identify wild berries", false);
    wait_for(|| ended.load(Ordering::Acquire));
    let body = body.lock().unwrap().take().unwrap();
    let (folded, _) = durable::decode(&body).unwrap();
    let id = &folded.destination_list()[0].id;
    let saved = &folded.icons[id];
    assert_eq!(saved.origin, "https://acme.com");
    assert_eq!(saved.linked.as_deref(), Some("https://acme.com/i.png"));
    let node = HomeNode::Destination(0);
    let (profile, original) = {
        let maps = host.maps();
        let live = &maps[&MapId(11)];
        (
            live.profile,
            live.media.as_ref().unwrap().marks()[&node]
                .icon
                .clone()
                .unwrap(),
        )
    };
    drop(host);

    let dir = tempfile::tempdir().unwrap();
    let store = profile_store(dir.path(), profile);
    let rgba = crate::raster::icon(&png()).unwrap();
    assert_eq!(
        zephium_core::icon::revision(&rgba).as_deref(),
        Some(original.revision.as_str())
    );
    store.save_favicon(profile, original.origin.clone(), None, rgba.clone());
    assert!(store.flush());
    assert_eq!(
        store.favicon_rasters(profile, std::slice::from_ref(&original.origin)),
        [(original.origin.clone(), rgba.clone())]
    );
    drop(store);

    let (send, receive) = std::sync::mpsc::channel();
    let host = Host::new(
        Arc::new(move |command| {
            let Command::Home(command) = command else {
                return false;
            };
            match *command {
                HomeCommand::Marks { icons, done, .. } => {
                    assert_eq!(icons, [(node, "https://acme.com".into())]);
                    done.finish(MarkRequests {
                        wanted: vec!["https://acme.com".into()],
                        held: vec![],
                    });
                }
                HomeCommand::Icon { origin, rgba, .. } => send.send((origin, rgba)).unwrap(),
                _ => {}
            }
            true
        }),
        Arc::new(|_, _| {}),
        runtime.handle().clone(),
        None,
    );
    assert!(host
        .store
        .set(Arc::new(
            zephium_store::SqliteStore::open(dir.path()).unwrap()
        ))
        .is_ok());
    let port = HostPort(host.clone());
    assert!(port.restore(MapRestore {
        profile,
        map: MapId(12),
        window: 1,
        search: SearchId(12),
        body: &body,
        spread: false,
    }));
    assert_eq!(
        receive.recv_timeout(Duration::from_secs(5)).unwrap(),
        (original.origin.clone(), rgba)
    );
    assert_eq!(
        host.maps()[&MapId(12)].media.as_ref().unwrap().marks()[&node]
            .icon
            .as_ref(),
        Some(&original)
    );
    assert!(!port.holds(MapId(12)));

    let held = vec![42; zephium_core::icon::RGBA32_BYTES];
    host.held_icon(MapId(12), &original.origin, &held);
    assert_eq!(receive.try_recv().unwrap(), (original.origin.clone(), held));

    let mut old: serde_json::Value = serde_json::from_str(body.as_str()).unwrap();
    old.as_object_mut().unwrap().remove("icons");
    old["v"] = 2.into();
    let old = zephium_core::work::desk::DeskSearchBody::new(old.to_string()).unwrap();
    assert!(port.restore(MapRestore {
        profile,
        map: MapId(13),
        window: 1,
        search: SearchId(13),
        body: &old,
        spread: false,
    }));
    assert!(host.maps()[&MapId(13)].media.is_none());
}

#[test]
fn live_search_checks_disk_before_fetching_an_uncached_declared_icon() {
    let runtime = runtime();
    let sent: Sent = Arc::default();
    let host = Host::new(
        shell(sent.clone()),
        Arc::new(|_, _| {}),
        runtime.handle().clone(),
        None,
    );
    let dir = tempfile::tempdir().unwrap();
    let profile = ProfileId::generate();
    let store = profile_store(dir.path(), profile);
    let rgba = vec![7; zephium_core::icon::RGBA32_BYTES];
    store.save_favicon(profile, "https://example.com".into(), None, rgba.clone());
    assert!(store.flush());
    assert!(host.store.set(Arc::new(store)).is_ok());

    let site = Arc::new(Site {
        rasters: AtomicUsize::new(0),
    });
    let media = Arc::new(MapMedia::new(site.clone(), site.clone(), false));
    let ledger = Arc::new(Ledger::default());
    let asks = [
        "https://example.com/a.png",
        "https://example.com/b.png",
        "https://acme.com/i.png",
    ]
    .into_iter()
    .enumerate()
    .map(|(rank, raw)| {
        let url = tauri::Url::parse(raw).unwrap();
        IconAsk {
            node: HomeNode::Destination(rank as u8),
            origin: icon_origin(&url).unwrap(),
            candidates: icon_candidates(&url, Some(&url)),
        }
    });
    let mut job = MediaJob::default();
    plan_icons(&mut MediaPlan::default(), &media, &ledger, asks, &mut job);
    host.maps().insert(
        MapId(1),
        LiveMap {
            private: false,
            spread: false,
            search: SearchId(1),
            window: 1,
            profile,
            driver: None,
            folded: Folded::default(),
            targets: Targets::default(),
            ledger: ledger.clone(),
            media: Some(media.clone()),
        },
    );
    spawn(&host, MapId(1), media.clone(), ledger.clone(), job);
    wait_for(|| ledger.pending.load(Ordering::Acquire) == 0);
    let sent = sent.lock().unwrap();
    let icons: Vec<_> = sent.iter().filter(|(kind, _)| *kind == "icon").collect();
    assert_eq!(icons.len(), 2);
    assert_eq!(site.rasters.load(Ordering::Acquire), 1);
    let marks = media.marks();
    for rank in [0, 1] {
        let icon = marks[&HomeNode::Destination(rank)].icon.as_ref().unwrap();
        assert_eq!(icon.origin, "https://example.com");
        assert_eq!(
            Some(icon.revision.clone()),
            zephium_core::icon::revision(&rgba)
        );
    }
    assert_eq!(
        marks[&HomeNode::Destination(2)]
            .icon
            .as_ref()
            .unwrap()
            .origin,
        "https://acme.com"
    );
}

/// Answers robots as missing and never answers a raster.
struct Stalled {
    started: AtomicUsize,
    origins: Mutex<BTreeSet<String>>,
}

impl Fetcher for Stalled {
    fn fetch(&self, _: FetchRequest) -> Reading<Result<FetchResult, Failure>> {
        Box::pin(async { Err(Failure::Missing) })
    }
}

impl RasterFetcher for Stalled {
    fn raster(&self, request: RasterRequest) -> Reading<Result<Raster, Failure>> {
        self.started.fetch_add(1, Ordering::AcqRel);
        self.origins
            .lock()
            .unwrap()
            .insert(request.url.origin().ascii_serialization());
        Box::pin(std::future::pending())
    }
}

fn job(hosts: std::ops::Range<usize>) -> MediaJob {
    let mut job = MediaJob::default();
    for host in hosts {
        let origin = format!("https://h{host}.example.com");
        let node = HomeNode::Also(u8::try_from(host % 8).unwrap());
        job.binds.push((node, origin.clone()));
        job.fetch.push(IconAsk {
            node,
            candidates: vec![tauri::Url::parse(&format!("{origin}/favicon.ico")).unwrap()],
            origin,
        });
    }
    job
}

#[test]
fn no_more_than_the_hosts_read_bound_of_marks_is_read_at_once() {
    let runtime = runtime();
    let host = Host::logged(
        shell(Arc::default()),
        Arc::new(|_, _| {}),
        runtime.handle().clone(),
        None,
        Arc::new(|_| {}),
    );
    let stalled = Arc::new(Stalled {
        started: AtomicUsize::new(0),
        origins: Mutex::default(),
    });
    let media = Arc::new(MapMedia::new(stalled.clone(), stalled.clone(), false));
    for map in [1, 2] {
        host.maps().insert(
            MapId(map),
            LiveMap {
                private: false,
                spread: false,
                search: SearchId(map),
                window: 1,
                profile: ProfileId::generate(),
                driver: None,
                folded: Folded::default(),
                targets: Targets::default(),
                ledger: Arc::default(),
                media: Some(media.clone()),
            },
        );
    }
    spawn(&host, MapId(1), media.clone(), Arc::default(), job(0..6));
    spawn(&host, MapId(2), media.clone(), Arc::default(), job(6..12));
    wait_for(|| stalled.started.load(Ordering::Acquire) >= MAX_MEDIA_READS);
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(stalled.started.load(Ordering::Acquire), MAX_MEDIA_READS);
    assert_eq!(host.reads.available_permits(), 0);
}

#[test]
fn a_map_let_go_reads_nothing_more() {
    let runtime = runtime();
    let sent: Sent = Arc::default();
    let host = Host::logged(
        shell(sent.clone()),
        Arc::new(|_, _| {}),
        runtime.handle().clone(),
        None,
        Arc::new(|_| {}),
    );
    let stalled = Arc::new(Stalled {
        started: AtomicUsize::new(0),
        origins: Mutex::default(),
    });
    let media = Arc::new(MapMedia::new(stalled.clone(), stalled.clone(), false));
    spawn(&host, MapId(9), media, Arc::default(), job(0..3));
    wait_for(|| !sent.lock().unwrap().is_empty());
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(
        stalled.started.load(Ordering::Acquire),
        0,
        "no map, no read"
    );
}

#[test]
fn a_change_asks_each_host_of_its_nodes_once_within_the_search_bound() {
    let media = MapMedia::new(
        Arc::new(Stalled {
            started: AtomicUsize::new(0),
            origins: Mutex::default(),
        }),
        Arc::new(Stalled {
            started: AtomicUsize::new(0),
            origins: Mutex::default(),
        }),
        false,
    );
    let mut plan = media.plan.lock().unwrap();
    let mut asked = 0;
    for host in 0..zephium_map_driver::media::MAX_ICON_HOSTS_PER_SEARCH + 5 {
        let origin = format!("https://h{host}.example.com");
        let mut ask = IconAsk {
            node: HomeNode::Also(u8::try_from(host % 8).unwrap()),
            candidates: icon_candidates(&tauri::Url::parse(&origin).unwrap(), None),
            origin,
        };
        if plan.icon(&mut ask).is_ok_and(|planned| planned.fetch) {
            asked += 1;
        }
    }
    assert_eq!(asked, zephium_map_driver::media::MAX_ICON_HOSTS_PER_SEARCH);
}

#[test]
fn inline_engine_icon_requires_matching_raster_bytes_and_decodes_to_one_fixed_icon() {
    use base64::{engine::general_purpose::STANDARD, Engine};
    let mut bytes = std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgba8(16, 16)
        .write_to(&mut bytes, image::ImageFormat::Png)
        .unwrap();
    let data = STANDARD.encode(bytes.get_ref());
    let icon =
        |mime: &str, data: &str| tauri::Url::parse(&format!("data:{mime};base64,{data}")).unwrap();
    assert_eq!(
        crate::raster::icon(&inline_icon(&icon("image/png", &data)).unwrap())
            .unwrap()
            .len(),
        4096
    );
    assert_eq!(
        inline_icon(&icon("image/png", &data)).as_ref(),
        Some(bytes.get_ref())
    );
    for (mime, data) in [
        ("image/jpeg", data.as_str()),
        ("image/svg+xml", "PHN2Zz4="),
        ("image/png", "bad!"),
        ("image/png", &"A".repeat(17000)),
    ] {
        assert!(inline_icon(&icon(mime, data)).is_none());
    }
}

#[test]
fn reddit_inline_icon_survives_a_robots_refusal_without_a_remote_icon_request() {
    let rt = runtime();
    let sent: Sent = Arc::default();
    let lines = Arc::new(Mutex::new(Vec::new()));
    let recorded = lines.clone();
    let host = Host::logged(
        shell(sent.clone()),
        Arc::new(|_, _| {}),
        rt.handle().clone(),
        None,
        Arc::new(move |line| recorded.lock().unwrap().push(line.to_owned())),
    );
    let html = include_str!("../../../../crates/zephium-map/tests/fixtures/results/google.html");
    let article = html
        .split_once("</article>")
        .unwrap()
        .0
        .replace("https://tokio.rs/", "https://www.reddit.com/r/rust/");
    let site = start_search(
        &host,
        "rust async runtime",
        false,
        SearchEngine::Google,
        format!("{article}</article></main>"),
    );
    wait_for(|| !lines.lock().unwrap().is_empty());
    assert!(sent
        .lock()
        .unwrap()
        .contains(&("icon", vec!["https://www.reddit.com".into()])));
    assert_eq!(site.rasters.load(Ordering::Acquire), 0);
    assert!(lines.lock().unwrap()[0].contains("failed_glances=1"));
}
