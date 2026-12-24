//! Bounded, crash-aware SQLite persistence behind one dedicated actor.

mod actor;
mod bounded_json;
mod essentials;
mod hub;
pub use hub::autofill::{
    form_entry_dedup_hash, StoredCardRecord, StoredFormEntryRecord, StoredLoginRecord,
    StoredNeverSaveRecord, UpsertCardInput, UpsertFormEntryInput, UpsertLoginInput,
};
pub use hub::media::{admit as admit_media, MediaAdmissionError, MediaStore};
pub use hub::profile_avatars::prepare_avatar_photo;
mod legacy;
mod migrations;
mod pane;
mod window_frame;
pub use window_frame::{WindowFrame, WindowMonitor, WindowRect};
#[cfg(target_os = "windows")]
mod windows_file_identity;

pub use actor::{
    AutofillStoreCall, AutofillStoreReply, PrismStoreCall, PrismStoreReply, SqliteStore,
};
pub use hub::prism_downloads::PrismJobRecord;
#[cfg(all(windows, feature = "work-execution"))]
pub use hub::WindowsWorkStorage;

mod work_frames;
mod work_migration_v2;
pub use work_frames::{WorkFrameRecord, WorkFrameStore};
