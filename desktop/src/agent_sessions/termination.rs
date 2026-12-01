use std::io;
use tauri::{AppHandle, Manager};
use zephium_app::Handle;

fn request(app: AppHandle, shell: Handle) {
    let coordinator = app.state::<crate::ShutdownCoordinator>().inner().clone();
    coordinator.request(app, shell);
}

#[cfg(target_os = "macos")]
fn termination_signal() -> io::Result<impl std::future::Future<Output = ()>> {
    use tokio::signal::unix::{signal, SignalKind};
    let mut term = signal(SignalKind::terminate())?;
    let mut interrupt = signal(SignalKind::interrupt())?;
    let mut hup = signal(SignalKind::hangup())?;
    Ok(async move {
        tokio::select! {
            _ = term.recv() => (),
            _ = interrupt.recv() => (),
            _ = hup.recv() => (),
        }
    })
}

#[cfg(target_os = "macos")]
pub(super) fn install(app: AppHandle, shell: Handle) -> io::Result<()> {
    let signal = termination_signal()?;
    tauri::async_runtime::spawn(async move {
        signal.await;
        request(app, shell);
    });
    Ok(())
}

#[cfg(windows)]
fn ends_console(event: u32) -> bool {
    use windows::Win32::System::Console::*;
    matches!(
        event,
        CTRL_CLOSE_EVENT
            | CTRL_LOGOFF_EVENT
            | CTRL_SHUTDOWN_EVENT
            | CTRL_C_EVENT
            | CTRL_BREAK_EVENT
    )
}

#[cfg(windows)]
pub(super) fn install(app: AppHandle, shell: Handle) -> io::Result<()> {
    use std::sync::{mpsc, OnceLock};
    use windows::core::BOOL;
    use windows::Win32::System::Console::*;
    static SEND: OnceLock<mpsc::SyncSender<()>> = OnceLock::new();
    unsafe extern "system" fn closed(event: u32) -> BOOL {
        if !ends_console(event) {
            return false.into();
        }
        if let Some(send) = SEND.get() {
            let _ = send.try_send(());
        }
        // Windows may terminate the process as soon as the callback returns.
        std::thread::sleep(std::time::Duration::from_secs(5));
        true.into()
    }
    if unsafe { GetConsoleProcessList(&mut [0]) } == 0 {
        return Ok(());
    }
    let (send, recv) = mpsc::sync_channel(1);
    SEND.set(send)
        .map_err(|_| io::Error::other("Console handler already installed"))?;
    std::thread::Builder::new()
        .name("agent-console-close".into())
        .spawn(move || {
            if recv.recv().is_ok() {
                request(app, shell);
            }
        })?;
    unsafe { SetConsoleCtrlHandler(Some(closed), true) }.map_err(io::Error::other)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(target_os = "macos")]
    #[test]
    fn termination_signals_notify_teardown() {
        const KEY: &str = "ZEPHIUM_FIXTURE_TERMINATION_SIGNAL";
        if let Ok(sig) = std::env::var(KEY) {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            rt.block_on(async {
                let notified = termination_signal().unwrap();
                assert_eq!(unsafe { libc::raise(sig.parse().unwrap()) }, 0);
                tokio::time::timeout(std::time::Duration::from_secs(2), notified)
                    .await
                    .unwrap();
            });
            return;
        }
        for sig in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
            let child = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "agent_sessions::termination::tests::termination_signals_notify_teardown",
                ])
                .env(KEY, sig.to_string())
                .output()
                .unwrap();
            assert!(
                child.status.success()
                    && String::from_utf8_lossy(&child.stdout).contains("1 passed"),
                "{child:?}"
            );
        }
    }

    #[cfg(windows)]
    #[test]
    fn console_termination_events_request_teardown() {
        use windows::Win32::System::Console::*;
        for event in [
            CTRL_CLOSE_EVENT,
            CTRL_LOGOFF_EVENT,
            CTRL_SHUTDOWN_EVENT,
            CTRL_C_EVENT,
            CTRL_BREAK_EVENT,
        ] {
            assert!(ends_console(event));
        }
        assert!(!ends_console(u32::MAX));
    }
}
