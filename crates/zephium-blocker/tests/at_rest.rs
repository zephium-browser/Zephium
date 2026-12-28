//! What the shipped rules hold while nobody browses, and what loading them
//! takes on the way. In its own program, so no other test is counted.

#![cfg(any(
    all(target_os = "windows", feature = "runtime"),
    all(not(target_os = "windows"), feature = "webkit")
))]

use std::alloc::{GlobalAlloc, Layout, System};
use std::io::Read;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use zephium_core::blocker::DocumentStyleProvider;

static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

struct Counted;
// SAFETY: every call goes unchanged to the system allocator.
unsafe impl GlobalAlloc for Counted {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let live = LIVE.fetch_add(layout.size(), Relaxed) + layout.size();
        PEAK.fetch_max(live, Relaxed);
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, at: *mut u8, layout: Layout) {
        LIVE.fetch_sub(layout.size(), Relaxed);
        unsafe { System.dealloc(at, layout) }
    }
}
#[global_allocator]
static ALLOCATOR: Counted = Counted;

/// What stays and what was needed at most, in KiB.
fn costs<T>(load: impl FnOnce() -> T) -> (T, usize, usize) {
    let before = LIVE.load(Relaxed);
    PEAK.store(before, Relaxed);
    let value = load();
    (
        value,
        LIVE.load(Relaxed).saturating_sub(before) / 1024,
        (PEAK.load(Relaxed) - before) / 1024,
    )
}

const LISTS: [&str; 9] = [
    "easylist",
    "easyprivacy",
    "ublock-filters",
    "ublock-quick-fixes",
    "ublock-link-shorteners",
    "ublock-privacy",
    "ublock-resource-abuse",
    "ublock-unbreak",
    "ublock-badware",
];
fn shipped() -> Vec<String> {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/blocker-seed/v1");
    LISTS
        .iter()
        .map(|name| {
            let file = std::fs::File::open(format!("{dir}/{name}.txt.gz")).unwrap();
            let mut text = String::new();
            flate2::read::GzDecoder::new(file)
                .read_to_string(&mut text)
                .unwrap();
            text
        })
        .collect()
}

/// What a page looks up is built when the first one asks.
fn first_page(rules: &dyn DocumentStyleProvider) {
    assert!(rules.document_plan("https://example.com/").unwrap().generic);
}

#[test]
fn the_shipped_rules_stay_small() {
    let lists = shipped();
    let record = zephium_blocker::CosmeticPolicy::compile(lists.iter().map(String::as_str))
        .unwrap()
        .encode()
        .unwrap();
    let (policy, held, most) = costs(|| {
        let policy = zephium_blocker::CosmeticPolicy::decode(&record).unwrap();
        first_page(policy.as_ref());
        policy
    });
    eprintln!("hiding rules: {held} KiB held, {most} KiB at most");
    assert!(held < HIDING.0 && most < HIDING.1);
    drop((policy, record));

    #[cfg(unix)]
    all_rules(lists);
}

/// The next start of the browser: everything comes from the kept record.
#[cfg(unix)]
fn all_rules(lists: Vec<String>) {
    use std::{
        os::unix::fs::PermissionsExt,
        sync::{mpsc, Arc},
        time::{Duration, Instant},
    };
    use zephium_blocker::*;
    use zephium_core::{blocker::*, ids::ProfileId, ports::blocker::*};

    let root = tempfile::tempdir_in(std::env::current_dir().unwrap()).unwrap();
    std::fs::set_permissions(root.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
    let config = CompiledArtifactCacheConfig::new(root.path()).unwrap();
    let start = |catalog| {
        let worker = WorkerBlocker::start_with_policy_catalog(catalog, config.clone()).unwrap();
        let (send, receive) = mpsc::sync_channel(1);
        let asked = worker.compile(
            ProfileId::from(1),
            ContentPolicyGeneration::new(1).unwrap(),
            BlockerConfig { enabled: true },
            Box::new(move |outcome| send.send(outcome).unwrap()),
        );
        assert_eq!(asked, BlockerDispatch::Scheduled);
        let BlockerCompileOutcome::Compiled(rules) =
            receive.recv_timeout(Duration::from_secs(120)).unwrap()
        else {
            panic!("the shipped rules must load")
        };
        (worker, rules)
    };
    let stop = |(worker, rules): (Arc<WorkerBlocker>, Arc<ContentRules>)| {
        drop(rules);
        worker.shutdown_until(Instant::now() + Duration::from_secs(5));
    };
    let identity = [7; 32];
    let sources = std::sync::Mutex::new(Some(lists));
    stop(start(PolicyCatalog::deferred_reloadable(
        identity,
        move || {
            let lists = sources.lock().unwrap().take().unwrap();
            let sources = LISTS
                .iter()
                .zip(lists)
                .map(|(id, text)| {
                    PolicySource::new(
                        SourceId::new(*id).unwrap(),
                        SourceFormat::Standard,
                        text.into(),
                    )
                })
                .collect();
            Ok(StaticPolicyCatalog::new(sources).unwrap())
        },
    )));
    let (running, held, most) = costs(|| {
        let running = start(PolicyCatalog::deferred_reloadable(identity, || {
            Err(BlockerCompileFailure::SourceUnavailable)
        }));
        first_page(running.1.cosmetics().unwrap().as_ref());
        running
    });
    eprintln!("all rules: {held} KiB held, {most} KiB at most");
    assert!(held < ALL.0 && most < ALL.1);
    stop(running);
}

// A little above what was measured. Raise them only for more rules.
const HIDING: (usize, usize) = (9_000, 13_000);
#[cfg(unix)]
const ALL: (usize, usize) = (6_500, 19_000);
