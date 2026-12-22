//! Only consume the native packaging tool's output. Ordinary Cargo builds
//! use the authenticated source lists without any precompiled cache.
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    io::{Read, Write},
    path::Path,
};

fn checked_file(path: &Path, max: u64) -> fs::File {
    let meta = path
        .symlink_metadata()
        .expect("missing blocker bundle file");
    assert!(
        meta.is_file() && (1..=max).contains(&meta.len()),
        "invalid blocker bundle file"
    );
    fs::File::open(path).unwrap()
}

fn install(root: &Path, name: &str, digest: &serde_json::Value) {
    const LIMIT: u64 = 100 << 20;
    let mut input = checked_file(&root.join(name), LIMIT).take(LIMIT + 1);
    let mut hash = Sha256::new();
    let mut file =
        fs::File::create(Path::new(&env::var_os("OUT_DIR").unwrap()).join(name)).unwrap();
    let mut buffer = [0; 32 * 1024];
    loop {
        let n = input.read(&mut buffer).unwrap();
        if n == 0 {
            break;
        }
        assert!(input.limit() > 0, "oversized blocker bundle file");
        hash.update(&buffer[..n]);
        file.write_all(&buffer[..n]).unwrap();
    }
    assert_eq!(
        digest,
        &format!("{:x}", hash.finalize()),
        "wrong digest for {name}"
    );
}

pub(super) fn package() {
    println!("cargo:rustc-check-cfg=cfg(bundled_blocker)");
    println!("cargo:rustc-check-cfg=cfg(bundled_rule_list)");
    println!("cargo:rerun-if-env-changed=ZEPHIUM_BLOCKER_BUNDLE");
    let Some(folder) = env::var_os("ZEPHIUM_BLOCKER_BUNDLE") else {
        return;
    };
    let root = Path::new(&folder);
    assert!(
        root.is_absolute() && root.is_dir() && !folder.to_string_lossy().contains(['\r', '\n']),
        "expected an absolute blocker bundle directory"
    );
    println!("cargo:rerun-if-changed={}", root.display());
    println!("cargo:rerun-if-changed=../../assets/blocker-seed/v1/catalog.json");
    let manifest: serde_json::Value =
        serde_json::from_reader(checked_file(&root.join("bundle.json"), 4096)).unwrap();
    let os = env::var("CARGO_CFG_TARGET_OS").unwrap();
    assert_eq!(manifest["os"], os);
    assert_eq!(manifest["arch"], env::var("CARGO_CFG_TARGET_ARCH").unwrap());
    let catalog = Sha256::digest(include_bytes!("../../assets/blocker-seed/v1/catalog.json"));
    assert_eq!(
        manifest["catalog"],
        format!("{catalog:x}"),
        "stale blocker bundle"
    );
    install(root, "blocker.gz", &manifest["blocker"]);
    println!("cargo:rustc-cfg=bundled_blocker");
    if os == "macos" {
        let native = &manifest["native"];
        let build = native["build"].as_str().unwrap();
        let name = native["name"].as_str().unwrap();
        assert!(
            (1..=80).contains(&build.len())
                && build.bytes().all(|b| b.is_ascii_digit() || b == b'.')
        );
        let id = name
            .strip_prefix("ContentRuleList-app.zephium.rules.v1.")
            .unwrap();
        assert!(
            id.len() == 64
                && id
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        );
        install(root, "rule-list.gz", &native["digest"]);
        println!("cargo:rustc-env=ZEPHIUM_RULE_BUILD={build}");
        println!("cargo:rustc-env=ZEPHIUM_RULE_FILE={name}");
        println!("cargo:rustc-cfg=bundled_rule_list");
    }
}
