//! Hooks for scripts/perf-report.sh, scoped to --measure.
use anyhow::Result;
use gpui::{AsyncWindowContext, Window};
use std::time::Duration;
use tokio::sync::oneshot;

// The supervisor owns a private temporary parent for each launch pair.
// It moves the first run's closed data into the second empty throwaway
// directory before we open storage. The app never accepts a profile path.
pub fn pair(temp: tempfile::TempDir) -> Result<Option<tempfile::TempDir>> {
    match std::env::var("ZEPHIUM_MEASURE_PAIR").as_deref() {
        Ok("fresh") => {
            let _ = temp.keep();
            Ok(None)
        }
        Ok("warm") => {
            use std::io::Read;
            println!("MEASURE restore");
            let mut ack = [0];
            std::io::stdin().read_exact(&mut ack)?;
            anyhow::ensure!(ack == *b"+", "missing warm profile");
            Ok(Some(temp))
        }
        _ => Ok(Some(temp)),
    }
}

// Frame callbacks run before draw. The second follows the presentation
// requested by work_ready, when page policy has settled.
pub fn interactive(window: &Window) -> oneshot::Receiver<()> {
    let (tx, rx) = oneshot::channel();
    if std::env::var_os("ZEPHIUM_MEASURE_PAIR").is_none() {
        let _ = tx.send(());
        return rx;
    }
    window.on_next_frame(move |w, _| {
        w.on_next_frame(move |_, _| {
            println!("MEASURE interactive");
            let _ = tx.send(());
        });
    });
    rx
}

pub async fn idle(cx: &mut AsyncWindowContext) -> Result<()> {
    for _ in 0..2 {
        cx.background_executor()
            .timer(Duration::from_secs(60))
            .await;
        let draws = cx.update(|w, _| w.frame_duration_snapshot().draw_duration_histogram.len())?;
        println!("MEASURE draws {draws}");
    }
    Ok(())
}
