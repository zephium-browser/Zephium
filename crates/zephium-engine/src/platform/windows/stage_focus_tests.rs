//! Drive both hide paths without changing the test desktop's keyboard focus.

use super::*;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use windows::core::w;
use windows::Win32::Foundation::E_NOTIMPL;
use windows::Win32::UI::WindowsAndMessaging::WS_VISIBLE;
use windows_core::Ref;

struct FocusRecord {
    focus: HWND,
    foreground: HWND,
    targets: Vec<HWND>,
    moved: Vec<(&'static str, COREWEBVIEW2_MOVE_FOCUS_REASON)>,
}

thread_local! {
    static FOCUS: RefCell<Option<FocusRecord>> = const { RefCell::new(None) };
}

pub(super) fn focus_snapshot() -> Option<(HWND, HWND)> {
    FOCUS.with(|record| {
        record
            .borrow()
            .as_ref()
            .map(|record| (record.focus, record.foreground))
    })
}

pub(super) fn record_focus_target(target: HWND) -> bool {
    FOCUS.with(|record| {
        let mut record = record.borrow_mut();
        let Some(record) = record.as_mut() else {
            return false;
        };
        record.focus = target;
        record.targets.push(target);
        true
    })
}

fn record_move_focus(label: &'static str, reason: COREWEBVIEW2_MOVE_FOCUS_REASON) {
    FOCUS.with(|record| {
        if let Some(record) = record.borrow_mut().as_mut() {
            record.moved.push((label, reason));
        }
    });
}

struct Windows(Vec<HWND>);

impl Windows {
    fn create(&mut self, parent: Option<HWND>) -> HWND {
        // SAFETY: test-owned off-screen windows, never activated or focused.
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_NOACTIVATE,
                w!("STATIC"),
                w!(""),
                WS_VISIBLE | if parent.is_some() { WS_CHILD } else { WS_POPUP },
                -10000,
                -10000,
                100,
                100,
                parent,
                None,
                None,
                None,
            )
            .unwrap()
        };
        self.0.push(hwnd);
        hwnd
    }
}

impl Drop for Windows {
    fn drop(&mut self) {
        FOCUS.with(|record| *record.borrow_mut() = None);
        for hwnd in self.0.iter().rev() {
            // SAFETY: all handles belong to this fixture and thread.
            let _ = unsafe { DestroyWindow(*hwnd) };
        }
    }
}

#[windows_core::implement(ICoreWebView2Controller)]
struct Controller {
    label: &'static str,
    on_hide: Box<dyn Fn()>,
}

impl ICoreWebView2Controller_Impl for Controller_Impl {
    fn SetIsVisible(&self, visible: BOOL) -> windows_core::Result<()> {
        if !visible.as_bool() {
            (self.on_hide)();
        }
        Ok(())
    }
    fn IsVisible(&self, _: *mut BOOL) -> windows_core::Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn Bounds(&self, _: *mut RECT) -> windows_core::Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn SetBounds(&self, _: &RECT) -> windows_core::Result<()> {
        Ok(())
    }
    fn ZoomFactor(&self, _: *mut f64) -> windows_core::Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn SetZoomFactor(&self, _: f64) -> windows_core::Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn add_ZoomFactorChanged(
        &self,
        _: Ref<'_, ICoreWebView2ZoomFactorChangedEventHandler>,
        _: *mut i64,
    ) -> windows_core::Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn remove_ZoomFactorChanged(&self, _: i64) -> windows_core::Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn SetBoundsAndZoomFactor(&self, _: &RECT, _: f64) -> windows_core::Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn MoveFocus(&self, reason: COREWEBVIEW2_MOVE_FOCUS_REASON) -> windows_core::Result<()> {
        record_move_focus(self.label, reason);
        Ok(())
    }
    fn add_MoveFocusRequested(
        &self,
        _: Ref<'_, ICoreWebView2MoveFocusRequestedEventHandler>,
        _: *mut i64,
    ) -> windows_core::Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn remove_MoveFocusRequested(&self, _: i64) -> windows_core::Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn add_GotFocus(
        &self,
        _: Ref<'_, ICoreWebView2FocusChangedEventHandler>,
        _: *mut i64,
    ) -> windows_core::Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn remove_GotFocus(&self, _: i64) -> windows_core::Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn add_LostFocus(
        &self,
        _: Ref<'_, ICoreWebView2FocusChangedEventHandler>,
        _: *mut i64,
    ) -> windows_core::Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn remove_LostFocus(&self, _: i64) -> windows_core::Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn add_AcceleratorKeyPressed(
        &self,
        _: Ref<'_, ICoreWebView2AcceleratorKeyPressedEventHandler>,
        _: *mut i64,
    ) -> windows_core::Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn remove_AcceleratorKeyPressed(&self, _: i64) -> windows_core::Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn ParentWindow(&self, _: *mut HWND) -> windows_core::Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn SetParentWindow(&self, _: HWND) -> windows_core::Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn NotifyParentWindowPositionChanged(&self) -> windows_core::Result<()> {
        Ok(())
    }
    fn Close(&self) -> windows_core::Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn CoreWebView2(&self) -> windows_core::Result<ICoreWebView2> {
        Err(E_NOTIMPL.into())
    }
}

#[test]
fn hides_return_focus_after_settlement_including_a_revision_redrive() {
    for redrive in [false, true] {
        for deny in [
            "",
            "selected",
            "chrome",
            "background",
            "null",
            "visible",
            "destroyed",
        ] {
            let mut windows = Windows(Vec::new());
            let owner = windows.create(None);
            let page = windows.create(Some(owner));
            let renderer = windows.create(Some(page));
            let chrome = windows.create(Some(owner));
            let other = windows.create(None);
            let stage = Stage::new(owner, 8.0, |_, _| {});
            let id = ItemId::generate();
            let weak = Rc::downgrade(&stage.state);
            let supersede = Cell::new(redrive);
            let controller: ICoreWebView2Controller = Controller {
                label: "page",
                on_hide: Box::new(move || {
                    if deny == "visible" {
                        // SAFETY: reshow this fixture's page without activation
                        // to exercise the final native visibility recheck.
                        let _ = unsafe {
                            ShowWindow(page, windows::Win32::UI::WindowsAndMessaging::SW_SHOWNA)
                        };
                    }
                    if supersede.replace(false) {
                        weak.upgrade().unwrap().borrow_mut().revision += 1;
                    }
                }),
            }
            .into();
            stage.state.borrow_mut().views.insert(
                id,
                HostView {
                    #[cfg(all(debug_assertions, feature = "measure"))]
                    last_show: Rc::default(),
                    visual: None,
                    container: Some(page),
                    controller,
                    serial: 1,
                    applied: Cell::new(AppliedPlacement::default()),
                    consecutive_failures: Cell::new(0),
                    terminal_failure_reported: Cell::new(false),
                    generation: Arc::new(AtomicBool::new(true)),
                    presentation_permit: Arc::new(AtomicBool::new(true)),
                },
            );
            if deny == "selected" {
                stage.state.borrow_mut().visible.insert(id);
            }
            FOCUS.with(|record| {
                *record.borrow_mut() = Some(FocusRecord {
                    focus: match deny {
                        "chrome" => chrome,
                        "null" => HWND::default(),
                        _ => renderer,
                    },
                    foreground: if deny == "background" { other } else { owner },
                    targets: Vec::new(),
                    moved: Vec::new(),
                });
            });
            if deny == "destroyed" {
                // SAFETY: destroying the page also destroys its renderer.
                unsafe { DestroyWindow(page).unwrap() };
                windows.0.retain(|hwnd| *hwnd != page && *hwnd != renderer);
            }
            hide_views(&stage.state, &[id]);
            if redrive {
                FOCUS.with(|record| assert!(record.borrow().as_ref().unwrap().targets.is_empty()));
                assert!(stage.state.borrow().visibility_uncertain.contains(&id));
                // The queued layout uses apply_native_placement, the second
                // production hide path, at the new authoritative revision.
                sync(&stage.state);
            }
            FOCUS.with(|record| {
                let record = record.borrow();
                let expected = if deny.is_empty() { vec![owner] } else { vec![] };
                assert_eq!(
                    record.as_ref().unwrap().targets,
                    expected,
                    "{redrive}/{deny}"
                );
            });
        }
    }
}

fn hidden_view(stage: &Stage, on_hide: impl Fn() + 'static) -> ItemId {
    let id = ItemId::generate();
    let controller: ICoreWebView2Controller = Controller {
        label: "page",
        on_hide: Box::new(on_hide),
    }
    .into();
    stage.state.borrow_mut().views.insert(
        id,
        HostView {
            #[cfg(all(debug_assertions, feature = "measure"))]
            last_show: Rc::default(),
            visual: None,
            container: None,
            controller,
            serial: 1,
            applied: Cell::new(AppliedPlacement {
                window_visible: Some(false),
                controller_visible: Some(false),
                ..AppliedPlacement::default()
            }),
            consecutive_failures: Cell::new(0),
            terminal_failure_reported: Cell::new(false),
            generation: Arc::new(AtomicBool::new(true)),
            presentation_permit: Arc::new(AtomicBool::new(true)),
        },
    );
    id
}

#[test]
fn a_new_zoom_during_child_reveal_retries_without_another_layout() {
    let mut windows = Windows(Vec::new());
    let owner = windows.create(None);
    let child = windows.create(Some(owner));
    // SAFETY: this off-screen child belongs to the fixture.
    let _ = unsafe { ShowWindow(child, SW_HIDE) };
    let stage = Stage::new(owner, 8.0, |_, _| panic!("placement failed"));
    let id = hidden_view(&stage, || {});
    let controller = {
        let mut state = stage.state.borrow_mut();
        state.ready.insert(id);
        let view = state.views.get_mut(&id).unwrap();
        view.container = Some(child);
        view.controller.clone()
    };
    let preview = super::super::preview::Preview::fixture(&controller);
    super::super::preview::defer_hide(&controller);
    preview.suspended(|| {});
    let applied = Rc::new(Cell::new(false));
    let latest = applied.clone();
    let weak = Rc::downgrade(&preview);
    preview.defer_zoom(move |_| {
        weak.upgrade()
            .unwrap()
            .defer_zoom(move |_| latest.set(true));
    });
    assert!(stage.apply(
        Some(Rect::new(0.0, 0.0, 800.0, 600.0)),
        Some(Pane::Leaf(id)),
        &[id],
        Some(id),
    ));
    sync(&stage.state);
    assert!(preview.sleeping());
    assert!(stage.state.borrow().dirty.contains(&id));
    sync(&stage.state);
    assert!(applied.get());
    assert_eq!(
        stage.state.borrow().views[&id].applied.get().window_visible,
        Some(true)
    );
}

#[test]
fn failed_wake_cleanup_hides_even_with_a_hidden_placement() {
    let stage = Stage::new(HWND::default(), 8.0, |_, _| panic!("placement failed"));
    let hides = Rc::new(Cell::new(0));
    let calls = hides.clone();
    let id = hidden_view(&stage, move || calls.set(calls.get() + 1));
    stage.after_wake(id, true);
    sync(&stage.state);
    assert_eq!(hides.get(), 0);
    stage.after_wake(id, false);
    sync(&stage.state);
    assert_eq!(hides.get(), 1);
    assert!(stage.allows_suspend(id));
}

#[test]
fn a_new_layout_during_one_hide_cannot_lose_the_other_hide() {
    let stage = Stage::new(HWND::default(), 8.0, |_, _| panic!("placement failed"));
    let seen = Rc::new(Cell::new(0));
    for bit in [1, 2] {
        let state = Rc::downgrade(&stage.state);
        let hidden = seen.clone();
        let id = hidden_view(&stage, move || {
            if hidden.get() == 0 {
                state.upgrade().unwrap().borrow_mut().revision += 1;
            }
            hidden.set(hidden.get() | bit);
        });
        stage.after_wake(id, false);
    }
    sync(&stage.state);
    sync(&stage.state);
    assert_eq!(seen.get(), 3);
}

#[test]
fn a_page_never_revealed_returns_focus_once_deselected() {
    for selected in [false, true] {
        let mut windows = Windows(Vec::new());
        let owner = windows.create(None);
        let page = windows.create(Some(owner));
        let renderer = windows.create(Some(page));
        // SAFETY: hide this fixture's page as a navigating page stays hidden.
        let _ = unsafe { ShowWindow(page, windows::Win32::UI::WindowsAndMessaging::SW_HIDE) };
        let stage = Stage::new(owner, 8.0, |_, _| {});
        let id = ItemId::generate();
        let controller: ICoreWebView2Controller = Controller {
            label: "page",
            on_hide: Box::new(|| panic!("an already hidden page is not hidden again")),
        }
        .into();
        stage.state.borrow_mut().views.insert(
            id,
            HostView {
                #[cfg(all(debug_assertions, feature = "measure"))]
                last_show: Rc::default(),
                visual: None,
                container: Some(page),
                controller,
                serial: 1,
                applied: Cell::new(AppliedPlacement {
                    window_visible: Some(false),
                    controller_visible: Some(false),
                    ..AppliedPlacement::default()
                }),
                consecutive_failures: Cell::new(0),
                terminal_failure_reported: Cell::new(false),
                generation: Arc::new(AtomicBool::new(true)),
                presentation_permit: Arc::new(AtomicBool::new(true)),
            },
        );
        if selected {
            stage.state.borrow_mut().visible.insert(id);
        }
        FOCUS.with(|record| {
            *record.borrow_mut() = Some(FocusRecord {
                focus: renderer,
                foreground: owner,
                targets: Vec::new(),
                moved: Vec::new(),
            });
        });
        hide_views(&stage.state, &[id]);
        FOCUS.with(|record| {
            let expected = if selected { vec![] } else { vec![owner] };
            assert_eq!(
                record.borrow().as_ref().unwrap().targets,
                expected,
                "{selected}"
            );
        });
    }
}

#[test]
fn closing_a_focused_tab_returns_focus_before_teardown_and_focuses_the_successor_page() {
    let mut windows = Windows(Vec::new());
    let owner = windows.create(None);
    let page_a = windows.create(Some(owner));
    let renderer_a = windows.create(Some(page_a));
    let page_b = windows.create(Some(owner));
    let _ = unsafe { ShowWindow(page_b, windows::Win32::UI::WindowsAndMessaging::SW_HIDE) };
    let stage = Stage::new(owner, 8.0, |_, _| {});
    let tab_a = ItemId::generate();
    let tab_b = ItemId::generate();
    let ctrl_a: ICoreWebView2Controller = Controller {
        label: "a",
        on_hide: Box::new(|| {}),
    }
    .into();
    let ctrl_b: ICoreWebView2Controller = Controller {
        label: "b",
        on_hide: Box::new(|| {}),
    }
    .into();
    {
        let mut s = stage.state.borrow_mut();
        s.views.insert(
            tab_a,
            HostView {
                #[cfg(all(debug_assertions, feature = "measure"))]
                last_show: Rc::default(),
                visual: None,
                container: Some(page_a),
                controller: ctrl_a,
                serial: 1,
                applied: Cell::new(AppliedPlacement {
                    window_visible: Some(true),
                    controller_visible: Some(true),
                    ..AppliedPlacement::default()
                }),
                consecutive_failures: Cell::new(0),
                terminal_failure_reported: Cell::new(false),
                generation: Arc::new(AtomicBool::new(true)),
                presentation_permit: Arc::new(AtomicBool::new(true)),
            },
        );
        s.views.insert(
            tab_b,
            HostView {
                #[cfg(all(debug_assertions, feature = "measure"))]
                last_show: Rc::default(),
                visual: None,
                container: Some(page_b),
                controller: ctrl_b,
                serial: 2,
                applied: Cell::new(AppliedPlacement {
                    window_visible: Some(false),
                    controller_visible: Some(false),
                    ..AppliedPlacement::default()
                }),
                consecutive_failures: Cell::new(0),
                terminal_failure_reported: Cell::new(false),
                generation: Arc::new(AtomicBool::new(true)),
                presentation_permit: Arc::new(AtomicBool::new(true)),
            },
        );
        s.ready.insert(tab_a);
        s.ready.insert(tab_b);
        s.visible.insert(tab_a);
        s.hidden = false;
    }
    FOCUS.with(|record| {
        *record.borrow_mut() = Some(FocusRecord {
            focus: renderer_a,
            foreground: owner,
            targets: Vec::new(),
            moved: Vec::new(),
        });
    });

    // Shell::commit closes the outgoing view first and lays out its successor next.
    stage.remove_view(tab_a);
    FOCUS.with(|record| {
        assert_eq!(record.borrow().as_ref().unwrap().targets, vec![owner]);
    });
    assert!(stage.state.borrow().pending_page_focus.is_some());

    assert!(stage.apply(
        Some(Rect::new(0.0, 0.0, 800.0, 600.0)),
        Some(Pane::Leaf(tab_b)),
        &[tab_b],
        Some(tab_b),
    ));
    sync(&stage.state);

    FOCUS.with(|record| {
        let record = record.borrow();
        let record = record.as_ref().unwrap();
        assert_eq!(
            record.moved,
            vec![("b", COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC)]
        );
    });
    assert!(stage.state.borrow().pending_page_focus.is_none());

    // Subsequent layout syncs must not re-steal focus once handed off.
    stage.state.borrow_mut().dirty.insert(tab_b);
    sync(&stage.state);
    FOCUS.with(|record| {
        assert_eq!(record.borrow().as_ref().unwrap().moved.len(), 1);
    });
}

#[test]
fn switching_tabs_transfers_focus_to_the_revealed_page_unless_chrome_held_focus() {
    for chrome_focused in [false, true] {
        let mut windows = Windows(Vec::new());
        let owner = windows.create(None);
        let chrome = windows.create(Some(owner));
        let page_a = windows.create(Some(owner));
        let renderer_a = windows.create(Some(page_a));
        let page_b = windows.create(Some(owner));
        let _ = unsafe { ShowWindow(page_b, windows::Win32::UI::WindowsAndMessaging::SW_HIDE) };
        let stage = Stage::new(owner, 8.0, |_, _| {});
        let tab_a = ItemId::generate();
        let tab_b = ItemId::generate();
        let ctrl_a: ICoreWebView2Controller = Controller {
            label: "a",
            on_hide: Box::new(|| {}),
        }
        .into();
        let ctrl_b: ICoreWebView2Controller = Controller {
            label: "b",
            on_hide: Box::new(|| {}),
        }
        .into();
        {
            let mut s = stage.state.borrow_mut();
            s.views.insert(
                tab_a,
                HostView {
                    #[cfg(all(debug_assertions, feature = "measure"))]
                    last_show: Rc::default(),
                    visual: None,
                    container: Some(page_a),
                    controller: ctrl_a,
                    serial: 1,
                    applied: Cell::new(AppliedPlacement {
                        window_visible: Some(true),
                        controller_visible: Some(true),
                        ..AppliedPlacement::default()
                    }),
                    consecutive_failures: Cell::new(0),
                    terminal_failure_reported: Cell::new(false),
                    generation: Arc::new(AtomicBool::new(true)),
                    presentation_permit: Arc::new(AtomicBool::new(true)),
                },
            );
            s.views.insert(
                tab_b,
                HostView {
                    #[cfg(all(debug_assertions, feature = "measure"))]
                    last_show: Rc::default(),
                    visual: None,
                    container: Some(page_b),
                    controller: ctrl_b,
                    serial: 2,
                    applied: Cell::new(AppliedPlacement {
                        window_visible: Some(false),
                        controller_visible: Some(false),
                        ..AppliedPlacement::default()
                    }),
                    consecutive_failures: Cell::new(0),
                    terminal_failure_reported: Cell::new(false),
                    generation: Arc::new(AtomicBool::new(true)),
                    presentation_permit: Arc::new(AtomicBool::new(true)),
                },
            );
            s.ready.insert(tab_a);
            s.ready.insert(tab_b);
            s.visible.insert(tab_a);
            s.hidden = false;
        }
        FOCUS.with(|record| {
            *record.borrow_mut() = Some(FocusRecord {
                focus: if chrome_focused { chrome } else { renderer_a },
                foreground: owner,
                targets: Vec::new(),
                moved: Vec::new(),
            });
        });

        assert!(stage.apply(
            Some(Rect::new(0.0, 0.0, 800.0, 600.0)),
            Some(Pane::Leaf(tab_b)),
            &[tab_b],
            Some(tab_b),
        ));
        sync(&stage.state);

        FOCUS.with(|record| {
            let record = record.borrow();
            let record = record.as_ref().unwrap();
            if chrome_focused {
                assert!(record.moved.is_empty());
            } else {
                assert_eq!(
                    record.moved,
                    vec![("b", COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC)]
                );
            }
        });
    }
}

#[test]
fn empty_stage_clears_pending_focus_handoff_so_chrome_keeps_focus() {
    let mut windows = Windows(Vec::new());
    let owner = windows.create(None);
    let page_a = windows.create(Some(owner));
    let renderer_a = windows.create(Some(page_a));
    let page_b = windows.create(Some(owner));
    let _ = unsafe { ShowWindow(page_b, windows::Win32::UI::WindowsAndMessaging::SW_HIDE) };
    let stage = Stage::new(owner, 8.0, |_, _| {});
    let tab_a = ItemId::generate();
    let tab_b = ItemId::generate();
    {
        let mut s = stage.state.borrow_mut();
        s.views.insert(
            tab_a,
            HostView {
                #[cfg(all(debug_assertions, feature = "measure"))]
                last_show: Rc::default(),
                visual: None,
                container: Some(page_a),
                controller: Controller {
                    label: "a",
                    on_hide: Box::new(|| {}),
                }
                .into(),
                serial: 1,
                applied: Cell::new(AppliedPlacement {
                    window_visible: Some(true),
                    controller_visible: Some(true),
                    ..AppliedPlacement::default()
                }),
                consecutive_failures: Cell::new(0),
                terminal_failure_reported: Cell::new(false),
                generation: Arc::new(AtomicBool::new(true)),
                presentation_permit: Arc::new(AtomicBool::new(true)),
            },
        );
        s.views.insert(
            tab_b,
            HostView {
                #[cfg(all(debug_assertions, feature = "measure"))]
                last_show: Rc::default(),
                visual: None,
                container: Some(page_b),
                controller: Controller {
                    label: "b",
                    on_hide: Box::new(|| {}),
                }
                .into(),
                serial: 2,
                applied: Cell::new(AppliedPlacement {
                    window_visible: Some(false),
                    controller_visible: Some(false),
                    ..AppliedPlacement::default()
                }),
                consecutive_failures: Cell::new(0),
                terminal_failure_reported: Cell::new(false),
                generation: Arc::new(AtomicBool::new(true)),
                presentation_permit: Arc::new(AtomicBool::new(true)),
            },
        );
        s.ready.insert(tab_a);
        s.ready.insert(tab_b);
        s.visible.insert(tab_a);
        s.hidden = false;
    }
    FOCUS.with(|record| {
        *record.borrow_mut() = Some(FocusRecord {
            focus: renderer_a,
            foreground: owner,
            targets: Vec::new(),
            moved: Vec::new(),
        });
    });

    stage.remove_view(tab_a);
    assert!(stage.state.borrow().pending_page_focus.is_some());

    // Switching onto an empty stage (e.g. built-in New Tab) clears the handoff.
    assert!(stage.apply(None, None, &[], None));
    assert!(stage.state.borrow().pending_page_focus.is_none());
    sync(&stage.state);

    // Revealing a page later must not fire the cleared handoff.
    assert!(stage.apply(
        Some(Rect::new(0.0, 0.0, 800.0, 600.0)),
        Some(Pane::Leaf(tab_b)),
        &[tab_b],
        Some(tab_b),
    ));
    sync(&stage.state);
    FOCUS.with(|record| {
        assert!(record.borrow().as_ref().unwrap().moved.is_empty());
    });
}

#[test]
fn removing_focused_split_pane_schedules_sync_when_surviving_pane_is_clean() {
    let mut windows = Windows(Vec::new());
    let owner = windows.create(None);
    let page_a = windows.create(Some(owner));
    let renderer_a = windows.create(Some(page_a));
    let page_b = windows.create(Some(owner));
    let stage = Stage::new(owner, 8.0, |_, _| {});
    let tab_a = ItemId::generate();
    let tab_b = ItemId::generate();
    {
        let mut s = stage.state.borrow_mut();
        s.views.insert(
            tab_a,
            HostView {
                #[cfg(all(debug_assertions, feature = "measure"))]
                last_show: Rc::default(),
                visual: None,
                container: Some(page_a),
                controller: Controller {
                    label: "a",
                    on_hide: Box::new(|| {}),
                }
                .into(),
                serial: 1,
                applied: Cell::new(AppliedPlacement {
                    window_visible: Some(true),
                    controller_visible: Some(true),
                    ..AppliedPlacement::default()
                }),
                consecutive_failures: Cell::new(0),
                terminal_failure_reported: Cell::new(false),
                generation: Arc::new(AtomicBool::new(true)),
                presentation_permit: Arc::new(AtomicBool::new(true)),
            },
        );
        s.views.insert(
            tab_b,
            HostView {
                #[cfg(all(debug_assertions, feature = "measure"))]
                last_show: Rc::default(),
                visual: None,
                container: Some(page_b),
                controller: Controller {
                    label: "b",
                    on_hide: Box::new(|| {}),
                }
                .into(),
                serial: 2,
                applied: Cell::new(AppliedPlacement {
                    window_visible: Some(true),
                    controller_visible: Some(true),
                    ..AppliedPlacement::default()
                }),
                consecutive_failures: Cell::new(0),
                terminal_failure_reported: Cell::new(false),
                generation: Arc::new(AtomicBool::new(true)),
                presentation_permit: Arc::new(AtomicBool::new(true)),
            },
        );
        s.ready.insert(tab_a);
        s.ready.insert(tab_b);
        s.visible.insert(tab_a);
        s.visible.insert(tab_b);
        s.active = Some(tab_b);
        s.hidden = false;
    }
    FOCUS.with(|record| {
        *record.borrow_mut() = Some(FocusRecord {
            focus: renderer_a,
            foreground: owner,
            targets: Vec::new(),
            moved: Vec::new(),
        });
    });

    stage.remove_view(tab_a);
    assert!(stage.state.borrow().dirty.is_empty());
    assert!(stage.state.borrow().pending_page_focus.is_some());
    // Timer must be armed (or already drained synchronously if SetTimer failed).
    let scheduled = stage.state.borrow().layout_timer.is_some();
    if scheduled {
        sync(&stage.state);
    }
    FOCUS.with(|record| {
        assert_eq!(
            record.borrow().as_ref().unwrap().moved,
            vec![("b", COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC)]
        );
    });
    assert!(stage.state.borrow().pending_page_focus.is_none());
}

#[test]
fn focus_transfer_refuses_background_minimized_or_already_focused_windows() {
    use windows::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_MINIMIZE, SW_RESTORE};

    let mut windows = Windows(Vec::new());
    let owner = windows.create(None);
    let other = windows.create(None);
    let chrome = windows.create(Some(owner));
    let target = windows.create(Some(owner));
    let sibling = windows.create(Some(owner));
    let sibling_renderer = windows.create(Some(sibling));
    let handoff = FocusHandoff::install(owner).unwrap();

    for (focus, foreground, owns_keyboard) in [
        (owner, owner, true),
        (owner, other, false),
        (HWND::default(), owner, false),
        (chrome, owner, false),
        (target, owner, false),
        (sibling_renderer, owner, false),
    ] {
        FOCUS.with(|record| {
            *record.borrow_mut() = Some(FocusRecord {
                focus,
                foreground,
                targets: Vec::new(),
                moved: Vec::new(),
            });
        });
        assert_eq!(handoff.owns_keyboard(), owns_keyboard);
    }

    FOCUS.with(|record| record.borrow_mut().as_mut().unwrap().focus = owner);
    // SAFETY: test-owned offscreen window, restored before drop.
    unsafe {
        let _ = ShowWindow(owner, SW_MINIMIZE);
        assert!(!handoff.owns_keyboard());
        let _ = ShowWindow(owner, SW_RESTORE);
    }

    // Losing foreground while the stage waits also discards the receipt.
    let stage = Stage::new(owner, 8.0, |_, _| {});
    let tab = ItemId::generate();
    {
        let mut state = stage.state.borrow_mut();
        state.hidden = false;
        state.visible.insert(tab);
        state.active = Some(tab);
        state.pending_page_focus = Some(FocusHandoff::install(owner).unwrap());
    }
    FOCUS.with(|record| record.borrow_mut().as_mut().unwrap().foreground = other);
    restore_page_focus(&stage.state, 0);
    assert!(stage.state.borrow().pending_page_focus.is_none());
}

#[test]
fn closing_focused_split_pane_focuses_the_intended_successor_not_first_tree_leaf() {
    use zephium_core::split::Axis;

    let mut windows = Windows(Vec::new());
    let owner = windows.create(None);
    let page_a = windows.create(Some(owner));
    let page_b = windows.create(Some(owner));
    let renderer_b = windows.create(Some(page_b));
    let page_c = windows.create(Some(owner));
    let stage = Stage::new(owner, 8.0, |_, _| {});
    let tab_a = ItemId::generate();
    let tab_b = ItemId::generate();
    let tab_c = ItemId::generate();
    {
        let mut s = stage.state.borrow_mut();
        for (id, container, label, serial) in [
            (tab_a, page_a, "a", 1),
            (tab_b, page_b, "b", 2),
            (tab_c, page_c, "c", 3),
        ] {
            s.views.insert(
                id,
                HostView {
                    #[cfg(all(debug_assertions, feature = "measure"))]
                    last_show: Rc::default(),
                    visual: None,
                    container: Some(container),
                    controller: Controller {
                        label,
                        on_hide: Box::new(|| {}),
                    }
                    .into(),
                    serial,
                    applied: Cell::new(AppliedPlacement {
                        window_visible: Some(true),
                        controller_visible: Some(true),
                        ..AppliedPlacement::default()
                    }),
                    consecutive_failures: Cell::new(0),
                    terminal_failure_reported: Cell::new(false),
                    generation: Arc::new(AtomicBool::new(true)),
                    presentation_permit: Arc::new(AtomicBool::new(true)),
                },
            );
            s.ready.insert(id);
            s.visible.insert(id);
        }
        s.tree = Some(Pane::Branch {
            axis: Axis::Row,
            ratio: 0.33,
            a: Box::new(Pane::Leaf(tab_a)),
            b: Box::new(Pane::Branch {
                axis: Axis::Row,
                ratio: 0.5,
                a: Box::new(Pane::Leaf(tab_b)),
                b: Box::new(Pane::Leaf(tab_c)),
            }),
        });
        s.active = Some(tab_b);
        s.hidden = false;
    }
    FOCUS.with(|record| {
        *record.borrow_mut() = Some(FocusRecord {
            focus: renderer_b,
            foreground: owner,
            targets: Vec::new(),
            moved: Vec::new(),
        });
    });

    // Closing the active pane must wait for the replacement layout's successor
    // instead of prematurely focusing the first surviving tree leaf.
    stage.remove_view(tab_b);
    assert!(stage.state.borrow().pending_page_focus.is_some());
    sync(&stage.state);
    FOCUS.with(|record| {
        assert!(record.borrow().as_ref().unwrap().moved.is_empty());
    });
    assert!(stage.state.borrow().pending_page_focus.is_some());

    // Apply the surviving split [tab_a, tab_c] with tab_c as the shell's successor.
    assert!(stage.apply(
        Some(Rect::new(0.0, 0.0, 800.0, 600.0)),
        Some(Pane::Branch {
            axis: Axis::Row,
            ratio: 0.5,
            a: Box::new(Pane::Leaf(tab_a)),
            b: Box::new(Pane::Leaf(tab_c)),
        }),
        &[tab_a, tab_c],
        Some(tab_c),
    ));
    sync(&stage.state);

    FOCUS.with(|record| {
        assert_eq!(
            record.borrow().as_ref().unwrap().moved,
            vec![("c", COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC)]
        );
    });
    assert!(stage.state.borrow().pending_page_focus.is_none());
}

#[test]
fn pending_focus_waits_for_unready_successor_instead_of_falling_back_to_earlier_leaf() {
    delayed_split_handoff(|_, _, _| {}, true);
}

#[test]
fn chrome_takes_focus_while_the_successor_is_waiting_for_reveal() {
    delayed_split_handoff(
        |_, chrome, _| {
            FOCUS.with(|record| record.borrow_mut().as_mut().unwrap().focus = chrome);
        },
        false,
    );
}

#[test]
fn losing_and_regaining_foreground_during_reveal_discards_the_handoff() {
    delayed_split_handoff(
        |owner, _, other| {
            use windows::Win32::UI::WindowsAndMessaging::SendMessageW;

            FOCUS.with(|record| record.borrow_mut().as_mut().unwrap().foreground = other);
            // SAFETY: this sends deactivation to the test-owned window without
            // moving the desktop's actual foreground window.
            unsafe {
                SendMessageW(
                    owner,
                    WM_ACTIVATE,
                    Some(WPARAM(WA_INACTIVE as usize)),
                    Some(LPARAM(other.0 as isize)),
                );
            }
            FOCUS.with(|record| record.borrow_mut().as_mut().unwrap().foreground = owner);
        },
        false,
    );
}

fn delayed_split_handoff(interrupt: impl FnOnce(HWND, HWND, HWND), should_focus: bool) {
    use zephium_core::split::Axis;

    let mut windows = Windows(Vec::new());
    let owner = windows.create(None);
    let chrome = windows.create(Some(owner));
    let other = windows.create(None);
    let page_a = windows.create(Some(owner));
    let page_b = windows.create(Some(owner));
    let renderer_b = windows.create(Some(page_b));
    let page_c = windows.create(Some(owner));
    let _ = unsafe { ShowWindow(page_c, windows::Win32::UI::WindowsAndMessaging::SW_HIDE) };
    let stage = Stage::new(owner, 8.0, |_, _| {});
    let tab_a = ItemId::generate();
    let tab_b = ItemId::generate();
    let tab_c = ItemId::generate();
    {
        let mut s = stage.state.borrow_mut();
        for (id, container, label, serial, shown) in [
            (tab_a, page_a, "a", 1, true),
            (tab_b, page_b, "b", 2, true),
            (tab_c, page_c, "c", 3, false),
        ] {
            s.views.insert(
                id,
                HostView {
                    #[cfg(all(debug_assertions, feature = "measure"))]
                    last_show: Rc::default(),
                    visual: None,
                    container: Some(container),
                    controller: Controller {
                        label,
                        on_hide: Box::new(|| {}),
                    }
                    .into(),
                    serial,
                    applied: Cell::new(AppliedPlacement {
                        window_visible: Some(shown),
                        controller_visible: Some(shown),
                        ..AppliedPlacement::default()
                    }),
                    consecutive_failures: Cell::new(0),
                    terminal_failure_reported: Cell::new(false),
                    generation: Arc::new(AtomicBool::new(true)),
                    presentation_permit: Arc::new(AtomicBool::new(true)),
                },
            );
            if shown {
                s.ready.insert(id);
                s.visible.insert(id);
            }
        }
        s.active = Some(tab_b);
        s.hidden = false;
    }
    FOCUS.with(|record| {
        *record.borrow_mut() = Some(FocusRecord {
            focus: renderer_b,
            foreground: owner,
            targets: Vec::new(),
            moved: Vec::new(),
        });
    });

    stage.remove_view(tab_b);
    assert!(stage.apply(
        Some(Rect::new(0.0, 0.0, 800.0, 600.0)),
        Some(Pane::Branch {
            axis: Axis::Row,
            ratio: 0.5,
            a: Box::new(Pane::Leaf(tab_a)),
            b: Box::new(Pane::Leaf(tab_c)),
        }),
        &[tab_a, tab_c],
        Some(tab_c),
    ));
    sync(&stage.state);

    // tab_a is already ready and visible, but focus must wait for tab_c.
    FOCUS.with(|record| {
        assert!(record.borrow().as_ref().unwrap().moved.is_empty());
    });
    assert!(stage.state.borrow().pending_page_focus.is_some());

    // No layout pass runs between the focus change and the replacement's reveal.
    interrupt(owner, chrome, other);
    assert!(stage.set_ready(tab_c));
    sync(&stage.state);
    FOCUS.with(|record| {
        let expected = if should_focus {
            vec![("c", COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC)]
        } else {
            Vec::new()
        };
        assert_eq!(record.borrow().as_ref().unwrap().moved, expected);
    });
    assert!(stage.state.borrow().pending_page_focus.is_none());
}
