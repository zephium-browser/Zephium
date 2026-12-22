#[path = "../src/blocker_bundle.rs"]
mod bundle;
#[cfg(target_os = "macos")]
#[path = "../src/rule_seed.rs"]
mod rule_seed;

use anyhow::{ensure, Context, Result};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::Write,
    path::Path,
};

fn digest(path: &Path) -> Result<String> {
    let mut hash = Sha256::new();
    std::io::copy(&mut File::open(path)?, &mut hash)?;
    Ok(format!("{:x}", hash.finalize()))
}

fn main() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    let output = std::path::PathBuf::from(args.next().context("missing output directory")?);
    ensure!(args.next().is_none(), "expected one output directory");
    fs::create_dir_all(&output)?;
    ensure!(
        fs::read_dir(&output)?.next().is_none(),
        "output directory must be empty"
    );
    let (record, rules) = bundle::bundled_release_seed()?
        .compiled_record()
        .map_err(|error| anyhow::anyhow!("release policy compilation failed: {error:?}"))?;
    let path = output.join("blocker.gz");
    let mut gzip = flate2::write::GzEncoder::new(File::create(&path)?, flate2::Compression::fast());
    gzip.write_all(&record)?;
    gzip.finish()?;
    drop(record);
    let manifest = serde_json::json!({
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "catalog": format!("{:x}", Sha256::digest(bundle::RELEASE_SEED_CATALOG)),
        "blocker": digest(&path)?
    });
    #[cfg(target_os = "macos")]
    let manifest = {
        let mut manifest = manifest;
        let (build, name) =
            package_list(&output, &rules).context("could not prepare native content rules")?;
        manifest["native"] = serde_json::json!({
            "build": build, "name": name, "digest": digest(&output.join("rule-list.gz"))?
        });
        manifest
    };
    drop(rules);
    fs::write(output.join("bundle.json"), serde_json::to_vec(&manifest)?)?;
    Ok(())
}

/// Package one opaque file made by the system in a new, empty store.
#[cfg(target_os = "macos")]
fn package_list(
    output: &std::path::Path,
    rules: &zephium_core::blocker::ContentRules,
) -> Option<(String, String)> {
    use std::{fs::File, io::Read};
    let build = rule_seed::framework_build()?;
    let name = rule_seed::file_name(rules)?;
    let dir = tempfile::tempdir_in(output).ok()?;
    if !zephium_engine::prepare_rule_list(dir.path(), rules) {
        return None;
    }
    let path = dir.path().join("content-rules").join(&name);
    let meta = path.symlink_metadata().ok()?;
    if !meta.is_file() || !(1..=rule_seed::MAX_BYTES).contains(&meta.len()) {
        return None;
    }
    let mut list = File::open(path).ok()?.take(rule_seed::MAX_BYTES + 1);
    let mut gzip = flate2::write::GzEncoder::new(
        File::create(output.join("rule-list.gz")).ok()?,
        flate2::Compression::fast(),
    );
    let written = std::io::copy(&mut list, &mut gzip).ok()?;
    gzip.finish().ok()?;
    (written == meta.len()).then_some((build, name))
}
