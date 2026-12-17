//! Mechanical regression guards for the release-excluded actual-lifecycle seam.

use std::path::Path;

pub(crate) fn check(root: &Path) -> Result<(), String> {
    let read = |path| {
        std::fs::read_to_string(root.join(path))
            .map_err(|e| format!("foreground rendering boundary: {e}"))
    };
    let native = read("crates/zephium-engine/src/platform/macos/agentic_foreground_probe.rs")?;
    let host = read("crates/zephium-engine/src/host/agent_foreground_probe.rs")?;
    let port = read("crates/zephium-engine/src/agent_foreground_probe_port.rs")?;
    validate(&native, &host, &port)?;
    validate_document_readiness(&read(
        "crates/zephium-engine/src/platform/agent_navigation.rs",
    )?)?;
    validate_driver(&read(
        "crates/zephium-engine/src/platform/macos/agentic_foreground_driver.rs",
    )?)?;
    for (path, needle) in [
        ("crates/zephium-engine/Cargo.toml", "native-agentic-foreground-probe=[\"native-agentic-semantic-probe\"]"),
        ("crates/zephium-engine/src/platform/macos/mod.rs", "#[cfg(feature=\"native-agentic-foreground-probe\")]modagentic_foreground_probe;"),
        ("crates/zephium-engine/src/agent_context_port.rs", "#[cfg(all(target_os=\"macos\",feature=\"native-agentic-foreground-probe\"))]fnprobe_foreground_rendering("),
        ("crates/zephium-agentic/src/context_port.rs", "#[cfg(feature=\"probe-harness\")]fnprobe_foreground_rendering("),
        ("crates/zephium-agentic/src/lib.rs", "#[cfg(feature=\"probe-harness\")]modforeground_rendering_probe;"),
    ] { require(&compact(&read(path)?), needle)?; }
    Ok(())
}

fn validate_driver(driver: &str) -> Result<(), String> {
    let driver = compact(driver);
    {
        let source = &driver;
        for forbidden in [
            "NSRunLoop",
            "nextEventMatchingMask",
            "finishLaunching(",
            "setActivationPolicy(",
            "activateIgnoringOtherApps",
            "makeKey",
            "makeMain",
            "makeFirstResponder(",
            "evaluateJavaScript",
            "reqwest::",
            "OPENAI_API_KEY",
            "std::thread::sleep",
        ] {
            if source.contains(forbidden) {
                return Err(format!("foreground driver forbids {forbidden}"));
            }
        }
    }
    for required in [
        "pubstructForegroundRenderingAdmission(pub(crate)HumanForegroundGuard);",
        "HumanForegroundGuard::capture_exact(expected_main)",
        "admission:ForegroundRenderingAdmission",
        "letForegroundRenderingAdmission(human)=admission;",
        "if!human.is_current()",
        "mpsc::sync_channel(4)",
        "Duration::from_secs(15)",
        "Duration::from_secs(5)",
        "[u64;8]",
        "self.port.seal_for_shutdown(audit)",
        "reply_matches(&self.phase,&reply)",
        "self.human.is_current()",
        "sample_foreground_snapshot(&snapshot,self.join()?,&origin)",
        "self.cleanup_failure=Some(reason)",
        "drop(self)",
        "native_witness_drained",
        "context.get().and_then(super::agentic_foreground_probe::native_failure_evidence)",
    ] {
        require(&driver, required)?;
    }
    if driver.find("if!human.is_current()") >= driver.find("FixtureServer::start()") {
        return Err(
            "exact foreground admission revalidation must precede Work construction".into(),
        );
    }
    if driver.matches("fail_driver(\"policy_dispatch\");").count() != 1 {
        return Err("foreground policy dispatch refusal must settle once".into());
    }
    Ok(())
}

fn compact(source: &str) -> String {
    source.chars().filter(|c| !c.is_whitespace()).collect()
}

fn require(source: &str, needle: &str) -> Result<(), String> {
    if source.contains(needle) {
        Ok(())
    } else {
        Err(format!("foreground rendering boundary missing {needle}"))
    }
}

fn validate_document_readiness(source: &str) -> Result<(), String> {
    let source = compact(source);
    let method = source
        .split("pub(crate)fnrendering_document_ready(")
        .nth(1)
        .and_then(|method| {
            method
                .split("pub(crate)fnseal_location_observation(")
                .next()
        })
        .ok_or("foreground document readiness method missing")?;
    for required in [
        "state.renderer_lost||state.observation_sealed||state.armed.is_some()||state.location_replacement_pending",
        "committed.operation.context()==context&&committed.observes_web_location",
        "if!committed.finished",
        "(!state.location_ready&&!state.location_callback_pending).then_some(false)",
        "state.location_ready.then_some(!state.location_callback_pending&&!state.location_dirty)",
    ] { require(method, required)?; }
    Ok(())
}

fn validate(native: &str, host: &str, port: &str) -> Result<(), String> {
    validate_geometry(native)?;
    let native = compact(native);
    let host = compact(host);
    let port = compact(port);
    for source in [&native, &host, &port] {
        for forbidden in [
            "setActivationPolicy(",
            "finishLaunching(",
            "activateIgnoringOtherApps",
            "makeKey",
            "makeMain",
            "makeFirstResponder(",
            "NSRunLoop",
            "nextEventMatchingMask",
            "setInactiveSchedulingPolicy",
            "evaluateJavaScript",
            "std::thread::sleep",
            "_setVisibility",
            "requestAnimationFrame(",
        ] {
            if source.contains(forbidden) {
                return Err(format!("foreground rendering boundary forbids {forbidden}"));
            }
        }
    }
    for required in [
        "Duration::from_secs(5)",
        "surface.setIgnoresMouseEvents(true)",
        "surface.canBecomeKeyWindow()",
        "surface.canBecomeMainWindow()",
        "P::HumanOwnersUnchanged=>human_owners(&self.app)==human_before",
        "self.original_parent.addSubview(&self.page)",
        "self.page.setFrame(self.original_frame)",
        "Weak::from_retained(&surface)",
        "cleanup_state(self.cleanup_failed,true)",
        "self.state=ForegroundRenderingState::DeferredForeground",
        "exact_foreground_admission(expected_main,&*main,foreground(&app,&main,&responder))",
        "!expected.is_null()&&expected==observed&&facts.admitted()",
        "ifcontext.into()!=self.context",
        "(self.context==context.into()).then_some(self.failures)",
        "enumForegroundOwner{Legacy(ContextJoin),#[cfg(feature=\"native-agentic-work-resource-probe\")]Resource(zephium_agentic::WorkBrowserResourceJoin),}",
        "ifslot.is_none()",
        "iftrace.is_none()",
        "&mutself.failures.cleanup",
        "&mutself.failures.primary",
        "P::NoKeyCapability=>!surface.canBecomeKeyWindow()",
        "P::NoMainCapability=>!surface.canBecomeMainWindow()",
        "P::VisibleSurface=>surface.isVisible()",
        "P::ExactPageWindow=>self.page.window().is_some_and(|window|std::ptr::eq(&*window,&**surface))",
        "ifInstant::now()>=deadline",
        "ifInstant::now()>=self.deadline",
    ] {
        require(&native, required)?;
    }
    for required in [
        "binding.join!=context",
        "binding.rendering_probe_attempted=true",
        "binding.rendering_probe=Some(",
        "probe.watchdog=None",
        "samples<8",
        "ContextProfileStorageClass::Ephemeral",
        "self.capabilities.len()!=2",
        "lease.guard(context)",
        "try_with_agent_context_terminal",
        "/semantic-rendering-v1.html",
        "MAX_DOCUMENT_CHECKS:u16=201",
        "now>=self.deadline||self.document_checks>=MAX_DOCUMENT_CHECKS",
        "self.owner=RenderingOwner::Preparing",
        "self.owner=RenderingOwner::Terminal(state)",
        "RenderingOwner::Native(lease)",
        "probe.owner=RenderingOwner::Native(lease.clone())",
        "seal_absent_rendering_owner(&mutbinding.rendering_probe_attempted,binding.rendering_probe.is_none(),)",
        "if!owner_absent{returnfalse;}",
        "*attempted=true",
        "RenderingOwner::Preparing=>ForegroundRenderingLease::owner_unavailable(self.context)",
        "ifself.lease().is_some()",
        "self.view.navigation().rendering_document_ready(context)",
        "probe.document_ready(context,Instant::now(),ready)",
        "ForegroundRenderingLease::prepare(context,self.view.view(),deadline)",
        "Some(false)=>Err(State::AwaitingDocument)",
        "None=>Err(self.refuse_before_native(P::ExactDocument))",
    ] {
        require(&host, required)?;
    }
    for required in [
        "self.admission.reserve()",
        "self.permit.release()",
        "completion(self.request,state)",
        "cancel_without_completion",
        "executed.load(Ordering::Acquire)",
        "ForegroundRenderingLease::begin_attempt(context)",
        "ForegroundFailurePredicate::HostDispatch",
    ] {
        require(&port, required)?;
    }
    if host.find("probe.owner=RenderingOwner::Native(") >= host.find("lease.present(context)") {
        return Err("foreground rendering owner must precede presentation".into());
    }
    if host.find("binding.rendering_probe_attempted=true")
        >= host.find("binding.rendering_probe=Some(")
        || host.find("binding.rendering_probe=Some(")
            >= host.find("binding.advance_foreground_acquisition(context)")
    {
        return Err("foreground acquisition cleanup owner must precede preflight/wait".into());
    }
    if native.find("ifInstant::now()>=deadline") >= native.find("NSWindow::initWithContentRect_")
        || native.find("ifInstant::now()>=self.deadline")
            >= native.find("self.state=ForegroundRenderingState::Acquiring")
    {
        return Err("original rendering deadline must precede allocation and presentation".into());
    }
    Ok(())
}

fn validate_geometry(native: &str) -> Result<(), String> {
    let native = compact(native.split("#[cfg(test)]").next().unwrap_or(native));
    for required in [
        "integral_origin(screen.origin.x,screen.size.width,1280.0)?",
        "integral_origin(screen.origin.y,screen.size.height,800.0)?",
        "letfirst=origin.ceil()",
        "letlast=(origin+(available-required)).floor()",
        "letcenter=(origin+(available-required)/2.0).floor()",
        "Some(center.clamp(first,last))",
        "frame.size==viewport().size",
        "frame.origin.x>=screen.origin.x",
        "frame.origin.y>=screen.origin.y",
        "frame.origin.x+frame.size.width<=screen.origin.x+screen.size.width",
        "frame.origin.y+frame.size.height<=screen.origin.y+screen.size.height",
        "scale.is_finite()&&scale>0.0",
        "&&aligned==frame",
        "if!backing_frame_admitted(frame,screen,native_screen.backingScaleFactor(),native_screen.backingAlignedRect_options(frame,NSAlignmentOptions::AlignAllEdgesNearest),)",
        "P::OnScreenFrame=>admitted_frame(self.frame,self.screen)",
        "P::StableSurfaceFrame=>surface.frame()==self.frame",
    ] {
        require(&native, required)?;
    }
    if native.contains("self.frame=") {
        return Err("foreground geometry plan must remain immutable after preparation".into());
    }
    if native
        .matches("P::StableSurfaceFrame=>surface.frame()==self.frame")
        .count()
        != 2
    {
        return Err("foreground frame must be exact before and after presentation".into());
    }
    require(&native, "NSWindow::initWithContentRect_")?;
    if native.find("if!backing_frame_admitted(") >= native.find("NSWindow::initWithContentRect_") {
        return Err("foreground backing attestation must precede surface allocation".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    const DRIVER: &str =
        include_str!("../../crates/zephium-engine/src/platform/macos/agentic_foreground_driver.rs");
    #[test]
    fn foreground_driver_rejects_custom_loops_raised_queues_and_unproven_closure() {
        validate_driver(DRIVER).unwrap();
        for changed in [
            DRIVER.replace("mpsc::sync_channel(4)", "mpsc::channel()"),
            DRIVER.replace("reply_matches(&self.phase, &reply)", "true"),
            DRIVER.replace("if !human.is_current()", "if false"),
            DRIVER.replace("admission: ForegroundRenderingAdmission", "admission: ()"),
            format!("{DRIVER}\nfail_driver(\"policy_dispatch\");"),
            format!("{DRIVER}\napp.finishLaunching();"),
        ] {
            assert!(validate_driver(&changed).is_err());
        }
    }
    const NATIVE: &str =
        include_str!("../../crates/zephium-engine/src/platform/macos/agentic_foreground_probe.rs");
    const HOST: &str =
        include_str!("../../crates/zephium-engine/src/host/agent_foreground_probe.rs");
    const PORT: &str =
        include_str!("../../crates/zephium-engine/src/agent_foreground_probe_port.rs");

    #[test]
    fn foreground_geometry_rejects_fractional_placement_resize_and_native_plan_substitution() {
        validate_geometry(NATIVE).unwrap();
        for changed in [
            NATIVE.replace("origin.ceil()", "origin.floor()"),
            NATIVE.replace(
                "(origin + (available - required) / 2.0).floor()",
                "origin + (available - required) / 2.0",
            ),
            NATIVE.replace("center.clamp(first, last)", "center"),
            NATIVE.replace("frame.size == viewport().size", "true"),
            NATIVE.replace("frame.origin.x >= screen.origin.x", "true"),
            NATIVE.replace("scale.is_finite()", "true"),
            NATIVE.replace("aligned == frame", "true"),
            NATIVE.replace("native_screen.backingScaleFactor()", "1.0"),
            NATIVE.replace("NSAlignmentOptions::AlignAllEdgesNearest", "options"),
            NATIVE.replace(
                "P::StableSurfaceFrame => surface.frame() == self.frame",
                "P::StableSurfaceFrame => true",
            ),
            NATIVE.replace(
                "surface.orderFrontRegardless();",
                "surface.orderFrontRegardless(); self.frame = surface.frame();",
            ),
        ] {
            assert!(validate_geometry(&changed).is_err());
        }
    }

    #[test]
    fn foreground_document_wait_keeps_exact_identity_original_budget_and_cleanup_owner() {
        const NAVIGATION: &str =
            include_str!("../../crates/zephium-engine/src/platform/agent_navigation.rs");
        validate_document_readiness(NAVIGATION).unwrap();
        for changed in [
            NAVIGATION.replace("committed.operation.context() == context", "true"),
            NAVIGATION.replace(
                "!state.location_callback_pending && !state.location_dirty",
                "true",
            ),
            NAVIGATION.replace("if !committed.finished", "if false"),
        ] {
            assert!(validate_document_readiness(&changed).is_err());
        }
        for changed in [
            HOST.replace(
                "MAX_DOCUMENT_CHECKS: u16 = 201",
                "MAX_DOCUMENT_CHECKS: u16 = 999",
            ),
            HOST.replace("now >= self.deadline", "false"),
            HOST.replace(
                "self.owner = RenderingOwner::Preparing",
                "self.owner = RenderingOwner::AwaitingDocument",
            ),
            HOST.replace("if self.lease().is_some()", "if false"),
            HOST.replace("*attempted = true", "*attempted = false"),
            HOST.replace("if !owner_absent", "if false"),
            HOST.replace(
                "probe.document_ready(context, Instant::now(), ready)",
                "Ok(Instant::now())",
            ),
        ] {
            assert!(validate(NATIVE, &changed, PORT).is_err());
        }
        assert!(validate(
            &NATIVE.replace("if Instant::now() >= self.deadline", "if false"),
            HOST,
            PORT
        )
        .is_err());
        assert!(validate(
            NATIVE,
            HOST,
            &PORT.replace(
                "ForegroundRenderingLease::begin_attempt(context)",
                "drop(context)"
            )
        )
        .is_err());
    }

    #[test]
    fn foreground_failures_require_exact_context_sticky_causes_and_unchanged_predicates() {
        validate(NATIVE, HOST, PORT).unwrap();
        for changed in [
            NATIVE.replace("context.into() != self.context", "false"),
            NATIVE.replace(
                "(self.context == context.into()).then_some(self.failures)",
                "Some(self.failures)",
            ),
            NATIVE.replace("if slot.is_none()", "if true"),
            NATIVE.replace("if trace.is_none()", "if true"),
            NATIVE.replace("&mut self.failures.cleanup", "&mut self.failures.primary"),
            NATIVE.replace(
                "P::VisibleSurface => surface.isVisible()",
                "P::VisibleSurface => true",
            ),
            NATIVE.replace(
                "P::NoKeyCapability => !surface.canBecomeKeyWindow()",
                "P::NoKeyCapability => true",
            ),
        ] {
            assert_ne!(changed, NATIVE, "mutation must alter the current source");
            assert!(validate(&changed, HOST, PORT).is_err());
        }
    }

    #[test]
    fn foreground_rendering_rejects_activation_policy_hacks_untracked_owners_and_raised_bounds() {
        validate(NATIVE, HOST, PORT).unwrap();
        for forbidden in [
            "app.activateIgnoringOtherApps(true)",
            "app.finishLaunching()",
            "window.makeKeyAndOrderFront(None)",
            "view.setInactiveSchedulingPolicy(None)",
            "NSRunLoop::currentRunLoop()",
        ] {
            assert!(validate(&format!("{NATIVE}\n{forbidden}"), HOST, PORT).is_err());
        }
        for changed in [
            HOST.replace("samples < 8", "samples < 9"),
            HOST.replace("binding.join != context", "false"),
            HOST.replace("binding.rendering_probe = Some(", "untracked = Some("),
        ] {
            assert!(validate(NATIVE, &changed, PORT).is_err());
        }
        assert!(validate(
            &NATIVE.replace("self.original_parent.addSubview", "other.addSubview"),
            HOST,
            PORT
        )
        .is_err());
        assert!(validate(&NATIVE.replace("expected == observed", "true"), HOST, PORT).is_err());
        assert!(validate(
            NATIVE,
            HOST,
            &PORT.replace("self.admission.reserve()", "unbounded()")
        )
        .is_err());
    }
}
