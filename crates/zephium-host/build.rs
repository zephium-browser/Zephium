#[path = "src/blocker_bundle.rs"]
mod bundle;
#[cfg(target_os = "macos")]
#[path = "src/rule_seed.rs"]
mod rule_seed;

fn main() {
    println!("cargo:rerun-if-changed=src/blocker_bundle.rs");
    println!("cargo:rerun-if-changed=../../assets/blocker-seed/v1");
    println!("cargo:rustc-check-cfg=cfg(bundled_blocker)");
    println!("cargo:rustc-check-cfg=cfg(bundled_rule_list)");
    println!("cargo:rerun-if-changed=src/rule_seed.rs");
    // The persistent record is keyed to the compiler's OS and architecture.
    // Cross builds and quick debug builds use the authenticated source path.
    if std::env::var("PROFILE").as_deref() == Ok("release")
        && std::env::var_os("HOST") == std::env::var_os("TARGET")
    {
        compile_bundle();
        println!("cargo:rustc-cfg=bundled_blocker");
    }
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        // Test executables do not inherit the application's manifest, and the
        // engine imports GetWindowSubclass, supplied by Common Controls v6.
        println!("cargo:rustc-link-arg=/MANIFEST:EMBED");
        println!("cargo:rustc-link-arg=/MANIFESTDEPENDENCY:type='win32' name='Microsoft.Windows.Common-Controls' version='6.0.0.0' processorArchitecture='*' publicKeyToken='6595b64144ccf1df' language='*'");
    }
}

fn compile_bundle() {
    use std::{fs::File, io::Write, path::PathBuf};
    let output = PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    let (record, rules) = bundle::bundled_release_seed()
        .unwrap()
        .compiled_record()
        .expect("release policy compilation failed");
    let mut gzip = flate2::write::GzEncoder::new(
        File::create(output.join("blocker.gz")).unwrap(),
        flate2::Compression::fast(),
    );
    gzip.write_all(&record).unwrap();
    gzip.finish().unwrap();
    drop(record);
    #[cfg(target_os = "macos")]
    if let Some((build, name)) = package_list(&output, &rules) {
        println!("cargo:rustc-env=ZEPHIUM_RULE_BUILD={build}");
        println!("cargo:rustc-env=ZEPHIUM_RULE_FILE={name}");
        println!("cargo:rustc-cfg=bundled_rule_list");
    }
    drop(rules);
}

/// Package one opaque file made by the system in a new, empty store.
/// A system that stores lists differently simply builds without this hint.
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
