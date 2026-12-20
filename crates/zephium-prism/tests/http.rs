//! Prism through Zephium's adapter against a local range-capable server.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use zephium_core::ids::ProfileId;
use zephium_prism::{
    FileStart, MemoryStore, PrismJobView, PrismManager, PrismProxy, PrismSettings, PrismStatus,
    PrismStorePort,
};

const SIZE: usize = 24 * 1024 * 1024;

fn body() -> Arc<Vec<u8>> {
    let mut state: u32 = 0x1234_5678;
    Arc::new(
        (0..SIZE)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                (state & 0xff) as u8
            })
            .collect(),
    )
}

/// Serves `data` with `Range`, `ETag` and `Accept-Ranges`, slowly enough to
/// pause mid-transfer, and counts ranged requests.
async fn serve(data: Arc<Vec<u8>>, ranged: Arc<AtomicUsize>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        loop {
            let Ok((mut sock, _)) = listener.accept().await else {
                return;
            };
            let data = data.clone();
            let ranged = ranged.clone();
            tokio::spawn(async move {
                let mut buf = vec![0u8; 8192];
                let mut head = Vec::new();
                loop {
                    let Ok(n) = sock.read(&mut buf).await else {
                        return;
                    };
                    if n == 0 {
                        return;
                    }
                    head.extend_from_slice(&buf[..n]);
                    if head.windows(4).any(|w| w == b"\r\n\r\n") {
                        break;
                    }
                }
                let text = String::from_utf8_lossy(&head).to_ascii_lowercase();
                let range = text.lines().find_map(|l| l.strip_prefix("range: bytes="));
                let total = data.len();
                let (start, end, status) = match range {
                    Some(r) => {
                        ranged.fetch_add(1, Ordering::SeqCst);
                        let (a, b) = r.trim().split_once('-').unwrap_or(("0", ""));
                        let a: usize = a.parse().unwrap_or(0);
                        let b: usize = b.parse().map_or(total - 1, |b: usize| b.min(total - 1));
                        (a, b, "206 Partial Content")
                    }
                    None => (0, total - 1, "200 OK"),
                };
                let mut header = format!(
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\nETag: \"v1\"\r\nContent-Type: application/octet-stream\r\nConnection: close\r\n",
                    end + 1 - start
                );
                if range.is_some() {
                    header.push_str(&format!("Content-Range: bytes {start}-{end}/{total}\r\n"));
                }
                header.push_str("\r\n");
                if sock.write_all(header.as_bytes()).await.is_err() || text.starts_with("head") {
                    return;
                }
                for chunk in data[start..=end].chunks(64 * 1024) {
                    if sock.write_all(chunk).await.is_err() {
                        return;
                    }
                    tokio::time::sleep(Duration::from_millis(2)).await;
                }
            });
        }
    });
    format!("http://{addr}/file.bin")
}

fn sha256(bytes: &[u8]) -> String {
    // The helper Prism verifies its tools with.
    prism_video::tools::sha256_hex(bytes)
}

struct Harness {
    manager: PrismManager,
    store: Arc<MemoryStore>,
    views: Arc<Mutex<Vec<PrismJobView>>>,
}

fn harness(tools: &std::path::Path) -> Harness {
    let store = Arc::new(MemoryStore::default());
    let views = Arc::new(Mutex::new(Vec::new()));
    let sink_views = views.clone();
    let manager = PrismManager::new(
        tools.to_path_buf(),
        store.clone() as Arc<dyn PrismStorePort>,
        Arc::new(|_| PrismProxy::system()),
        Arc::new(move |v| sink_views.lock().unwrap().push(v)),
    );
    Harness {
        manager,
        store,
        views,
    }
}

async fn wait_for(
    manager: &PrismManager,
    profile: ProfileId,
    id: &str,
    want: PrismStatus,
) -> PrismJobView {
    for _ in 0..600 {
        if let Some(v) = manager.list(profile).into_iter().find(|v| v.id == id) {
            if v.status == want {
                return v;
            }
            assert!(
                v.status != PrismStatus::Failed || want == PrismStatus::Failed,
                "job failed: {:?}",
                v.error
            );
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("job never reached {want:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn multi_connection_download_resumes_after_pause_and_matches_sha256() {
    let data = body();
    let ranged = Arc::new(AtomicUsize::new(0));
    let url = serve(data.clone(), ranged.clone()).await;
    let dir = tempfile::tempdir().unwrap();
    let tools = tempfile::tempdir().unwrap();
    let h = harness(tools.path());
    let space = ProfileId::generate();
    let other = ProfileId::generate();
    assert!(h.manager.save_settings(space, PrismSettings::default()));

    let job = h
        .manager
        .start_file(
            space,
            FileStart {
                url: url.parse().unwrap(),
                dir: dir.path().to_path_buf(),
                file_name: Some("..\\..\\CON".into()),
                cookies: Some("session=secret-cookie".into()),
                referer: None,
                user_agent: None,
            },
        )
        .unwrap();
    assert_eq!(job.file_name, "_CON");

    // Pause once bytes flow, then resume from the checkpoint.
    for _ in 0..200 {
        let v = h
            .manager
            .list(space)
            .into_iter()
            .find(|v| v.id == job.id)
            .unwrap();
        if v.bytes_done > 0.0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    h.manager.pause(space, &job.id).unwrap();
    let paused = wait_for(&h.manager, space, &job.id, PrismStatus::Paused).await;
    assert!(paused.bytes_done < SIZE as f64, "paused after completion");
    let stored = h.store.list(space);
    assert!(stored[0].checkpoint.is_some(), "pause keeps a checkpoint");
    assert!(
        !stored[0]
            .checkpoint
            .as_deref()
            .unwrap_or_default()
            .contains("secret-cookie"),
        "checkpoints never hold cookies"
    );

    h.manager.resume(space, &job.id).unwrap();
    let done = wait_for(&h.manager, space, &job.id, PrismStatus::Completed).await;
    assert_eq!(done.bytes_done, SIZE as f64);
    let path = h.manager.completed_path(space, &job.id).unwrap();
    assert_eq!(sha256(&std::fs::read(&path).unwrap()), sha256(&data));
    assert!(
        ranged.load(Ordering::SeqCst) >= 2,
        "more than one ranged connection"
    );
    assert!(
        h.views
            .lock()
            .unwrap()
            .iter()
            .any(|v| v.active_connections > 1 || v.segments.len() > 1),
        "progress showed parallel segments"
    );

    // Space isolation: another Space sees nothing and cannot act on the job.
    assert!(h.manager.list(other).is_empty());
    assert!(h.manager.pause(other, &job.id).is_err());
    assert!(h.manager.remove(other, &job.id).is_err());
    assert!(h.store.list(other).is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn refused_inputs_never_queue() {
    let tools = tempfile::tempdir().unwrap();
    let h = harness(tools.path());
    let space = ProfileId::generate();
    for raw in ["file:///C:/Windows/win.ini", "https://u:p@e.com/a"] {
        let url: url::Url = raw.parse().unwrap();
        let refused = h.manager.start_file(
            space,
            FileStart {
                url,
                dir: tools.path().to_path_buf(),
                file_name: None,
                cookies: None,
                referer: None,
                user_agent: None,
            },
        );
        assert!(refused.is_err(), "{raw}");
    }
    assert!(h.manager.list(space).is_empty());
    let probe = h
        .manager
        .probe_media(space, "--exec=calc", None, None)
        .await;
    assert_eq!(
        probe.err().map(|f| f.reason),
        Some(zephium_prism::MediaRefusal::InvalidUrl)
    );
}
