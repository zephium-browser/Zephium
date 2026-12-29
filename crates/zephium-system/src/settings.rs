//! What a person does with the computer itself: the pages of its settings,
//! and putting it to rest.

use crate::system;

/// A page of the system's own settings.
#[derive(Debug, PartialEq, Eq)]
pub struct Pane {
    /// The address that opens it.
    pub id: &'static str,
    /// What the system calls it.
    pub name: &'static str,
    /// Other words a person looks for it by.
    pub also: &'static [&'static str],
}

const fn pane(id: &'static str, name: &'static str, also: &'static [&'static str]) -> Pane {
    Pane { id, name, also }
}

pub fn panes() -> &'static [Pane] {
    PANES
}

/// Opens one of the [`panes`]; any other address is left alone.
pub fn open_pane(id: &str) {
    if let Some(pane) = PANES.iter().find(|pane| pane.id == id) {
        system::open_address(pane.id);
    }
}

/// Something only the system's own settings can allow.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Allows {
    /// Reading what is copied.
    Clipboard,
    /// Pressing keys in other apps.
    Keys,
    /// Reading what is in Desktop, Documents and Downloads.
    Folders,
}

/// Opens where the person allows it, or takes it back.
pub fn open_allows(what: Allows) {
    #[cfg(target_os = "macos")]
    system::open_address(match what {
        Allows::Clipboard => {
            "x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension?Privacy_Pasteboard"
        }
        Allows::Keys => {
            "x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension?Privacy_Accessibility"
        }
        Allows::Folders => {
            "x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension?Privacy_FilesAndFolders"
        }
    });
    #[cfg(not(target_os = "macos"))]
    let _ = what;
}

/// Whether the files in a folder may be read, or nothing where it isn't there.
/// A Mac asks the person when somebody looks into some of theirs for the first
/// time, and this waits for the answer.
pub fn may_look_into(folder: &std::path::Path) -> Option<bool> {
    let first = std::fs::read_dir(folder).and_then(|mut all| all.next().transpose());
    match first {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        first => Some(first.is_ok()),
    }
}

/// Puts the computer to sleep, and says whether the system took that.
pub fn sleep() -> bool {
    system::sleep()
}

/// Locks the screen, so that the password is asked for.
pub fn lock() -> bool {
    system::lock()
}

/// Turns the screens dark; a key or the pointer wakes them.
pub fn display_off() -> bool {
    system::display_off()
}

#[test]
fn a_folder_is_open_shut_or_not_there() {
    let folder = tempfile::tempdir().unwrap();
    assert_eq!(may_look_into(folder.path()), Some(true));
    std::fs::write(folder.path().join("a"), "").unwrap();
    assert_eq!(may_look_into(folder.path()), Some(true));
    assert_eq!(may_look_into(&folder.path().join("b")), None);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let allow = |mode| {
            let mode = std::fs::Permissions::from_mode(mode);
            std::fs::set_permissions(folder.path(), mode).unwrap();
        };
        allow(0o000);
        let shut = may_look_into(folder.path());
        allow(0o700);
        assert_eq!(shut, Some(false));
    }
}

#[cfg(target_os = "macos")]
const PANES: &[Pane] = &[
    pane(
        "x-apple.systempreferences:com.apple.wifi-settings-extension",
        "Wi-Fi",
        &["wifi", "wireless", "internet", "hotspot"],
    ),
    pane(
        "x-apple.systempreferences:com.apple.BluetoothSettings",
        "Bluetooth",
        &["pair", "headphones", "airpods", "devices"],
    ),
    pane(
        "x-apple.systempreferences:com.apple.Network-Settings.extension",
        "Network",
        &[
            "internet",
            "ethernet",
            "firewall",
            "dns",
            "proxy",
            "ip address",
        ],
    ),
    pane(
        "x-apple.systempreferences:com.apple.NetworkExtensionSettingsUI.NESettingsUIExtension",
        "VPN",
        &["virtual private network"],
    ),
    pane(
        "x-apple.systempreferences:com.apple.Notifications-Settings.extension",
        "Notifications",
        &["alerts", "banners", "badges"],
    ),
    pane(
        "x-apple.systempreferences:com.apple.Sound-Settings.extension",
        "Sound",
        &[
            "volume",
            "audio",
            "speakers",
            "microphone",
            "output",
            "input",
            "mute",
        ],
    ),
    pane(
        "x-apple.systempreferences:com.apple.Focus-Settings.extension",
        "Focus",
        &["do not disturb", "silence"],
    ),
    pane(
        "x-apple.systempreferences:com.apple.systempreferences.GeneralSettings",
        "General",
        &[],
    ),
    pane(
        "x-apple.systempreferences:com.apple.SystemProfiler.AboutExtension",
        "About",
        &[
            "about this mac",
            "version",
            "serial number",
            "memory",
            "chip",
        ],
    ),
    pane(
        "x-apple.systempreferences:com.apple.Software-Update-Settings.extension",
        "Software Update",
        &["update", "upgrade", "macos version"],
    ),
    pane(
        "x-apple.systempreferences:com.apple.settings.Storage",
        "Storage",
        &["disk space", "free space", "disk full"],
    ),
    pane(
        "x-apple.systempreferences:com.apple.AirDrop-Handoff-Settings.extension",
        "AirDrop & Continuity",
        &["airdrop", "handoff", "airplay receiver"],
    ),
    pane(
        "x-apple.systempreferences:com.apple.LoginItems-Settings.extension",
        "Login Items",
        &[
            "startup apps",
            "open at login",
            "background items",
            "extensions",
        ],
    ),
    pane(
        "x-apple.systempreferences:com.apple.Localization-Settings.extension",
        "Language & Region",
        &["locale", "translation", "number format", "temperature unit"],
    ),
    pane(
        "x-apple.systempreferences:com.apple.Date-Time-Settings.extension",
        "Date & Time",
        &["clock", "time zone", "24-hour"],
    ),
    pane(
        "x-apple.systempreferences:com.apple.Sharing-Settings.extension",
        "Sharing",
        &[
            "computer name",
            "file sharing",
            "screen sharing",
            "remote login",
        ],
    ),
    pane(
        "x-apple.systempreferences:com.apple.Appearance-Settings.extension",
        "Appearance",
        &[
            "dark mode",
            "light mode",
            "accent color",
            "theme",
            "scroll bars",
        ],
    ),
    pane(
        "x-apple.systempreferences:com.apple.Accessibility-Settings.extension",
        "Accessibility",
        &[
            "zoom",
            "voiceover",
            "reduce motion",
            "text size",
            "captions",
            "contrast",
        ],
    ),
    pane(
        "x-apple.systempreferences:com.apple.ControlCenter-Settings.extension",
        "Menu Bar",
        &["control center", "status icons"],
    ),
    pane(
        "x-apple.systempreferences:com.apple.Desktop-Settings.extension",
        "Desktop & Dock",
        &[
            "dock",
            "stage manager",
            "mission control",
            "hot corners",
            "widgets",
            "default browser",
        ],
    ),
    pane(
        "x-apple.systempreferences:com.apple.Displays-Settings.extension",
        "Displays",
        &[
            "screen",
            "monitor",
            "resolution",
            "brightness",
            "night shift",
            "refresh rate",
        ],
    ),
    pane(
        "x-apple.systempreferences:com.apple.Wallpaper-Settings.extension",
        "Wallpaper",
        &["background", "desktop picture", "screen saver"],
    ),
    pane(
        "x-apple.systempreferences:com.apple.Battery-Settings.extension",
        "Battery",
        &["power", "energy", "charging", "low power mode"],
    ),
    pane(
        "x-apple.systempreferences:com.apple.Lock-Screen-Settings.extension",
        "Lock Screen",
        &["screen timeout", "require password", "turn display off"],
    ),
    pane(
        "x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension",
        "Privacy & Security",
        &[
            "permissions",
            "camera",
            "microphone",
            "location",
            "full disk access",
            "filevault",
        ],
    ),
    pane(
        "x-apple.systempreferences:com.apple.Users-Groups-Settings.extension",
        "Users & Groups",
        &["accounts", "guest", "admin", "automatic login"],
    ),
    pane(
        "x-apple.systempreferences:com.apple.systempreferences.AppleIDSettings",
        "Apple Account",
        &["apple id", "icloud", "subscriptions"],
    ),
    pane(
        "x-apple.systempreferences:com.apple.Keyboard-Settings.extension",
        "Keyboard",
        &[
            "shortcuts",
            "input source",
            "key repeat",
            "dictation",
            "autocorrect",
        ],
    ),
    pane(
        "x-apple.systempreferences:com.apple.Mouse-Settings.extension",
        "Mouse",
        &["pointer", "tracking speed", "scroll direction"],
    ),
    pane(
        "x-apple.systempreferences:com.apple.Trackpad-Settings.extension",
        "Trackpad",
        &["touchpad", "gestures", "tap to click", "scroll direction"],
    ),
    pane(
        "x-apple.systempreferences:com.apple.Print-Scan-Settings.extension",
        "Printers & Scanners",
        &["printing", "print queue", "scan"],
    ),
];

#[cfg(target_os = "windows")]
const PANES: &[Pane] = &[
    pane("ms-settings:network-wifi", "Wi-Fi", &["wifi", "wireless"]),
    pane(
        "ms-settings:bluetooth",
        "Bluetooth & devices",
        &["pair", "headphones"],
    ),
    pane(
        "ms-settings:network-status",
        "Network & internet",
        &["ethernet", "dns", "ip address", "proxy"],
    ),
    pane(
        "ms-settings:network-vpn",
        "VPN",
        &["virtual private network"],
    ),
    pane(
        "ms-settings:notifications",
        "Notifications",
        &["alerts", "banners"],
    ),
    pane(
        "ms-settings:sound",
        "Sound",
        &[
            "volume",
            "audio",
            "speakers",
            "microphone",
            "output",
            "input",
            "mute",
        ],
    ),
    pane(
        "ms-settings:quiethours",
        "Focus",
        &["focus assist", "do not disturb"],
    ),
    pane(
        "ms-settings:display",
        "Display",
        &[
            "screen",
            "monitor",
            "resolution",
            "brightness",
            "scale",
            "refresh rate",
        ],
    ),
    pane(
        "ms-settings:nightlight",
        "Night light",
        &["blue light", "warm colors"],
    ),
    pane(
        "ms-settings:powersleep",
        "Power & battery",
        &["power & sleep", "energy", "charging", "screen timeout"],
    ),
    pane(
        "ms-settings:storagesense",
        "Storage",
        &["disk space", "free space", "disk full"],
    ),
    pane(
        "ms-settings:clipboard",
        "Clipboard",
        &["copy", "paste", "clipboard history"],
    ),
    pane(
        "ms-settings:about",
        "About",
        &["version", "computer name", "specs", "memory"],
    ),
    pane(
        "ms-settings:windowsupdate",
        "Windows Update",
        &["upgrade", "software update"],
    ),
    pane(
        "ms-settings:appsfeatures",
        "Installed apps",
        &["apps & features", "uninstall", "remove program"],
    ),
    pane(
        "ms-settings:defaultapps",
        "Default apps",
        &["default browser", "open with"],
    ),
    pane(
        "ms-settings:startupapps",
        "Startup",
        &["startup apps", "open at login", "autostart"],
    ),
    pane(
        "ms-settings:personalization",
        "Personalization",
        &["appearance", "theme"],
    ),
    pane(
        "ms-settings:personalization-background",
        "Background",
        &["wallpaper", "desktop picture"],
    ),
    pane(
        "ms-settings:colors",
        "Colors",
        &["dark mode", "light mode", "accent color", "transparency"],
    ),
    pane("ms-settings:lockscreen", "Lock screen", &["screen saver"]),
    pane(
        "ms-settings:taskbar",
        "Taskbar",
        &["system tray", "widgets"],
    ),
    pane(
        "ms-settings:mousetouchpad",
        "Mouse",
        &["pointer", "cursor speed", "scroll"],
    ),
    pane(
        "ms-settings:devices-touchpad",
        "Touchpad",
        &["trackpad", "gestures", "tap to click"],
    ),
    pane(
        "ms-settings:typing",
        "Typing",
        &["keyboard", "autocorrect", "spelling"],
    ),
    pane(
        "ms-settings:printers",
        "Printers & scanners",
        &["printing", "print queue", "scan"],
    ),
    pane(
        "ms-settings:dateandtime",
        "Date & time",
        &["clock", "time zone"],
    ),
    pane(
        "ms-settings:regionlanguage",
        "Language & region",
        &["locale", "number format", "keyboard layout"],
    ),
    pane(
        "ms-settings:signinoptions",
        "Sign-in options",
        &["password", "pin", "fingerprint", "windows hello"],
    ),
    pane(
        "ms-settings:otherusers",
        "Other users",
        &["accounts", "add user", "family"],
    ),
    pane(
        "ms-settings:easeofaccess-display",
        "Text size",
        &["accessibility", "ease of access", "bigger text"],
    ),
    pane(
        "ms-settings:privacy",
        "Privacy & security",
        &["permissions", "diagnostics"],
    ),
    pane(
        "ms-settings:windowsdefender",
        "Windows Security",
        &["antivirus", "virus", "firewall", "defender"],
    ),
];
