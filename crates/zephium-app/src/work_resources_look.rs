//! A look-only page: one initial observation so the engine paints its frame,
//! then the lease is returned. No actor, model or provider is involved; the
//! observation's contents are dropped unread.
use super::*;

pub(super) enum Look {
    Idle {
        run: ContextRunId,
        lease_until: AgentPolicyInstant,
    },
    Acquiring(PendingLifecycle),
    Reading(LeaseBrowser, PendingRead),
    Framing(LeaseBrowser),
    Revoking(LeaseBrowser, PendingLifecycle),
    Done,
}

impl Look {
    /// Nothing of the look is in flight: the page may be destroyed.
    pub(super) fn settled(&self) -> bool {
        matches!(self, Self::Idle { .. } | Self::Done)
    }

    pub(super) fn done(&self) -> bool {
        matches!(self, Self::Done)
    }

    /// Steps the look once. `framed` says the engine already holds a frame;
    /// `stopping` returns the lease without waiting for one.
    pub(super) fn poll(
        &mut self,
        owner: &WorkResourceOwner,
        resource: &WorkBrowserResourceJoin,
        now: AgentPolicyInstant,
        framed: bool,
        stopping: bool,
    ) -> Result<(), Refusal> {
        loop {
            let state = std::mem::replace(self, Self::Done);
            *self = match state {
                Self::Idle { .. } if stopping => Self::Done,
                Self::Idle { run, lease_until } => {
                    Self::Acquiring(owner.acquire(resource, run, now, lease_until)?)
                }
                Self::Acquiring(mut pending) => match pending.poll(now)? {
                    None => {
                        *self = Self::Acquiring(pending);
                        return Ok(());
                    }
                    Some(LifecycleResult::Event(WorkBrowserResourceEvent::Acquired(lease))) => {
                        let browser = owner.browser(lease, now)?;
                        if stopping {
                            let revoke = browser.revoke()?;
                            Self::Revoking(browser, revoke)
                        } else {
                            let read = browser.observe_initial(now)?;
                            Self::Reading(browser, read)
                        }
                    }
                    Some(LifecycleResult::Event(_)) => Self::Done,
                    Some(LifecycleResult::Delivered(_)) => return Err(Refusal::Uncertain),
                },
                Self::Reading(browser, mut read) => match read.poll(now) {
                    Ok(None) => {
                        *self = Self::Reading(browser, read);
                        return Ok(());
                    }
                    Ok(Some(WorkBrowserObservationEvent::Snapshot(_))) if !stopping => {
                        Self::Framing(browser)
                    }
                    Ok(Some(_)) | Err(Refusal::NativeAdmission(_)) => {
                        let revoke = browser.revoke()?;
                        Self::Revoking(browser, revoke)
                    }
                    Err(error) => return Err(error),
                },
                Self::Framing(browser) if !framed && !stopping => {
                    *self = Self::Framing(browser);
                    return Ok(());
                }
                Self::Framing(browser) => {
                    let revoke = browser.revoke()?;
                    Self::Revoking(browser, revoke)
                }
                Self::Revoking(browser, mut revoke) => match revoke.poll(now)? {
                    None => {
                        *self = Self::Revoking(browser, revoke);
                        return Ok(());
                    }
                    Some(LifecycleResult::Delivered(_)) => {
                        drop(browser);
                        Self::Done
                    }
                    Some(LifecycleResult::Event(_)) => return Err(Refusal::Uncertain),
                },
                Self::Done => return Ok(()),
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use super::Look;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    /// A native port that hosts pages and counts the ones still alive.
    #[derive(Default)]
    struct Pages {
        sink: Mutex<Option<NativeSink>>,
        reporters: Mutex<BTreeMap<ContextId, WorkBrowserResourceHealthReporter>>,
        delivery: Mutex<Option<WorkBrowserLeaseDeliveryCompletion>>,
        read: Mutex<Option<Box<dyn FnOnce() + Send>>>,
        alive: AtomicUsize,
        observed: AtomicUsize,
        hold_read: AtomicBool,
        painted: AtomicBool,
    }
    impl AgentBrowserPort for Pages {
        fn work_resource_lifecycle(
            &self,
            mut request: WorkBrowserResourceRequest,
            callback: WorkBrowserResourceCompletionCallback,
        ) -> WorkBrowserResourceDispatch {
            let outcome = match request.operation() {
                WorkBrowserResourceOperation::Construct => {
                    let reporter = request.take_resource_health_reporter().unwrap();
                    assert!(reporter.install(request.resource()));
                    self.reporters
                        .lock()
                        .unwrap()
                        .insert(request.resource().identity().context(), reporter);
                    self.alive.fetch_add(1, Ordering::SeqCst);
                    WorkBrowserResourceNativeOutcome::Constructed
                }
                WorkBrowserResourceOperation::Acquire => WorkBrowserResourceNativeOutcome::Acquired,
                WorkBrowserResourceOperation::Revoke => {
                    *self.delivery.lock().unwrap() = request.take_lease_delivery_completion();
                    WorkBrowserResourceNativeOutcome::Revoked {
                        debt: WorkBrowserLeaseNativeDebt::default(),
                        resource_retained: true,
                    }
                }
                WorkBrowserResourceOperation::Destroy => {
                    self.reporters
                        .lock()
                        .unwrap()
                        .remove(&request.resource().identity().context());
                    self.alive.fetch_sub(1, Ordering::SeqCst);
                    self.painted.store(false, Ordering::SeqCst);
                    WorkBrowserResourceNativeOutcome::Destroyed
                }
                _ => WorkBrowserResourceNativeOutcome::Refused,
            };
            callback(request.complete(outcome));
            WorkBrowserResourceDispatch::Scheduled
        }
        fn work_resource_observe(
            &self,
            request: WorkBrowserObservationRequest,
            callback: WorkBrowserObservationCompletionCallback,
        ) -> WorkBrowserObservationDispatch {
            self.observed.fetch_add(1, Ordering::SeqCst);
            let (_, terminal) = request.into_parts();
            if self.hold_read.load(Ordering::Acquire) {
                *self.read.lock().unwrap() = Some(Box::new(move || callback(terminal)));
            } else {
                callback(terminal);
            }
            WorkBrowserObservationDispatch::Scheduled
        }
        fn latest_work_frame(&self, _: &WorkBrowserResourceJoin) -> Option<Arc<WorkBrowserFrame>> {
            self.painted.load(Ordering::SeqCst).then(|| {
                Arc::new(WorkBrowserFrame {
                    generation: 1,
                    width: 2,
                    height: 2,
                    png: Arc::new(vec![1]),
                })
            })
        }
        fn dispatch(&self, _: ContextNativeRequest) -> ContextDispatch {
            panic!("no legacy context authority")
        }
        fn transfer_cookies(&self, _: ContextCookieTransferRequest) -> ContextDispatch {
            panic!("a look never moves cookies")
        }
        fn audit_resources(&self, audit: ContextResourceAuditId) -> ContextDispatch {
            (self.sink.lock().unwrap().as_ref().unwrap())(
                ContextNativeEvent::ResourceAuditSettled(ContextResourceAuditSettlement::new(
                    audit,
                    Err(ContextPortFailure::NativeRefused),
                )),
            );
            ContextDispatch::Scheduled
        }
        fn seal_for_shutdown(&self, _: ContextResourceAuditId) -> ContextShutdownDispatch {
            ContextShutdownDispatch::SealedWithoutAudit(ContextPortFailure::NativeRefused)
        }
        fn invoke_semantic(&self, _: SemanticRuntimeInvocation) -> ContextDispatch {
            panic!("no semantic authority")
        }
        fn execute_semantic_action(
            &self,
            _: SemanticActionNativeRequest,
            _: SemanticActionNativeCompletion,
        ) -> ContextDispatch {
            panic!("a look never acts")
        }
        fn capture_semantic_screenshot(
            &self,
            _: SemanticScreenshotNativeRequest,
            _: SemanticScreenshotNativeCompletion,
        ) -> ContextDispatch {
            panic!("a look takes no model screenshot")
        }
    }

    fn tick(value: u64) -> AgentPolicyInstant {
        AgentPolicyInstant::from_millis(value)
    }
    fn run() -> ContextRunId {
        ContextRunId::parse(&format!("{:026}", 7)).unwrap()
    }
    fn page() -> (WorkResourceOwner, Arc<Pages>, WorkBrowserResourceJoin) {
        let pages = Arc::new(Pages::default());
        let port = pages.clone();
        let owner = WorkResourceOwner::new(
            WorkId::generate(),
            ProfileId::generate(),
            Arc::new(|| true),
            Box::new(move |sink| {
                *port.sink.lock().unwrap() = Some(sink);
                Some(port)
            }),
        )
        .unwrap();
        let mut pending = owner
            .construct_isolated(
                WorkBrowserResourceId::generate(),
                ContextId::generate(),
                ContextProfileStorageClass::Ephemeral,
                ContextNavigationTarget::parse("https://example.test/").unwrap(),
                zephium_agentic::WorkBrowserDocumentPolicy::Exact,
                true,
                false,
                None,
                None,
                None,
                None,
                None,
                tick(0),
            )
            .unwrap();
        let join = match pending.poll(tick(0)).unwrap().unwrap() {
            LifecycleResult::Event(WorkBrowserResourceEvent::Retained(join)) => join,
            _ => panic!("constructed"),
        };
        (owner, pages, join)
    }
    fn step(
        look: &mut Look,
        owner: &WorkResourceOwner,
        pages: &Pages,
        join: &WorkBrowserResourceJoin,
        stopping: bool,
    ) {
        let framed = pages.painted.load(Ordering::SeqCst);
        look.poll(owner, join, tick(1), framed, stopping).unwrap();
        if let Some(delivery) = pages.delivery.lock().unwrap().take() {
            assert!(delivery.publish_returned());
            look.poll(owner, join, tick(1), framed, stopping).unwrap();
        }
    }
    fn idle() -> Look {
        Look::Idle {
            run: run(),
            lease_until: tick(1_000),
        }
    }
    fn destroy(owner: &WorkResourceOwner, join: &WorkBrowserResourceJoin) {
        let mut destroy = owner.destroy(join).unwrap();
        assert!(matches!(
            destroy.poll(tick(2)).unwrap(),
            Some(LifecycleResult::Event(WorkBrowserResourceEvent::Destroyed(
                _
            )))
        ));
        owner.reap_absent(join).unwrap();
        owner.seal_resources().unwrap();
        assert!(owner.locally_retired());
    }

    #[test]
    fn a_refused_read_returns_the_page_at_once() {
        let (owner, pages, join) = page();
        let mut look = idle();
        step(&mut look, &owner, &pages, &join, false);
        assert_eq!(pages.observed.load(Ordering::SeqCst), 1);
        assert!(look.done());
        assert_eq!(pages.alive.load(Ordering::SeqCst), 1);
        destroy(&owner, &join);
        assert_eq!(pages.alive.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn a_read_page_keeps_its_lease_until_its_frame_is_painted() {
        let (owner, pages, join) = page();
        let mut pending = owner.acquire(&join, run(), tick(1), tick(1_000)).unwrap();
        let Some(LifecycleResult::Event(WorkBrowserResourceEvent::Acquired(lease))) =
            pending.poll(tick(1)).unwrap()
        else {
            panic!("acquired");
        };
        let mut look = Look::Framing(owner.browser(lease, tick(1)).unwrap());
        step(&mut look, &owner, &pages, &join, false);
        assert!(matches!(look, Look::Framing(_)));
        pages.painted.store(true, Ordering::SeqCst);
        step(&mut look, &owner, &pages, &join, false);
        assert!(look.done());
        destroy(&owner, &join);
        assert_eq!(pages.alive.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn a_stopped_look_returns_its_lease_after_the_read_and_leaves_no_page() {
        let (owner, pages, join) = page();
        pages.hold_read.store(true, Ordering::SeqCst);
        let mut look = idle();
        step(&mut look, &owner, &pages, &join, false);
        assert!(matches!(look, Look::Reading(..)));
        assert!(!look.settled());
        step(&mut look, &owner, &pages, &join, true);
        assert!(matches!(look, Look::Reading(..)));
        (pages.read.lock().unwrap().take().unwrap())();
        step(&mut look, &owner, &pages, &join, true);
        assert!(look.done());
        destroy(&owner, &join);
        assert_eq!(pages.alive.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn a_look_stopped_before_it_began_never_reads() {
        let (owner, pages, join) = page();
        let mut look = idle();
        step(&mut look, &owner, &pages, &join, true);
        assert!(look.done());
        assert_eq!(pages.observed.load(Ordering::SeqCst), 0);
        destroy(&owner, &join);
        assert_eq!(pages.alive.load(Ordering::SeqCst), 0);
    }
}
