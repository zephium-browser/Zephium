//! Review freezes the package. Confirmation is bound to the exact registry,
//! source and prepared bytes, including when replacing an installation.
mod packages;
use super::*;
use crate::owner::{Owner, Result, STALE};
use std::sync::{Arc, OnceLock, Weak};
use zephium_core::ports::engine::{Engine, NativeDispatch, Partition};
use zephium_engine::WebviewEngine;
#[cfg(target_os = "macos")]
pub use zephium_engine::{extension_appearance, extension_window};
use zephium_webext::{limits, package, permissions};

#[derive(Clone)]
pub enum ExtensionAsk {
    List,
    ReviewFile(PathBuf),
    ReviewListing(String),
    ReviewUpdate(ExtensionInstallId),
    Confirm(ExtensionInstallId),
    Cancel(ExtensionInstallId),
    Enable(ExtensionInstallId, bool),
    Pin(ExtensionInstallId, bool),
    Access(ExtensionInstallId, SiteAccess),
    Retry(ExtensionInstallId),
    Uninstall(ExtensionInstallId),
    /// Whether it started, as the engine found.
    Settled(ExtensionInstallId, Option<String>),
    /// A newer signed package, fetched in the background.
    Update(ExtensionInstallId, Arc<tempfile::TempPath>),
}
pub use super::Access as SiteAccess;
pub struct Extension {
    pub id: String,
    pub install: ExtensionInstallId,
    pub name: String,
    pub version: String,
    pub enabled: bool,
    pub pinned: bool,
    /// The address of its options page.
    pub options: Option<String>,
    pub access: SiteAccess,
    pub hosts: Vec<String>,
    pub permissions: Vec<String>,
    /// The newer version that waits because it asks for more.
    pub held: Option<String>,
    /// What it may see and do, in plain words.
    pub warnings: Vec<String>,
    /// What it wants and does not get here.
    pub limitations: Vec<String>,
    /// Keys that work, and what each does.
    pub shortcuts: Vec<(String, String)>,
    pub icon: Option<PathBuf>,
    pub description: String,
    /// Added from a file rather than the store.
    pub sideloaded: bool,
    /// The engine said it started.
    pub running: bool,
    /// Why it did not start.
    pub failure: Option<String>,
}
#[derive(Clone)]
pub struct Review {
    pub ticket: ExtensionInstallId,
    pub name: String,
    pub version: String,
    pub signed: bool,
    pub replaces: bool,
    pub warnings: Vec<String>,
    /// Of the warnings, those the installed version did not have.
    pub added: Vec<String>,
    pub limitations: Vec<String>,
    pub hosts: Vec<String>,
    pub permissions: Vec<String>,
    pub id: String,
    pub icon: Option<PathBuf>,
}
#[derive(Default)]
pub struct Extensions {
    pub installed: Vec<Extension>,
    pub review: Option<Review>,
    /// Native dispatch is not confirmation that the extension started.
    pub dispatched: bool,
    pub dispatch_error: Option<&'static str>,
}
pub type ExtensionOwner = Owner<ExtensionAsk, Extensions>;
struct Pending {
    view: Review,
    stage: tempfile::TempDir,
    baseline: String,
    entry: Entry,
    original: PathBuf,
}
const READ: &str = "Couldn’t read the extension library.";
const SAVE: &str = "Couldn’t save the extension change.";
const BAD: &str = "This extension package couldn’t be verified.";
const START: &str = "Couldn’t apply the extension change. Check the list and retry.";
pub(super) fn registry(ext: &WebExtensions, id: ProfileId) -> Result<(Registry, String)> {
    use std::io::Read;
    let path = ext.registry_path(id);
    let mut bytes = Vec::new();
    match std::fs::File::open(&path) {
        Ok(f) if f.metadata().is_ok_and(|m| m.is_file()) => {
            f.take((8 << 20) + 1)
                .read_to_end(&mut bytes)
                .map_err(|_| READ)?;
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Ok((Registry::default(), String::new()))
        }
        _ => return Err(READ),
    }
    if bytes.len() > 8 << 20 {
        return Err(READ);
    }
    let registry: Registry = serde_json::from_slice(&bytes).map_err(|_| READ)?;
    let mut identities = std::collections::HashSet::new();
    let mut installs = std::collections::HashSet::new();
    if registry.extensions.len() > zephium_core::extensions::MAX_EXTENSION_INSTALLS_PER_PROFILE
        || registry.extensions.iter().any(|e| {
            !identities.insert(&e.id)
                || !installs.insert(&e.install)
                || e.package.is_empty()
                || e.version.is_empty()
                || ExtensionId::parse(&e.id).is_none()
                || ExtensionInstallId::parse(&e.install).is_none()
                || [&e.source, &e.package, &e.version].iter().any(|s| {
                    s.len() > 128
                        || s.starts_with('.')
                        || !s
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
                })
        })
    {
        return Err(READ);
    }
    Ok((registry, package::bytes_digest(&bytes)))
}
pub(crate) fn new(
    root: &Path,
    partition: Partition,
    engine: Arc<OnceLock<Weak<WebviewEngine>>>,
) -> ExtensionOwner {
    use ExtensionAsk::*;
    let profile = partition.profile();
    let ext = WebExtensions::new(root);
    let mut pending: Option<Pending> = None;
    let mut failures = std::collections::HashMap::<ExtensionInstallId, String>::new();
    let mut running = std::collections::HashSet::<ExtensionInstallId>::new();
    let mut facts = std::collections::HashMap::<String, Facts>::new();
    Owner::new(Extensions::default(), move |ask, _| {
        if matches!(ask, List) && engine.get().and_then(Weak::upgrade).is_none() {
            return Ok(Extensions::default());
        }
        if !zephium_engine::store_allows_extensions(partition) {
            return match ask {
                List => Ok(Extensions::default()),
                _ => Err("Extensions are unavailable in private pages."),
            };
        }
        let (mut current, baseline) = registry(&ext, profile)?;
        if pending.as_ref().is_some_and(|p| p.baseline != baseline) {
            pending = None;
        }
        let rows = &mut current.extensions;
        let mut dispatch = None;
        let mut changed = false;
        let mut publish = None;
        let mut updating = None;
        match ask {
            List => {}
            Settled(install, failure) => {
                match failure.filter(|_| rows.iter().any(|r| r.install == install.to_string())) {
                    Some(why) => {
                        running.remove(&install);
                        failures.insert(install, why.chars().take(300).collect());
                    }
                    None => {
                        running.insert(install);
                        failures.remove(&install);
                    }
                }
            }
            // The person is reading a review of this library; the next check
            // brings the update again.
            Update(..) if pending.is_some() => {}
            Update(install, file) => {
                if let Some(old) = rows
                    .iter()
                    .position(|r| r.install == install.to_string() && !r.sideloaded)
                    && let Some(id) = ExtensionId::parse(&rows[old].id)
                {
                    match stage(&ext, &file, rows, baseline.clone(), Some(&id)) {
                        Ok(p)
                            if zephium_webext::store::compare_versions(
                                &p.entry.version,
                                &rows[old].version,
                            )
                            .is_le() => {}
                        Ok(p) if asks_for_more(&rows[old], &p.entry) => {
                            changed = rows[old].held_update.as_ref() != Some(&p.entry.version);
                            rows[old].held_update = Some(p.entry.version.clone());
                        }
                        Ok(p) => {
                            publish = Some(keep(&ext, &p)?);
                            rows[old] = p.entry.clone();
                            if p.entry.enabled {
                                dispatch = Some((p.entry.clone(), false));
                            }
                            changed = true;
                            // Its files move to the library below.
                            updating = Some(p);
                        }
                        Err(why) => eprintln!("extensions: could not update {id}: {why}"),
                    }
                }
            }
            ReviewFile(path) => pending = Some(stage(&ext, &path, rows, baseline.clone(), None)?),
            ReviewListing(url) => {
                let id = (url.len() <= 8192)
                    .then(|| zephium_webext::store::listing_id(&url))
                    .flatten()
                    .ok_or("Choose an extension listing.")?;
                pending = Some(offered(&ext, &id, rows, baseline.clone())?);
            }
            ReviewUpdate(install) => {
                let old = rows
                    .iter()
                    .find(|r| r.install == install.to_string())
                    .ok_or(STALE)?;
                if old.sideloaded {
                    return Err("Choose an updated file from this extension’s publisher.");
                }
                let id = ExtensionId::parse(&old.id).ok_or(READ)?;
                pending = Some(offered(&ext, &id, rows, baseline.clone())?);
            }
            Cancel(ticket) => {
                if !pending.as_ref().is_some_and(|p| p.view.ticket == ticket) {
                    return Err(STALE);
                }
                pending = None;
            }
            Confirm(ticket) => {
                let p = pending
                    .as_ref()
                    .filter(|p| p.view.ticket == ticket && p.baseline == baseline)
                    .ok_or(STALE)?;
                publish = Some(keep(&ext, p)?);
                rows.retain(|e| e.id != p.entry.id);
                rows.push(p.entry.clone());
                dispatch = Some((p.entry.clone(), false));
                changed = true;
            }
            Enable(id, _) | Pin(id, _) | Access(id, _) | Retry(id) | Uninstall(id) => {
                let i = rows
                    .iter()
                    .position(|r| r.install == id.to_string())
                    .ok_or(STALE)?;
                let row = &mut rows[i];
                match ask {
                    Pin(_, pinned) => {
                        row.pinned = pinned;
                        changed = true
                    }
                    Uninstall(_) => {
                        dispatch = Some((rows.remove(i), true));
                        changed = true
                    }
                    Enable(..) | Retry(_) | Access(..) => {
                        match ask {
                            Enable(_, enabled) => row.enabled = enabled,
                            Retry(_) if !row.enabled => return Err("Enable the extension first."),
                            Access(_, access) => {
                                if let SiteAccess::Sites { sites } = &access
                                    && (sites.len() > 128
                                        || sites.iter().any(|site| {
                                            !zephium_core::browsing_data::is_site_name(site)
                                                || !requested(&row.hosts, site)
                                        }))
                                {
                                    return Err("Choose only sites this extension requested.");
                                }
                                row.access = access;
                            }
                            _ => {}
                        }
                        if row.enabled {
                            let revision = compat_revision(&row.access);
                            ext.rebuild(profile, row, &revision).map_err(|_| BAD)?;
                        }
                        dispatch = Some((row.clone(), false));
                        changed = true;
                    }
                    _ => {}
                }
            }
        }
        let native = if dispatch.is_some() {
            Some(
                engine
                    .get()
                    .and_then(Weak::upgrade)
                    .ok_or("Finish opening this profile first.")?,
            )
        } else {
            None
        };
        let _guard = PUBLICATION.lock().map_err(|_| SAVE)?;
        if registry(&ext, profile)?.1 != baseline {
            return Err(STALE);
        }
        if let Some((from, to)) = publish {
            package::publish_directory(&from, &to).map_err(|_| SAVE)?;
            pending = None;
        }
        #[cfg(any(windows, test))]
        if let Some((row, false)) = &dispatch
            && row.enabled
        {
            ext.check_package_path(row)?;
        }
        if changed {
            let _guard = zephium_core::extensions::REGISTRY_IO
                .lock()
                .map_err(|_| SAVE)?;
            if registry(&ext, profile)?.1 != baseline {
                return Err(STALE);
            }
            ext.save_unlocked(profile, &current).map_err(|_| SAVE)?;
        }
        drop(updating);
        if changed {
            pending = None;
        }
        let mut dispatched = false;
        let mut dispatch_error = None;
        if let (Some((row, remove)), Some(engine)) = (dispatch, native) {
            let id = ExtensionInstallId::parse(&row.install).ok_or(READ)?;
            running.remove(&id);
            failures.remove(&id);
            let status = if remove {
                engine.remove_web_extension(profile, ext.load(&row, id, false))
            } else if row.enabled {
                engine.load_web_extension(profile, ext.load(&row, id, true))
            } else {
                engine.unload_web_extension(profile, id)
            };
            dispatched = status == NativeDispatch::Scheduled;
            if !dispatched {
                dispatch_error = Some(START);
            }
        }
        facts.retain(|package, _| current.extensions.iter().any(|e| e.package == *package));
        let installed = current
            .extensions
            .into_iter()
            .map(|e| {
                let facts = facts
                    .entry(e.package.clone())
                    .or_insert_with(|| Facts::read(&ext.packages(&e.id).join(&e.package), &e));
                let install = ExtensionInstallId::parse(&e.install).ok_or(READ)?;
                Ok(Extension {
                    options: facts.options.clone(),
                    id: e.id,
                    install,
                    name: e.name,
                    version: e.version,
                    enabled: e.enabled,
                    pinned: e.pinned,
                    access: e.access,
                    warnings: permissions::access_warnings(&e.reviewed_permissions, &e.hosts),
                    limitations: facts.limitations.clone(),
                    shortcuts: facts.shortcuts.clone(),
                    icon: facts.icon.clone(),
                    description: e.description,
                    sideloaded: e.sideloaded,
                    running: e.enabled && running.contains(&install),
                    failure: failures.get(&install).cloned(),
                    hosts: e.hosts,
                    permissions: e.reviewed_permissions,
                    held: e.held_update,
                })
            })
            .collect::<Result<_>>()?;
        Ok(Extensions {
            installed,
            review: pending.as_ref().map(|p| p.view.clone()),
            dispatched,
            dispatch_error,
        })
    })
}
/// What the list shows of a package, read once for each version.
struct Facts {
    options: Option<String>,
    limitations: Vec<String>,
    shortcuts: Vec<(String, String)>,
    icon: Option<PathBuf>,
}
const PLATFORM: limits::Platform = if cfg!(windows) {
    limits::Platform::Windows
} else {
    limits::Platform::Macos
};
impl Facts {
    fn read(dir: &Path, entry: &Entry) -> Self {
        let manifest = Manifest::load(dir).ok();
        Self {
            options: manifest
                .as_ref()
                .and_then(Manifest::options_page)
                .and_then(|page| own_page(&entry.id, &page)),
            limitations: manifest
                .as_ref()
                .map(|m| limits::limitations(m, &entry.reviewed_permissions, PLATFORM))
                .unwrap_or_default(),
            // WebView2 hears none of them.
            shortcuts: manifest
                .as_ref()
                .filter(|_| cfg!(target_os = "macos"))
                .map(|m| {
                    let named = |(what, keys): (Option<String>, String)| {
                        (what.unwrap_or_else(|| "Its button".into()), keys)
                    };
                    m.mac_shortcuts().into_iter().map(named).collect()
                })
                .unwrap_or_default(),
            icon: manifest.and_then(|m| icon(dir, &m)),
        }
    }
}
fn own_page(id: &str, page: &str) -> Option<String> {
    let url = url::Url::parse(&format!("chrome-extension://{id}/")).ok()?;
    let url = url.join(page).ok()?;
    (zephium_core::navigation::extension_document_id(&url) == Some(id)).then(|| url.into())
}
/// The package's own picture, large enough for a list on a dense screen.
fn icon(dir: &Path, manifest: &Manifest) -> Option<PathBuf> {
    const MOST: u64 = 1 << 20;
    let root = dir.canonicalize().ok()?;
    let icons = Some(manifest.icons())
        .filter(|i| !i.is_empty())
        .or_else(|| Some(manifest.action()?.default_icon))?;
    let path = icons.best(96)?.trim_start_matches('/');
    let path = root.join(path).canonicalize().ok()?;
    let fits = std::fs::metadata(&path).is_ok_and(|m| m.is_file() && m.len() <= MOST);
    let known = path.extension().is_some_and(|e| {
        ["png", "webp", "jpg", "jpeg", "gif"]
            .iter()
            .any(|k| e.eq_ignore_ascii_case(k))
    });
    (path.starts_with(&root) && fits && known).then_some(path)
}
/// Whether an update wants anything the person did not agree to.
fn asks_for_more(old: &Entry, new: &Entry) -> bool {
    old.reviewed_permissions.is_empty() && !new.reviewed_permissions.is_empty()
        || new
            .reviewed_permissions
            .iter()
            .any(|p| !old.reviewed_permissions.contains(p))
        || new.hosts.iter().any(|h| !old.hosts.contains(h))
        || !old.publisher_verified
}
/// Checks the reviewed files once more and keeps the original beside them.
fn keep(ext: &WebExtensions, p: &Pending) -> Result<(PathBuf, PathBuf)> {
    let dir = p.stage.path().join("package");
    if package::tree_digest(&dir).map_err(|_| BAD)? != p.entry.prepared_digest {
        return Err(BAD);
    }
    let packages = ext.packages(&p.entry.id);
    std::fs::create_dir_all(&packages).map_err(|_| SAVE)?;
    let original = if p.original.is_dir() {
        Original::Folder(p.original.clone())
    } else {
        let bytes = read_package(&p.original).map_err(|_| BAD)?;
        if p.view.signed {
            Original::Crx(bytes)
        } else {
            Original::Zip(bytes)
        }
    };
    keep_original(&packages, &p.entry.source, &original).map_err(|_| BAD)?;
    Ok((dir, packages.join(&p.entry.package)))
}
/// Keeps store extensions current. The first look waits, so opening the
/// browser stays free of it.
pub(crate) fn keep_current(
    root: &Path,
    profile: ProfileId,
    owner: &ExtensionOwner,
) -> tokio::task::JoinHandle<()> {
    const FIRST: std::time::Duration = std::time::Duration::from_secs(5 * 60);
    const EVERY: std::time::Duration = std::time::Duration::from_secs(5 * 60 * 60);
    let ext = WebExtensions::new(root);
    let line = owner.line();
    let mut feed = owner.feed();
    tokio::spawn(async move {
        tokio::time::sleep(FIRST).await;
        while feed
            .wait_for(|state| !state.value.installed.is_empty())
            .await
            .is_ok()
        {
            check(&ext, profile, &line).await;
            tokio::time::sleep(EVERY).await;
        }
    })
}
async fn check(ext: &WebExtensions, profile: ProfileId, line: &crate::owner::Line<ExtensionAsk>) {
    let Ok(transport) = packages::ExtensionPackages::new(zephium_webext::store::CHROME_VERSION)
    else {
        return;
    };
    for entry in ext.registry(profile).extensions {
        let Some(install) = ExtensionInstallId::parse(&entry.install).filter(|_| !entry.sideloaded)
        else {
            continue;
        };
        let known = entry.held_update.as_deref().unwrap_or(&entry.version);
        let bytes = match transport
            .fetch(&entry.id, Some(known), crx::MAX_CRX_SIZE)
            .await
        {
            Ok(Some(bytes)) => bytes,
            Ok(None) => continue,
            Err(why) => {
                eprintln!(
                    "extensions: could not ask for an update of {}: {why:?}",
                    entry.id
                );
                continue;
            }
        };
        let staging = ext.root.join("staging");
        let file = tokio::task::spawn_blocking(move || {
            std::fs::create_dir_all(&staging).ok()?;
            let mut file = tempfile::NamedTempFile::new_in(&staging).ok()?;
            std::io::Write::write_all(&mut file, &bytes).ok()?;
            Some(Arc::new(file.into_temp_path()))
        });
        let Ok(Some(file)) = file.await else { continue };
        match line.ask(ExtensionAsk::Update(install, file)) {
            Ok(done) => drop(done.await),
            Err(crate::owner::CLOSED) => return,
            Err(_) => {}
        }
    }
}
/// Whether it does what Zephium does itself.
pub fn blocks_ads(id: &str, name: &str) -> bool {
    const KNOWN: [&str; 7] = [
        "gighmmpiobklfepjocnamgkkbiglidom",
        "cfhdojbkjhnklbpkdaibdccddilifddb",
        "ddkjiahejlhfcafbddmgiahcphecmpfh",
        "cjpalhdlnbpafiamejdnhcphjbkeiagm",
        "bgnkhhnnamicmpeenaelnjfhikgbkllg",
        "mlomiejdfkolichcflejclcbmpeaniij",
        "pkehgijcmpdhfbdbbnkijodmdjhbjlgp",
    ];
    let name = name.to_lowercase();
    let named = ["adblock", "ad block", "ad-block"];
    KNOWN.contains(&id) || named.iter().any(|word| name.contains(word))
}
/// The extension whose page in the store this address is.
pub fn listing(url: &str) -> Option<String> {
    zephium_webext::store::listing_id(url).map(|id| id.as_str().to_owned())
}
pub fn requested(hosts: &[String], site: &str) -> bool {
    if !zephium_core::browsing_data::is_site_name(site) {
        return false;
    }
    hosts.iter().any(|pattern| {
        if pattern == "<all_urls>" {
            return true;
        }
        let Some((scheme, rest)) = pattern.split_once("://") else {
            return false;
        };
        let Some((host, _)) = rest.split_once('/') else {
            return false;
        };
        matches!(scheme, "*" | "http" | "https")
            && (host == "*"
                || host == site
                || host.strip_prefix("*.").is_some_and(|suffix| {
                    site == suffix
                        || site
                            .strip_suffix(suffix)
                            .is_some_and(|prefix| prefix.ends_with('.'))
                }))
    })
}
fn offered(
    ext: &WebExtensions,
    id: &ExtensionId,
    rows: &[Entry],
    baseline: String,
) -> Result<Pending> {
    let version = rows
        .iter()
        .find(|e| e.id == id.as_str())
        .map(|e| e.version.as_str());
    let transport = packages::ExtensionPackages::new(zephium_webext::store::CHROME_VERSION)
        .map_err(|_| "Extension downloads aren’t available.")?;
    let bytes = tokio::runtime::Handle::current()
        .block_on(transport.fetch(id.as_str(), version, crx::MAX_CRX_SIZE))
        .map_err(|_| "Couldn’t download the signed extension.")?
        .ok_or(if version.is_some() {
            "This is the newest version."
        } else {
            "The store doesn’t offer this extension here."
        })?;
    let staging = ext.root.join("staging");
    std::fs::create_dir_all(&staging).map_err(|_| SAVE)?;
    let file = tempfile::NamedTempFile::new_in(&staging).map_err(|_| SAVE)?;
    std::io::Write::write_all(&mut file.as_file(), &bytes).map_err(|_| SAVE)?;
    drop(bytes);
    stage(ext, file.path(), rows, baseline, Some(id))
}
fn stage(
    ext: &WebExtensions,
    path: &Path,
    rows: &[Entry],
    baseline: String,
    expected: Option<&ExtensionId>,
) -> Result<Pending> {
    let path = path.canonicalize().map_err(|_| BAD)?;
    let staging = ext.root.join("staging");
    std::fs::create_dir_all(&staging).map_err(|_| SAVE)?;
    let stage = tempfile::tempdir_in(staging).map_err(|_| SAVE)?;
    let dir = stage.path().join("package");
    let limits = archive::Limits::default();
    let (signed, original) = if path.is_dir() {
        archive::copy_dir(&path, &dir, &limits).map_err(|_| BAD)?;
        let frozen = stage.path().join("original");
        archive::copy_dir(&dir, &frozen, &limits).map_err(|_| BAD)?;
        (None, Original::Folder(frozen))
    } else if path.is_file() {
        let bytes = read_package(&path).map_err(|_| BAD)?;
        if bytes.starts_with(b"Cr24") {
            let crx = crx::verify(&bytes, expected).map_err(|_| BAD)?;
            archive::extract(crx.zip, &dir, &limits).map_err(|_| BAD)?;
            platform::record_signed_key(&dir, crx.public_key).map_err(|_| BAD)?;
            (Some(crx.id.clone()), Original::Crx(bytes))
        } else {
            archive::extract(&bytes, &dir, &limits).map_err(|_| BAD)?;
            (None, Original::Zip(bytes))
        }
    } else {
        return Err(BAD);
    };
    if expected.is_some() && signed.is_none() {
        return Err(BAD);
    }
    let manifest = Manifest::load(&dir).map_err(|_| BAD)?;
    let publisher_verified = signed.is_some();
    let id = if let Some(id) = signed {
        id
    } else {
        use base64::Engine as _;
        if let Some(key) = manifest.raw().get("key").and_then(|k| k.as_str()) {
            ExtensionId::from_public_key(
                &base64::engine::general_purpose::STANDARD
                    .decode(key.trim())
                    .map_err(|_| BAD)?,
            )
        } else if cfg!(windows) {
            return Err("Choose a signed package or one with a manifest key.");
        } else {
            ExtensionId::from_source_path(&path.to_string_lossy())
        }
    };
    let old = rows.iter().find(|e| e.id == id.as_str());
    if let Some(old) = old {
        if !publisher_verified && (!old.sideloaded || old.publisher_verified) {
            return Err("An unsigned file can’t replace a signed extension.");
        }
    } else if rows.len() >= zephium_core::extensions::MAX_EXTENSION_INSTALLS_PER_PROFILE {
        return Err("Remove another extension first.");
    }
    let name = manifest.name().ok_or(BAD)?;
    let version = manifest.version().ok_or(BAD)?.to_owned();
    if let Some(old) = old
        && zephium_webext::store::compare_versions(&version, &old.version).is_lt()
    {
        return Err("Choose a version at least as new as the installed extension.");
    }
    let reviewed_permissions = manifest.permissions();
    let mut hosts = manifest.host_permissions();
    for script in manifest.content_scripts() {
        hosts.extend(script.matches)
    }
    hosts.sort();
    hosts.dedup();
    let warnings = permissions::warnings(&manifest);
    let before = old
        .map(|e| permissions::access_warnings(&e.reviewed_permissions, &e.hosts))
        .unwrap_or_default();
    let view = Review {
        added: warnings
            .iter()
            .filter(|w| old.is_some() && !before.contains(w))
            .cloned()
            .collect(),
        id: id.to_string(),
        icon: icon(&dir, &manifest),
        ticket: ExtensionInstallId::generate(),
        name: name.clone(),
        version: version.clone(),
        signed: publisher_verified,
        replaces: old.is_some(),
        warnings,
        limitations: limits::limitations(&manifest, &reviewed_permissions, PLATFORM),
        hosts: hosts.clone(),
        permissions: reviewed_permissions.clone(),
    };
    let mut access = old.map(|e| e.access.clone()).unwrap_or_default();
    if let SiteAccess::Sites { sites } = &mut access {
        sites.retain(|site| requested(&hosts, site));
    }
    let source = original_identity(&original).map_err(|_| BAD)?;
    let original = match original {
        Original::Folder(path) => path,
        Original::Zip(bytes) | Original::Crx(bytes) => {
            let path = stage.path().join("archive");
            let mut file = std::fs::File::create_new(&path).map_err(|_| SAVE)?;
            std::io::Write::write_all(&mut file, &bytes).map_err(|_| SAVE)?;
            path
        }
    };
    let mut permissions = reviewed_permissions.clone();
    permissions.extend(
        prepare_package(&dir, &access)
            .map_err(|_| BAD)?
            .added_permissions,
    );
    let prepared_digest = package::tree_digest(&dir).map_err(|_| BAD)?;
    let compat = compat_revision(&access);
    let entry = Entry {
        install: old
            .map(|e| e.install.clone())
            .unwrap_or_else(|| ExtensionInstallId::generate().to_string()),
        id: id.to_string(),
        name,
        version,
        description: manifest.description().unwrap_or_default(),
        enabled: old.is_none_or(|e| e.enabled),
        package: package::publication_identity(&source, &compat, &prepared_digest),
        source,
        prepared_digest,
        compat,
        started: String::new(),
        permissions,
        reviewed_permissions,
        publisher_verified,
        // The same publisher keeps what the person allowed it.
        native_messaging_granted: publisher_verified
            && old.is_some_and(|e| e.publisher_verified && e.native_messaging_granted),
        hosts,
        icon: None,
        held_update: None,
        access,
        sideloaded: expected.is_none(),
        pinned: old.is_some_and(|e| e.pinned),
        has_options: Some(manifest.options_page().is_some()),
    };
    Ok(Pending {
        view,
        stage,
        baseline,
        entry,
        original,
    })
}

#[tokio::test]
async fn private_windows_never_get_the_services_extension_runtime() {
    use ExtensionAsk::{List, ReviewFile};
    let root = tempfile::tempdir().unwrap();
    let fixture =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../zephium-webext-windows/fixtures/popup");
    let owner = new(
        root.path(),
        Partition::Ephemeral(ProfileId::generate()),
        Arc::default(),
    );
    owner.ask(List).unwrap().await.unwrap().unwrap();
    assert!(owner.latest().value.installed.is_empty());
    assert_eq!(
        owner.ask(ReviewFile(fixture)).unwrap().await.unwrap(),
        Err("Extensions are unavailable in private pages.")
    );
    assert!(owner.latest().value.review.is_none());
    assert!(root.path().read_dir().unwrap().next().is_none());
    assert!(owner.drain().await);
}

#[cfg(test)]
#[tokio::test]
async fn confirmation_requires_the_reviewed_ticket_and_unchanged_files() {
    let root = tempfile::tempdir().unwrap();
    let source = tempfile::tempdir().unwrap();
    std::fs::write(
        source.path().join("manifest.json"),
        r#"{"manifest_version":3,"name":"Fixture","version":"1.0","key":"AQIDBA=="}"#,
    )
    .unwrap();
    let profile = ProfileId::generate();
    let owner = new(root.path(), Partition::Persistent(profile), Arc::default());
    owner
        .ask(ExtensionAsk::ReviewFile(source.path().to_owned()))
        .unwrap()
        .await
        .unwrap()
        .unwrap();
    let ticket = owner.latest().value.review.as_ref().unwrap().ticket;
    assert_eq!(
        owner
            .ask(ExtensionAsk::Confirm(ExtensionInstallId::generate()))
            .unwrap()
            .await
            .unwrap(),
        Err(STALE)
    );
    let ext = WebExtensions::new(root.path());
    let stage = std::fs::read_dir(ext.root.join("staging"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    std::fs::write(stage.join("package/manifest.json"), b"{}").unwrap();
    assert_eq!(
        owner
            .ask(ExtensionAsk::Confirm(ticket))
            .unwrap()
            .await
            .unwrap(),
        Err(BAD)
    );
    assert!(!ext.registry_path(profile).exists());
    assert!(owner.drain().await);
}

#[test]
fn site_grants_do_not_widen_a_declared_scheme_host_or_path() {
    let hosts = ["https://*.example.org/one/*".to_owned()];
    assert!(requested(&hosts, "blog.example.org"));
    for site in [
        "anotherexample.org",
        "org",
        "example.org.test",
        "*.example.org",
    ] {
        assert!(!requested(&hosts, site))
    }
    assert!(!requested(
        &["*://example.org/*".into()],
        "blog.example.org"
    ));
    assert_eq!(
        zephium_webext::windows::intersections(&hosts[0], &["blog.example.org".into()]),
        ["https://*.blog.example.org/one/*"]
    );
}

#[test]
fn a_failed_rebuild_reports_the_extension_without_the_storage_error() {
    const CHILD: &str = "ZEPHIUM_REBUILD_LOG_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "webext::management::a_failed_rebuild_reports_the_extension_without_the_storage_error",
                "--nocapture",
            ])
            .env(CHILD, "1")
            .output()
            .unwrap();
        let log = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{log}");
        let id = ExtensionId::from_public_key(&[1, 2, 3, 4]);
        let mut lines = log.lines().filter(|line| line.starts_with("extensions:"));
        assert_eq!(
            lines.next().unwrap(),
            format!("extensions: could not rebuild {id}")
        );
        assert!(lines.next().is_none());
        return;
    }

    let root = tempfile::tempdir().unwrap();
    let source = tempfile::tempdir().unwrap();
    std::fs::write(
        source.path().join("manifest.json"),
        r#"{"manifest_version":3,"name":"Fixture","version":"1.0","key":"AQIDBA=="}"#,
    )
    .unwrap();
    let ext = WebExtensions::new(root.path());
    let mut entry = stage(&ext, source.path(), &[], String::new(), None)
        .unwrap()
        .entry;
    let install = ExtensionInstallId::parse(&entry.install).unwrap();
    entry.compat.clear();
    let mut registry = Registry {
        extensions: vec![entry],
    };
    let (loads, failures, changed) = ext.native_loads(ProfileId::generate(), &mut registry);
    assert!(!changed);
    assert!(loads.is_empty());
    assert_eq!(
        failures,
        [(
            install,
            "The extension package could not be prepared. Retry, or reinstall it from its original source.".to_owned(),
        )]
    );
}

#[test]
fn upgrade_restores_only_the_reviewed_package_from_this_installation() {
    let old = tempfile::tempdir().unwrap();
    let next = tempfile::tempdir().unwrap();
    let root = next.path().canonicalize().unwrap();
    let ext = WebExtensions::new(&root);
    let profile = ProfileId::generate();
    std::fs::write(
        old.path().join("manifest.json"),
        r#"{"manifest_version":3,"name":"Fixture","version":"1.0","key":"AQIDBA=="}"#,
    )
    .unwrap();
    let review = stage(&ext, old.path(), &[], String::new(), None).unwrap();
    // Reviewing alone neither publishes nor authorizes a startup load.
    assert!(ext.restore(profile, |_, _| panic!("unreviewed")).is_none());
    let (from, to) = keep(&ext, &review).unwrap();
    package::publish_directory(&from, &to).unwrap();
    let mut approved = Registry {
        extensions: vec![review.entry],
    };
    ext.save_unlocked(profile, &approved).unwrap();
    ext.restore(profile, |loads, failures| {
        assert!(failures.is_empty());
        assert_eq!(loads.len(), 1);
        assert_eq!(loads[0].root, to);
        assert!(to.starts_with(&root));
        failures
    })
    .unwrap();
    #[cfg(unix)]
    {
        std::fs::rename(&to, root.join("moved")).unwrap();
        std::os::unix::fs::symlink(old.path(), &to).unwrap();
        ext.restore(profile, |loads, failures| {
            assert!(loads.is_empty());
            assert_eq!(failures.len(), 1);
            failures
        })
        .unwrap();
    }
    approved.extensions[0].package = old.path().to_string_lossy().into_owned();
    ext.save_unlocked(profile, &approved).unwrap();
    assert!(ext
        .restore(profile, |_, _| panic!("foreign package"))
        .is_none());
}
