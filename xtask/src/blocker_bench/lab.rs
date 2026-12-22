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

fn build(release: bool) -> Result<PathBuf> {
    let windows = cfg!(windows);
    let mut cargo = Command::new("cargo");
    if windows {
        cargo.args(["test", "--lib", "--features", "agentic-browser", "--no-run"]);
    } else {
        cargo.args(["build", "--example", "blocker_lab"]);
    }
    if release {
        cargo.arg("--release");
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
                if release
                    && row["profile"]["opt_level"]
                        .as_str()
                        .is_none_or(|opt| opt == "0")
                {
                    return Err("unoptimised comparison host".into());
                }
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

// Something for every layer to act on: a list rule's script, generic and
// site hiding, a late element, a scriptlet's value and a consent notice.
const CONTROL_PAGE: &str = "<!doctype html><meta charset=utf-8><body>\
<script src=/ok.js></script><script src=/ads/cbr.js></script>\
<script>var n=0;(function f(){window.zlabFrames=++n;if(n<60)requestAnimationFrame(f)})()</script>\
<div class=ad-slot>generic</div><div class=zlab-specific>specific</div>\
<script>setTimeout(function(){var d=document.createElement('div');d.className='ad-unit';\
d.textContent='late';document.body.appendChild(d)},400)</script>\
<div id=cookie-notice role=dialog><p>We use cookies.</p>\
<button onclick=\"window.zlabChoice='accept'\">Accept all</button>\
<button onclick=\"window.zlabChoice='reject'\">Reject all</button></div>";

// Serve only three fixed responses. No file serving or page-controlled output.
fn control() -> Result<u16> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let port = listener.local_addr()?.port();
    thread::spawn(move || {
        for mut socket in listener.incoming().take(4096).flatten() {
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
                Some("/control") => ("text/html", CONTROL_PAGE),
                Some("/ok.js") => ("text/javascript", "window.useful=1;"),
                Some("/ads/cbr.js") => ("text/javascript", "window.ad=1;"),
                _ => continue,
            };
            let _=write!(socket,"HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nCache-Control: no-store\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",body.len());
        }
    });
    Ok(port)
}

// The native host under the keychain refusal, its error output kept.
fn host(bin: &Path, mode: &str, out: &Path, scratch: &Path) -> Result<Command> {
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
    let log = fs::File::options()
        .create(true)
        .append(true)
        .open(out.join(format!("{mode}.stderr.log")))?;
    cmd.env("LAB_MODE", mode)
        .env("LAB_OUT", out)
        .env("TMPDIR", scratch)
        .env("TMP", scratch)
        .env("TEMP", scratch)
        .stderr(log);
    Ok(cmd)
}

// Compiles the lists in a process of their own, so no measured process holds
// the compiler's memory or spends its time.
fn prepare(bin: &Path, out: &Path) -> Result<()> {
    let scratch = tempfile::tempdir_in(out)?;
    let done = host(bin, "prepare", out, scratch.path())?.output()?;
    let mut setup = json!({});
    for line in String::from_utf8_lossy(&done.stdout).lines() {
        if let Some((key, value)) = line.split_once(' ')
            && matches!(key, "RECORD" | "COMPILE" | "NATIVE")
        {
            setup[key] = json!(value.parse::<u64>()?);
        }
    }
    fs::write(out.join("prepare-setup.json"), serde_json::to_vec(&setup)?)?;
    if done.status.success() {
        Ok(())
    } else {
        Err("could not prepare the lists. See prepare.stderr.log".into())
    }
}

// Appends a row per finished visit. An error leaves `ids` at the visit that
// failed, so the caller can carry on after it in a fresh process.
fn worker(
    bin: &Path,
    mode: &str,
    ids: &mut &[String],
    out: &Path,
    port: u16,
    reached: &mut bool,
) -> Result<()> {
    let scratch = tempfile::tempdir_in(out)?;
    let mut child = host(bin, mode, out, scratch.path())?
        .env("LAB_PORT", port.to_string())
        .env("LAB_CASES", ids.join(","))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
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
        let mut file = fs::File::options()
            .create(true)
            .append(true)
            .open(out.join(format!("{mode}.jsonl")))?;
        while let Some(id) = ids.first() {
            let deadline = Instant::now() + Duration::from_secs(240);
            loop {
                let line = rx.recv_timeout(deadline.saturating_duration_since(Instant::now()))?;
                if line == "CONTROL ok" {
                    checked = true;
                    fs::write(
                        out.join(format!("{mode}-setup.json")),
                        serde_json::to_vec(&setup)?,
                    )?;
                }
                if let Some(proof) = line.strip_prefix("PROOF ") {
                    setup["proof"] = serde_json::from_str(proof)?;
                }
                if let Some((key, value)) = line.split_once(' ')
                    && matches!(key, "LOAD" | "READY")
                {
                    setup[key] = json!(value.parse::<u64>()?);
                }
                if line == format!("START {id}") {
                    *reached = true;
                    break;
                }
            }
            if !checked {
                return Err("no control".into());
            }
            let before = measure::sample(child.id()).ok();
            input.write_all(&[1])?;
            let start = Instant::now();
            let line = rx.recv_timeout(Duration::from_secs(75))?;
            let elapsed = start.elapsed().as_millis();
            let after = measure::sample(child.id()).ok();
            input.write_all(&[1])?;
            let mut row: Value = serde_json::from_str(
                line.strip_prefix(&format!("RESULT {id} "))
                    .ok_or("missing measurement")?,
            )?;
            let ended = rx.recv_timeout(Duration::from_secs(10))?;
            let (refused, crashed) = ended
                .strip_prefix(&format!("REFUSED {id} "))
                .and_then(|s| s.split_once(' '))
                .ok_or("missing navigation count")?;
            row["refused"] = json!(refused.parse::<u32>()?);
            row["crashed"] = json!(crashed.parse::<u32>()?);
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
            *ids = &ids[1..];
            *reached = false;
        }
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

fn visit_all(bin: &Path, mode: &str, ids: &[String], out: &Path, port: u16) -> bool {
    let mut left = ids;
    let mut clean = true;
    for _ in 0..4 {
        let mut reached = false;
        match worker(bin, mode, &mut left, out, port, &mut reached) {
            Ok(()) => return clean,
            Err(error) => {
                clean = false;
                let at = left.first().map_or("teardown", String::as_str);
                eprintln!("{mode} failed at {at} ({error}). See {mode}.stderr.log");
                // A process that failed before the visit began is started
                // again for the same case.
                if reached || left.is_empty() {
                    left = left.get(1..).unwrap_or_default();
                }
                if left.is_empty() {
                    return false;
                }
            }
        }
    }
    false
}

pub(crate) fn run(args: &[String]) -> Result<()> {
    let mut jobs = 3;
    let mut repeat = 1;
    let mut release = false;
    let mut modes = MODES.to_vec();
    let mut ids: Vec<_> = SITES
        .lines()
        .filter_map(|line| line.split_once(' ').map(|p| p.0))
        .collect();
    let mut args = args.iter();
    while let Some(flag) = args.next() {
        match flag.as_str() {
            "--release" => release = true,
            "--only" => {
                let names: Vec<_> = args.next().ok_or("missing sites")?.split(',').collect();
                ids.retain(|name| names.contains(name));
                if names.len() != ids.len() {
                    return Err("unknown or duplicate site".into());
                }
            }
            "--modes" => {
                let names: Vec<_> = args.next().ok_or("missing modes")?.split(',').collect();
                modes.retain(|name| names.contains(name));
                if names.len() != modes.len() {
                    return Err("unknown or duplicate mode".into());
                }
            }
            "--jobs" => jobs = args.next().ok_or("missing jobs")?.parse::<usize>()?,
            "--repeat" => repeat = args.next().ok_or("missing count")?.parse::<usize>()?,
            _ => {
                return Err(
                    "usage: cargo xtask blocker-lab [--release] [--only cnn,bbc] \
                    [--modes off,on,lite] [--jobs 1..3] [--repeat 1..3]"
                        .into(),
                )
            }
        }
    }
    if !(1..=3).contains(&jobs)
        || !(1..=3).contains(&repeat)
        || ids.is_empty()
        || !ids.iter().all(|id| valid_label(id))
    {
        return Err("invalid workload".into());
    }
    // A repeated visit keeps its own row and pictures: name, name.2, name.3.
    let ids: Vec<String> = (1..=repeat)
        .flat_map(|turn| {
            ids.iter().map(move |id| match turn {
                1 => (*id).to_owned(),
                _ => format!("{id}.{turn}"),
            })
        })
        .collect();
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
    let bin = build(release)?;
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
        "sites":ids, "modes":modes, "jobs":jobs, "release":release,
        "traced":std::env::var("LAB_TRACE").as_deref() == Ok("1"),
        "foxControl":std::env::var("LAB_FOX_CONTROL").as_deref() == Ok("1")
    });
    fs::write(out.join("run.json"), serde_json::to_vec_pretty(&metadata)?)?;
    let port = control()?;
    if modes.contains(&"on") {
        prepare(&bin, &out)?;
    }
    let mut failed = false;
    for together in modes.chunks(jobs) {
        thread::scope(|scope| {
            let workers: Vec<_> = together
                .iter()
                .map(|mode| scope.spawn(|| visit_all(&bin, mode, &ids, &out, port)))
                .collect();
            for worker in workers {
                failed |= !worker.join().unwrap_or(false);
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
    if failed || rows.len() != modes.len() * ids.len() || rows.iter().any(|r| issue(r).is_some()) {
        return Err("incomplete visits. See the evidence table".into());
    }
    Ok(())
}

fn issue(row: &Value) -> Option<&'static str> {
    if row["crashed"] == 1 {
        return Some("Web process ended");
    }
    if row["load"].is_null() {
        return Some("No load event");
    }
    if row["consentHost"] == 1 {
        return Some("Consent page");
    }
    if row["mode"] == "on" && row["styled"] != true {
        return Some("Style delivery failed");
    }
    if row["hidden"] == 1 {
        return Some("Hidden page");
    }
    if row["pictures"] != 3 {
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

// Only compare complete triples. Dropping a failed or slow visit silently
// changes a median into a different statistic.
fn median(rows: &[Value], site: &str, mode: &str, field: &str) -> Option<i64> {
    let mut samples = [0; 3];
    for (sample, suffix) in samples.iter_mut().zip(["", ".2", ".3"]) {
        let id = format!("{site}{suffix}");
        let row = rows.iter().find(|r| r["site"] == id && r["mode"] == mode)?;
        if issue(row).is_some() {
            return None;
        }
        *sample = row[field].as_i64()?;
    }
    samples.sort_unstable();
    Some(samples[1])
}

fn costs(table: &mut impl Write, ids: &[String], rows: &[Value]) -> Result<()> {
    writeln!(table, "\n## Median of three visits\n")?;
    writeln!(table, "Changes are relative to off. CPU and ending footprint cover the process family. A missing measurement or incomplete visit leaves a dash.\n")?;
    writeln!(
        table,
        "|Site|Mode|Paint ms|FCP ms|Load ms|CPU ms|MiB|Content ms|"
    )?;
    writeln!(table, "|{}", "---|".repeat(8))?;
    for site in ids.iter().filter(|id| !id.contains('.')) {
        for mode in MODES {
            write!(table, "|{site}|{mode}|")?;
            for field in ["paint", "fcp", "load", "cpuMs", "memoryMiB", "content"] {
                let Some(value) = median(rows, site, mode, field) else {
                    write!(table, "–|")?;
                    continue;
                };
                write!(table, "{value}")?;
                if mode != "off"
                    && let Some(base) = median(rows, site, "off", field)
                {
                    write!(table, " ({:+})", value - base)?;
                }
                write!(table, "|")?;
            }
            writeln!(table)?;
        }
    }
    Ok(())
}

fn report(dir: &Path, ids: &[String], rows: &[Value]) -> Result<()> {
    let mut table = fs::File::create(dir.join("summary.md"))?;
    writeln!(table,"# Protection comparison\n\nAd responses and transfer bytes are lower bounds. A dash means unavailable. Count ads, empty frames, walls and breakage from the three pictures of each visit.\n")?;
    writeln!(table,"|Site|Mode|Visit|Ad responses|Opaque ad entries|Slot candidates|Empty candidates|Console errors|JS errors|Paint ms|FCP ms|Load ms|Idle ms|Requests|Bytes|CPU ms|MiB|First frame ms|Content ms|Pre|Mid|")?;
    writeln!(table, "|{}", "---|".repeat(21))?;
    let mut review = fs::File::create(dir.join("review.csv"))?;
    writeln!(
        review,
        "site,mode,visible_ads,empty_slots,layout_broken,consent_wall,blocker_warning,notes"
    )?;
    for id in ids {
        for mode in MODES {
            let row = rows
                .iter()
                .find(|r| r["site"] == id.as_str() && r["mode"] == mode);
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
                "load",
                "idle",
                "resources",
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
                for n in 1..=row["pictures"].as_u64().unwrap_or(0).min(3) {
                    captures.push_str(&format!(" [{n}]({mode}/{id}-{n}.png)"));
                }
                state = issue(row).unwrap_or("Review").to_owned();
                if row["pressed"] == 1 {
                    state.push_str(" · rejected")
                }
                if let Some(n) = row["refused"].as_u64().filter(|n| *n > 0) {
                    state.push_str(&format!(" · {n} refused"))
                }
            }
            writeln!(table, "|{id}|{captures}|{state}|{}|", cells.join("|"))?;
            writeln!(review, "{id},{mode},,,,,,")?;
        }
    }
    if ids.iter().any(|id| id.ends_with(".3")) {
        costs(&mut table, ids, rows)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn costs_require_three_valid_visits_and_keep_signed_differences() {
        let mut rows = Vec::new();
        for (site, ms) in [("cnn", 120), ("cnn.2", 900), ("cnn.3", 110)] {
            for mode in ["off", "on"] {
                rows.push(
                    json!({"site":site, "mode":mode, "pictures":3, "load":500, "overflow":0,
                    "memoryMiB":400, "styled":true, "fcp":ms - if mode == "on" { 20 } else { 0 }}),
                );
            }
        }
        let mut output = Vec::new();
        costs(&mut output, &["cnn".into()], &rows).unwrap();
        assert!(String::from_utf8(output)
            .unwrap()
            .contains("|cnn|on|–|100 (-20)|"));
        rows[1]["hidden"] = json!(1);
        assert_eq!(median(&rows, "cnn", "on", "fcp"), None);
        rows.pop();
        assert_eq!(median(&rows, "cnn", "on", "memoryMiB"), None);
    }

    #[test]
    fn missing_video_and_missing_mode_are_never_reported_as_clean() {
        let dir = tempfile::tempdir().unwrap();
        let row = json!({"site":"watch-long","mode":"off","pictures":3,"load":322,"watch":1,"motion":410,"content":null,"pre":1});
        report(dir.path(), &["watch-long".to_owned()], &[row]).unwrap();
        let table = fs::read_to_string(dir.path().join("summary.md")).unwrap();
        assert!(table.contains("No content frame"));
        assert!(table.contains("|lite|Missing|–|"));
        assert!(!table.contains("lite/watch-long-1.png"));
    }
}
