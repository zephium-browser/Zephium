use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use zephium_blocker::{
    CompiledArtifactCacheConfig, PolicyCatalog, PolicySource, SourceFormat, SourceId,
    StaticPolicyCatalog, WorkerBlocker,
};
use zephium_core::blocker::*;
use zephium_core::ports::blocker::{BlockerCompileOutcome, BlockerCompiler, BlockerDispatch};

#[path = "trace.rs"]
mod trace;

const OBSERVE: &str = include_str!("../../../../scripts/blocker-lab/observe.js");
pub const REJECT: &str = include_str!("../../../../scripts/blocker-lab/reject.js");
pub const STYLE: &str = include_str!("../../src/host/content_style.js");
pub const LITE: &str = "ddkjiahejlhfcafbddmgiahcphecmpfh";
const SITES: &str = include_str!("../../../../scripts/blocker-lab/sites.txt");
const HOSTS: &str = include_str!("../../../../scripts/blocker-corpus/hosts-allowed.txt");
/// Rules for the local control page alone, so that hiding and scriptlets can
/// be seen to act. They name no public host.
const CONTROL_RULES: &str = "zlab.localhost##.zlab-specific\n\
    zlab.localhost##+js(set-constant, zlabScriptlet, true)\n";

pub struct Run {
    pub mode: String,
    pub output: PathBuf,
    pub trace: Option<String>,
    /// Where the lists were compiled ahead, by a process of their own.
    #[cfg(target_os = "macos")]
    pub prepared: PathBuf,
    pub rules: Option<Arc<ContentRules>>,
    _worker: Option<Arc<WorkerBlocker>>,
}

impl Run {
    pub fn new() -> Self {
        let mode = std::env::var("LAB_MODE").unwrap();
        assert!(matches!(mode.as_str(), "prepare" | "off" | "on" | "lite"));
        let root = PathBuf::from(std::env::var_os("LAB_OUT").unwrap());
        let prepared = root.join("prepared");
        let output = if mode == "prepare" {
            prepared.clone()
        } else {
            root.join(&mode)
        };
        create(&output);
        if mode == "on"
            && let Some(rule) = fox_trial()
        {
            assert_eq!(std::env::var("LAB_CASES").unwrap(), "foxnews");
            std::fs::write(output.join("fox-trial.txt"), rule).unwrap();
        }
        if mode == "on" && fox_control() {
            assert!(std::env::var("LAB_CASES")
                .unwrap()
                .split(',')
                .all(|id| site(id) == "foxnews"));
            std::fs::write(
                output.join("fox-control.txt"),
                "New Fox scriptlets excepted\n",
            )
            .unwrap();
        }
        let start = Instant::now();
        let (worker, rules) = match mode.as_str() {
            "prepare" => (None, Some(compile(&prepared))),
            // As the app does from its second start: the compiled policy is
            // read back, and no list is parsed in the process being measured.
            "on" => {
                let (worker, rules) = load(&prepared);
                (Some(worker), Some(rules))
            }
            _ => (None, None),
        };
        if let Some(policy) = &rules {
            assert!(policy.coverage().has_blocking_entries());
            assert!(policy.navigation_policy().is_some());
            assert!(policy.cosmetics().unwrap().scriptlet_program().is_some());
            let key = if mode == "prepare" { "COMPILE" } else { "LOAD" };
            println!("{key} {}", start.elapsed().as_millis());
        }
        Self {
            trace: trace::script(),
            mode,
            output,
            #[cfg(target_os = "macos")]
            prepared,
            rules,
            _worker: worker,
        }
    }

    pub fn observers(&self) -> impl Iterator<Item = &str> {
        [STYLE, OBSERVE].into_iter().chain(self.trace.as_deref())
    }

    pub fn extension(&self, root: &Path) -> PathBuf {
        let path = self.output.parent().unwrap().join("lite.crx");
        assert!(path.metadata().unwrap().len() <= 64 * 1024 * 1024);
        let bytes = std::fs::read(path).unwrap();
        let expected = zephium_webext::ExtensionId::parse(LITE).unwrap();
        let crx = zephium_webext::crx::verify(&bytes, Some(&expected)).unwrap();
        let package = root.join("extension");
        zephium_webext::archive::extract(crx.zip, &package, &Default::default()).unwrap();
        #[cfg(target_os = "windows")]
        {
            use base64::Engine;
            let file = package.join("manifest.json");
            let mut manifest: Value =
                serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
            manifest["key"] =
                json!(base64::engine::general_purpose::STANDARD.encode(crx.public_key));
            std::fs::write(file, serde_json::to_vec(&manifest).unwrap()).unwrap();
        }
        package
    }

    /// Cases are site names, with `.2` and up for a repeated visit.
    pub fn visits(&self) -> impl Iterator<Item = (String, &'static str)> {
        let ids = std::env::var("LAB_CASES").unwrap();
        ids.split(',')
            .map(|id| {
                let pair = SITES
                    .lines()
                    .filter_map(|s| s.split_once(' '))
                    .find(|(name, _)| *name == site(id))
                    .unwrap();
                (id.to_owned(), pair.1)
            })
            .collect::<Vec<_>>()
            .into_iter()
    }
}

fn site(id: &str) -> &str {
    id.split('.').next().unwrap_or(id)
}

fn create(dir: &Path) {
    let mut builder = std::fs::DirBuilder::new();
    // A process started again after a failed visit finds its directory.
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(dir).unwrap();
}

fn seed() -> (PathBuf, Value) {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/blocker-seed/v1");
    let catalog: Value = serde_json::from_str(include_str!(
        "../../../../assets/blocker-seed/v1/catalog.json"
    ))
    .unwrap();
    assert_eq!(catalog["sources"].as_array().unwrap().len(), 9);
    (dir, catalog)
}

// Diagnostic trials keep network filtering, cosmetics and the existing
// property settings identical. Only the Fox listener, timer and text filters are excepted.
fn fox_control() -> bool {
    std::env::var("LAB_FOX_CONTROL").as_deref() == Ok("1")
}

// One exception to a pinned filter per cold visit. No page or caller
// supplied expression can enter the catalog.
fn fox_trial() -> Option<&'static str> {
    let trial = std::env::var_os("LAB_FOX_TRIAL")?;
    assert!(!fox_control() && std::env::var("LAB_TRACE").as_deref() == Ok("1"));
    Some(match trial.to_str() {
        Some("disabled") => "rmnt, script, adblockerDisabled,",
        Some("unshift") => r"rmnt, script, /typeof [a-z]\.unshift/,",
        Some("timer") => "abort-current-inline-script, setTimeout, succeedscene.com)",
        _ => panic!("unknown Fox trial"),
    })
}

fn identity() -> [u8; 32] {
    use sha2::{Digest, Sha256};
    let mut hash = Sha256::new();
    let (_, catalog) = seed();
    hash.update(catalog.to_string());
    hash.update(CONTROL_RULES);
    if fox_control() {
        hash.update(b"fox-control-v1");
    }
    if let Some(rule) = fox_trial() {
        hash.update(rule);
    }
    hash.finalize().into()
}

fn source_text(dir: &Path, id: &SourceId, source: &Value) -> String {
    use sha2::{Digest, Sha256};
    use std::io::Read;
    let file = std::fs::File::open(dir.join(format!("{}.txt.gz", id.as_str()))).unwrap();
    let mut text = String::new();
    flate2::read::GzDecoder::new(file)
        .take(4 * 1024 * 1024 + 1)
        .read_to_string(&mut text)
        .unwrap();
    assert_eq!(source["length"], text.len());
    assert_eq!(
        source["sha256"],
        format!("{:x}", Sha256::digest(text.as_bytes()))
    );
    text
}

fn sources() -> StaticPolicyCatalog {
    let (dir, catalog) = seed();
    let trial = fox_trial();
    let mut extra = CONTROL_RULES.to_owned();
    let mut sources: Vec<_> = catalog["sources"]
        .as_array()
        .unwrap()
        .iter()
        .map(|source| {
            let id = SourceId::new(source["id"].as_str().unwrap()).unwrap();
            let text = source_text(&dir, &id, source);
            if fox_control() || trial.is_some() {
                for line in text.lines() {
                    if let Some((domains, call)) = line.split_once("##+js(")
                        && domains.split(',').any(|host| host == "foxnews.com")
                        && match trial {
                            Some(prefix) => call.starts_with(prefix),
                            None => {
                                matches!(call.split(',').next(), Some("aeld" | "nostif" | "rmnt"))
                            }
                        }
                    {
                        extra.push_str("foxnews.com#@#+js(");
                        extra.push_str(call);
                        extra.push('\n');
                    }
                }
            }
            let trusted = zephium_blocker::official_source_trusts_scriptlets(&id);
            let source = PolicySource::new(id, SourceFormat::Standard, Arc::from(text));
            if trusted {
                source.trusting_scriptlets()
            } else {
                source
            }
        })
        .collect();
    if fox_control() {
        assert_eq!(extra.lines().count(), CONTROL_RULES.lines().count() + 6);
    } else if trial.is_some() {
        assert_eq!(extra.lines().count(), CONTROL_RULES.lines().count() + 1);
    }
    sources.push(PolicySource::new(
        SourceId::new("lab-control").unwrap(),
        SourceFormat::Standard,
        Arc::from(extra),
    ));
    StaticPolicyCatalog::new(sources).unwrap()
}

fn cache(prepared: &Path) -> CompiledArtifactCacheConfig {
    CompiledArtifactCacheConfig::new(prepared.join("cache")).unwrap()
}

fn compile(prepared: &Path) -> Arc<ContentRules> {
    zephium_blocker::compile_into_cache(&sources().encode(Some(identity())), cache(prepared))
        .expect("compiled lists")
}

fn load(prepared: &Path) -> (Arc<WorkerBlocker>, Arc<ContentRules>) {
    let catalog = PolicyCatalog::deferred_reloadable(identity(), || {
        Err(zephium_blocker::BlockerCompileFailure::SourceUnavailable)
    });
    let worker = WorkerBlocker::start_with_policy_catalog(catalog, cache(prepared)).unwrap();
    let (send, receive) = std::sync::mpsc::sync_channel(1);
    let accepted = worker.compile(
        zephium_core::ids::ProfileId::generate(),
        ContentPolicyGeneration::new(1).unwrap(),
        BlockerConfig { enabled: true },
        Box::new(move |outcome| {
            let _ = send.send(outcome);
        }),
    );
    assert_eq!(accepted, BlockerDispatch::Scheduled);
    match receive.recv_timeout(Duration::from_secs(60)) {
        Ok(BlockerCompileOutcome::Compiled(rules)) => (worker, rules),
        _ => panic!("the prepared policy did not load"),
    }
}

thread_local! {
    static CONTROL: std::cell::Cell<bool> = const {std::cell::Cell::new(false)};
}

fn control_url() -> String {
    let port: u16 = std::env::var("LAB_PORT").unwrap().parse().unwrap();
    format!("http://zlab.localhost:{port}/control")
}

const PROBE: &str = "(()=>{if(document.readyState!=='complete'||window.useful!==1)return null;
const gone=s=>{const e=document.querySelector(s);return e?getComputedStyle(e).display==='none':null};
return {ad:window.ad===1,generic:gone('.ad-slot'),specific:gone('.zlab-specific'),late:gone('.ad-unit'),
scriptlet:window.zlabScriptlet===true,hidden:document.hidden,frames:window.zlabFrames||0,
choice:window.zlabChoice||null}})()";

/// A local page with something for every layer to act on. No public page is
/// opened unless the mode's protection is seen to work on it, and the page
/// believes it is on screen. An extension's rules are compiled after it
/// loads, so its page is asked again until they act.
pub fn control(run: &Run, page: &impl Page, load: impl Fn(&str)) {
    CONTROL.set(true);
    let begun = Instant::now();
    let proof = loop {
        load(&control_url());
        let proof = prove(run, page);
        if run.mode != "lite" || proof["ad"] == false || begun.elapsed().as_secs() >= 120 {
            break proof;
        }
        page.pump(2_000);
    };
    CONTROL.set(false);
    println!("PROOF {proof}");
    println!("READY {}", begun.elapsed().as_millis());
    assert_eq!(proof["hidden"], false, "the page believes it is hidden");
    assert!(
        proof["frames"].as_u64().unwrap() >= 10,
        "no rendering updates"
    );
    assert_eq!(proof["choice"], "reject", "the rejection was not pressed");
    assert_eq!(proof["ad"], run.mode == "off", "network control mismatch");
    if run.mode != "lite" {
        for key in ["generic", "specific", "late", "scriptlet"] {
            assert_eq!(proof[key], run.mode == "on", "{key} control mismatch");
        }
    }
    println!("CONTROL ok");
}

fn prove(run: &Run, page: &impl Page) -> Value {
    let start = Instant::now();
    let mut delivery = Delivery::default();
    // The address is the same on every attempt, so wait for the new document.
    page.pump(500);
    loop {
        page.pump(50);
        if let Some(provider) = run.rules.as_ref().and_then(|r| r.cosmetics()) {
            delivery.update(page, provider.as_ref());
        }
        let value = page.eval(PROBE);
        if value.is_object()
            && start.elapsed().as_secs() >= 2
            && (value["frames"].as_u64().unwrap_or(0) >= 30 || start.elapsed().as_secs() >= 10)
        {
            return value;
        }
        assert!(start.elapsed().as_secs() < 15, "useful script did not load");
    }
}

pub fn checkpoint(line: &str) {
    use std::io::{Read, Write};
    println!("{line}");
    std::io::stdout().flush().unwrap();
    let mut go = [0u8];
    std::io::stdin().read_exact(&mut go).unwrap();
    assert_eq!(go, [1]);
}

/// Domains that belong to the listed sites themselves. A page may move within
/// them, as to a consent page or a country's edition.
const FIRST_PARTY: &[&str] = &[
    "accuweather.com",
    "allrecipes.com",
    "amazon.com",
    "bbc.co.uk",
    "bbc.com",
    "bild.de",
    "bing.com",
    "cnet.com",
    "cnn.com",
    "dailymail.co.uk",
    "dailymail.com",
    "ebay.com",
    "espn.com",
    "fandom.com",
    "forbes.com",
    "foxnews.com",
    "github.com",
    "gmail.com",
    "google.com",
    "google.pl",
    "ign.com",
    "imdb.com",
    "lemonde.fr",
    "marca.com",
    "merriam-webster.com",
    "netflix.com",
    "onet.pl",
    "openstreetmap.org",
    "proton.me",
    "reddit.com",
    "simplyrecipes.com",
    "spiegel.de",
    "spotify.com",
    "stackoverflow.com",
    "theguardian.com",
    "theverge.com",
    "twitch.tv",
    "weather.com",
    "wikipedia.org",
    "wp.pl",
    "yahoo.com",
    "youtube.com",
    // Stand-ins where a listed site offers no plain rejection.
    "apnews.com",
    "independent.co.uk",
    "euronews.com",
    "sky.com",
    "cbsnews.com",
    "usatoday.com",
    "aol.com",
    "msn.com",
];

/// Major ad and consent vendors. Only frames may load these: without them a
/// page shows neither the notice it asks with nor the ads it would sell.
const VENDORS: &[&str] = &[
    "2mdn.net",
    "adnxs.com",
    "adtrafficquality.google",
    "cleankettle.com",
    "adsafeprotected.com",
    "adsrvr.org",
    "amazon-adsystem.com",
    "casalemedia.com",
    "consensu.org",
    "cookielaw.org",
    "criteo.com",
    "criteo.net",
    "didomi.io",
    "doubleclick.net",
    "doubleverify.com",
    "googleadservices.com",
    "googlesyndication.com",
    "googletagmanager.com",
    "googletagservices.com",
    "onetrust.com",
    "openx.net",
    "outbrain.com",
    "piano.io",
    "privacy-center.org",
    "privacy-mgmt.com",
    "pubmatic.com",
    "quantcast.com",
    "rubiconproject.com",
    "taboola.com",
    "usercentrics.eu",
    "teads.tv",
    "teads-xo.com",
    "btloader.com",
    "adsdk.microsoft.com",
    // Where publishers' block-recovery frames are served from.
    "error-report.com",
    "rabbitplant.com",
];

fn within(host: &str, domains: &[&str]) -> bool {
    domains.iter().any(|domain| {
        host.strip_suffix(domain)
            .is_some_and(|rest| rest.is_empty() || rest.ends_with('.'))
    })
}

// Pages stay on the listed sites. Frames can additionally reach the hosts
// reviewed for the native recorder and the vendors above.
pub fn admit(address: &str, parent: Option<&str>, policy: Option<&ContentRules>) -> bool {
    if CONTROL.get() && parent.is_none() && address == control_url() {
        return true;
    }
    if address == "about:blank" || address == "about:srcdoc" {
        return true;
    }
    if address.len() > 32768 {
        return false;
    }
    let Ok(url) = url::Url::parse(address) else {
        return false;
    };
    let Some(host) = url.host_str() else {
        return false;
    };
    if url.scheme() != "https"
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return false;
    }
    let known = within(host, FIRST_PARTY)
        || (parent.is_some() && (within(host, VENDORS) || HOSTS.lines().any(|s| s == host)));
    if !known {
        return false;
    }
    let Some(policy) = policy else { return true };
    let kind = NetworkRequestSourceKind::Document;
    let request = match parent {
        Some(top) => NetworkRequest::top_level_approximation(
            address,
            top,
            "GET",
            NetworkResourceType::Subdocument,
            kind,
        ),
        None => NetworkRequest::exact(address, address, "GET", NetworkResourceType::Document, kind),
    };
    request.is_some_and(|request| {
        [policy.navigation_policy(), policy.runtime_policy()]
            .into_iter()
            .flatten()
            .all(|p| p.decide(&request) != NetworkDecision::Block)
    })
}

pub trait Page {
    fn pump(&self, ms: u64);
    fn eval(&self, expression: &str) -> Value;
    fn url(&self) -> Option<String>;
    fn picture(&self, path: &Path) -> bool;
    /// Whether a rejection button has been pressed on this page.
    fn rejected(&self) -> bool;
}

// A document can be replaced during any evaluation. The style bootstrap
// checks both the exact URL and its document token on every delivery. The
// arguments have the shape the engine's own delivery uses.
#[derive(Default)]
struct Delivery {
    current: Option<(String, String, String)>,
    sequence: u64,
    batches: u32,
}

impl Delivery {
    fn update(&mut self, page: &impl Page, provider: &dyn DocumentStyleProvider) -> Option<()> {
        let url = page.url()?;
        if url.len() > 32768 || !(url.starts_with("https://") || url.starts_with("http://zlab.")) {
            return None;
        }
        let state = page.eval("(()=>{const a=globalThis.__zephium_content_style_v1__;if(!a)return null;return [a.inspect().token,globalThis.__labBatch]})()");
        let token = state[0].as_str()?;
        if token.len() != 32 || !token.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let installed = self
            .current
            .as_ref()
            .filter(|(u, t, _)| *u == url && t == token);
        let (fingerprint, action) = match installed {
            None => {
                let plan = provider.document_plan(&url).ok()?;
                let fingerprint: String = plan
                    .fingerprint()
                    .as_bytes()
                    .iter()
                    .map(|b| format!("{b:02x}"))
                    .collect();
                self.sequence += 1;
                let args = json!([
                    token,
                    url,
                    format!("{:016x}", self.sequence),
                    fingerprint,
                    plan.css.as_ref(),
                    plan.generic_index.as_ref() != "[]",
                    "",
                    plan.actions.as_ref()
                ]);
                let action = format!("((p)=>{{const a=globalThis.__zephium_content_style_v1__;if(!a||!a.subscription(...p))return false;
                    globalThis.__labBatch=null; a.pullGeneric(p[0],p[1],p[3])?.then(b=>globalThis.__labBatch=b);return true;}})({args})");
                (fingerprint, action)
            }
            Some((_, _, fingerprint)) => {
                let Some(batch) = state[1].as_str() else {
                    return Some(());
                };
                if batch.len() > 131072 || self.batches >= 256 {
                    return None;
                }
                let batch: Value = serde_json::from_str(batch).ok()?;
                if batch["token"] != token
                    || batch["url"] != url
                    || batch["subscription"] != *fingerprint
                {
                    return None;
                }
                let serial = batch["serial"].as_u64()?;
                let tokens: Vec<String> = serde_json::from_value(batch["tokens"].clone()).ok()?;
                let selectors = provider.generic_selectors(&url, &tokens).ok()?;
                self.batches += 1;
                let args = json!([token, url, fingerprint, serial, selectors]);
                let action = format!("((p)=>{{const a=globalThis.__zephium_content_style_v1__;if(!a)return false;const ok=a.applyGeneric(...p);
                    globalThis.__labBatch=null; a.pullGeneric(p[0],p[1],p[2])?.then(b=>globalThis.__labBatch=b);return ok;}})({args})");
                (fingerprint.clone(), action)
            }
        };
        if page.eval(&action) != true {
            return None;
        }
        self.current = Some((url, token.to_owned(), fingerprint));
        Some(())
    }
}

struct Visit<'a, P: Page> {
    run: &'a Run,
    page: &'a P,
    delivery: Delivery,
    started: Instant,
    rejected: Option<Instant>,
}

impl<P: Page> Visit<'_, P> {
    fn elapsed(&self) -> u128 {
        self.started.elapsed().as_millis()
    }

    fn step(&mut self) {
        self.page
            .pump(if self.elapsed() < 2_500 { 40 } else { 120 });
        if let Some(provider) = self.run.rules.as_ref().and_then(|r| r.cosmetics()) {
            self.delivery.update(self.page, provider.as_ref());
        }
        if self.rejected.is_none() && self.page.rejected() {
            self.rejected = Some(Instant::now());
        }
    }

    fn until(&mut self, at: u128) {
        while self.elapsed() < at {
            self.step();
        }
    }

    /// Waits for the page to be loaded and quiet, and for what an answered
    /// notice sets off, between `least` and `most` milliseconds.
    fn settle(&mut self, least: u128, most: u128, quiet: u64) {
        while self.elapsed() < most {
            self.step();
            if self.elapsed() < least
                || self
                    .rejected
                    .is_some_and(|t| t.elapsed() < Duration::from_millis(2_000))
            {
                continue;
            }
            let status = self.page.eval("window.__measurePage?.(false)");
            if status["ready"] == 1 && status["quiet"].as_u64().is_some_and(|q| q >= quiet) {
                break;
            }
        }
    }

    fn picture(&self, id: &str, n: u32) -> u32 {
        u32::from(
            self.page
                .picture(&self.run.output.join(format!("{id}-{n}.png"))),
        )
    }
}

pub fn measure(run: &Run, page: &impl Page, id: &str) {
    let watch = id.starts_with("watch-");
    let mut visit = Visit {
        run,
        page,
        delivery: Delivery::default(),
        started: Instant::now(),
        rejected: None,
    };
    let mut pictures = 0;
    if watch {
        for (n, at) in [(1, 5_000), (2, 15_000), (3, 36_000)] {
            visit.until(at);
            pictures += visit.picture(id, n);
        }
    } else {
        visit.settle(4_000, 8_000, 900);
        pictures += visit.picture(id, 1);
        if run.trace.is_some() {
            page.eval("window.__labTrace?.(false)");
        }
        for n in 2..=3 {
            for _ in 0..6 {
                page.eval("(scrollBy(0,innerHeight*.15),1)");
                visit.step();
            }
            let now = visit.elapsed();
            visit.settle(now + 700, now + 1_600, 600);
            pictures += visit.picture(id, n);
        }
    }
    let result = page.eval("window.__measurePage?.(true)");
    // Never pass through page strings, object keys, addresses or console messages.
    let mut row = json!({"pictures":pictures,"styled":visit.delivery.current.is_some(),
        "batches":visit.delivery.batches,"pressed":u8::from(visit.rejected.is_some())});
    let fields = "errors rejected consoleErrors resourceErrors overflow pre mid motion content seek
        resumed seconds idle paint fcp load bytes ads unknownAds opaque resources boxes
        empty hidden scrollWidth height frames images dialogs wall watch consentHost scrolled";
    for field in fields.split_whitespace() {
        row[field] = json!(result[field].as_u64().filter(|n| *n <= 1 << 42));
    }
    if !watch || row["motion"].is_null() {
        row["pre"] = Value::Null;
    }
    if !watch || row["content"].is_null() || row["seconds"].as_u64().unwrap_or(0) < 5 {
        row["mid"] = Value::Null;
    }
    if run.trace.is_some() {
        row["trace"] = trace::sanitize(&page.eval("window.__labTrace?.(true)"));
    }
    checkpoint(&format!("RESULT {id} {row}"));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn public_visits_cannot_escape_the_reviewed_hosts_or_return_to_the_control() {
        for line in SITES.lines() {
            assert!(admit(line.split_once(' ').unwrap().1, None, None));
        }
        assert!(admit("https://www.dailymail.com/", None, None));
        assert!(!admit("https://notcnn.com/", None, None));
        let top = "https://www.bbc.com/news";
        for url in [
            "https://www.bbc.com.example.org/",
            "https://www.bbc.com@unreviewed.example/",
            "https://user@www.bbc.com/",
            "https://www.bbc.com:9999/",
            "http://zlab.localhost:8080/control",
            "http://127.0.0.1:8080/control",
            "file:///etc/hosts",
            "mailto:person@example.org",
        ] {
            assert!(!admit(url, None, None));
            assert!(!admit(url, Some(top), None));
        }
        assert!(admit("https://tpc.googlesyndication.com/", Some(top), None));
        assert!(!admit("https://tpc.googlesyndication.com/", None, None));
    }
}
