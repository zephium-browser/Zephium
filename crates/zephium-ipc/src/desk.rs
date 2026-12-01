use serde::{Deserialize, Serialize};
use specta::Type;
use zephium_core::ids::ResourceId;
use zephium_core::work::desk::{
    DeskCanvas, DeskDestination, DeskMoveItem, DeskPlacementChange, DeskPoint, DeskThingKind,
    DeskThingRef,
};
use zephium_core::work::environment::WorkEnvironmentSummary;
use zephium_core::work::{
    DeskPageId, WorkCommandId, WorkElementId, WorkEnvironmentId, WorkRevision,
};

#[derive(Clone, Debug, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum DeskIntentV1 {
    DeskThreads {
        desk: WorkEnvironmentId,
        after: Option<String>,
        limit: u16,
    },
    ThreadMoveMoment {
        desk: WorkEnvironmentId,
        moment: String,
        thread: zephium_core::work::ThreadId,
    },
    ThreadSplit {
        desk: WorkEnvironmentId,
        moment: String,
    },
    PagePin {
        desk: WorkEnvironmentId,
        page: DeskPageId,
        pinned: bool,
    },
    PageRestore {
        desk: WorkEnvironmentId,
        page: DeskPageId,
    },
    MomentLedger {
        desk: WorkEnvironmentId,
        moment: String,
    },
    List {
        after: Option<WorkEnvironmentId>,
        limit: u16,
    },
    Create {
        title: String,
    },
    Open {
        id: WorkEnvironmentId,
    },
    Rename {
        id: WorkEnvironmentId,
        revision: WorkRevision,
        title: String,
    },
    ConfirmDelete {
        id: WorkEnvironmentId,
    },
    Delete {
        id: WorkEnvironmentId,
        confirmation: WorkRevision,
    },
    Find {
        query: String,
        limit: u16,
    },
    HeldList {
        after: Option<String>,
        limit: u16,
    },
    HeldDelete {
        key: String,
        confirmation: WorkRevision,
    },
    HeldMove {
        key: String,
        confirmation: WorkRevision,
        space: String,
    },
    Contents {
        desk: WorkEnvironmentId,
    },
    Place {
        desk: WorkEnvironmentId,
        expected: WorkRevision,
        changes: Vec<DeskPlacementChange>,
    },
    Tidy {
        desk: WorkEnvironmentId,
        expected: WorkRevision,
        things: Vec<DeskThingRef>,
    },
    Add {
        desk: WorkEnvironmentId,
        command: WorkCommandId,
        resource_kind: DeskThingKind,
        resource: ResourceId,
        at: Option<DeskPoint>,
    },
    Remove {
        desk: WorkEnvironmentId,
        command: WorkCommandId,
        element: WorkElementId,
    },
    KeepDestination {
        search: String,
        id: String,
    },
    OpenPage {
        desk: WorkEnvironmentId,
        page: DeskPageId,
    },
    Move {
        command: WorkCommandId,
        from: WorkEnvironmentId,
        to: DeskDestination,
        items: Vec<DeskMoveItem>,
    },
    Merge {
        command: WorkCommandId,
        from: WorkEnvironmentId,
        into: WorkEnvironmentId,
    },
    Archive {
        command: WorkCommandId,
        id: WorkEnvironmentId,
    },
    Restore {
        id: WorkEnvironmentId,
    },
}

#[derive(Clone, Serialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DeskResponseV1 {
    Threads {
        view: zephium_core::work::threads::DeskThreads,
    },
    MomentLedger {
        contacts: Vec<zephium_core::work::threads::MomentContact>,
    },
    Listed {
        desks: Vec<WorkEnvironmentSummary>,
        next: Option<WorkEnvironmentId>,
        selected: Option<WorkEnvironmentId>,
        held: u16,
    },
    Selected {
        id: WorkEnvironmentId,
    },
    Renamed {
        id: WorkEnvironmentId,
        revision: WorkRevision,
    },
    Confirmation {
        id: WorkEnvironmentId,
        confirmation: WorkRevision,
        unreadable: u16,
    },
    Erased {
        files_pending: bool,
        held: u16,
    },
    Found {
        desks: Vec<WorkEnvironmentSummary>,
        held: u16,
    },
    Held {
        desks: Vec<HeldDeskV1>,
        next: Option<String>,
    },
    Contents {
        contents: DeskCanvas,
    },
    CanvasApplied {
        view_revision: WorkRevision,
        replayed: bool,
    },
    Moved {
        to: WorkEnvironmentId,
        replayed: bool,
    },
    Applied,
    Error {
        error: crate::work::WorkFailureV1,
    },
}

#[derive(Clone, Serialize, Type)]
pub struct HeldDeskV1 {
    pub key: String,
    pub id: Option<WorkEnvironmentId>,
    pub space: Option<String>,
    pub title: Option<String>,
    pub reason: HeldDeskReasonV1,
    pub confirmation: WorkRevision,
}

#[derive(Clone, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum HeldDeskReasonV1 {
    UnreadableIdentity,
    UnreadableBody,
    UnreadableView,
    UnreadableChildren,
    OwnershipConflict,
    MissingSpace,
}

impl From<zephium_core::work::desk::HeldDesk> for HeldDeskV1 {
    fn from(desk: zephium_core::work::desk::HeldDesk) -> Self {
        use zephium_core::work::desk::HeldDeskReason as Reason;
        Self {
            key: desk.key.to_string(),
            id: desk.id,
            space: desk.space.map(|space| space.to_string()),
            title: desk.title,
            reason: match desk.reason {
                Reason::UnreadableIdentity => HeldDeskReasonV1::UnreadableIdentity,
                Reason::UnreadableBody => HeldDeskReasonV1::UnreadableBody,
                Reason::UnreadableView => HeldDeskReasonV1::UnreadableView,
                Reason::UnreadableChildren => HeldDeskReasonV1::UnreadableChildren,
                Reason::OwnershipConflict => HeldDeskReasonV1::OwnershipConflict,
                Reason::MissingSpace => HeldDeskReasonV1::MissingSpace,
            },
            confirmation: desk.confirmation,
        }
    }
}
