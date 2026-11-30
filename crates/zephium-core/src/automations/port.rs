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
        outcome: Completion,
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

pub struct Attempt {
    pub automation: Automation,
    pub run: AutomationRun,
    pub baseline: Option<[u8; 32]>,
}

#[derive(Default)]
pub struct Completion {
    pub output: Option<String>,
    pub sample: Option<PageSample>,
    pub diff: Option<AutomationDiff>,
    pub error: Option<AutomationRefusal>,
}

impl Completion {
    pub fn status(&self) -> AutomationStatus {
        match self.error {
            Some(AutomationRefusal::GrantRequired | AutomationRefusal::ApprovalRequired) => {
                AutomationStatus::WaitingOnYou
            }
            Some(_) => AutomationStatus::Failed,
            None if self.output.is_some() => AutomationStatus::Done,
            None => AutomationStatus::Skipped,
        }
    }

    pub fn valid(&self) -> bool {
        self.output.as_deref().is_none_or(|s| bounded(s, MAX_TEXT))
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
    Settled { inbox: bool },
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
