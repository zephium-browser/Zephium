//! An offline pair of snapshots in the official store's v3 format. The
//! production reader still checks every object, descriptor and manifest.
use super::*;
use serde_json::json;
use std::io::{BufRead, BufReader};
use zephium_blocker::Sha256;

fn write_private(path: PathBuf, data: impl AsRef<[u8]>) -> Result<()> {
    use std::io::Write;
    let mut file = std::fs::OpenOptions::new();
    file.create(true).truncate(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        file.mode(0o600);
    }
    file.open(path)?.write_all(data.as_ref())?;
    Ok(())
}

pub(super) fn stage(root: PathBuf, current: &str, candidate: &str) -> Result<()> {
    ProfileDirectory::private(root.clone())?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_secs();
    let due = now + 86400;
    let catalog: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../assets/blocker-seed/v1/catalog.json"
    ))?;
    let lists = catalog["sources"].as_array().unwrap();
    // The store counts rules before the compiler evaluates conditions.
    // Keep one active padding rule per list for the navigation and page
    // matchers. The remaining padding need never compile on desktop.
    let mut padding = String::from("!#if env_mobile\n");
    for n in 1..1000 {
        padding.push_str(&format!("||padding{n}.test^\n"));
    }
    padding.push_str("!#endif\n");
    let comment = format!("! {}\n", "x".repeat(4096));
    let package = |revision: u64, rules: &str| -> Result<_> {
        let mut sources = Vec::new();
        let mut objects = Vec::new();
        for list in lists {
            let id = list["id"].as_str().unwrap();
            let file = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../assets/blocker-seed/v1")
                .join(format!("{id}.txt.gz"));
            let headers = BufReader::new(flate2::read::GzDecoder::new(std::fs::File::open(file)?));
            let mut text = String::new();
            for line in headers.lines().take(32) {
                let line = line?;
                if line.starts_with('[')
                    || line.starts_with("! Title: ")
                    || line.starts_with("! Homepage: ")
                {
                    text.push_str(&line);
                    text.push('\n');
                }
            }
            text.push_str(
                "! Version: 202609300001\n! Last modified: Wed, 30 Sep 2026 00:01:00 +0000\n",
            );
            if id == "easylist" {
                text.push_str(&format!("||doubleclick.com^\n{rules}\n"));
            } else if id == "easyprivacy" {
                text.push_str("||googletagmanager.com^\n");
            }
            text.push_str(&format!("||{id}.test^\n"));
            text.push_str(&padding);
            let count = text.lines().filter(|l| !l.starts_with(['!', '['])).count();
            let min_bytes = match id {
                "easylist" | "easyprivacy" => 256 * 1024,
                "ublock-filters" => 128 * 1024,
                _ => 32 * 1024,
            };
            while text.len() < min_bytes {
                text.push_str(&comment);
            }
            let hash = Sha256::digest(&text);
            let name = hash.iter().map(|b| format!("{b:02x}")).collect::<String>();
            write_private(root.join(format!("{name}.txt")), &text)?;
            objects.push((hash, text.len()));
            sources.push(
                json!({"id": id, "bytes": text.len(), "sha256":hash, "rules":count,
                "version":"202609300001","interval":86400}),
            );
        }
        let manifest = Sha256::digest(serde_json::to_vec(&(1, revision, now, &objects))?);
        Ok(
            json!({"sources": sources, "identity": {"revision": revision, "created_unix": now,
            "expires_unix": now + 7 * 86400,"manifest_sha256":manifest,"source_count":objects.len(),
            "source_bytes":objects.iter().map(|(_,n)| n).sum::<usize>()}}),
        )
    };
    let record = json!({"schema":3, "highest_revision":3,"jitter":0,"due":due,"failure_streak":0,
        "verification":0, "current":package(2,current)?, "candidate":package(3,candidate)?,
        "schedule":vec![json!({"due":due,"checked":now,"failure_streak":0}); lists.len()],
        "retained":[]});
    write_private(root.join("state.json"), serde_json::to_vec(&record)?)?;
    Ok(())
}

#[tokio::test]
async fn quit_during_native_validation_leaves_the_update_retryable() {
    let (dir, _root) = ProfileDirectory::throwaway_in(&std::env::current_dir().unwrap()).unwrap();
    stage(
        dir.path.join("blocker-official-v1"),
        "||old.invalid^",
        "||new.invalid^",
    )
    .unwrap();
    let (send, mut recv) = tokio::sync::mpsc::channel(1);
    let service = blocker_service::start_with_updates(
        &dir.path,
        Arc::new(move |_, done| send.try_send(done).unwrap()),
        None,
        None,
    )
    .unwrap();
    let id = ProfileId::generate();
    let initial = compile(
        id,
        ContentPolicyGeneration::new(1).unwrap(),
        &service,
        BlockerConfig::default(),
    )
    .await
    .unwrap();
    assert_eq!(service.maintain().candidate_revision, Some(3));
    let pending = tokio::time::timeout(Duration::from_secs(10), recv.recv())
        .await
        .unwrap()
        .unwrap();
    let start = Instant::now();
    assert_eq!(
        service.shutdown_until(start + Duration::from_millis(750)),
        BlockerShutdownOutcome::Clean
    );
    eprintln!("native validation shutdown {:?}", start.elapsed());
    drop(service);
    let (send, mut recv) = tokio::sync::mpsc::channel(1);
    let next = blocker_service::start_with_updates(
        &dir.path,
        Arc::new(move |_, done| send.try_send(done).unwrap()),
        None,
        None,
    )
    .unwrap();
    let status = next.maintain();
    assert_eq!(status.installed_revision, Some(2));
    assert_eq!(status.candidate_revision, Some(3));
    let restored = compile(
        id,
        ContentPolicyGeneration::new(1).unwrap(),
        &next,
        BlockerConfig::default(),
    )
    .await
    .unwrap();
    next.maintain();
    let _retry = tokio::time::timeout(Duration::from_secs(10), recv.recv())
        .await
        .unwrap()
        .unwrap();
    let marker = dir.path.join("blocker-official-v1/compiling");
    assert!(marker.is_file());
    pending.finish(ContentRuleValidationOutcome::Valid);
    assert!(
        marker.is_file(),
        "a late reply cleared the new session's marker"
    );
    assert_eq!(initial.digest(), restored.digest());
    assert!(restored.coverage().has_blocking_entries());
    assert_eq!(
        next.shutdown_until(Instant::now() + Duration::from_secs(2)),
        BlockerShutdownOutcome::Clean
    );
}
