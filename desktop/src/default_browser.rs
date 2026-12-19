//! Whether Zephium is the default browser, and asking to become it. Each
//! platform keeps the decision with the person: macOS confirms, Windows only
//! opens its Settings, Linux follows the desktop's own setting. The answer is
//! always read back rather than assumed.

use super::*;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "windows")]
pub(crate) mod windows;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, specta::Type, PartialEq, Eq)]
pub(crate) struct DefaultBrowserStatus {
    pub(crate) is_default: bool,
    /// Whether asking can do anything here. False for a development build,
    /// which the system cannot register.
    pub(crate) can_request: bool,
}

fn status() -> DefaultBrowserStatus {
    #[cfg(target_os = "macos")]
    return DefaultBrowserStatus {
        is_default: macos::is_default(),
        can_request: macos::can_request(),
    };
    #[cfg(target_os = "windows")]
    return DefaultBrowserStatus {
        is_default: windows::is_default(),
        can_request: true,
    };
    #[cfg(target_os = "linux")]
    return DefaultBrowserStatus {
        is_default: linux::is_default(),
        can_request: linux::can_request(),
    };
    #[allow(unreachable_code)]
    DefaultBrowserStatus {
        is_default: false,
        can_request: false,
    }
}

#[cfg(any(target_os = "windows", test))]
struct RegistrationRepair(tokio::sync::watch::Receiver<()>);

#[cfg(any(target_os = "windows", test))]
impl RegistrationRepair {
    fn start(repair: impl FnOnce() + Send + 'static) -> Self {
        let (completed, pending) = tokio::sync::watch::channel(());
        tauri::async_runtime::spawn_blocking(move || {
            repair();
            drop(completed);
        });
        Self(pending)
    }

    async fn read_status(
        &self,
        read: impl std::future::Future<Output = DefaultBrowserStatus>,
    ) -> DefaultBrowserStatus {
        // The channel closes when the repair worker finishes.
        let _ = self.0.clone().changed().await;
        read.await
    }
}

#[cfg(target_os = "windows")]
fn registration_repair() -> &'static RegistrationRepair {
    static REPAIR: std::sync::OnceLock<RegistrationRepair> = std::sync::OnceLock::new();
    REPAIR.get_or_init(|| RegistrationRepair::start(windows::repair))
}

/// Puts back what a link needs to reach this install when the person's
/// choice of Zephium has outlived it; off the main thread, since it walks
/// the registry.
pub(crate) fn restore_registration() {
    #[cfg(target_os = "windows")]
    registration_repair();
}

async fn read_status() -> DefaultBrowserStatus {
    #[cfg(target_os = "windows")]
    return registration_repair()
        .read_status(read_status_on_worker())
        .await;
    #[cfg(not(target_os = "windows"))]
    read_status_on_worker().await
}

/// Reading the answer can mean a registry walk or a child process, so it never
/// runs on the thread that serves the window.
async fn read_status_on_worker() -> DefaultBrowserStatus {
    tauri::async_runtime::spawn_blocking(status)
        .await
        .unwrap_or(DefaultBrowserStatus {
            is_default: false,
            can_request: false,
        })
}

#[tauri::command]
#[specta::specta]
pub(crate) async fn default_browser_status(caller: WebviewWindow) -> Option<DefaultBrowserStatus> {
    if !authorize(&caller, CallerPolicy::Main, "default_browser_status") {
        return None;
    }
    Some(read_status().await)
}

/// Asks the system to make Zephium the default browser, then reports what is
/// true afterwards. On Windows the answer arrives later, from Settings; chrome
/// reads the status again when the window regains focus.
#[tauri::command]
#[specta::specta]
pub(crate) async fn default_browser_request(caller: WebviewWindow) -> Option<DefaultBrowserStatus> {
    if !authorize(&caller, CallerPolicy::Main, "default_browser_request") {
        return None;
    }
    static ASKING: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
    let Ok(_permit) = ASKING.try_acquire() else {
        return Some(read_status().await);
    };
    #[cfg(target_os = "macos")]
    {
        let (answered, answer) = tokio::sync::oneshot::channel();
        macos::request(Box::new(move || {
            let _ = answered.send(());
        }));
        // The person may leave the system prompt open; whatever is true by
        // then is reported, and focus brings a later answer back.
        let _ = tokio::time::timeout(std::time::Duration::from_secs(120), answer).await;
    }
    #[cfg(target_os = "windows")]
    {
        let _ = tauri::async_runtime::spawn_blocking(|| {
            if windows::register() {
                windows::open_settings();
            }
        })
        .await;
    }
    #[cfg(target_os = "linux")]
    {
        let _ = tauri::async_runtime::spawn_blocking(linux::request).await;
    }
    Some(read_status().await)
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_lite::future::poll_once;

    #[tokio::test]
    async fn a_status_read_during_repair_reports_the_repaired_state() {
        let (started, repairing) = tokio::sync::oneshot::channel();
        let (finish, release) = tokio::sync::oneshot::channel();
        let repaired = Arc::new(AtomicBool::new(false));
        let repair = RegistrationRepair::start({
            let repaired = Arc::clone(&repaired);
            move || {
                started.send(()).unwrap();
                release.blocking_recv().unwrap();
                repaired.store(true, Ordering::Relaxed);
            }
        });
        repairing.await.unwrap();

        let read = async {
            DefaultBrowserStatus {
                is_default: repaired.load(Ordering::Relaxed),
                can_request: true,
            }
        };
        let mut status = std::pin::pin!(repair.read_status(read));
        assert!(poll_once(status.as_mut()).await.is_none());

        finish.send(()).unwrap();
        assert!(status.await.is_default);
    }
}
