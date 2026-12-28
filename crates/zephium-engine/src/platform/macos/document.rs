//! WebKit reads the one file itself and maps it, so a large document is not
//! held in memory. The view may read that file and nothing beside it.
use objc2_foundation::{NSString, NSURL};
use objc2_web_kit::WKWebViewConfiguration;
use std::path::Path;

/// The address WebKit will report for this file; empty if it has none.
pub(crate) fn address(path: &Path) -> String {
    path.to_str()
        .and_then(|path| NSURL::fileURLWithPath(&NSString::from_str(path)).absoluteString())
        .map(|url| url.to_string())
        .unwrap_or_default()
}

pub(crate) fn install(config: &WKWebViewConfiguration) {
    // SAFETY: the fresh per-view configuration, before its view is made.
    unsafe {
        config
            .defaultWebpagePreferences()
            .setAllowsContentJavaScript(false);
    }
}
