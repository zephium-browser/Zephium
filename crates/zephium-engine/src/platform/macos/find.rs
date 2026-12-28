//! Find in page through WebKit's own find engine, the one Safari uses: every
//! match left bright on a dimmed page, the current one yellow, and a count with
//! the current position. Its bouncing indicator is not asked for: it stays
//! where it was when the page scrolls. The SPI is checked before use; without
//! it find is unsupported rather than approximated.

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol};
use objc2::Message as _;
use objc2::{define_class, msg_send, sel, AnyThread, DefinedClass};
use objc2_foundation::{NSCopying, NSError, NSString};
use objc2_web_kit::{WKContentWorld, WKWebView};
use zephium_core::geometry::Rect;
use zephium_core::ports::engine::{FindRequest, MAX_FIND_MATCHES};

// _WKFindOptions, verified against WebKit on macOS 26.
const CASE_INSENSITIVE: usize = 1 << 0;
const BACKWARDS: usize = 1 << 3;
const WRAP_AROUND: usize = 1 << 4;
const SHOW_OVERLAY: usize = 1 << 5;
const DETERMINE_MATCH_INDEX: usize = 1 << 9;

/// Reports `(query, matches, one-based active match, where it is seen)`.
pub(crate) type FindReport = Box<dyn Fn(String, u32, Option<u32>, Option<Rect>)>;

struct DelegateIvars {
    report: FindReport,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "ZephiumFindDelegate"]
    #[ivars = DelegateIvars]
    struct FindDelegate;

    unsafe impl NSObjectProtocol for FindDelegate {}

    impl FindDelegate {
        #[unsafe(method(_webView:didFindMatches:forString:withMatchIndex:))]
        fn did_find(&self, view: &WKWebView, matches: usize, query: &NSString, index: isize) {
            let matches = u32::try_from(matches).unwrap_or(u32::MAX);
            let active = u32::try_from(index).ok().map(|index| index.saturating_add(1));
            place(self.retain(), view, query, matches, active);
        }

        #[unsafe(method(_webView:didFailToFindString:))]
        fn did_fail(&self, _view: &WKWebView, query: &NSString) {
            report(self, query, 0, None, None);
        }
    }
);

/// Never unwinds through WebKit's callback frame.
fn report(
    delegate: &FindDelegate,
    query: &NSString,
    matches: u32,
    active: Option<u32>,
    at: Option<Rect>,
) {
    let query = query.to_string();
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        (delegate.ivars().report)(query, matches, active, at);
    }));
}

/// The current match is what is selected. None in a frame or a PDF.
const PLACE: &str = "(() => { const s = getSelection(); if (!s.rangeCount) return null; \
    const r = s.getRangeAt(0).getBoundingClientRect(); return r.width ? \
    [r.x / innerWidth, r.y / innerHeight, r.width / innerWidth, r.height / innerHeight].join(' ') \
    : null })()";

fn placed(said: &str) -> Option<Rect> {
    let mut parts = said.split(' ').map(|part| part.parse::<f64>().ok());
    let mut part = || parts.next()?.filter(|v| v.is_finite());
    Some(Rect::new(part()?, part()?, part()?, part()?))
}

/// Asks where the match is seen before it is told.
fn place(
    delegate: Retained<FindDelegate>,
    view: &WKWebView,
    query: &NSString,
    matches: u32,
    active: Option<u32>,
) {
    let Some(mtm) = objc2::MainThreadMarker::new() else {
        return report(&delegate, query, matches, active, None);
    };
    let query = query.copy();
    let told = block2::RcBlock::new(move |said: *mut AnyObject, _: *mut NSError| {
        // SAFETY: WebKit passes a live object or nil for the call.
        let said = unsafe { said.as_ref() }.and_then(|v| v.downcast_ref::<NSString>());
        let at = said.and_then(|said| placed(&said.to_string()));
        report(&delegate, &query, matches, active, at);
    });
    // SAFETY: a live view on the main thread, which copies the block.
    unsafe {
        view.evaluateJavaScript_inFrame_inContentWorld_completionHandler(
            &NSString::from_str(PLACE),
            None,
            &WKContentWorld::defaultClientWorld(mtm),
            Some(&told),
        );
    }
}

/// One view's find session. WebKit holds its find delegate weakly, so the
/// session keeps it alive for as long as results may arrive.
pub(crate) struct FindSession {
    _delegate: Retained<FindDelegate>,
    query: String,
}

/// Other words are looked for from where the last ones were found. Otherwise
/// every letter typed would lead one match further, and the count along with
/// it: WebKit goes on from the end of what is selected, and only adds one.
/// What it shows is not hidden in between: hidden while it still fades in, it
/// stays away for the next words too.
fn start_over(view: &WKWebView) {
    let Some(mtm) = objc2::MainThreadMarker::new() else {
        return;
    };
    unsafe {
        view.evaluateJavaScript_inFrame_inContentWorld_completionHandler(
            &NSString::from_str("getSelection().rangeCount && getSelection().collapseToStart()"),
            None,
            &WKContentWorld::defaultClientWorld(mtm),
            None,
        );
    }
}

fn supported(view: &WKWebView) -> bool {
    let finds: bool =
        unsafe { msg_send![view, respondsToSelector: sel!(_findString:options:maxCount:)] };
    let delegates: bool = unsafe { msg_send![view, respondsToSelector: sel!(_setFindDelegate:)] };
    let hides: bool = unsafe { msg_send![view, respondsToSelector: sel!(_hideFindUI)] };
    finds && delegates && hides
}

/// Runs one find step. Returns false when this WebKit cannot find.
pub(crate) fn find(
    view: &WKWebView,
    session: &mut Option<FindSession>,
    request: Option<&FindRequest>,
    report: impl FnOnce() -> FindReport,
) -> bool {
    if !supported(view) {
        return false;
    }
    let Some(request) = request else {
        if session.take().is_some() {
            unsafe {
                let _: () = msg_send![view, _hideFindUI];
                let none: Option<&NSObject> = None;
                let _: () = msg_send![view, _setFindDelegate: none];
            }
        }
        return true;
    };
    if session.is_none() {
        let delegate = FindDelegate::alloc().set_ivars(DelegateIvars { report: report() });
        let delegate: Retained<FindDelegate> = unsafe { msg_send![super(delegate), init] };
        unsafe {
            let _: () = msg_send![view, _setFindDelegate: &*delegate];
        }
        *session = Some(FindSession {
            _delegate: delegate,
            query: request.query.clone(),
        });
    } else if let Some(session) = session
        && session.query != request.query
    {
        session.query.clone_from(&request.query);
        start_over(view);
    }
    let mut options = CASE_INSENSITIVE | WRAP_AROUND | SHOW_OVERLAY | DETERMINE_MATCH_INDEX;
    if !request.forward {
        options |= BACKWARDS;
    }
    let query = NSString::from_str(&request.query);
    unsafe {
        let _: () = msg_send![
            view,
            _findString: &*query,
            options: options,
            maxCount: MAX_FIND_MATCHES as usize
        ];
    }
    true
}
