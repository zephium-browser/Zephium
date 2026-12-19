use super::*;

fn region(engine: &FakeEngine) -> Rect {
    engine
        .layout_regions
        .lock()
        .unwrap()
        .last()
        .copied()
        .flatten()
        .expect("visible page")
}

fn page() -> (Shell, Arc<FakeEngine>, ItemId) {
    let (mut shell, engine, screen) = setup();
    shell.handle(Command::SetWindowSize(Size::new(1500.0, 1300.0)));
    shell.handle(Command::Bootstrap);
    shell.handle(Command::SetWindowFocused(true));
    let id = active_id(&screen);
    navigate_and_commit(&mut shell, id, "https://preview.example/");
    (shell, engine, id)
}

#[test]
fn a_new_tab_or_a_hidden_window_cannot_enter_preview() {
    let (mut shell, engine, screen) = setup();
    shell.handle(Command::Bootstrap);
    let id = active_id(&screen);
    assert_eq!(
        shell.operation_run_command("page.togglePreview").outcome,
        OperationOutcome::NoOp
    );
    navigate_and_commit(&mut shell, id, "https://preview.example/");
    let full = region(&engine);
    shell.handle(Command::SetWindowVisible(false));
    assert_eq!(
        shell.operation_run_command("page.previewPhone").outcome,
        OperationOutcome::NoOp
    );
    shell.handle(Command::SetWindowVisible(true));
    assert_eq!(region(&engine), full);
    assert!(shell.items.tab(id).unwrap().page_preview.is_none());
}

#[test]
fn the_toggle_uses_the_saved_size_on_its_next_activation_only() {
    let (mut shell, engine, _) = page();
    let full = region(&engine);
    let set = |shell: &mut Shell, size: &str| {
        let _ = shell.operation_set_app_setting("tabs.preview-size".into(), size.into());
    };
    set(&mut shell, "375x812");
    shell.handle(Command::Run("page.togglePreview".into()));
    let initial = region(&engine);
    assert_eq!((initial.width, initial.height), (375.0, 812.0));
    set(&mut shell, "812x375");
    assert_eq!(region(&engine), initial);
    shell.handle(Command::Run("page.previewPhone".into()));
    assert_eq!(region(&engine), layout::PagePreview::PHONE.fit(full, 1.0));
    shell.handle(Command::Run("page.togglePreview".into()));
    assert_eq!(region(&engine), full);

    set(&mut shell, "0x812");
    shell.handle(Command::Run("page.togglePreview".into()));
    let landscape = region(&engine);
    assert_eq!((landscape.width, landscape.height), (812.0, 375.0));
    assert_eq!(landscape.x, full.x + (full.width - landscape.width) / 2.0);
    assert_eq!(landscape.y, full.y + (full.height - landscape.height) / 2.0);
}

#[test]
fn rotate_uses_the_current_tab_and_leaves_the_saved_size_alone() {
    let (mut shell, engine, _) = page();
    let full = region(&engine);
    let _ = shell.operation_set_app_setting("tabs.preview-size".into(), "375x812".into());
    shell.handle(Command::Run("page.rotatePreview".into()));
    let landscape = region(&engine);
    assert_eq!((landscape.width, landscape.height), (812.0, 375.0));
    shell.handle(Command::Run("page.previewTablet".into()));
    shell.handle(Command::Run("page.rotatePreview".into()));
    let tablet = region(&engine);
    assert_eq!((tablet.width, tablet.height), (1024.0, 768.0));
    shell.handle(Command::Run("page.rotatePreview".into()));
    assert_eq!(region(&engine), layout::PagePreview::TABLET.fit(full, 1.0));
    shell.handle(Command::Run("page.togglePreview".into()));
    assert_eq!(region(&engine), full);
    shell.handle(Command::Run("page.togglePreview".into()));
    let saved = region(&engine);
    assert_eq!((saved.width, saved.height), (375.0, 812.0));
}

#[test]
fn rotating_a_square_does_not_dispatch_another_layout() {
    let (mut shell, engine, _) = page();
    let _ = shell.operation_set_app_setting("tabs.preview-size".into(), "620x620".into());
    shell.handle(Command::Run("page.togglePreview".into()));
    let count = engine.layout_regions.lock().unwrap().len();
    assert_eq!(
        shell.operation_run_command("page.rotatePreview").outcome,
        OperationOutcome::NoOp
    );
    assert_eq!(engine.layout_regions.lock().unwrap().len(), count);
}

#[test]
fn the_preview_and_drop_targets_move_together_and_toggle_back() {
    let (mut shell, engine, id) = page();
    let full = region(&engine);
    let preview = shell.handle_operation(Command::Run("page.togglePreview".into()));
    assert_eq!(preview.outcome, OperationOutcome::Deferred);
    let phone = region(&engine);
    assert_eq!(phone, layout::PagePreview::PHONE.fit(full, 1.0));
    assert!(shell.resolve_drop(full.x + 1.0, phone.y + 10.0).is_none());
    assert_eq!(
        shell
            .resolve_drop(phone.x + 1.0, phone.y + 10.0)
            .unwrap()
            .tab,
        id
    );

    shell.handle(Command::Run("page.previewLargePhone".into()));
    assert_eq!(
        region(&engine),
        layout::PagePreview::LARGE_PHONE.fit(full, 1.0)
    );
    shell.handle(Command::Run("page.togglePreview".into()));
    assert_eq!(region(&engine), full);
    assert_eq!(shell.items.tab(id).unwrap().zoom, 1.0);
}

#[test]
fn a_preview_stays_with_its_tab_and_yields_to_splits_and_fullscreen() {
    let (mut shell, engine, screen) = setup();
    shell.handle(Command::Bootstrap);
    shell.handle(Command::SetWindowFocused(true));
    let first = active_id(&screen);
    navigate_and_commit(&mut shell, first, "https://first.example/");
    let full = region(&engine);
    shell.handle(Command::Run("page.previewPhone".into()));
    let phone = region(&engine);
    assert_eq!(phone.width, 390.0);
    assert_eq!(phone.height, full.height);

    shell.handle(Command::Open);
    let second = active_id(&screen);
    navigate_and_commit(&mut shell, second, "https://second.example/");
    assert_eq!(region(&engine), full);
    shell.handle(Command::Activate(first));
    assert_eq!(region(&engine), phone);
    shell.handle(Command::SplitWith {
        other: second,
        axis: Axis::Row,
    });
    assert_eq!(region(&engine), full);
    assert_eq!(
        shell.operation_run_command("page.previewTablet").outcome,
        OperationOutcome::NoOp
    );
    assert_eq!(
        shell.operation_run_command("page.rotatePreview").outcome,
        OperationOutcome::NoOp
    );
    shell.handle(Command::Unsplit);
    shell.handle(Command::Activate(first));
    assert_eq!(region(&engine), phone);

    engine
        .fills_window_for_fullscreen
        .store(true, std::sync::atomic::Ordering::Release);
    shell.handle(Command::Engine(EngineEvent::FullscreenChanged {
        id: first,
        active: true,
    }));
    assert_eq!(region(&engine), Rect::new(0.0, 0.0, 1200.0, 800.0));
    assert_eq!(
        shell.operation_run_command("page.togglePreview").outcome,
        OperationOutcome::NoOp
    );
    shell.handle(Command::Engine(EngineEvent::FullscreenChanged {
        id: first,
        active: false,
    }));
    assert_eq!(region(&engine), phone);
}

#[test]
fn preview_follows_applied_zoom_and_fits_the_resized_window() {
    let (mut shell, engine, id) = page();
    let full = region(&engine);
    shell.handle(Command::Run("page.previewTablet".into()));
    let tablet = region(&engine);
    assert_eq!(tablet, layout::PagePreview::TABLET.fit(full, 1.0));
    shell.handle(Command::Run("zoom.in".into()));
    let (_, scale, request) = engine.last_zoom_request();
    assert_eq!(region(&engine), tablet);
    shell.handle(Command::Engine(EngineEvent::ZoomSettled {
        id,
        request,
        applied_scale: scale,
        succeeded: true,
    }));
    assert_eq!(
        region(&engine),
        layout::PagePreview::TABLET.fit(full, scale)
    );
    shell.handle(Command::Engine(EngineEvent::ZoomGesture {
        id,
        scale: 1.25,
    }));
    assert_eq!(region(&engine), layout::PagePreview::TABLET.fit(full, 1.25));
    shell.handle(Command::SetWindowSize(Size::new(800.0, 600.0)));
    let small = region(&engine);
    shell.handle(Command::Run("page.togglePreview".into()));
    assert_eq!(region(&engine), small);
    assert_eq!(shell.items.tab(id).unwrap().zoom, 1.25);
}

#[test]
fn a_refused_layout_or_a_browser_page_cannot_change_a_preview() {
    let (mut shell, engine, id) = page();
    shell.handle(Command::Run("page.previewPhone".into()));
    engine
        .reject_native_dispatch
        .store(true, std::sync::atomic::Ordering::Release);
    let rejected = shell.handle_operation(Command::Run("page.previewTablet".into()));
    assert_eq!(rejected.outcome, OperationOutcome::NativeAdmissionFailed);
    assert_eq!(
        shell.operation_run_command("page.rotatePreview").outcome,
        OperationOutcome::NativeAdmissionFailed
    );
    engine
        .reject_native_dispatch
        .store(false, std::sync::atomic::Ordering::Release);
    shell.handle(Command::ShowBrowserPage(Some(crate::BrowserPage::Settings)));
    assert_eq!(
        shell.operation_run_command("page.togglePreview").outcome,
        OperationOutcome::NoOp
    );
    assert_eq!(
        shell.items.tab(id).unwrap().page_preview,
        Some(layout::PagePreview::PHONE)
    );
}
