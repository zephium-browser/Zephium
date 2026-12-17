//! What Settings shows under About, and what it copies into a bug report:
//! the release, the operating system and the processor family. Nothing about
//! the person or their browsing.

use super::*;

#[derive(Clone, Debug, Serialize, specta::Type)]
pub struct AboutInfo {
    pub version: String,
    /// Product name and version, such as "macOS 26.1.0".
    pub os: String,
    pub arch: String,
}

pub fn about_info(caller: &Client) -> Option<AboutInfo> {
    if !caller.current() {
        return None;
    }
    Some(AboutInfo {
        version: env!("CARGO_PKG_VERSION").into(),
        os: os_name(),
        arch: arch_name(std::env::consts::ARCH).to_owned(),
    })
}

/// The names people see in their system's own About panels.
pub fn arch_name(arch: &str) -> &str {
    match arch {
        "aarch64" => "arm64",
        "x86_64" => "x64",
        other => other,
    }
}

#[cfg(target_os = "macos")]
pub fn os_name() -> String {
    let version = objc2_foundation::NSProcessInfo::processInfo().operatingSystemVersion();
    format!(
        "macOS {}.{}.{}",
        version.majorVersion, version.minorVersion, version.patchVersion
    )
}

#[cfg(target_os = "windows")]
pub fn os_name() -> String {
    use crate::default_browser::windows::read_machine_string;
    const KEY: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
    let build = read_machine_string(KEY, "CurrentBuildNumber");
    // Windows 11 still reports itself as 10 in ProductName; the build decides.
    let product = match build.as_deref().and_then(|value| value.parse::<u32>().ok()) {
        Some(number) if number >= 22_000 => "Windows 11",
        _ => "Windows 10",
    };
    match (read_machine_string(KEY, "DisplayVersion"), build) {
        (Some(release), Some(build)) => format!("{product} {release} (build {build})"),
        (None, Some(build)) => format!("{product} (build {build})"),
        _ => product.to_owned(),
    }
}
