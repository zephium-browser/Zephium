//! Mechanical guards for persistent resource ownership and its opt-in adapter.

use std::path::Path;

pub(crate) fn check(root: &Path) -> Result<(), String> {
    let manifest = std::fs::read_to_string(root.join("crates/zephium-engine/Cargo.toml"))
        .map_err(|e| e.to_string())?;
    for edge in [
        "native-agentic-public-resource-probe = [\"native-agentic-work-resource-probe\"]",
        "native-agentic-work-resource-probe = [\"native-agentic-foreground-probe\"]",
    ] {
        require(&manifest, edge)?;
    }
    let source =
        std::fs::read_to_string(root.join("crates/zephium-agentic/src/work_browser_resource.rs"))
            .map_err(|e| e.to_string())?;
    let port = std::fs::read_to_string(root.join("crates/zephium-agentic/src/context_port.rs"))
        .map_err(|e| e.to_string())?;
    validate(&source, &port)?;
    for (path, required, forbidden) in ADAPTER_RULES {
        let source = std::fs::read_to_string(root.join(path)).map_err(|e| e.to_string())?;
        validate_adapter(&source, required, forbidden).map_err(|e| format!("{path}: {e}"))?;
        if path.ends_with("platform/macos/agent_context.rs") {
            validate_url_revocation_order(&source)?;
        }
    }
    Ok(())
}

fn validate_url_revocation_order(source: &str) -> Result<(), String> {
    let source = compact(production(source));
    let branch = source
        .split("ifwork_location.as_ref().is_some_and(|gate|gate.failed()){")
        .nth(1)
        .ok_or("missing failed URL branch")?;
    let close = branch
        .find("work_location_semantic.revoke_document_authority();")
        .ok_or("missing semantic URL revocation")?;
    for callback in ["report(", "invoke_owned_unit_callback("] {
        if branch
            .find(callback)
            .is_none_or(|position| close >= position)
        {
            return Err("semantic URL revocation must precede host observers".into());
        }
    }
    Ok(())
}

const ADAPTER_RULES: &[(&str, &[&str], &[&str])] = &[
    ("crates/zephium-agentic/src/agent_work_journal.rs", &[
        "previous.disposition()!=AgentWorkDisposition::Running",
        "previous.0[32..48]!=policy.closure().manifest().bytes()",
        "previous.0[48..64]!=delivery.lease().run().bytes()",
        "previous.0[64..96]!=policy.closure().manifest_guard()",
    ], &[]),
    ("crates/zephium-agentic/src/agent_policy.rs", &[
        "pubstructAgentRunPolicySettlementBinding", "manifest:AgentRunManifestId,guard:[u8;32]",
        "settlement.closure.manifest()==self.manifest&&settlement.closure.manifest_guard()==self.guard",
        "std::mem::size_of::<AgentRunPolicySettlementBinding>()<=64",
    ], &[]),
    (
        "crates/zephium-engine/src/host/work_resource_action.rs",
        &[
            "PASSIVE_SETTLEMENT:Duration=Duration::from_secs(3)",
            "RETIREMENT_MARGIN:Duration=Duration::from_millis(100)",
            "deadline.checked_sub(RETIREMENT_MARGIN)",
            "guard.action_drain_current(&action.lease,action.attempt,now)",
            "semantic.revoked_settling_action(action.attempt)",
            "action.accepts_result_drain(semantic.draining_action(action.attempt),semantic.revoked_settling_action(action.attempt),)",
            "!self.cancelled&&self.dispatched&&(runtime_pending||runtime_settling)",
            "semantic.settling_action(action.attempt)",
            // Only a confirmed commit's same-site POST may outlive its action.
            "ifexpired||(!current&&!drain&&!posting)",
            "ifaction.cancelled||terminal_ready",
            "action.wakes>=MAX_WAKES",
            "task.complete(terminal)",
        ],
        &["evaluateJavaScript", "requestAnimationFrame", "std::thread", "tokio::"],
    ),
    (
        "crates/zephium-engine/src/host/work_resource_observation.rs",
        &[
            "OBSERVATION_BUDGET:Duration=Duration::from_secs(5)",
            // A document's first look waits for a heavy app, its wakes cover
            // its whole budget, and a look never dispatched is not ready.
            "FIRST_OBSERVATION_BUDGET:Duration=Duration::from_secs(15)",
            "constCLEANUP_WAKES:u16=4;", "ifread.wakes>=read.max_wakes",
            "max_wakes:max_wakes(duration)",
            "read.refuse(ifread.dispatched{SemanticRuntimePortFailure::TimedOut}else{SemanticRuntimePortFailure::NotReady});",
            "RENDERING_OPPORTUNITY:Duration=Duration::from_millis(100)",
            "request.invocation().invocation().get()>resource.last_invocation",
            "current_scope(request.observation().scope(),resource.last_invocation)",
            "anchor.snapshot_generation().get()==last_invocation",
            "SemanticScope::Table(_)|SemanticScope::Frame(_)=>false",
            // f8996d56: a busy peer presentation retires idle reading surfaces or waits.
            "letpresentation_busy=self.work_resources.iter().any(|(id,resource)|{*id!=guard.resource().identity().context()&&resource.presentation_in_flight()});",
            "ifpresentation_busy&&!resource.retire_reading_presentation(){task.refuse(SemanticRuntimePortFailure::NotReady);return;}",
            "Arc::ptr_eq(&resource.guard,&guard)", "Arc::ptr_eq(&resource.guard,guard)",
            "WorkObservationPresentation::human_current", "gate.observation_stamp(read.correlation.frame().context())",
            "Some(read.document)", "!self.erasure_tombstones.contains(&resource.profile())",
            "resource.observation=Some(WorkObservation", "wake:ObservationWake::schedule(&guard)",
            "guard.admits(&read.lease,now)", "presentation.present()", "Instant::now()>=read.deadline",
            // 27a3726e: only a clean successful read keeps its page presented.
            "letpreserve=read.refusal.is_none()&&read.outcome.as_ref().is_some_and(|outcome|outcome.is_ok())&&resource.revocation.is_none()&&resource.destruction.is_none();",
            "letretired=preserve||read.retirement_ready()", "read.delivery_ready(retired,idle)",
            "self.callback_returned", "self.wake.as_ref().is_none_or(ObservationWake::drained)",
            "self.correlation!=*correlation||!self.dispatched||self.callback_returned",
            "drop(debt);notify_work_resource(queued)",
            "self.permit=None;self.active.store(false,Ordering::Release)",
            "ended.presentation=None", "task.complete(outcome)",
        ],
        &["ContextRegistry", "create_agent_context", "evaluateJavaScript", "requestAnimationFrame", "makeKey", "makeFirstResponder", "std::thread", "tokio::"],
    ),
    (
        "crates/zephium-engine/src/platform/macos/work_observation_presentation.rs",
        &[
            // cd6792df..53d344ba: the page is hosted beneath the human window's
            // chrome instead of a borderless surface; the window refuses its focus.
            "letmain=page.window().ok_or(PresentationState::Unavailable)?",
            "letresting_facts=[page.isHidden(),original_frame.size==viewport().size,!responder_inside(&main,&page),]",
            "if!resting_facts.into_iter().all(|fact|fact)",
            "if!super::passive_page::register(&self.page)",
            "self.state=PresentationState::Acquiring;",
            "self.parent.addSubview_positioned_relativeTo(&self.page,NSWindowOrderingMode::Below,None);self.page.setFrame(viewport());self.page.setHidden(false);",
            "Instant::now()>=self.deadline",
            "self.page.setHidden(true);self.page.setFrame(self.original_frame);super::passive_page::unregister(&self.page);",
            "letoriginal_parent=unsafe{self.page.superview()}.is_some_and(|parent|std::ptr::eq(&*parent,&*self.parent));",
            "page.load().is_some_and(|page|hosted_current(&page,&main))",
            "&&!responder_inside(main,page)", "self.cleanup_failed|=", "human_owners(&self.app)!=before",
        ],
        &["makeKeyAndOrderFront", "makeFirstResponder", "activateIgnoringOtherApps", "setActivationPolicy", "setInactiveSchedulingPolicy", "requestAnimationFrame", "evaluateJavaScript", "runUntilDate"],
    ),
    (
        "crates/zephium-agentic/src/work_browser_navigation.rs",
        &[
            "letOk(request)=active.native_request()",
            "request.operation()!=self.join.operation||request.redirect_policy().is_some()",
            "state.context()!=source||!state.can_automate()",
            "row.observation.is_some()||row.navigation.is_some()",
            "row.document_available=false;row.observed=false;row.navigation=Some(join.clone())",
            "row.navigation.as_ref()!=Some(&completion.join)",
            "Ok(target)ifself.document_policy.admits_final_document(&self.target,&target)=>{Ok(target)}",
            "row.navigation_epoch=completion.join.operation.context().navigation_epoch()",
            "row.frame_generation=completion.join.operation.context().frame_generation()",
            "row.lease.as_ref()==Some(&completion.join.lease)",
            "now<completion.join.lease.deadline",
        ],
        &["Serialize", "Deserialize", "ContextRegistry", "std::thread", "tokio::", "evaluateJavaScript", "ForegroundRendering"],
    ),
    (
        "crates/zephium-engine/src/work_resource_navigation_port.rs",
        &[
            "state.observed!=Some(request.source())",
            "state.document_epoch!=request.source().navigation_epoch().get()",
            "state.reads!=0||state.callbacks!=0||state.navigation.is_some()",
            "state.navigation=Some(request.navigation().operation());state.observed=None",
            "state.navigation==Some(operation)",
            "now<lease.deadline()",
            "self.guard.navigation_terminal_begin(operation)",
            "completion(request.into_completion().settle(outcome))",
            "self.guard.navigation_terminal_end(operation,committed);self.permit.release()",
            "task.and_then(WorkNavigationTask::rejected)",
            "ifaccepted||executed.load(Ordering::Acquire)",
        ],
        &["ContextRegistry", "ContextIdentity::new", "ContextJoin::", "cancel_run(", "ForegroundRendering", "evaluateJavaScript"],
    ),
    (
        "crates/zephium-engine/src/host/work_resource_navigation.rs",
        &[
            "Arc::ptr_eq(&resource.guard,&guard)",
            "!self.erasure_tombstones.contains(&resource.profile())",
            "!resource.pending()&&resource.ready()",
            "NAVIGATION_BUDGET.min(Duration::from_millis(",
            "lease.deadline().millis().saturating_sub(now.millis())",
            // 99bf594a: dispatch waits for the runtime to park, then arms the successor;
            // each stage rechecks its own lease authority.
            "resource.navigation=Some(WorkNavigation{task,timer,deadline,stage:WorkNavigationStage::Parking,departure,})",
            // d4b32b9c: a failed load returns to its departure only under the same
            // health, deadline and dispatch-lease checks as the original navigation.
            "iferased||!self.guard.is_healthy()||now>=lease.deadline()||!self.guard.navigation_dispatch_current(&lease,operation,now){returnfalse;}",
            "gate.arm_departure(source,operation,departure.clone()).is_ok()",
            "WorkNavigationStage::Parking=>self.guard.navigation_dispatch_current(&lease,operation,now)",
            "WorkNavigationStage::Navigating=>self.guard.navigation_completion_current(&lease,operation,now)",
            "view.semantic_runtime_parked()",
            "view.prepare_semantic_document_load().is_ok()&&view.work_navigation().is_some_and(|gate|gate.arm_successor(source,&native).is_ok())",
            ".load_url(native.target().as_url().as_str())",
            "gate.take_successor_terminal()",
            "pending.task.complete(outcome)",
            "request.navigation().operation()==operation",
        ],
        &["ContextRegistry", "ContextIdentity::new", "create_agent_context", "construct_work_resource", "evaluateJavaScript", "std::thread", "tokio::"],
    ),
    (
        "crates/zephium-agentic/src/work_browser_document.rs",
        &[
            "#[default]Exact", "url.scheme()==\"https\"", "url.query().is_none()",
            "url.fragment().is_none()", "url.username().is_empty()", "url.password().is_none()",
            "query|!query.is_empty()", "effective.as_url().fragment().is_none()",
            "Some(requested.as_url().as_str())",
        ],
        &["Serialize", "Deserialize", "reqwest", "WKWebView", "ContextNavigationRequest"],
    ),
    (
        "crates/zephium-engine/src/platform/macos/agent_context.rs",
        &[
            "ifgate.failed(){",
            "invoke_owned_unit_callback(navigation_invariant_failure.as_ref(),navigation_callback_panicked.as_ref(),);navigation_semantic.cancel();",
            "ifwork_location.as_ref().is_some_and(|gate|gate.failed()){",
            "work_location_semantic.revoke_document_authority();",
            // Work's own store is persistent, carries exactly the identifier
            // derived for its profile, and is never the profile's own store.
            "persistent&&identifier==Some(expected)&&identifier!=Some(profile.bytes())",
            "Some(expected)=>{work_store_matches(profile,&actual_store)&&Retained::as_ptr(&actual_store)==Retained::as_ptr(expected)}",
        ],
        &[],
    ),
    (
        // Work's own website data replaces per-run ephemeral storage for pages
        // without the person's session (2026-10-09): a stable, hash-derived
        // identifier per profile that can never equal the profile's own.
        "crates/zephium-engine/src/work_website_data.rs",
        &[
            "Sha256::new().chain_update(DOMAIN).chain_update(profile.bytes())",
            "ifid==profile.bytes(){id[15]^=1;}",
        ],
        &["dataStoreForIdentifier", "ProfileId::generate()"],
    ),
    (
        "crates/zephium-engine/src/platform/macos/agentic_resource_composition_probe.rs",
        &[
            "port:ResourceWitnessPort,resource:WorkBrowserResourceJoin", "MainThreadMarker::new()?",
            "if!admission.remains_current()", "engine.agent_context_port.resource_witness_port()?",
            "Request{resource:self.resource.clone(),operation,document:self.document,}", "ifactual==expected",
            "Self::with_document(engine,admission,resource,Document::RenderingFixture)",
            "Document::PublicProductBrief.admits(target)",
            "Self::with_document(engine,admission,resource,Document::PublicProductBrief)",
            "self.schedule(Operation::Acquire,completion)", "self.schedule(Operation::Retire,completion)",
            "engine.agent_context_port.construction_evidence(resource)",
        ],
        &["AgentProvider", "AgentBrowserPort", "WorkBrowserResources", "evaluateJavaScript", "setActivationPolicy", "makeKey", "makeMain", "NSRunLoop", "requestAnimationFrame", "unsafe", "Serialize", "Deserialize"],
    ),
    (
        "crates/zephium-agentic/src/work_browser_observation.rs",
        &[
            // 1783cf12/98f3e6c9: two derived facts; the requested document is the admission one.
            "#[derive(Debug)]pubstructWorkBrowserReadBinding{lease:WorkBrowserExecutionLease,frame:SemanticFrameJoin,document:Arc<ContextNavigationTarget>,requested_document:Arc<ContextNavigationTarget>,current_requested_document:Arc<ContextNavigationTarget>,document_policy:crate::WorkBrowserDocumentPolicy,storage:ContextProfileStorageClass,isolated_public:bool,at_admission_document:bool,}",
            "self.admits_lease(lease,now)?;letrow=self.row_mut(lease.resource())?;if!row.document_available||row.navigation.is_some()||row.action.is_some(){returnErr(WorkBrowserResourceError::Pending);}letdocument=row.effective_document.as_ref()",
            "ContextJoin::work_execution(ContextIdentity::new(row.join.identity.context,lease.run,row.join.identity.profile,ContextKind::Owned,)",
            "Ok(WorkBrowserReadBinding{lease:lease.clone(),frame,document:Arc::clone(document),current_requested_document:row.current_requested_document.as_ref().or(row.document.as_ref()).cloned().ok_or(WorkBrowserResourceError::Phase)?,requested_document:row.admission_document.clone().ok_or(WorkBrowserResourceError::Phase)?,document_policy:row.document_policy,storage:row.storage,isolated_public:row.isolated_public,at_admission_document:row.navigation_epoch==row.admission_epoch,})",
            "letbinding=self.read_binding(lease,now)?;letrow=self.row_mut(lease.resource())?;ifrow.observation.is_some()",
            "letframe=binding.frame;letcontext=frame.context();",
            "SemanticObservationId::new(u64::from(sequence))",
            "SemanticInvocationId::new(u64::from(sequence))",
            "*sequence<=MAX_SEMANTIC_RUNTIME_DOCUMENT_INVOCATIONS",
        ],
        &[
            "Serialize", "Deserialize", "AgentBrowserPort", "AgentNativeShutdownProof",
            "pubfnnew(", "pubconstfnnew(", "evaluateJavaScript",
        ],
    ),
    (
        "crates/zephium-agentic/src/work_browser_health.rs",
        &[
            "resource:WorkBrowserResourceJoin,state:Arc<HealthState>,installed:AtomicBool",
            "resource!=&self.resource", "self.installed.swap(true,Ordering::AcqRel)",
            "self.state.fetch_max(state,Ordering::AcqRel)",
            "self.pending_wake.swap(true,Ordering::AcqRel)",
            "self.state.pending_wake.swap(false,Ordering::AcqRel)",
            "waker:Mutex<Option<Arc<Waker>>>", "std::panic::catch_unwind",
            "self.state.receiver_alive.store(false,Ordering::Release)",
            "self.state.reporter_retired.store(true,Ordering::Release)",
            "UNCERTAIN});self.state.reporter_retired.store(true,Ordering::Release)",
            "self.state.reporter_retired.load(Ordering::Acquire)",
        ],
        &["ContextJoin", "ContextIdentity", "Serialize", "VecDeque", "std::thread", "AgentNativeShutdownProof"],
    ),
    (
        "crates/zephium-agentic/src/work_browser_delivery.rs",
        &[
            "Arc::ptr_eq(&self.0,&other.0)",
            "DeliveryBinding(Arc::new(DeliveryState{state:AtomicU8::new(PENDING)",
            "pubfnregister_waker(", "coordination:Mutex<ListenerRegistration>",
            "self.binding.0.listener.coordination.is_poisoned()",
            "NotificationPhase::Running|NotificationPhase::Completed=>{self.binding.0.listener.fail();Err(WorkBrowserLeaseDeliveryPollError::RegistrationClosed)}",
            "_=>{self.binding.0.listener.fail();Err(WorkBrowserLeaseDeliveryPollError::Notification)}",
            "Err(poisoned)=>{let_registration=poisoned.into_inner();self.binding.0.listener.fail();Err(WorkBrowserLeaseDeliveryPollError::Notification)}",
            "drop(proposed);result",
            "ifregistration.notifier_taken||registration.phase!=NotificationPhase::Pending",
            "ifterminal==RETURNED&&registration.waker.is_some()&&!registration.notifier_taken",
            "ifpublished&&!registration.notifier_taken{",
            "registration.phase=NotificationPhase::Running;registration.waker.clone()};",
            "letreturned=waker.is_none_or(|waker|{std::panic::catch_unwind",
            "ifreturned&&!self.binding.0.listener.failed.load(Ordering::Acquire){registration.phase=NotificationPhase::Completed;true}",
            "self.binding.0.publish(RETURNED)", "self.binding.0.publish(UNPROVEN)",
            "self.binding.0.listener.failed.load(Ordering::Acquire)",
            "pubstructWorkBrowserLeaseDeliveryNotification",
            "PENDING=>Ok(None)",
            "compare_exchange(state,CONSUMED,Ordering::AcqRel,Ordering::Acquire)",
            "(state!=CONSUMED&&state!=ABANDONED).then_some(ABANDONED)",
            "compare_exchange(PENDING,terminal,Ordering::AcqRel,Ordering::Acquire)",
            "compare_exchange(PENDING,UNPROVEN,Ordering::AcqRel,Ordering::Acquire,)",
            "receipt.returned&&self.lease==receipt.lease&&self.delivery.as_ref().is_some_and(|binding|binding.matches(&receipt.binding))",
            "Err(Box::new(WorkBrowserLeaseDeliveryRefusal{ended:self,receipt,}))",
        ],
        &[
            "AgentNativeShutdownProof", "AgentBrowserShutdownOutcome", "Serialize", "Deserialize",
            "std::thread", "tokio::", "Condvar", "FnOnce", "is_clean(",
            "signaled.swap(",
        ],
    ),
    (
        "crates/zephium-engine/src/agent_work_resource_probe_port.rs",
        &[
            "ifself.construction_evidence_claimed.swap(true,Ordering::AcqRel){return;}",
            "letevidence=sample()", "*first=Some(evidence)", "admission.witness_resource(resource)?",
            "letguard=admission.witness_resource(resource)?", "*guard.construction_evidence.lock().ok()?",
            "#[cfg(feature=\"native-agentic-public-resource-probe\")]PublicProductBrief",
            "Self::RenderingFixture=>fixed_fixture(target)", "Self::RenderingFixture=>8", "Self::PublicProductBrief=>1",
            "target.as_url().as_str()==\"https://shop.pimoroni.com/products/raspberry-pi-pico-2\"",
            "url.host_str()==Some(\"127.0.0.1\")", "url.path()==\"/semantic-rendering-v1.html\"",
            "url.query().is_none()", "url.fragment().is_none()", "url.username().is_empty()", "url.password().is_none()",
            "self.resource==next.resource", "self.view==next.view", "self.world==next.world", "self.document==next.document",
            "self.completed.checked_add(1)==Some(next.completed)", "next.invocation>self.invocation",
            "self.admission.witness_resource(&request.resource)", "self.admission.reserve()",
            "completion(self.request.clone(),evidence)", "self.permit.release()",
            "if!state.taken||state.sealed||state.factory.is_some()",
        ],
        &["ContextJoin::", "ContextIdentity::", "#[derive(Serialize", "reqwest::", "evaluateJavaScript"],
    ),
    (
        "crates/zephium-engine/src/host/work_resource_witness.rs",
        &[
            "request.document.admits(target)", "admission.document!=request.document",
            "self.witness_admission.as_mut().is_none_or(Admission::read)",
            "self.samples>=self.document.read_limit()", "self.samples+=1",
            "resource.witness_admission=Some(Admission{document:request.document,samples:0,})",
            "ifrequest.operation==Op::Retire{letstate=resource.retire_witness_state();task.complete(state,None);return;}",
            "Arc::ptr_eq(&resource.guard,&guard)", "self.witness_attempted=true",
            "self.retire_witness_state()==State::Retired", "ifstate==State::Retired",
            "view.semantic()?.witness_identity()?", "view.work_navigation()?.witness_document()?",
            "resource.last_invocation!=0||guard.execution_reserved()",
            "resource.witness=Some(RenderingHolder", "lease.present_resource(guard.resource())",
            "letSome(permit)=guard.notification_permit()", "Duration::from_millis(50)",
            "self.action.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take()",
            "queued.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take()",
        ],
        &["ContextJoin", "ContextIdentity", "cancel_run(", "evaluateJavaScript", "load_url(", "setActivationPolicy", "activateIgnoringOtherApps", "makeKeyAndOrderFront", "setInactiveSchedulingPolicy"],
    ),
    (
        "crates/zephium-engine/src/platform/macos/agentic_resource_driver.rs",
        &[
            "letForegroundRenderingAdmission(human)=admission", "if!human.is_current()",
            "mpsc::sync_channel(4)", "Duration::from_secs(15)", "Duration::from_secs(5)",
            "[u64;7]=[0,50,100,200,400,800,1600]", "Vec::with_capacity(8)",
            "self.rows.construct_document(", "self.rows.observation_dispatch_refused(*request)",
            "failure:ContextPortFailure::Stale", "old.run()!=lease.run()", "old.resource()==lease.resource()",
            "prior.retained_after_one_read(&stamp)", "self.ended!=2", "self.port.seal_for_shutdown(audit)",
            "!rendering_reply_matches(&self.phase,request)", "*index<2&&request==expected&&request.operation==RenderOp::Inspect",
            "sample_foreground_snapshot(&snapshot,correlation.frame().context(),&origin)",
            "self.rows.is_quiescent()", "self.human.is_current()", "drop(self)",
        ],
        &["ContextIdentity::", "ContextRegistry::", "invoke_semantic(", "ContextNativeRequest::", "evaluateJavaScript", "NSApplication::", "reqwest::", "OPENAI_API_KEY", "std::thread::sleep", "runUntilDate", "activateIgnoringOtherApps", "makeKeyAndOrderFront"],
    ),
    (
        "crates/zephium-agentic/src/work_browser_observation.rs",
        &[
            "self.admits_lease(lease,now)?",
            "row.observation_sequence.checked_add(1)",
            "*sequence<=MAX_SEMANTIC_RUNTIME_DOCUMENT_INVOCATIONS",
            "ContextGeneration::new(lease.generation)",
            "row.observation_sequence=sequence;row.observation=Some(join.clone())",
            "row.observation.as_ref()!=Some(&completion.join)",
            "row.lease.as_ref()!=Some(&completion.join.lease)",
            "now>=completion.join.lease.deadline",
            "SemanticRuntimeSettlement::try_new(self.join.correlation.clone(),outcome)",
            "SemanticObservationBudget::INITIAL_FILTERED",
            "SemanticRuntimeBudget::INITIAL_FILTERED",
        ],
        &[".cancel_run(", "evaluateJavaScript", "ForegroundRendering"],
    ),
    (
        "crates/zephium-engine/src/work_resource_port.rs",
        &[
            "request.resource()!=&self.resource",
            "request.document()!=self.document.as_ref()",
            "request.document_policy()!=self.document_policy",
            "construction_pending:true",
            "state.phase==Phase::Constructing&&state.construction_pending&&!state.uncertain",
            // a866eb38: human handoff delivery is a fourth owned callback debt.
            // ad2ef7cb: an in-flight media delivery also keeps the resource busy.
            "!state.construction_pending&&state.retirement_delivery.is_none()&&state.human_delivery.is_none()&&!state.media_delivery&&state.reads==0&&state.navigation.is_none()&&state.action.is_none()&&state.callbacks==0&&!state.notification_pending",
            "letremove=guard.construction_returned()",
            "self.admission.work_construction_returned(&guard)",
            "state.phase=Phase::Revoking",
            "state.callbacks==0",
            "now<lease.deadline()",
            "state.reads==0&&state.navigation.is_none()&&state.action.is_none()&&state.callbacks==0&&!state.notification_pending",
            "admission.reserve_audit().ok()",
            "state.notification_pending||state.phase==Phase::Destroyed",
            "completion(matcheffective{Some(document)ifoutcome==Outcome::HumanContinued=>{request.complete_human_document(document)}Some(document)=>request.complete_document(document),None=>request.complete(outcome),})",
            "self.guard.read_terminal_begin()",
            "self.guard.read_terminal_end()",
            "self.permit.release()",
            "state.phase==Phase::Retained&&!state.uncertain&&state.lease.is_none()&&state.retirement_delivery.is_none()",
            "state.phase==Phase::Acquiring&&state.retirement_delivery.is_none()",
            "state.lease.is_some()||state.retirement_delivery.is_some()",
            "state.retirement_delivery.as_ref()==Some(lease)",
            "exact&&callback_returned&&permit_released&&port_open&&self.health_current()&&!state.uncertain&&state.phase==Phase::Retained",
            "health:Option<WorkBrowserResourceHealthReporter>,health_permit:Option<AgentTaskPermit>",
            "guard.health=health;guard.health_permit=health_permit",
            "health.is_current(&self.resource)",
            "ifrequest.operation()==Operation::Construct{guard.install_health();}",
            "letpublished=ifretained{delivery.is_none_or(|owner|owner.publish_returned())}else{drop(delivery);false}",
            "drop(state);letnotified=notification.is_none_or(|notification|notification.notify())",
            "if!notified{state.uncertain=true;",
            "ifexact&&permit_released&&state.retirement_delivery.as_ref()==Some(lease){",
            "self.permit.release();ifmedia{self.guard.finish_media_delivery(callback_returned,self.permit.released&&self.permit.admission.counts().is_some(),);}ifletSome(operation)=human{self.guard.finish_human_delivery(","ifletSome(lease)=&revocation{self.guard.finish_revocation_delivery(",
            "self.permit.released&&self.permit.admission.counts().is_some()",
            "(construction||revocation.is_some()||human.is_some()||media)&&self.guard.destruction_started()",
            "Arc::ptr_eq(current,guard)",
            "ingress.rows.len()>=MAX_LIVE_CONTEXTS",
            ">=zephium_agentic::MAX_EXECUTING_CONTEXTS",
        ],
        &[
            "ContextIdentity::new(",
            "ContextJoin::",
            "ContextRegistry",
            "cancel_run(",
            "ForegroundRendering",
        ],
    ),
    (
        "crates/zephium-engine/src/host/work_resource.rs",
        &[
            // 88d35dc0: one slow-page retry, clamped to the original deadline (pinned in validate).
            "letoriginal_deadline=guard.construction_deadline(Instant::now());",
            "iforiginal_deadline.is_none_or(|deadline|deadline<=Instant::now()){task.complete(Outcome::Refused);return;}",
            "resource.record_construction_failure(\"construction_deadline\")",
            "resource.record_construction_failure(\"navigation_gate\")",
            "resource.record_construction_failure(\"native_health\")",
            "self.guard.record_construction_evidence(||{",
            "witness_admission:Option<witness::Admission>",
            "self.agent_contexts.len()+self.work_resources.len()>=MAX_LIVE_CONTEXTS",
            "execution_count<=MAX_EXECUTING_CONTEXTS",
            "guard.acquisition_current(lease,now)",
            "if!guard.construction_current()",
            "gate.arm_with_policy(document.clone(),guard.document_policy())",
            "gate.finalize_after_quiet_period(ticket,||{crate::platform::imp::current_url(view.view())})",
            "DocumentFinalizationProgress::Ready(effective)ifguard.construction_current()",
            "task.complete_document(effective)",
            "operation==Operation::Destroy&&!self.work_resources.contains_key(&id)&&!guard.callbacks_drained()",
            "WorkNativeResource::unconstructed(guard.clone(),reservation)",
            "ifresource.prepare_destruction()",
            // 08219870/64d6c7b9: screenshots and native Back are owned debts too.
            "self.retire_construction();self.cancel_observation(SemanticRuntimePortFailure::Shutdown);self.cancel_action();",
            "screenshot.cancelled.store(true,Ordering::Release);",
            "ifletSome(navigation)=self.navigation.take(){navigation.refuse(ContextPortFailure::Shutdown);}ifletSome(history)=self.history_back.take(){history.refuse(ContextPortFailure::Shutdown);}ifletSome(task)=self.revocation.take(){task.complete(Outcome::Refused);}self.retire_page();self.destruction_drained()",
            // Shared retirement still owes every physical callback. Windows
            // additionally retains native storage, frame and controller-close debt.
            "self.retirement_clean&&self.view.is_none()&&self.guard.callbacks_drained()&&!self.frame_in_flight.load(Ordering::Acquire)&&self.observation.is_none()&&self.action.is_none()&&self.navigation.is_none()&&!self.history_back_pending()",
            "#[cfg(target_os=\"macos\")]{self.screenshot.is_none()}",
            "#[cfg(target_os=\"windows\")]if!view.cancel_work_storage()||!view.work_native_activity_drained()||self.frame_in_flight.load(Ordering::Acquire){returnfalse;}",
            "letnative_profile=view.work_native_profile().unwrap_or(self.guard.resource().identity().profile());",
            "ifletErr(debt)=view.close(){letdebt=super::OwnedWindowsCleanupDebt::new(debt,self.native_resource.take());super::queue_windows_cleanup_debt(native_profile,debt);self.retirement_clean=false;self.guard.fail();}",
            "!self.erasure_tombstones.contains(&resource.profile())",
            "native_resource.reclassify(NativeResourceClass::AgentContext)",
            "retirement_clean:false",
            "crate::platform::imp::build_owned_work_view(",
            "letstore=ifguard.work_website_data(){Some(self.work_data_store(profile)?)}",
            "!=Some(&super::profiles::ProfilePersistenceClass::Durable)",
            "resource_retained:true",
            "guard.lease_drained(lease)",
            "guard.callbacks_drained()",
            "resource.observation.is_none()",
            "view.semantic_pending_for_audit()==Some(false)",
            "Arc::ptr_eq(&resource.guard,&guard)",
            "request.operation()==self.operation&&request.lease()==self.lease.as_ref()",
            "resource.construction.as_ref().is_some_and(|task|deadline.matches(task))",
            "resource.revocation.as_ref().is_some_and(|task|deadline.matches(task))",
            "resource.destruction.as_ref().is_some_and(|task|deadline.matches(task))",
        ],
        &[
            "ContextJoin",
            "view_origin",
            "cancel_run(",
            "cancel_semantic(",
            "AgentOwnedContext",
            "ContextNativePermit",
            "dispatch_action(",
            "evaluateJavaScript",
            "ForegroundRendering",
            "probe_",
        ],
    ),
    (
        "crates/zephium-engine/src/platform/work_document_navigation.rs",
        &[
            "canonical_equal:expected==&actual", "raw_equal:expected.as_str()==current",
            "query_equal:expected.query()==actual.query()", "fragment_equal:expected.fragment()==actual.fragment()",
            "state.evidence.location_callback_after_commit_before_ready=true",
            "state.phase!=Phase::Bootstrap||!state.bootstrap_finished||state.target.is_some()",
            "expected.as_url().as_str()==target",
            "state.native_id==Some(event.id)",
            "Some(target.as_url().as_str())==current",
            "ifletOk(mutstate)=self.0.lock(){state.clear_write_navigation();state.phase=Phase::Refused;}",
            "state.phase=Phase::Retired",
            "state.phase=Phase::Sampling",
            "state.location_revision!=revision",
            "target.as_url().as_str()==raw",
            "state.policy.admits_final_document(requested,effective)",
            "state.effective=Some(effective.clone())",
            "state.phase!=Phase::Ready||state.operation.is_some()||state.native_id.is_none()",
            "state.navigation_epoch!=source.navigation_epoch().get()",
            "source.identity()!=next.identity()",
            "source.context_generation()!=next.context_generation()",
            "source.cancellation_generation()!=next.cancellation_generation()",
            "source.navigation_epoch().get().checked_add(1)!=Some(next.navigation_epoch().get())",
            "source.frame_generation().get().checked_add(1)!=Some(next.frame_generation().get())",
            "request.redirect_policy().is_some()",
            "letoperation=state.operation.take()?",
            "state.navigation_epoch=operation.context().navigation_epoch().get()",
        ],
        &[
            "ContextRunId",
            "ContextJoin::",
            "ContextRegistry",
            "AgentNavigationOperation",
            "evaluateJavaScript",
        ],
    ),
    (
        "crates/zephium-engine/src/agent_context_port.rs",
        &[
            "if!self.work_is_absent(){return;}",
            "if!self.work_is_absent(){returnErr(ContextPortFailure::ProfileBusy);}",
            "self.schedule_work_lifecycle(request,completion)",
            "self.schedule_work_observation(request,completion)",
            "self.schedule_work_navigation(request,completion)",
        ],
        &[],
    ),
    (
        "crates/zephium-engine/src/host/agent_context.rs",
        &[
            "checked_add(self.work_resources.len())",
            ".filter(|resource|resource.resident())",
            ".filter(|resource|resource.pending())",
            "task.work_ingress_matches(",
            ".any(|resource|resource.profile()==profile)",
            "self.force_shutdown_work_resources()&&self.agent_contexts.is_empty()",
        ],
        &[],
    ),
    (
        "crates/zephium-engine/src/host/content_rules.rs",
        &[
            "self.work_resources",
            "resource.replace_content_policy_registration(registration)",
        ],
        &[],
    ),
    (
        "crates/zephium-engine/src/platform/macos/mod.rs",
        &[
            "pubfncurrent_url(view:&wry::WebView)->Option<String>{bounded_current_url(view).ok()}",
            "PAGE_URL_UTF16_LIMIT:usize=8*1_024", "PAGE_URL_UTF8_LIMIT:usize=8*1_024",
            "value.length()>PAGE_URL_UTF16_LIMIT", "value.len()<=PAGE_URL_UTF8_LIMIT",
            "Ok(current)=>(gate.ready(Some(&current)),E::compare(expected,&current))",
            "Err(CurrentUrlUnavailable::MissingNativeUrl)=>(false,E::MissingNativeUrl)",
            "Err(CurrentUrlUnavailable::MissingAbsoluteString)=>(false,E::MissingAbsoluteString)",
            "Err(CurrentUrlUnavailable::Utf16Limit)=>(false,E::Utf16Limit)",
            "Err(CurrentUrlUnavailable::Utf8Limit)=>(false,E::Utf8Limit)",
        ],
        &[],
    ),
];

fn validate_adapter(source: &str, required: &[&str], forbidden: &[&str]) -> Result<(), String> {
    let source = compact(production(source));
    for needle in required {
        require(&source, needle)?;
    }
    for needle in forbidden {
        if source.contains(needle) {
            return Err(format!("Work native boundary forbids {needle}"));
        }
    }
    Ok(())
}

fn production(source: &str) -> &str {
    source
        .split_once("\n#[cfg(test)]\nmod tests")
        .map_or(source, |(production, _)| production)
}

fn compact(source: &str) -> String {
    source.chars().filter(|c| !c.is_whitespace()).collect()
}
fn require(source: &str, needle: &str) -> Result<(), String> {
    if source.contains(needle) {
        Ok(())
    } else {
        Err(format!("Work resource boundary missing {needle}"))
    }
}
fn validate(source: &str, port: &str) -> Result<(), String> {
    let source = compact(source);
    let port = compact(port);
    require(&source, "pubstructWorkBrowserResourceIdentity{work:WorkId,resource:WorkBrowserResourceId,profile:ProfileId,context:ContextId,}")?;
    require(
        &source,
        "std::time::Duration::from_secs(matchself{Self::Initial=>30,Self::SlowPageRetry=>60,})",
    )?;
    for needle in [
        "Arc::ptr_eq(&self.0,&other.0)",
        "self.sequence.checked_add(1)",
        "self.rows.len()>=MAX_LIVE_CONTEXTS",
        "row.lease.is_some()).count()>=MAX_EXECUTING_CONTEXTS",
        "row.phase=WorkBrowserResourcePhase::Revoking;row.pending=Some(operation.clone())",
        "row.destruction_attempted=true;row.destruction=Some(operation.clone())",
        "sequence:lease.generation",
        "sequence:resource.incarnation",
        "ifsealed||now>=lease.deadline",
        "WorkBrowserResourceEvent::RevocationRequired(lease.clone())",
        "ifdebt.bounded()&&debt.is_empty()&&resource_retained",
        "resource_retained&&row.observation.is_none()",
        "row.pending.is_none()&&row.destruction.is_none()&&row.lease.is_none()",
        "row.pending.as_ref()!=Some(&completion.operation)",
        "row.document_policy.admits_final_document(requested,effective)",
        "row.effective_document=effective",
        "row.destruction.as_ref()==Some(&completion.operation)",
        "WorkBrowserResourceEvent::DebtSettled(row.join.clone())",
        "request:Box<WorkBrowserResourceRequest>",
        "pub(crate)structWorkBrowserNativeShutdownAdmission{_authority:Authority,}",
        "ifself.native_shutdown_started{returnErr(WorkBrowserResourceError::Sealed);}",
        "if!self.is_quiescent(){returnErr(WorkBrowserResourceError::Phase);}",
        "self.native_shutdown_started=true",
        "WorkBrowserNativeShutdownAdmission{_authority:self.authority.clone(),}",
    ] {
        require(&source, needle)?;
    }
    for forbidden in [
        "ContextIdentity::new(",
        "AgentNativeShutdownProof",
        "std::thread",
        "tokio::",
        "ContextNativeResourceSnapshot",
        "cancel_run(",
        "begin_document_load(",
        "evaluateJavaScript",
        "SEMANTIC_RUNTIME_CHANNEL_STOP",
    ] {
        if source.contains(forbidden) {
            return Err(format!("Work resource boundary forbids {forbidden}"));
        }
    }
    require(&port, "fnwork_resource_lifecycle(&self,request:crate::WorkBrowserResourceRequest,_completion:crate::WorkBrowserResourceCompletionCallback,)->crate::WorkBrowserResourceDispatch{crate::WorkBrowserResourceDispatch::Rejected{request:Box::new(request),failure:ContextPortFailure::Unsupported,}}")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    const SOURCE: &str = include_str!("../../crates/zephium-agentic/src/work_browser_resource.rs");
    const PORT: &str = include_str!("../../crates/zephium-agentic/src/context_port.rs");
    #[test]
    fn document_refusal_clears_one_shot_write_authority_before_sealing() {
        let source =
            include_str!("../../crates/zephium-engine/src/platform/work_document_navigation.rs");
        let (_, required, forbidden) = ADAPTER_RULES
            .iter()
            .find(|(path, _, _)| path.ends_with("platform/work_document_navigation.rs"))
            .unwrap();
        validate_adapter(source, required, forbidden).unwrap();
        let source = compact(production(source));
        let guarded = "ifletOk(mutstate)=self.0.lock(){state.clear_write_navigation();state.phase=Phase::Refused;}";
        for replacement in [
            "ifletOk(mutstate)=self.0.lock(){state.phase=Phase::Refused;}",
            "ifletOk(mutstate)=self.0.lock(){state.clear_write_navigation();}",
            "ifletOk(mutstate)=self.0.lock(){state.phase=Phase::Refused;state.clear_write_navigation();}",
        ] {
            assert!(source.contains(guarded));
            assert!(validate_adapter(&source.replace(guarded, replacement), required, forbidden).is_err());
        }
    }
    #[test]
    fn url_revocation_cannot_be_moved_after_host_failure_notification() {
        let source =
            include_str!("../../crates/zephium-engine/src/platform/macos/agent_context.rs");
        validate_url_revocation_order(source).unwrap();
        let source = compact(production(source));
        let close = "work_location_semantic.revoke_document_authority();";
        let changed = source.replace(close, "").replace(
            "invoke_owned_unit_callback(location_invariant.as_ref(),location_panic.as_ref(),);",
            &format!("invoke_owned_unit_callback(location_invariant.as_ref(),location_panic.as_ref(),);{close}"),
        );
        assert!(validate_url_revocation_order(&changed).is_err());
    }
    #[test]
    fn passive_action_lifetime_cannot_depend_on_queued_host_terminal_or_extend_budget() {
        let source = include_str!("../../crates/zephium-engine/src/host/work_resource_action.rs");
        let (_, required, forbidden) = ADAPTER_RULES
            .iter()
            .find(|(path, _, _)| path.ends_with("host/work_resource_action.rs"))
            .unwrap();
        validate_adapter(source, required, forbidden).unwrap();
        let source = compact(production(source));
        for changed in [
            source.replace(
                "(runtime_pending||runtime_settling)",
                "(runtime_pending||(self.terminal.is_some()&&runtime_settling))",
            ),
            source.replace("!self.cancelled&&self.dispatched", "self.dispatched"),
            source.replace("Duration::from_secs(3)", "Duration::from_secs(30)"),
            source.replace(
                "deadline.checked_sub(RETIREMENT_MARGIN)",
                "deadline.checked_add(RETIREMENT_MARGIN)",
            ),
            source.replace("semantic.revoked_settling_action(action.attempt)", "true"),
        ] {
            assert!(validate_adapter(&changed, required, forbidden).is_err());
        }
    }
    #[test]
    fn resource_boundary_rejects_run_ownership_false_drain_and_probe_authority() {
        validate(SOURCE, PORT).unwrap();
        let source = compact(production(SOURCE));
        for changed in [
            source.replace("work:WorkId,", "work:ContextRunId,"),
            source.replace("Arc::ptr_eq(&self.0,&other.0)", "true"),
            source.replace("debt.is_empty()&&resource_retained", "true"),
            source.replace("sealed||now>=lease.deadline", "false"),
            source.replace("row.destruction.is_none()", "true"),
            source.replace("sequence:lease.generation", "sequence:self.next()?"),
            source.replace(
                "self.native_shutdown_started=true",
                "self.native_shutdown_started=false",
            ),
            source.replace("if!self.is_quiescent()", "iffalse"),
            format!("{source}\nlet fake = AgentNativeShutdownProof;"),
            format!("{source}\ncancel_run();"),
        ] {
            assert!(validate(&changed, PORT).is_err());
        }
        assert!(validate(
            SOURCE,
            &PORT.replace(
                "failure: ContextPortFailure::Unsupported,",
                "failure: ContextPortFailure::Cancelled,"
            )
        )
        .is_err());
    }
    #[test]
    fn native_boundary_rejects_missing_ownership_guards_and_legacy_authority() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        for (path, required, forbidden) in ADAPTER_RULES {
            let original = std::fs::read_to_string(root.join(path)).unwrap();
            let source = compact(production(&original));
            validate_adapter(&source, required, forbidden)
                .unwrap_or_else(|e| panic!("{path}: {e}"));
            for needle in *required {
                let changed = source.replace(needle, "false");
                assert!(
                    validate_adapter(&changed, required, forbidden).is_err(),
                    "{path}: {needle}"
                );
            }
            for needle in *forbidden {
                assert!(
                    validate_adapter(&format!("{source}{needle}"), required, forbidden).is_err(),
                    "{path}: {needle}"
                );
            }
        }
    }
}
