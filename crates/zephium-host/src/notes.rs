//! The notes folder service and its profile-scoped operations.
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use crate::{Client, Event, Events};
use zephium_app::{Command, Handle};
use zephium_core::ids::ProfileId;
use zephium_core::notes::{NoteCall, NoteError, NoteReply, NoteResponse};
use zephium_core::ports::store::Store;
use zephium_core::resources::ResourceContent;
use zephium_notes::legacy::LegacyNote;
use zephium_notes::{Host, NoteService};
use zephium_store::SqliteStore;

/// A store answer the one-time import waits for. The notes thread is the
/// only waiter, and a slow store only postpones the import to a later open.
const STORE_WAIT: Duration = Duration::from_secs(10);

struct DesktopHost {
    app: Events,
    store: Arc<SqliteStore>,
}

impl Host for DesktopHost {
    fn changed(&self, event: zephium_core::notes::NoteChanges) {
        self.app.send(Event::Notes(event));
    }

    fn reveal(&self, path: &Path) {
        let path = path.to_path_buf();
        self.app.send(Event::Reveal(path));
    }

    fn legacy_notes(&self, profile: ProfileId) -> Option<Vec<LegacyNote>> {
        let (send, receive) = std::sync::mpsc::sync_channel(1);
        self.store.legacy_notes(
            profile,
            Box::new(move |records| {
                let _ = send.send(records);
            }),
        );
        let records = receive.recv_timeout(STORE_WAIT).ok()??;
        Some(
            records
                .into_iter()
                .filter_map(|record| match record.draft.content {
                    ResourceContent::Note { document } => Some(LegacyNote {
                        id: record.id,
                        title: record.draft.title,
                        pinned: record.draft.pinned,
                        trashed: record.trashed,
                        updated_at: record.updated_at.parse().unwrap_or(0),
                        document,
                    }),
                    ResourceContent::Task { .. }
                    | ResourceContent::Object { .. }
                    | ResourceContent::Media { .. } => None,
                })
                .collect(),
        )
    }

    fn retire_legacy_notes(&self, profile: ProfileId, ids: Vec<String>) -> bool {
        let (send, receive) = std::sync::mpsc::sync_channel(1);
        self.store.retire_legacy_notes(
            profile,
            ids,
            Box::new(move |retired| {
                let _ = send.send(retired);
            }),
        );
        receive.recv_timeout(STORE_WAIT).unwrap_or(false)
    }
}

/// Starts the notes thread and hands it to the shell. Notes are optional:
/// if the thread cannot start, the browser runs and Notes reports itself
/// unavailable.
pub(crate) fn install(app: &Events, data_dir: &Path, store: Arc<SqliteStore>, shell: &Handle) {
    let host = Arc::new(DesktopHost {
        app: app.clone(),
        store,
    });
    match NoteService::start(data_dir.to_path_buf(), host) {
        Ok(service) => {
            let service: zephium_core::ports::notes::SharedNotes = Arc::new(service);
            if !shell.dispatch(Command::AttachNotes(zephium_app::NotesAttachment(service))) {
                crate::write_diagnostic(format_args!("notes: the shell refused its notes service"));
            }
        }
        Err(error) => {
            crate::write_diagnostic(format_args!("notes: service did not start: {error}"))
        }
    }
}

pub async fn note_call(caller: &Client, expected_profile: String, call: NoteCall) -> NoteReply {
    let failed = |error| NoteReply {
        profile: None,
        response: NoteResponse::Error { error },
    };
    if !caller.current() {
        return failed(NoteError::Unavailable);
    }
    if !call.validate() {
        return failed(NoteError::Invalid);
    }

    let Some(expected_profile) =
        ProfileId::parse(&expected_profile).filter(|id| id.to_string() == expected_profile)
    else {
        return failed(NoteError::Invalid);
    };
    let shell = caller.services.shell.clone();
    static NOTE_ADMISSION: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(8);
    let Ok(permit) = NOTE_ADMISSION.try_acquire() else {
        return failed(NoteError::Capacity);
    };
    let (send, receive) = tokio::sync::oneshot::channel();
    if !shell.dispatch(Command::NoteCall {
        expected_profile,
        call: Arc::new(call),
        done: zephium_app::NoteCompletion::new(move |reply| {
            let _permit = permit;
            let _ = send.send(reply);
        }),
    }) {
        return failed(NoteError::Unavailable);
    }
    match tokio::time::timeout(Duration::from_secs(8), receive).await {
        Ok(Ok(reply)) => reply,
        _ => failed(NoteError::OutcomeUnknown),
    }
}
