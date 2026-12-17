use std::time::{SystemTime, UNIX_EPOCH};
use windows::Win32::System::{
    ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
    Threading::GetCurrentProcess,
};
use zephium_core::{runtime_security::RuntimeSecurityAdvisories, webview2};

pub fn resident_mib() -> Option<u64> {
    let len = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
    let mut info = PROCESS_MEMORY_COUNTERS {
        cb: len,
        ..Default::default()
    };
    // SAFETY: writable process counter record of the supplied size.
    unsafe {
        GetProcessMemoryInfo(GetCurrentProcess(), &mut info, len).ok()?;
    }
    Some((info.WorkingSetSize / (1024 * 1024)) as u64)
}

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
