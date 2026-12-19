use objc2::rc::Retained;
use objc2_web_kit::WKWebViewConfiguration;

/// Only hand a configuration to the view builder after applying the policy.
pub(super) fn configure(
    config: Retained<WKWebViewConfiguration>,
    no_referrer: bool,
) -> Option<Retained<WKWebViewConfiguration>> {
    if !no_referrer {
        return Some(config);
    }
    use objc2::{msg_send, sel};
    use objc2_foundation::{NSObjectProtocol, NSString};
    let empty = NSString::from_str("");
    // SAFETY: both checked selectors are WKWebpagePreferences setters taking NSString *.
    // A navigation delegate cannot cover redirected subresources. Without
    // an all-requests override, refuse before constructing the view.
    unsafe {
        let prefs = config.defaultWebpagePreferences();
        if prefs.respondsToSelector(sel!(setOverrideReferrer:)) {
            let _: () = msg_send![&*prefs, setOverrideReferrer: &*empty];
        } else if prefs.respondsToSelector(sel!(_setOverrideReferrerForAllRequests:)) {
            let _: () = msg_send![&*prefs, _setOverrideReferrerForAllRequests: &*empty];
        } else {
            return None;
        }
    }
    Some(config)
}
