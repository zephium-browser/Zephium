use crate::SharedStore;
use std::{sync::mpsc::sync_channel, time::Duration};
use zephium_core::{
    ids::ProfileId,
    ports::store::{SystemStoreCall, SystemStoreReply},
    resources::{ResourceCall, ResourceError, ResourceResponse},
    tasks::Date,
};

pub(crate) mod area_stops;
pub mod areas;
pub mod automations;
mod capture;
pub mod coordinator;
pub mod events;
pub mod extract;
pub mod github_sync;
pub mod inbox;
pub mod preamble;
pub mod reminders;
pub mod tasks;

pub struct ProfileSystem<'a> {
    pub store: &'a SharedStore,
    pub profile: ProfileId,
}

impl ProfileSystem<'_> {
    pub(crate) fn tasks_enabled(&self) -> bool {
        self.store.app_setting("tasks.enabled").as_deref() != Some("false")
    }

    pub(crate) fn system(&self, call: SystemStoreCall) -> Result<SystemStoreReply, ResourceError> {
        if !call.validate() {
            return Err(ResourceError::Invalid);
        }
        let incoming = matches!(
            call,
            SystemStoreCall::Tasks(zephium_core::ports::store::TaskStoreCall::CommitGithub(_))
        );
        let lost = if matches!(
            call,
            SystemStoreCall::Tasks(zephium_core::ports::store::TaskStoreCall::Commit(_))
        ) {
            ResourceError::OutcomeUnknown
        } else {
            ResourceError::Unavailable
        };
        let (tx, rx) = sync_channel(1);
        self.store.system_call(
            self.profile,
            call,
            Box::new(move |value| {
                let _ = tx.send(value);
            }),
        );
        let reply = if incoming {
            rx.recv().map_err(|_| ResourceError::Unavailable)?
        } else {
            rx.recv_timeout(Duration::from_secs(5)).map_err(|_| lost)?
        };
        match reply {
            SystemStoreReply::Error(e) => Err(e),
            v => Ok(v),
        }
    }

    pub(crate) fn resource(&self, call: ResourceCall) -> Result<ResourceResponse, ResourceError> {
        if !call.validate() {
            return Err(ResourceError::Invalid);
        }
        let (tx, rx) = sync_channel(1);
        self.store.resource_call(
            self.profile,
            call,
            Box::new(move |value| {
                let _ = tx.send(value);
            }),
        );
        match rx
            .recv_timeout(Duration::from_secs(5))
            .map_err(|_| ResourceError::OutcomeUnknown)?
        {
            ResourceResponse::Error { error } => Err(error),
            v => Ok(v),
        }
    }
}

pub(crate) fn today() -> Date {
    jiff::Zoned::now()
        .date()
        .to_string()
        .parse()
        .expect("current local date")
}
pub(crate) fn now() -> i64 {
    jiff::Timestamp::now().as_millisecond()
}

#[cfg(test)]
mod tests;
