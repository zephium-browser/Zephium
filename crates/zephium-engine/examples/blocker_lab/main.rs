//! Windowless protection comparison. The Windows entry is an ignored test next
//! to the WebView2 adapter, so its native registration stays private.
#[cfg(target_os = "macos")]
mod common;
#[cfg(target_os = "macos")]
mod mac;

fn main() {
    #[cfg(target_os = "macos")]
    objc2::rc::autoreleasepool(|_| mac::run());
    #[cfg(not(target_os = "macos"))]
    panic!("Use cargo xtask blocker-lab");
}
