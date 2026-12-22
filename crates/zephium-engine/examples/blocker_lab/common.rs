use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use zephium_core::blocker::*;

pub const OBSERVE: &str = include_str!("../../../../scripts/blocker-lab/observe.js");
pub const STYLE: &str = include_str!("../../src/host/content_style.js");
pub const LITE: &str = "ddkjiahejlhfcafbddmgiahcphecmpfh";
const SITES: &str = include_str!("../../../../scripts/blocker-lab/sites.txt");
const HOSTS: &str = include_str!("../../../../scripts/blocker-corpus/hosts-allowed.txt");

pub struct Run {
    pub mode: String,
    pub output: PathBuf,
    pub rules: Option<Arc<ContentRules>>,
}

impl Run {
    pub fn new() -> Self {
        let mode = std::env::var("LAB_MODE").unwrap();
        assert!(matches!(mode.as_str(), "off" | "on" | "lite"));
        let output = PathBuf::from(std::env::var_os("LAB_OUT").unwrap()).join(&mode);
        std::fs::create_dir(&output).unwrap();
        let start = Instant::now();
        let rules = (mode == "on").then(compile);
        if let Some(policy) = &rules {
            assert!(policy.coverage().has_blocking_entries());
            assert!(policy.navigation_policy().is_some());
            assert!(policy.cosmetics().unwrap().scriptlet_program().is_some());
            println!("COMPILE {}", start.elapsed().as_millis());
        }
        Self {
            mode,
            output,
            rules,
        }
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

    pub fn visits(&self) -> impl Iterator<Item = (&'static str, &'static str)> {
        let ids = std::env::var("LAB_CASES").unwrap();
        ids.split(',')
            .map(|id| {
                let pair = SITES
                    .lines()
                    .filter_map(|s| s.split_once(' '))
                    .find(|(name, _)| *name == id)
                    .unwrap();
                assert!(admit(pair.1, None, self.rules.as_deref()));
                pair
            })
            .collect::<Vec<_>>()
            .into_iter()
    }
}

thread_local! {
    static CONTROL: std::cell::Cell<bool> = const {std::cell::Cell::new(false)};
}

fn control_url() -> String {
    let port: u16 = std::env::var("LAB_PORT").unwrap().parse().unwrap();
    format!("http://127.0.0.1:{port}/control")
}

// One useful and one filtered script on a fresh document. A loaded
// extension alone is insufficient proof that its rules are running.
pub fn control(run: &Run, page: &impl Page, load: impl FnOnce(&str)) {
    CONTROL.set(true);
    load(&control_url());
    let start = Instant::now();
    loop {
        page.pump(100);
        let value = page.eval(
            "document.readyState==='complete' && window.useful===1 ? Number(window.ad===1) : null",
        );
        if let Some(ad) = value.as_u64() {
            assert_eq!(ad, u64::from(run.mode == "off"), "network control mismatch");
            break;
        }
        assert!(start.elapsed().as_secs() < 10, "useful script did not load");
    }
    CONTROL.set(false);
    println!("\nCONTROL ok");
}

pub fn checkpoint(line: &str) {
    use std::io::{Read, Write};
    println!("{line}");
    std::io::stdout().flush().unwrap();
    let mut go = [0u8];
    std::io::stdin().read_exact(&mut go).unwrap();
    assert_eq!(go, [1]);
}

// Top-level redirects stay within the corpus or an explicit first-party destination.
// Frames can additionally reach the hosts reviewed for the native recorder.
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
    let known = SITES
        .lines()
        .filter_map(|s| s.split_once("https://"))
        .any(|(_, s)| s.split('/').next() == Some(host))
        || matches!(
            host,
            "consent.google.com"
                | "consent.youtube.com"
                | "accounts.google.com"
                | "mail.google.com"
                | "workspace.google.com"
                | "open.spotify.com"
                | "www.accuweather.com"
                | "consent.yahoo.com"
                | "www.google.pl"
                | "weather.com"
        )
        || (parent.is_some() && HOSTS.lines().any(|s| s == host));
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
}

// A document can be replaced during any evaluation. The style bootstrap
// checks both the exact URL and its document token on every delivery.
#[derive(Default)]
struct Delivery {
    current: Option<(String, String)>,
    batches: u32,
}

impl Delivery {
    fn update(&mut self, page: &impl Page, provider: &dyn DocumentStyleProvider) -> Option<()> {
        let url = page.url()?;
        if url.len() > 32768 || !url.starts_with("https://") {
            return None;
        }
        let state = page.eval("(()=>{const a=globalThis.__zephium_content_style_v1__;if(!a)return null;return [a.inspect().token,globalThis.__labBatch]})()");
        let token = state[0].as_str()?;
        if token.len() != 32 || !token.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let key = (url, token.to_owned());
        let installed = self.current.as_ref() == Some(&key);
        let args = json!([token, key.0, 1, "lab"]);
        let action = if !installed {
            let plan = provider.document_plan(&key.0).ok()?;
            let css = json!(plan.css.as_ref());
            let generic = plan.generic_index.as_ref() != "[]";
            format!("a.subscription(...p,{css},{generic},'')")
        } else {
            let Some(batch) = state[1].as_str() else {
                return Some(());
            };
            if batch.len() > 131072 || self.batches >= 256 {
                return None;
            }
            let batch: Value = serde_json::from_str(batch).ok()?;
            if batch["token"] != token || batch["url"] != key.0 || batch["subscription"] != "lab" {
                return None;
            }
            let serial = batch["serial"].as_u64()?;
            let tokens: Vec<String> = serde_json::from_value(batch["tokens"].clone()).ok()?;
            let selectors = json!(provider.generic_selectors(&key.0, &tokens).ok()?);
            self.batches += 1;
            format!("a.applyGeneric(p[0],p[1],p[3],{serial},{selectors})")
        };
        let script = format!("((p)=>{{const a=globalThis.__zephium_content_style_v1__;if(!a||!{action})return false;
            globalThis.__labBatch=null; a.pullGeneric(p[0],p[1],p[3])?.then(b=>globalThis.__labBatch=b);return true;}})({args})");
        if page.eval(&script) != true {
            return None;
        }
        self.current = Some(key);
        Some(())
    }
}

pub fn measure(run: &Run, page: &impl Page, id: &str) {
    let watch = id.starts_with("watch-");
    let start = Instant::now();
    let mut delivery = Delivery::default();
    let mut styled = false;
    let mut ready_at = None;
    let mut first = false;
    let mut attempted = false;
    let mut second = false;
    while start.elapsed() < Duration::from_secs(if watch { 40 } else { 10 }) {
        page.pump(150);
        if let Some(provider) = run.rules.as_ref().and_then(|r| r.cosmetics()) {
            styled = delivery.update(page, provider.as_ref()).is_some();
        }
        let status = page.eval("window.__measurePage?.(false)");
        if status["ready"] == 1 {
            ready_at.get_or_insert_with(Instant::now);
        }
        if !attempted
            && ((ready_at.is_some() && start.elapsed().as_millis() >= 2250)
                || start.elapsed().as_secs() >= 6)
        {
            attempted = true;
            first = page.picture(&run.output.join(format!("{id}.png")));
            if !watch {
                page.eval("scrollBy(0,innerHeight*.85)");
            }
            ready_at = Some(Instant::now());
        }
        if attempted
            && !watch
            && ready_at.is_some_and(|t| t.elapsed().as_millis() >= 1250)
            && (!status["idle"].is_null() || start.elapsed().as_secs() >= 7)
        {
            break;
        }
    }
    let result = page.eval("window.__measurePage?.(true)");
    if attempted {
        second = page.picture(&run.output.join(format!("{id}-end.png")));
    }
    // Never pass through page strings, object keys, addresses or console messages.
    let mut row = json!({"first":first,"second":second,"styled":styled,"batches":delivery.batches});
    let fields = "errors rejected consoleErrors resourceErrors overflow pre mid motion content seek
        resumed seconds idle paint fcp load status bytes ads unknownAds opaque resources boxes
        empty hidden scrollWidth height frames images dialogs wall watch consentHost";
    for field in fields.split_whitespace() {
        row[field] = json!(result[field].as_u64().filter(|n| *n <= 1 << 42));
    }
    if !watch || row["motion"].is_null() {
        row["pre"] = Value::Null;
    }
    if !watch || row["content"].is_null() || row["seconds"].as_u64().unwrap_or(0) < 5 {
        row["mid"] = Value::Null;
    }
    checkpoint(&format!("RESULT {id} {row}"));
}

fn compile() -> Arc<ContentRules> {
    use sha2::{Digest, Sha256};
    use std::io::Read;
    use zephium_blocker::{PolicySource, SourceFormat, SourceId, StaticPolicyCatalog};
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/blocker-seed/v1");
    let catalog: Value = serde_json::from_str(include_str!(
        "../../../../assets/blocker-seed/v1/catalog.json"
    ))
    .unwrap();
    let entries = catalog["sources"].as_array().unwrap();
    assert_eq!(entries.len(), 9);
    let sources = entries
        .iter()
        .map(|source| {
            let id = SourceId::new(source["id"].as_str().unwrap()).unwrap();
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
            let trusted = zephium_blocker::official_source_trusts_scriptlets(&id);
            let source = PolicySource::new(id, SourceFormat::Standard, Arc::from(text));
            if trusted {
                source.trusting_scriptlets()
            } else {
                source
            }
        })
        .collect();
    let (record, rules) =
        zephium_blocker::PolicyCatalog::eager(StaticPolicyCatalog::new(sources).unwrap())
            .compiled_record()
            .unwrap();
    println!("RECORD {}", record.len());
    rules
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn public_visits_cannot_escape_the_reviewed_hosts_or_return_to_the_control() {
        for line in SITES.lines() {
            assert!(admit(line.split_once(' ').unwrap().1, None, None));
        }
        let top = "https://www.bbc.com/news";
        for url in [
            "https://www.bbc.com.example.org/",
            "https://www.bbc.com@unreviewed.example/",
            "https://user@www.bbc.com/",
            "https://www.bbc.com:9999/",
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
