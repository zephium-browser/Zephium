//! Bounded, crash-aware SQLite persistence behind one dedicated actor.

mod actor;
mod bounded_json;
mod desk_pictures;
mod essentials;
mod hub;
pub use hub::media::{admit as admit_media, MediaAdmissionError, MediaStore};
#[cfg(feature = "measure")]
pub use hub::product::WriteTiming;
pub use hub::product::{CanvasEdit, ProductEdit, ProductStore, RecordRows, RecordTable};
pub use hub::profile_avatars::prepare_avatar_photo;
pub use hub::{agent_sessions, github, map_cache};
mod legacy;
mod migrations;
mod pane;
mod window_frame;
pub use window_frame::{WindowFrame, WindowMonitor, WindowRect};
#[cfg(target_os = "windows")]
mod windows_file_identity;

pub use actor::SqliteStore;
pub use hub::control_clients::{
    ControlAuditClass, ControlAuditRecord, ControlClientPreset, ControlClientRecord,
    ControlStoreError, ControlStoreSnapshot,
};
#[cfg(feature = "migration-check")]
pub use hub::legacy_fixture;
pub use hub::StoreOpenError;
#[cfg(all(windows, feature = "work-execution"))]
pub use hub::WindowsWorkStorage;
pub use hub::{copy_before_upgrade, BeforeUpgrade};

mod work_frames;
mod work_migration_v2;
pub use work_frames::{WorkFrameRecord, WorkFrameStore};

/// Exact visit operations, serialized with the store's buffered visit writes.
pub enum VisitEdit {
    /// A page that was opened, and the words of the search it was found with.
    Record(String, Option<String>),
    /// The same at another time, for the gallery and the app check.
    #[cfg(debug_assertions)]
    Seed(zephium_core::ports::store::ImportedVisit, Option<String>),
    /// What a visited or kept page says, to find it by later.
    Words(String, String),
    /// Every page's words.
    ForgetWords,
    Title(i64, String),
    Remove(i64),
    Site(String),
    Range {
        start: i64,
        end: i64,
    },
}
/// A page somebody opened on several days and has not kept.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CameBack {
    pub url: String,
    pub title: String,
    pub days: u32,
}
/// Visits in the order they happened, newest first. Both bounds are Unix
/// seconds, the later one exclusive.
pub struct VisitSpan {
    pub query: String,
    pub start: i64,
    pub end: i64,
    /// The time and id of the last visit already read.
    pub before: Option<(i64, i64)>,
    pub limit: u32,
}
pub use hub::{
    import_browser, legacy_directory_id, lock_import_destination, lock_legacy_store, BrowserImport,
    ImportPlan, ImportProgress, StagedProfiles, IMPORT_REPORT,
};
