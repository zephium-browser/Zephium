//! A native picture needs a visible controller until its reply.
use super::{schedule_browser_timeout, ContentPolicyTimeout};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::{Rc, Weak};
use std::time::Duration;
use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Controller as Controller;
use windows_core::Interface;
use wry::WebViewExtWindows;

// A normal reply took 135 ms. Allow several frames on a busy machine.
const GRACE: Duration = Duration::from_millis(500);
// Shows of 2–5 ms preceded refusals. Allow several frames and a timer tick.
const WAKE: Duration = Duration::from_millis(64);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Hidden,
    Shown,
    Waking,
    Capturing,
    Waiting,
    Paused,
    Recovering,
    Unanswered,
    Closed,
}

impl State {
    fn busy(self) -> bool {
        !matches!(self, Self::Shown | Self::Hidden | Self::Closed)
    }

    fn hold_writes(self, suspended: bool) -> bool {
        suspended && self == Self::Hidden
    }

    fn defer_hide(self) -> bool {
        matches!(self, Self::Waiting | Self::Recovering | Self::Waking)
    }

    fn hide(self, concealed: bool) -> Self {
        match self {
            Self::Waking if !concealed => Self::Hidden,
            state if !concealed && state.busy() => Self::Unanswered,
            Self::Shown => Self::Hidden,
            Self::Capturing => Self::Waiting,
            other => other,
        }
    }

    fn show(self) -> Self {
        match self {
            Self::Closed => Self::Closed,
            Self::Waking => Self::Shown,
            state if state.busy() => Self::Capturing,
            _ => Self::Shown,
        }
    }

    #[cfg(any(test, feature = "agentic-browser"))]
    fn begin(self) -> Option<Self> {
        (self == Self::Shown).then_some(Self::Capturing)
    }

    #[cfg(any(test, feature = "agentic-browser"))]
    fn wait_for_picture(self, late: bool) -> bool {
        self == Self::Capturing || (self == Self::Shown && late)
    }

    #[cfg(any(test, feature = "agentic-browser"))]
    fn answer(self) -> Self {
        match self {
            Self::Capturing => Self::Shown,
            state if state.busy() => Self::Hidden,
            other => other,
        }
    }

    fn close(self) -> Self {
        Self::Closed
    }

    #[cfg(any(test, feature = "agentic-browser"))]
    fn wake_left(self, elapsed: Duration) -> Option<Duration> {
        matches!(self, Self::Waiting | Self::Recovering)
            .then(|| WAKE.saturating_sub(elapsed))
            .filter(|left| !left.is_zero())
    }

    fn elapsed(self) -> Self {
        match self {
            Self::Waking => Self::Hidden,
            Self::Waiting => Self::Paused,
            Self::Paused => Self::Recovering,
            Self::Recovering => Self::Unanswered,
            other => other,
        }
    }
}

thread_local! {
    // The stage and the navigation guard both borrow the same controller.
    static VIEWS: RefCell<HashMap<usize, Weak<Preview>>> = RefCell::default();
}

type Write = Box<dyn FnOnce(&Controller)>;

#[derive(Default)]
struct Pending {
    placement: RefCell<Option<Box<dyn Fn() -> bool>>>,
    zoom: RefCell<Option<Write>>,
    tracks: RefCell<Option<Write>>,
    preparing: Cell<bool>,
}

impl Pending {
    fn place(&self, apply: impl Fn() -> bool + 'static) {
        self.placement.replace(Some(Box::new(apply)));
    }

    fn apply_placement(&self, current: impl Fn() -> bool) -> bool {
        let Some(apply) = self.placement.take() else {
            return true;
        };
        let applied = apply();
        if !current() {
            return false;
        }
        // A newer request made inside a native call wins, even on failure.
        if !applied {
            self.placement.borrow_mut().get_or_insert(apply);
        }
        self.placement.borrow().is_none()
    }
}

#[cfg(feature = "agentic-browser")]
struct NextPicture {
    screen: bool,
    deadline: ContentPolicyTimeout,
    start: Box<dyn FnOnce()>,
}

pub(crate) struct Preview {
    asleep: Cell<bool>,
    pending: Pending,
    on_show: Cell<Option<Box<dyn FnOnce()>>>,
    pub(crate) pip: Cell<Option<Box<dyn FnOnce()>>>,
    controller: Controller,
    state: Cell<State>,
    timer: Cell<Option<ContentPolicyTimeout>>,
    #[cfg(feature = "agentic-browser")]
    picture_wake: Cell<Option<std::time::Instant>>,
    #[cfg(feature = "agentic-browser")]
    picture_deadline: Cell<Option<ContentPolicyTimeout>>,
    #[cfg(feature = "agentic-browser")]
    late_picture: RefCell<Weak<Cell<bool>>>,
    #[cfg(feature = "agentic-browser")]
    next_picture: RefCell<Option<NextPicture>>,
    drained: Cell<Option<Box<dyn FnOnce()>>>,
    #[cfg(all(debug_assertions, feature = "measure", feature = "check-app"))]
    pub(crate) trace: super::day_trace::Trace,
}

pub(super) fn find(controller: &Controller) -> Option<Rc<Preview>> {
    VIEWS.with_borrow(|views| views.get(&(controller.as_raw() as usize))?.upgrade())
}

#[cfg(all(debug_assertions, feature = "measure", feature = "check-app"))]
pub fn measure_controller_write(controller: &Controller, name: &'static str) {
    if let Some(view) = find(controller) {
        view.trace.write(name);
    }
}

/// Keep the latest surface update until this controller is about to show.
pub fn defer_controller_placement(
    controller: &Controller,
    apply: impl Fn() -> bool + 'static,
) -> bool {
    let Some(view) = find(controller).filter(|v| v.sleeping()) else {
        return false;
    };
    view.pending.place(apply);
    true
}

pub(super) fn prepare_show(controller: &Controller) -> bool {
    find(controller).is_none_or(|view| view.prepare())
}

pub(super) fn shown(controller: &Controller) {
    if let Some(view) = find(controller)
        && view.state.get() == State::Shown
    {
        view.awake();
    }
}

impl Preview {
    pub(crate) fn attach(view: &wry::WebView) -> Rc<Self> {
        Self::bind(view.controller(), State::Hidden)
    }

    fn bind(controller: Controller, state: State) -> Rc<Self> {
        let preview = Rc::new(Self {
            controller,
            asleep: Cell::default(),
            pending: Pending::default(),
            on_show: Cell::default(),
            pip: Cell::default(),
            state: Cell::new(state),
            timer: Cell::default(),
            #[cfg(feature = "agentic-browser")]
            picture_wake: Cell::default(),
            #[cfg(feature = "agentic-browser")]
            picture_deadline: Cell::default(),
            #[cfg(feature = "agentic-browser")]
            late_picture: RefCell::default(),
            #[cfg(feature = "agentic-browser")]
            next_picture: RefCell::default(),
            drained: Cell::default(),
            #[cfg(all(debug_assertions, feature = "measure", feature = "check-app"))]
            trace: Default::default(),
        });
        VIEWS.with_borrow_mut(|views| {
            views.insert(
                preview.controller.as_raw() as usize,
                Rc::downgrade(&preview),
            );
        });
        preview
    }

    #[cfg(test)]
    pub(crate) fn fixture(controller: &Controller) -> Rc<Self> {
        find(controller).unwrap_or_else(|| Self::bind(controller.clone(), State::Shown))
    }

    pub(crate) fn suspended(&self, refresh: impl FnOnce() + 'static) {
        if self.state.get() == State::Hidden {
            self.asleep.set(true);
            self.on_show.set(Some(Box::new(refresh)));
        }
    }

    pub(crate) fn sleeping(&self) -> bool {
        self.state.get().hold_writes(self.asleep.get())
    }

    pub(crate) fn defer_zoom(&self, write: impl FnOnce(&Controller) + 'static) {
        self.pending.zoom.replace(Some(Box::new(write)));
    }

    pub(crate) fn defer_tracks(&self, write: impl FnOnce(&Controller) + 'static) {
        self.pending.tracks.replace(Some(Box::new(write)));
    }

    fn prepare(&self) -> bool {
        if !self.sleeping() {
            return self.state.get() != State::Closed;
        }
        let pending = &self.pending;
        if pending.preparing.replace(true) {
            return false;
        }
        let ready = self.apply_pending();
        pending.preparing.set(false);
        ready
    }

    fn apply_pending(&self) -> bool {
        let pending = &self.pending;
        if !pending.apply_placement(|| self.sleeping()) {
            return false;
        }
        for slot in [&pending.zoom, &pending.tracks] {
            if !self.sleeping() {
                return false;
            }
            if let Some(write) = slot.take() {
                write(&self.controller);
            }
        }
        // A native call can pump a newer placement.
        self.sleeping()
            && pending.placement.borrow().is_none()
            && pending.zoom.borrow().is_none()
            && pending.tracks.borrow().is_none()
    }

    fn awake(&self) {
        self.asleep.set(false);
        if let Some(refresh) = self.on_show.take() {
            refresh();
        }
        if let Some(update) = self.pip.take() {
            update();
        }
    }

    /// Only the controller wakes. The stage keeps its visual and input hidden.
    pub(crate) fn wake(
        self: &Rc<Self>,
        allowed: impl Fn() -> bool,
        done: impl FnOnce(bool) + 'static,
    ) -> bool {
        if super::controller_visible(&self.controller) != Some(false)
            || !allowed()
            || self.state.get() != State::Hidden
            || self.sleeping()
                && (!self.prepare() || !allowed() || self.state.get() != State::Hidden)
        {
            return false;
        }
        let Some(timer) = self.wake_timer(WAKE, done) else {
            return false;
        };
        self.timer.set(Some(timer));
        self.state.set(State::Waking);
        if !self.set_native(true) && self.state.get() == State::Waking {
            self.state.set(State::Hidden);
            self.timer.take();
            return false;
        }
        true
    }

    fn wake_timer(
        self: &Rc<Self>,
        delay: Duration,
        done: impl FnOnce(bool) + 'static,
    ) -> Option<ContentPolicyTimeout> {
        let weak = Rc::downgrade(self);
        schedule_browser_timeout(delay, move || {
            let Some(view) = weak.upgrade().filter(|v| v.state.get() == State::Waking) else {
                return;
            };
            view.timer.take();
            view.state.set(State::Waking.elapsed());
            let drained = view.drained.take();
            let hidden = view.set_native(false)
                && super::controller_visible(&view.controller) == Some(false);
            done(hidden);
            if let Some(resume) = drained
                && view.state.get() != State::Closed
            {
                resume();
            }
        })
    }

    pub(crate) fn show(&self) {
        #[cfg(feature = "agentic-browser")]
        self.picture_wake.take();
        self.state.set(self.state.get().show());
        self.timer.take();
        self.drained.take();
        #[cfg(all(debug_assertions, feature = "measure", feature = "check-app"))]
        self.trace.visible(true);
    }

    pub(crate) fn close(&self) {
        self.state.set(self.state.get().close());
        #[cfg(feature = "agentic-browser")]
        self.picture_deadline.take();
        #[cfg(feature = "agentic-browser")]
        self.next_picture.take();
        self.pending.placement.take();
        self.pending.zoom.take();
        self.pending.tracks.take();
        self.on_show.take();
        self.pip.take();
        self.timer.take();
        self.drained.take();
    }

    pub(crate) fn busy(&self) -> bool {
        self.state.get().busy()
    }

    #[cfg(feature = "agentic-browser")]
    pub(crate) fn picture_in_flight(&self) -> bool {
        self.state
            .get()
            .wait_for_picture(self.late_picture.borrow().upgrade().is_some())
    }

    // Keep only the request, never a stream or a visibility lease. A screen
    // picture takes precedence over a thumbnail. Dropping either refuses it.
    #[cfg(feature = "agentic-browser")]
    pub(crate) fn after_picture(self: &Rc<Self>, screen: bool, start: impl FnOnce() + 'static) {
        if self
            .next_picture
            .borrow()
            .as_ref()
            .is_some_and(|p| p.screen || !screen)
        {
            return;
        }
        let owner = Rc::downgrade(self);
        let Some(deadline) = schedule_browser_timeout(GRACE, move || {
            if let Some(view) = owner.upgrade() {
                // A cancelled native call may release its handler silently.
                // At the deadline either start now or refuse the request.
                view.settle_next_picture();
            }
        }) else {
            return;
        };
        self.next_picture.replace(Some(NextPicture {
            screen,
            deadline,
            start: Box::new(start),
        }));
    }

    #[cfg(feature = "agentic-browser")]
    fn settle_next_picture(&self) {
        if let Some(next) = self.next_picture.take()
            && self.state.get() == State::Shown
            && self.late_picture.borrow().upgrade().is_none()
        {
            drop(next.deadline);
            (next.start)();
        }
    }

    pub(crate) fn wait_to_suspend(
        self: &Rc<Self>,
        concealed: bool,
        done: impl FnOnce() + 'static,
    ) -> bool {
        if self.state.get() == State::Closed {
            return true;
        }
        if !self.busy() {
            return false;
        }
        self.drained.set(Some(Box::new(done)));
        // A covered departure still belongs to the stage.
        if concealed && self.state.get() == State::Capturing {
            self.state.set(State::Waiting);
            self.arm(State::Waiting);
            #[cfg(feature = "agentic-browser")]
            self.next_picture.take();
        }
        true
    }

    fn set_native(&self, visible: bool) -> bool {
        #[cfg(feature = "agentic-browser")]
        if visible && matches!(self.state.get(), State::Waiting | State::Recovering) {
            self.picture_wake.set(Some(std::time::Instant::now()));
        }
        #[cfg(all(debug_assertions, feature = "measure", feature = "check-app"))]
        self.trace.visible(visible);
        // SAFETY: this controller belongs to the calling thread.
        let applied = unsafe { self.controller.SetIsVisible(visible) }.is_ok();
        if applied && visible && self.state.get() != State::Closed {
            self.awake();
        }
        let current = match self.state.get() {
            State::Shown
            | State::Capturing
            | State::Waiting
            | State::Recovering
            | State::Waking => true,
            State::Closed => return false,
            _ => false,
        };
        if visible != current {
            #[cfg(all(debug_assertions, feature = "measure", feature = "check-app"))]
            self.trace.visible(current);
            // SAFETY: a show or reply reentered the same live controller.
            return unsafe { self.controller.SetIsVisible(current) }.is_ok();
        }
        applied
    }

    fn arm(self: &Rc<Self>, phase: State) {
        let weak = Rc::downgrade(self);
        // Hide at the deadline. After one pause, allow one more frame window.
        let timer = schedule_browser_timeout(GRACE, move || {
            let Some(view) = weak.upgrade().filter(|v| v.state.get() == phase) else {
                return;
            };
            let next = phase.elapsed();
            view.state.set(next);
            view.timer.take();
            if next != State::Unanswered {
                view.arm(next);
            }
            if view.state.get() == next {
                view.set_native(next == State::Recovering);
            }
        });
        if timer.is_none() {
            self.state.set(State::Unanswered);
            self.set_native(false);
        } else {
            self.timer.set(timer);
        }
    }

    #[cfg(feature = "agentic-browser")]
    fn finish(self: &Rc<Self>, _result: Option<bool>) {
        let state = self.state.get();
        if !state.busy() || state == State::Waking {
            return;
        }
        self.picture_deadline.take();
        #[cfg(all(debug_assertions, feature = "measure", feature = "check-app"))]
        if let Some(ok) = _result {
            self.trace.end(ok);
        }
        self.timer.take();
        if let Some(start) = self.picture_wake.take()
            && let Some(left) = state.wake_left(start.elapsed())
            && let Some(timer) = self.wake_timer(left, |_| {})
        {
            self.state.set(State::Waking);
            self.timer.set(Some(timer));
            return;
        }
        self.state.set(state.answer());
        let drained = self.drained.take();
        if state.defer_hide() {
            self.set_native(false);
        }
        if let Some(done) = drained
            && self.state.get() != State::Closed
        {
            done();
        }
        if self.late_picture.borrow().upgrade().is_none() {
            self.settle_next_picture();
        }
    }
}

impl Drop for Preview {
    fn drop(&mut self) {
        let _ = VIEWS.try_with(|views| {
            views
                .borrow_mut()
                .remove(&(self.controller.as_raw() as usize));
        });
    }
}

/// A repeated hide cannot extend the deadline.
pub(super) fn defer_hide(controller: &Controller) -> bool {
    after_conceal(controller, true)
}

pub(crate) fn after_conceal(controller: &Controller, concealed: bool) -> bool {
    let Some(view) = find(controller) else {
        return false;
    };
    if concealed
        && view.sleeping()
        && super::controller_visible(controller) == Some(false)
        && view.sleeping()
    {
        return true;
    }
    let state = view.state.get();
    view.state.set(state.hide(concealed));
    #[cfg(feature = "agentic-browser")]
    view.next_picture.take();
    if !concealed {
        // Never wake a controller behind a visual that failed to hide.
        view.timer.take();
        if state == State::Waking
            && let Some(resume) = view.drained.take()
        {
            resume();
        }
    } else if state == State::Capturing {
        view.arm(State::Waiting);
    }
    let deferred = view.state.get().defer_hide();
    #[cfg(all(debug_assertions, feature = "measure", feature = "check-app"))]
    if !deferred {
        view.trace.visible(false);
    }
    deferred
}

pub(super) fn show(controller: &Controller) {
    if let Some(view) = find(controller) {
        view.show();
    }
}

// The wake and its picture share one turn. A later stage show takes over.
#[cfg(feature = "agentic-browser")]
pub(super) fn offscreen(controller: &Controller) -> impl Fn(bool) -> bool + use<> {
    let owner = find(controller).map(|view| Rc::downgrade(&view));
    move |start| {
        let Some(view) = owner.as_ref().and_then(Weak::upgrade) else {
            return false;
        };
        if !start {
            view.finish(None);
            return true;
        }
        if super::controller_visible(&view.controller) != Some(false)
            || view.state.get() != State::Hidden
            || view.late_picture.borrow().upgrade().is_some()
            || !view.prepare()
            || view.state.get() != State::Hidden
        {
            return false;
        }
        view.state.set(State::Waiting);
        view.arm(State::Waiting);
        if view.state.get() == State::Waiting
            && view.set_native(true)
            && view.state.get() == State::Waiting
        {
            return true;
        }
        view.finish(None);
        false
    }
}

#[cfg(feature = "agentic-browser")]
pub(super) fn ready(controller: &Controller) -> bool {
    super::controller_visible(controller) == Some(true)
        && find(controller).is_some_and(|view| {
            view.state.get() == State::Shown && view.late_picture.borrow().upgrade().is_none()
        })
}

#[cfg(feature = "agentic-browser")]
pub(super) use native::capture;

#[cfg(feature = "agentic-browser")]
mod native {
    use super::*;
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        ICoreWebView2, ICoreWebView2CapturePreviewCompletedHandler,
        ICoreWebView2CapturePreviewCompletedHandler_Impl,
        COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT,
    };
    use windows::Win32::System::Com::IStream;
    use windows_core::HRESULT;

    #[windows_core::implement(ICoreWebView2CapturePreviewCompletedHandler)]
    struct Reply {
        view: Weak<Preview>,
        next: ICoreWebView2CapturePreviewCompletedHandler,
        answered: Rc<Cell<bool>>,
    }

    impl ICoreWebView2CapturePreviewCompletedHandler_Impl for Reply_Impl {
        fn Invoke(&self, status: HRESULT) -> windows_core::Result<()> {
            if self.answered.replace(true) {
                // A deadline already settled visibility and the first caller.
                // Only this native reply can release its outstanding capture.
                if let Some(view) = self.view.upgrade()
                    && view
                        .late_picture
                        .borrow()
                        .ptr_eq(&Rc::downgrade(&self.answered))
                {
                    view.late_picture.take();
                    view.settle_next_picture();
                }
                return Ok(());
            }
            let view = self.view.upgrade();
            if let Some(view) = &view {
                view.finish(Some(status.is_ok()));
            }
            let status = if view.is_some_and(|view| view.state.get() != State::Closed) {
                status
            } else {
                windows::Win32::Foundation::E_ABORT
            };
            // SAFETY: the original handler stays on its owning apartment.
            unsafe { self.next.Invoke(status) }
        }
    }

    pub(crate) fn capture(
        controller: &Controller,
        core: &ICoreWebView2,
        format: COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT,
        stream: &IStream,
        next: ICoreWebView2CapturePreviewCompletedHandler,
        timeout: Option<Duration>,
        #[cfg(all(debug_assertions, feature = "measure", feature = "check-app"))] tag: &'static str,
    ) -> bool {
        let Some(view) = find(controller) else {
            return false;
        };
        if super::super::controller_visible(controller) != Some(true)
            || view.late_picture.borrow().upgrade().is_some()
        {
            return false;
        }
        let Some(state) = view.state.get().begin() else {
            return false;
        };
        let answered = Rc::new(Cell::new(false));
        if let Some(timeout) = timeout {
            let owner = Rc::downgrade(&view);
            let terminal = answered.clone();
            let failed = next.clone();
            let Some(timer) = schedule_browser_timeout(timeout, move || {
                if terminal.replace(true) {
                    return;
                }
                if let Some(view) = owner.upgrade() {
                    // End the browser's wait, but never overlap the outstanding
                    // native capture. Its late reply no longer owns visibility.
                    view.late_picture.replace(Rc::downgrade(&terminal));
                    view.finish(Some(false));
                }
                // SAFETY: this one-shot handler stays on its owning apartment.
                let _ = unsafe { failed.Invoke(windows::Win32::Foundation::E_ABORT) };
            }) else {
                return false;
            };
            view.picture_deadline.set(Some(timer));
        }
        let reply: ICoreWebView2CapturePreviewCompletedHandler = Reply {
            view: Rc::downgrade(&view),
            next,
            answered: answered.clone(),
        }
        .into();
        view.state.set(state);
        #[cfg(all(debug_assertions, feature = "measure", feature = "check-app"))]
        view.trace.begin(tag);
        // SAFETY: the view, bounded stream and reply share this apartment.
        if unsafe { core.CapturePreview(format, stream, &reply) }.is_err() {
            if !answered.replace(true) {
                view.finish(Some(false));
            }
            return false;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::State::*;
    use super::{Cell, Duration, Pending, Rc, WAKE};

    #[test]
    fn a_visible_page_waits_for_an_active_or_late_picture_only() {
        let taking = Shown.begin().unwrap();
        assert!(taking.wait_for_picture(false));
        let answered = taking.answer();
        assert!(answered.wait_for_picture(true));
        assert!(!answered.wait_for_picture(false));
        for state in [taking.hide(true), Hidden, Waking, Closed] {
            assert!(!state.wait_for_picture(true));
        }
    }

    #[test]
    fn only_a_hidden_sleeping_controller_holds_placement() {
        assert!(!Hidden.hold_writes(false));
        assert!(Hidden.hold_writes(true));
        assert!(!Hidden.show().hold_writes(true));
        assert!(!Waking.hold_writes(true));
        assert!(!Hidden.close().hold_writes(true));
    }

    #[test]
    fn only_the_last_placement_is_applied_and_a_failure_blocks_reveal() {
        let pending = Pending::default();
        pending.place(|| panic!("superseded"));
        let failed = Cell::new(false);
        pending.place(move || failed.replace(true));
        assert!(!pending.apply_placement(|| true));
        assert!(pending.apply_placement(|| true));
        assert!(pending.placement.borrow().is_none());
    }

    #[test]
    fn a_reentrant_placement_wins_and_close_cancels_the_retry() {
        let pending = Rc::new(Pending::default());
        let next = Rc::downgrade(&pending);
        pending.place(move || {
            next.upgrade().unwrap().place(|| true);
            false
        });
        assert!(!pending.apply_placement(|| true));
        assert!(pending.apply_placement(|| true));
        pending.place(|| false);
        assert!(!pending.apply_placement(|| false));
        assert!(pending.placement.borrow().is_none());
    }

    #[test]
    fn only_a_short_offscreen_picture_needs_the_rest_of_the_wake() {
        let early = Duration::from_millis(4);
        for state in [Waiting, Recovering] {
            assert_eq!(state.wake_left(early), Some(WAKE - early));
            assert_eq!(state.wake_left(WAKE), None);
            assert_eq!(state.show().wake_left(early), None);
            assert_eq!(state.close().wake_left(early), None);
        }
    }

    #[test]
    fn hide_waits_for_the_picture_and_refuses_another() {
        let capturing = Shown.begin().unwrap();
        assert!(capturing.begin().is_none());
        let waiting = capturing.hide(true);
        assert_eq!(waiting, Waiting);
        assert!(waiting.busy());
        assert!(waiting.defer_hide());
        assert_eq!(waiting.hide(true), waiting);
        assert_eq!(waiting.hide(false).elapsed(), Unanswered);
        assert!(waiting.begin().is_none());
        assert_eq!(waiting.answer(), Hidden);
        assert!(!Hidden.busy());
        assert!(Hidden.begin().is_none());
    }

    #[test]
    fn a_late_reply_ends_the_wait_even_during_recovery() {
        let paused = Capturing.hide(true).elapsed();
        assert_eq!(paused, Paused);
        assert!(!paused.defer_hide());
        assert!(Recovering.defer_hide());
        assert!(!Unanswered.defer_hide());
        assert_eq!(paused.elapsed(), Recovering);
        assert_eq!(Recovering.elapsed(), Unanswered);
        assert_eq!(Unanswered.elapsed(), Unanswered);
        for state in [paused, Recovering, Unanswered] {
            assert!(state.busy());
            assert!(state.begin().is_none());
            assert_eq!(state.answer(), Hidden);
        }
    }

    #[test]
    fn a_new_show_cancels_the_hide_but_keeps_the_picture() {
        for state in [Waiting, Paused, Recovering, Unanswered] {
            let shown = state.show();
            assert!(shown.busy());
            assert_eq!(shown.elapsed().answer(), Shown);
        }
    }

    #[test]
    fn a_native_wake_keeps_pictures_and_sleep_out_until_the_hide() {
        assert!(Waking.busy());
        assert!(Waking.begin().is_none());
        assert!(Waking.hide(true).defer_hide());
        assert_eq!(Waking.elapsed(), Hidden);
        assert_eq!(Waking.show().elapsed(), Shown);
        assert_eq!(Waking.close().elapsed(), Closed);
        assert_eq!(Waking.hide(false), Hidden);
    }

    #[test]
    fn a_closed_view_cannot_be_woken_by_a_timer_or_reply() {
        for state in [Capturing, Waiting, Paused, Recovering, Unanswered] {
            let closed = state.close();
            assert_eq!(closed.elapsed().answer().show(), Closed);
            assert!(!closed.busy());
            assert!(closed.begin().is_none());
        }
    }
}
