//! Restore enabled, reviewed packages and persist access relinquished by extensions.
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use zephium_core::ids::{ExtensionInstallId, ProfileId};
#[cfg(any(target_os = "macos", target_os = "windows"))]
use zephium_core::ports::engine::Engine as _;
use zephium_core::ports::engine::WebExtensionAccessRemoval;
use zephium_core::ports::engine::WebExtensionLoad;
use zephium_webext::manifest::Manifest;
use zephium_webext::{archive, crx, ExtensionId};
mod platform;
use platform::{compat_revision, prepare_package};

pub(crate) struct WebExtensions {
    root: PathBuf,
}
/// What a package was installed from, kept to rebuild it later.
enum Original {
    Crx(Vec<u8>),
    Zip(Vec<u8>),
    Folder(PathBuf),
}

/// Which sites an extension may read and change.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "lowercase")]
pub enum Access {
    /// Every site it asked for.
    #[default]
    All,
    /// Only a tab where the user clicked its button.
    Click,
    /// Only these sites, among those it asked for.
    Sites { sites: Vec<String> },
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Registry {
    extensions: Vec<Entry>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Entry {
    install: String,
    id: String,
    name: String,
    version: String,
    description: String,
    enabled: bool,
    /// Directory under `packages/<id>/` WebKit loads.
    package: String,
    /// Authenticated CRX bytes, ZIP bytes, or the frozen original folder tree.
    #[serde(default)]
    source: String,
    #[serde(default)]
    prepared_digest: String,
    /// Compatibility layer the package was prepared with.
    compat: String,
    /// Compatibility layer WebKit last started the background with.
    #[serde(default)]
    started: String,
    permissions: Vec<String>,
    /// Original API permissions accepted in review, excluding compatibility transport.
    #[serde(default)]
    reviewed_permissions: Vec<String>,
    /// CRX publisher possession was verified for this exact source package.
    #[serde(default)]
    publisher_verified: bool,
    /// The person allowed native-app access the extension declares optional.
    #[serde(default)]
    native_messaging_granted: bool,
    hosts: Vec<String>,
    #[serde(default)]
    icon: Option<String>,
    /// A newer version held back because it asks for more access.
    #[serde(default)]
    held_update: Option<String>,
    #[serde(default)]
    access: Access,
    /// Installed from a file rather than the Web Store; never updated from
    /// the store, so a developer's own build stays as it is.
    #[serde(default)]
    sideloaded: bool,
    /// Its button sits in the address field rather than in the tray.
    #[serde(default)]
    pinned: bool,
    #[serde(default)]
    has_options: Option<bool>,
}

impl WebExtensions {
    pub(crate) fn new(data_dir: &Path) -> Self {
        Self {
            root: data_dir.join("webext"),
        }
    }
}
#[cfg(any(target_os = "macos", target_os = "windows"))]
static PUBLICATION_JOBS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

#[cfg(any(target_os = "macos", target_os = "windows"))]
struct PublicationSlot<'a>(&'a std::sync::atomic::AtomicUsize);

#[cfg(any(target_os = "macos", target_os = "windows"))]
impl<'a> PublicationSlot<'a> {
    fn acquire(jobs: &'a std::sync::atomic::AtomicUsize) -> Result<Self, String> {
        jobs.try_update(
            std::sync::atomic::Ordering::Relaxed,
            std::sync::atomic::Ordering::Relaxed,
            |active| (active < 8).then(|| active + 1),
        )
        .map_err(|_| "Extensions are busy. Try again in a moment.".to_owned())?;
        Ok(Self(jobs))
    }
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
impl Drop for PublicationSlot<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
    }
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
async fn publication(
    work: impl FnOnce() -> Result<(), String> + Send + 'static,
) -> Result<(), String> {
    let slot = PublicationSlot::acquire(&PUBLICATION_JOBS)?;
    tokio::task::spawn_blocking(move || {
        // The job owns capacity even if its async caller stops waiting.
        let _slot = slot;
        work()
    })
    .await
    .map_err(|_| "Extension state is unavailable.".to_owned())?
}

/// Forgets access an extension gave up itself, so the next launch doesn't
/// grant it again. The extension hears yes only once that is saved.
pub(crate) fn access_removed(
    extensions: &std::sync::Arc<WebExtensions>,
    engine: std::sync::Arc<zephium_engine::WebviewEngine>,
    removal: WebExtensionAccessRemoval,
) {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        let extensions = extensions.clone();
        let (profile, request) = (removal.profile, removal.request);
        tokio::spawn(async move {
            let result = publication(move || record_removal(&extensions, removal)).await;
            if let Err(error) = &result {
                eprintln!("webext: could not record removed access: {error}");
            }
            let _ = engine.answer_web_extension_access(profile, request, result.is_ok());
        });
    }
}
static PUBLICATION: std::sync::Mutex<()> = std::sync::Mutex::new(());
const MAX_PACKAGE_BYTES: u64 = 256 * 1024 * 1024;

impl WebExtensions {
    fn packages(&self, id: &str) -> PathBuf {
        self.root.join("packages").join(id)
    }

    fn registry_path(&self, profile: ProfileId) -> PathBuf {
        self.root.join("profiles").join(format!("{profile}.json"))
    }

    fn registry(&self, profile: ProfileId) -> Registry {
        std::fs::read(self.registry_path(profile))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    fn save_existing(&self, profile: ProfileId, registry: &Registry) -> Result<(), String> {
        if self.save_holder(profile, registry)? {
            Ok(())
        } else {
            Err("The extension profile was removed.".into())
        }
    }

    fn save_holder(&self, profile: ProfileId, registry: &Registry) -> Result<bool, String> {
        let _registry_io = zephium_core::extensions::REGISTRY_IO
            .lock()
            .map_err(|_| "Extension state is unavailable.")?;
        match std::fs::metadata(self.registry_path(profile)) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            Err(error) => return Err(error.to_string()),
            Ok(metadata) if !metadata.is_file() => {
                return Err("Extension registry is unavailable.".into())
            }
            Ok(_) => {}
        }
        self.save_unlocked(profile, registry)?;
        Ok(true)
    }

    fn save_unlocked(&self, profile: ProfileId, registry: &Registry) -> Result<(), String> {
        let path = self.registry_path(profile);
        let parent = path.parent().ok_or("invalid registry path")?;
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        let temporary = path.with_extension("json.tmp");
        let bytes = serde_json::to_vec_pretty(registry).map_err(|e| e.to_string())?;
        std::fs::write(&temporary, bytes).map_err(|e| e.to_string())?;
        std::fs::rename(&temporary, &path).map_err(|e| e.to_string())
    }

    // The registry contains individual names. A junction inside the
    // package library must not send WebView2 back to the 1.0 installation.
    #[cfg(any(windows, test))]
    fn check_package_path(&self, entry: &Entry) -> crate::owner::Result<()> {
        let path = self.packages(&entry.id).join(&entry.package);
        zephium_core::webview2::canonical_user_data_directory(&path)
            .map(|_| ())
            .map_err(|_| "The extension package folder could not be verified.")
    }

    fn load(
        &self,
        entry: &Entry,
        install: ExtensionInstallId,
        start_background: bool,
    ) -> WebExtensionLoad {
        WebExtensionLoad {
            install,
            extension_id: entry.id.clone(),
            root: self.packages(&entry.id).join(&entry.package),
            permissions: entry.permissions.clone(),
            external_native_messaging:
                zephium_webext::permissions::external_native_messaging_allowed(
                    &entry.reviewed_permissions,
                    entry.publisher_verified,
                ) || (entry.publisher_verified && entry.native_messaging_granted),
            native_messaging_grantable: entry.publisher_verified,
            match_patterns: granted_sites(entry),
            start_background,
        }
    }

    /// Starts what was on, and names what could not even be handed over.
    pub(crate) fn restore_cards(
        &self,
        profile: ProfileId,
        engine: &zephium_engine::WebviewEngine,
    ) -> Vec<(ExtensionInstallId, String)> {
        use zephium_core::ports::engine::{Engine, NativeDispatch};
        self.restore(profile, |loads, mut failed| {
            for load in loads {
                let install = load.install;
                if engine.load_web_extension(profile, load) != NativeDispatch::Scheduled {
                    failed.push((install, "The browser was closing.".into()));
                }
            }
            failed
        })
        .unwrap_or_default()
    }

    fn restore(
        &self,
        profile: ProfileId,
        dispatch: impl FnOnce(
            Vec<WebExtensionLoad>,
            Vec<(ExtensionInstallId, String)>,
        ) -> Vec<(ExtensionInstallId, String)>,
    ) -> Option<Vec<(ExtensionInstallId, String)>> {
        // Apply the same bounded identity and package-path validation on
        // cold restore as on an interactive review.
        let (mut registry, baseline) = management::registry(self, profile).ok()?;
        if registry.extensions.is_empty() {
            return None;
        }
        let (loads, failures, changed) =
            self.native_loads(profile, &mut registry, std::io::stderr());
        // A deletion or grant change during package preparation wins.
        let _publication = PUBLICATION.lock().ok()?;
        let registry_io = zephium_core::extensions::REGISTRY_IO.lock().ok()?;
        if management::registry(self, profile).ok()?.1 != baseline {
            return None;
        }
        if changed && self.save_unlocked(profile, &registry).is_err() {
            eprintln!("extensions: could not commit prepared packages");
        }
        drop(registry_io);
        Some(dispatch(loads, failures))
    }
    fn native_loads(
        &self,
        profile: ProfileId,
        registry: &mut Registry,
        mut log: impl std::io::Write,
    ) -> (
        Vec<WebExtensionLoad>,
        Vec<(ExtensionInstallId, String)>,
        bool,
    ) {
        let mut changed = false;
        let mut loads = Vec::new();
        let mut failures = Vec::new();
        for entry in registry.extensions.iter_mut() {
            // Disabled packages are prepared with their current grants when
            // explicitly enabled, rather than during startup.
            if !entry.enabled {
                continue;
            }
            let revision = compat_revision(&entry.access);
            let too_deep = match self.too_deep(entry) {
                Ok(too_deep) => too_deep,
                Err(error) => {
                    push_failure(&mut failures, entry, error);
                    continue;
                }
            };
            if too_deep
                || entry.compat != revision
                || entry.source.is_empty()
                || entry.prepared_digest.is_empty()
            {
                match self.rebuild(profile, entry, &revision) {
                    Ok(()) => changed = true,
                    Err(_) => {
                        let _ = writeln!(log, "extensions: could not rebuild {}", entry.id);
                        push_failure(&mut failures, entry, "The extension package could not be prepared. Retry, or reinstall it from its original source.".into());
                        continue;
                    }
                }
            }
            if !entry.enabled {
                continue;
            }
            let Some(install) = ExtensionInstallId::parse(&entry.install) else {
                continue;
            };
            #[cfg(any(windows, test))]
            if let Err(message) = self.check_package_path(entry) {
                push_failure(&mut failures, entry, message.into());
                continue;
            }
            let start_background = entry.started != revision;
            if start_background {
                entry.started = revision.clone();
                changed = true;
            }
            loads.push(self.load(entry, install, start_background));
        }
        (loads, failures, changed)
    }

    /// Whether a package sits too deep for WebView2 to load and must be
    /// republished under a short name; only one published under a long name,
    /// before names were shortened, can be. An error says why it can't load
    /// even so, as when the profile's data has moved somewhere deeper.
    fn too_deep(&self, entry: &Entry) -> Result<bool, String> {
        if !cfg!(target_os = "windows") {
            return Ok(false);
        }
        let packages = self.packages(&entry.id);
        // A missing tree fails its load the usual way.
        let Ok(longest) =
            zephium_webext::windows::longest_relative_path(&packages.join(&entry.package))
        else {
            return Ok(false);
        };
        republish_for_depth(&packages, &entry.package, longest)
    }

    fn rebuild(
        &self,
        _profile: ProfileId,
        entry: &mut Entry,
        revision: &str,
    ) -> Result<(), String> {
        use zephium_webext::package::{publish_directory, tree_digest};
        let packages = self.packages(&entry.id);
        let key = if entry.source.is_empty() {
            &entry.version
        } else {
            &entry.source
        };
        let original_path = |kind: &str| packages.join(format!("{key}.{kind}"));
        let original = if original_path("crx").is_file() {
            Original::Crx(read_package(&original_path("crx"))?)
        } else if original_path("zip").is_file() {
            Original::Zip(read_package(&original_path("zip"))?)
        } else {
            Original::Folder(original_path("src"))
        };
        if !entry.sideloaded && !matches!(original, Original::Crx(_)) {
            return Err(
                "The verified Store package is unavailable; review its signed update again.".into(),
            );
        }
        let source = original_identity(&original)?;
        if !entry.source.is_empty() && entry.source != source {
            return Err("The original package identity changed.".into());
        }
        // A package rebuild must not recreate a deleted profile's staging.
        // TempDir also cleans abandoned/failed work without a profile lease.
        std::fs::create_dir_all(&packages).map_err(|error| error.to_string())?;
        let temporary = tempfile::Builder::new()
            .prefix(".rebuild-")
            .tempdir_in(&packages)
            .map_err(|error| error.to_string())?;
        let staged = temporary.path().join("package");
        let result = (|| {
            let limits = archive::Limits::default();
            match &original {
                Original::Crx(bytes) => {
                    let expected = ExtensionId::parse(&entry.id).ok_or("invalid extension id")?;
                    let verified =
                        crx::verify(bytes, Some(&expected)).map_err(|e| e.to_string())?;
                    archive::extract(verified.zip, &staged, &limits).map_err(|e| e.to_string())?;
                    platform::record_signed_key(&staged, verified.public_key)?;
                }
                Original::Zip(bytes) => {
                    archive::extract(bytes, &staged, &limits).map_err(|e| e.to_string())?;
                }
                Original::Folder(path) => {
                    archive::copy_dir(path, &staged, &limits).map_err(|e| e.to_string())?;
                }
            }
            let manifest = Manifest::load(&staged).map_err(|error| error.to_string())?;
            if manifest.version() != Some(entry.version.as_str()) {
                return Err("The original package version changed.".into());
            }
            let reviewed_permissions = (!entry.sideloaded).then(|| {
                manifest
                    .permissions()
                    .into_iter()
                    .filter(|permission| entry.permissions.contains(permission))
                    .collect::<Vec<_>>()
            });
            prepare_package(&staged, &entry.access)?;
            let prepared_digest = tree_digest(&staged).map_err(|e| e.to_string())?;
            let package =
                zephium_webext::package::publication_identity(&source, revision, &prepared_digest);
            keep_original(&packages, &source, &original)?;
            publish_directory(&staged, &packages.join(&package)).map_err(|e| e.to_string())?;
            entry.package = package;
            entry.source = source;
            entry.prepared_digest = prepared_digest;
            entry.compat = revision.to_owned();
            if let Some(reviewed_permissions) = reviewed_permissions {
                entry.reviewed_permissions = reviewed_permissions;
                entry.publisher_verified = true;
            }
            Ok(())
        })();
        if result.is_err() {
            let _ = std::fs::remove_dir_all(staged);
        }
        result
    }
}

fn push_failure(failures: &mut Vec<(ExtensionInstallId, String)>, entry: &Entry, message: String) {
    if failures.len() < zephium_core::extensions::MAX_EXTENSION_INSTALLS_PER_PROFILE
        && let Some(install) = ExtensionInstallId::parse(&entry.install)
    {
        failures.push((install, message));
    }
}

/// Whether a package published as `package` under `packages`, its longest file
/// path inside being `longest`, loads where it is; if not, whether a short name
/// would make it (`true`, to republish) or why nothing will (the error).
fn republish_for_depth(packages: &Path, package: &str, longest: usize) -> Result<bool, String> {
    use zephium_webext::package::{is_long_publication, publication_identity};
    use zephium_webext::windows::path_budget;
    let Err(refusal) = path_budget(&packages.join(package), longest) else {
        return Ok(false);
    };
    // A short name is as short as one gets.
    if !is_long_publication(package) {
        return Err(refusal);
    }
    path_budget(&packages.join(publication_identity("", "", "")), longest)?;
    Ok(true)
}

#[cfg(test)]
#[test]
fn a_package_past_the_path_limit_is_republished_only_where_a_short_name_fits() {
    use zephium_webext::package::publication_identity;
    use zephium_webext::windows::MAX_LOADABLE_PATH;
    let packages = Path::new(r"C:\Users\user\AppData\Roaming\app.zephium\webext\packages\ext");
    let short = publication_identity("crx-a", "windows-1", "digest");
    let long = format!("pkg-{}", "0".repeat(64));
    let root_len = |name: &str| packages.join(name).to_string_lossy().encode_utf16().count();
    // The longest path that still loads under a short name.
    let fits_short = MAX_LOADABLE_PATH - root_len(&short) - 1;
    assert_eq!(republish_for_depth(packages, &short, fits_short), Ok(false));
    assert_eq!(republish_for_depth(packages, &long, fits_short), Ok(true));
    assert_eq!(
        republish_for_depth(packages, &long, fits_short - 48),
        Ok(false)
    );
    // Too deep even for a short name: it says so rather than loading nothing.
    let refused = republish_for_depth(packages, &short, fits_short + 1).unwrap_err();
    assert!(refused.contains("can't load on Windows"), "{refused}");
    assert!(republish_for_depth(packages, &long, fits_short + 1).is_err());
}

/// The sites an extension is granted under the user's access choice.
fn granted_sites(entry: &Entry) -> Vec<String> {
    match &entry.access {
        Access::All => entry.hosts.clone(),
        Access::Click => Vec::new(),
        Access::Sites { sites } => {
            if sites.len() > 128
                || !sites
                    .iter()
                    .all(|s| zephium_core::browsing_data::is_site_name(s))
            {
                return Vec::new();
            }
            let mut patterns: Vec<_> = entry
                .hosts
                .iter()
                .flat_map(|pattern| zephium_webext::windows::intersections(pattern, sites))
                .collect();
            patterns.sort_unstable();
            patterns.dedup();
            patterns
        }
    }
}
fn record_removal(
    extensions: &WebExtensions,
    removal: WebExtensionAccessRemoval,
) -> Result<(), String> {
    let profile = removal.profile;
    let _publication = PUBLICATION
        .lock()
        .map_err(|_| "Extension state is unavailable.")?;
    let mut registry = extensions.registry(profile);
    let Some(entry) = registry
        .extensions
        .iter_mut()
        .find(|entry| entry.id == removal.extension_id)
    else {
        return Ok(());
    };
    // Access the person accepted at install stays; only what was granted
    // later can be given up.
    let native = entry.native_messaging_granted
        && removal.permissions.iter().any(|p| p == "nativeMessaging");
    entry.native_messaging_granted &= !native;
    let reviewed = |permission: &String| {
        entry.reviewed_permissions.contains(permission) || permission == "nativeMessaging"
    };
    let before = (entry.permissions.len(), entry.hosts.len());
    entry
        .permissions
        .retain(|permission| reviewed(permission) || !removal.permissions.contains(permission));
    entry.hosts.retain(|host| !removal.patterns.contains(host));
    if !native && before == (entry.permissions.len(), entry.hosts.len()) {
        return Ok(());
    }
    extensions.save_existing(profile, &registry)
}
fn read_package(path: &Path) -> Result<Vec<u8>, String> {
    use std::io::Read;
    const BAD: &str = "That file can’t be read.";
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW);
    }
    let file = options.open(path).map_err(|_| BAD)?;
    let meta = file.metadata().map_err(|_| BAD)?;
    if !meta.is_file() || meta.len() > MAX_PACKAGE_BYTES {
        return Err("Choose a smaller extension file.".into());
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    file.take(meta.len() + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| BAD)?;
    if bytes.len() as u64 != meta.len() {
        return Err(BAD.into());
    }
    Ok(bytes)
}
/// Stores what a package was installed from, so it can be rebuilt when the
/// compatibility layer changes.
fn original_identity(original: &Original) -> Result<String, String> {
    use zephium_webext::package::{bytes_digest, tree_digest};
    Ok(match original {
        Original::Crx(bytes) => format!("crx-{}", bytes_digest(bytes)),
        Original::Zip(bytes) => format!("zip-{}", bytes_digest(bytes)),
        Original::Folder(path) => format!("src-{}", tree_digest(path).map_err(|e| e.to_string())?),
    })
}

fn keep_original(packages: &Path, source: &str, original: &Original) -> Result<(), String> {
    if original_identity(original)? != source {
        return Err("The reviewed package source changed.".into());
    }
    match original {
        Original::Crx(bytes) | Original::Zip(bytes) => {
            let kind = if matches!(original, Original::Crx(_)) {
                "crx"
            } else {
                "zip"
            };
            let target = packages.join(format!("{source}.{kind}"));
            if target.exists() {
                let existing = read_package(&target)?;
                if existing == *bytes {
                    return Ok(());
                }
                return Err("A different package already occupies the source identity.".into());
            }
            let temporary = packages.join(format!(".{}.tmp", ExtensionInstallId::generate()));
            let result = (|| -> std::io::Result<()> {
                use std::io::Write as _;
                let mut file = std::fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&temporary)?;
                file.write_all(bytes)?;
                file.sync_all()?;
                // A hard link publishes a complete original without replacing
                // anything another profile may already reference.
                match std::fs::hard_link(&temporary, &target) {
                    Ok(()) => Ok(()),
                    Err(error)
                        if error.kind() == std::io::ErrorKind::AlreadyExists
                            && std::fs::read(&target)? == *bytes =>
                    {
                        Ok(())
                    }
                    Err(error) => Err(error),
                }
            })();
            let _ = std::fs::remove_file(temporary);
            result.map_err(|e| e.to_string())
        }
        Original::Folder(path) => {
            let target = packages.join(format!("{source}.src"));
            // Copy because a compatibility rebuild may share this original.
            let temporary = packages.join(format!(".{}.src", ExtensionInstallId::generate()));
            archive::copy_dir(path, &temporary, &archive::Limits::default())
                .map_err(|e| e.to_string())?;
            zephium_webext::package::publish_directory(&temporary, &target)
                .map_err(|e| e.to_string())
        }
    }
}

#[path = "../extensions/mod.rs"]
pub mod management;
