//! One isolated process per mode. Both native hosts speak this bounded
//! protocol and pause at the same two checkpoints for process-family samples.
use super::{measure, valid_label};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const SITES: &str = include_str!("../../../scripts/blocker-lab/sites.txt");
const MODES: [&str; 3] = ["off", "on", "lite"];
const ID: &str = "ddkjiahejlhfcafbddmgiahcphecmpfh";
type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

fn build() -> Result<PathBuf> {
    let windows = cfg!(windows);
    let mut cargo = Command::new("cargo");
    if windows {
        cargo.args(["test", "--lib", "--features", "agentic-browser", "--no-run"]);
    } else {
        cargo.args(["build", "--example", "blocker_lab"]);
    }
    let built = cargo
        .args([
            "--locked",
            "-j",
            "3",
            "-p",
            "zephium-engine",
            "--message-format=json-render-diagnostics",
        ])
        .stderr(Stdio::inherit())
        .output()?;
    if built.status.success() {
        for line in built.stdout.split(|b| *b == b'\n') {
            let Ok(row) = serde_json::from_slice::<Value>(line) else {
                continue;
            };
            if row["target"]["name"]
                == if windows {
                    "zephium_engine"
                } else {
                    "blocker_lab"
                }
                && let Some(path) = row["executable"].as_str()
            {
                return Ok(path.into());
            }
        }
    }
    Err("could not build the native host".into())
}

fn package(path: &Path) -> Result<String> {
    if let Some(local) = std::env::var_os("LAB_CRX") {
        if fs::metadata(&local)?.len() > 64 * 1024 * 1024 {
            return Err("oversized extension".into());
        }
        fs::copy(local, path)?;
    } else {
        let url=format!("https://clients2.google.com/service/update2/crx?response=redirect&prodversion=152.0.0.0&acceptformat=crx3&x=id%3D{ID}%26installsource%3Dondemand%26uc");
        if !Command::new("curl")
            .args([
                "-q",
                "-fsSL",
                "--proto",
                "=https",
                "--max-filesize",
                "67108864",
                "--max-time",
                "90",
                "-o",
            ])
            .arg(path)
            .arg(url)
            .status()?
            .success()
        {
            return Err(
                "extension download failed. LAB_CRX can name an existing signed package".into(),
            );
        }
    }
    let mut hasher = Sha256::new();
    std::io::copy(&mut fs::File::open(path)?, &mut hasher)?;
    Ok(format!("{:x}", hasher.finalize()))
}

// Serve only three fixed responses. No file serving or page-controlled output.
fn control() -> Result<u16> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let port = listener.local_addr()?.port();
    thread::spawn(move || {
        for mut socket in listener.incoming().take(64).flatten() {
            let timeout = Some(Duration::from_secs(2));
            if socket.set_read_timeout(timeout).is_err()
                || socket.set_write_timeout(timeout).is_err()
            {
                continue;
            }
            let mut line = String::new();
            if BufReader::new(&socket)
                .take(1024)
                .read_line(&mut line)
                .is_err()
            {
                continue;
            }
            let (kind, body) = match line.split_whitespace().nth(1) {
                Some("/control") => (
                    "text/html",
                    "<!doctype html><script src=/ok.js></script><script src=/ads/cbr.js></script>",
                ),
                Some("/ok.js") => ("text/javascript", "window.useful=1;"),
                Some("/ads/cbr.js") => ("text/javascript", "window.ad=1;"),
                _ => continue,
            };
            let _=write!(socket,"HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nCache-Control: no-store\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",body.len());
        }
    });
    Ok(port)
}

fn worker(bin: &Path, mode: &str, ids: &[&str], out: &Path, port: u16) -> Result<()> {
    let mut cmd = if cfg!(windows) {
        let mut cmd = Command::new(bin);
        cmd.args([
            "blocker_comparison",
            "--ignored",
            "--nocapture",
            "--test-threads=1",
        ]);
        cmd
    } else {
        let mut cmd = Command::new("/usr/bin/sandbox-exec");
        cmd.args(["-p", crate::webext_suite::KEYCHAIN_REFUSED])
            .arg(bin);
        cmd
    };
    let scratch = tempfile::tempdir_in(out)?;
    let mut child = cmd
        .env("LAB_MODE", mode)
        .env("LAB_OUT", out)
        .env("LAB_PORT", port.to_string())
        .env("LAB_CASES", ids.join(","))
        .env_remove("LAB_COMPILE_ONLY")
        .env("TMPDIR", scratch.path())
        .env("TMP", scratch.path())
        .env("TEMP", scratch.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut input = child.stdin.take().unwrap();
    let output = child.stdout.take().unwrap();
    let (tx, rx) = std::sync::mpsc::sync_channel(8);
    thread::spawn(move || {
        for line in BufReader::new(output)
            .take(1024 * 1024)
            .lines()
            .map_while(std::result::Result::ok)
        {
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    let result = (|| -> Result<()> {
        let mut setup = json!({});
        let mut checked = false;
        let mut file = fs::File::create(out.join(format!("{mode}.jsonl")))?;
        for id in ids {
            let deadline = Instant::now() + Duration::from_secs(180);
            loop {
                let line = rx.recv_timeout(deadline.saturating_duration_since(Instant::now()))?;
                if line == "CONTROL ok" {
                    checked = true;
                }
                if let Some((key, value)) = line.split_once(' ')
                    && matches!(key, "RECORD" | "COMPILE" | "NATIVE")
                {
                    setup[key] = json!(value.parse::<u64>()?);
                }
                if line == format!("START {id}") {
                    break;
                }
            }
            if !checked {
                return Err("no network control".into());
            }
            let before = measure::sample(child.id()).ok();
            input.write_all(&[1])?;
            let start = Instant::now();
            let line = rx.recv_timeout(Duration::from_secs(65))?;
            let elapsed = start.elapsed().as_millis();
            let after = measure::sample(child.id()).ok();
            input.write_all(&[1])?;
            let mut row: Value = serde_json::from_str(
                line.strip_prefix(&format!("RESULT {id} "))
                    .ok_or("missing measurement")?,
            )?;
            let refused = rx.recv_timeout(Duration::from_secs(10))?;
            row["refused"] = json!(refused
                .strip_prefix(&format!("REFUSED {id} "))
                .ok_or("missing navigation count")?
                .parse::<u32>()?);
            row["site"] = json!(id);
            row["mode"] = json!(mode);
            row["elapsed"] = json!(elapsed);
            if let (Some(a), Some(b)) = (before, after)
                && b.processes() > 1
            {
                row["cpuMs"] = json!(b.cpu_ms_since(&a).round() as u64);
                row["memoryMiB"] = json!(b.footprint_bytes.div_ceil(1024 * 1024));
                row["processes"] = json!(b.processes());
            }
            writeln!(file, "{row}")?;
            println!("{mode:4} {id}  {elapsed} ms");
        }
        fs::write(
            out.join(format!("{mode}-setup.json")),
            serde_json::to_vec(&setup)?,
        )?;
        let deadline = Instant::now() + Duration::from_secs(15);
        while Instant::now() < deadline {
            if let Some(status) = child.try_wait()? {
                return if status.success() {
                    Ok(())
                } else {
                    Err("native teardown failed".into())
                };
            }
            thread::sleep(Duration::from_millis(50));
        }
        Err("native teardown timed out".into())
    })();
    if child.try_wait()?.is_none() {
        let _ = child.kill();
        let _ = child.wait();
    }
    result
}

pub(crate) fn run(args: &[String]) -> Result<()> {
    let mut jobs = 3;
    let mut ids: Vec<_> = SITES
        .lines()
        .filter_map(|line| line.split_once(' ').map(|p| p.0))
        .collect();
    let mut args = args.iter();
    while let Some(flag) = args.next() {
        match flag.as_str() {
            "--only" => {
                let names: Vec<_> = args.next().ok_or("missing sites")?.split(',').collect();
                ids.retain(|name| names.contains(name));
                if names.len() != ids.len() {
                    return Err("unknown or duplicate site".into());
                }
            }
            "--jobs" => jobs = args.next().ok_or("missing jobs")?.parse::<usize>()?,
            _ => {
                return Err("usage: cargo xtask blocker-lab [--only cnn,bbc] [--jobs 1..3]".into())
            }
        }
    }
    if !(1..=3).contains(&jobs) || ids.is_empty() || !ids.iter().all(|id| valid_label(id)) {
        return Err("invalid workload".into());
    }
    if cfg!(target_os = "macos") {
        crate::blocker_prune::host_floor()?;
        if !Command::new("/usr/bin/sandbox-exec")
            .args(["-p", crate::webext_suite::KEYCHAIN_REFUSED, "/usr/bin/true"])
            .status()?
            .success()
        {
            return Err("Keychain isolation unavailable. No page opened".into());
        }
    } else if !cfg!(windows) {
        return Err("requires macOS or Windows".into());
    }
    let bin = build()?;
    let target = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("target/blocker-lab");
    fs::create_dir_all(&target)?;
    let mut builder = tempfile::Builder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(fs::Permissions::from_mode(0o700));
    }
    let out = builder.prefix("run-").tempdir_in(target)?.keep();
    println!("Evidence in {}", out.display());
    let hash = package(&out.join("lite.crx"))?;
    let revision = Command::new("git").args(["rev-parse", "HEAD"]).output()?;
    let catalog: Value =
        serde_json::from_str(include_str!("../../../assets/blocker-seed/v1/catalog.json"))?;
    let metadata = json!({
        "revision":String::from_utf8_lossy(&revision.stdout).trim(),
        "seed":catalog["revision"], "liteSha256":hash, "os":std::env::consts::OS,
        "sites":ids, "jobs":jobs
    });
    fs::write(out.join("run.json"), serde_json::to_vec_pretty(&metadata)?)?;
    let port = control()?;
    let mut failed = false;
    for modes in MODES.chunks(jobs) {
        thread::scope(|scope| {
            let workers: Vec<_> = modes
                .iter()
                .map(|mode| (*mode, scope.spawn(|| worker(&bin, mode, &ids, &out, port))))
                .collect();
            for (mode, worker) in workers {
                match worker.join() {
                    Ok(Ok(())) => (),
                    Ok(Err(e)) => {
                        failed = true;
                        eprintln!("{mode} failed ({e}). Check the control and partial rows.")
                    }
                    Err(_) => {
                        failed = true;
                        eprintln!("{mode} stopped");
                    }
                }
            }
        });
    }
    let mut rows = Vec::new();
    for mode in MODES {
        let path = out.join(format!("{mode}.jsonl"));
        if path.exists() {
            for line in BufReader::new(fs::File::open(path)?).lines() {
                rows.push(serde_json::from_str::<Value>(&line?)?);
            }
        }
    }
    report(&out, &ids, &rows)?;
    if failed || rows.len() != 3 * ids.len() || rows.iter().any(|r| issue(r).is_some()) {
        return Err("incomplete visits. See the evidence table".into());
    }
    Ok(())
}

fn issue(row: &Value) -> Option<&'static str> {
    if row["load"].is_null() {
        return Some("No load event");
    }
    if row["status"].as_u64().is_some_and(|s| s >= 400) {
        return Some("HTTP error");
    }
    if row["consentHost"] == 1 {
        return Some("Consent page");
    }
    if row["mode"] == "on" && row["styled"] != true {
        return Some("Style delivery failed");
    }
    if row["first"] != true || row["second"] != true {
        return Some("Missing capture");
    }
    if row["site"]
        .as_str()
        .is_some_and(|id| id.starts_with("watch-"))
        && (row["watch"] != 1 || row["content"].is_null())
    {
        return Some("No content frame");
    }
    if row["seek"] == 1 && row["resumed"] != 1 {
        return Some("Seek stalled");
    }
    if row["overflow"] != 0 {
        return Some("Timing overflow");
    }
    if row["memoryMiB"].is_null() {
        return Some("No family sample");
    }
    None
}

fn report(dir: &Path, ids: &[&str], rows: &[Value]) -> Result<()> {
    let mut table = fs::File::create(dir.join("summary.md"))?;
    writeln!(table,"# Protection comparison\n\nAd responses and transfer bytes are lower bounds. A dash means unavailable. Inspect both captures for ads, whitespace, walls and broken content.\n")?;
    writeln!(table,"|Site|Mode|Visit|Ad responses|Opaque ad entries|Slot candidates|Empty candidates|Console errors|JS errors|Paint ms|FCP ms|Idle ms|Bytes|CPU ms|MiB|First frame ms|Content ms|Pre|Mid|")?;
    writeln!(table, "|{}", "---|".repeat(19))?;
    let mut review = fs::File::create(dir.join("review.csv"))?;
    writeln!(
        review,
        "site,mode,visible_ads,empty_slots,layout_broken,consent_wall,blocker_warning,notes"
    )?;
    for id in ids {
        for mode in MODES {
            let row = rows.iter().find(|r| r["site"] == *id && r["mode"] == mode);
            let mut cells = Vec::new();
            for key in [
                "ads",
                "unknownAds",
                "boxes",
                "empty",
                "consoleErrors",
                "errors",
                "paint",
                "fcp",
                "idle",
                "bytes",
                "cpuMs",
                "memoryMiB",
                "motion",
                "content",
                "pre",
                "mid",
            ] {
                let value = row
                    .filter(|r| !matches!(key, "pre" | "mid") || r["watch"] == 1)
                    .and_then(|r| r[key].as_u64())
                    .map_or_else(|| "–".to_owned(), |v| v.to_string());
                cells.push(value);
            }
            let mut captures = mode.to_owned();
            let mut state = "Missing".to_owned();
            if let Some(row) = row {
                if row["first"] == true {
                    captures = format!("[{mode}]({mode}/{id}.png)")
                }
                if row["second"] == true {
                    captures.push_str(&format!(" · [end]({mode}/{id}-end.png)"))
                }
                state = issue(row).unwrap_or("Review").to_owned();
                if row["hidden"] == 1 {
                    state.push_str(" · hidden")
                }
                if let Some(n) = row["refused"].as_u64().filter(|n| *n > 0) {
                    state.push_str(&format!(" · {n} refused"))
                }
            }
            writeln!(table, "|{id}|{captures}|{state}|{}|", cells.join("|"))?;
            writeln!(review, "{id},{mode},,,,,,")?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn missing_video_and_missing_mode_are_never_reported_as_clean() {
        let dir = tempfile::tempdir().unwrap();
        let row = json!({"site":"watch-long","mode":"off","first":true,"second":true,"load":322,"watch":1,"motion":410,"content":null,"pre":1});
        report(dir.path(), &["watch-long"], &[row]).unwrap();
        let table = fs::read_to_string(dir.path().join("summary.md")).unwrap();
        assert!(table.contains("No content frame"));
        assert!(table.contains("|lite|Missing|–|"));
        assert!(!table.contains("lite/watch-long.png"));
    }
}
