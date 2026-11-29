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
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Confirmation {
    Standard,
    AreaRule,
}

impl Confirmation {
    pub(crate) fn recheck(
        self,
        system: &crate::system::ProfileSystem<'_>,
        caller: &Caller,
        action: &Action,
        target: &Target,
    ) -> Result<(), Error> {
        if self == Self::AreaRule && !system.allows_control(caller, action, target) {
            return Err(Error::ConfirmDeclined);
        }
        Ok(())
    }
}

#[derive(Clone)]
pub struct Services {
    pub confirmation: Confirmation,
    pub agents: Arc<dyn AgentActions>,
    pub visits: Arc<DeskVisits>,
    pub resource_changed: Arc<ResourceNotice>,
    pub needs: Arc<ControlNeeds>,
    pub version: String,
}

pub type Mutation = Box<dyn FnOnce() -> Result<Value, Error> + Send>;
pub struct StartPermit<'a> {
    pub(crate) confirmation: Confirmation,
    pub(crate) system: crate::system::ProfileSystem<'a>,
    pub(crate) home: zephium_core::ids::ResourceId,
    pub(crate) execution: &'a Execution,
    pub(crate) action: &'a Action,
    pub(crate) target: &'a Target,
}
impl StartPermit<'_> {
    pub(crate) fn admit<T>(&self, start: impl FnOnce() -> T) -> Result<T, Error> {
        self.execution.commit(self.action, self.target, |caller| {
            self.confirmation
                .recheck(&self.system, caller, self.action, self.target)?;
            Ok(start())
        })
    }
}
pub type StartMutation = Box<
    dyn FnOnce(Option<WorkAreaId>, StartPermit<'_>) -> Result<zephium_agents::StartReceipt, Error>
        + Send,
>;
pub struct Gate {
    pub shell: crate::Handle,
    pub services: Services,
    pub execution: Execution,
    pub action: Action,
    pub target: Target,
}

impl Gate {
    pub(crate) async fn start(
        self,
        admit: StartMutation,
    ) -> Result<zephium_agents::StartReceipt, Error> {
        let op = Operation::Start(self.execution, self.target, Mutex::new(Some(admit)));
        match ControlCommand::submit(&self.shell, &self.services, op, self.action).await? {
            ResultValue::Started(receipt) => Ok(receipt),
            _ => Err(Error::Unavailable),
        }
    }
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
    Start(Execution, Target, Mutex<Option<StartMutation>>),
    Mutation(Execution, Target, Mutex<Option<Mutation>>),
    Resolve(Caller),
    Execute(Execution, Target),
}
pub enum ResultValue {
    Started(zephium_agents::StartReceipt),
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
    pub(crate) fn pending(
        services: &Services,
        operation: Operation,
        action: Action,
    ) -> (Arc<Self>, oneshot::Receiver<Result<ResultValue, Error>>) {
        let (tx, rx) = oneshot::channel();
        (
            Arc::new(Self {
                action,
                operation,
                services: services.clone(),
                reply: Mutex::new(Some(tx)),
            }),
            rx,
        )
    }
    pub async fn submit(
        shell: &crate::Handle,
        services: &Services,
        operation: Operation,
        action: Action,
    ) -> Result<ResultValue, Error> {
        let (request, rx) = Self::pending(services, operation, action);
        if !shell.dispatch(crate::Command::Control(request)) {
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
        {
            let saved = book.0.lock().unwrap();
            assert_eq!(saved.len(), 1);
            assert_eq!(
                (saved[0].profile, saved[0].desk, saved[0].baseline),
                (profile, desk, 50)
            );
            assert_eq!(saved[0].areas, vec![(area, 99)]);
        }
        assert!(book
            .update(profile, desk, 50, vec![(area, 50); 65])
            .is_err());
    }
}
