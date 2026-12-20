use super::*;

#[cfg(target_os = "macos")]
pub(super) async fn battery() -> bool {
    let mut command = tokio::process::Command::new("/usr/bin/pmset");
    let Ok(Ok(output)) = tokio::time::timeout(
        Duration::from_secs(3),
        command.args(["-g", "batt"]).kill_on_drop(true).output(),
    )
    .await
    else {
        return true;
    };
    let text = String::from_utf8_lossy(&output.stdout);
    text.contains("Battery Power")
        && text
            .split_whitespace()
            .find_map(|s| s.split_once('%')?.0.parse::<u8>().ok())
            .is_none_or(|n| n < 20)
}
#[cfg(windows)]
pub(super) async fn battery() -> bool {
    #[repr(C)]
    #[derive(Default)]
    struct Status {
        ac: u8,
        flag: u8,
        percent: u8,
        saver: u8,
        left: u32,
        full: u32,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetSystemPowerStatus(status: *mut Status) -> i32;
    }
    let mut status = Status::default();
    // SAFETY: the OS synchronously fills a local SYSTEM_POWER_STATUS.
    (unsafe { GetSystemPowerStatus(&mut status) } == 0) || status.ac == 0 && status.percent < 20
}

pub(super) async fn notify() {
    #[cfg(target_os = "macos")]
    let mut command = {
        let mut c = tokio::process::Command::new("/usr/bin/osascript");
        c.args(["-e",r#"display notification "An urgent watch changed. Open Needs you for details." with title "Zephium""#]);
        c
    };
    #[cfg(windows)]
    let mut command = {
        let Ok(root) = std::env::var("SystemRoot") else {
            return;
        };
        let mut c = tokio::process::Command::new(
            std::path::Path::new(&root).join(r"System32\WindowsPowerShell\v1.0\powershell.exe"),
        );
        c.creation_flags(0x08000000).args(["-NoProfile","-NonInteractive","-Command",r#"
        [Windows.UI.Notifications.ToastNotificationManager,Windows.UI.Notifications,ContentType=WindowsRuntime] > $null
        $doc=New-Object Windows.Data.Xml.Dom.XmlDocument
        $doc.LoadXml('<toast><visual><binding template="ToastGeneric"><text>Zephium</text><text>An urgent watch changed. Open Needs you for details.</text></binding></visual></toast>')
        [Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier('Zephium').Show([Windows.UI.Notifications.ToastNotification]::new($doc))"#]);
        c
    };
    let _ = tokio::time::timeout(Duration::from_secs(5), command.kill_on_drop(true).output()).await;
}

// Shared by profiles. The read deadline is shorter than the site slot.
pub(super) async fn reserve(row: &Watching) {
    use std::{
        collections::HashMap,
        sync::{LazyLock, Mutex},
        time::Instant,
    };
    static SITES: LazyLock<Mutex<HashMap<String, Instant>>> = LazyLock::new(Default::default);
    let url = match &row.target {
        Target::Price { url, .. } => url,
        Target::Place(w) => &w.at.url,
        Target::Search { .. } => return,
    };
    let Some(host) =
        zephium_product::sites::site_of(url).or_else(|| zephium_product::sites::host_of(url))
    else {
        return;
    };
    loop {
        let wait = {
            let mut sites = SITES.lock().unwrap_or_else(|e| e.into_inner());
            let now = Instant::now();
            sites.retain(|_, until| *until > now);
            if let Some(until) = sites.get(&host) {
                *until - now
            } else if sites.len() >= 256 {
                Duration::from_secs(5)
            } else {
                sites.insert(host, now + Duration::from_secs(60));
                return;
            }
        };
        tokio::time::sleep(wait).await;
    }
}
