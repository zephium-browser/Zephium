use serde_json::Value;
use std::{
    fmt,
    sync::{Arc, Mutex},
};
use tokio::sync::oneshot;
use zephium_control::{
    catalog::Action,
    ports::{Caller, Execution, Target},
    wire::Error,
};

use super::{AgentActions, ControlNeeds};

pub type ResourceNotice =
    dyn Fn(zephium_core::ids::ProfileId, &zephium_core::resources::ResourceRecord) + Send + Sync;

use zephium_core::{
    ids::ProfileId,
    work::{WorkAreaId, WorkEnvironmentId},
};

#[derive(Default)]
pub struct DeskVisits(Mutex<std::collections::VecDeque<Visits>>);

struct Visits {
    profile: ProfileId,
    desk: WorkEnvironmentId,
    baseline: u64,
    areas: Vec<(WorkAreaId, u64)>,
}

impl DeskVisits {
    pub fn update(
        &self,
        profile: ProfileId,
        desk: WorkEnvironmentId,
        baseline: u64,
        areas: Vec<(WorkAreaId, u64)>,
    ) -> Result<(), Error> {
        if areas.len() > 64 || baseline >= (1 << 53) || areas.iter().any(|(_, at)| *at >= (1 << 53))
        {
            return Err(Error::Invalid);
        }
        let mut cache = self.0.lock().expect("desk visits");
        let existing = cache
            .iter()
            .position(|v| v.profile == profile && v.desk == desk);
        let mut next = Visits {
            profile,
            desk,
            baseline,
            areas,
        };
        if let Some(old) = existing.and_then(|i| cache.remove(i)) {
            next.baseline = old.baseline.max(next.baseline);
            for (id, at) in &mut next.areas {
                if let Some((_, old_at)) = old.areas.iter().find(|(old_id, _)| old_id == id) {
                    *at = (*at).max(*old_at);
                }
            }
            for (id, at) in old.areas {
                if next.areas.len() < 64 && !next.areas.iter().any(|(current, _)| *current == id) {
                    next.areas.push((id, at));
                }
            }
        }
        if cache.len() == 32 {
            cache.pop_front();
        }
        cache.push_back(next);
        Ok(())
    }

    pub(crate) fn since(
        &self,
        profile: ProfileId,
        desk: WorkEnvironmentId,
        area: WorkAreaId,
    ) -> Option<u64> {
        let cache = self.0.lock().expect("desk visits");
        let visit = cache
            .iter()
            .find(|v| v.profile == profile && v.desk == desk)?;
        Some(
            visit
                .areas
                .iter()
                .find(|(id, _)| *id == area)
                .map_or(visit.baseline, |(_, at)| *at),
        )
    }
}

#[derive(Clone)]
pub struct Services {
    pub agents: Arc<dyn AgentActions>,
    pub visits: Arc<DeskVisits>,
    pub resource_changed: Arc<ResourceNotice>,
    pub needs: Arc<ControlNeeds>,
    pub version: String,
}

pub type Mutation = Box<dyn FnOnce() -> Result<Value, Error> + Send>;
pub struct Gate {
    pub shell: crate::Handle,
    pub services: Services,
    pub execution: Execution,
    pub action: Action,
    pub target: Target,
}

impl Gate {
    pub async fn commit(self, mutation: Option<Mutation>) -> Result<Value, Error> {
        let op = match mutation {
            Some(f) => Operation::Mutation(self.execution, self.target, Mutex::new(Some(f))),
            None => Operation::Execute(self.execution, self.target),
        };
        match ControlCommand::submit(&self.shell, &self.services, op, self.action).await? {
            ResultValue::Result(value) => Ok(value),
            _ => Err(Error::Unavailable),
        }
    }
}

pub enum Operation {
    Mutation(Execution, Target, Mutex<Option<Mutation>>),
    Resolve(Caller),
    Execute(Execution, Target),
}
pub enum ResultValue {
    Target(Target),
    Result(Value),
}
type Reply = oneshot::Sender<Result<ResultValue, Error>>;
pub struct ControlCommand {
    pub action: Action,
    pub operation: Operation,
    pub services: Services,
    reply: Mutex<Option<Reply>>,
}
impl fmt::Debug for ControlCommand {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Control").field(&self.action.name()).finish()
    }
}
impl ControlCommand {
    pub fn finish(&self, value: Result<ResultValue, Error>) {
        if let Some(tx) = self.reply.lock().expect("control reply").take() {
            let _ = tx.send(value);
        }
    }
    pub async fn submit(
        shell: &crate::Handle,
        services: &Services,
        operation: Operation,
        action: Action,
    ) -> Result<ResultValue, Error> {
        let (tx, rx) = oneshot::channel();
        if !shell.dispatch(crate::Command::Control(Arc::new(Self {
            action,
            operation,
            services: services.clone(),
            reply: Mutex::new(Some(tx)),
        }))) {
            return Err(Error::Busy);
        }
        rx.await.map_err(|_| Error::Unavailable)?
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visits_stay_in_their_desk_and_ignore_late_older_marks() {
        let book = DeskVisits::default();
        let profile = ProfileId::generate();
        let desk = WorkEnvironmentId::generate();
        let area = WorkAreaId::generate();
        book.update(profile, desk, 50, vec![(area, 99)]).unwrap();
        book.update(profile, desk, 50, vec![]).unwrap();
        assert_eq!(book.since(profile, desk, area), Some(99));
        assert_eq!(book.since(profile, desk, WorkAreaId::generate()), Some(50));
        assert_eq!(book.since(ProfileId::generate(), desk, area), None);
        assert!(book
            .update(profile, desk, 50, vec![(area, 50); 65])
            .is_err());
    }
}
