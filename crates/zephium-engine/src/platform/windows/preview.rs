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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Hidden,
    Shown,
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

    fn defer_hide(self) -> bool {
        matches!(self, Self::Waiting | Self::Recovering)
    }

    fn hide(self, concealed: bool) -> Self {
        match self {
            state if !concealed && state.busy() => Self::Unanswered,
            Self::Shown => Self::Hidden,
            Self::Capturing => Self::Waiting,
            other => other,
        }
    }

    fn show(self) -> Self {
        match self {
            Self::Closed => Self::Closed,
            state if state.busy() => Self::Capturing,
            _ => Self::Shown,
        }
    }

    #[cfg(any(test, feature = "agentic-browser"))]
    fn begin(self) -> Option<Self> {
        (self == Self::Shown).then_some(Self::Capturing)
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

    fn elapsed(self) -> Self {
        match self {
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

pub(crate) struct Preview {
    controller: Controller,
    state: Cell<State>,
    timer: Cell<Option<ContentPolicyTimeout>>,
    drained: Cell<Option<Box<dyn FnOnce()>>>,
    #[cfg(all(debug_assertions, feature = "measure", feature = "check-app"))]
    pub(crate) trace: super::day_trace::Trace,
}

pub(super) fn find(controller: &Controller) -> Option<Rc<Preview>> {
    VIEWS.with_borrow(|views| views.get(&(controller.as_raw() as usize))?.upgrade())
}

impl Preview {
    pub(crate) fn attach(view: &wry::WebView) -> Rc<Self> {
        Self::bind(view.controller(), State::Hidden)
    }

    fn bind(controller: Controller, state: State) -> Rc<Self> {
        let preview = Rc::new(Self {
            controller,
            state: Cell::new(state),
            timer: Cell::default(),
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

    #[cfg(all(test, feature = "native-agentic-semantic-probe"))]
    pub(crate) fn fixture(controller: &Controller) -> Rc<Self> {
        find(controller).unwrap_or_else(|| Self::bind(controller.clone(), State::Shown))
    }

    pub(super) fn hidden(&self) -> bool {
        self.state.get() == State::Hidden
    }

    pub(crate) fn show(&self) {
        self.state.set(self.state.get().show());
        self.timer.take();
        self.drained.take();
        #[cfg(all(debug_assertions, feature = "measure", feature = "check-app"))]
        self.trace.visible(true);
    }

    pub(crate) fn close(&self) {
        self.state.set(self.state.get().close());
        self.timer.take();
        self.drained.take();
    }

    pub(crate) fn busy(&self) -> bool {
        self.state.get().busy()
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
        }
        true
    }

    fn set_native(&self, visible: bool) -> bool {
        #[cfg(all(debug_assertions, feature = "measure", feature = "check-app"))]
        self.trace.visible(visible);
        // SAFETY: this controller belongs to the calling thread.
        let applied = unsafe { self.controller.SetIsVisible(visible) }.is_ok();
        let current = match self.state.get() {
            State::Shown | State::Capturing | State::Waiting | State::Recovering => true,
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
    fn finish(&self, _result: Option<bool>) {
        let state = self.state.get();
        if !state.busy() {
            return;
        }
        #[cfg(all(debug_assertions, feature = "measure", feature = "check-app"))]
        if let Some(ok) = _result {
            self.trace.end(ok);
        }
        self.state.set(state.answer());
        self.timer.take();
        let drained = self.drained.take();
        if state.defer_hide() {
            self.set_native(false);
        }
        if let Some(done) = drained
            && self.state.get() != State::Closed
        {
            done();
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
    let state = view.state.get();
    view.state.set(state.hide(concealed));
    if !concealed {
        // Never wake a controller behind a visual that failed to hide.
        view.timer.take();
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
        && find(controller).is_some_and(|view| view.state.get() == State::Shown)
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
        #[cfg(all(debug_assertions, feature = "measure", feature = "check-app"))] tag: &'static str,
    ) -> bool {
        let Some(view) = find(controller) else {
            return false;
        };
        if super::super::controller_visible(controller) != Some(true) {
            return false;
        }
        let Some(state) = view.state.get().begin() else {
            return false;
        };
        let answered = Rc::new(Cell::new(false));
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
    fn a_closed_view_cannot_be_woken_by_a_timer_or_reply() {
        for state in [Capturing, Waiting, Paused, Recovering, Unanswered] {
            let closed = state.close();
            assert_eq!(closed.elapsed().answer().show(), Closed);
            assert!(!closed.busy());
            assert!(closed.begin().is_none());
        }
    }
}
