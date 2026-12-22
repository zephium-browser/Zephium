// Modified by Longbridge for gpui-fast.
#![allow(clippy::disallowed_methods, reason = "build scripts are exempt")]

fn main() {
    println!("cargo::rerun-if-changed=build.rs");

    // The host's manifest never reaches our lib test executable. Link arguments
    // stay in this package, unlike a resource linked through the library.
    #[cfg(feature = "windows-manifest-provided-by-host")]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc")
    {
        println!("cargo::rustc-link-arg=/MANIFEST:EMBED");
        println!(
            "cargo::rustc-link-arg=/MANIFESTDEPENDENCY:type='win32' name='Microsoft.Windows.Common-Controls' version='6.0.0.0' processorArchitecture='*' publicKeyToken='6595b64144ccf1df' language='*'"
        );
    }

    #[cfg(all(
        feature = "windows-manifest",
        not(feature = "windows-manifest-provided-by-host")
    ))]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo::rerun-if-changed=resources/gpui.manifest.xml");
        println!("cargo::rerun-if-changed=resources/gpui.rc");
        embed_resource::compile(
            "resources/gpui.rc",
            embed_resource::ParamsIncludeDirs(["resources"]),
        )
        .manifest_required()
        .unwrap();
    }
}
