use std::time::{SystemTime, UNIX_EPOCH};
use zephium_core::{runtime_security::RuntimeSecurityAdvisories, webview2};

pub fn enforce_runtime_security_floor() -> Result<RuntimeSecurityAdvisories, String> {
    if webview2::first_present_environment_override(|key| std::env::var_os(key).is_some()).is_some()
    {
        return Err("WebView2 runtime override refused".into());
    }
    let version = wry::webview_version().map_err(|_| "WebView2 unavailable")?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |t| t.as_secs());
    webview2::assess_runtime(&version, now)
        .map(|(_, status)| status)
        .map_err(|_| "WebView2 runtime not supported".into())
}
