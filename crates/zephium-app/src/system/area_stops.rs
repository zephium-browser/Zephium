use super::coordinator::WorkerProfile;
use crate::agent_sessions::{AgentSessions, Scope};
use std::sync::Mutex;
use tokio::sync::mpsc;
use zephium_agents::State;
use zephium_core::ids::{ProfileId, SpaceId};
use zephium_ipc::{OperationDisposition, OperationOutcome, OperationReason};

pub(crate) struct AreaStop {
    pub profile: ProfileId,
    pub sessions: Vec<(SpaceId, String)>,
    pub operation: Option<String>,
    pub resume: Box<dyn FnOnce() -> bool + Send>,
}

const LIMIT: usize = 8;
static WORKER: Mutex<Option<mpsc::WeakSender<AreaStop>>> = Mutex::new(None);

pub(crate) fn submit(request: AreaStop) -> bool {
    WORKER
        .lock()
        .expect("area stop worker")
        .as_ref()
        .and_then(mpsc::WeakSender::upgrade)
        .is_some_and(|tx| tx.try_send(request).is_ok())
}

pub(super) fn register() -> (mpsc::Sender<AreaStop>, mpsc::Receiver<AreaStop>) {
    let (tx, rx) = mpsc::channel(LIMIT);
    *WORKER.lock().expect("area stop worker") = Some(tx.downgrade());
    (tx, rx)
}

impl AreaStop {
    fn finish(self, stopped: bool, settled: &impl Fn(ProfileId, OperationDisposition)) {
        if stopped && (self.resume)() {
            return;
        }
        if let Some(operation_id) = self.operation {
            settled(
                self.profile,
                OperationDisposition {
                    operation_id,
                    outcome: OperationOutcome::Rejected,
                    reason: OperationReason::NativeDispatchRejected,
                },
            );
        }
    }

    async fn advance(&mut self, agents: &AgentSessions) -> Result<bool, ()> {
        let mut index = 0;
        while index < self.sessions.len() {
            let (space, id) = &self.sessions[index];
            let owner = Scope {
                profile: self.profile,
                space: *space,
            };
            match agents.live_state(owner, id) {
                Some(State::Stopping) => {}
                Some(_) => agents.stop(owner, id).await.map_err(|_| ())?,
                None => {
                    match agents.record(owner, id) {
                        Ok(r) if matches!(r.state, State::Stopped(_) | State::Failed(_)) => {}
                        Err(zephium_ipc::agent_session::AgentRefusalV1::NotFound) => {}
                        _ => return Err(()),
                    }
                    self.sessions.swap_remove(index);
                    continue;
                }
            }
            index += 1;
        }
        Ok(self.sessions.is_empty())
    }
}

pub(super) async fn advance(
    pending: &mut Vec<AreaStop>,
    profiles: &[WorkerProfile],
    agents: &AgentSessions,
    settled: &impl Fn(ProfileId, OperationDisposition),
) {
    let mut index = 0;
    while index < pending.len() {
        let request = &mut pending[index];
        let result = if profiles.iter().any(|p| p.profile == request.profile) {
            request.advance(agents).await
        } else {
            Err(())
        };
        match result {
            Ok(false) => index += 1,
            result => pending.swap_remove(index).finish(result.is_ok(), settled),
        }
    }
}

pub(super) fn accept(
    pending: &mut Vec<AreaStop>,
    request: AreaStop,
    settled: &impl Fn(ProfileId, OperationDisposition),
) {
    if pending.len() < LIMIT {
        pending.push(request);
    } else {
        request.finish(false, settled);
    }
}

pub(super) fn shutdown(
    pending: Vec<AreaStop>,
    rx: &mut mpsc::Receiver<AreaStop>,
    settled: &impl Fn(ProfileId, OperationDisposition),
) {
    rx.close();
    for request in pending {
        request.finish(false, settled);
    }
    while let Ok(request) = rx.try_recv() {
        request.finish(false, settled);
    }
}
