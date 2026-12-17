use super::*;

pub enum Operation {
    User {
        area: SpaceId,
        call: AutomationCall,
    },
    Baseline {
        area: SpaceId,
        id: ResourceId,
        revision: u32,
        run: ResourceId,
    },
    Check {
        area: SpaceId,
        authority: RunAuthority,
        read: bool,
    },
    DraftDesk {
        area: SpaceId,
    },
    Clocks,
    Recover,
    Claim {
        area: SpaceId,
        id: ResourceId,
        revision: u32,
        cursor: i64,
        now: i64,
        task_date: Option<(String, String)>,
    },
    Finish {
        area: SpaceId,
        id: ResourceId,
        run: ResourceId,
        revision: u32,
        outcome: Box<Completion>,
        elapsed_ms: u64,
        now: i64,
    },
}

pub struct Clock {
    pub area: SpaceId,
    pub id: ResourceId,
    pub revision: u32,
    pub cursor: i64,
    pub retry_at: i64,
    pub queued: bool,
    pub trigger: AutomationTrigger,
    pub task_date: Option<(String, String)>,
}

pub const MAX_RUN_PAGES: u8 = 8;
pub const MAX_RUN_SECONDS: u64 = 120;

#[derive(Clone, Copy)]
pub struct RunAuthority {
    pub kind: crate::work::runtime::WorkExecutionAuthorization,
    pub run: ResourceId,
    pub revision: u32,
}

impl RunAuthority {
    pub fn admits(&self, a: &Automation, r: &AutomationRun) -> bool {
        self.run == r.id
            && r.automation == a.id
            && r.status == AutomationStatus::Running
            && self.revision == a.revision
            && self.kind
                == crate::work::runtime::WorkExecutionAuthorization::Automation {
                    id: a.id,
                    grant: a.grant_digest(),
                }
    }
}

impl Automation {
    pub fn grant_digest(&self) -> [u8; 32] {
        use sha2::{Digest, Sha256};
        let bytes = serde_json::to_vec(&(
            "automation-grant-v1",
            self.area,
            self.id,
            self.revision,
            &self.draft.recipe,
            &self.draft.trigger,
            &self.draft.grants,
        ))
        .expect("automation grant fields serialize");
        Sha256::digest(bytes).into()
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PendingStep {
    pub process: ResourceId,
    pub tab: crate::ids::ItemId,
    pub url: String,
    pub epoch: u64,
    pub read: u64,
    pub target: u16,
    pub verb: String,
    pub value: Option<String>,
    pub label: String,
}

impl PendingStep {
    pub fn valid(&self) -> bool {
        self.url.len() + self.label.len() + self.value.as_ref().map_or(0, String::len) <= 980
            && https(&self.url).is_some()
            && bounded(&self.label, 320)
            && !self.label.chars().any(char::is_control)
            && match self.verb.as_str() {
                "click" | "submit" => self.value.is_none(),
                "fill" | "select" => self
                    .value
                    .as_ref()
                    .is_some_and(|s| bounded(s, 256) && !s.chars().any(char::is_control)),
                _ => false,
            }
    }
}

pub struct Attempt {
    pub authority: RunAuthority,
    pub approved: Option<Box<PendingStep>>,
    pub remaining_ms: u64,
    pub automation: Box<Automation>,
    pub run: AutomationRun,
    pub baseline: Option<[u8; 32]>,
    pub previous_output: Option<String>,
}

#[derive(Default)]
pub struct Completion {
    pub pending: Option<PendingStep>,
    pub data: Option<crate::work::artifact::WorkArtifactDataV1>,
    pub output: Option<String>,
    pub sample: Option<PageSample>,
    pub diff: Option<AutomationDiff>,
    pub error: Option<AutomationRefusal>,
}

impl Completion {
    pub fn status(&self) -> AutomationStatus {
        match self.error {
            Some(AutomationRefusal::ApprovalRequired) => AutomationStatus::WaitingOnYou,
            Some(_) => AutomationStatus::Failed,
            None if self.output.is_some() => AutomationStatus::Done,
            None => AutomationStatus::Skipped,
        }
    }

    pub fn valid(&self) -> bool {
        self.pending.as_ref().is_none_or(PendingStep::valid)
            && (self.pending.is_some() == (self.error == Some(AutomationRefusal::ApprovalRequired)))
            && self.data.as_ref().is_none_or(|data| {
                self.output.is_some()
                    && data.lead_fault(0).is_none()
                    && serde_json::to_vec(data).is_ok_and(|bytes| bytes.len() <= MAX_TEXT)
            })
            && self.output.as_deref().is_none_or(|s| bounded(s, MAX_TEXT))
            && !(self.error.is_some() && self.output.is_some())
            && self
                .sample
                .as_ref()
                .is_none_or(|s| bounded(s.text(), MAX_WATCH_TEXT))
            && self
                .diff
                .as_ref()
                .is_none_or(|d| d.added.len() <= MAX_TEXT && d.removed.len() <= MAX_TEXT)
    }
}
pub enum Response {
    User(AutomationReply),
    Clocks(Vec<Clock>),
    Baseline(String),
    Attempt(Attempt),
    Settled { inbox: bool, notify_result: bool },
    Desk(WorkEnvironmentId),
    Applied,
}

pub const MAX_WATCH_TEXT: usize = 96 * 1024;
pub struct PageSample {
    text: String,
    digest: [u8; 32],
}
impl PageSample {
    pub fn new(text: String) -> Result<Self, AutomationRefusal> {
        use sha2::{Digest, Sha256};
        if !bounded(&text, MAX_WATCH_TEXT) {
            return Err(AutomationRefusal::Capacity);
        }
        let digest = Sha256::digest(text.as_bytes()).into();
        Ok(Self { text, digest })
    }
    pub fn text(&self) -> &str {
        &self.text
    }
    pub fn digest(&self) -> [u8; 32] {
        self.digest
    }
}
