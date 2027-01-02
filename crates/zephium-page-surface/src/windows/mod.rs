use super::*;
use anyhow::{bail, Context};
use gpui::{point, size, Bounds, WindowCompositionSurface};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
    time::{Duration, Instant},
};
use webview2_com::{
    CursorChangedEventHandler, FocusChangedEventHandler, Microsoft::Web::WebView2::Win32::*,
    MoveFocusRequestedEventHandler,
};
use windows::{
    core::{IUnknown, Interface},
    Win32::{
        Foundation::{HWND, POINT, RECT},
        Graphics::{DirectComposition::*, Gdi::ScreenToClient},
        UI::{
            Accessibility::IRawElementProviderSimple,
            Input::KeyboardAndMouse::{GetFocus, SetFocus},
            WindowsAndMessaging::*,
        },
    },
};
use windows_numerics::Matrix3x2;

mod accessibility;
mod drag;
mod find_focus;
mod input;
mod material;
mod overlay;
mod pdf;
mod pointer;
pub use drag::{catch_drags, Catch};
pub use find_focus::FindFocus;
pub use material::{MaterialCard, MaterialLayer};
pub use overlay::EdgeSlide;
pub(super) use pdf::PdfWatch;

#[cfg(all(debug_assertions, feature = "check-app", feature = "measure"))]
thread_local! {
    static BOUNDS: Cell<u64> = const { Cell::new(0) };
    static HIDDEN_BOUNDS: Cell<u64> = const { Cell::new(0) };
    static SCALES: Cell<u64> = const { Cell::new(0) };
    static CLIPS: Cell<u64> = const { Cell::new(0) };
    static TRANSFORMS: Cell<u64> = const { Cell::new(0) };
}

#[cfg(all(debug_assertions, feature = "check-app", feature = "measure"))]
impl Surface {
    pub fn measured_composition(window: &Window) -> Option<(usize, usize, usize)> {
        let RawWindowHandle::Win32(handle) = HasWindowHandle::window_handle(window).ok()?.as_raw()
        else {
            return None;
        };
        let pages = pointer::pages(HWND(handle.hwnd.get() as _));
        let mut devices = 0;
        let mut bytes = 0;
        for page in &pages {
            let binding = page.binding.try_borrow().ok()?;
            if let Some(binding) = binding.as_ref()
                && let Some(mask) = &binding.target.try_borrow().ok()?.mask
            {
                devices += 1;
                bytes += mask.surface_bytes();
            }
        }
        Some((pages.len(), devices, bytes))
    }

    pub fn take_placement_counts() -> [(&'static str, u64); 5] {
        [
            ("bounds", BOUNDS.take()),
            ("hidden_bounds", HIDDEN_BOUNDS.take()),
            ("scales", SCALES.take()),
            ("clips", CLIPS.take()),
            ("transforms", TRANSFORMS.take()),
        ]
    }
}

pub(super) struct Host {
    hwnd: HWND,
    focus: FocusHandle,
    page: Option<Rc<Page>>,
}

/// How long a page shown again may still be given its old focus. WebView2 does
/// it within milliseconds; the rest is room for a busy computer.
const RETURNING: Duration = Duration::from_secs(2);

struct Page {
    item: ItemId,
    pdf: RefCell<std::sync::Weak<zephium_engine::PdfInput>>,
    pdf_press: pdf::Press,
    /// What was last pressed here with a device.
    press: crate::press::Presses,
    /// Hears Return and Space, which the page takes without telling.
    _keys: Option<Rc<pdf::Queue>>,
    hwnd: HWND,
    portal: WindowCompositionSurface,
    window: gpui::AsyncWindowContext,
    focus: FocusHandle,
    focus_update: RefCell<Option<gpui::Task<()>>>,
    presented: Cell<bool>,
    keyboard: Cell<bool>,
    /// Set while WebView2 may give a page shown again the focus it last had,
    /// whoever has the keyboard by then.
    returning: Cell<Option<Instant>>,
    generation: Cell<u64>,
    binding: RefCell<Option<Rc<Binding>>>,
    geometry: Cell<Option<(Placement, f64)>>,
    shown: Cell<bool>,
    buttons: Cell<u32>,
    hover: Cell<bool>,
    #[cfg(feature = "measure-overlay")]
    moves_sent: Cell<u64>,
    contacts: RefCell<Vec<u32>>,
    overlays: RefCell<Vec<Rect>>,
}

struct Binding {
    #[cfg(all(debug_assertions, feature = "check-app"))]
    paint: Cell<Option<PaintAsk>>,
    base: ICoreWebView2Controller,
    controller: ICoreWebView2Controller3,
    pending_geometry: Cell<Option<(Placement, f64)>>,
    pending_target: Cell<bool>,
    pending_position: Cell<bool>,
    visual: ICoreWebView2CompositionController,
    environment: ICoreWebView2Environment3,
    provider: IRawElementProviderSimple,
    target: RefCell<Target>,
    accessibility: accessibility::Bridge,
    cursor: Option<i64>,
    focus: Option<i64>,
    entered: Option<i64>,
    exited: Option<i64>,
}

// Keep page geometry on the portal device so GPUI commits both in one frame.
struct Target {
    parent: IDCompositionVisual,
    device: IDCompositionDevice,
    child: IDCompositionVisual,
    clip: IDCompositionRectangleClip,
    mask: Option<material::Mask>,
}

impl Target {
    fn new(handle: Box<dyn std::any::Any>) -> Result<Self> {
        let [visual, device] = *handle
            .downcast::<[gpui_windows_core::IUnknown; 2]>()
            .map_err(|_| anyhow::anyhow!("missing DirectComposition portal"))?;
        // GPUI uses windows-core 0.62, Wry 0.61. Transfer exactly one owned
        // COM reference each at the IUnknown ABI boundary.
        unsafe {
            let parent = IUnknown::from_raw(gpui_windows_core::Interface::into_raw(visual))
                .cast::<IDCompositionVisual>()?;
            let device = IUnknown::from_raw(gpui_windows_core::Interface::into_raw(device))
                .cast::<IDCompositionDevice>()?;
            Self::from_portal(parent, device)
        }
    }

    fn from_portal(parent: IDCompositionVisual, device: IDCompositionDevice) -> Result<Self> {
        unsafe {
            let child = device.CreateVisual()?;
            let clip = device.CreateRectangleClip()?;
            child.SetClip(&clip)?;
            parent.AddVisual(&child, true, None)?;
            Ok(Self {
                parent,
                device,
                child,
                clip,
                mask: None,
            })
        }
    }

    fn place(&self, p: Placement, dpi: f64, old: Option<(Placement, f64)>) -> Result<()> {
        let Some(c) = p.visible() else {
            return Ok(());
        };
        let stretch = p.stretch();
        // The cut is made before the page is drawn larger.
        let cut = dpi / stretch;
        let own = p.radius.min(p.bounds.width.min(p.bounds.height) / 2.);
        let top = match p.round {
            Round::All => own,
            Round::Foot => 0.,
        };
        // What is seen ends at the canvas, whose corners cut it too.
        let (b, near) = (p.bounds, |a: f64, b: f64| (a - b).abs() < 0.01);
        let (left, upper) = (near(b.x, c.x), near(b.y, c.y));
        let right = near(b.x + b.width, c.x + c.width);
        let foot = near(b.y + b.height, c.y + c.height);
        let around = p.cut();
        let round = |i: usize, reaches: bool, own: f64| {
            (around[i].max(if reaches { own } else { 0. }) * cut) as f32
        };
        let round = [
            round(0, left && upper, top),
            round(1, right && upper, top),
            round(2, right && foot, own),
            round(3, left && foot, own),
        ];
        let sides = [
            c.x - b.x,
            c.y - b.y,
            c.x + c.width - b.x,
            c.y + c.height - b.y,
        ]
        .map(|v| (v * cut) as f32);
        unsafe {
            if old.is_none_or(|(q, scale)| {
                scale != dpi
                    || q.stretch() != stretch
                    || q.visible().is_none_or(|v| {
                        q.bounds.x - v.x != p.bounds.x - c.x || q.bounds.y - v.y != p.bounds.y - c.y
                    })
            }) {
                self.child.SetTransform2(&Matrix3x2 {
                    M11: stretch as f32,
                    M22: stretch as f32,
                    M31: ((p.bounds.x - c.x) * dpi) as f32,
                    M32: ((p.bounds.y - c.y) * dpi) as f32,
                    ..Default::default()
                })?;
                #[cfg(all(debug_assertions, feature = "check-app", feature = "measure"))]
                TRANSFORMS.set(TRANSFORMS.get() + 1);
            }
            if old.is_some_and(|(q, scale)| {
                q.visible().is_some()
                    && scale == dpi
                    && q.stretch() == stretch
                    && q.bounds == p.bounds
                    && q.visible() == p.visible()
                    && q.cut() == p.cut()
                    && q.radius == p.radius
                    && q.round == p.round
            }) {
                return Ok(());
            }
            self.clip.SetLeft2(sides[0])?;
            self.clip.SetTop2(sides[1])?;
            self.clip.SetRight2(sides[2])?;
            self.clip.SetBottom2(sides[3])?;
            self.clip.SetTopLeftRadiusX2(round[0])?;
            self.clip.SetTopLeftRadiusY2(round[0])?;
            self.clip.SetTopRightRadiusX2(round[1])?;
            self.clip.SetTopRightRadiusY2(round[1])?;
            self.clip.SetBottomRightRadiusX2(round[2])?;
            self.clip.SetBottomRightRadiusY2(round[2])?;
            self.clip.SetBottomLeftRadiusX2(round[3])?;
            self.clip.SetBottomLeftRadiusY2(round[3])?;
            #[cfg(all(debug_assertions, feature = "check-app", feature = "measure"))]
            CLIPS.set(CLIPS.get() + 1);
        }
        Ok(())
    }
}

impl Drop for Target {
    fn drop(&mut self) {
        unsafe {
            let _ = self.parent.RemoveVisual(self.root());
            let _ = self.device.Commit();
        }
    }
}

#[cfg(all(debug_assertions, feature = "measure", feature = "check-app"))]
impl Binding {
    fn trace(&self, name: &'static str) {
        zephium_engine::measure_controller_write(&self.base, name);
    }
}

impl Drop for Binding {
    fn drop(&mut self) {
        unsafe {
            if let Some(token) = self.focus {
                let _ = self.controller.remove_MoveFocusRequested(token);
            }
            if let Some(token) = self.entered {
                let _ = self.controller.remove_GotFocus(token);
            }
            if let Some(token) = self.exited {
                let _ = self.controller.remove_LostFocus(token);
            }
            if let Some(token) = self.cursor {
                let _ = self.visual.remove_CursorChanged(token);
            }
            #[cfg(all(debug_assertions, feature = "measure", feature = "check-app"))]
            self.trace("DetachTarget");
            let _ = self.visual.SetRootVisualTarget(None);
            let _ = windows::Win32::UI::Accessibility::UiaDisconnectProvider(&self.provider);
        }
    }
}

// Removing or reparenting a focused child can leave this thread with no
// focus window. Never take focus from another window or a different child.
fn may_resume(hwnd: HWND, foreground: HWND, focus: HWND) -> bool {
    foreground == hwnd && (focus == hwnd || focus.0.is_null())
}

// GotFocus is mirrored on a later turn. SetFocus may already have handed
// the keyboard to a shell editor while LostFocus is still in the queue.
fn may_mirror_entry(owner: HWND, foreground: HWND, focus: HWND) -> bool {
    foreground == owner && !focus.0.is_null() && focus != owner
}

#[test]
fn delayed_page_entry_cannot_reclaim_the_composer() {
    let owner = HWND(1usize as _);
    let child = HWND(2usize as _);
    assert!(may_mirror_entry(owner, owner, child));
    assert!(!may_mirror_entry(owner, owner, owner));
    assert!(!may_mirror_entry(owner, owner, HWND::default()));
    assert!(!may_mirror_entry(owner, child, child));
}

#[test]
fn reparenting_can_leave_focus_empty_but_must_not_steal_it() {
    let owner = HWND(1usize as _);
    let other = HWND(2usize as _);
    assert!(may_resume(owner, owner, HWND::default()));
    assert!(may_resume(owner, owner, owner));
    assert!(!may_resume(owner, other, HWND::default()));
    assert!(!may_resume(owner, owner, other));
}

impl Page {
    fn binding(&self) -> Option<Rc<Binding>> {
        self.binding.try_borrow().ok()?.clone()
    }

    fn live(&self) -> Option<Rc<Binding>> {
        let binding = self.binding()?;
        let generation = self.generation.get();
        let mut visible = windows_core::BOOL::default();
        if !self.shown.get()
            || !self.presented.get()
            || unsafe {
                IsIconic(self.hwnd).as_bool() || binding.controller.IsVisible(&mut visible).is_err()
            }
            || !visible.as_bool()
            || self.generation.get() != generation
        {
            return None;
        }
        Some(binding)
    }

    fn bind(
        self: &Rc<Self>,
        environment: &ICoreWebView2Environment,
        controller: &ICoreWebView2Controller,
    ) -> Result<()> {
        let visual = controller
            .cast::<ICoreWebView2CompositionController>()
            .context("composition controller")?;
        let environment = environment
            .cast::<ICoreWebView2Environment3>()
            .context("environment")?;
        let base = controller.clone();
        let controller = controller
            .cast::<ICoreWebView2Controller3>()
            .context("controller")?;
        let target = Target::new(self.portal.platform_surface()?.platform_handle()?)
            .context("composition target")?;
        let provider = unsafe {
            let mut parent = HWND::default();
            controller.ParentWindow(&mut parent)?;
            if parent != self.hwnd {
                controller.SetIsVisible(false)?;
                controller.SetParentWindow(self.hwnd)?;
                controller.ParentWindow(&mut parent)?;
                ensure!(parent == self.hwnd, "wrong controller parent");
            }
            controller.SetShouldDetectMonitorScaleChanges(false)?;
            controller.SetBoundsMode(COREWEBVIEW2_BOUNDS_MODE_USE_RAW_PIXELS)?;
            visual
                .cast::<ICoreWebView2CompositionController2>()
                .context("automation controller")?
                .AutomationProvider()
                .context("automation provider")?
                .cast()
                .context("automation element")?
        };
        let mut binding = Binding {
            #[cfg(all(debug_assertions, feature = "check-app"))]
            paint: Cell::default(),
            base,
            controller,
            pending_geometry: Cell::default(),
            pending_target: Cell::default(),
            pending_position: Cell::default(),
            environment,
            visual,
            provider,
            accessibility: accessibility::Bridge::new(self.hwnd).context("accessibility")?,
            target: RefCell::new(target),
            cursor: None,
            focus: None,
            entered: None,
            exited: None,
        };
        let weak = Rc::downgrade(self);
        let cursor_changed = CursorChangedEventHandler::create(Box::new(move |_, _| {
            if let Some(page) = weak.upgrade()
                && page.hover.get()
            {
                page.cursor();
            }
            Ok(())
        }));
        let weak = Rc::downgrade(self);
        let move_focus = MoveFocusRequestedEventHandler::create(Box::new(move |_, args| {
            if let (Some(page), Some(args)) = (weak.upgrade(), args)
                && page.presented.get()
            {
                unsafe {
                    let mut reason = COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC;
                    args.Reason(&mut reason)?;
                    args.SetHandled(true)?;
                    page.sync_focus(Some(reason));
                }
            }
            Ok(())
        }));
        let weak = Rc::downgrade(self);
        let entered = FocusChangedEventHandler::create(Box::new(move |_, _| {
            if let Some(page) = weak.upgrade()
                && page.presented.get()
            {
                page.keyboard.set(true);
                page.sync_focus(None);
            }
            Ok(())
        }));
        let weak = Rc::downgrade(self);
        let exited = FocusChangedEventHandler::create(Box::new(move |_, _| {
            if let Some(page) = weak.upgrade() {
                page.keyboard.set(false);
                page.pdf_press.clear();
                // Reparenting can complete the old focus loss after the new
                // window asked for the keyboard, without a WM_SETFOCUS.
                if unsafe { GetForegroundWindow() == page.hwnd && GetFocus().0.is_null() } {
                    page.resume();
                }
            }
            Ok(())
        }));
        unsafe {
            let mut token = 0;
            binding
                .visual
                .add_CursorChanged(&cursor_changed, &mut token)?;
            binding.cursor = Some(token);
            binding
                .controller
                .add_MoveFocusRequested(&move_focus, &mut token)?;
            binding.focus = Some(token);
            binding.controller.add_GotFocus(&entered, &mut token)?;
            binding.entered = Some(token);
            binding.controller.add_LostFocus(&exited, &mut token)?;
            binding.exited = Some(token);
        }
        let binding = Rc::new(binding);
        if self.defer(&binding) {
            binding.pending_target.set(true);
        } else {
            let target = binding.target.try_borrow()?;
            #[cfg(all(debug_assertions, feature = "measure", feature = "check-app"))]
            binding.trace("AttachTarget");
            unsafe {
                binding.visual.SetRootVisualTarget(&target.child)?;
                target.device.Commit()?;
            }
        }
        self.binding.replace(Some(binding));
        if let Some((placement, dpi)) = self.geometry.get() {
            self.configure(placement, dpi, None)?;
            if let Some(binding) = self.binding() {
                unsafe { binding.target.try_borrow()?.device.Commit()? };
            }
        }
        Ok(())
    }

    // WebView2 owns keyboard composition. Mirror native focus after the
    // callback returns so GPUI never borrows a window recursively.
    fn sync_focus(self: &Rc<Self>, exit: Option<COREWEBVIEW2_MOVE_FOCUS_REASON>) {
        let weak = Rc::downgrade(self);
        self.focus_update
            .replace(Some(self.window.spawn(async move |cx| {
                let Some(page) = weak.upgrade() else { return };
                if page.live().is_none() || !page.keyboard.get() || FindFocus::held(page.hwnd) {
                    return;
                }
                let foreground = unsafe { GetForegroundWindow() };
                if exit.is_none() {
                    if !may_mirror_entry(page.hwnd, foreground, unsafe { GetFocus() }) {
                        return;
                    }
                } else if foreground != page.hwnd {
                    return;
                }
                let returned = page
                    .returning
                    .take()
                    .is_some_and(|until| Instant::now() < until);
                let _ = cx.update(|window, cx| {
                    if exit.is_none() {
                        if returned && !page.focus.is_focused(window) {
                            unsafe {
                                let _ = SetFocus(Some(page.hwnd));
                            }
                            return;
                        }
                        if let Some(binding) = page.live() {
                            binding.accessibility.focused();
                        }
                    }
                    page.focus.focus(window, cx);
                    if let Some(reason) = exit {
                        unsafe {
                            let _ = SetFocus(Some(page.hwnd));
                        }
                        if reason == COREWEBVIEW2_MOVE_FOCUS_REASON_PREVIOUS {
                            window.focus_prev(cx);
                        } else {
                            window.focus_next(cx);
                        }
                        pointer::enter_focused(page.hwnd, window, reason);
                    }
                });
            })));
    }

    /// Gives the page the keyboard because the person asked for it.
    fn enter(
        self: &Rc<Self>,
        binding: &Binding,
        reason: COREWEBVIEW2_MOVE_FOCUS_REASON,
    ) -> windows_core::Result<()> {
        // A real press or keyboard traversal wins even before the next draw
        // reports the editor's blur.
        let held = FindFocus::held(self.hwnd);
        FindFocus::release(self.hwnd);
        self.returning.set(None);
        unsafe { binding.controller.MoveFocus(reason)? };
        // A search already had the page report its keyboard, which was not
        // followed while Find held it. The page does not report it again.
        if held && self.keyboard.get() {
            self.sync_focus(None);
        }
        Ok(())
    }

    /// A page can be given the keyboard before it is on screen, and loses it
    /// when a commit hides it or the person turns to another program. It takes
    /// it once it is there, if the window and GPUI both still designate this
    /// exact page.
    fn resume(&self) {
        if !self.showing() {
            return;
        }
        let Some(binding) = self.binding() else {
            return;
        };
        let binding = Rc::downgrade(&binding);
        let focus = self.focus.clone();
        let hwnd = self.hwnd;
        self.focus_update
            .replace(Some(self.window.spawn(async move |cx| {
                let _ = cx.update(|window, _| {
                    if window.is_visible()
                        && focus.is_focused(window)
                        && unsafe { may_resume(hwnd, GetForegroundWindow(), GetFocus()) }
                        && let Some(binding) = binding.upgrade()
                    {
                        unsafe {
                            let _ = binding
                                .controller
                                .MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
                        }
                    }
                });
            })));
    }

    fn defer(self: &Rc<Self>, binding: &Rc<Binding>) -> bool {
        let page = Rc::downgrade(self);
        let owner = Rc::downgrade(binding);
        zephium_engine::defer_controller_placement(&binding.base, move || {
            let Some((page, binding)) = page.upgrade().zip(owner.upgrade()) else {
                return true;
            };
            if !page.binding().is_some_and(|b| Rc::ptr_eq(&b, &binding)) {
                return true;
            }
            page.flush(&binding).is_ok()
        })
    }

    fn flush(&self, binding: &Binding) -> Result<()> {
        if binding.pending_target.get() {
            let (child, device) = {
                let target = binding.target.try_borrow()?;
                (target.child.clone(), target.device.clone())
            };
            unsafe {
                #[cfg(all(debug_assertions, feature = "measure", feature = "check-app"))]
                binding.trace("AttachTarget");
                binding.visual.SetRootVisualTarget(&child)?;
                device.Commit()?;
            }
            if binding.target.try_borrow()?.child == child {
                binding.pending_target.set(false);
            }
        }
        if let Some((p, dpi)) = binding.pending_geometry.get() {
            // The preceding requested geometry may never have reached the controller.
            self.configure_now(binding, p, dpi, None)?;
            if binding.pending_geometry.get() == Some((p, dpi)) {
                binding.pending_geometry.take();
            }
        }
        if binding.pending_position.take() {
            #[cfg(all(debug_assertions, feature = "measure", feature = "check-app"))]
            binding.trace("ParentPosition");
            if let Err(error) = unsafe { binding.controller.NotifyParentWindowPositionChanged() } {
                binding.pending_position.set(true);
                return Err(error.into());
            }
        }
        Ok(())
    }

    fn configure(
        self: &Rc<Self>,
        p: Placement,
        dpi: f64,
        old: Option<(Placement, f64)>,
    ) -> Result<()> {
        if let Some(binding) = self.binding() {
            if self.defer(&binding) {
                binding.pending_geometry.set(Some((p, dpi)));
            } else {
                self.configure_now(&binding, p, dpi, old)?;
            }
        }
        Ok(())
    }

    fn configure_now(
        &self,
        binding: &Binding,
        p: Placement,
        dpi: f64,
        old: Option<(Placement, f64)>,
    ) -> Result<()> {
        let bounds = |p: Placement, dpi: f64| {
            let viewport = p.native_frame();
            let left = (p.bounds.x * dpi).round() as i32;
            let top = (p.bounds.y * dpi).round() as i32;
            // Bounds also anchors browser-owned IME candidates and popups.
            RECT {
                left,
                top,
                right: left + (viewport.width * dpi).ceil() as i32,
                bottom: top + (viewport.height * dpi).ceil() as i32,
            }
        };
        let rect = bounds(p, dpi);
        {
            let mut target = binding.target.try_borrow_mut()?;
            target.place(p, dpi, old)?;
            if self.shown.get() && self.presented.get() {
                target.decorate(self.hwnd, p, dpi);
            }
        }
        unsafe {
            if old.is_none_or(|(q, scale)| scale * q.scale != dpi * p.scale) {
                #[cfg(all(debug_assertions, feature = "measure", feature = "check-app"))]
                binding.trace("RasterizationScale");
                binding.controller.SetRasterizationScale(dpi * p.scale)?;
                #[cfg(all(debug_assertions, feature = "check-app", feature = "measure"))]
                SCALES.set(SCALES.get() + 1);
            }
            if old.is_none_or(|(q, scale)| bounds(q, scale) != rect) {
                #[cfg(all(debug_assertions, feature = "measure", feature = "check-app"))]
                binding.trace("Bounds");
                binding.controller.SetBounds(rect)?;
                #[cfg(all(debug_assertions, feature = "measure", feature = "check-app"))]
                binding.trace("ParentPosition");
                binding.controller.NotifyParentWindowPositionChanged()?;
                #[cfg(all(debug_assertions, feature = "check-app", feature = "measure"))]
                {
                    BOUNDS.set(BOUNDS.get() + 1);
                    if !self.showing() {
                        HIDDEN_BOUNDS.set(HIDDEN_BOUNDS.get() + 1);
                    }
                }
            }
        }
        if old.is_none_or(|(q, scale)| q.visible() != p.visible() || scale != dpi) {
            binding.accessibility.place(p.visible(), dpi)?;
        }
        Ok(())
    }

    fn showing(&self) -> bool {
        self.shown.get() && self.presented.get() && self.binding().is_some()
    }

    fn visibility(&self, resume: bool) -> Result<()> {
        let visible = self.shown.get() && self.presented.get();
        if !visible {
            self.pdf_press.clear();
            self.press.abandon();
            self.generation.set(self.generation.get().wrapping_add(1));
            self.focus_update.take();
            if self.keyboard.replace(false) && unsafe { GetForegroundWindow() } == self.hwnd {
                unsafe {
                    let _ = SetFocus(Some(self.hwnd));
                }
            }
            self.hover.set(false);
            self.contacts.borrow_mut().clear();
            if self.buttons.replace(0) != 0 {
                use windows::Win32::UI::Input::KeyboardAndMouse::{GetCapture, ReleaseCapture};
                unsafe {
                    if GetCapture() == self.hwnd {
                        let _ = ReleaseCapture();
                    }
                }
            }
        }
        self.portal.platform_surface()?.set_visible(visible)?;
        if let Some(binding) = self.binding() {
            if let Ok(mut target) = binding.target.try_borrow_mut() {
                if !visible {
                    let _ = target.release_card();
                } else if let Some((p, dpi)) = self.geometry.get() {
                    target.decorate(self.hwnd, p, dpi);
                }
            }
            binding.accessibility.show(visible);
        }
        // Give the designated page its turn to take focus before the next
        // frame reveals it. A hide cancels the queued handoff above.
        if visible && resume {
            self.resume();
        }
        self.window
            .spawn(async |cx| {
                let _ = cx.update(|window, _| window.refresh());
            })
            .detach();
        Ok(())
    }

    fn detach(&self) {
        self.presented.set(false);
        // Another page drawn here later was never pressed.
        self.press.clear();
        let _ = self.visibility(false);
        drop(self.binding.take());
    }

    fn local(&self, point: POINT) -> Option<POINT> {
        let (p, dpi) = self.geometry.get()?;
        Some(POINT {
            x: ((point.x as f64 - p.bounds.x * dpi) / p.stretch()).round() as i32,
            y: ((point.y as f64 - p.bounds.y * dpi) / p.stretch()).round() as i32,
        })
    }

    fn client(&self, mut point: POINT) -> Option<POINT> {
        unsafe { ScreenToClient(self.hwnd, &mut point) }
            .as_bool()
            .then_some(point)
    }

    fn hit(&self, point: POINT) -> bool {
        let Some((p, dpi)) = self.geometry.get() else {
            return false;
        };
        material::hit(self.hwnd, point).is_none()
            && p.contains(
                point.x as f64 / dpi,
                point.y as f64 / dpi,
                &self.overlays.borrow(),
            )
    }
}

// Only the visual is optional. A refused stage or an existing destination
// must never redirect a controller to a different window.
fn page_visual<T>(surface: Result<T>, attach: impl FnOnce(&T) -> bool) -> Result<Option<T>> {
    let Ok(surface) = surface else {
        eprintln!("page-surface: using child window step=composition");
        return Ok(None);
    };
    ensure!(attach(&surface), "visual registration refused");
    Ok(Some(surface))
}

#[test]
fn refused_surface_uses_child_but_refused_registration_stays_closed() {
    let missing = page_visual::<()>(Err(anyhow::anyhow!("no device")), |_| panic!());
    assert!(matches!(missing, Ok(None)));
    assert!(page_visual(Ok(()), |_| false).is_err());
    assert!(matches!(page_visual(Ok(7), |n| *n == 7), Ok(Some(7))));
}

impl Host {
    pub fn new(
        engine: &WebviewEngine,
        stage: WindowId,
        item: ItemId,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Self> {
        let RawWindowHandle::Win32(handle) = window.window_handle()?.as_raw() else {
            bail!("Win32 window required")
        };
        ensure!(
            engine.attach_window(stage, RawWindowHandle::Win32(handle)),
            "stage registration refused"
        );
        let hwnd = HWND(handle.hwnd.get() as _);
        let focus = cx.focus_handle().tab_stop(true);
        let page = if std::env::var_os("ZEPHIUM_PAGE_HOST").as_deref()
            == Some(std::ffi::OsStr::new("child"))
        {
            None
        } else {
            page_visual(Self::make_page(hwnd, item, &focus, window, cx), |page| {
                engine.attach_visual(item, page.clone())
            })?
        };
        Ok(Self { hwnd, focus, page })
    }

    fn make_page(
        hwnd: HWND,
        item: ItemId,
        focus: &FocusHandle,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Rc<Page>> {
        let composition = window.enable_window_composition()?;
        let portal = composition.create_native_surface()?;
        if let Err(error) = portal
            .platform_surface()
            .and_then(|surface| surface.set_visible(false))
        {
            let _ = composition.remove_surface(portal.id());
            return Err(error);
        }
        let page = Rc::new(Page {
            item,
            hwnd,
            portal,
            window: window.to_async(cx),
            focus: focus.clone(),
            focus_update: RefCell::default(),
            presented: Cell::new(false),
            pdf: Default::default(),
            pdf_press: Default::default(),
            press: Default::default(),
            _keys: pdf::queue(),
            keyboard: Cell::new(false),
            returning: Cell::new(None),
            generation: Cell::new(0),
            binding: RefCell::new(None),
            geometry: Cell::new(None),
            shown: Cell::new(false),
            buttons: Cell::new(0),
            hover: Cell::new(false),
            #[cfg(feature = "measure-overlay")]
            moves_sent: Cell::new(0),
            contacts: RefCell::new(Vec::new()),
            overlays: RefCell::default(),
        });
        let weak = Rc::downgrade(&page);
        composition.on_input(page.portal.id(), move |event| input::mouse(&weak, event))?;
        let weak = Rc::downgrade(&page);
        page.portal
            .platform_surface()?
            .set_compositor_recreated_callback(Rc::new(move |handle| {
                if let Some(page) = weak.upgrade()
                    && let Some(binding) = page.binding()
                {
                    let mut target = Target::new(handle)?;
                    if let Some((p, dpi)) = page.geometry.get() {
                        target.place(p, dpi, None)?;
                        if page.showing() {
                            target.decorate(page.hwnd, p, dpi);
                        }
                    }
                    if page.defer(&binding) {
                        *binding.target.try_borrow_mut()? = target;
                        binding.pending_target.set(true);
                        binding.pending_position.set(true);
                        return Ok(());
                    }
                    unsafe {
                        #[cfg(all(debug_assertions, feature = "measure", feature = "check-app"))]
                        binding.trace("AttachTarget");
                        binding.visual.SetRootVisualTarget(&target.child)?;
                        target.device.Commit()?;
                        #[cfg(all(debug_assertions, feature = "measure", feature = "check-app"))]
                        binding.trace("ParentPosition");
                        binding.controller.NotifyParentWindowPositionChanged()?;
                    }
                    *binding.target.try_borrow_mut()? = target;
                }
                Ok(())
            }))?;
        pointer::register(&page)?;
        Ok(page)
    }

    pub fn place(&self, p: Placement, _: Rect, window: &mut Window) -> Result<()> {
        let Some(page) = &self.page else {
            return Ok(());
        };
        let dpi = window.scale_factor();
        if page.geometry.get() == Some((p, dpi as f64)) {
            return Ok(());
        }
        if let Some(c) = p.visible()
            && page
                .geometry
                .get()
                .is_none_or(|(q, scale)| q.visible() != Some(c) || scale != dpi as f64)
        {
            let bounds = Bounds::new(
                point(px(c.x as f32), px(c.y as f32)),
                size(px(c.width as f32), px(c.height as f32)),
            );
            page.portal
                .platform_surface()?
                .set_bounds(bounds.to_device_pixels(dpi))?;
        }
        let geometry = (p, dpi as f64);
        page.configure(p, dpi as f64, page.geometry.get())?;
        let reorder = page
            .geometry
            .get()
            .is_none_or(|(last, _)| last.order != p.order);
        page.geometry.set(Some(geometry));
        if reorder {
            pointer::order(window, self.hwnd)?;
        }
        Ok(())
    }

    pub fn visible(&self, shown: bool) -> Result<()> {
        if let Some(page) = &self.page
            && page.shown.replace(shown) != shown
        {
            page.visibility(shown)?;
        }
        Ok(())
    }

    pub fn overlays(&self, regions: &[Rect]) {
        if let Some(page) = &self.page {
            let mut list = page.overlays.borrow_mut();
            list.clear();
            list.extend_from_slice(regions);
        }
    }

    pub fn showing(&self) -> bool {
        self.page.as_ref().is_none_or(|page| page.showing())
    }

    pub fn composed(&self) -> bool {
        self.page.is_some()
    }

    pub fn region(&self, p: Placement) -> Result<Rect> {
        if self.composed() {
            Ok(p.native_frame())
        } else {
            Ok(p.bounds)
        }
    }
    pub fn element(&self) -> Div {
        let element = div().size_full().track_focus(&self.focus);
        let Some(page) = self.page.clone() else {
            return element;
        };
        let shown = page.clone();
        // The page shows through, and takes the pointer, only where it is
        // the topmost element: later GPUI content covers it as on macOS.
        element.child(
            gpui::canvas(
                move |bounds, window, _| {
                    shown
                        .showing()
                        .then(|| window.insert_hitbox(bounds, gpui::HitboxBehavior::BlockMouse))
                },
                move |_, hitbox, window, _| {
                    if let Some(hitbox) = hitbox {
                        window.paint_composition_cutout(&page.portal, &hitbox);
                        input::observe_entry(window, hitbox, page.hover.get());
                    }
                },
            )
            .absolute()
            .size_full(),
        )
    }
    pub fn has_keyboard(&self, window: &Window, _: &App) -> bool {
        self.focus.is_focused(window)
    }
    pub fn focus(&self, w: &mut Window, cx: &mut App, tab: Option<bool>) {
        let reason = match tab {
            Some(true) => COREWEBVIEW2_MOVE_FOCUS_REASON_PREVIOUS,
            Some(false) => COREWEBVIEW2_MOVE_FOCUS_REASON_NEXT,
            None => COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC,
        };
        // Let the address finish editing even while the document is concealed.
        self.focus.focus(w, cx);
        let Some(page) = &self.page else { return };
        if unsafe { GetForegroundWindow() } != self.hwnd {
            return;
        }
        if let Some(binding) = page.live() {
            let _ = page.enter(&binding, reason);
        } else {
            // Until this page is there, no other page keeps the keyboard.
            self.blur(w);
        }
    }
    pub fn blur(&self, _: &mut Window) {
        if let Some(page) = &self.page {
            page.focus_update.take();
        }
        unsafe {
            // SetFocus would also activate this window. A background page
            // leaving its old window must not undo the switch to its new one.
            if GetForegroundWindow() == self.hwnd {
                let _ = SetFocus(Some(self.hwnd));
            }
        }
    }
    // AcceleratorKeyPressed uses the engine's shared shortcut table for
    // both visual and child controllers.
    pub fn reserve<A: gpui::Action>(&self) {}
}

#[cfg(feature = "measure-overlay")]
pub struct OverlayState {
    pub hwnd: isize,
    pub live: bool,
    pub masked: bool,
    pub mask_activity: [u64; 2],
    pub generation: u64,
    pub keyboard: &'static str,
    pub bounds: Rect,
    pub dpi: f64,
}

#[cfg(feature = "measure-overlay")]
impl Surface {
    /// Read either side of one synchronous dispatch without calling COM.
    pub fn overlay_moves(&self) -> Option<u64> {
        self.native.page.as_ref().map(|p| p.moves_sent.get())
    }

    /// Sample the actual controller, including visibility changes between draws.
    pub fn overlay_state(&self) -> Option<OverlayState> {
        let page = self.native.page.as_ref()?;
        let (placement, dpi) = page.geometry.get()?;
        let live = page.live().is_some();
        let hwnd = page.hwnd;
        // GetFocus is local to the window's UI thread. A different child
        // is not evidence that this particular controller took the keyboard.
        let keyboard = unsafe {
            let focus = GetFocus();
            if GetForegroundWindow() != hwnd {
                "background"
            } else if focus == hwnd {
                "gpui"
            } else if page.keyboard.get() && IsChild(hwnd, focus).as_bool() {
                "page"
            } else {
                "unknown"
            }
        };
        let binding = page.binding()?;
        let target = binding.target.try_borrow().ok()?;
        Some(OverlayState {
            hwnd: hwnd.0 as isize,
            live,
            masked: target.masked(),
            mask_activity: target.mask_activity(),
            generation: page.generation.get(),
            keyboard,
            bounds: placement.bounds,
            dpi,
        })
    }
}

impl zephium_engine::WebView2CompositionHost for Page {
    fn attach(
        self: Rc<Self>,
        env: &ICoreWebView2Environment,
        controller: &ICoreWebView2Controller,
    ) -> windows_core::Result<Box<dyn FnOnce()>> {
        if self.binding().is_some() {
            return Err(windows::Win32::Foundation::E_UNEXPECTED.into());
        }
        if let Err(error) = self.bind(env, controller) {
            eprintln!("page-surface: cannot bind the page: {error:#}");
            self.detach();
            return Err(windows::Win32::Foundation::E_FAIL.into());
        }
        let weak = Rc::downgrade(&self);
        Ok(Box::new(move || {
            if let Some(page) = weak.upgrade() {
                page.detach();
            }
        }))
    }

    fn set_presented(&self, visible: bool) -> windows_core::Result<()> {
        let was_visible = self.presented.replace(visible);
        if visible && !was_visible {
            self.returning.set(Some(Instant::now() + RETURNING));
        }
        self.visibility(visible && !was_visible)
            .map_err(|_| windows::Win32::Foundation::E_FAIL)?;
        Ok(())
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        if let Some(page) = &self.page {
            page.detach();
        }
    }
}

impl Drop for Page {
    fn drop(&mut self) {
        // The composition tree owns the attachment independently of this
        // page. Let the hide frame move any open menus to the base before
        // removing the last portal (which switches GPUI to plain drawing).
        let id = self.portal.id();
        self.window
            .spawn(async move |cx| {
                let _ = cx.update(|window, _| {
                    // A minimized window stops getting frames. Whichever
                    // happens first, hiding or presenting, retires this id once.
                    let pending = Rc::new(Cell::new(Some(id)));
                    let remove = move |window: &mut Window| {
                        if let Some(id) = pending.take()
                            && let Err(error) = window
                                .enable_window_composition()
                                .and_then(|tree| tree.remove_surface(id))
                        {
                            eprintln!("page-surface: cannot remove portal: {error:#}");
                        }
                    };
                    if !window.is_visible() {
                        return remove(window);
                    }
                    let on_hide = remove.clone();
                    let visibility = window.observe_window_visibility(move |state, window, _| {
                        if !state.is_visible() {
                            on_hide(window);
                        }
                    });
                    window.on_next_frame(move |window, cx| {
                        drop(visibility);
                        window
                            .spawn(cx, async move |cx| {
                                let _ = cx.update(|window, _| remove(window));
                            })
                            .detach();
                    });
                });
            })
            .detach();
    }
}

pub fn configure_frame(window: &Window) -> Result<()> {
    use windows::Win32::{
        Foundation::{LPARAM, LRESULT, WPARAM},
        Graphics::Dwm::{DwmDefWindowProc, DwmExtendFrameIntoClientArea},
        UI::{
            Controls::MARGINS,
            Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        },
    };

    unsafe extern "system" fn caption(
        hwnd: HWND,
        msg: u32,
        w: WPARAM,
        l: LPARAM,
        _: usize,
        _: usize,
    ) -> LRESULT {
        unsafe {
            if msg == WM_NCDESTROY {
                let _ = RemoveWindowSubclass(hwnd, Some(caption), 1);
            }
            if msg == WM_GETOBJECT && l.0 as i32 == OBJID_TITLEBAR.0 {
                return DefWindowProcW(hwnd, msg, w, l);
            }
            let mut result = LRESULT::default();
            if DwmDefWindowProc(hwnd, msg, w, l, &mut result).as_bool() {
                return result;
            }
            DefSubclassProc(hwnd, msg, w, l)
        }
    }

    let RawWindowHandle::Win32(handle) = HasWindowHandle::window_handle(window)?.as_raw() else {
        bail!("Win32 window required")
    };
    let hwnd = HWND(handle.hwnd.get() as _);
    // GPUI extends the client area. Keep DWM's real caption controls,
    // including the maximize button's snap menu and non-client hit tests.
    unsafe {
        SetWindowSubclass(hwnd, Some(caption), 1, 0).ok()?;
        DwmExtendFrameIntoClientArea(
            hwnd,
            &MARGINS {
                cyTopHeight: 1,
                ..Default::default()
            },
        )?;
    }
    Ok(())
}

#[cfg(all(debug_assertions, feature = "check-app"))]
struct PaintAsk {
    core: ICoreWebView2,
    loading: i64,
    answer: Rc<Cell<Option<bool>>>,
}

#[cfg(all(debug_assertions, feature = "check-app"))]
impl PaintAsk {
    fn new(core: ICoreWebView2) -> Result<Self> {
        use webview2_com::{ContentLoadingEventHandler, ExecuteScriptCompletedHandler};
        let answer = Rc::new(Cell::new(None));
        // A new document invalidates even a reply already waiting to be used.
        let stale = answer.clone();
        let loading = ContentLoadingEventHandler::create(Box::new(move |_, _| {
            stale.set(Some(false));
            Ok(())
        }));
        let mut token = 0;
        unsafe { core.add_ContentLoading(&loading, &mut token)? };
        let ask = Self {
            core,
            loading: token,
            answer: answer.clone(),
        };
        let callback = ExecuteScriptCompletedHandler::create(Box::new(move |result, value| {
            if answer.get().is_none() {
                answer.set(Some(result.is_ok() && value == "true"));
            }
            Ok(())
        }));
        unsafe {
            ask.core.ExecuteScript(
                windows_core::w!(
                    "performance.getEntriesByName('first-contentful-paint').length > 0"
                ),
                &callback,
            )?;
        }
        Ok(ask)
    }
}

#[cfg(all(debug_assertions, feature = "check-app"))]
impl Drop for PaintAsk {
    fn drop(&mut self) {
        unsafe {
            let _ = self.core.remove_ContentLoading(self.loading);
        }
    }
}

#[cfg(all(debug_assertions, feature = "check-app"))]
pub struct Sent {
    page: Weak<Page>,
    binding: Weak<Binding>,
    paint: PaintAsk,
    x: f64,
    y: f64,
}

#[cfg(all(debug_assertions, feature = "check-app"))]
impl Sent {
    pub fn send(self) -> Result<()> {
        let page = self.page.upgrade().context("missing page")?;
        let binding = page.live().context("page not shown")?;
        ensure!(
            self.binding.ptr_eq(&Rc::downgrade(&binding)) && self.paint.answer.get() == Some(true),
            "page changed before press"
        );
        Page::click(&page, self.x, self.y, true)
    }
}

#[cfg(all(debug_assertions, feature = "check-app"))]
impl Host {
    pub(super) fn press(&self, x: f64, y: f64) -> Result<Option<Sent>> {
        let page = self.page.as_ref().context("missing page")?;
        let Some(binding) = page.live() else {
            return Ok(None);
        };
        if let Some(paint) = binding.paint.take() {
            match paint.answer.get() {
                Some(true) => {
                    return Ok(Some(Sent {
                        page: Rc::downgrade(page),
                        binding: Rc::downgrade(&binding),
                        paint,
                        x,
                        y,
                    }))
                }
                None => {
                    binding.paint.set(Some(paint));
                    return Ok(None);
                }
                Some(false) => {}
            }
        }
        let core = unsafe { binding.controller.CoreWebView2()? };
        binding.paint.set(Some(PaintAsk::new(core)?));
        Ok(None)
    }

    pub(super) fn native_keyboard(&self) -> bool {
        self.page
            .as_ref()
            .is_some_and(|page| page.showing() && page.keyboard.get())
            && unsafe {
                GetForegroundWindow() == self.hwnd && IsChild(self.hwnd, GetFocus()).as_bool()
            }
    }

    pub(super) fn letter(&self, letter: char) -> Result<()> {
        use windows::Win32::Foundation::{LPARAM, WPARAM};
        use windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;
        let page = self.page.as_ref().context("missing page")?;
        // Escape is struck as from a keyboard, wherever that is just now.
        let escape = letter == '\u{1b}';
        ensure!(letter.is_ascii_alphabetic() || escape);
        ensure!(page.showing(), "page not shown");
        ensure!(
            unsafe { GetForegroundWindow() } == self.hwnd,
            "window not in front"
        );
        ensure!(
            escape || page.keyboard.get(),
            "page has no native keyboard focus"
        );
        // Only the focused child of this check window, never global input.
        unsafe {
            let focus = GetFocus();
            ensure!(escape || IsChild(self.hwnd, focus).as_bool());
            if escape {
                let key = WPARAM(VK_ESCAPE.0.into());
                PostMessageW(Some(focus), WM_KEYDOWN, key, LPARAM(0x0001_0001))?;
                PostMessageW(Some(focus), WM_KEYUP, key, LPARAM(0xc001_0001_u32 as isize))?;
            } else {
                PostMessageW(Some(focus), WM_CHAR, WPARAM(letter as usize), LPARAM(1))?;
            }
        }
        Ok(())
    }

    pub(super) fn click(&self, x: f64, y: f64) -> Result<()> {
        let page = self.page.as_ref().context("missing page")?;
        Page::click(page, x, y, true)
    }
}

#[cfg(feature = "measure")]
impl Host {
    pub(super) fn measure_click(&self, x: f64, y: f64) -> Result<()> {
        let page = self.page.as_ref().context("missing page")?;
        Page::click(page, x, y, false)
    }
}

/// A press on a page and its release, ready to be sent.
pub struct Tap {
    page: Rc<Page>,
    x: f64,
    y: f64,
}

impl Tap {
    pub fn send(self) {
        let _ = Page::click(&self.page, self.x, self.y, true);
    }
}

impl Host {
    /// `x` and `y` are from the top left of the page as it is drawn. A page in
    /// a window of its own takes only the pointer the system gives it.
    pub(super) fn tap(&self, x: f64, y: f64, _: Placement) -> Option<Tap> {
        let page = self.page.clone()?;
        Some(Tap { page, x, y })
    }
}

impl Page {
    fn click(page: &Rc<Self>, x: f64, y: f64, focus: bool) -> Result<()> {
        use gpui::{MouseButton, MouseDownEvent, MouseUpEvent, PlatformInput};
        let (p, _) = page.geometry.get().context("missing placement")?;
        let position = point(px((p.bounds.x + x) as f32), px((p.bounds.y + y) as f32));
        for event in [
            PlatformInput::MouseDown(MouseDownEvent {
                position,
                button: MouseButton::Left,
                modifiers: Default::default(),
                click_count: 1,
                first_mouse: false,
            }),
            PlatformInput::MouseUp(MouseUpEvent {
                position,
                button: MouseButton::Left,
                modifiers: Default::default(),
                click_count: 1,
            }),
        ] {
            ensure!(page.route(&event, focus, None, None)?);
        }
        Ok(())
    }
}
