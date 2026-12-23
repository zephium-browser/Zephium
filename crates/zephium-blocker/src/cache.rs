//! Optional, fail-safe persistence for compiled blocker artifacts.

mod file_identity;

use std::borrow::Cow;
#[cfg(feature = "webkit")]
use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
#[cfg(feature = "webkit")]
use std::io::{Seek, SeekFrom};
use std::path::{Path, PathBuf};
#[cfg(any(feature = "webkit", all(windows, feature = "runtime")))]
use std::sync::{Arc, Mutex};

use crate::Sha256;
use thiserror::Error;
use zephium_core::blocker::{
    ContentRuleCoverage, ContentRuleDigest, ContentRules, ContentRulesPayload,
};
#[cfg(feature = "webkit")]
use zephium_core::blocker::{DeclarativeRuleFormat, DeclarativeRuleText};

#[cfg(feature = "runtime")]
use crate::compiler::prepare_and_validate_runtime_engine;
use crate::cosmetics::PreparedCosmetics;
#[cfg(feature = "runtime")]
use crate::rules::CachedRuntimeRules;
use crate::rules::CompiledRules;
#[cfg(feature = "webkit")]
use crate::webkit::ResourceType as WebKitResourceType;
use crate::{
    CompileLimits, CompileTarget, ADBLOCK_ENGINE_VERSION, POLICY_FORMAT_VERSION,
    WEBKIT_ARTIFACT_FORMAT_VERSION,
};

const CACHE_MAGIC: &[u8; 8] = b"ZPHBLK01";
const CACHE_FORMAT_VERSION: u32 = 6;
const CACHE_KEY_DOMAIN: &[u8] = b"zephium-compiled-blocker-cache-key";
#[cfg(feature = "webkit")]
const WEBKIT_DIGEST_DOMAIN: &[u8] = b"zephium-webkit-content-rules";
const LOCK_FILE: &str = "cache.lock";
const CURRENT_FILE: &str = "current.bin";
const PREVIOUS_FILE: &str = "previous.bin";
const STAGE_FILE: &str = "stage.bin";
const MAX_CACHE_DIRECTORY_ENTRIES: usize = 4;
const MAX_RUNTIME_PAYLOAD_BYTES: usize = 64 * 1024 * 1024;
const MAX_WEBKIT_PAYLOAD_BYTES: usize = 32 * 1024 * 1024;
const MAX_COSMETIC_PAYLOAD_BYTES: usize = 16 * 1024 * 1024;
/// The badware list's own runtime matcher, which judges pages and frames as
/// they start loading.
const MAX_NAVIGATION_PAYLOAD_BYTES: usize = 16 * 1024 * 1024;
const COVERAGE_FIELD_COUNT: usize = 9;
const RECORD_HEADER_BYTES: usize = 288;
const RECORD_CHECKSUM_BYTES: usize = 32;
const MAX_RECORD_BYTES: usize = RECORD_HEADER_BYTES
    + MAX_RUNTIME_PAYLOAD_BYTES
    + MAX_COSMETIC_PAYLOAD_BYTES
    + MAX_NAVIGATION_PAYLOAD_BYTES
    + RECORD_CHECKSUM_BYTES;

/// Private directory used only for Zephium's compiled blocker cache.
///
/// Persistence is an optimization. If this root cannot be proven private,
/// locked, and structurally safe, the worker compiles from authenticated
/// source material and does not touch the cache.
#[derive(Clone)]
pub struct CompiledArtifactCacheConfig {
    root: PathBuf,
    pub(crate) elsewhere: Option<CompileElsewhere>,
    pub(crate) compiler_process: bool,
    #[cfg(all(windows, feature = "runtime"))]
    startup: Option<Arc<Mutex<Option<StartupRecord>>>>,
}

#[cfg(all(windows, feature = "runtime"))]
struct StartupRecord {
    checksum: [u8; RECORD_CHECKSUM_BYTES],
    decoded: Result<Option<LoadedArtifact>, CacheError>,
}

/// Fills the cache from another process, so this one never holds the
/// compiler's working memory. It receives the catalog's manifest and source
/// material, encoded with [`crate::StaticPolicyCatalog::encode`], and returns
/// whether it finished. The cache is unlocked while it runs; a miss after it
/// still compiles here.
pub type CompileElsewhere = std::sync::Arc<dyn Fn(&[u8]) -> bool + Send + Sync>;

impl std::fmt::Debug for CompiledArtifactCacheConfig {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("CompiledArtifactCacheConfig")
            .field("root", &self.root)
            .field("elsewhere", &self.elsewhere.is_some())
            .finish()
    }
}

impl CompiledArtifactCacheConfig {
    /// Creates a cache configuration rooted at an absolute, dedicated path.
    ///
    /// The compiler worker may create this final leaf, but it never creates
    /// missing ancestors. Callers should place it below an existing,
    /// browser-owned per-user cache directory.
    pub fn new(root: impl Into<PathBuf>) -> Result<Self, CompiledArtifactCacheConfigError> {
        let root = root.into();
        if !root.is_absolute() || root.file_name().is_none() {
            return Err(CompiledArtifactCacheConfigError::UnsafeRoot);
        }
        Ok(Self {
            root,
            elsewhere: None,
            compiler_process: false,
            #[cfg(all(windows, feature = "runtime"))]
            startup: None,
        })
    }

    /// Decode only a current record for the authenticated release. This
    /// neither selects a catalog nor compiles a miss. The worker reopens the
    /// cache under its own lock and checks the selected key and exact bytes.
    #[cfg(all(windows, feature = "runtime"))]
    #[must_use]
    pub fn preload_release(
        mut self,
        manifest: [u8; 32],
        stop: Arc<std::sync::atomic::AtomicBool>,
    ) -> Self {
        let prepared = crate::priority::with_stop(Some(stop), || {
            let target = CompileTarget::Runtime;
            let limits = crate::Compiler::default().limits();
            let key = CacheKey::for_authenticated_catalog(target, limits, manifest);
            let cache = PersistentArtifactCache::open(&self).ok()?;
            let bytes =
                read_bounded_regular(&cache.root.join(CURRENT_FILE), max_record_bytes(target))
                    .ok()??;
            drop(cache);
            if crate::priority::preparation_cancelled() {
                return None;
            }
            let record = decode_record(&bytes, key, target)?;
            let checksum = bytes[bytes.len() - RECORD_CHECKSUM_BYTES..]
                .try_into()
                .ok()?;
            let decoded = std::panic::catch_unwind(|| validate_payload(record, limits, true))
                .unwrap_or(Err(CacheError::Decoder));
            Some(StartupRecord { checksum, decoded })
        });
        self.startup = prepared.map(|record| Arc::new(Mutex::new(Some(record))));
        self
    }

    #[cfg(all(windows, feature = "runtime"))]
    fn take_startup(&self) -> Option<StartupRecord> {
        self.startup.as_ref()?.lock().ok()?.take()
    }

    #[cfg(all(windows, feature = "runtime"))]
    pub(crate) fn discard_startup(&self) {
        drop(self.take_startup());
    }

    /// Installs a packaged record only in an empty, private, locked cache.
    /// This grants no authority. The ordinary worker must validate the record
    /// against its selected catalog before it can use any of it.
    pub fn seed_if_empty(&self, source: impl Read) -> bool {
        let Ok(cache) = PersistentArtifactCache::open(self) else {
            return false;
        };
        if [CURRENT_FILE, PREVIOUS_FILE]
            .iter()
            .any(|name| !matches!(cache.root.join(name).try_exists(), Ok(false)))
        {
            return false;
        }
        let mut record = Vec::new();
        source
            .take(MAX_RECORD_BYTES as u64 + 1)
            .read_to_end(&mut record)
            .is_ok()
            && record.len() <= MAX_RECORD_BYTES
            && record.starts_with(CACHE_MAGIC)
            && checked_record(&record).is_some()
            && cache.persist_record(&record, PersistFault::None).is_ok()
    }

    /// Compiles cache misses in another process first, see [`CompileElsewhere`].
    #[must_use]
    pub fn compiling_elsewhere(mut self, elsewhere: CompileElsewhere) -> Self {
        self.elsewhere = Some(elsewhere);
        self
    }

    pub(crate) fn root(&self) -> &Path {
        &self.root
    }

    /// The WebKit rule-list digests named by the cached records, read from
    /// their headers alone. They are only a hint for keeping compiled lists:
    /// a damaged header can at worst keep one list too many or too few.
    pub fn cached_webkit_artifact_digests(&self) -> Vec<[u8; 32]> {
        const NATIVE_DIGEST_OFFSET: usize = 8 + 4 + 4 + 4 + 4 + 32 + 32 + 32;
        let mut digests = Vec::new();
        for name in [CURRENT_FILE, PREVIOUS_FILE] {
            let Some(mut file) = file_identity::open_verified_regular(&self.root.join(name)) else {
                continue;
            };
            let mut header = [0; RECORD_HEADER_BYTES];
            if file.read_exact(&mut header).is_err()
                || header[..8] != *CACHE_MAGIC
                || header[8..12] != CACHE_FORMAT_VERSION.to_be_bytes()
                || header[20] != target_tag(CompileTarget::WebKit)
            {
                continue;
            }
            let mut digest = [0; 32];
            digest.copy_from_slice(&header[NATIVE_DIGEST_OFFSET..NATIVE_DIGEST_OFFSET + 32]);
            if digest != [0; 32] && !digests.contains(&digest) {
                digests.push(digest);
            }
        }
        digests
    }
}

/// A compiled-cache root cannot establish a stable security boundary.
#[derive(Clone, Copy, Debug, Eq, Error, PartialEq)]
pub enum CompiledArtifactCacheConfigError {
    /// The path was relative or did not name a dedicated leaf directory.
    #[error("compiled blocker cache root must be an absolute dedicated directory")]
    UnsafeRoot,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct CacheKey([u8; 32]);

impl CacheKey {
    pub(crate) fn for_authenticated_catalog(
        target: CompileTarget,
        limits: CompileLimits,
        manifest_sha256: [u8; 32],
    ) -> Self {
        let mut digest = cache_key_prefix(target, limits);
        digest.update(b"authenticated-manifest");
        digest.update(manifest_sha256);
        Self(digest.finalize())
    }

    pub(crate) fn for_catalog<'a>(
        target: CompileTarget,
        limits: CompileLimits,
        sources: impl IntoIterator<Item = (&'a str, u8, &'a str)>,
    ) -> Self {
        let mut sources: Vec<_> = sources.into_iter().collect();
        sources.sort_unstable_by(|left, right| left.0.cmp(right.0));
        let mut digest = cache_key_prefix(target, limits);
        digest.update(b"inline-sources");
        digest.update((sources.len() as u64).to_be_bytes());
        for (id, format, contents) in sources {
            digest.update((id.len() as u64).to_be_bytes());
            digest.update(id.as_bytes());
            digest.update([format]);
            digest.update((contents.len() as u64).to_be_bytes());
            digest.update(contents.as_bytes());
        }
        Self(digest.finalize())
    }
}

fn cache_key_prefix(target: CompileTarget, limits: CompileLimits) -> Sha256 {
    cache_key_prefix_for(POLICY_FORMAT_VERSION, target, limits)
}

fn cache_key_prefix_for(
    policy_format_version: u32,
    target: CompileTarget,
    limits: CompileLimits,
) -> Sha256 {
    let mut digest = Sha256::new();
    digest.update(CACHE_KEY_DOMAIN);
    digest.update(CACHE_FORMAT_VERSION.to_be_bytes());
    digest.update(policy_format_version.to_be_bytes());
    digest.update(WEBKIT_ARTIFACT_FORMAT_VERSION.to_be_bytes());
    digest.update(ADBLOCK_ENGINE_VERSION.as_bytes());
    digest.update([target_tag(target)]);
    digest.update((std::env::consts::OS.len() as u64).to_be_bytes());
    digest.update(std::env::consts::OS.as_bytes());
    digest.update((std::env::consts::ARCH.len() as u64).to_be_bytes());
    digest.update(std::env::consts::ARCH.as_bytes());
    digest.update([usize::BITS as u8]);
    digest.update([u8::from(cfg!(target_endian = "little"))]);
    for value in limit_values(limits) {
        digest.update((value as u64).to_be_bytes());
    }
    if crate::builtin::applies_to(target) {
        digest.update(crate::builtin::fingerprint());
    }
    // A new pruned-rule set changes the artifact without changing its inputs.
    #[cfg(feature = "webkit")]
    if matches!(target, CompileTarget::WebKit) {
        digest.update(crate::webkit_prune::PrunedRules::shipped().fingerprint());
    }
    digest
}

pub(crate) enum LoadedArtifact {
    #[cfg(feature = "runtime")]
    Runtime {
        digest: ContentRuleDigest,
        coverage: ContentRuleCoverage,
        rules: Box<CachedRuntimeRules>,
        cosmetics: Option<PreparedCosmetics>,
        navigation: Option<Box<CachedRuntimeRules>>,
    },
    #[cfg(feature = "webkit")]
    WebKit {
        digest: ContentRuleDigest,
        coverage: ContentRuleCoverage,
        artifact_digest: [u8; 32],
        encoded: Arc<dyn DeclarativeRuleText>,
        cosmetics: Option<PreparedCosmetics>,
        #[cfg(feature = "runtime")]
        navigation: Option<Box<CachedRuntimeRules>>,
    },
}

impl LoadedArtifact {
    pub(crate) const fn cosmetics(&self) -> Option<&PreparedCosmetics> {
        match self {
            #[cfg(feature = "runtime")]
            Self::Runtime { cosmetics, .. } => cosmetics.as_ref(),
            #[cfg(feature = "webkit")]
            Self::WebKit { cosmetics, .. } => cosmetics.as_ref(),
        }
    }
}

pub(crate) struct PersistentArtifactCache {
    root: PathBuf,
    _lock: File,
    pub(crate) config: CompiledArtifactCacheConfig,
}

impl PersistentArtifactCache {
    pub(crate) fn open(config: &CompiledArtifactCacheConfig) -> Result<Self, CacheError> {
        prepare_private_root(config.root())?;
        let lock = open_and_lock(config.root())?;
        let cache = Self {
            root: config.root().to_path_buf(),
            _lock: lock,
            config: config.clone(),
        };
        cache.validate_inventory_and_clean_stage()?;
        Ok(cache)
    }

    pub(crate) fn load(
        &self,
        key: CacheKey,
        target: CompileTarget,
        limits: CompileLimits,
    ) -> Result<Option<LoadedArtifact>, CacheError> {
        self.load_with(key, target, limits, false)
    }

    pub(crate) fn load_with(
        &self,
        key: CacheKey,
        target: CompileTarget,
        limits: CompileLimits,
        parallel: bool,
    ) -> Result<Option<LoadedArtifact>, CacheError> {
        #[cfg(all(windows, feature = "runtime"))]
        let mut startup = self.config.take_startup();
        let max_record_bytes = max_record_bytes(target);
        for name in [CURRENT_FILE, PREVIOUS_FILE] {
            #[cfg(all(windows, feature = "runtime"))]
            let prepared = startup.take();
            #[cfg(feature = "webkit")]
            if target == CompileTarget::WebKit {
                match load_webkit_record(&self.root.join(name), key, limits, parallel) {
                    Ok(Some(artifact)) => return Ok(Some(artifact)),
                    Ok(None) | Err(CacheError::Invalid) => continue,
                    Err(error) => return Err(error),
                }
            }
            let bytes = match read_bounded_regular(&self.root.join(name), max_record_bytes) {
                Ok(Some(bytes)) => bytes,
                Ok(None) | Err(CacheError::Invalid) => continue,
                Err(error) => return Err(error),
            };
            if crate::priority::preparation_cancelled() {
                return Ok(None);
            }
            let Some(record) = decode_record(&bytes, key, target) else {
                continue;
            };
            #[cfg(all(windows, feature = "runtime"))]
            let decoded = match prepared {
                Some(p) if bytes.ends_with(&p.checksum) => p.decoded,
                other => {
                    drop(other);
                    validate_payload(record, limits, parallel)
                }
            };
            #[cfg(not(all(windows, feature = "runtime")))]
            let decoded = validate_payload(record, limits, parallel);
            if let Some(artifact) = decoded? {
                return Ok(Some(artifact));
            }
        }
        Ok(None)
    }

    /// `navigation` is the badware list's own matcher compiled with
    /// `compiled`, kept so a restart needs no source to judge navigations.
    pub(crate) fn store(
        &self,
        key: CacheKey,
        compiled: &CompiledRules,
        rules: &ContentRules,
        navigation: Option<&CompiledRules>,
    ) -> Result<(), CacheError> {
        let record =
            encode_compiled_record(key, compiled, rules, navigation).ok_or(CacheError::Invalid)?;
        self.persist_record(&record, PersistFault::None)
    }

    fn validate_inventory_and_clean_stage(&self) -> Result<(), CacheError> {
        let mut count = 0usize;
        for entry in fs::read_dir(&self.root).map_err(|_| CacheError::Io)? {
            let entry = entry.map_err(|_| CacheError::Io)?;
            count = count.checked_add(1).ok_or(CacheError::Unsafe)?;
            if count > MAX_CACHE_DIRECTORY_ENTRIES {
                return Err(CacheError::Unsafe);
            }
            let name = entry.file_name();
            let Some(name) = name.to_str() else {
                return Err(CacheError::Unsafe);
            };
            if !matches!(name, LOCK_FILE | CURRENT_FILE | PREVIOUS_FILE | STAGE_FILE) {
                return Err(CacheError::Unsafe);
            }
        }
        verify_optional_regular(&self.root.join(CURRENT_FILE))?;
        verify_optional_regular(&self.root.join(PREVIOUS_FILE))?;
        remove_verified_regular_if_present(&self.root.join(STAGE_FILE))?;
        sync_directory(&self.root)?;
        Ok(())
    }

    fn persist_record(&self, record: &[u8], fault: PersistFault) -> Result<(), CacheError> {
        if record.len() > MAX_RECORD_BYTES {
            return Err(CacheError::Invalid);
        }
        let stage = self.root.join(STAGE_FILE);
        let current = self.root.join(CURRENT_FILE);
        let previous = self.root.join(PREVIOUS_FILE);
        remove_verified_regular_if_present(&stage)?;
        write_new_private_file(&stage, record)?;
        if read_bounded_regular(&stage, MAX_RECORD_BYTES)?.as_deref() != Some(record) {
            return Err(CacheError::Io);
        }
        // Last safe cancellation point. Once rotation begins, finish it
        // including both directory syncs and the final read-back check.
        if crate::priority::preparation_cancelled() {
            remove_verified_regular_if_present(&stage)?;
            return Err(CacheError::Io);
        }
        if fault == PersistFault::AfterStageSync {
            return Err(CacheError::Io);
        }

        remove_verified_regular_if_present(&previous)?;
        if fault == PersistFault::AfterPreviousRemoval {
            return Err(CacheError::Io);
        }
        if current.try_exists().map_err(|_| CacheError::Io)? {
            rename_verified(&current, &previous)?;
        }
        sync_directory(&self.root)?;
        if fault == PersistFault::AfterCurrentRotation {
            return Err(CacheError::Io);
        }

        rename_verified(&stage, &current)?;
        sync_directory(&self.root)?;
        if read_bounded_regular(&current, MAX_RECORD_BYTES)?.as_deref() != Some(record) {
            return Err(CacheError::Io);
        }
        if fault == PersistFault::AfterCurrentInstall {
            return Err(CacheError::Io);
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum CacheError {
    Io,
    Unsafe,
    Invalid,
    #[cfg(feature = "runtime")]
    Decoder,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum PersistFault {
    None,
    AfterStageSync,
    AfterPreviousRemoval,
    AfterCurrentRotation,
    AfterCurrentInstall,
}

// Only runtime records are decoded whole; WebKit ones stream through
// `load_webkit_record`.
#[cfg_attr(not(feature = "runtime"), allow(dead_code))]
struct DecodedRecord<'a> {
    target: CompileTarget,
    policy_digest: [u8; 32],
    native_digest: [u8; 32],
    coverage: ContentRuleCoverage,
    rule_count: usize,
    payload: &'a [u8],
    cosmetics: &'a [u8],
    navigation: &'a [u8],
}

pub(crate) fn encode_compiled_record(
    key: CacheKey,
    compiled: &CompiledRules,
    rules: &ContentRules,
    navigation: Option<&CompiledRules>,
) -> Option<Vec<u8>> {
    if compiled.target() != target_for_payload(rules.payload())
        || compiled.digest().as_bytes() != rules.digest().as_bytes()
        || !rules.enabled()
        || !rules.coverage().is_consistent()
        || !rules.coverage().has_blocking_entries()
    {
        return None;
    }
    #[cfg(feature = "webkit")]
    let text;
    let (payload, native_digest, rule_count, payload_limit): (
        Cow<'_, [u8]>,
        [u8; 32],
        usize,
        usize,
    ) = match rules.payload() {
        #[cfg(feature = "runtime")]
        ContentRulesPayload::Runtime(_) => (
            Cow::Owned(compiled.serialize_runtime_engine()?),
            [0; 32],
            0usize,
            MAX_RUNTIME_PAYLOAD_BYTES,
        ),
        #[cfg(feature = "webkit")]
        ContentRulesPayload::Declarative {
            format: DeclarativeRuleFormat::WebKitContentBlockerV1,
            artifact_digest,
            encoded,
        } => (
            {
                text = encoded.load()?;
                Cow::Borrowed(text.as_bytes())
            },
            *artifact_digest.as_bytes(),
            compiled.webkit()?.rule_count(),
            MAX_WEBKIT_PAYLOAD_BYTES,
        ),
        ContentRulesPayload::AllowAll => return None,
        #[allow(unreachable_patterns)]
        _ => return None,
    };
    if payload.is_empty() || payload.len() > payload_limit {
        return None;
    }
    let cosmetics = compiled
        .cosmetics()
        .map(|value| value.policy.encode())
        .transpose()
        .ok()?
        .unwrap_or_default();
    let navigation = match navigation {
        #[cfg(feature = "runtime")]
        Some(navigation) if navigation.target() == CompileTarget::Runtime => {
            navigation.serialize_runtime_engine()?
        }
        Some(_) => return None,
        None => Vec::new(),
    };
    encode_record_with_cosmetics(
        key,
        compiled.target(),
        *rules.digest().as_bytes(),
        native_digest,
        rules.coverage(),
        rule_count,
        payload.as_ref(),
        &cosmetics,
        &navigation,
    )
}

#[cfg(test)]
fn encode_record(
    key: CacheKey,
    target: CompileTarget,
    policy_digest: [u8; 32],
    native_digest: [u8; 32],
    coverage: ContentRuleCoverage,
    rule_count: usize,
    payload: &[u8],
) -> Option<Vec<u8>> {
    encode_record_with_cosmetics(
        key,
        target,
        policy_digest,
        native_digest,
        coverage,
        rule_count,
        payload,
        &[],
        &[],
    )
}

#[allow(clippy::too_many_arguments)]
fn encode_record_with_cosmetics(
    key: CacheKey,
    target: CompileTarget,
    policy_digest: [u8; 32],
    native_digest: [u8; 32],
    coverage: ContentRuleCoverage,
    rule_count: usize,
    payload: &[u8],
    cosmetics: &[u8],
    navigation: &[u8],
) -> Option<Vec<u8>> {
    let payload_limit = match target {
        CompileTarget::Runtime => MAX_RUNTIME_PAYLOAD_BYTES,
        CompileTarget::WebKit => MAX_WEBKIT_PAYLOAD_BYTES,
    };
    if payload.is_empty()
        || payload.len() > payload_limit
        || cosmetics.len() > MAX_COSMETIC_PAYLOAD_BYTES
        || navigation.len() > MAX_NAVIGATION_PAYLOAD_BYTES
        || !coverage.is_consistent()
        || !coverage.has_blocking_entries()
    {
        return None;
    }
    let payload_digest: [u8; 32] = Sha256::digest(payload);
    let mut bytes = Vec::with_capacity(
        RECORD_HEADER_BYTES
            .checked_add(payload.len())?
            .checked_add(cosmetics.len())?
            .checked_add(navigation.len())?
            .checked_add(RECORD_CHECKSUM_BYTES)?,
    );
    bytes.extend_from_slice(CACHE_MAGIC);
    bytes.extend_from_slice(&CACHE_FORMAT_VERSION.to_be_bytes());
    bytes.extend_from_slice(&POLICY_FORMAT_VERSION.to_be_bytes());
    bytes.extend_from_slice(&WEBKIT_ARTIFACT_FORMAT_VERSION.to_be_bytes());
    bytes.push(target_tag(target));
    bytes.extend_from_slice(&[0; 3]);
    bytes.extend_from_slice(&Sha256::digest(ADBLOCK_ENGINE_VERSION.as_bytes()));
    bytes.extend_from_slice(&key.0);
    bytes.extend_from_slice(&policy_digest);
    bytes.extend_from_slice(&native_digest);
    bytes.extend_from_slice(&payload_digest);
    for value in coverage_values(coverage) {
        bytes.extend_from_slice(&value.to_be_bytes());
    }
    bytes.extend_from_slice(&u64::try_from(rule_count).ok()?.to_be_bytes());
    bytes.extend_from_slice(&u64::try_from(payload.len()).ok()?.to_be_bytes());
    bytes.extend_from_slice(&u64::try_from(cosmetics.len()).ok()?.to_be_bytes());
    bytes.extend_from_slice(&u64::try_from(navigation.len()).ok()?.to_be_bytes());
    if bytes.len() != RECORD_HEADER_BYTES {
        return None;
    }
    bytes.extend_from_slice(payload);
    bytes.extend_from_slice(cosmetics);
    bytes.extend_from_slice(navigation);
    let checksum: [u8; 32] = Sha256::digest(&bytes);
    bytes.extend_from_slice(&checksum);
    Some(bytes)
}

struct RecordHeader {
    target: CompileTarget,
    policy_digest: [u8; 32],
    native_digest: [u8; 32],
    payload_digest: [u8; 32],
    coverage: ContentRuleCoverage,
    rule_count: usize,
    payload_len: usize,
    cosmetics_len: usize,
    navigation_len: usize,
}

impl RecordHeader {
    fn record_len(&self) -> Option<usize> {
        RECORD_HEADER_BYTES
            .checked_add(self.payload_len)?
            .checked_add(self.cosmetics_len)?
            .checked_add(self.navigation_len)?
            .checked_add(RECORD_CHECKSUM_BYTES)
    }
}

fn decode_header(
    header: &[u8],
    expected_key: CacheKey,
    expected_target: CompileTarget,
) -> Option<RecordHeader> {
    let mut reader = RecordReader::new(header.get(..RECORD_HEADER_BYTES)?);
    if reader.take::<8>()? != *CACHE_MAGIC
        || reader.u32()? != CACHE_FORMAT_VERSION
        || reader.u32()? != POLICY_FORMAT_VERSION
        || reader.u32()? != WEBKIT_ARTIFACT_FORMAT_VERSION
    {
        return None;
    }
    let target = target_from_tag(reader.u8()?)?;
    if target != expected_target || reader.take::<3>()? != [0; 3] {
        return None;
    }
    let adblock_digest: [u8; 32] = Sha256::digest(ADBLOCK_ENGINE_VERSION.as_bytes());
    if reader.take::<32>()? != adblock_digest || reader.take::<32>()? != expected_key.0 {
        return None;
    }
    let policy_digest = reader.take::<32>()?;
    let native_digest = reader.take::<32>()?;
    let payload_digest = reader.take::<32>()?;
    let mut coverage_values = [0; COVERAGE_FIELD_COUNT];
    for value in &mut coverage_values {
        *value = reader.u64()?;
    }
    let coverage = coverage_from_values(coverage_values)?;
    let rule_count = usize::try_from(reader.u64()?).ok()?;
    let payload_len = usize::try_from(reader.u64()?).ok()?;
    let cosmetics_len = usize::try_from(reader.u64()?).ok()?;
    let navigation_len = usize::try_from(reader.u64()?).ok()?;
    if cosmetics_len > MAX_COSMETIC_PAYLOAD_BYTES
        || navigation_len > MAX_NAVIGATION_PAYLOAD_BYTES
        || reader.remaining() != 0
        || payload_len > payload_limit(target)
    {
        return None;
    }
    Some(RecordHeader {
        target,
        policy_digest,
        native_digest,
        payload_digest,
        coverage,
        rule_count,
        payload_len,
        cosmetics_len,
        navigation_len,
    })
}

fn checked_record(bytes: &[u8]) -> Option<&[u8]> {
    if bytes.len() < RECORD_HEADER_BYTES + RECORD_CHECKSUM_BYTES {
        return None;
    }
    let (record, checksum) = bytes.split_at(bytes.len() - RECORD_CHECKSUM_BYTES);
    (Sha256::digest(record).as_slice() == checksum).then_some(record)
}

fn decode_record(
    bytes: &[u8],
    expected_key: CacheKey,
    expected_target: CompileTarget,
) -> Option<DecodedRecord<'_>> {
    if bytes.len() > max_record_bytes(expected_target) {
        return None;
    }
    let record = checked_record(bytes)?;
    let header = decode_header(record, expected_key, expected_target)?;
    if header.record_len()? != bytes.len() {
        return None;
    }
    let mut reader = RecordReader::new(record);
    reader.slice(RECORD_HEADER_BYTES)?;
    let payload = reader.slice(header.payload_len)?;
    let cosmetics = reader.slice(header.cosmetics_len)?;
    let navigation = reader.slice(header.navigation_len)?;
    if reader.remaining() != 0 || Sha256::digest(payload).as_slice() != header.payload_digest {
        return None;
    }
    Some(DecodedRecord {
        target: header.target,
        policy_digest: header.policy_digest,
        native_digest: header.native_digest,
        coverage: header.coverage,
        rule_count: header.rule_count,
        payload,
        cosmetics,
        navigation,
    })
}

/// The badware list's matcher kept with a record, re-validated like the
/// runtime payload. An empty section is a record without one.
#[cfg(feature = "runtime")]
/// The badware matcher a record keeps, with its blocking entries.
fn decode_navigation(
    bytes: &[u8],
    limits: CompileLimits,
) -> Option<Option<(Box<CachedRuntimeRules>, usize)>> {
    if bytes.is_empty() {
        return Some(None);
    }
    let mut engine = adblock::Engine::default();
    engine.deserialize(bytes).ok()?;
    let (blocking_entries, _) = prepare_and_validate_runtime_engine(&engine, limits, true).ok()?;
    Some(Some((
        Box::new(CachedRuntimeRules::new(engine, limits)),
        blocking_entries,
    )))
}

/// Checks a WebKit record without bringing its rule text into memory: one
/// streaming pass verifies the record checksum, which also covers the payload
/// and artifact digests stored in the header, and only the cosmetic section is
/// kept. The text itself is read again, re-hashed against the artifact digest
/// and validated only if the native store has lost the compiled list.
#[cfg(feature = "webkit")]
fn load_webkit_record(
    path: &Path,
    key: CacheKey,
    limits: CompileLimits,
    parallel: bool,
) -> Result<Option<LoadedArtifact>, CacheError> {
    const CHUNK_BYTES: usize = 64 * 1024;

    let mut file = match file_identity::open_verified_regular(path) {
        Some(file) => file,
        None => match fs::symlink_metadata(path) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            _ => return Err(CacheError::Unsafe),
        },
    };
    let length = file.metadata().map_err(|_| CacheError::Io)?.len();
    let length = usize::try_from(length).map_err(|_| CacheError::Unsafe)?;
    if length < RECORD_HEADER_BYTES + RECORD_CHECKSUM_BYTES
        || length > max_record_bytes(CompileTarget::WebKit)
    {
        return Err(CacheError::Invalid);
    }
    let mut header_bytes = [0; RECORD_HEADER_BYTES];
    file.read_exact(&mut header_bytes)
        .map_err(|_| CacheError::Io)?;
    let Some(header) = decode_header(&header_bytes, key, CompileTarget::WebKit) else {
        return Ok(None);
    };
    if header.record_len() != Some(length)
        || !coverage_within_limits(header.coverage, limits)
        || header.rule_count == 0
        || header.rule_count > limits.max_webkit_rules()
        || header.payload_len == 0
        || header.payload_len > limits.max_webkit_json_bytes()
        || header.coverage.platform_source_kind_approximated_rules != 0
    {
        return Ok(None);
    }

    let mut record_digest = Sha256::new();
    record_digest.update(header_bytes);
    let mut chunk = vec![0; CHUNK_BYTES];
    let mut remaining = header.payload_len;
    while remaining != 0 {
        if crate::priority::preparation_cancelled() {
            return Ok(None);
        }
        let part = &mut chunk[..remaining.min(CHUNK_BYTES)];
        file.read_exact(part).map_err(|_| CacheError::Io)?;
        record_digest.update(&*part);
        remaining -= part.len();
    }
    let mut cosmetics = vec![0; header.cosmetics_len];
    file.read_exact(&mut cosmetics)
        .map_err(|_| CacheError::Io)?;
    record_digest.update(&cosmetics);
    let mut navigation = vec![0; header.navigation_len];
    file.read_exact(&mut navigation)
        .map_err(|_| CacheError::Io)?;
    record_digest.update(&navigation);
    let mut checksum = [0; RECORD_CHECKSUM_BYTES];
    file.read_exact(&mut checksum).map_err(|_| CacheError::Io)?;
    if record_digest.finalize().as_slice() != checksum {
        return Ok(None);
    }
    let artifact_digest = header.native_digest;
    #[cfg(feature = "runtime")]
    let (navigation, cosmetics) = {
        // Navigation used to be checked first. Do not publish even a weak
        // reference to a new policy until that matcher has also succeeded.
        let overlap = parallel && !navigation.is_empty() && !cosmetics.is_empty();
        let decode = || {
            if cosmetics.is_empty() {
                return Ok(Some((None, false)));
            }
            if let Some(policy) = crate::cosmetics::reuse_live_policy(&cosmetics) {
                return Ok(PreparedCosmetics::new(policy, CompileTarget::WebKit)
                    .ok()
                    .map(|prepared| (Some(prepared), false)));
            }
            let Ok(data) = crate::cosmetics::CosmeticDecoder::parse(Cow::Owned(cosmetics)) else {
                return Ok(None);
            };
            let Some((generic, program)) = checked_pair(
                parallel,
                "zephium-blocker-cosmetics",
                || data.selectors(),
                || Ok(data.program()),
            )?
            else {
                return Ok(None);
            };
            Ok(data
                .finish(program, generic, CompileTarget::WebKit)
                .ok()
                .map(|prepared| (Some(prepared), true)))
        };
        let Some((decoded, (prepared, publish))) = checked_pair(
            overlap,
            "zephium-blocker-navigation",
            || decode_navigation(&navigation, limits),
            decode,
        )?
        else {
            return Ok(None);
        };
        drop(navigation);
        if publish && let Some(prepared) = &prepared {
            crate::cosmetics::set_live_policy(&prepared.policy);
        }
        (decoded.map(|(rules, _)| rules), prepared)
    };
    #[cfg(not(feature = "runtime"))]
    let _ = (parallel, navigation);
    #[cfg(not(feature = "runtime"))]
    let cosmetics = if cosmetics.is_empty() {
        None
    } else {
        let Some(prepared) = crate::CosmeticPolicy::decode_bytes(cosmetics.into())
            .ok()
            .and_then(|policy| PreparedCosmetics::new(policy, CompileTarget::WebKit).ok())
        else {
            return Ok(None);
        };
        Some(prepared)
    };
    let cached = CachedWebKitRules {
        file: Mutex::new(file),
        len: header.payload_len,
        rule_count: header.rule_count,
        blocking_entries: header.coverage.blocking_rule_entries,
        artifact_digest,
    };
    // WebKitGTK would read deferred text on its UI context, so it is read
    // here, on the blocker's own thread; macOS reads it on a background queue.
    let encoded: Arc<dyn DeclarativeRuleText> = if !cfg!(target_os = "linux") {
        Arc::new(cached)
    } else {
        let Some(text) = cached.load() else {
            return Ok(None);
        };
        Arc::new(text)
    };
    Ok(Some(LoadedArtifact::WebKit {
        digest: ContentRuleDigest::from_bytes(header.policy_digest),
        coverage: header.coverage,
        artifact_digest,
        encoded,
        cosmetics,
        #[cfg(feature = "runtime")]
        navigation,
    }))
}

/// WebKit rule text left on disk in a checked cache record. The open file
/// keeps the exact record readable after the cache rotates its names, and
/// every read re-checks the text against the artifact digest.
#[cfg(feature = "webkit")]
struct CachedWebKitRules {
    file: Mutex<File>,
    len: usize,
    rule_count: usize,
    blocking_entries: u64,
    artifact_digest: [u8; 32],
}

#[cfg(feature = "webkit")]
impl DeclarativeRuleText for CachedWebKitRules {
    fn len(&self) -> usize {
        self.len
    }

    fn load(&self) -> Option<Arc<str>> {
        self.load_unless(&crate::priority::preparation_cancelled)
    }

    fn load_unless(&self, cancelled: &dyn Fn() -> bool) -> Option<Arc<str>> {
        if cancelled() {
            return None;
        }
        let mut payload = vec![0; self.len];
        {
            let mut file = self.file.lock().ok()?;
            file.seek(SeekFrom::Start(RECORD_HEADER_BYTES as u64))
                .ok()?;
            file.read_exact(&mut payload).ok()?;
        }
        let mut digest = webkit_artifact_digest_prefix();
        digest.update(&payload);
        if digest.finalize().as_slice() != self.artifact_digest {
            return None;
        }
        let (encoded, blocking_entries) =
            validate_canonical_webkit_payload(&payload, self.rule_count, cancelled)?;
        (u64::try_from(blocking_entries).ok()? == self.blocking_entries).then_some(encoded)
    }
}

#[cfg(feature = "webkit")]
fn webkit_artifact_digest_prefix() -> Sha256 {
    let mut digest = Sha256::new();
    digest.update(WEBKIT_DIGEST_DOMAIN);
    digest.update(WEBKIT_ARTIFACT_FORMAT_VERSION.to_be_bytes());
    digest
}

#[cfg(feature = "runtime")]
fn checked_pair<A: Send, B>(
    parallel: bool,
    name: &'static str,
    first: impl FnOnce() -> Option<A> + Send,
    rest: impl FnOnce() -> Result<Option<B>, CacheError> + std::panic::UnwindSafe,
) -> Result<Option<(A, B)>, CacheError> {
    if !parallel {
        let Some(a) = first() else { return Ok(None) };
        return Ok(rest()?.map(|b| (a, b)));
    }
    std::thread::scope(|scope| {
        let stop = crate::priority::current_stop();
        let helper = std::thread::Builder::new()
            .name(name.into())
            .spawn_scoped(scope, move || crate::priority::with_stop(stop, first))
            .map_err(|_| CacheError::Decoder)?;
        let later = std::panic::catch_unwind(rest);
        // Join before propagating any error. An earlier miss still takes
        // precedence over a later failure, including a panic.
        let Some(a) = helper
            .join()
            .unwrap_or_else(|p| std::panic::resume_unwind(p))
        else {
            return Ok(None);
        };
        let later = later.unwrap_or_else(|p| std::panic::resume_unwind(p))?;
        Ok(later.map(|b| (a, b)))
    })
}

// Two helpers at most. Runtime records check the program first, then
// selectors and controls, then the matchers on the original worker.
#[cfg(feature = "runtime")]
fn decode_parts<P: Send, S: Send, M>(
    parallel: bool,
    program: impl FnOnce() -> Option<P> + Send,
    selectors: impl FnOnce() -> Option<S> + Send + std::panic::UnwindSafe,
    matchers: impl FnOnce() -> Option<M> + std::panic::UnwindSafe,
) -> Result<Option<(P, S, M)>, CacheError> {
    let parts = checked_pair(parallel, "zephium-blocker-scriptlets", program, || {
        checked_pair(parallel, "zephium-blocker-cosmetics", selectors, || {
            Ok(matchers())
        })
    })?;
    Ok(parts.map(|(program, (generic, rules))| (program, generic, rules)))
}

// The helper and browser validate independently and share the report pipe.
#[cfg(all(windows, feature = "measure", feature = "runtime"))]
pub(crate) fn decode_step(step: &str) {
    if std::env::var_os("ZEPHIUM_MEASURE_PAIR").is_some() {
        let process = if std::env::var_os("ZEPHIUM_SEED_ROOT").is_some() {
            "seed"
        } else {
            "browser"
        };
        println!("MEASURE {process}_{step}");
    }
}

#[cfg(feature = "runtime")]
fn validate_payload(
    record: DecodedRecord<'_>,
    limits: CompileLimits,
    parallel: bool,
) -> Result<Option<LoadedArtifact>, CacheError> {
    // WebKit records stream through `load_webkit_record` instead.
    if record.target != CompileTarget::Runtime
        || !coverage_within_limits(record.coverage, limits)
        || record.rule_count != 0
        || record.native_digest != [0; 32]
        || record.coverage.platform_attribution_approximated_rules != 0
    {
        return Ok(None);
    }
    #[cfg(all(windows, feature = "measure"))]
    decode_step("record");
    let matchers = || decode_matchers(&record, limits);
    let live = crate::cosmetics::reuse_live_policy(record.cosmetics);
    let (cosmetics, (engine, navigation)) = if record.cosmetics.is_empty() || live.is_some() {
        let Ok(prepared) = live
            .map(|policy| PreparedCosmetics::new(policy, record.target))
            .transpose()
        else {
            return Ok(None);
        };
        let Some(rules) = matchers() else {
            return Ok(None);
        };
        (prepared, rules)
    } else {
        let Ok(decode) = crate::cosmetics::CosmeticDecoder::parse(Cow::Borrowed(record.cosmetics))
        else {
            return Ok(None);
        };
        let Some((program, generic, rules)) = decode_parts(
            parallel,
            || decode.program(),
            || decode.selectors(),
            matchers,
        )?
        else {
            return Ok(None);
        };
        let Ok(prepared) = decode.finish(program, generic, record.target) else {
            return Ok(None);
        };
        (Some(prepared), rules)
    };
    Ok(Some(LoadedArtifact::Runtime {
        digest: ContentRuleDigest::from_bytes(record.policy_digest),
        coverage: record.coverage,
        rules: Box::new(CachedRuntimeRules::new(engine, limits)),
        cosmetics,
        navigation,
    }))
}

#[cfg(feature = "runtime")]
fn decode_matchers(
    record: &DecodedRecord<'_>,
    limits: CompileLimits,
) -> Option<(adblock::Engine, Option<Box<CachedRuntimeRules>>)> {
    // The lists' matcher leaves the badware list's blocks to the kept
    // navigation matcher, and the coverage counts both.
    let navigation = decode_navigation(record.navigation, limits)?;
    let mut engine = adblock::Engine::default();
    engine.deserialize(record.payload).ok()?;
    let (blocking_entries, _) =
        prepare_and_validate_runtime_engine(&engine, limits, navigation.is_none()).ok()?;
    let blocking_entries =
        blocking_entries.checked_add(navigation.as_ref().map_or(0, |(_, entries)| *entries))?;
    if u64::try_from(blocking_entries).ok()? != record.coverage.blocking_rule_entries {
        return None;
    }
    #[cfg(all(windows, feature = "measure"))]
    decode_step("matchers");
    Some((engine, navigation.map(|(rules, _)| rules)))
}

#[cfg(not(feature = "runtime"))]
fn validate_payload(
    _record: DecodedRecord<'_>,
    _limits: CompileLimits,
    _parallel: bool,
) -> Result<Option<LoadedArtifact>, CacheError> {
    Ok(None)
}

fn coverage_within_limits(coverage: ContentRuleCoverage, limits: CompileLimits) -> bool {
    coverage.is_consistent()
        && coverage.has_blocking_entries()
        && coverage.source_rules <= limits.max_rules() as u64
        && coverage.accepted_rules <= limits.max_rules() as u64
        && coverage.rejected_rules <= limits.max_rules() as u64
        && coverage.blocking_rule_entries <= (limits.max_rules() as u64).saturating_mul(2)
}

fn coverage_values(coverage: ContentRuleCoverage) -> [u64; COVERAGE_FIELD_COUNT] {
    [
        coverage.source_rules,
        coverage.accepted_rules,
        coverage.rejected_rules,
        coverage.platform_omitted_rules,
        coverage.platform_approximated_rules,
        coverage.platform_resource_approximated_rules,
        coverage.platform_source_kind_approximated_rules,
        coverage.platform_attribution_approximated_rules,
        coverage.blocking_rule_entries,
    ]
}

fn coverage_from_values(values: [u64; COVERAGE_FIELD_COUNT]) -> Option<ContentRuleCoverage> {
    let coverage = ContentRuleCoverage {
        source_rules: values[0],
        accepted_rules: values[1],
        rejected_rules: values[2],
        platform_omitted_rules: values[3],
        platform_approximated_rules: values[4],
        platform_resource_approximated_rules: values[5],
        platform_source_kind_approximated_rules: values[6],
        platform_attribution_approximated_rules: values[7],
        blocking_rule_entries: values[8],
    };
    (coverage.is_consistent() && coverage.has_blocking_entries()).then_some(coverage)
}

fn limit_values(limits: CompileLimits) -> [usize; 10] {
    [
        limits.max_sources(),
        limits.max_source_bytes(),
        limits.max_total_source_bytes(),
        limits.max_line_bytes(),
        limits.max_rules(),
        limits.max_physical_lines(),
        limits.max_webkit_rules(),
        limits.max_webkit_json_bytes(),
        limits.max_request_url_bytes(),
        limits.max_source_url_bytes(),
    ]
}

const fn target_tag(target: CompileTarget) -> u8 {
    match target {
        CompileTarget::Runtime => 1,
        CompileTarget::WebKit => 2,
    }
}

const fn target_from_tag(tag: u8) -> Option<CompileTarget> {
    match tag {
        1 => Some(CompileTarget::Runtime),
        2 => Some(CompileTarget::WebKit),
        _ => None,
    }
}

const fn payload_limit(target: CompileTarget) -> usize {
    match target {
        CompileTarget::Runtime => MAX_RUNTIME_PAYLOAD_BYTES,
        CompileTarget::WebKit => MAX_WEBKIT_PAYLOAD_BYTES,
    }
}

/// The largest record of `target` the reader admits: every section the
/// writer may store, the badware matcher's included.
const fn max_record_bytes(target: CompileTarget) -> usize {
    RECORD_HEADER_BYTES
        + payload_limit(target)
        + MAX_COSMETIC_PAYLOAD_BYTES
        + MAX_NAVIGATION_PAYLOAD_BYTES
        + RECORD_CHECKSUM_BYTES
}

const fn target_for_payload(payload: &ContentRulesPayload) -> CompileTarget {
    match payload {
        ContentRulesPayload::Runtime(_) => CompileTarget::Runtime,
        ContentRulesPayload::Declarative { .. } | ContentRulesPayload::AllowAll => {
            CompileTarget::WebKit
        }
    }
}

struct RecordReader<'a> {
    bytes: &'a [u8],
    position: usize,
}

impl<'a> RecordReader<'a> {
    const fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, position: 0 }
    }

    fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
        let end = self.position.checked_add(N)?;
        let value = self.bytes.get(self.position..end)?.try_into().ok()?;
        self.position = end;
        Some(value)
    }

    fn slice(&mut self, len: usize) -> Option<&'a [u8]> {
        let end = self.position.checked_add(len)?;
        let value = self.bytes.get(self.position..end)?;
        self.position = end;
        Some(value)
    }

    fn u8(&mut self) -> Option<u8> {
        Some(self.take::<1>()?[0])
    }

    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_be_bytes(self.take()?))
    }

    fn u64(&mut self) -> Option<u64> {
        Some(u64::from_be_bytes(self.take()?))
    }

    const fn remaining(&self) -> usize {
        self.bytes.len().saturating_sub(self.position)
    }
}

fn prepare_private_root(root: &Path) -> Result<(), CacheError> {
    if !root.is_absolute() || root.file_name().is_none() {
        return Err(CacheError::Unsafe);
    }
    match fs::symlink_metadata(root) {
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            let parent = root.parent().ok_or(CacheError::Unsafe)?;
            validate_directory_chain(parent, false)?;
            #[allow(unused_mut)]
            let mut builder = fs::DirBuilder::new();
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                builder.mode(0o700);
            }
            builder.create(root).map_err(|_| CacheError::Io)?;
        }
        Err(_) => return Err(CacheError::Io),
    }
    validate_directory_chain(root, true)
}

fn validate_directory_chain(path: &Path, private_leaf: bool) -> Result<(), CacheError> {
    for current in path.ancestors().collect::<Vec<_>>().into_iter().rev() {
        if current.as_os_str().is_empty() {
            continue;
        }
        let metadata = fs::symlink_metadata(current).map_err(|_| CacheError::Unsafe)?;
        if !metadata.is_dir() || metadata.file_type().is_symlink() {
            return Err(CacheError::Unsafe);
        }
        validate_directory_security(current, &metadata, private_leaf && current == path)?;
    }
    Ok(())
}

#[cfg(unix)]
fn validate_directory_security(
    _path: &Path,
    metadata: &fs::Metadata,
    private_leaf: bool,
) -> Result<(), CacheError> {
    use std::os::unix::fs::MetadataExt;

    let owner = metadata.uid();
    let current_user = rustix::process::geteuid().as_raw();
    let mode = metadata.mode();
    if owner != 0 && owner != current_user {
        return Err(CacheError::Unsafe);
    }
    if private_leaf {
        if owner != current_user || mode & 0o077 != 0 {
            return Err(CacheError::Unsafe);
        }
    } else if mode & 0o022 != 0 && (owner != 0 || mode & 0o1000 == 0) {
        return Err(CacheError::Unsafe);
    }
    Ok(())
}

#[cfg(target_os = "windows")]
fn validate_directory_security(
    path: &Path,
    metadata: &fs::Metadata,
    private_leaf: bool,
) -> Result<(), CacheError> {
    use std::os::windows::fs::MetadataExt;

    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(CacheError::Unsafe);
    }
    if private_leaf && !windows_private_directory_acl(path) {
        return Err(CacheError::Unsafe);
    }
    Ok(())
}

#[cfg(target_os = "windows")]
#[allow(unsafe_code)]
fn windows_private_directory_acl(path: &Path) -> bool {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows::core::{BOOL, PCWSTR};
    use windows::Win32::Foundation::{GENERIC_ALL, GENERIC_WRITE, HANDLE};
    use windows::Win32::Security::{
        GetAce, GetFileSecurityW, GetLengthSid, GetSecurityDescriptorDacl,
        GetSecurityDescriptorOwner, GetTokenInformation, IsValidSid, TokenUser, ACCESS_ALLOWED_ACE,
        ACE_HEADER, ACL, DACL_SECURITY_INFORMATION, OWNER_SECURITY_INFORMATION,
        PSECURITY_DESCRIPTOR, PSID, TOKEN_QUERY, TOKEN_USER,
    };
    use windows::Win32::Storage::FileSystem::{
        DELETE, FILE_APPEND_DATA, FILE_DELETE_CHILD, FILE_WRITE_ATTRIBUTES, FILE_WRITE_DATA,
        FILE_WRITE_EA, WRITE_DAC, WRITE_OWNER,
    };
    use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    const MAX_SECURITY_DESCRIPTOR_BYTES: u32 = 128 * 1024;
    const MAX_TOKEN_INFORMATION_BYTES: u32 = 64 * 1024;
    const ACCESS_ALLOWED_ACE_TYPE: u8 = 0;
    const ACCESS_DENIED_ACE_TYPE: u8 = 1;

    let wide_path: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let requested = OWNER_SECURITY_INFORMATION.0 | DACL_SECURITY_INFORMATION.0;
    let mut descriptor_bytes = 0u32;
    // SAFETY: the NUL-terminated path is live for both synchronous calls. A
    // null first buffer is the documented size-query form.
    unsafe {
        let _ = GetFileSecurityW(
            PCWSTR(wide_path.as_ptr()),
            requested,
            None,
            0,
            &raw mut descriptor_bytes,
        );
    }
    if descriptor_bytes == 0 || descriptor_bytes > MAX_SECURITY_DESCRIPTOR_BYTES {
        return false;
    }
    let descriptor_words = usize::try_from(descriptor_bytes)
        .ok()
        .and_then(|bytes| bytes.checked_add(std::mem::size_of::<usize>() - 1))
        .map(|bytes| bytes / std::mem::size_of::<usize>());
    let Some(descriptor_words) = descriptor_words else {
        return false;
    };
    let mut descriptor = vec![0usize; descriptor_words];
    let descriptor_pointer = PSECURITY_DESCRIPTOR(descriptor.as_mut_ptr().cast());
    // SAFETY: the aligned buffer has at least `descriptor_bytes` writable
    // bytes and remains live while every pointer derived from it is used.
    if !unsafe {
        GetFileSecurityW(
            PCWSTR(wide_path.as_ptr()),
            requested,
            Some(descriptor_pointer),
            descriptor_bytes,
            &raw mut descriptor_bytes,
        )
        .as_bool()
    } {
        return false;
    }

    let mut token_handle = HANDLE::default();
    // SAFETY: the pseudo-process handle is valid and the output points to a
    // live HANDLE slot.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &raw mut token_handle) }.is_err()
        || token_handle.is_invalid()
    {
        return false;
    }
    // SAFETY: OpenProcessToken returned exclusive ownership of this handle.
    let token = unsafe { OwnedHandle::from_raw_handle(token_handle.0) };
    let token_handle = HANDLE(token.as_raw_handle());
    let mut token_bytes = 0u32;
    // SAFETY: the null-buffer call is the documented size query.
    let _ = unsafe { GetTokenInformation(token_handle, TokenUser, None, 0, &raw mut token_bytes) };
    if token_bytes < u32::try_from(std::mem::size_of::<TOKEN_USER>()).unwrap_or(u32::MAX)
        || token_bytes > MAX_TOKEN_INFORMATION_BYTES
    {
        return false;
    }
    let token_words = usize::try_from(token_bytes)
        .ok()
        .and_then(|bytes| bytes.checked_add(std::mem::size_of::<usize>() - 1))
        .map(|bytes| bytes / std::mem::size_of::<usize>());
    let Some(token_words) = token_words else {
        return false;
    };
    let mut token_information = vec![0usize; token_words];
    // SAFETY: the aligned token buffer has the exact capacity reported by
    // GetTokenInformation and remains live while its SID pointer is used.
    if unsafe {
        GetTokenInformation(
            token_handle,
            TokenUser,
            Some(token_information.as_mut_ptr().cast()),
            token_bytes,
            &raw mut token_bytes,
        )
    }
    .is_err()
    {
        return false;
    }
    // SAFETY: the successful TokenUser query returned at least TOKEN_USER.
    let current_user = unsafe { &*token_information.as_ptr().cast::<TOKEN_USER>() }
        .User
        .Sid;
    if !unsafe { IsValidSid(current_user).as_bool() } {
        return false;
    }

    let mut owner = PSID::default();
    let mut owner_defaulted = BOOL::default();
    // SAFETY: the descriptor buffer is valid and all output slots live for
    // the call. `owner` remains within that live descriptor afterwards.
    if unsafe {
        GetSecurityDescriptorOwner(descriptor_pointer, &raw mut owner, &raw mut owner_defaulted)
    }
    .is_err()
        || owner.is_invalid()
        || !unsafe { IsValidSid(owner).as_bool() }
        || !trusted_windows_cache_owner(owner, current_user, token_handle)
    {
        return false;
    }

    let mut dacl_present = BOOL::default();
    let mut dacl_defaulted = BOOL::default();
    let mut dacl: *mut ACL = std::ptr::null_mut();
    // A missing or null DACL grants full access and therefore cannot back a
    // private cache boundary.
    if unsafe {
        GetSecurityDescriptorDacl(
            descriptor_pointer,
            &raw mut dacl_present,
            &raw mut dacl,
            &raw mut dacl_defaulted,
        )
    }
    .is_err()
        || !dacl_present.as_bool()
        || dacl.is_null()
    {
        return false;
    }

    let mutation_rights = FILE_WRITE_DATA.0
        | FILE_APPEND_DATA.0
        | FILE_WRITE_EA.0
        | FILE_WRITE_ATTRIBUTES.0
        | FILE_DELETE_CHILD.0
        | DELETE.0
        | WRITE_DAC.0
        | WRITE_OWNER.0
        | GENERIC_WRITE.0
        | GENERIC_ALL.0;
    // SAFETY: `dacl` points into the live, kernel-validated descriptor.
    let ace_count = unsafe { (*dacl).AceCount };
    for index in 0..u32::from(ace_count) {
        let mut ace: *mut c_void = std::ptr::null_mut();
        // SAFETY: the index is within the ACL's declared ACE count and the
        // output pointer remains inside the live descriptor.
        if unsafe { GetAce(dacl, index, &raw mut ace) }.is_err() || ace.is_null() {
            return false;
        }
        // SAFETY: GetAce returned a valid ACE with at least an ACE_HEADER.
        let header = unsafe { &*ace.cast::<ACE_HEADER>() };
        if header.AceType == ACCESS_DENIED_ACE_TYPE {
            continue;
        }
        // Reject uncommon/callback/object allow forms instead of attempting
        // to reinterpret their variable layouts.
        if header.AceType != ACCESS_ALLOWED_ACE_TYPE
            || usize::from(header.AceSize) < std::mem::size_of::<ACCESS_ALLOWED_ACE>()
        {
            return false;
        }
        // SAFETY: the size check above proves the fixed ACCESS_ALLOWED_ACE
        // prefix, whose trailing SidStart begins the variable-length SID.
        let allowed = unsafe { &*ace.cast::<ACCESS_ALLOWED_ACE>() };
        if allowed.Mask & mutation_rights == 0 {
            continue;
        }
        let sid = PSID(std::ptr::addr_of!(allowed.SidStart).cast_mut().cast());
        if !unsafe { IsValidSid(sid).as_bool() } {
            return false;
        }
        // SAFETY: IsValidSid established that GetLengthSid may inspect `sid`.
        let sid_bytes = unsafe { GetLengthSid(sid) } as usize;
        let sid_offset = std::mem::offset_of!(ACCESS_ALLOWED_ACE, SidStart);
        if sid_offset
            .checked_add(sid_bytes)
            .is_none_or(|bytes| bytes > usize::from(header.AceSize))
            || !trusted_windows_cache_writer(sid, current_user)
        {
            return false;
        }
    }
    true
}

#[cfg(target_os = "windows")]
#[allow(unsafe_code)]
fn trusted_windows_cache_owner(
    owner: windows::Win32::Security::PSID,
    current_user: windows::Win32::Security::PSID,
    token: windows::Win32::Foundation::HANDLE,
) -> bool {
    use windows::Win32::Security::{
        EqualSid, GetTokenInformation, IsWellKnownSid, TokenElevation, WinBuiltinAdministratorsSid,
        TOKEN_ELEVATION,
    };

    // SAFETY: both SIDs were validated by the caller and remain live.
    if unsafe { EqualSid(owner, current_user) }.is_ok() {
        return true;
    }
    // Elevated tokens can create Administrators-owned directories by default.
    // The DACL still admits only the same trusted writers as user-owned roots.
    // SAFETY: owner remains a valid SID and token is a live query handle.
    if !unsafe { IsWellKnownSid(owner, WinBuiltinAdministratorsSid).as_bool() } {
        return false;
    }
    let mut elevation = TOKEN_ELEVATION::default();
    let mut bytes = 0;
    // SAFETY: the aligned output is sized for TokenElevation and lives for the call.
    unsafe {
        GetTokenInformation(
            token,
            TokenElevation,
            Some((&raw mut elevation).cast()),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &raw mut bytes,
        )
        .is_ok()
            && elevation.TokenIsElevated != 0
    }
}

#[cfg(target_os = "windows")]
#[allow(unsafe_code)]
fn trusted_windows_cache_writer(
    candidate: windows::Win32::Security::PSID,
    current_user: windows::Win32::Security::PSID,
) -> bool {
    use windows::Win32::Security::{
        CreateWellKnownSid, EqualSid, WinBuiltinAdministratorsSid, WinCreatorOwnerRightsSid,
        WinCreatorOwnerSid, WinLocalSystemSid, PSID, WELL_KNOWN_SID_TYPE,
    };

    // SAFETY: both SIDs were validated by the caller and remain live.
    if unsafe { EqualSid(candidate, current_user) }.is_ok() {
        return true;
    }
    [
        WinLocalSystemSid,
        WinBuiltinAdministratorsSid,
        WinCreatorOwnerSid,
        WinCreatorOwnerRightsSid,
    ]
    .into_iter()
    .any(|kind: WELL_KNOWN_SID_TYPE| {
        let mut storage = [0usize; 16];
        let mut bytes = u32::try_from(std::mem::size_of_val(&storage)).unwrap_or(u32::MAX);
        let trusted = PSID(storage.as_mut_ptr().cast());
        // SAFETY: the aligned storage is larger than SECURITY_MAX_SID_SIZE and
        // both SIDs remain live for the immediate comparison.
        unsafe {
            CreateWellKnownSid(kind, None, Some(trusted), &raw mut bytes).is_ok()
                && EqualSid(candidate, trusted).is_ok()
        }
    })
}

#[cfg(not(any(unix, target_os = "windows")))]
fn validate_directory_security(
    _path: &Path,
    _metadata: &fs::Metadata,
    _private_leaf: bool,
) -> Result<(), CacheError> {
    Err(CacheError::Unsafe)
}

fn open_and_lock(root: &Path) -> Result<File, CacheError> {
    let path = root.join(LOCK_FILE);
    if !path.try_exists().map_err(|_| CacheError::Io)? {
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let file = options.open(&path).map_err(|error| {
            if error.kind() == std::io::ErrorKind::AlreadyExists {
                CacheError::Unsafe
            } else {
                CacheError::Io
            }
        })?;
        file.sync_all().map_err(|_| CacheError::Io)?;
        drop(file);
        sync_directory(root)?;
    }
    let file = file_identity::open_verified_regular(&path).ok_or(CacheError::Unsafe)?;
    if !file_identity::try_lock_exclusive(&file) {
        return Err(CacheError::Unsafe);
    }
    validate_directory_chain(root, true)?;
    Ok(file)
}

fn read_bounded_regular(path: &Path, max_bytes: usize) -> Result<Option<Vec<u8>>, CacheError> {
    let mut file = match file_identity::open_verified_regular(path) {
        Some(file) => file,
        None => match fs::symlink_metadata(path) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            _ => return Err(CacheError::Unsafe),
        },
    };
    let metadata = file.metadata().map_err(|_| CacheError::Io)?;
    let length = usize::try_from(metadata.len()).map_err(|_| CacheError::Unsafe)?;
    if length == 0 || length > max_bytes {
        return Err(CacheError::Invalid);
    }
    let mut bytes = Vec::with_capacity(length);
    Read::by_ref(&mut file)
        .take((max_bytes as u64).saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|_| CacheError::Io)?;
    if bytes.len() != length || bytes.len() > max_bytes {
        return Err(CacheError::Invalid);
    }
    Ok(Some(bytes))
}

fn verify_optional_regular(path: &Path) -> Result<(), CacheError> {
    match file_identity::open_verified_regular(path) {
        Some(file) => {
            drop(file);
            Ok(())
        }
        None => match fs::symlink_metadata(path) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            _ => Err(CacheError::Unsafe),
        },
    }
}

fn write_new_private_file(path: &Path, bytes: &[u8]) -> Result<(), CacheError> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path).map_err(|_| CacheError::Io)?;
    file.write_all(bytes).map_err(|_| CacheError::Io)?;
    file.sync_all().map_err(|_| CacheError::Io)?;
    drop(file);
    file_identity::open_verified_regular(path).ok_or(CacheError::Unsafe)?;
    Ok(())
}

fn remove_verified_regular_if_present(path: &Path) -> Result<(), CacheError> {
    let Some(file) = (match file_identity::open_verified_regular(path) {
        Some(file) => Some(file),
        None => match fs::symlink_metadata(path) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            _ => return Err(CacheError::Unsafe),
        },
    }) else {
        return Ok(());
    };
    fs::remove_file(path).map_err(|_| CacheError::Io)?;
    drop(file);
    Ok(())
}

fn rename_verified(source: &Path, destination: &Path) -> Result<(), CacheError> {
    let source_file = file_identity::open_verified_regular(source).ok_or(CacheError::Unsafe)?;
    if destination.try_exists().map_err(|_| CacheError::Io)? {
        remove_verified_regular_if_present(destination)?;
    }
    atomic_rename(source, destination)?;
    let destination_file =
        file_identity::open_verified_regular(destination).ok_or(CacheError::Unsafe)?;
    if !file_identity::same_open_file_identity(&source_file, &destination_file) {
        return Err(CacheError::Unsafe);
    }
    Ok(())
}

#[cfg(unix)]
fn atomic_rename(source: &Path, destination: &Path) -> Result<(), CacheError> {
    fs::rename(source, destination).map_err(|_| CacheError::Io)
}

#[cfg(target_os = "windows")]
#[allow(unsafe_code)]
fn atomic_rename(source: &Path, destination: &Path) -> Result<(), CacheError> {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{
        MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
    };

    let source: Vec<u16> = source.as_os_str().encode_wide().chain(Some(0)).collect();
    let destination: Vec<u16> = destination
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect();
    // SAFETY: both UTF-16 buffers are NUL-terminated and live for the complete
    // synchronous call.
    unsafe {
        MoveFileExW(
            PCWSTR(source.as_ptr()),
            PCWSTR(destination.as_ptr()),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
        .map_err(|_| CacheError::Io)
    }
}

#[cfg(not(any(unix, target_os = "windows")))]
fn atomic_rename(_source: &Path, _destination: &Path) -> Result<(), CacheError> {
    Err(CacheError::Unsafe)
}

#[cfg(unix)]
fn sync_directory(path: &Path) -> Result<(), CacheError> {
    File::open(path)
        .and_then(|directory| directory.sync_all())
        .map_err(|_| CacheError::Io)
}

#[cfg(target_os = "windows")]
fn sync_directory(_path: &Path) -> Result<(), CacheError> {
    // Every rename uses MOVEFILE_WRITE_THROUGH and every payload is synced
    // before publication. Windows does not expose a portable directory fsync.
    Ok(())
}

#[cfg(not(any(unix, target_os = "windows")))]
fn sync_directory(_path: &Path) -> Result<(), CacheError> {
    Err(CacheError::Unsafe)
}

#[cfg(feature = "webkit")]
#[derive(serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct CachedWebKitRule {
    action: CachedWebKitAction,
    trigger: CachedWebKitTrigger,
}

#[cfg(feature = "webkit")]
#[derive(serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct CachedWebKitAction {
    #[serde(rename = "type")]
    typ: CachedWebKitActionType,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    selector: Option<String>,
}

#[cfg(feature = "webkit")]
#[derive(Clone, Copy, Eq, Hash, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "kebab-case")]
enum CachedWebKitActionType {
    Block,
    IgnorePreviousRules,
}

#[cfg(feature = "webkit")]
#[derive(serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
struct CachedWebKitTrigger {
    url_filter: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    url_filter_is_case_sensitive: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    if_domain: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    unless_domain: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    resource_type: Option<Vec<WebKitResourceType>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    load_type: Vec<CachedWebKitLoadType>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    if_top_url: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    unless_top_url: Option<Vec<String>>,
}

#[cfg(feature = "webkit")]
#[derive(Clone, Copy, Eq, Hash, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "kebab-case")]
enum CachedWebKitLoadType {
    FirstParty,
    ThirdParty,
}

#[cfg(feature = "webkit")]
fn validate_canonical_webkit_payload(
    payload: &[u8],
    expected_rules: usize,
    cancelled: &dyn Fn() -> bool,
) -> Option<(Arc<str>, usize)> {
    use serde::de::{Error, SeqAccess, Visitor};
    use std::io::Write;

    // Validate and compare one rule at a time. Rebuilding the whole rule tree
    // and another full JSON buffer caused large allocation peaks on warm hits.
    struct Rules<'a> {
        payload: &'a [u8],
        expected: usize,
        cancelled: &'a dyn Fn() -> bool,
    }
    impl<'de> Visitor<'de> for Rules<'_> {
        type Value = usize;
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("canonical WebKit network rules")
        }
        fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<usize, A::Error> {
            let mut writer = CanonicalComparison {
                bytes: self.payload,
                offset: 0,
            };
            writer.write_all(b"[").map_err(A::Error::custom)?;
            let mut count = 0usize;
            let mut blocking = 0usize;
            let mut exceptions = false;
            while let Some(rule) = seq.next_element::<CachedWebKitRule>()? {
                if (self.cancelled)() {
                    return Err(A::Error::custom("validation cancelled"));
                }
                if count >= self.expected || !valid_cached_webkit_rule(&rule) {
                    return Err(A::Error::custom("invalid cached rule"));
                }
                match rule.action.typ {
                    CachedWebKitActionType::Block if !exceptions => blocking += 1,
                    CachedWebKitActionType::Block => {
                        return Err(A::Error::custom("block after exception"))
                    }
                    CachedWebKitActionType::IgnorePreviousRules => exceptions = true,
                }
                if count != 0 {
                    writer.write_all(b",").map_err(A::Error::custom)?;
                }
                serde_json::to_writer(&mut writer, &rule).map_err(A::Error::custom)?;
                count += 1;
            }
            writer.write_all(b"]").map_err(A::Error::custom)?;
            if count != self.expected || blocking == 0 || writer.offset != self.payload.len() {
                return Err(A::Error::custom("invalid cached rule count or encoding"));
            }
            Ok(blocking)
        }
    }
    let mut decoder = serde_json::Deserializer::from_slice(payload);
    let blocking = serde::Deserializer::deserialize_seq(
        &mut decoder,
        Rules {
            payload,
            expected: expected_rules,
            cancelled,
        },
    )
    .ok()?;
    decoder.end().ok()?;
    Some((Arc::from(std::str::from_utf8(payload).ok()?), blocking))
}

/// Compare the canonical serialization in place without building a second record.
pub(crate) fn canonical_json(bytes: &[u8], value: &impl serde::Serialize) -> bool {
    let mut writer = CanonicalComparison { bytes, offset: 0 };
    serde_json::to_writer(&mut writer, value).is_ok() && writer.offset == bytes.len()
}

struct CanonicalComparison<'a> {
    bytes: &'a [u8],
    offset: usize,
}
impl std::io::Write for CanonicalComparison<'_> {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        let end = self
            .offset
            .checked_add(bytes.len())
            .ok_or_else(|| std::io::Error::other("encoding overflow"))?;
        if self.bytes.get(self.offset..end) != Some(bytes) {
            return Err(std::io::Error::other("noncanonical cached encoding"));
        }
        self.offset = end;
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[cfg(feature = "webkit")]
fn valid_cached_webkit_rule(rule: &CachedWebKitRule) -> bool {
    const MAX_URL_FILTER_BYTES: usize = 8 * 1024;
    const MAX_PREDICATES_PER_FIELD: usize = 8 * 1024;
    !(rule.action.selector.is_some()
        || rule.trigger.url_filter.is_empty()
        || rule.trigger.url_filter.len() > MAX_URL_FILTER_BYTES
        || !rule.trigger.url_filter.is_ascii()
        || (rule.trigger.if_domain.is_some() && rule.trigger.unless_domain.is_some())
        || (rule.trigger.if_top_url.is_some() && rule.trigger.unless_top_url.is_some())
        || !valid_string_predicates(
            rule.trigger.if_domain.as_deref(),
            MAX_PREDICATES_PER_FIELD,
            255,
        )
        || !valid_string_predicates(
            rule.trigger.unless_domain.as_deref(),
            MAX_PREDICATES_PER_FIELD,
            255,
        )
        || !valid_string_predicates(
            rule.trigger.if_top_url.as_deref(),
            MAX_PREDICATES_PER_FIELD,
            MAX_URL_FILTER_BYTES,
        )
        || !valid_string_predicates(
            rule.trigger.unless_top_url.as_deref(),
            MAX_PREDICATES_PER_FIELD,
            MAX_URL_FILTER_BYTES,
        )
        || !unique_bounded(
            rule.trigger.resource_type.as_deref(),
            WebKitResourceType::COUNT,
        )
        || (!rule.trigger.load_type.is_empty()
            && !unique_bounded(Some(&rule.trigger.load_type), 2)))
}

#[cfg(feature = "webkit")]
fn valid_string_predicates(values: Option<&[String]>, max_count: usize, max_bytes: usize) -> bool {
    let Some(values) = values else {
        return true;
    };
    if values.is_empty() || values.len() > max_count {
        return false;
    }
    let mut unique = HashSet::with_capacity(values.len());
    values.iter().all(|value| {
        !value.is_empty()
            && value.len() <= max_bytes
            && value.is_ascii()
            && unique.insert(value.as_str())
    })
}

#[cfg(feature = "webkit")]
fn unique_bounded<T: Eq + std::hash::Hash>(values: Option<&[T]>, max_count: usize) -> bool {
    let Some(values) = values else {
        return true;
    };
    if values.is_empty() || values.len() > max_count {
        return false;
    }
    let mut unique = HashSet::with_capacity(values.len());
    values.iter().all(|value| unique.insert(value))
}

#[cfg(all(
    test,
    any(
        all(target_os = "windows", feature = "runtime"),
        all(not(target_os = "windows"), feature = "webkit")
    )
))]
pub(crate) fn private_test_root() -> tempfile::TempDir {
    tests::private_root()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(any(
        all(windows, feature = "runtime"),
        all(not(windows), feature = "webkit")
    ))]
    #[test]
    fn cancelled_compile_keeps_the_last_verified_cache() {
        use crate::{
            BlockerCompileFailure, PolicyCatalog, PolicySource, SourceFormat, SourceId,
            StaticPolicyCatalog,
        };
        use std::sync::{atomic::AtomicBool, Arc};
        let root = private_root();
        let config = CompiledArtifactCacheConfig::new(root.path()).unwrap();
        let catalog = |rule: &'static str| {
            PolicyCatalog::eager(
                StaticPolicyCatalog::new(vec![PolicySource::new(
                    SourceId::new("maintained").unwrap(),
                    SourceFormat::Standard,
                    Arc::from(rule),
                )])
                .unwrap(),
            )
        };
        let good = catalog("||ads.example^");
        let (record, _) = good.compiled_record().unwrap();
        assert!(config.seed_if_empty(record.as_slice()));
        let cache = PersistentArtifactCache::open(&config).unwrap();
        let next = catalog("||track.example^");
        let (candidate, _) = next.compiled_record().unwrap();
        let cancelled = Arc::new(AtomicBool::new(true));
        crate::priority::with_stop(Some(cancelled), || {
            assert!(matches!(
                next.compiled_record(),
                Err(BlockerCompileFailure::Internal)
            ));
            assert!(cache
                .persist_record(&candidate, crate::cache::PersistFault::None)
                .is_err());
        });
        assert!(!root.path().join("stage.bin").exists());
        assert_eq!(
            std::fs::read(root.path().join("current.bin")).unwrap(),
            record
        );
    }

    #[test]
    fn a_record_the_writer_accepts_is_one_the_reader_admits() {
        for target in [CompileTarget::Runtime, CompileTarget::WebKit] {
            let fullest = RECORD_HEADER_BYTES
                + payload_limit(target)
                + MAX_COSMETIC_PAYLOAD_BYTES
                + MAX_NAVIGATION_PAYLOAD_BYTES
                + RECORD_CHECKSUM_BYTES;
            assert!(fullest <= max_record_bytes(target), "{target:?}");
        }
    }

    #[test]
    fn a_new_policy_format_misses_the_cache_and_retries_rejected_packages() {
        let limits = CompileLimits::default();
        let older = POLICY_FORMAT_VERSION - 1;
        for target in [CompileTarget::Runtime, CompileTarget::WebKit] {
            let key = |prefix: Sha256| prefix.finalize();
            assert_eq!(
                key(cache_key_prefix(target, limits)),
                key(cache_key_prefix_for(POLICY_FORMAT_VERSION, target, limits))
            );
            assert_ne!(
                key(cache_key_prefix(target, limits)),
                key(cache_key_prefix_for(older, target, limits)),
                "{target:?}"
            );
        }
        assert_eq!(
            crate::compiler_policy_fingerprint(),
            crate::policy_fingerprint(POLICY_FORMAT_VERSION)
        );
        assert_ne!(
            crate::compiler_policy_fingerprint(),
            crate::policy_fingerprint(older)
        );
    }

    pub(super) fn private_root() -> tempfile::TempDir {
        // macOS exposes `/var` through an OS-managed symlink; cache admission
        // intentionally rejects every symlink in the path chain. Keeping test
        // roots below the checked-out workspace exercises the real invariant.
        let root = tempfile::tempdir_in(std::env::current_dir().unwrap()).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(root.path(), fs::Permissions::from_mode(0o700)).unwrap();
        }
        #[cfg(windows)]
        set_windows_root_security(root.path(), false, false);
        root
    }

    #[cfg(windows)]
    #[allow(unsafe_code)]
    fn set_windows_root_security(path: &Path, administrator_owner: bool, public_writer: bool) {
        use std::os::windows::ffi::OsStrExt;
        use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
        use windows::core::PCWSTR;
        use windows::Win32::Foundation::HANDLE;
        use windows::Win32::Security::{
            AddAccessAllowedAceEx, CreateWellKnownSid, GetTokenInformation, InitializeAcl,
            InitializeSecurityDescriptor, SetFileSecurityW, SetSecurityDescriptorDacl,
            SetSecurityDescriptorOwner, TokenUser, WinBuiltinAdministratorsSid, WinLocalSystemSid,
            WinWorldSid, ACL, ACL_REVISION, CONTAINER_INHERIT_ACE, DACL_SECURITY_INFORMATION,
            OBJECT_INHERIT_ACE, OWNER_SECURITY_INFORMATION, PROTECTED_DACL_SECURITY_INFORMATION,
            PSECURITY_DESCRIPTOR, PSID, SECURITY_DESCRIPTOR, TOKEN_QUERY, TOKEN_USER,
        };
        use windows::Win32::Storage::FileSystem::FILE_ALL_ACCESS;
        use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

        let mut token = HANDLE::default();
        // SAFETY: all API outputs below use aligned storage of the declared size;
        // SIDs, ACL and descriptor stay alive until SetFileSecurityW returns.
        unsafe {
            OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &raw mut token).unwrap();
            let token = OwnedHandle::from_raw_handle(token.0);
            let mut user = [0usize; 128];
            let mut bytes = 0;
            GetTokenInformation(
                HANDLE(token.as_raw_handle()),
                TokenUser,
                Some(user.as_mut_ptr().cast()),
                std::mem::size_of_val(&user) as u32,
                &raw mut bytes,
            )
            .unwrap();
            let user_sid = (*user.as_ptr().cast::<TOKEN_USER>()).User.Sid;
            let mut known = [[0usize; 16]; 3];
            for (storage, kind) in
                known
                    .iter_mut()
                    .zip([WinBuiltinAdministratorsSid, WinLocalSystemSid, WinWorldSid])
            {
                let mut bytes = std::mem::size_of_val(storage) as u32;
                CreateWellKnownSid(
                    kind,
                    None,
                    Some(PSID(storage.as_mut_ptr().cast())),
                    &raw mut bytes,
                )
                .unwrap();
            }
            let mut acl = [0usize; 128];
            let acl_ptr = acl.as_mut_ptr().cast::<ACL>();
            InitializeAcl(acl_ptr, std::mem::size_of_val(&acl) as u32, ACL_REVISION).unwrap();
            for sid in [
                user_sid,
                PSID(known[0].as_mut_ptr().cast()),
                PSID(known[1].as_mut_ptr().cast()),
            ]
            .into_iter()
            .chain(public_writer.then_some(PSID(known[2].as_mut_ptr().cast())))
            {
                AddAccessAllowedAceEx(
                    acl_ptr,
                    ACL_REVISION,
                    CONTAINER_INHERIT_ACE | OBJECT_INHERIT_ACE,
                    FILE_ALL_ACCESS.0,
                    sid,
                )
                .unwrap();
            }
            let mut descriptor = SECURITY_DESCRIPTOR::default();
            let descriptor = PSECURITY_DESCRIPTOR((&raw mut descriptor).cast());
            InitializeSecurityDescriptor(descriptor, 1).unwrap();
            SetSecurityDescriptorOwner(
                descriptor,
                Some(if administrator_owner {
                    PSID(known[0].as_mut_ptr().cast())
                } else {
                    user_sid
                }),
                false,
            )
            .unwrap();
            SetSecurityDescriptorDacl(descriptor, true, Some(acl_ptr), false).unwrap();
            let path: Vec<_> = path.as_os_str().encode_wide().chain(Some(0)).collect();
            assert!(SetFileSecurityW(
                PCWSTR(path.as_ptr()),
                OWNER_SECURITY_INFORMATION
                    | DACL_SECURITY_INFORMATION
                    | PROTECTED_DACL_SECURITY_INFORMATION,
                descriptor,
            )
            .as_bool());
        }
    }

    #[cfg(windows)]
    #[test]
    fn windows_cache_rejects_public_writers() {
        let root = private_root();
        let config = CompiledArtifactCacheConfig::new(root.path()).unwrap();
        assert!(PersistentArtifactCache::open(&config).is_ok());
        set_windows_root_security(root.path(), false, true);
        assert!(matches!(
            PersistentArtifactCache::open(&config),
            Err(CacheError::Unsafe)
        ));
    }

    #[cfg(windows)]
    #[test]
    #[allow(unsafe_code)]
    fn windows_cache_accepts_administrator_owner_only_when_elevated() {
        use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
        use windows::Win32::Foundation::HANDLE;
        use windows::Win32::Security::{
            CreateWellKnownSid, GetTokenInformation, TokenElevation, WinBuiltinAdministratorsSid,
            WinWorldSid, PSID, TOKEN_ELEVATION, TOKEN_QUERY,
        };
        use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

        let root = private_root();
        let mut token = HANDLE::default();
        let mut admin = [0usize; 16];
        let mut world = [0usize; 16];
        // SAFETY: every output uses aligned, correctly sized live storage.
        let elevated = unsafe {
            OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &raw mut token).unwrap();
            let token = OwnedHandle::from_raw_handle(token.0);
            let token = HANDLE(token.as_raw_handle());
            for (storage, kind) in [
                (&mut admin, WinBuiltinAdministratorsSid),
                (&mut world, WinWorldSid),
            ] {
                let mut bytes = std::mem::size_of_val(storage) as u32;
                CreateWellKnownSid(
                    kind,
                    None,
                    Some(PSID(storage.as_mut_ptr().cast())),
                    &raw mut bytes,
                )
                .unwrap();
            }
            let mut elevation = TOKEN_ELEVATION::default();
            let mut bytes = 0;
            GetTokenInformation(
                token,
                TokenElevation,
                Some((&raw mut elevation).cast()),
                std::mem::size_of_val(&elevation) as u32,
                &raw mut bytes,
            )
            .unwrap();
            let admin = PSID(admin.as_mut_ptr().cast());
            let world = PSID(world.as_mut_ptr().cast());
            assert_eq!(
                trusted_windows_cache_owner(admin, world, token),
                elevation.TokenIsElevated != 0
            );
            assert!(!trusted_windows_cache_owner(world, admin, token));
            assert!(!trusted_windows_cache_owner(
                admin,
                world,
                HANDLE::default()
            ));
            elevation.TokenIsElevated != 0
        };
        if elevated {
            set_windows_root_security(root.path(), true, false);
            let config = CompiledArtifactCacheConfig::new(root.path()).unwrap();
            assert!(PersistentArtifactCache::open(&config).is_ok());
            set_windows_root_security(root.path(), true, true);
            assert!(matches!(
                PersistentArtifactCache::open(&config),
                Err(CacheError::Unsafe)
            ));
        }
    }

    #[cfg(any(feature = "webkit", feature = "runtime"))]
    fn key(byte: u8) -> CacheKey {
        CacheKey([byte; 32])
    }

    #[cfg(feature = "webkit")]
    fn coverage() -> ContentRuleCoverage {
        ContentRuleCoverage {
            source_rules: 2,
            accepted_rules: 2,
            rejected_rules: 0,
            platform_omitted_rules: 0,
            platform_approximated_rules: 0,
            platform_resource_approximated_rules: 0,
            platform_source_kind_approximated_rules: 0,
            platform_attribution_approximated_rules: 0,
            blocking_rule_entries: 1,
        }
    }

    #[cfg(feature = "webkit")]
    fn load_webkit_bytes(
        record: &[u8],
        cache_key: CacheKey,
    ) -> (tempfile::TempDir, Option<LoadedArtifact>) {
        let root = private_root();
        let path = root.path().join(CURRENT_FILE);
        write_new_private_file(&path, record).unwrap();
        let loaded = load_webkit_record(&path, cache_key, CompileLimits::default(), true).unwrap();
        (root, loaded)
    }

    #[cfg(all(feature = "webkit", not(target_os = "linux")))]
    #[test]
    fn webkit_text_is_validated_only_when_read() {
        let payload = br#"[{"trigger":{"url-filter":".*"},"action":{"type":"block"}}]"#;
        let mut artifact = Sha256::new();
        artifact.update(WEBKIT_DIGEST_DOMAIN);
        artifact.update(WEBKIT_ARTIFACT_FORMAT_VERSION.to_be_bytes());
        artifact.update(payload);
        let record = encode_record(
            key(5),
            CompileTarget::WebKit,
            [5; 32],
            artifact.finalize(),
            coverage(),
            1,
            payload,
        )
        .unwrap();
        let (_root, loaded) = load_webkit_bytes(&record, key(5));
        let Some(LoadedArtifact::WebKit { encoded, .. }) = loaded else {
            panic!("an intact record must load without reading its text");
        };
        assert_eq!(encoded.len(), payload.len());
        assert!(encoded.load().is_none());
    }

    #[cfg(all(feature = "webkit", not(target_os = "linux")))]
    #[test]
    fn webkit_text_changed_on_disk_after_loading_is_refused() {
        let record = webkit_record(key(6), 6);
        let (root, loaded) = load_webkit_bytes(&record, key(6));
        let Some(LoadedArtifact::WebKit { encoded, .. }) = loaded else {
            panic!("WebKit record did not load");
        };
        let mut file = OpenOptions::new()
            .write(true)
            .open(root.path().join(CURRENT_FILE))
            .unwrap();
        file.seek(SeekFrom::Start(RECORD_HEADER_BYTES as u64 + 40))
            .unwrap();
        file.write_all(b"X").unwrap();
        drop(file);
        assert!(encoded.load().is_none());
    }

    #[cfg(feature = "webkit")]
    #[test]
    fn webkit_record_with_a_corrupt_checksum_is_skipped() {
        let mut record = webkit_record(key(7), 7);
        let last = record.len() - 1;
        record[last] ^= 1;
        let (_root, loaded) = load_webkit_bytes(&record, key(7));
        assert!(loaded.is_none());
    }

    #[cfg(feature = "webkit")]
    fn webkit_record(cache_key: CacheKey, policy: u8) -> Vec<u8> {
        let payload = br#"[{"action":{"type":"block"},"trigger":{"url-filter":"ads\\.invalid"}}]"#;
        let mut artifact = Sha256::new();
        artifact.update(WEBKIT_DIGEST_DOMAIN);
        artifact.update(WEBKIT_ARTIFACT_FORMAT_VERSION.to_be_bytes());
        artifact.update(payload);
        encode_record(
            cache_key,
            CompileTarget::WebKit,
            [policy; 32],
            artifact.finalize(),
            coverage(),
            1,
            payload,
        )
        .unwrap()
    }

    #[cfg(feature = "runtime")]
    fn runtime_record(cache_key: CacheKey) -> (Vec<u8>, ContentRuleCoverage) {
        let compiled = crate::Compiler::default()
            .compile(
                CompileTarget::Runtime,
                vec![crate::FilterSource::new(
                    crate::SourceId::new("cache-runtime").unwrap(),
                    crate::SourceFormat::Standard,
                    concat!("||ads.invalid^\n", "@@||allowed.invalid^\n").to_owned(),
                )],
            )
            .unwrap();
        let report = compiled.report();
        let coverage = ContentRuleCoverage {
            source_rules: report.candidate_rules() as u64,
            accepted_rules: report.accepted_rules() as u64,
            rejected_rules: report.rejected_rules() as u64,
            platform_omitted_rules: report.runtime_omitted_rules() as u64,
            platform_approximated_rules: report.runtime_approximated_rules() as u64,
            platform_resource_approximated_rules: report.runtime_resource_approximated_rules()
                as u64,
            platform_source_kind_approximated_rules: report.runtime_source_kind_approximated_rules()
                as u64,
            platform_attribution_approximated_rules: 0,
            blocking_rule_entries: report.native_blocking_rule_entries() as u64,
        };
        let payload = compiled.serialize_runtime_engine().unwrap();
        (
            encode_record(
                cache_key,
                CompileTarget::Runtime,
                *compiled.digest().as_bytes(),
                [0; 32],
                coverage,
                0,
                &payload,
            )
            .unwrap(),
            coverage,
        )
    }

    #[cfg(all(windows, feature = "runtime"))]
    #[test]
    fn release_preload_cannot_override_the_selected_catalog_or_changed_bytes() {
        let root = private_root();
        let target = CompileTarget::Runtime;
        let limits = crate::Compiler::default().limits();
        let manifest = [1; 32];
        let release = CacheKey::for_authenticated_catalog(target, limits, manifest);
        let update = CacheKey::for_authenticated_catalog(target, limits, [2; 32]);
        let (bytes, _) = runtime_record(release);
        let path = root.path().join(CURRENT_FILE);
        let prepare = || {
            let config = CompiledArtifactCacheConfig::new(root.path()).unwrap();
            fs::write(&path, &bytes).unwrap();
            config.preload_release(manifest, Arc::default())
        };
        let prepared = prepare();
        let cache = PersistentArtifactCache::open(&prepared).unwrap();
        let original = {
            let slot = prepared.startup.as_ref().unwrap().lock().unwrap();
            match &slot.as_ref().unwrap().decoded {
                Ok(Some(LoadedArtifact::Runtime { rules, .. })) => std::ptr::from_ref(&**rules),
                _ => panic!("missing release matcher"),
            }
        };
        match cache.load_with(release, target, limits, true).unwrap() {
            Some(LoadedArtifact::Runtime { rules, .. }) => {
                assert_eq!(original, std::ptr::from_ref(&*rules));
            }
            _ => panic!("missing release matcher"),
        }
        assert!(prepared.take_startup().is_none());
        drop(cache);

        let prepared = prepare();
        let cache = PersistentArtifactCache::open(&prepared).unwrap();
        assert!(cache
            .load_with(update, target, limits, true)
            .unwrap()
            .is_none());
        drop(cache);

        let prepared = prepare();
        // A rotation may also replace a record under the very same key.
        // Give the replacement a distinct policy digest and a valid checksum.
        let record = decode_record(&bytes, release, target).unwrap();
        let replacement = encode_record(
            release,
            target,
            [7; 32],
            [0; 32],
            record.coverage,
            0,
            record.payload,
        )
        .unwrap();
        fs::write(&path, replacement).unwrap();
        let cache = PersistentArtifactCache::open(&prepared).unwrap();
        assert!(matches!(
            cache.load_with(release, target, limits, true),
            Ok(Some(LoadedArtifact::Runtime { digest, .. })) if digest == ContentRuleDigest::from_bytes([7; 32])
        ));
        drop(cache);

        let prepared = prepare();
        let mut damaged = bytes.clone();
        damaged[RECORD_HEADER_BYTES] ^= 1;
        fs::write(&path, damaged).unwrap();
        let cache = PersistentArtifactCache::open(&prepared).unwrap();
        assert!(cache
            .load_with(release, target, limits, true)
            .unwrap()
            .is_none());
    }

    #[cfg(all(windows, feature = "runtime"))]
    #[test]
    fn release_preload_preserves_previous_record_fallback_and_decoder_failure() {
        let root = private_root();
        let target = CompileTarget::Runtime;
        let limits = crate::Compiler::default().limits();
        let key = |n| CacheKey::for_authenticated_catalog(target, limits, [n; 32]);
        let config = CompiledArtifactCacheConfig::new(root.path()).unwrap();
        let (bytes, _) = runtime_record(key(1));
        fs::write(root.path().join(CURRENT_FILE), bytes).unwrap();
        let (previous, _) = runtime_record(key(2));
        fs::write(root.path().join(PREVIOUS_FILE), previous).unwrap();
        let prepared = config.clone().preload_release([1; 32], Arc::default());
        let cache = PersistentArtifactCache::open(&prepared).unwrap();
        assert!(cache
            .load_with(key(2), target, limits, true)
            .unwrap()
            .is_some());
        assert!(prepared.take_startup().is_none());
        drop(cache);

        let prepared = config.preload_release([1; 32], Arc::default());
        prepared
            .startup
            .as_ref()
            .unwrap()
            .lock()
            .unwrap()
            .as_mut()
            .unwrap()
            .decoded = Err(CacheError::Decoder);
        let cache = PersistentArtifactCache::open(&prepared).unwrap();
        assert!(matches!(
            cache.load_with(key(1), target, limits, true),
            Err(CacheError::Decoder)
        ));
    }

    #[cfg(all(feature = "runtime", feature = "webkit"))]
    fn compiled_artifact(
        target: CompileTarget,
        source_id: &str,
    ) -> (CompiledRules, Arc<ContentRules>) {
        let compiled = crate::Compiler::default()
            .compile(
                target,
                vec![crate::FilterSource::new(
                    crate::SourceId::new(source_id).unwrap(),
                    crate::SourceFormat::Standard,
                    "||ads.zephium.invalid^$script".to_owned(),
                )],
            )
            .unwrap();
        let rules = crate::worker::adapt_rules(compiled.clone()).unwrap();
        (compiled, rules)
    }

    #[test]
    fn key_is_canonical_by_source_id_and_bound_to_every_input() {
        let limits = CompileLimits::default();
        let first = CacheKey::for_catalog(
            CompileTarget::WebKit,
            limits,
            [("z", 0, "one"), ("a", 1, "two")],
        );
        let reordered = CacheKey::for_catalog(
            CompileTarget::WebKit,
            limits,
            [("a", 1, "two"), ("z", 0, "one")],
        );
        let changed = CacheKey::for_catalog(
            CompileTarget::WebKit,
            limits,
            [("a", 1, "two"), ("z", 0, "three")],
        );
        assert_eq!(first, reordered);
        assert_ne!(first, changed);
        assert_ne!(
            first,
            CacheKey::for_catalog(
                CompileTarget::Runtime,
                limits,
                [("a", 1, "two"), ("z", 0, "one")],
            )
        );
    }

    #[cfg(all(feature = "runtime", feature = "webkit"))]
    #[test]
    fn a_record_keeps_the_badware_matcher_so_a_restart_reads_no_source() {
        let (navigation, _) = compiled_artifact(CompileTarget::Runtime, "ublock-badware");
        for (target, cache_key) in [
            (CompileTarget::Runtime, key(5)),
            (CompileTarget::WebKit, key(6)),
        ] {
            for kept in [None, Some(&navigation)] {
                // A runtime policy that keeps the badware matcher leaves that
                // list's blocks to it, and counts them.
                let (compiled, rules) = match (target, kept) {
                    (CompileTarget::Runtime, Some(navigation)) => {
                        let source = |id: &str| {
                            crate::FilterSource::new(
                                crate::SourceId::new(id).unwrap(),
                                crate::SourceFormat::Standard,
                                "||ads.zephium.invalid^$script".to_owned(),
                            )
                        };
                        let lists = crate::Compiler::default()
                            .with_badware_apart(true)
                            .compile(
                                CompileTarget::Runtime,
                                vec![source("cache-navigation"), source("ublock-badware")],
                            )
                            .unwrap();
                        let rules =
                            crate::worker::adapt_split_rules(lists.clone(), navigation.clone());
                        (lists, rules)
                    }
                    _ => compiled_artifact(target, "cache-navigation"),
                };
                let record = encode_compiled_record(cache_key, &compiled, &rules, kept).unwrap();
                let loaded_navigation = match target {
                    CompileTarget::Runtime => {
                        let decoded = decode_record(&record, cache_key, target).unwrap();
                        match validate_payload(decoded, CompileLimits::default(), true).unwrap() {
                            Some(LoadedArtifact::Runtime { navigation, .. }) => navigation,
                            _ => panic!("runtime record did not load"),
                        }
                    }
                    CompileTarget::WebKit => match load_webkit_bytes(&record, cache_key).1 {
                        Some(LoadedArtifact::WebKit { navigation, .. }) => navigation,
                        _ => panic!("WebKit record did not load"),
                    },
                };
                assert_eq!(loaded_navigation.is_some(), kept.is_some(), "{target:?}");
            }
        }
        // A WebKit artifact is never kept as the navigation matcher.
        let (compiled, rules) = compiled_artifact(CompileTarget::WebKit, "cache-navigation");
        assert!(encode_compiled_record(key(7), &compiled, &rules, Some(&compiled)).is_none());
    }

    #[cfg(all(feature = "runtime", feature = "webkit"))]
    #[test]
    fn encoded_records_have_one_exact_version_header_and_round_trip() {
        for (target, source_id, cache_key) in [
            (CompileTarget::Runtime, "cache-runtime-round-trip", key(1)),
            (CompileTarget::WebKit, "cache-webkit-round-trip", key(2)),
        ] {
            let (compiled, rules) = compiled_artifact(target, source_id);
            let record = encode_compiled_record(cache_key, &compiled, &rules, None).unwrap();

            assert_eq!(&record[..8], CACHE_MAGIC);
            assert_eq!(
                u32::from_be_bytes(record[8..12].try_into().unwrap()),
                CACHE_FORMAT_VERSION
            );
            assert_eq!(
                u32::from_be_bytes(record[12..16].try_into().unwrap()),
                POLICY_FORMAT_VERSION
            );
            assert_eq!(
                u32::from_be_bytes(record[16..20].try_into().unwrap()),
                WEBKIT_ARTIFACT_FORMAT_VERSION
            );
            assert_eq!(record[20], target_tag(target));

            let decoded = decode_record(&record, cache_key, target).unwrap();
            assert_eq!(decoded.target, target);
            assert_eq!(decoded.policy_digest, *compiled.digest().as_bytes());
            match target {
                CompileTarget::Runtime => {
                    assert!(validate_payload(decoded, CompileLimits::default(), true)
                        .unwrap()
                        .is_some());
                }
                CompileTarget::WebKit => {
                    let (_root, loaded) = load_webkit_bytes(&record, cache_key);
                    let Some(LoadedArtifact::WebKit { encoded, .. }) = loaded else {
                        panic!("WebKit record did not load");
                    };
                    assert!(encoded.load().is_some());
                }
            }
        }
    }

    #[cfg(all(feature = "runtime", feature = "webkit"))]
    #[test]
    fn cached_records_name_their_webkit_lists_for_the_native_store() {
        let root = private_root();
        let config = CompiledArtifactCacheConfig::new(root.path()).unwrap();
        assert!(config.cached_webkit_artifact_digests().is_empty());
        let first = compiled_artifact(CompileTarget::WebKit, "cache-webkit-named-first");
        let second = compiled_artifact(CompileTarget::WebKit, "cache-webkit-named-second");
        let cache = PersistentArtifactCache::open(&config).unwrap();
        cache.store(key(8), &first.0, &first.1, None).unwrap();
        cache.store(key(9), &second.0, &second.1, None).unwrap();
        let named = |rules: &ContentRules| match rules.payload() {
            ContentRulesPayload::Declarative {
                artifact_digest, ..
            } => *artifact_digest.as_bytes(),
            _ => panic!("WebKit artifact expected"),
        };
        // Both sources compile to the same WebKit rules: one list to keep.
        assert_eq!(named(&first.1), named(&second.1));
        assert_eq!(
            config.cached_webkit_artifact_digests(),
            vec![named(&second.1)]
        );
    }

    #[cfg(all(feature = "runtime", feature = "webkit"))]
    #[test]
    fn persistent_reopen_warm_hits_runtime_and_webkit_artifacts() {
        let root = private_root();
        let config = CompiledArtifactCacheConfig::new(root.path()).unwrap();
        let runtime = compiled_artifact(CompileTarget::Runtime, "cache-runtime-reopen");
        let webkit = compiled_artifact(CompileTarget::WebKit, "cache-webkit-reopen");
        let cache = PersistentArtifactCache::open(&config).unwrap();
        cache.store(key(3), &runtime.0, &runtime.1, None).unwrap();
        cache.store(key(4), &webkit.0, &webkit.1, None).unwrap();
        drop(cache);

        let reopened = PersistentArtifactCache::open(&config).unwrap();
        assert!(matches!(
            reopened
                .load(key(3), CompileTarget::Runtime, CompileLimits::default())
                .unwrap(),
            Some(LoadedArtifact::Runtime { .. })
        ));
        assert!(matches!(
            reopened
                .load(key(4), CompileTarget::WebKit, CompileLimits::default())
                .unwrap(),
            Some(LoadedArtifact::WebKit { .. })
        ));
    }

    #[cfg(feature = "webkit")]
    #[test]
    fn record_rejects_corruption_truncation_versions_and_cross_target_replay() {
        let record = webkit_record(key(1), 7);
        assert!(decode_record(&record, key(1), CompileTarget::WebKit).is_some());
        assert!(decode_record(&record, key(1), CompileTarget::Runtime).is_none());
        assert!(decode_record(&record, key(2), CompileTarget::WebKit).is_none());
        for length in [0, 1, RECORD_HEADER_BYTES, record.len() - 1] {
            assert!(decode_record(&record[..length], key(1), CompileTarget::WebKit).is_none());
        }
        let mut corrupt = record.clone();
        corrupt[RECORD_HEADER_BYTES] ^= 1;
        assert!(decode_record(&corrupt, key(1), CompileTarget::WebKit).is_none());
        let mut wrong_version = record;
        wrong_version[8..12].copy_from_slice(&(CACHE_FORMAT_VERSION + 1).to_be_bytes());
        let checksum: [u8; 32] = Sha256::digest(&wrong_version[..wrong_version.len() - 32]);
        let length = wrong_version.len();
        wrong_version[length - 32..].copy_from_slice(&checksum);
        assert!(decode_record(&wrong_version, key(1), CompileTarget::WebKit).is_none());
    }

    #[cfg(feature = "webkit")]
    #[test]
    fn webkit_loader_requires_exact_canonical_typed_structure() {
        let valid = webkit_record(key(1), 7);
        let (_root, loaded) = load_webkit_bytes(&valid, key(1));
        let Some(LoadedArtifact::WebKit { encoded, .. }) = loaded else {
            panic!("WebKit record did not load");
        };
        assert!(encoded.load().is_some());

        let forbidden =
            br#"[{"action":{"type":"css-display-none","selector":"body"},"trigger":{"url-filter":".*"}}]"#;
        assert!(validate_canonical_webkit_payload(forbidden, 1, &|| false).is_none());
        let reordered = br#"[{"trigger":{"url-filter":".*"},"action":{"type":"block"}}]"#;
        assert!(validate_canonical_webkit_payload(reordered, 1, &|| false).is_none());
    }

    #[cfg(feature = "runtime")]
    #[test]
    fn runtime_cosmetics_match_the_compiled_policy_without_replacing_the_live_one() {
        use zephium_core::blocker::DocumentStyleProvider;

        let key = key(4);
        let target = CompileTarget::Runtime;
        let (original, coverage) = runtime_record(key);
        let matcher = decode_record(&original, key, target).unwrap().payload;
        let compiled = crate::CosmeticPolicy::compile_with_trust([(
            "##.ad\nexample.com##.banner\nexample.com#@#.ad\nexample.com##+js(set-constant, a.b, 1)",
            crate::ScriptletTrust::Trusted,
        )])
        .unwrap();
        let bytes = compiled.encode().unwrap();
        let record = encode_record_with_cosmetics(
            key,
            target,
            [9; 32],
            [0; 32],
            coverage,
            0,
            matcher,
            &bytes,
            &[],
        )
        .unwrap();
        let read = |parallel| {
            let decoded = decode_record(&record, key, target).unwrap();
            let hit = validate_payload(decoded, CompileLimits::default(), parallel)
                .unwrap()
                .unwrap();
            hit.cosmetics().unwrap().policy.clone()
        };
        assert!(std::sync::Arc::ptr_eq(&read(true), &compiled));
        assert_eq!(compiled.encode().unwrap(), bytes);
        let current = crate::CosmeticPolicy::compile(["##.current"]).unwrap();
        for parallel in [false, true] {
            let loaded = read(parallel);
            assert_eq!(loaded.encode(), Err(crate::CosmeticError::EncodingReleased));
            assert_eq!(loaded.fingerprint(), compiled.fingerprint());
            assert_eq!(loaded.scriptlet_program(), compiled.scriptlet_program());
            let page = "https://www.example.com/";
            assert_eq!(
                loaded.document_plan(page).unwrap(),
                compiled.document_plan(page).unwrap()
            );
            assert!(std::sync::Arc::ptr_eq(
                &crate::cosmetics::live_policy().unwrap(),
                &current
            ));
        }
    }

    #[cfg(feature = "runtime")]
    #[test]
    fn damaged_runtime_parts_fall_back_to_the_previous_record() {
        let root = private_root();
        let config = CompiledArtifactCacheConfig::new(root.path()).unwrap();
        let cache = PersistentArtifactCache::open(&config).unwrap();
        let key = key(4);
        let target = CompileTarget::Runtime;
        let (original, coverage) = runtime_record(key);
        let record = decode_record(&original, key, target).unwrap();
        let bytes = crate::CosmeticPolicy::compile(["##.banner"])
            .unwrap()
            .encode()
            .unwrap();
        let damaged = String::from_utf8(bytes.clone())
            .unwrap()
            .replace(".banner", ".ad{}");
        let mut noncanonical = bytes.clone();
        noncanonical.push(b' ');
        for (cosmetics, payload, navigation) in [
            (damaged.as_bytes(), record.payload, &[][..]),
            (&noncanonical, record.payload, &[]),
            (&bytes, b"broken", &[]),
            (&bytes, record.payload, b"broken"),
            (damaged.as_bytes(), b"broken", &[]),
        ] {
            // Both checksums are good. The inner decoders must refuse the hit.
            let bad = encode_record_with_cosmetics(
                key, target, [9; 32], [0; 32], coverage, 0, payload, cosmetics, navigation,
            )
            .unwrap();
            assert!(decode_record(&bad, key, target).is_some());
            cache.persist_record(&original, PersistFault::None).unwrap();
            cache.persist_record(&bad, PersistFault::None).unwrap();
            let hit = cache
                .load_with(key, target, CompileLimits::default(), true)
                .unwrap()
                .unwrap();
            let digest = match hit {
                LoadedArtifact::Runtime { digest, .. } => digest,
                #[cfg(feature = "webkit")]
                LoadedArtifact::WebKit { .. } => panic!("wrong target"),
            };
            assert_eq!(digest.as_bytes(), &record.policy_digest);
        }
    }

    #[cfg(all(feature = "runtime", feature = "webkit"))]
    #[test]
    fn webkit_joins_navigation_before_publishing_the_encoded_policy() {
        let key = key(8);
        let webkit = webkit_record(key, 7);
        let record = decode_record(&webkit, key, CompileTarget::WebKit).unwrap();
        let (runtime, _) = runtime_record(key);
        let matcher = decode_record(&runtime, key, CompileTarget::Runtime)
            .unwrap()
            .payload;
        let compiled =
            crate::CosmeticPolicy::compile(["##.banner\nexample.com##+js(set-constant, a.b, 1)"])
                .unwrap();
        let bytes = compiled.encode().unwrap();
        let load = |navigation| {
            let encoded = encode_record_with_cosmetics(
                key,
                CompileTarget::WebKit,
                record.policy_digest,
                record.native_digest,
                record.coverage,
                record.rule_count,
                record.payload,
                &bytes,
                navigation,
            )
            .unwrap();
            load_webkit_bytes(&encoded, key).1
        };
        let current = crate::CosmeticPolicy::compile(["##.current"]).unwrap();
        assert!(load(b"broken").is_none());
        assert!(Arc::ptr_eq(
            &crate::cosmetics::live_policy().unwrap(),
            &current
        ));
        let Some(LoadedArtifact::WebKit {
            cosmetics: Some(prepared),
            navigation: Some(_),
            ..
        }) = load(matcher)
        else {
            panic!("missing checked policy");
        };
        assert_eq!(prepared.policy.encode().unwrap(), bytes);
        assert_eq!(
            prepared.policy.scriptlet_program(),
            compiled.scriptlet_program()
        );
        assert!(Arc::ptr_eq(
            &crate::cosmetics::live_policy().unwrap(),
            &prepared.policy
        ));
    }

    #[cfg(feature = "runtime")]
    #[test]
    fn both_helpers_observe_the_callers_cancellation() {
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        crate::priority::with_stop(Some(stop), || {
            let check = || Some(crate::priority::preparation_cancelled());
            assert_eq!(
                decode_parts(true, check, check, check),
                Ok(Some((true, true, true)))
            );
        });
    }

    #[cfg(feature = "runtime")]
    #[test]
    fn runtime_hit_waits_for_each_of_the_three_checks() {
        use std::sync::mpsc;
        use std::time::Duration;

        const TIMEOUT: Duration = Duration::from_secs(5);
        let parts = ["program", "selectors", "matcher"];
        for slow in parts {
            let (events, received) = mpsc::channel();
            let (release, gate) = mpsc::channel();
            let gate = std::sync::Mutex::new(gate);
            std::thread::scope(|scope| {
                scope.spawn(|| {
                    let part = |name| {
                        if name == slow {
                            events.send("waiting").unwrap();
                            gate.lock().unwrap().recv_timeout(TIMEOUT).unwrap();
                        }
                        events.send(name).unwrap();
                        Some(name)
                    };
                    let hit = decode_parts(
                        true,
                        || part("program"),
                        std::panic::AssertUnwindSafe(|| part("selectors")),
                        std::panic::AssertUnwindSafe(|| part("matcher")),
                    );
                    assert_eq!(hit, Ok(Some(("program", "selectors", "matcher"))));
                    events.send("delivered").unwrap();
                });
                let next = || received.recv_timeout(TIMEOUT).unwrap();
                let mut first = [next(), next(), next()];
                first.sort();
                let mut expected = parts.map(|part| if part == slow { "waiting" } else { part });
                expected.sort();
                assert_eq!(first, expected);
                assert_eq!(received.try_recv(), Err(mpsc::TryRecvError::Empty));
                release.send(()).unwrap();
                assert_eq!(next(), slow);
                assert_eq!(next(), "delivered");
            });
        }
    }

    #[cfg(feature = "runtime")]
    #[test]
    fn a_cosmetics_panic_fails_the_worker_job_even_on_a_matcher_miss() {
        use std::sync::mpsc;
        use std::time::{Duration, Instant};
        use zephium_core::blocker::{BlockerConfig, ContentPolicyGeneration};
        use zephium_core::ids::ProfileId;
        use zephium_core::ports::blocker::{
            BlockerCompileFailure, BlockerCompileOutcome, BlockerCompiler, BlockerDispatch,
            BlockerShutdownOutcome,
        };

        let (matched, matcher) = mpsc::channel();
        let catalog = crate::PolicyCatalog::deferred([7; 32], move || {
            let _ = decode_parts(
                true,
                || Some(()),
                || -> Option<()> { panic!("failed cosmetics") },
                || {
                    matched.send(()).unwrap();
                    None::<()>
                },
            );
            Err(BlockerCompileFailure::SourceUnavailable)
        });
        let root = private_root();
        let config = CompiledArtifactCacheConfig::new(root.path()).unwrap();
        let worker = crate::WorkerBlocker::start_with_policy_catalog(catalog, config).unwrap();
        let (done, outcomes) = mpsc::channel();
        assert_eq!(
            worker.compile(
                ProfileId::generate(),
                ContentPolicyGeneration::new(1).unwrap(),
                BlockerConfig { enabled: true },
                Box::new(move |outcome| done.send(outcome).unwrap()),
            ),
            BlockerDispatch::Scheduled
        );
        assert!(matches!(
            outcomes.recv_timeout(Duration::from_secs(5)).unwrap(),
            BlockerCompileOutcome::Failed(BlockerCompileFailure::Internal)
        ));
        matcher.try_recv().unwrap();
        assert_eq!(
            worker.shutdown_until(Instant::now() + Duration::from_secs(5)),
            BlockerShutdownOutcome::Clean
        );
    }

    #[cfg(feature = "runtime")]
    #[test]
    fn invalid_cosmetics_still_take_precedence_over_a_matcher_panic() {
        for parallel in [false, true] {
            assert_eq!(
                decode_parts(
                    parallel,
                    || None::<()>,
                    || -> Option<()> { panic!("failed selectors") },
                    || -> Option<()> { panic!("failed matcher") }
                ),
                Ok(None)
            );
            assert_eq!(
                decode_parts(
                    parallel,
                    || Some(()),
                    || None::<()>,
                    || -> Option<()> { panic!("failed matcher") }
                ),
                Ok(None)
            );
        }
    }

    #[cfg(feature = "runtime")]
    #[test]
    fn runtime_loader_revalidates_preparation_and_structural_block_count() {
        let cache_key = CacheKey([4; 32]);
        let (record, coverage) = runtime_record(cache_key);
        let decoded = decode_record(&record, cache_key, CompileTarget::Runtime).unwrap();
        let rules = match validate_payload(decoded, CompileLimits::default(), true)
            .unwrap()
            .unwrap()
        {
            LoadedArtifact::Runtime { rules, .. } => rules,
            #[cfg(feature = "webkit")]
            LoadedArtifact::WebKit { .. } => panic!("runtime cache returned a WebKit artifact"),
        };
        let decision = rules
            .evaluate_source_independent(crate::NetworkRequest::source_independent(
                "https://ads.invalid/banner.js",
                crate::ResourceType::Script,
                crate::RequestMethod::Get,
            ))
            .unwrap();
        assert_eq!(decision.action(), crate::NetworkAction::Block);

        let payload = decode_record(&record, cache_key, CompileTarget::Runtime)
            .unwrap()
            .payload;
        let mut inconsistent = coverage;
        inconsistent.blocking_rule_entries += 1;
        let forged = encode_record(
            cache_key,
            CompileTarget::Runtime,
            [9; 32],
            [0; 32],
            inconsistent,
            0,
            payload,
        )
        .unwrap();
        let decoded = decode_record(&forged, cache_key, CompileTarget::Runtime).unwrap();
        assert!(validate_payload(decoded, CompileLimits::default(), true)
            .unwrap()
            .is_none());
    }

    #[test]
    fn exclusive_lock_disables_a_second_process_owner() {
        let root = private_root();
        let config = CompiledArtifactCacheConfig::new(root.path()).unwrap();
        let first = PersistentArtifactCache::open(&config).unwrap();
        assert!(PersistentArtifactCache::open(&config).is_err());
        drop(first);
        assert!(PersistentArtifactCache::open(&config).is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn unsafe_root_permissions_and_symlinks_disable_cache() {
        use std::os::unix::fs::{symlink, PermissionsExt};

        let root = private_root();
        fs::set_permissions(root.path(), fs::Permissions::from_mode(0o755)).unwrap();
        let config = CompiledArtifactCacheConfig::new(root.path()).unwrap();
        assert!(PersistentArtifactCache::open(&config).is_err());

        let root = private_root();
        symlink(root.path().join("missing"), root.path().join(STAGE_FILE)).unwrap();
        let config = CompiledArtifactCacheConfig::new(root.path()).unwrap();
        assert!(PersistentArtifactCache::open(&config).is_err());
    }

    #[test]
    fn hardlinks_and_unknown_entries_disable_cache() {
        let root = private_root();
        fs::write(root.path().join(CURRENT_FILE), b"cache").unwrap();
        let alias_root = private_root();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(
                root.path().join(CURRENT_FILE),
                fs::Permissions::from_mode(0o600),
            )
            .unwrap();
        }
        fs::hard_link(
            root.path().join(CURRENT_FILE),
            alias_root.path().join("alias.bin"),
        )
        .unwrap();
        let config = CompiledArtifactCacheConfig::new(root.path()).unwrap();
        assert!(PersistentArtifactCache::open(&config).is_err());

        let root = private_root();
        fs::write(root.path().join("foreign"), b"x").unwrap();
        let config = CompiledArtifactCacheConfig::new(root.path()).unwrap();
        assert!(PersistentArtifactCache::open(&config).is_err());
    }

    #[cfg(feature = "webkit")]
    #[test]
    fn current_previous_and_stale_stage_recover_every_rotation_boundary() {
        for fault in [
            PersistFault::AfterStageSync,
            PersistFault::AfterPreviousRemoval,
            PersistFault::AfterCurrentRotation,
            PersistFault::AfterCurrentInstall,
        ] {
            let root = private_root();
            let config = CompiledArtifactCacheConfig::new(root.path()).unwrap();
            let cache = PersistentArtifactCache::open(&config).unwrap();
            let old = webkit_record(key(1), 1);
            cache.persist_record(&old, PersistFault::None).unwrap();
            let new = webkit_record(key(2), 2);
            assert!(cache.persist_record(&new, fault).is_err());
            drop(cache);

            let recovered = PersistentArtifactCache::open(&config).unwrap();
            let old_hit = recovered
                .load(key(1), CompileTarget::WebKit, CompileLimits::default())
                .unwrap()
                .is_some();
            let new_hit = recovered
                .load(key(2), CompileTarget::WebKit, CompileLimits::default())
                .unwrap()
                .is_some();
            assert!(old_hit || new_hit);
        }
    }

    #[cfg(feature = "webkit")]
    #[test]
    fn corrupt_current_falls_back_to_exact_previous() {
        let root = private_root();
        let config = CompiledArtifactCacheConfig::new(root.path()).unwrap();
        let cache = PersistentArtifactCache::open(&config).unwrap();
        cache
            .persist_record(&webkit_record(key(1), 1), PersistFault::None)
            .unwrap();
        cache
            .persist_record(&webkit_record(key(2), 2), PersistFault::None)
            .unwrap();
        drop(cache);
        fs::write(root.path().join(CURRENT_FILE), b"truncated").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(
                root.path().join(CURRENT_FILE),
                fs::Permissions::from_mode(0o600),
            )
            .unwrap();
        }

        let cache = PersistentArtifactCache::open(&config).unwrap();
        assert!(cache
            .load(key(1), CompileTarget::WebKit, CompileLimits::default())
            .unwrap()
            .is_some());

        let oversized = File::create(root.path().join(CURRENT_FILE)).unwrap();
        oversized
            .set_len((max_record_bytes(CompileTarget::WebKit) as u64).saturating_add(1))
            .unwrap();
        oversized.sync_all().unwrap();
        drop(oversized);
        assert!(cache
            .load(key(1), CompileTarget::WebKit, CompileLimits::default())
            .unwrap()
            .is_some());
    }
}
