fn main() {
    // Resource compilation needs the Windows SDK on the packaging host.
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rerun-if-changed=../../packaging/windows/browser.rc");
        println!("cargo:rerun-if-changed=../../packaging/icons/icon.ico");
        println!("cargo:rerun-if-changed=../../packaging/segment-heap.manifest");
        let v = env!("CARGO_PKG_VERSION");
        let resource = include_str!("../../packaging/windows/browser.rc")
            .replace(
                "@NUMBERS@",
                &format!(
                    "{},{},{}",
                    env!("CARGO_PKG_VERSION_MAJOR"),
                    env!("CARGO_PKG_VERSION_MINOR"),
                    env!("CARGO_PKG_VERSION_PATCH")
                ),
            )
            .replace("@VERSION@", v)
            .replace(
                "@ROOT@",
                &std::path::Path::new("../../packaging")
                    .canonicalize()
                    .unwrap()
                    .display()
                    .to_string()
                    .trim_start_matches(r"\\?\")
                    .replace('\\', "/"),
            );
        let path =
            std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("browser.rc");
        std::fs::write(&path, resource).unwrap();
        // Tests and examples need the manifest too: without its common controls
        // they cannot start.
        embed_resource::compile_for_everything(path, embed_resource::NONE)
            .manifest_required()
            .unwrap();
        println!("cargo:rustc-link-arg=/MANIFEST:NO");
    }
}
