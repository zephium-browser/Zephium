pub(crate) mod receipts;
use super::*;
#[derive(Clone, Default)]
pub(crate) struct OperationLedger {
    inner: Arc<Mutex<OperationLedgerInner>>,
}

#[derive(Default)]
struct OperationLedgerInner {
    entries: HashMap<String, OperationRecord>,
    receipts: HashMap<String, receipts::Entry>,
    order: VecDeque<String>,
}

enum OperationRecord {
    Pending,
    Processed(zephium_ipc::OperationDisposition),
}

impl OperationLedger {
    pub(crate) fn reserve(&self, operation_id: &str) -> bool {
        if !valid_operation_id(operation_id) {
            return false;
        }
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if inner.entries.len() >= MAX_OPERATION_LEDGER_ENTRIES
            || inner.entries.contains_key(operation_id)
        {
            return false;
        }
        inner
            .entries
            .insert(operation_id.to_owned(), OperationRecord::Pending);
        inner.order.push_back(operation_id.to_owned());
        true
    }

    pub(crate) fn cancel_reservation(&self, operation_id: &str) {
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if matches!(
            inner.entries.get(operation_id),
            Some(OperationRecord::Pending)
        ) {
            inner.entries.remove(operation_id);
            inner.order.retain(|candidate| candidate != operation_id);
        }
    }

    /// Records the terminal actor result before any fallible window delivery.
    /// Duplicate or unreserved disposition is rejected instead of overwriting
    /// the first authoritative value.
    pub(crate) fn record_disposition(
        &self,
        disposition: zephium_ipc::OperationDisposition,
    ) -> bool {
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let Some(record) = inner.entries.get_mut(&disposition.operation_id) else {
            return false;
        };
        if !matches!(record, OperationRecord::Pending) {
            return false;
        }
        *record = OperationRecord::Processed(disposition);
        true
    }

    pub(crate) fn status(&self, operation_id: &str) -> zephium_ipc::OperationStatus {
        if !valid_operation_id(operation_id) {
            return zephium_ipc::OperationStatus::Unknown;
        }
        let inner = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        match inner.entries.get(operation_id) {
            Some(OperationRecord::Pending) => zephium_ipc::OperationStatus::Pending,
            Some(OperationRecord::Processed(disposition)) => {
                zephium_ipc::OperationStatus::Processed {
                    disposition: disposition.clone(),
                }
            }
            None => zephium_ipc::OperationStatus::Unknown,
        }
    }

    pub(crate) fn processed(&self) -> Vec<zephium_ipc::OperationDisposition> {
        let inner = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        inner
            .order
            .iter()
            .filter_map(|operation_id| match inner.entries.get(operation_id) {
                Some(OperationRecord::Processed(disposition)) => Some(disposition.clone()),
                _ => None,
            })
            .collect()
    }

    pub(crate) fn acknowledge(&self, operation_id: &str) -> bool {
        if !valid_operation_id(operation_id) {
            return false;
        }
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if !matches!(
            inner.entries.get(operation_id),
            Some(OperationRecord::Processed(_))
        ) {
            return false;
        }
        inner.entries.remove(operation_id);
        inner.receipts.remove(operation_id);
        inner.order.retain(|candidate| candidate != operation_id);
        true
    }
}

pub(crate) fn record_and_deliver_operation(
    ledger: &OperationLedger,
    disposition: zephium_ipc::OperationDisposition,
    deliver: impl FnOnce(&zephium_ipc::OperationDisposition) -> bool,
) -> bool {
    if !ledger.record_disposition(disposition.clone()) {
        return false;
    }
    // Delivery is opportunistic. The ledger remains authoritative until an
    // explicit privileged acknowledgement, including when no window/listener
    // exists.
    let _ = deliver(&disposition);
    true
}
pub(crate) fn valid_operation_id(operation_id: &str) -> bool {
    operation_id.len() == 16
        && operation_id
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}
pub(crate) fn rejected_operation() -> zephium_ipc::OperationAdmission {
    zephium_ipc::OperationAdmission {
        operation_id: None,
        accepted: false,
    }
}

pub(crate) fn finish_operation_admission(
    ledger: &OperationLedger,
    operation_id: String,
    accepted: bool,
) -> zephium_ipc::OperationAdmission {
    if accepted {
        zephium_ipc::OperationAdmission {
            operation_id: Some(operation_id),
            accepted: true,
        }
    } else {
        ledger.cancel_reservation(&operation_id);
        // Never expose an identity that reconciliation has intentionally
        // removed. A rejected FIFO admission is indistinguishable from the
        // other pre-admission failures at this API boundary.
        rejected_operation()
    }
}

pub(crate) fn dispatch_operation(
    app: &Client,
    shell: &Handle,
    command: Command,
) -> zephium_ipc::OperationAdmission {
    let Ok(sequence) =
        NEXT_OPERATION_ID.try_update(Ordering::Relaxed, Ordering::Relaxed, |id| id.checked_add(1))
    else {
        return rejected_operation();
    };
    let operation_id = format!("{sequence:016x}");
    if !app.current() {
        return rejected_operation();
    }
    let ledger = &app.services.ledger;
    if !ledger.reserve(&operation_id) {
        return rejected_operation();
    }
    let accepted = shell.dispatch_operation(operation_id.clone(), command);
    finish_operation_admission(ledger, operation_id, accepted)
}
pub(crate) fn dispatch_with_id(
    app: &Client,
    shell: &Handle,
    id: &str,
    cmd: impl FnOnce(ItemId) -> Command,
) -> zephium_ipc::OperationAdmission {
    if !bounded(id, MAX_ITEM_ID_BYTES) {
        return rejected_operation();
    }
    if let Some(id) = ItemId::parse(id) {
        return dispatch_operation(app, shell, cmd(id));
    }
    rejected_operation()
}

#[cfg(test)]
mod tests {
    use zephium_ipc::{OperationDisposition, OperationOutcome, OperationReason, OperationStatus};
    fn completion(operation_id: &str) -> OperationDisposition {
        OperationDisposition {
            operation_id: operation_id.into(),
            outcome: OperationOutcome::Applied,
            reason: OperationReason::ProfileDeletionCompleted,
        }
    }
    #[test]
    fn failed_or_missing_event_delivery_remains_reconcilable_until_acknowledged() {
        let ledger = super::OperationLedger::default();
        let operation_id = "0000000000000001";
        assert!(ledger.reserve(operation_id));
        assert_eq!(ledger.status(operation_id), OperationStatus::Pending);

        assert!(super::record_and_deliver_operation(
            &ledger,
            completion(operation_id),
            |_| false,
        ));
        assert_eq!(
            ledger.status(operation_id),
            OperationStatus::Processed {
                disposition: completion(operation_id),
            }
        );
        assert_eq!(ledger.processed(), vec![completion(operation_id)]);
        assert!(ledger.acknowledge(operation_id));
        assert_eq!(ledger.status(operation_id), OperationStatus::Unknown);
        assert!(ledger.processed().is_empty());
    }

    #[test]
    fn operation_ledger_is_bounded_and_never_evicts_an_accepted_result() {
        let ledger = super::OperationLedger::default();
        for sequence in 1..=super::MAX_OPERATION_LEDGER_ENTRIES {
            assert!(ledger.reserve(&format!("{sequence:016x}")));
        }
        let first = "0000000000000001";
        assert!(ledger.record_disposition(completion(first)));
        assert!(!ledger.reserve("0000000000000401"));
        assert_eq!(ledger.processed(), vec![completion(first)]);
        assert!(ledger.acknowledge(first));
        assert!(ledger.reserve("0000000000000401"));
        assert!(!ledger.record_disposition(completion(first)));
    }

    #[test]
    fn rejected_shell_dispatch_revokes_its_unqueryable_operation_id() {
        let ledger = super::OperationLedger::default();
        let operation_id = "0000000000000001";
        assert!(ledger.reserve(operation_id));

        let admission = super::finish_operation_admission(&ledger, operation_id.to_owned(), false);

        assert!(!admission.accepted);
        assert_eq!(admission.operation_id, None);
        assert_eq!(ledger.status(operation_id), OperationStatus::Unknown);
    }
}
