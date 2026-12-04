//! Opt-in captures from the QA fixture server. One writer and one waiting record.
use std::path::{Path, PathBuf};
use std::sync::mpsc;

const KEEP: usize = 20;
type Capture = (zephium_agentic::DailyApp, serde_json::Value);

fn offer(writer: &mpsc::SyncSender<Capture>, capture: Capture) {
    let _ = writer.try_send(capture);
}

fn fixture_port() -> Option<std::num::NonZeroU16> {
    std::env::var("ZEPHIUM_QA_CAPTURE_FIXTURE_PORT")
        .ok()?
        .parse()
        .ok()
}

pub(crate) fn admits_fixture(url: &tauri::Url) -> bool {
    fixture_port().is_some_and(|port| zephium_agentic::fixture_document(port.get(), url).is_some())
}

pub(crate) fn install(app: &tauri::AppHandle) {
    use tauri::Manager;
    let Some(port) = fixture_port() else {
        return;
    };
    let Ok(directory) = app.path().app_data_dir() else {
        return;
    };
    let directory = directory.join("captures").join("fixtures");
    let (writer, pending) = mpsc::sync_channel::<Capture>(1);
    if std::thread::Builder::new()
        .name("qa-fixture-capture".into())
        .spawn(move || {
            for (app, snapshot) in pending {
                let millis = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_millis() as u64;
                let path = directory.join(format!("{}-fixture-{millis}.json", app.name()));
                let record =
                    serde_json::json!({"app":app.name(),"captured_at":millis,"snapshot":snapshot});
                let _ = write(&directory, &path, &record);
            }
        })
        .is_ok()
    {
        zephium_agentic::capture_app_views(port, move |app, snapshot| {
            offer(&writer, (app, snapshot));
        });
    }
}

fn write(directory: &Path, path: &Path, record: &serde_json::Value) -> std::io::Result<()> {
    std::fs::create_dir_all(directory)?;
    let mut options = std::fs::OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    serde_json::to_writer_pretty(options.open(path)?, record)?;
    prune(directory)
}

/// Keeps the newest captures by the time in their names.
fn prune(directory: &Path) -> std::io::Result<()> {
    let mut kept: Vec<(u128, PathBuf)> = std::fs::read_dir(directory)?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter_map(|path| {
            let stem = path.file_stem()?.to_str()?;
            let millis = stem.rsplit('-').next()?.parse().ok()?;
            (path.extension()? == "json").then_some((millis, path))
        })
        .collect();
    kept.sort_unstable_by_key(|(millis, _)| std::cmp::Reverse(*millis));
    for (_, path) in kept.into_iter().skip(KEEP) {
        std::fs::remove_file(path)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stalled_writer_keeps_only_one_pending_fixture() {
        let (writer, pending) = mpsc::sync_channel(1);
        for n in 0..10 {
            offer(
                &writer,
                (zephium_agentic::DailyApp::Slack, serde_json::json!(n)),
            );
        }
        assert_eq!(pending.try_recv().unwrap().1, serde_json::json!(0));
        assert!(pending.try_recv().is_err());
    }

    #[test]
    fn only_the_newest_captures_stay() {
        let directory = tempfile::tempdir().unwrap();
        for at in 0..25_u32 {
            std::fs::write(
                directory.path().join(format!("slack-channel-{at}.json")),
                "{}",
            )
            .unwrap();
        }
        prune(directory.path()).unwrap();
        let mut left: Vec<String> = std::fs::read_dir(directory.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        left.sort();
        assert_eq!(left.len(), KEEP);
        assert!(!left.contains(&"slack-channel-4.json".to_owned()));
        assert!(left.contains(&"slack-channel-5.json".to_owned()));
    }
}
