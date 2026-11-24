//! A desk's durable searches, pages and pictures. Host-only: these records
//! carry addresses, so they are never decoded from IPC or sent to the frame.
use super::environment::WorkEnvironmentSummary;
use super::*;
use crate::home::{PageRow, SearchId, SearchKind};
use crate::ids::{ItemId, ProfileId, SpaceId};
use crate::search::SearchEngine;
use sha2::{Digest, Sha256};

pub const MAX_DESKS_PER_PROFILE: usize = 2048;
pub const MAX_DESK_SEARCHES: usize = 32;
pub const MAX_DESK_PAGES: usize = 256;
pub const MAX_DESK_TAB_PAGES: usize = crate::session::MAX_SESSION_ITEMS;
pub const MAX_DESK_SEARCH_TEXT_BYTES: usize = crate::home::MAX_SEARCH_TEXT_BYTES;
pub const MAX_DESK_SEARCH_BODY_BYTES: usize = 64 * 1024;
pub const MAX_DESK_PAGE_URL_BYTES: usize = 8 * 1024;
pub const MAX_DESK_PAGE_TITLE_BYTES: usize = crate::home::MAX_PAGE_TITLE_BYTES;
pub const MAX_DESK_PAGE_HOST_BYTES: usize = crate::home::MAX_PAGE_HOST_BYTES;
pub const MAX_DESK_ROW_ENTRY_BYTES: usize = 64;
pub const DESK_ASSET_DIGEST_BYTES: usize = 32;
/// Searches and pages of every desk in a profile, apart from Work's budget.
pub const MAX_DESK_PAYLOAD_BYTES: usize = 64 * 1024 * 1024;
pub const MAX_DESK_PICTURE_BYTES: usize = 1024 * 1024;
pub const MAX_DESK_PICTURE_DIMENSION: u32 = 8192;
pub const MAX_DESK_PICTURES: usize = 512;
pub const MAX_PROFILE_PICTURES: usize = 8192;
pub const MAX_PROFILE_PICTURE_BYTES: u64 = 256 * 1024 * 1024;
/// A desk not opened for this long keeps its structure and loses its pictures.
pub const DESK_PICTURE_RETENTION_MS: u64 = 30 * 24 * 60 * 60 * 1000;
pub const MAX_DESK_FIND_QUERY_BYTES: usize = 256;
pub const MAX_DESK_FIND_RESULTS: usize = 32;
pub const MAX_DESK_FIND_TERMS: usize = 8;
/// Desks one erasure call removes; a caller repeats while `more` is set.
pub const MAX_DESKS_PER_ERASURE: usize = 64;
/// Desks in front that a startup tidy must leave alone.
pub const MAX_DESKS_KEPT: usize = 64;
const MAX_MILLIS: u64 = i64::MAX as u64;

fn bounded(text: &str, max: usize) -> Result<(), WorkError> {
    if text.len() > max {
        return Err(WorkError::Capacity);
    }
    if text.chars().any(char::is_control) {
        return Err(WorkError::Invalid);
    }
    Ok(())
}

fn required(text: &str, max: usize) -> Result<(), WorkError> {
    bounded(text, max)?;
    if text.trim().is_empty() {
        return Err(WorkError::Invalid);
    }
    Ok(())
}

fn millis(value: u64) -> Result<(), WorkError> {
    if value > MAX_MILLIS {
        return Err(WorkError::Invalid);
    }
    Ok(())
}

/// The sixteen-digit lowercase hexadecimal wire form of a search identity.
pub mod search_hex {
    use crate::home::SearchId;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(id: &SearchId, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&id.to_string())
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<SearchId, D::Error> {
        let value = String::deserialize(deserializer)?;
        SearchId::parse(&value).ok_or_else(|| serde::de::Error::custom("invalid search id"))
    }
}

/// The map of one search exactly as the desktop folds it. Opaque here: the
/// store checks its size and that it is a JSON object carrying its own `v`.
#[derive(Clone, PartialEq, Eq)]
pub struct DeskSearchBody(String);
impl DeskSearchBody {
    pub fn failed() -> Self {
        Self(r#"{"v":1,"failed":true}"#.into())
    }

    pub fn new(body: String) -> Result<Self, WorkError> {
        if body.is_empty() {
            return Err(WorkError::Invalid);
        }
        if body.len() > MAX_DESK_SEARCH_BODY_BYTES {
            return Err(WorkError::Capacity);
        }
        #[derive(Deserialize)]
        struct Version {
            #[serde(rename = "v")]
            _version: std::num::NonZeroU32,
        }
        serde_json::from_str::<Version>(&body).map_err(|_| WorkError::Invalid)?;
        if !body.trim_start().starts_with('{') {
            return Err(WorkError::Invalid);
        }
        Ok(Self(body))
    }
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct DeskSearch {
    pub id: SearchId,
    pub text: String,
    pub kind: SearchKind,
    pub engine: SearchEngine,
    pub asked_ms: u64,
    pub body: DeskSearchBody,
}
impl DeskSearch {
    pub fn validate(&self) -> Result<(), WorkError> {
        required(&self.text, MAX_DESK_SEARCH_TEXT_BYTES)?;
        millis(self.asked_ms)
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct DeskPage {
    pub id: DeskPageId,
    pub search: Option<SearchId>,
    pub parent: Option<DeskPageId>,
    pub row: Option<PageRow>,
    /// The tab showing it, while one does.
    pub tab: Option<ItemId>,
    pub url: String,
    pub title: String,
    pub host: String,
    pub opened_ms: u64,
    pub closed_ms: Option<u64>,
}
impl DeskPage {
    pub fn validate(&self) -> Result<(), WorkError> {
        if self.url.is_empty() {
            return Err(WorkError::Invalid);
        }
        bounded(&self.url, MAX_DESK_PAGE_URL_BYTES)?;
        if self.url.chars().any(char::is_whitespace) || url::Url::parse(&self.url).is_err() {
            return Err(WorkError::Invalid);
        }
        bounded(&self.title, MAX_DESK_PAGE_TITLE_BYTES)?;
        bounded(&self.host, MAX_DESK_PAGE_HOST_BYTES)?;
        if let Some(row) = &self.row {
            validate_row(row)?;
            if self.search.is_none() {
                return Err(WorkError::Invalid);
            }
        }
        if self.parent == Some(self.id) {
            return Err(WorkError::Invalid);
        }
        millis(self.opened_ms)?;
        if let Some(closed) = self.closed_ms {
            millis(closed)?;
            if closed < self.opened_ms {
                return Err(WorkError::Invalid);
            }
        }
        Ok(())
    }
}

fn validate_row(row: &PageRow) -> Result<(), WorkError> {
    required(&row.entry, MAX_DESK_ROW_ENTRY_BYTES)
}

/// What on a desk a picture shows; one picture per node.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum DeskPictureNode {
    Results {
        #[serde(with = "search_hex")]
        search: SearchId,
    },
    Row {
        #[serde(with = "search_hex")]
        search: SearchId,
        slot: u8,
        entry: String,
    },
    Page {
        page: DeskPageId,
    },
    Asset {
        element: WorkElementId,
        digest: [u8; DESK_ASSET_DIGEST_BYTES],
    },
    Frame {
        attempt: WorkAttemptId,
        step: WorkStepId,
    },
}
impl DeskPictureNode {
    pub fn asset_digest(bytes: &[u8]) -> [u8; DESK_ASSET_DIGEST_BYTES] {
        Sha256::digest(bytes).into()
    }
    pub fn validate(&self) -> Result<(), WorkError> {
        match self {
            Self::Row { entry, .. } => required(entry, MAX_DESK_ROW_ENTRY_BYTES),
            _ => Ok(()),
        }
    }
    /// The canonical text a stored row keeps for this node.
    pub fn key(&self) -> Result<String, WorkError> {
        serde_json::to_string(self).map_err(|_| WorkError::Invalid)
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct DeskPictureKey {
    pub environment: WorkEnvironmentId,
    pub node: DeskPictureNode,
}

/// A picture's file stem: 32 lowercase hexadecimal digits derived from its
/// node, so a name never carries page text and is the same on every write.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DeskPictureName(String);
impl DeskPictureName {
    pub const LEN: usize = 32;
    pub fn of(node: &DeskPictureNode) -> Result<Self, WorkError> {
        let digest = Sha256::digest(node.key()?.as_bytes());
        Ok(Self(
            digest[..Self::LEN / 2]
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect(),
        ))
    }
    pub fn parse(value: &str) -> Option<Self> {
        (value.len() == Self::LEN
            && value
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
        .then(|| Self(value.to_owned()))
    }
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeskPictureMime {
    Jpeg,
    Png,
}
impl DeskPictureMime {
    pub fn sniff(bytes: &[u8]) -> Option<Self> {
        if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            Some(Self::Png)
        } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
            Some(Self::Jpeg)
        } else {
            None
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Jpeg => "image/jpeg",
            Self::Png => "image/png",
        }
    }
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "image/jpeg" => Some(Self::Jpeg),
            "image/png" => Some(Self::Png),
            _ => None,
        }
    }
    pub fn extension(self) -> &'static str {
        match self {
            Self::Jpeg => "jpg",
            Self::Png => "png",
        }
    }
}

/// Picture bytes for the native media route, never an IPC projection.
#[derive(Clone, PartialEq, Eq)]
pub struct DeskPictureBytes(pub Vec<u8>);

#[derive(Clone, PartialEq, Eq)]
pub struct DeskPictureEntry {
    pub node: DeskPictureNode,
    pub name: DeskPictureName,
    pub mime: DeskPictureMime,
    pub bytes: u32,
    pub seen_ms: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TabDesk {
    pub profile: ProfileId,
    pub space: SpaceId,
    pub desk: WorkEnvironmentId,
    pub page: DeskPageId,
}

/// Host-only desk operations. Never decoded from IPC or model output: the
/// application actor admits each one for the profile and Space it owns.
#[derive(Clone)]
pub enum DeskCall {
    HeldList {
        after: Option<i64>,
        limit: u16,
    },
    HeldDelete {
        key: i64,
        expected: WorkRevision,
    },
    HeldMove {
        key: i64,
        expected: WorkRevision,
        space: SpaceId,
    },
    /// Every search and page of one desk, with their addresses.
    Read {
        id: WorkEnvironmentId,
    },
    /// Rebuilds the durable page bindings of restored tabs.
    TabPages {
        live: Vec<ItemId>,
        limit: usize,
    },
    SweepTabClaims {
        agreements: Vec<(ItemId, TabDesk)>,
    },
    /// Reads the tree and its picture roster without computing a deletion token.
    Contents {
        id: WorkEnvironmentId,
    },
    SearchSave {
        environment: WorkEnvironmentId,
        search: DeskSearch,
    },
    RetrySearch {
        environment: WorkEnvironmentId,
        space: SpaceId,
        search: DeskSearch,
        results: Option<DeskPage>,
    },
    /// Adds or replaces one page; `tab: None` detaches it from its tab.
    PageSave {
        environment: WorkEnvironmentId,
        page: DeskPage,
    },
    PageBind {
        space: SpaceId,
        environment: WorkEnvironmentId,
        page: DeskPage,
        existing: bool,
    },
    PageDetach {
        environment: WorkEnvironmentId,
        page: DeskPageId,
        tab: ItemId,
        closed_ms: u64,
    },
    /// The tab closed: the node stays with its address, title and picture.
    PageClose {
        environment: WorkEnvironmentId,
        page: DeskPageId,
        closed_ms: u64,
    },
    PicturePut {
        key: DeskPictureKey,
        mime: DeskPictureMime,
        bytes: Vec<u8>,
    },
    TabPicturePut {
        binding: TabDesk,
        tab: ItemId,
        key: DeskPictureKey,
        mime: DeskPictureMime,
        bytes: Vec<u8>,
    },
    PictureRead {
        environment: WorkEnvironmentId,
        name: DeskPictureName,
    },
    PictureList {
        environment: WorkEnvironmentId,
    },
    /// Removes the desk, its pictures, and what only it referenced: its
    /// objectives with their runs and the pictures fetched for it.
    Delete {
        id: WorkEnvironmentId,
        space: SpaceId,
        expected: WorkRevision,
    },
    /// The Space is gone: removes its desks the same way, a batch at a time.
    DeleteSpace {
        space: SpaceId,
    },
    /// Startup only, after a session restore that fully succeeded: removes
    /// desks whose Space the restored session no longer has.
    ForgetMissingSpaces,
    /// The person left this desk; it goes if nothing was ever done on it.
    Leave {
        id: WorkEnvironmentId,
    },
    /// Startup: removes every untouched desk except the ones in front.
    RemoveUntouched {
        keep: Vec<WorkEnvironmentId>,
    },
    Find {
        space: SpaceId,
        query: String,
        limit: u16,
    },
    /// The desk that holds this objective, most recently opened first.
    OwnerOf {
        objective: WorkId,
    },
    /// Moves agent frames from the old per-profile folder under their desks.
    ImportFrames,
}
pub fn find_terms(query: &str) -> impl Iterator<Item = &str> {
    query
        .split(|c: char| !c.is_alphanumeric())
        .filter(|term| !term.is_empty())
}

pub fn validate_desk_find(query: &str, limit: u16) -> Result<(), WorkError> {
    bounded(query, MAX_DESK_FIND_QUERY_BYTES)?;
    if find_terms(query).nth(MAX_DESK_FIND_TERMS).is_some() {
        return Err(WorkError::Capacity);
    }
    validate_result_limit(limit, MAX_DESK_FIND_RESULTS)
}

pub fn validate_held_desk_limit(limit: u16) -> Result<(), WorkError> {
    validate_result_limit(limit, MAX_HELD_DESK_RESULTS)
}

fn validate_result_limit(limit: u16, maximum: usize) -> Result<(), WorkError> {
    if limit == 0 || usize::from(limit) > maximum {
        return Err(WorkError::Invalid);
    }
    Ok(())
}

impl DeskCall {
    pub fn validate(&self) -> Result<(), WorkError> {
        match self {
            Self::HeldList { limit, .. } => validate_held_desk_limit(*limit),
            Self::SearchSave { search, .. } => search.validate(),
            Self::RetrySearch {
                search, results, ..
            } => {
                search.validate()?;
                if let Some(page) = results {
                    page.validate()?;
                    if page.tab.is_some()
                        || page.closed_ms.is_none()
                        || page.search != Some(search.id)
                        || page.parent.is_some()
                        || page.row.is_some()
                    {
                        return Err(WorkError::Invalid);
                    }
                }
                Ok(())
            }
            Self::SweepTabClaims { agreements } if agreements.len() > MAX_DESK_TAB_PAGES => {
                Err(WorkError::Capacity)
            }
            Self::PageSave { page, .. } => page.validate(),
            Self::PageBind { page, .. } => {
                page.validate()?;
                if page.tab.is_none() || page.closed_ms.is_some() {
                    return Err(WorkError::Invalid);
                }
                Ok(())
            }
            Self::PageClose { closed_ms, .. } | Self::PageDetach { closed_ms, .. } => {
                millis(*closed_ms)
            }
            Self::TabPages { live, limit }
                if live.len() > MAX_DESK_TAB_PAGES || *limit > MAX_DESK_TAB_PAGES =>
            {
                Err(WorkError::Capacity)
            }
            Self::PicturePut { key, mime, bytes }
            | Self::TabPicturePut {
                key, mime, bytes, ..
            } => {
                if bytes.is_empty() {
                    return Err(WorkError::Invalid);
                }
                if bytes.len() > MAX_DESK_PICTURE_BYTES {
                    return Err(WorkError::Capacity);
                }
                if DeskPictureMime::sniff(bytes) != Some(*mime) {
                    return Err(WorkError::Invalid);
                }
                key.node.validate()
            }
            Self::Find { query, limit, .. } => validate_desk_find(query, *limit),
            Self::RemoveUntouched { keep } if keep.len() > MAX_DESKS_KEPT => {
                Err(WorkError::Capacity)
            }
            _ => Ok(()),
        }
    }
}

pub const MAX_HELD_DESK_RESULTS: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeldDeskReason {
    UnreadableIdentity,
    UnreadableBody,
    UnreadableView,
    UnreadableChildren,
    OwnershipConflict,
    MissingSpace,
}

#[derive(Clone)]
pub struct HeldDesk {
    pub key: i64,
    pub id: Option<WorkEnvironmentId>,
    pub space: Option<SpaceId>,
    pub title: Option<String>,
    pub reason: HeldDeskReason,
    pub confirmation: WorkRevision,
}

#[derive(Clone)]
pub struct DeskRecord {
    pub id: WorkEnvironmentId,
    pub space: SpaceId,
    /// The confirmation for the content and incarnation removed by Delete.
    pub revision: WorkRevision,
    pub searches: Vec<DeskSearch>,
    pub pages: Vec<DeskPage>,
    /// The 30-day rule removed this desk's pictures.
    pub pictures_dropped: bool,
    /// Stored rows that no longer validate; they are left as they are.
    pub unreadable: u16,
}

#[derive(Clone)]
pub struct DeskContents {
    pub id: WorkEnvironmentId,
    pub space: SpaceId,
    pub searches: Vec<DeskSearch>,
    pub pages: Vec<DeskPage>,
    pub pictures: Vec<DeskPictureEntry>,
    pub pictures_dropped: bool,
    pub held_pictures: u16,
    pub unreadable: u16,
}

#[derive(Clone, Debug)]
pub struct DeskTabPage {
    pub profile: crate::ids::ProfileId,
    pub desk: WorkEnvironmentId,
    pub space: SpaceId,
    pub page: DeskPage,
}

impl DeskTabPage {
    pub fn agreement(&self) -> TabDesk {
        TabDesk {
            profile: self.profile,
            space: self.space,
            desk: self.desk,
            page: self.page.id,
        }
    }
}

#[derive(Clone, Default)]
pub struct DeskTabPages {
    pub pages: Vec<DeskTabPage>,
    pub truncated: bool,
    pub unreadable: u32,
}

/// What an erasure removed. `works` and `media` name what callers must drop
/// from their own caches; `files_pending` means the journal will finish the
/// file removal on a later open.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DeskErasure {
    pub desks: Vec<WorkEnvironmentId>,
    pub works: Vec<WorkId>,
    /// Content digests of fetched media whose records were removed.
    pub media: Vec<String>,
    pub files_pending: bool,
    pub more: bool,
    /// Selected desks whose stored identity is unreadable; they were kept.
    pub held: u16,
}

#[derive(Clone)]
pub enum DeskReply {
    Held {
        desks: Vec<HeldDesk>,
        next: Option<i64>,
    },
    Desk(Box<DeskRecord>),
    TabPages(DeskTabPages),
    Contents(Box<DeskContents>),
    Saved,
    Picture {
        mime: DeskPictureMime,
        bytes: DeskPictureBytes,
    },
    PictureStored {
        name: DeskPictureName,
    },
    Pictures(Vec<DeskPictureEntry>),
    PicturesWithHeld {
        pictures: Vec<DeskPictureEntry>,
        held: u16,
    },
    Erased(DeskErasure),
    Found(Vec<WorkEnvironmentSummary>),
    FoundWithHeld {
        matches: Vec<WorkEnvironmentSummary>,
        held: u16,
    },
    Owner(Option<WorkEnvironmentId>),
    /// `moved` and `dropped` count frames whose old files are gone; `kept`
    /// frames stay in the old folder (no desk holds their live work, or their
    /// picture cannot be used); `more` means another call has work to do.
    Imported {
        moved: u16,
        dropped: u16,
        kept: u16,
        more: bool,
    },
}

macro_rules! redacted {
    ($($kind:ty),+) => { $(impl std::fmt::Debug for $kind {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.write_str(concat!(stringify!($kind), "([content redacted])")) }
    })+ };
}
redacted!(
    DeskSearchBody,
    DeskSearch,
    DeskPage,
    DeskPictureNode,
    DeskPictureKey,
    DeskPictureBytes,
    DeskPictureEntry,
    DeskCall,
    DeskRecord,
    DeskContents,
    DeskReply
);

#[cfg(test)]
mod tests;
