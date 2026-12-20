//! Durable snapshots and scheduling hints for the official HTTPS lists.
use crate::storage_io::{
    atomic_write, create_private_directory, read_bounded_regular, remove_verified_regular,
    sync_directory, StoreError,
};
use crate::types::{ActivatedCatalog, CatalogIdentity};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use zephium_blocker::Sha256;
use zephium_blocker::{PolicyCatalog, PolicySource, SourceFormat, SourceId, StaticPolicyCatalog};
use zephium_update_transport::official_filters::{FilterValidators, OfficialFilter};

const MAX_SOURCE: u64 = 16 * 1024 * 1024;
const MAX_STATE: u64 = 64 * 1024;
const MAX_OBJECTS: usize = 32;
const DAY: u64 = 24 * 60 * 60;
const HOUR: u64 = 60 * 60;
const SCHEMA: u32 = 3;

/// What a valid copy of one official list looks like, and how often to check it.
struct Spec {
    title: &'static str,
    /// uBlock Origin's assembled `.min` lists carry no homepage line.
    homepage: Option<&'static str>,
    adblock_header: bool,
    min_bytes: usize,
    min_rules: u64,
    /// Lists without a version number are versioned by their modification date.
    dated: bool,
    /// Lists that legitimately shrink a lot between updates skip this guard.
    halving_guard: bool,
    /// Checked as often as the list's `Expires` header asks, within bounds.
    follows_expires: bool,
}

fn spec(filter: OfficialFilter) -> Spec {
    match filter {
        OfficialFilter::EasyList | OfficialFilter::EasyPrivacy => Spec {
            title: if filter == OfficialFilter::EasyList {
                "! Title: EasyList"
            } else {
                "! Title: EasyPrivacy"
            },
            homepage: Some("! Homepage: https://easylist.to/"),
            adblock_header: true,
            min_bytes: 256 * 1024,
            min_rules: 1000,
            dated: false,
            halving_guard: true,
            follows_expires: false,
        },
        OfficialFilter::UblockFilters => Spec {
            title: "! Title: uBlock filters",
            homepage: None,
            adblock_header: false,
            min_bytes: 128 * 1024,
            min_rules: 1000,
            dated: true,
            halving_guard: true,
            follows_expires: false,
        },
        OfficialFilter::UblockQuickFixes => Spec {
            title: "! Title: uBlock\u{2080} filters \u{2013} Quick fixes",
            homepage: Some(UASSETS),
            adblock_header: false,
            min_bytes: 8 * 1024,
            min_rules: 50,
            dated: true,
            halving_guard: false,
            follows_expires: true,
        },
        OfficialFilter::UblockLinkShorteners => uassets(
            "! Title: uBlock filters \u{2013} Link shorteners",
            Some(UASSETS),
            32 * 1024,
            500,
        ),
        OfficialFilter::UblockPrivacy => uassets(
            "! Title: uBlock filters \u{2013} Privacy",
            None,
            32 * 1024,
            500,
        ),
        OfficialFilter::UblockResourceAbuse => uassets(
            "! Title: uBlock filters \u{2013} Resource abuse",
            Some(UASSETS),
            2 * 1024,
            20,
        ),
        OfficialFilter::UblockUnbreak => uassets(
            "! Title: uBlock filters \u{2013} Unbreak",
            None,
            32 * 1024,
            500,
        ),
        OfficialFilter::UblockBadware => uassets(
            "! Title: uBlock filters \u{2013} Badware risks",
            None,
            32 * 1024,
            1000,
        ),
    }
}

const UASSETS: &str = "! Homepage: https://github.com/uBlockOrigin/uAssets";

/// One of uBlock Origin's daily lists, versioned by its modification date.
const fn uassets(
    title: &'static str,
    homepage: Option<&'static str>,
    min_bytes: usize,
    min_rules: u64,
) -> Spec {
    Spec {
        title,
        homepage,
        adblock_header: false,
        min_bytes,
        min_rules,
        dated: true,
        halving_guard: true,
        follows_expires: false,
    }
}

pub(crate) fn filter_for(id: &str) -> Option<OfficialFilter> {
    OfficialFilter::ALL
        .into_iter()
        .find(|filter| filter.id() == id)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Source {
    pub id: String,
    pub sha256: [u8; 32],
    pub bytes: u64,
    pub rules: u64,
    pub version: String,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    /// Seconds until the list is due again, from its own header.
    pub interval: u64,
}
impl Source {
    pub fn validators(&self) -> FilterValidators {
        FilterValidators {
            etag: self.etag.clone(),
            last_modified: self.last_modified.clone(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Package {
    pub identity: CatalogIdentity,
    /// One per official list, in `OfficialFilter::ALL` order.
    pub sources: Vec<Source>,
}

/// When one list is next due, how many checks of it failed in a row, and an
/// older copy than the one kept that recent checks returned.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Schedule {
    pub due: u64,
    pub failure_streak: u8,
    /// The older copy, and how many checks in a row returned exactly it.
    #[serde(default)]
    pub stale: Option<([u8; 32], u8)>,
    /// Checks that returned an older copy than the one kept.
    #[serde(default)]
    pub rollbacks: u32,
    /// When this list was last checked successfully.
    #[serde(default)]
    pub checked: Option<u64>,
    /// A rejected copy of this list that the list has not been checked past
    /// since.
    #[serde(default)]
    pub rejected: Option<[u8; 32]>,
}

/// An older copy returned this many checks in a row is upstream's own revert,
/// not a stale cache, and is accepted.
pub(crate) const REVERT_AFTER: u8 = 3;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Record {
    schema: u32,
    pub highest_revision: u64,
    pub jitter: u64,
    pub due: u64,
    pub attempted: Option<u64>,
    pub checked: Option<u64>,
    pub failure_streak: u8,
    pub verification: u64,
    pub current: Option<Package>,
    pub previous: Option<Package>,
    pub candidate: Option<Package>,
    /// One per official list, in `OfficialFilter::ALL` order.
    pub schedule: Vec<Schedule>,
    /// Downloaded lists kept from an older schema, reused while their bytes
    /// still verify until a package holds every list.
    pub retained: Vec<Source>,
}

impl Record {
    fn fresh(highest_revision: u64, now: u64) -> Self {
        Self {
            schema: SCHEMA,
            highest_revision,
            jitter: jitter(),
            due: now,
            attempted: None,
            checked: None,
            failure_streak: 0,
            verification: 0,
            current: None,
            previous: None,
            candidate: None,
            schedule: vec![
                Schedule {
                    due: now,
                    ..Schedule::default()
                };
                OfficialFilter::ALL.len()
            ],
            retained: Vec::new(),
        }
    }

    /// Remembers the copy of each list the candidate changed as rejected,
    /// until that list is checked past it.
    pub fn reject_candidate(&mut self) {
        let Some(rejected) = self.candidate.take() else {
            return;
        };
        for (index, source) in rejected.sources.iter().enumerate() {
            let kept = self
                .current
                .as_ref()
                .and_then(|current| current.sources.get(index))
                .is_some_and(|current| current.sha256 == source.sha256);
            if !kept {
                self.schedule[index].rejected = Some(source.sha256);
            }
        }
    }

    /// The newest descriptor of `filter` this record holds.
    /// A rejected copy is never a list's prior copy: reusing it would stage
    /// the same rejected bytes again.
    pub fn prior(&self, filter: OfficialFilter) -> Option<&Source> {
        [&self.candidate, &self.current]
            .into_iter()
            .flatten()
            .next()
            .and_then(|package| package.sources.iter().find(|s| s.id == filter.id()))
            .or_else(|| self.retained.iter().find(|s| s.id == filter.id()))
    }
}

/// The first schema: EasyList and EasyPrivacy only.
mod v1 {
    use serde::Deserialize;

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    pub(super) struct Source {
        pub sha256: [u8; 32],
        pub bytes: u64,
        pub rules: u64,
        pub version: String,
        pub etag: Option<String>,
        pub last_modified: Option<String>,
    }

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    pub(super) struct Package {
        #[allow(dead_code)]
        pub identity: crate::types::CatalogIdentity,
        pub sources: [Source; 2],
    }

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    pub(super) struct Record {
        pub schema: u32,
        pub highest_revision: u64,
        pub jitter: u64,
        #[allow(dead_code)]
        pub due: u64,
        pub attempted: Option<u64>,
        #[allow(dead_code)]
        pub checked: Option<u64>,
        #[allow(dead_code)]
        pub failure_streak: u8,
        pub verification: u64,
        pub current: Option<Package>,
        pub previous: Option<Package>,
        #[allow(dead_code)]
        pub candidate: Option<Package>,
        #[allow(dead_code)]
        pub rejected: Option<Package>,
    }
}

/// A schema-1 record: the lists of its newest package whose bytes still
/// verify are kept for reuse, and every list is due now, since no package can
/// be complete without the new ones.
fn migrate(old: v1::Record, now: u64, intact: impl Fn(&Source) -> bool) -> Option<Record> {
    if old.schema != 1 {
        return None;
    }
    let mut record = Record::fresh(old.highest_revision, now);
    record.jitter = old.jitter;
    record.attempted = old.attempted;
    record.verification = old.verification;
    record.retained = [old.current, old.previous]
        .into_iter()
        .flatten()
        .map(|package| -> Vec<Source> {
            let [easylist, easyprivacy] = package.sources;
            [
                (OfficialFilter::EasyList, easylist),
                (OfficialFilter::EasyPrivacy, easyprivacy),
            ]
            .into_iter()
            .map(|(filter, source)| Source {
                id: filter.id().to_owned(),
                sha256: source.sha256,
                bytes: source.bytes,
                rules: source.rules,
                version: source.version,
                etag: source.etag,
                last_modified: source.last_modified,
                interval: DAY,
            })
            .collect()
        })
        .find(|sources| sources.iter().all(&intact))
        .unwrap_or_default();
    Some(record)
}

/// The lists a schema-2 record's schedule is in, in its order.
const SCHEMA_2_LISTS: [OfficialFilter; 4] = [
    OfficialFilter::EasyList,
    OfficialFilter::EasyPrivacy,
    OfficialFilter::UblockFilters,
    OfficialFilter::UblockQuickFixes,
];

/// A schema-2 record, from before uBlock Origin's other lists: every list it
/// downloaded that still verifies is kept for reuse, and every list is due now.
/// Its packages lack five of the lists, so none is current and the bundled
/// seed stays in use until a refresh commits. Its uBlock filters came from
/// `filters.txt` without its includes, a smaller list than `filters.min.txt`,
/// so that copy is never reused. A list's rejected copy stays rejected until
/// that list is checked past it.
fn migrate_lists(old: Record, now: u64, intact: impl Fn(&Source) -> bool) -> Record {
    let mut record = Record::fresh(old.highest_revision, now);
    record.jitter = old.jitter;
    record.attempted = old.attempted;
    record.verification = old.verification;
    for (filter, schedule) in SCHEMA_2_LISTS.iter().zip(&old.schedule) {
        if let Some(index) = OfficialFilter::ALL.iter().position(|known| known == filter) {
            record.schedule[index].rejected = schedule.rejected;
        }
    }
    for source in [old.candidate, old.current, old.previous]
        .into_iter()
        .flatten()
        .flat_map(|package| package.sources)
        .chain(old.retained)
    {
        if filter_for(&source.id).is_some_and(|filter| filter != OfficialFilter::UblockFilters)
            && !record.retained.iter().any(|kept| kept.id == source.id)
            && intact(&source)
        {
            record.retained.push(source);
        }
    }
    record
}

/// Whether a source's object is present with exactly its bytes.
fn source_intact(root: &Path, source: &Source) -> bool {
    use std::io::Read;
    if source.bytes > MAX_SOURCE {
        return false;
    }
    let Some(mut file) =
        crate::file_identity::open_verified_regular(&root.join(object_name(&source.sha256)))
    else {
        return false;
    };
    let Ok(metadata) = file.metadata() else {
        return false;
    };
    if metadata.len() != source.bytes {
        return false;
    }
    let mut digest = Sha256::new();
    let mut total = 0u64;
    let mut buffer = [0u8; 65536];
    loop {
        match file.read(&mut buffer) {
            Ok(0) => break,
            Ok(bytes) => {
                total = total.saturating_add(bytes as u64);
                if total > source.bytes {
                    return false;
                }
                digest.update(&buffer[..bytes]);
            }
            Err(_) => return false,
        }
    }
    total == source.bytes && digest.finalize() == source.sha256
}

pub(crate) struct OfficialStore {
    _lock: crate::cache_lock::CacheLock,
    root: PathBuf,
    pub record: Record,
    sealed: bool,
    needs_checkpoint: bool,
}

impl OfficialStore {
    pub fn open(root: PathBuf, seed_revision: u64, now: u64) -> Result<Self, StoreError> {
        create_private_directory(&root)?;
        let lock = crate::cache_lock::CacheLock::acquire(&root.join("lock-v1"))
            .ok_or(StoreError::LockUnavailable)?;
        let decode = |path: &Path| -> Result<(Record, bool), StoreError> {
            let bytes = read_bounded_regular(path, MAX_STATE)?;
            let (record, migrated) = match serde_json::from_slice::<Record>(&bytes) {
                Ok(record) if record.schema == 2 => (
                    migrate_lists(record, now, |source| source_intact(&root, source)),
                    true,
                ),
                Ok(record) => (record, false),
                Err(_) => serde_json::from_slice::<v1::Record>(&bytes)
                    .ok()
                    .and_then(|old| migrate(old, now, |source| source_intact(&root, source)))
                    .map(|record| (record, true))
                    .ok_or(StoreError::StateCorrupt)?,
            };
            validate_record(&record, now)?;
            Ok((record, migrated))
        };
        let primary = decode(&root.join("state.json"));
        let mut needs_checkpoint = !matches!(primary, Ok((_, false)));
        let record = match primary {
            Ok((record, _)) => record,
            Err(StoreError::NotFound) if root.join("state.previous.json").exists() => {
                decode(&root.join("state.previous.json"))?.0
            }
            Err(StoreError::NotFound) => Record::fresh(seed_revision, now),
            Err(StoreError::StateCorrupt) => {
                let (record, migrated) = decode(&root.join("state.previous.json"))?;
                needs_checkpoint |= migrated;
                record
            }
            Err(error) => return Err(error),
        };
        let store = Self {
            _lock: lock,
            root,
            record,
            sealed: false,
            needs_checkpoint,
        };
        store.collect()?;
        Ok(store)
    }

    pub fn catalog(&self, package: &Package) -> ActivatedCatalog {
        let root = self.root.clone();
        let package = package.clone();
        ActivatedCatalog {
            identity: package.identity.clone(),
            catalog: PolicyCatalog::deferred_reloadable(
                package.identity.manifest_sha256,
                move || {
                    let mut sources = Vec::with_capacity(package.sources.len());
                    for source in &package.sources {
                        let filter = filter_for(&source.id)
                            .ok_or(zephium_blocker::BlockerCompileFailure::InvalidSource)?;
                        let bytes = read_source(&root, source).map_err(|_| {
                            zephium_blocker::BlockerCompileFailure::SourceUnavailable
                        })?;
                        let text = String::from_utf8(bytes)
                            .map_err(|_| zephium_blocker::BlockerCompileFailure::InvalidSource)?;
                        let (version, rules, _) = validate_source(filter, &text)
                            .map_err(|_| zephium_blocker::BlockerCompileFailure::InvalidSource)?;
                        if version != source.version || rules != source.rules {
                            return Err(zephium_blocker::BlockerCompileFailure::SourceUnavailable);
                        }
                        let id = SourceId::new(filter.id()).expect("fixed source id");
                        let trusted = zephium_blocker::official_source_trusts_scriptlets(&id);
                        let source = PolicySource::new(id, SourceFormat::Standard, Arc::from(text));
                        sources.push(if trusted {
                            source.trusting_scriptlets()
                        } else {
                            source
                        });
                    }
                    StaticPolicyCatalog::new(sources)
                        .map_err(|_| zephium_blocker::BlockerCompileFailure::InvalidSource)
                },
            ),
        }
    }

    /// Check retained source identity with a small fixed buffer before choosing
    /// the startup current/LKG snapshot. This does not parse or inflate lists.
    pub fn intact(&self, package: &Package) -> bool {
        package
            .sources
            .iter()
            .all(|source| source_intact(&self.root, source))
    }

    pub fn cached_bytes(&self, source: &Source) -> Result<Vec<u8>, StoreError> {
        read_source(&self.root, source)
    }

    pub fn put_source(
        &self,
        filter: OfficialFilter,
        bytes: &[u8],
        validators: FilterValidators,
        previous: Option<&Source>,
    ) -> Result<Source, StoreError> {
        if self.sealed || bytes.len() as u64 > MAX_SOURCE {
            return Err(StoreError::ActivationSealed);
        }
        let text = std::str::from_utf8(bytes).map_err(|_| StoreError::InvalidPackage)?;
        let (version, rules, interval) = validate_source(filter, text)?;
        if spec(filter).halving_guard
            && previous
                .is_some_and(|old| rules < old.rules / 2 || (bytes.len() as u64) < old.bytes / 2)
        {
            return Err(StoreError::InvalidPackage);
        }
        let sha256 = Sha256::digest(bytes);
        let path = self.root.join(object_name(&sha256));
        let identical = read_bounded_regular(&path, MAX_SOURCE).is_ok_and(|stored| stored == bytes);
        if !identical {
            atomic_write(&path, bytes)?;
        }
        Ok(Source {
            id: filter.id().to_owned(),
            sha256,
            bytes: bytes.len() as u64,
            rules,
            version,
            etag: validators.etag,
            last_modified: validators.last_modified,
            interval,
        })
    }

    pub fn new_package(&self, sources: Vec<Source>, now: u64) -> Result<Package, StoreError> {
        let revision = self
            .record
            .highest_revision
            .checked_add(1)
            .ok_or(StoreError::StateCorrupt)?;
        let manifest = serde_json::to_vec(&(
            1u32,
            revision,
            now,
            sources
                .iter()
                .map(|s| (s.sha256, s.bytes))
                .collect::<Vec<_>>(),
        ))
        .map_err(|_| StoreError::StateCorrupt)?;
        Ok(Package {
            identity: CatalogIdentity {
                revision,
                manifest_sha256: Sha256::digest(manifest),
                created_unix: now,
                expires_unix: now.saturating_add(7 * DAY),
                source_count: u32::try_from(sources.len()).map_err(|_| StoreError::StateCorrupt)?,
                source_bytes: sources.iter().map(|s| s.bytes).sum(),
            },
            sources,
        })
    }

    pub fn persist(&mut self, next: Record) -> Result<(), StoreError> {
        if self.sealed {
            return Err(StoreError::ActivationSealed);
        }
        validate_record(
            &next,
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|t| t.as_secs())
                .unwrap_or(0),
        )?;
        if next.highest_revision < self.record.highest_revision {
            return Err(StoreError::Rollback);
        }
        if !self.needs_checkpoint && next == self.record {
            return Ok(());
        }
        let old = serde_json::to_vec(&self.record).map_err(|_| StoreError::StateCorrupt)?;
        let bytes = serde_json::to_vec(&next).map_err(|_| StoreError::StateCorrupt)?;
        if bytes.len() as u64 > MAX_STATE {
            return Err(StoreError::StateCorrupt);
        }
        let result = atomic_write(&self.root.join("state.previous.json"), &old)
            .and_then(|_| atomic_write(&self.root.join("state.json"), &bytes));
        if result.is_err() {
            self.sealed = true;
            return result;
        }
        self.record = next;
        self.needs_checkpoint = false;
        Ok(())
    }

    pub fn collect(&self) -> Result<(), StoreError> {
        let keep: HashSet<_> = [
            self.record.current.as_ref(),
            self.record.previous.as_ref(),
            self.record.candidate.as_ref(),
        ]
        .into_iter()
        .flatten()
        .flat_map(|p| p.sources.iter())
        .chain(&self.record.retained)
        .map(|s| object_name(&s.sha256))
        .collect();
        let mut count = 0;
        for entry in std::fs::read_dir(&self.root).map_err(|_| StoreError::Io)? {
            count += 1;
            if count > MAX_OBJECTS + 8 {
                return Err(StoreError::UnsafePath);
            }
            let entry = entry.map_err(|_| StoreError::Io)?;
            let name = entry
                .file_name()
                .into_string()
                .map_err(|_| StoreError::UnsafePath)?;
            if matches!(
                name.as_str(),
                "state.json" | "state.previous.json" | "lock-v1"
            ) {
                continue;
            }
            let hash_name = |text: &str| {
                text.len() == 64
                    && text
                        .bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            };
            if name.strip_suffix(".txt").is_some_and(hash_name) {
                if !keep.contains(&name) {
                    remove_verified_regular(&entry.path())?;
                }
            } else if name == ".state.json.stage"
                || name == ".state.previous.json.stage"
                || name
                    .strip_prefix('.')
                    .and_then(|n| n.strip_suffix(".txt.stage"))
                    .is_some_and(hash_name)
            {
                remove_verified_regular(&entry.path())?;
            } else {
                return Err(StoreError::UnsafePath);
            }
        }
        sync_directory(&self.root)
    }
}

fn object_name(hash: &[u8; 32]) -> String {
    use std::fmt::Write;
    let mut output = String::with_capacity(68);
    for byte in hash {
        let _ = write!(output, "{byte:02x}");
    }
    output.push_str(".txt");
    output
}
fn read_source(root: &Path, source: &Source) -> Result<Vec<u8>, StoreError> {
    let bytes = read_bounded_regular(&root.join(object_name(&source.sha256)), source.bytes)?;
    if bytes.len() as u64 != source.bytes || Sha256::digest(&bytes) != source.sha256 {
        return Err(StoreError::ObjectCorrupt);
    }
    Ok(bytes)
}
fn validate_record(record: &Record, now: u64) -> Result<(), StoreError> {
    if record.schema != SCHEMA
        || record.highest_revision == 0
        || record.jitter > 6 * 60 * 60
        || record.due > now.saturating_add(31 * DAY)
        || record.failure_streak > 8
        || record.verification == u64::MAX
        || record
            .checked
            .is_some_and(|t| t > now.saturating_add(31 * DAY))
        || record
            .attempted
            .is_some_and(|t| t > now.saturating_add(31 * DAY))
        || record.schedule.len() != OfficialFilter::ALL.len()
        || record.schedule.iter().any(|s| {
            s.due > now.saturating_add(31 * DAY)
                || s.failure_streak > 8
                || s.stale
                    .is_some_and(|(_, seen)| seen == 0 || seen >= REVERT_AFTER)
                || s.checked.is_some_and(|t| t > now.saturating_add(31 * DAY))
        })
        || record.retained.len() > OfficialFilter::ALL.len()
        || record
            .retained
            .iter()
            .enumerate()
            .any(|(n, s)| record.retained[..n].iter().any(|other| other.id == s.id))
        || !record.retained.iter().all(valid_source)
    {
        return Err(StoreError::StateCorrupt);
    }
    for package in [
        record.current.as_ref(),
        record.previous.as_ref(),
        record.candidate.as_ref(),
    ]
    .into_iter()
    .flatten()
    {
        if package.identity.revision == 0
            || package.identity.revision > record.highest_revision
            || package.identity.source_count as usize != OfficialFilter::ALL.len()
            || package.sources.len() != OfficialFilter::ALL.len()
            || !package
                .sources
                .iter()
                .zip(OfficialFilter::ALL)
                .all(|(source, filter)| source.id == filter.id())
            || package.identity.created_unix >= package.identity.expires_unix
            || package.identity.expires_unix
                != package.identity.created_unix.saturating_add(7 * DAY)
            || package.identity.source_bytes != package.sources.iter().map(|s| s.bytes).sum::<u64>()
        {
            return Err(StoreError::StateCorrupt);
        }
        let manifest = serde_json::to_vec(&(
            1u32,
            package.identity.revision,
            package.identity.created_unix,
            package
                .sources
                .iter()
                .map(|s| (s.sha256, s.bytes))
                .collect::<Vec<_>>(),
        ))
        .map_err(|_| StoreError::StateCorrupt)?;
        if package.identity.manifest_sha256 != Sha256::digest(manifest) {
            return Err(StoreError::StateCorrupt);
        }
        if !package.sources.iter().all(valid_source) {
            return Err(StoreError::StateCorrupt);
        }
    }
    Ok(())
}
fn valid_source(source: &Source) -> bool {
    let Some(filter) = filter_for(&source.id) else {
        return false;
    };
    source.bytes != 0
        && source.bytes <= MAX_SOURCE
        && (spec(filter).min_rules..=500000).contains(&source.rules)
        && source.version.len() == 12
        && source.version.bytes().all(|b| b.is_ascii_digit())
        && (4 * HOUR..=DAY).contains(&source.interval)
        && [&source.etag, &source.last_modified]
            .into_iter()
            .flatten()
            .all(|s| !s.is_empty() && s.len() <= 512 && s.bytes().all(|b| (32..=126).contains(&b)))
}
/// The list's version, rule count and check interval.
fn validate_source(filter: OfficialFilter, text: &str) -> Result<(String, u64, u64), StoreError> {
    let spec = spec(filter);
    if text.len() < spec.min_bytes
        || text.len() as u64 > MAX_SOURCE
        || (spec.adblock_header
            && !matches!(
                text.lines().next(),
                Some("[Adblock Plus 1.1]" | "[Adblock Plus 2.0]")
            ))
        || text.contains('\0')
    {
        return Err(StoreError::InvalidPackage);
    }
    let head = text.lines().take(32).collect::<Vec<_>>();
    if !head.contains(&spec.title) || spec.homepage.is_some_and(|line| !head.contains(&line)) {
        return Err(StoreError::InvalidPackage);
    }
    let field = |name: &str| head.iter().find_map(|line| line.strip_prefix(name));
    let version = if spec.dated {
        field("! Last modified: ")
            .and_then(zephium_update_transport::official_filters::version_from_date)
    } else {
        field("! Version: ")
            .filter(|s| s.len() == 12 && s.bytes().all(|b| b.is_ascii_digit()))
            .map(str::to_owned)
    }
    .ok_or(StoreError::InvalidPackage)?;
    let rules = text
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with('!') && !l.starts_with('['))
        .count() as u64;
    if !(spec.min_rules..=500000).contains(&rules) {
        return Err(StoreError::InvalidPackage);
    }
    let interval = if spec.follows_expires {
        field("! Expires: ")
            .and_then(expires_seconds)
            .unwrap_or(6 * HOUR)
            .clamp(4 * HOUR, DAY)
    } else {
        DAY
    };
    Ok((version, rules, interval))
}
/// `8 hours`, `5 days` or `4 days (update frequency)` in seconds.
fn expires_seconds(value: &str) -> Option<u64> {
    let mut words = value.split_whitespace();
    let count: u64 = words.next()?.parse().ok()?;
    let unit = match words.next()?.trim_end_matches('s') {
        "hour" => HOUR,
        "day" => DAY,
        _ => return None,
    };
    count.checked_mul(unit)
}
fn jitter() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|t| (t.as_nanos() as u64) ^ u64::from(std::process::id()))
        .unwrap_or(0)
        % (6 * 60 * 60 + 1)
}

#[cfg(test)]
impl OfficialStore {
    pub(super) fn root_for_test(&self) -> &Path {
        &self.root
    }
}
#[cfg(test)]
pub(super) fn object_name_for_test(hash: &[u8; 32]) -> String {
    object_name(hash)
}

#[cfg(any(test, feature = "test-official-store"))]
fn test_header(filter: OfficialFilter) -> String {
    let spec = spec(filter);
    let mut text = String::new();
    if spec.adblock_header {
        text.push_str("[Adblock Plus 2.0]\n! Version: 202609300001\n");
    } else {
        text.push_str("! Last modified: Wed, 30 Sep 2026 00:01:00 +0000\n! Expires: 8 hours\n");
    }
    text.push_str(spec.title);
    text.push('\n');
    if let Some(homepage) = spec.homepage {
        text.push_str(homepage);
        text.push('\n');
    }
    text
}

/// Stage two local packages through the real store for offline host tests.
#[cfg(feature = "test-official-store")]
pub fn stage_test_update(root: PathBuf, current: &str, candidate: &str) -> Result<(), StoreError> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let mut store = OfficialStore::open(root, 1, now)?;
    for (first, rules) in [(true, current), (false, candidate)] {
        let mut sources = Vec::new();
        for filter in OfficialFilter::ALL {
            let mut text = test_header(filter);
            if filter == OfficialFilter::EasyList {
                text.push_str("||doubleclick.com^\n");
                text.push_str(rules);
                text.push('\n');
            } else if filter == OfficialFilter::EasyPrivacy {
                text.push_str("||googletagmanager.com^\n");
            }
            // Keep the publisher's minimums without crowding the tested hosts.
            for n in 0..spec(filter).min_rules {
                text.push_str(&format!("||padding{n}.{}.test^\n", filter.id()));
            }
            while text.len() < spec(filter).min_bytes {
                text.push_str("! padding for the local list\n");
            }
            sources.push(store.put_source(
                filter,
                text.as_bytes(),
                FilterValidators::default(),
                None,
            )?);
        }
        let package = store.new_package(sources, now)?;
        let mut record = store.record.clone();
        record.highest_revision = package.identity.revision;
        if first {
            record.current = Some(package);
        } else {
            record.candidate = Some(package);
        }
        record.due = now + DAY;
        for schedule in &mut record.schedule {
            schedule.checked = Some(now);
            schedule.due = record.due;
        }
        store.persist(record)?;
    }
    Ok(())
}

/// A valid copy of `filter`'s list with enough rules for its spec.
#[cfg(test)]
pub(super) fn test_list(filter: OfficialFilter) -> Vec<u8> {
    let mut text = test_header(filter);
    for n in 0..12000 {
        text.push_str(&format!("||ads{n}.{}.example.invalid^\n", filter.id()));
    }
    text.into_bytes()
}

/// One valid descriptor per official list.
#[cfg(test)]
pub(super) fn test_sources(store: &OfficialStore, validators: &FilterValidators) -> Vec<Source> {
    OfficialFilter::ALL
        .into_iter()
        .map(|filter| {
            store
                .put_source(filter, &test_list(filter), validators.clone(), None)
                .unwrap()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn root() -> tempfile::TempDir {
        tempfile::tempdir_in(std::env::current_dir().unwrap()).unwrap()
    }

    #[test]
    fn a_candidate_is_not_current_and_publication_keeps_previous() {
        let directory = root();
        let path = directory.path().join("official");
        let mut store = OfficialStore::open(path.clone(), 100, 1000).unwrap();
        let sources = test_sources(&store, &FilterValidators::default());
        let package = store.new_package(sources, 1000).unwrap();
        let mut next = store.record.clone();
        next.highest_revision = package.identity.revision;
        next.candidate = Some(package.clone());
        next.due = 1000 + DAY;
        store.persist(next).unwrap();
        drop(store);
        let mut store = OfficialStore::open(path, 100, 1001).unwrap();
        assert!(store.record.current.is_none());
        assert_eq!(
            store.record.candidate.as_ref().unwrap().identity,
            package.identity
        );
        let mut next = store.record.clone();
        next.current = next.candidate.take();
        store.persist(next).unwrap();
        assert_eq!(
            store
                .catalog(store.record.current.as_ref().unwrap())
                .identity,
            package.identity
        );
        let mut changed = test_list(OfficialFilter::EasyList);
        changed.extend_from_slice(b"||another.example.invalid^\n");
        let mut sources = package.sources.clone();
        sources[0] = store
            .put_source(
                OfficialFilter::EasyList,
                &changed,
                FilterValidators::default(),
                Some(&package.sources[0]),
            )
            .unwrap();
        let newer = store.new_package(sources, 1002).unwrap();
        let mut next = store.record.clone();
        next.highest_revision = newer.identity.revision;
        next.previous = next.current.take();
        next.current = Some(newer.clone());
        store.persist(next).unwrap();
        store.collect().unwrap();
        assert_eq!(
            store.record.previous.as_ref().unwrap().identity,
            package.identity
        );
        assert_ne!(
            newer.identity.manifest_sha256,
            package.identity.manifest_sha256
        );
        assert!(store.cached_bytes(&package.sources[0]).is_ok());
    }

    #[test]
    fn corrupt_cached_bytes_cannot_satisfy_a_conditional_hit() {
        let directory = root();
        let store = OfficialStore::open(directory.path().join("official"), 100, 1000).unwrap();
        let source = store
            .put_source(
                OfficialFilter::EasyList,
                &test_list(OfficialFilter::EasyList),
                FilterValidators::default(),
                None,
            )
            .unwrap();
        let path = store.root.join(object_name(&source.sha256));
        atomic_write(&path, b"wrong source").unwrap();
        assert_eq!(store.cached_bytes(&source), Err(StoreError::ObjectCorrupt));
        // Untrusted multi-byte filenames cannot panic while parsing owned keys.
        atomic_write(&store.root.join(format!("{}.txt", "é".repeat(32))), b"x").unwrap();
        assert_eq!(store.collect(), Err(StoreError::UnsafePath));
    }

    #[test]
    fn manifest_identity_binds_sources_and_corrupt_state_uses_durable_backup() {
        let directory = root();
        let path = directory.path().join("official");
        let mut store = OfficialStore::open(path.clone(), 100, 1000).unwrap();
        let mut next = store.record.clone();
        next.due = 12345;
        store.persist(next).unwrap();
        atomic_write(&path.join("state.json"), b"not json").unwrap();
        drop(store);
        let recovered = OfficialStore::open(path, 100, 1001).unwrap();
        assert_eq!(recovered.record.due, 1000);
        let sources = test_sources(&recovered, &FilterValidators::default());
        let mut package = recovered.new_package(sources, 1000).unwrap();
        package.sources[0].sha256[0] ^= 1;
        let mut record = recovered.record.clone();
        record.highest_revision = package.identity.revision;
        record.current = Some(package);
        assert_eq!(
            validate_record(&record, 1001),
            Err(StoreError::StateCorrupt)
        );
    }

    #[test]
    fn each_list_is_checked_against_its_own_spec() {
        for filter in OfficialFilter::ALL {
            let (version, rules, interval) =
                validate_source(filter, std::str::from_utf8(&test_list(filter)).unwrap()).unwrap();
            assert_eq!(rules, 12000, "{filter:?}");
            assert_eq!(version.len(), 12);
            let expected = if filter == OfficialFilter::UblockQuickFixes {
                8 * HOUR
            } else {
                DAY
            };
            assert_eq!(interval, expected, "{filter:?}");
        }
        // uBO's lists carry no version; theirs comes from the modification date.
        let ublock = test_list(OfficialFilter::UblockFilters);
        let text = std::str::from_utf8(&ublock).unwrap();
        assert_eq!(
            validate_source(OfficialFilter::UblockFilters, text)
                .unwrap()
                .0,
            "202609300001"
        );
        // A list cannot pass as another one.
        assert_eq!(
            validate_source(OfficialFilter::EasyList, text),
            Err(StoreError::InvalidPackage)
        );
        let undated = text.replace("! Last modified:", "! Modified:");
        assert_eq!(
            validate_source(OfficialFilter::UblockFilters, &undated),
            Err(StoreError::InvalidPackage)
        );
    }

    #[test]
    fn quick_fixes_follow_their_expires_header_within_bounds() {
        let list = String::from_utf8(test_list(OfficialFilter::UblockQuickFixes)).unwrap();
        for (expires, interval) in [
            ("8 hours", 8 * HOUR),
            ("1 hour", 4 * HOUR),
            ("5 days", DAY),
            ("soon", 6 * HOUR),
        ] {
            let text = list.replace("! Expires: 8 hours", &format!("! Expires: {expires}"));
            assert_eq!(
                validate_source(OfficialFilter::UblockQuickFixes, &text)
                    .unwrap()
                    .2,
                interval,
                "{expires}"
            );
        }
        let missing = list.replace("! Expires: 8 hours\n", "");
        assert_eq!(
            validate_source(OfficialFilter::UblockQuickFixes, &missing)
                .unwrap()
                .2,
            6 * HOUR
        );
    }

    #[test]
    fn quick_fixes_may_shrink_where_the_daily_lists_may_not() {
        let directory = root();
        let store = OfficialStore::open(directory.path().join("official"), 100, 1000).unwrap();
        let sources = test_sources(&store, &FilterValidators::default());
        let shrink = |filter: OfficialFilter| {
            let text = String::from_utf8(test_list(filter)).unwrap();
            let kept: Vec<&str> = text.lines().take(5000).collect();
            format!("{}\n", kept.join("\n")).into_bytes()
        };
        for (index, filter) in OfficialFilter::ALL.into_iter().enumerate() {
            let result = store.put_source(
                filter,
                &shrink(filter),
                FilterValidators::default(),
                Some(&sources[index]),
            );
            assert_eq!(
                result.is_ok(),
                filter == OfficialFilter::UblockQuickFixes,
                "{filter:?}"
            );
        }
    }

    #[test]
    fn a_first_schema_state_keeps_its_downloaded_lists() {
        let directory = root();
        let path = directory.path().join("official");
        create_private_directory(&path).unwrap();
        let mut ids = Vec::new();
        let mut old_sources = Vec::new();
        for filter in [OfficialFilter::EasyList, OfficialFilter::EasyPrivacy] {
            let bytes = test_list(filter);
            let sha256 = Sha256::digest(&bytes);
            atomic_write(&path.join(object_name(&sha256)), &bytes).unwrap();
            ids.push(filter.id());
            old_sources.push(serde_json::json!({
                "sha256": sha256,
                "bytes": bytes.len(),
                "rules": 12000,
                "version": "202609300001",
                "etag": "\"stable\"",
                "last_modified": null,
            }));
        }
        let identity = |revision: u64| {
            serde_json::json!({
                "revision": revision,
                "manifest_sha256": vec![7u8; 32],
                "created_unix": 900,
                "expires_unix": 900 + 7 * DAY,
                "source_count": 2,
                "source_bytes": 1,
            })
        };
        let state = serde_json::json!({
            "schema": 1,
            "highest_revision": 101,
            "jitter": 60,
            "due": 5000,
            "attempted": 950,
            "checked": 950,
            "failure_streak": 0,
            "verification": 3,
            "current": { "identity": identity(101), "sources": old_sources },
            "previous": null,
            "candidate": null,
            "rejected": null,
        });
        atomic_write(
            &path.join("state.json"),
            &serde_json::to_vec(&state).unwrap(),
        )
        .unwrap();
        let mut store = OfficialStore::open(path.clone(), 100, 1000).unwrap();
        assert_eq!(store.record.highest_revision, 101);
        assert_eq!(store.record.jitter, 60);
        assert_eq!(store.record.verification, 3);
        assert!(store.record.current.is_none());
        assert!(store.record.schedule.iter().all(|s| s.due == 1000));
        let retained: Vec<&str> = store
            .record
            .retained
            .iter()
            .map(|s| s.id.as_str())
            .collect();
        assert_eq!(retained, ids);
        for filter in [OfficialFilter::EasyList, OfficialFilter::EasyPrivacy] {
            let prior = store.record.prior(filter).unwrap();
            assert_eq!(prior.etag.as_deref(), Some("\"stable\""));
            assert!(store.cached_bytes(prior).is_ok(), "{filter:?}");
        }
        assert!(store.record.prior(OfficialFilter::UblockFilters).is_none());
        // The worker's first persist writes the migrated state in the new schema.
        store.persist(store.record.clone()).unwrap();
        let written: Record =
            serde_json::from_slice(&std::fs::read(path.join("state.json")).unwrap()).unwrap();
        assert_eq!(written.schema, SCHEMA);
        assert_eq!(written.retained.len(), 2);
    }

    #[test]
    fn a_first_schema_state_keeps_its_previous_lists_when_the_current_ones_are_gone() {
        // A current object that is missing, or of the right size with other bytes.
        for tampered in [false, true] {
            migrates_to_previous_lists(tampered);
        }
    }

    fn migrates_to_previous_lists(tampered: bool) {
        let directory = root();
        let path = directory.path().join("official");
        create_private_directory(&path).unwrap();
        let source = |bytes: &[u8], version: &str| {
            serde_json::json!({
                "sha256": Sha256::digest(bytes),
                "bytes": bytes.len(),
                "rules": 12000,
                "version": version,
                "etag": null,
                "last_modified": null,
            })
        };
        let (mut current, mut previous) = (Vec::new(), Vec::new());
        for filter in [OfficialFilter::EasyList, OfficialFilter::EasyPrivacy] {
            let older = test_list(filter);
            atomic_write(&path.join(object_name(&Sha256::digest(&older))), &older).unwrap();
            previous.push(source(&older, "202609290001"));
            let mut newer = test_list(filter);
            newer.extend_from_slice(b"||newer.example.invalid^\n");
            // Only the second current list is on disk intact.
            let object = path.join(object_name(&Sha256::digest(&newer)));
            if filter == OfficialFilter::EasyPrivacy {
                atomic_write(&object, &newer).unwrap();
            } else if tampered {
                let mut other = newer.clone();
                *other.last_mut().unwrap() = b' ';
                atomic_write(&object, &other).unwrap();
            }
            current.push(source(&newer, "202609300001"));
        }
        let identity = |revision: u64| {
            serde_json::json!({
                "revision": revision,
                "manifest_sha256": vec![7u8; 32],
                "created_unix": 900,
                "expires_unix": 900 + 7 * DAY,
                "source_count": 2,
                "source_bytes": 1,
            })
        };
        let state = serde_json::json!({
            "schema": 1,
            "highest_revision": 102,
            "jitter": 60,
            "due": 5000,
            "attempted": 950,
            "checked": 950,
            "failure_streak": 0,
            "verification": 3,
            "current": { "identity": identity(102), "sources": current },
            "previous": { "identity": identity(101), "sources": previous },
            "candidate": null,
            "rejected": null,
        });
        atomic_write(
            &path.join("state.json"),
            &serde_json::to_vec(&state).unwrap(),
        )
        .unwrap();
        let store = OfficialStore::open(path.clone(), 100, 1000).unwrap();
        let versions: Vec<&str> = store
            .record
            .retained
            .iter()
            .map(|s| s.version.as_str())
            .collect();
        assert_eq!(
            versions,
            ["202609290001", "202609290001"],
            "tampered {tampered}"
        );
        for source in &store.record.retained {
            assert!(store.cached_bytes(source).is_ok(), "{}", source.id);
        }
    }

    #[test]
    fn a_record_from_before_the_other_ublock_lists_keeps_the_lists_it_has() {
        let directory = root();
        let path = directory.path().join("official");
        create_private_directory(&path).unwrap();
        let mut sources = Vec::new();
        for filter in &OfficialFilter::ALL[..4] {
            let bytes = test_list(*filter);
            // EasyPrivacy's copy is gone from disk.
            if *filter != OfficialFilter::EasyPrivacy {
                atomic_write(&path.join(object_name(&Sha256::digest(&bytes))), &bytes).unwrap();
            }
            sources.push(serde_json::json!({
                "id": filter.id(),
                "sha256": Sha256::digest(&bytes),
                "bytes": bytes.len(),
                "rules": 12000,
                "version": "202609300001",
                "etag": null,
                "last_modified": null,
                "interval": DAY,
            }));
        }
        let state = serde_json::json!({
            "schema": 2,
            "highest_revision": 102,
            "jitter": 60,
            "due": 5000,
            "attempted": 950,
            "checked": 950,
            "failure_streak": 0,
            "verification": 3,
            "current": {
                "identity": {
                    "revision": 102,
                    "manifest_sha256": vec![7u8; 32],
                    "created_unix": 900,
                    "expires_unix": 900 + 7 * DAY,
                    "source_count": 4,
                    "source_bytes": 1,
                },
                "sources": sources,
            },
            "previous": null,
            "candidate": null,
            "schedule": [
                { "due": 5000, "failure_streak": 0 },
                { "due": 5000, "failure_streak": 0 },
                { "due": 5000, "failure_streak": 0, "rejected": vec![9u8; 32] },
                { "due": 5000, "failure_streak": 0 },
            ],
            "retained": [],
        });
        atomic_write(
            &path.join("state.json"),
            &serde_json::to_vec(&state).unwrap(),
        )
        .unwrap();
        let store = OfficialStore::open(path, 100, 1000).unwrap();
        assert_eq!(store.record.schema, SCHEMA);
        assert_eq!(store.record.verification, 3);
        assert!(store.record.current.is_none());
        assert_eq!(store.record.schedule.len(), OfficialFilter::ALL.len());
        assert!(store.record.schedule.iter().all(|s| s.due == 1000));
        let kept: Vec<&str> = store
            .record
            .retained
            .iter()
            .map(|s| s.id.as_str())
            .collect();
        // EasyPrivacy's bytes are gone; uBlock Origin's filters were a different list.
        assert_eq!(kept, ["easylist", "ublock-quick-fixes"]);
        for source in &store.record.retained {
            assert!(store.cached_bytes(source).is_ok(), "{}", source.id);
        }
        assert!(store.record.prior(OfficialFilter::UblockFilters).is_none());
        // uBlock Origin's filters keep their rejected copy; no other list has one.
        for (filter, schedule) in OfficialFilter::ALL.iter().zip(&store.record.schedule) {
            let expected = (*filter == OfficialFilter::UblockFilters).then_some([9u8; 32]);
            assert_eq!(schedule.rejected, expected, "{}", filter.id());
        }
    }
}
