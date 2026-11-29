use super::*;
use crate::{OperationLedger, OperationRecord, MAX_OPERATION_LEDGER_ENTRIES};
use sha2::{Digest, Sha256};
use zephium_core::inbox::{InboxEffect, InboxId};

pub(crate) struct Entry {
    profile: ProfileId,
    receipt: Arc<str>,
    calls: usize,
    deferred: bool,
}

pub(crate) struct Reservation {
    ledger: OperationLedger,
    id: String,
    receipt: Arc<str>,
}

fn operation_id(profile: ProfileId, receipt: &str) -> Result<String, ResourceError> {
    if !zephium_core::resources::valid_request(receipt) {
        return Err(ResourceError::Invalid);
    }
    let digest = Sha256::new()
        .chain_update(b"zephium.task.receipt.v1")
        .chain_update(profile.bytes())
        .chain_update(receipt)
        .finalize();
    Ok(format!(
        "{:016x}",
        u64::from_be_bytes(digest[..8].try_into().unwrap())
    ))
}

impl Reservation {
    pub(super) fn new(
        ledger: &OperationLedger,
        profile: ProfileId,
        receipt: &str,
    ) -> Result<Self, ResourceError> {
        let id = operation_id(profile, receipt)?;
        let mut inner = ledger.inner.lock().unwrap();
        let receipt = if let Some(entry) = inner.receipts.get_mut(&id) {
            if entry.profile != profile || entry.receipt.as_ref() != receipt {
                return Err(ResourceError::Conflict);
            }
            entry.calls += 1;
            entry.receipt.clone()
        } else {
            if inner.entries.contains_key(&id)
                || inner.entries.len() >= MAX_OPERATION_LEDGER_ENTRIES
            {
                return Err(ResourceError::Capacity);
            }
            inner.entries.insert(id.clone(), OperationRecord::Pending);
            inner.order.push_back(id.clone());
            let receipt: Arc<str> = receipt.into();
            inner.receipts.insert(
                id.clone(),
                Entry {
                    profile,
                    receipt: receipt.clone(),
                    calls: 1,
                    deferred: false,
                },
            );
            receipt
        };
        Ok(Self {
            ledger: ledger.clone(),
            id,
            receipt,
        })
    }

    fn project(&self, receipt: &mut String) -> bool {
        if self.receipt.as_ref() != receipt {
            return false;
        }
        if let Some(entry) = self.ledger.inner.lock().unwrap().receipts.get_mut(&self.id) {
            if Arc::ptr_eq(&entry.receipt, &self.receipt) {
                entry.deferred = true;
            }
        }
        receipt.clone_from(&self.id);
        true
    }
}

impl Drop for Reservation {
    fn drop(&mut self) {
        let mut inner = self.ledger.inner.lock().unwrap();
        if let Some(entry) = inner.receipts.get_mut(&self.id) {
            if !Arc::ptr_eq(&entry.receipt, &self.receipt) {
                return;
            }
            entry.calls -= 1;
            if entry.calls == 0
                && !entry.deferred
                && matches!(inner.entries.get(&self.id), Some(OperationRecord::Pending))
            {
                inner.receipts.remove(&self.id);
                inner.entries.remove(&self.id);
                inner.order.retain(|id| id != &self.id);
            }
        }
    }
}

pub(crate) fn for_resource(
    app: &AppHandle,
    profile: ProfileId,
    call: &ResourceCall,
) -> Result<Option<Reservation>, ResourceError> {
    let ResourceCall::Mutate { command } = call else {
        return Ok(None);
    };
    if matches!(
        command.intent,
        ResourceIntent::UpdateTask { .. }
            | ResourceIntent::Trash { .. }
            | ResourceIntent::StartAgent { .. }
            | ResourceIntent::StopAgent { .. }
            | ResourceIntent::CompleteTask { .. }
    ) {
        Reservation::new(
            &app.state::<OperationLedger>(),
            profile,
            &command.request_id,
        )
        .map(Some)
    } else {
        Ok(None)
    }
}

pub(crate) fn project_resource(reservation: Option<&Reservation>, reply: &mut ResourceReply) {
    if let ResourceResponse::Deferred { operation } = &mut reply.response {
        if !reservation.is_some_and(|r| r.project(operation)) {
            reply.response = ResourceResponse::Error {
                error: ResourceError::OutcomeUnknown,
            };
        }
    }
}

pub(super) fn for_inbox(
    ledger: &OperationLedger,
    system: &ProfileSystem<'_>,
    call: &InboxCallV1,
) -> Result<Vec<Reservation>, InboxErrorV1> {
    let mut reservations = vec![];
    let mut prepare = |id: &InboxId, generation: &str, option: &str| -> Result<(), InboxErrorV1> {
        let InboxId::Durable(id) = id else {
            return Ok(());
        };
        let item = match system.durable_item(*id) {
            Ok(item) => item,
            Err(InboxErrorV1::Stale | InboxErrorV1::NotFound) => return Ok(()),
            Err(e) => return Err(e),
        };
        if item.generation != generation {
            return Ok(());
        }
        if let Some((i, _)) = item.options.iter().enumerate().find(|(_, o)| {
            o.id == option
                && matches!(
                    o.effect,
                    InboxEffect::TaskDone { .. }
                        | InboxEffect::TaskTakeBack { .. }
                        | InboxEffect::RestartAgent { .. }
                        | InboxEffect::ResumeAgent { .. }
                        | InboxEffect::TrustFolderAndStart { .. }
                )
        }) {
            let receipt = format!("{id}-{generation}-{i}");
            reservations
                .push(Reservation::new(ledger, system.profile, &receipt).map_err(inbox_error)?);
        }
        Ok(())
    };
    match call {
        InboxCallV1::Answer {
            item,
            generation,
            option,
        } => prepare(item, generation, option)?,
        InboxCallV1::ApplyBatch { plan, generations } => {
            for (id, option) in &plan.apply {
                let generation = generations
                    .iter()
                    .find(|(key, _)| key == id)
                    .ok_or(InboxErrorV1::Invalid)?;
                prepare(id, &generation.1, option)?;
            }
        }
        _ => {}
    }
    Ok(reservations)
}

pub(super) fn project_inbox(reservations: &[Reservation], reply: &mut InboxReplyV1) {
    let project = |outcome: &mut InboxOutcomeV1| {
        if let InboxOutcomeV1::Deferred { operation } = outcome {
            if !reservations.iter().any(|r| r.project(operation)) {
                *outcome = InboxOutcomeV1::Error {
                    error: InboxErrorV1::Unavailable,
                };
            }
        }
    };
    match reply {
        InboxReplyV1::Answered { outcome, .. } => project(outcome),
        InboxReplyV1::Batch { outcomes } => {
            for (_, o) in outcomes {
                project(o)
            }
        }
        _ => {}
    }
}

pub(super) fn settle(
    app: &AppHandle,
    profile: ProfileId,
    settlement: zephium_app::system::coordinator::Settlement,
) {
    use zephium_app::system::coordinator::Settlement;
    let ledger = app.state::<OperationLedger>();
    let disposition = match settlement {
        Settlement::Operation(op) => {
            if !ledger.record_disposition(op.clone()) {
                return;
            }
            op
        }
        Settlement::Receipt(op) => {
            let Some(op) = settle_receipt(&ledger, profile, op) else {
                return;
            };
            op
        }
    };
    crate::try_emit_to_privileged(
        app,
        MAIN_LABEL,
        crate::EVENT_OPERATION_PROCESSED,
        &disposition,
    );
}

fn settle_receipt(
    ledger: &OperationLedger,
    profile: ProfileId,
    mut op: zephium_ipc::OperationDisposition,
) -> Option<zephium_ipc::OperationDisposition> {
    let id = operation_id(profile, &op.operation_id).ok()?;
    let mut inner = ledger.inner.lock().unwrap();
    let entry = inner.receipts.get(&id)?;
    if entry.profile != profile || entry.receipt.as_ref() != op.operation_id {
        return None;
    }
    let record @ OperationRecord::Pending = inner.entries.get_mut(&id)? else {
        return None;
    };
    op.operation_id = id;
    *record = OperationRecord::Processed(op.clone());
    Some(op)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn receipt_replay_uses_one_profile_scoped_ledger_entry() {
        let ledger = OperationLedger::default();
        let profile = ProfileId::from(1);
        for key in ["1234567890abcdef", "00000000000000000000000001-17-2"] {
            let first = Reservation::new(&ledger, profile, key).unwrap();
            let second = Reservation::new(&ledger, profile, key).unwrap();
            let mut wire = key.to_string();
            assert!(first.project(&mut wire));
            assert_eq!(wire, second.id);
            assert!(crate::valid_operation_id(&wire));
            assert_ne!(wire, operation_id(ProfileId::from(2), key).unwrap());
            drop((first, second));
            assert_eq!(ledger.status(&wire), zephium_ipc::OperationStatus::Pending);
            let settlement = zephium_ipc::OperationDisposition {
                operation_id: key.into(),
                outcome: zephium_ipc::OperationOutcome::Applied,
                reason: zephium_ipc::OperationReason::MutationApplied,
            };
            assert!(settle_receipt(&ledger, 2.into(), settlement.clone()).is_none());
            let result = settle_receipt(&ledger, profile, settlement.clone()).unwrap();
            assert_eq!(result.operation_id, wire);
            assert!(settle_receipt(&ledger, profile, settlement).is_none());
            let replay = Reservation::new(&ledger, profile, key).unwrap();
            assert_eq!(
                ledger.status(&replay.id),
                zephium_ipc::OperationStatus::Processed {
                    disposition: result
                }
            );
            assert!(ledger.acknowledge(&wire));
        }
    }
    #[test]
    fn invalid_and_colliding_receipts_never_claim_existing_operations() {
        let ledger = OperationLedger::default();
        for key in ["", "short", "123456789012345/", &"a".repeat(129)] {
            assert!(matches!(
                Reservation::new(&ledger, 1.into(), key),
                Err(ResourceError::Invalid)
            ));
        }
        let key = "1234567890123456";
        let id = operation_id(1.into(), key).unwrap();
        assert!(ledger.reserve(&id));
        assert!(Reservation::new(&ledger, 1.into(), key).is_err());
        ledger.cancel_reservation(&id);
        drop(Reservation::new(&ledger, 1.into(), key).unwrap());
        assert!(ledger.reserve(&id));
    }
}
