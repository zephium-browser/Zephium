//! The native store is disposable. Seed only the identical WebKit build,
//! architecture and artifact. The normal store lookup still checks its ID.
use objc2::runtime::AnyClass;
use objc2_foundation::{ns_string, NSBundle, NSString};
use zephium_core::blocker::{ContentRules, ContentRulesPayload};

pub(super) const MAX_BYTES: u64 = 96 << 20;

pub(super) fn framework_build() -> Option<String> {
    let class = AnyClass::get(c"WKContentRuleListStore")?;
    // SAFETY: this is a live class in the linked system framework.
    let bundle = unsafe { NSBundle::bundleForClass(class) };
    let v = bundle
        .infoDictionary()?
        .objectForKey(ns_string!("CFBundleVersion"))?
        .downcast::<NSString>()
        .ok()?
        .to_string();
    (!v.is_empty() && v.len() <= 80 && v.bytes().all(|b| b.is_ascii_digit() || b == b'.'))
        .then_some(v)
}

pub(super) fn file_name(rules: &ContentRules) -> Option<String> {
    use std::fmt::Write;
    let ContentRulesPayload::Declarative {
        artifact_digest, ..
    } = rules.payload()
    else {
        return None;
    };
    let mut name = String::from("ContentRuleList-app.zephium.rules.v1.");
    for byte in artifact_digest.as_bytes() {
        write!(name, "{byte:02x}").ok()?;
    }
    Some(name)
}
