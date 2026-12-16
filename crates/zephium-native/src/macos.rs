use objc2::ClassType;
use objc2_foundation::{ns_string, NSBundle, NSProcessInfo, NSString};
use objc2_web_kit::WKWebView;
use std::time::{SystemTime, UNIX_EPOCH};

pub fn resident_mib() -> Option<u64> {
    // SAFETY: proc_pidinfo writes one fixed-size task record for this process.
    unsafe {
        let mut info = std::mem::zeroed::<libc::proc_taskinfo>();
        let len = size_of_val(&info) as i32;
        let got = libc::proc_pidinfo(
            libc::getpid(),
            libc::PROC_PIDTASKINFO,
            0,
            (&raw mut info).cast(),
            len,
        );
        (got == len).then_some(info.pti_resident_size / (1024 * 1024))
    }
}
pub fn enforce_runtime_security_floor(
) -> Result<zephium_core::runtime_security::RuntimeSecurityAdvisories, String> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs());

    let reported_os = NSProcessInfo::processInfo().operatingSystemVersion();
    let major = u32::try_from(reported_os.majorVersion)
        .map_err(|_| "NSProcessInfo reported an invalid macOS major version".to_string())?;
    let minor = u32::try_from(reported_os.minorVersion)
        .map_err(|_| "NSProcessInfo reported an invalid macOS minor version".to_string())?;
    let patch = u32::try_from(reported_os.patchVersion)
        .map_err(|_| "NSProcessInfo reported an invalid macOS patch version".to_string())?;
    let operating_system = format!("{major}.{minor}.{patch}");

    // Safari is a protected system application at this canonical path on all
    // admitted macOS lines. Do not resolve an arbitrary third-party bundle
    // with the same identifier from Launch Services.
    let safari = NSBundle::bundleWithPath(ns_string!("/Applications/Safari.app"))
        .ok_or_else(|| "cannot open the system Safari bundle".to_string())?;
    require_bundle_identifier(&safari, "com.apple.Safari", "Safari")?;
    let safari_version = bundle_string(&safari, ns_string!("CFBundleShortVersionString"))?;
    let safari_build = bundle_string(&safari, ns_string!("CFBundleVersion"))?;

    // `bundleForClass` identifies the framework actually supplying WKWebView,
    // unlike locating a possibly unloaded bundle by identifier.
    // SAFETY: `WKWebView::class()` is a live Objective-C class from the linked
    // WebKit framework, exactly as required by `bundleForClass:`.
    let webkit = unsafe { NSBundle::bundleForClass(WKWebView::class()) };
    require_bundle_identifier(&webkit, "com.apple.WebKit", "WKWebView")?;
    let webkit_build = bundle_string(&webkit, ns_string!("CFBundleVersion"))?;

    zephium_core::macos::assess_runtime(
        &operating_system,
        &safari_version,
        &safari_build,
        &webkit_build,
        now,
    )
    .map_err(|error| {
        format!(
            "Zephium needs macOS Sonoma 14 or later with Safari 26 or later. This Mac has macOS {operating_system} with Safari {safari_version}.\n\nOpen System Settings > General > Software Update, install the available updates, then open Zephium again.\n\nDetails: {error}"
        )
    })
}

fn require_bundle_identifier(
    bundle: &NSBundle,
    expected: &str,
    description: &str,
) -> Result<(), String> {
    let identifier = bundle
        .bundleIdentifier()
        .ok_or_else(|| format!("{description} bundle has no identifier"))?;
    if identifier.to_string() != expected {
        return Err(format!(
            "{description} bundle has unexpected identifier {identifier:?}"
        ));
    }
    Ok(())
}

fn bundle_string(bundle: &NSBundle, key: &NSString) -> Result<String, String> {
    let info = bundle
        .infoDictionary()
        .ok_or_else(|| "bundle has no information dictionary".to_string())?;
    let value = info
        .objectForKey(key)
        .ok_or_else(|| format!("bundle information dictionary has no {key}"))?;
    let value = value
        .downcast::<NSString>()
        .map_err(|_| format!("bundle information dictionary {key} is not a string"))?;
    Ok(value.to_string())
}
