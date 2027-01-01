//! Release-owned composition for authenticated blocker sources and caches.

use std::path::Path;
use std::sync::Arc;

use zephium_blocker::CompiledArtifactCacheConfig;
use zephium_blocker_service::ManagedBlocker;
#[path = "blocker_bundle.rs"]
mod bundle;
pub(crate) const COMPILED_CACHE_DIRECTORY: &str = "blocker-compiled-v1";

use bundle::bundled_release_seed;

pub(crate) struct Prepared {
    root: std::path::PathBuf,
    release: zephium_blocker_service::ReleaseCatalogSeed,
    cache: CompiledArtifactCacheConfig,
}

#[cfg(windows)]
pub(crate) fn preload_release(
    data_dir: &Path,
    stop: Arc<std::sync::atomic::AtomicBool>,
) -> Option<Prepared> {
    let release = bundled_release_seed().ok()?;
    let cache = CompiledArtifactCacheConfig::new(data_dir.join(COMPILED_CACHE_DIRECTORY)).ok()?;
    Some(Prepared {
        root: data_dir.to_owned(),
        cache: cache.preload_release(release.identity().manifest_sha256, stop),
        release,
    })
}

pub(crate) fn start_with_updates(
    data_dir: &Path,
    validate: zephium_blocker_service::NativeRuleValidator,
    elsewhere: Option<zephium_blocker::CompileElsewhere>,
    prepared: Option<Prepared>,
) -> std::io::Result<Arc<ManagedBlocker>> {
    let (release, mut artifact_cache) = match prepared.filter(|p| p.root == data_dir) {
        Some(prepared) => (prepared.release, prepared.cache),
        None => {
            let cache = CompiledArtifactCacheConfig::new(data_dir.join(COMPILED_CACHE_DIRECTORY))
                .map_err(|error| std::io::Error::other(error.to_string()))?;
            (bundled_release_seed()?, cache)
        }
    };
    if let Some(elsewhere) = elsewhere {
        artifact_cache = artifact_cache.compiling_elsewhere(elsewhere);
    }
    ManagedBlocker::with_official_updates(
        release,
        artifact_cache,
        data_dir.join("blocker-official-v1"),
        validate,
    )
}

/// The compiled WebKit lists the blocker's cache names, such as a list update
/// checked before the last exit, so the engine keeps them instead of
/// collecting and compiling them again.
#[cfg(not(windows))]
pub(crate) fn cached_webkit_digests(data_dir: &Path) -> Vec<[u8; 32]> {
    CompiledArtifactCacheConfig::new(data_dir.join(COMPILED_CACHE_DIRECTORY))
        .map(|cache| cache.cached_webkit_artifact_digests())
        .unwrap_or_default()
}

/// The bundled lists with a compiler a test can hold, over the given cache.
#[cfg(test)]
pub(crate) fn start_held(
    cache: &Path,
    elsewhere: zephium_blocker::CompileElsewhere,
) -> std::io::Result<Arc<ManagedBlocker>> {
    let artifact_cache = CompiledArtifactCacheConfig::new(cache.to_path_buf())
        .map_err(|error| std::io::Error::other(error.to_string()))?
        .compiling_elsewhere(elsewhere);
    ManagedBlocker::with_release_seed(bundled_release_seed()?, artifact_cache)
}

pub(crate) fn start_seed_only(data_dir: &Path) -> std::io::Result<Arc<ManagedBlocker>> {
    let artifact_cache = CompiledArtifactCacheConfig::new(data_dir.join(COMPILED_CACHE_DIRECTORY))
        .map_err(|error| std::io::Error::other(error.to_string()))?;
    ManagedBlocker::with_release_seed(bundled_release_seed()?, artifact_cache)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bundle::{embedded_release_assets, release_seed_from_embedded, RELEASE_SEED_CATALOG};
    use std::time::{Duration, Instant};

    use zephium_core::blocker::{BlockerConfig, ContentPolicyGeneration};
    use zephium_core::ids::ProfileId;
    use zephium_core::ports::blocker::{
        BlockerCatalog, BlockerCatalogPhase, BlockerCatalogProvenance,
        BlockerCatalogRefreshDispatch, BlockerCompileOutcome, BlockerCompiler, BlockerDispatch,
        BlockerShutdownOutcome,
    };

    #[test]
    fn exact_production_release_seed_is_admitted_by_the_runtime_loader() {
        let seed = bundled_release_seed().unwrap();
        let identity = seed.identity();
        assert_eq!(identity.revision, 202_612_221_918);
        assert_eq!(identity.source_count, 9);
        assert_eq!(identity.source_bytes, 6_412_039);
        assert_eq!(
            identity.manifest_sha256,
            [
                0x54, 0x01, 0x90, 0x35, 0x0e, 0x19, 0x2e, 0x73, 0x8d, 0x1f, 0x87, 0x55, 0x09, 0x68,
                0x21, 0x0c, 0x4e, 0x7f, 0x5c, 0x12, 0x91, 0x15, 0xd1, 0xd2, 0xc1, 0x29, 0x7c, 0x8c,
                0x17, 0x39, 0x38, 0x33
            ]
        );
    }

    #[test]
    fn malformed_embedded_seed_is_a_startup_error() {
        static MALFORMED_ENVELOPE: &[u8] = b"{}";
        let error = release_seed_from_embedded(
            RELEASE_SEED_CATALOG,
            MALFORMED_ENVELOPE,
            embedded_release_assets(),
        )
        .unwrap_err();
        assert_eq!(
            error.to_string(),
            "invalid embedded blocker seed: release seed envelope is invalid"
        );
    }

    #[test]
    fn release_seed_is_authoritative_but_not_network_refreshable() {
        let root = tempfile::tempdir().unwrap();
        let service = start_seed_only(root.path()).unwrap();
        let snapshot = service.maintain();

        assert_eq!(snapshot.phase, BlockerCatalogPhase::Fresh);
        assert_eq!(snapshot.package_stale, Some(false));
        assert_eq!(snapshot.package_revision, Some(202_612_221_918));
        assert_eq!(
            snapshot.package_provenance,
            Some(BlockerCatalogProvenance::ReleaseBundle)
        );
        assert_eq!(snapshot.installed_revision, snapshot.package_revision);
        assert_eq!(
            snapshot.installed_provenance,
            Some(BlockerCatalogProvenance::ReleaseBundle)
        );
        assert!(!snapshot.refresh_supported);
        assert_eq!(
            service.request_refresh(),
            BlockerCatalogRefreshDispatch::Unsupported
        );
        assert_eq!(
            service.shutdown_until(Instant::now() + Duration::from_secs(60)),
            BlockerShutdownOutcome::Clean
        );
    }

    #[test]
    fn exact_production_release_seed_materializes_through_the_worker() {
        let root = tempfile::tempdir().unwrap();
        let service = start_seed_only(root.path()).unwrap();
        let (completed, completion) = std::sync::mpsc::sync_channel(1);

        assert_eq!(
            service.compile(
                ProfileId::from(1),
                ContentPolicyGeneration::new(1).unwrap(),
                BlockerConfig { enabled: true },
                Box::new(move |outcome| completed.send(outcome).unwrap()),
            ),
            BlockerDispatch::Scheduled
        );
        let BlockerCompileOutcome::Compiled(rules) = completion
            .recv_timeout(Duration::from_secs(60))
            .expect("the exact bundled lists must compile within the bounded test deadline")
        else {
            panic!("the exact bundled lists were rejected by the production loader");
        };
        assert!(rules.enabled());
        assert!(rules.coverage().has_blocking_entries());
        // Zephium's own nine exceptions compile with the lists where requests
        // carry their page; on Windows that is the view's main document. The
        // Windows matcher drops the regex rules its regex engine cannot compile.
        // Its rules that run a scriptlet, YouTube's marker and the two that
        // refuse Google's cookies, are source rules the network matcher does
        // not take.
        let own = 9;
        let scriptlets = 3;
        let accepted = if cfg!(target_os = "windows") {
            124_150
        } else {
            124_182
        };
        assert_eq!(rules.coverage().source_rules, 175_871 + own + scriptlets);
        assert_eq!(rules.coverage().accepted_rules, accepted + own);
        // The quick fixes keep their trust: the marker and the edits it is
        // keyed on both reach the page.
        let program = rules
            .cosmetics()
            .and_then(|cosmetics| cosmetics.scriptlet_program())
            .expect("the bundled lists have scriptlets");
        assert!(program.contains("zephiumPlayerMarker(\"oaeb channel\""));
        assert!(program.contains("zephiumTrustedEditInboundObject(\"JSON.stringify\""));
        assert_eq!(
            service.shutdown_until(Instant::now() + Duration::from_secs(60)),
            BlockerShutdownOutcome::Clean
        );
    }
}
