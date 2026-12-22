//! Review freezes the package. Confirmation is bound to the exact registry,
//! source and prepared bytes, including when replacing an installation.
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
    Options(ExtensionInstallId),
    Uninstall(ExtensionInstallId),
}
pub use super::Access as SiteAccess;
pub struct Extension {
    pub id: String,
    pub install: ExtensionInstallId,
    pub name: String,
    pub version: String,
    pub enabled: bool,
    pub pinned: bool,
    pub has_options: bool,
    pub access: SiteAccess,
    pub hosts: Vec<String>,
    pub permissions: Vec<String>,
    pub update_available: bool,
}
#[derive(Clone)]
pub struct Review {
    pub ticket: ExtensionInstallId,
    pub name: String,
    pub version: String,
    pub signed: bool,
    pub replaces: bool,
    pub warnings: Vec<String>,
    pub limitations: Vec<String>,
    pub hosts: Vec<String>,
    pub permissions: Vec<String>,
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
fn registry(ext: &WebExtensions, id: ProfileId) -> Result<(Registry, String)> {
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
        match ask {
            List => {}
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
                publish = Some((dir, packages.join(&p.entry.package)));
                rows.retain(|e| e.id != p.entry.id);
                rows.push(p.entry.clone());
                dispatch = Some((p.entry.clone(), false, false));
                changed = true;
            }
            Enable(id, _)
            | Pin(id, _)
            | Access(id, _)
            | Retry(id)
            | Options(id)
            | Uninstall(id) => {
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
                    Options(_) if row.enabled => dispatch = Some((row.clone(), true, false)),
                    Uninstall(_) => {
                        dispatch = Some((rows.remove(i), false, true));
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
                        dispatch = Some((row.clone(), false, false));
                        changed = true;
                    }
                    _ => return Err("Enable the extension first."),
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
        if changed {
            let _guard = zephium_core::extensions::REGISTRY_IO
                .lock()
                .map_err(|_| SAVE)?;
            if registry(&ext, profile)?.1 != baseline {
                return Err(STALE);
            }
            ext.save_unlocked(profile, &current).map_err(|_| SAVE)?;
        }
        if changed {
            pending = None;
        }
        let mut dispatched = false;
        let mut dispatch_error = None;
        if let (Some((row, options, remove)), Some(engine)) = (dispatch, native) {
            let id = ExtensionInstallId::parse(&row.install).ok_or(READ)?;
            let status = if remove {
                engine.remove_web_extension(profile, ext.load(&row, id, false))
            } else if options {
                engine.open_web_extension_options(profile, row.id)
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
        let installed = current
            .extensions
            .into_iter()
            .map(|e| {
                Ok(Extension {
                    has_options: e.has_options.unwrap_or_else(|| {
                        Manifest::load(&ext.packages(&e.id).join(&e.package))
                            .is_ok_and(|manifest| manifest.options_page().is_some())
                    }),
                    id: e.id,
                    install: ExtensionInstallId::parse(&e.install).ok_or(READ)?,
                    name: e.name,
                    version: e.version,
                    enabled: e.enabled,
                    pinned: e.pinned,
                    access: e.access,
                    hosts: e.hosts,
                    permissions: e.reviewed_permissions,
                    update_available: e.held_update.is_some(),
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
    use zephium_update_transport::chrome_store::ChromeStoreTransport as PackageTransport;
    let version = rows
        .iter()
        .find(|e| e.id == id.as_str())
        .map(|e| e.version.as_str());
    let transport = PackageTransport::new(zephium_webext::store::CHROME_VERSION)
        .map_err(|_| "Extension downloads aren’t available.")?;
    let bytes = tokio::runtime::Handle::current()
        .block_on(transport.fetch(id.as_str(), version, crx::MAX_CRX_SIZE))
        .map_err(|_| "Couldn’t download the signed extension.")?
        .ok_or("No update is available.")?;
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
    let view = Review {
        ticket: ExtensionInstallId::generate(),
        name: name.clone(),
        version: version.clone(),
        signed: publisher_verified,
        replaces: old.is_some(),
        warnings: permissions::warnings(&manifest),
        limitations: limits::limitations(
            &manifest,
            &reviewed_permissions,
            if cfg!(windows) {
                limits::Platform::Windows
            } else {
                limits::Platform::Macos
            },
        ),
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
        native_messaging_granted: false,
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
