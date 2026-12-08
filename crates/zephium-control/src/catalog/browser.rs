use super::types::*;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

const BATCH_LIMIT: usize = 8;

macro_rules! record {
    ($name:ident { $( $(#[$attr:meta])* $field:ident : $ty:ty ),* $(,)? }) => {
        #[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
        #[serde(deny_unknown_fields)]
        pub struct $name { $( $(#[$attr])* pub $field: $ty ),* }
    };
}

record!(BrowserSession {
    request: SessionRequest,
});
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum SessionRequest {
    Start {
        space: Option<Id>,
        origin: Option<LinkUrl>,
        #[serde(default)]
        local_edits: bool,
    },
    List,
    End {
        session: Id,
    },
}
record!(BrowserSessionRow {
    id: Id,
    storage: SessionStorage,
    local_edits: bool,
    #[serde(default)]
    paused: bool,
    expires_in_ms: u32,
});
#[derive(Clone, Copy, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SessionStorage {
    SignedOut,
    SignedIn,
}
record!(BrowserSessionResult {
    sessions: Vec<BrowserSessionRow>,
});

record!(BrowserTab {
    session: Id,
    request: TabRequest,
});
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum TabRequest {
    New,
    List,
    Grant { tab: Id },
    Focus { tab: Id },
    Close { tab: Id },
}
record!(BrowserTabRow {
    id: Id,
    active: bool,
    document: Option<Id>,
});
record!(BrowserTabResult {
    tabs: Vec<BrowserTabRow>,
});

record!(BrowserNavigate {
    session: Id,
    tab: Id,
    url: LinkUrl,
});
record!(BrowserNavigationResult {
    action: BrowserVerdict,
    url: Option<String>,
    document: Option<Id>,
    status: Option<u16>,
});

record!(BrowserRef {
    revision: Id,
    reference: ElementRef,
});
record!(BrowserSnapshot {
    session: Id,
    tab: Id,
    scope: Option<BrowserRef>,
    since: Option<Id>,
});

record!(BrowserNode {
    reference: ElementRef,
    parent: Option<ElementRef>,
    role: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    text: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    states: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    actions: Vec<String>,
});
record!(BrowserSnapshotResult {
    document: Id,
    revision: Id,
    basis: Option<Id>,
    nodes: Vec<BrowserNode>,
    removed: Vec<ElementRef>,
    omitted: u32,
    truncated: bool,
    untrusted: True,
});

record!(BrowserRead {
    session: Id,
    tab: Id,
    scope: Option<BrowserRef>,
});
record!(BrowserLink {
    text: String,
    url: String,
});
record!(BrowserTable {
    headers: Vec<String>,
    rows: Vec<Vec<String>>,
});
record!(BrowserReadResult {
    document: Id,
    text: String,
    links: Vec<BrowserLink>,
    tables: Vec<BrowserTable>,
    truncated: bool,
    untrusted: True,
});

record!(BrowserAct {
    session: Id,
    tab: Id,
    revision: Id,
    #[schemars(length(min = 1, max = 8))]
    actions: Vec<PageAction>,
});
record!(PageAction {
    input: PageInput,
    expect: Option<BrowserCondition>,
});
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum PageInput {
    Click {
        reference: ElementRef,
    },
    Fill {
        reference: ElementRef,
        text: FillText,
    },
    Select {
        reference: ElementRef,
        option: ElementRef,
    },
    Check {
        reference: ElementRef,
        checked: bool,
    },
    Press {
        reference: Option<ElementRef>,
        key: BrowserKey,
    },
    Scroll {
        reference: Option<ElementRef>,
        x: i16,
        y: i16,
    },
    Hover {
        reference: ElementRef,
    },
    Drag {
        from: ElementRef,
        to: ElementRef,
    },
    Upload {
        reference: ElementRef,
        file: Id,
    },
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BrowserKey {
    Enter,
    Escape,
    Tab,
    Space,
    ArrowUp,
    ArrowDown,
    ArrowLeft,
    ArrowRight,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BrowserRefState {
    Visible,
    Enabled,
    Checked,
    Unchecked,
}
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum BrowserCondition {
    Text {
        text: PageText,
    },
    Url {
        url: LinkUrl,
    },
    RefState {
        target: BrowserRef,
        state: BrowserRefState,
    },
}
record!(BrowserActResult {
    actions: Vec<BrowserVerdict>,
    observation: Option<BrowserSnapshotResult>,
});
record!(BrowserWait {
    session: Id,
    tab: Id,
    condition: BrowserCondition,
    #[serde(default)]
    timeout_ms: Count<10000, 3000>,
});
record!(BrowserWaitResult {
    status: WaitStatus,
    observation: Option<BrowserSnapshotResult>,
});
#[derive(Clone, Copy, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum WaitStatus {
    Satisfied,
    TimedOut,
}

record!(BrowserScreenshot {
    session: Id,
    tab: Id,
    #[serde(default)]
    marks: bool,
});
record!(BrowserScreenshotResult {
    action: BrowserVerdict,
    png_base64: Option<String>,
    observation: Option<BrowserSnapshotResult>,
});

record!(BrowserDownload {
    session: Id,
    tab: Id,
    action: Id,
});
record!(BrowserDownloadResult {
    action: BrowserVerdict,
    file: Option<BrowserFile>,
});
record!(BrowserFile {
    id: Id,
    name: String,
    mime: String,
    size: u64,
});

record!(BrowserVerdict {
    id: Id,
    verdict: Verdict,
    reason: VerdictReason,
    before: Option<Id>,
    after: Option<Id>,
    evidence: Vec<BrowserEvidence>,
    recovery: Option<Recovery>,
});
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Verified,
    NotDispatched,
    EffectUnconfirmed,
    Blocked,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum VerdictReason {
    Committed,
    VerifiedEffect,
    StaleReference,
    Obscured,
    Disabled,
    BlockedOrigin,
    #[serde(rename = "taken_over")]
    Takeover,
    ApprovalRequired,
    ReadOnlyLease,
    Unsupported,
    NoDocument,
    NoDownload,
    ScreenshotProtected,
    ExpectationNotMet,
    NativeRefused,
    NativeUnsettled,
    BatchStopped,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BrowserEvidence {
    DocumentCommitted,
    EffectObserved,
    ExpectationSatisfied,
    RedactedViewport,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Recovery {
    Snapshot,
    InspectBeforeRetrying,
    CheckDestination,
    WaitForPerson,
    ChooseSupportedOperation,
}

pub(super) fn valid_batch(p: &BrowserAct) -> bool {
    (1..=BATCH_LIMIT).contains(&p.actions.len())
        && p.actions.iter().all(|a| match &a.input {
            PageInput::Scroll { x, y, .. } => {
                (x != &0 || y != &0) && x.unsigned_abs() <= 2048 && y.unsigned_abs() <= 2048
            }
            _ => true,
        })
}
