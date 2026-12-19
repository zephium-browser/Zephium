//! Keeps an anonymous page from telling any site where it came from.
//!
//! WebKit's own override is lost as soon as a request is redirected. A content
//! rule is applied to every hop, before WebKit works out the header, so a rule
//! that sets an empty `Referer` holds through redirects and whatever policy the
//! site asks for. Three things never pass that rule and are turned off instead:
//! link pings and policy reports, which carry the address in other places, and
//! shared and service workers, whose requests belong to no page.

use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{msg_send, sel, ClassType, MainThreadMarker};
use objc2_foundation::{ns_string, NSArray, NSDictionary, NSError, NSObjectProtocol, NSSet};
use objc2_foundation::{NSString, NSURL};
use objc2_web_kit::{
    WKContentRuleList, WKContentRuleListStore, WKPreferences, WKWebViewConfiguration,
};

const IDENTIFIER: &str = "app.zephium.no-referrer.v1";
const RULES: &str = r#"[
{"trigger":{"url-filter":".*"},"action":{"type":"modify-headers","priority":1,
"request-headers":[{"operation":"set","header":"referer","value":""}]}},
{"trigger":{"url-filter":".*","resource-type":["ping","csp-report"]},"action":{"type":"block"}}
]"#;
const WORKERS: [&str; 2] = ["SharedWorkerEnabled", "ServiceWorkersEnabled"];

thread_local! {
    /// The compiled rule, shared by every anonymous page of this process.
    static RULE: RefCell<Option<Retained<WKContentRuleList>>> = const { RefCell::new(None) };
}

/// Whether the rule is on the page. Until it is, the page must load nothing.
pub(super) struct Silence(Rc<Cell<bool>>);

impl Silence {
    pub(super) fn ready(&self) -> bool {
        self.0.get()
    }
}

/// Readies a configuration before its view is built. `None` when this WebKit
/// lacks a part, and then no page may open. `settled` is told once whether the
/// rule is in place, during this call when it was compiled before.
pub(super) fn silence(
    config: &WKWebViewConfiguration,
    cache: &Path,
    settled: impl FnOnce(bool) + 'static,
) -> Option<Silence> {
    let mtm = MainThreadMarker::new()?;
    if !disable_workers(config) || !allow_rule(config) {
        return None;
    }
    let ready = Rc::new(Cell::new(false));
    // SAFETY: main-thread WebKit access on a live configuration.
    let manager = unsafe { config.userContentController() };
    if let Some(rule) = RULE.with_borrow(Clone::clone) {
        // SAFETY: as above, with a retained compiled list.
        unsafe { manager.addContentRuleList(&rule) };
        ready.set(true);
        settled(true);
        return Some(Silence(ready));
    }
    let directory = NSURL::fileURLWithPath_isDirectory(&NSString::from_str(cache.to_str()?), true);
    // SAFETY: main-thread WebKit access with a live file URL.
    let store = unsafe { WKContentRuleListStore::storeWithURL(Some(&directory), mtm) }?;
    let installed = ready.clone();
    let settled = Cell::new(Some(settled));
    let compiled = RcBlock::new(move |list: *mut WKContentRuleList, error: *mut NSError| {
        let Some(settled) = settled.take() else {
            return;
        };
        // SAFETY: WebKit passes a live list or null for the length of the call.
        let list = unsafe { Retained::retain(list) }.filter(|_| error.is_null());
        if let Some(list) = &list {
            // SAFETY: WebKit completes on the main thread; both are retained.
            unsafe { manager.addContentRuleList(list) };
            RULE.set(Some(list.clone()));
            installed.set(true);
        }
        settled(list.is_some());
    });
    // SAFETY: main-thread WebKit access; WebKit copies the block and strings.
    unsafe {
        store.compileContentRuleListForIdentifier_encodedContentRuleList_completionHandler(
            Some(&NSString::from_str(IDENTIFIER)),
            Some(&NSString::from_str(RULES)),
            Some(&compiled),
        );
    }
    Some(Silence(ready))
}

/// WebKit changes headers only for lists the page names as active.
fn allow_rule(config: &WKWebViewConfiguration) -> bool {
    // SAFETY: the checked setter takes a dictionary of identifiers to sets of
    // address patterns, which it copies.
    unsafe {
        let prefs = config.defaultWebpagePreferences();
        if !prefs.respondsToSelector(sel!(_setActiveContentRuleListActionPatterns:)) {
            return false;
        }
        let everywhere = NSSet::setWithObject(ns_string!("*://*/*"));
        let identifier = NSString::from_str(IDENTIFIER);
        let active = NSDictionary::from_slices(&[&*identifier], &[&*everywhere]);
        let _: () = msg_send![&*prefs, _setActiveContentRuleListActionPatterns: &*active];
    }
    true
}

fn disable_workers(config: &WKWebViewConfiguration) -> bool {
    // SAFETY: each selector is checked on its receiver; `_features` returns an
    // array of feature objects and `key` their names.
    unsafe {
        let prefs = config.preferences();
        if WKPreferences::class()
            .class_method(sel!(_features))
            .is_none()
            || !prefs.respondsToSelector(sel!(_setEnabled:forFeature:))
        {
            return false;
        }
        let features: Option<Retained<NSArray<AnyObject>>> =
            msg_send![WKPreferences::class(), _features];
        let mut disabled = 0;
        for feature in features.iter().flat_map(|features| features.iter()) {
            if feature.class().instance_method(sel!(key)).is_none() {
                return false;
            }
            let key: Option<Retained<NSString>> = msg_send![&*feature, key];
            if key.is_some_and(|key| WORKERS.contains(&key.to_string().as_str())) {
                let _: () = msg_send![&*prefs, _setEnabled: false, forFeature: &*feature];
                disabled += 1;
            }
        }
        disabled == WORKERS.len()
    }
}
