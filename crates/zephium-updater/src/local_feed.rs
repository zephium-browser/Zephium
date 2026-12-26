use super::*;
use serde_json::json;

const WINDOWS: (&str, &str) = ("windows", "x86_64");
const MAC: (&str, &str) = ("macos", "aarch64");

fn fixture() -> Value {
    serde_json::from_str(include_str!(
        "../../../vendor/tauri-plugin-updater/src/windows-signature-fixtures.json"
    ))
    .unwrap()
}

fn feed() -> Value {
    let signed = fixture();
    json!({
        "version": "1.2.4",
        "platforms": {
            "windows-x86_64": {
                "url": "https://github.com/zephium-browser/Zephium/releases/download/v1.2.4/Zephium-Windows-x64-setup.exe",
                "signature": signed["upgrade"],
            },
            "darwin-aarch64": {
                "url": "https://github.com/zephium-browser/Zephium/releases/download/v1.2.4/Zephium-macOS-arm64.app.tar.gz",
                "signature": signed["other_target"],
            },
        },
    })
}

fn candidate(bytes: &[u8], (os, arch): (&str, &str)) -> Result<Option<Release>, String> {
    let settings: Value = serde_json::from_str(SETTINGS).unwrap();
    let endpoint = settings["plugins"]["updater"]["endpoints"][0]
        .as_str()
        .unwrap();
    select(bytes, &Version::new(1, 2, 3), endpoint, os, arch)
}

fn stage(feed: &Value, platform: (&str, &str), signed: &Value) -> Result<Pending, String> {
    let release = candidate(&serde_json::to_vec(feed).unwrap(), platform)?.unwrap();
    let payload = artifact::Artifact::from_bytes(
        signed["payload"].as_str().unwrap().as_bytes(),
        signed["public_key"].as_str().unwrap(),
        release.signature.clone(),
    )?;
    release.pending(payload)
}

#[tokio::test]
async fn verifies_both_platforms_through_the_preinstall_read() {
    let signed = fixture();
    for platform in [WINDOWS, MAC] {
        let pending = stage(&feed(), platform, &signed).unwrap();
        assert_eq!(pending.version(), &Version::new(1, 2, 4));
        assert_eq!(
            pending.verified_bytes().await.unwrap(),
            signed["payload"].as_str().unwrap().as_bytes()
        );
    }
}

#[test]
fn downloaded_files_are_rechecked_and_rewound_before_installation() {
    use std::io::Read;
    let signed = fixture();
    let bytes = signed["payload"].as_str().unwrap().as_bytes();
    let key = signed["public_key"].as_str().unwrap();
    let manifest = serde_json::to_vec(&feed()).unwrap();
    for platform in [WINDOWS, MAC] {
        let release = candidate(&manifest, platform).unwrap().unwrap();
        let payload = artifact::Artifact::downloaded_fixture(bytes, key, release.signature.clone());
        let mut pending = release.pending(payload).unwrap();
        let file = pending.payload.verified_file().unwrap();
        let mut received = Vec::new();
        file.read_to_end(&mut received).unwrap();
        assert_eq!(received, bytes);

        file.set_len((bytes.len() - 1) as u64).unwrap();
        assert!(pending.payload.verified_file().is_err());
    }
}

#[cfg(windows)]
#[tokio::test]
async fn retained_windows_update_reopens_against_the_fresh_feed() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("pending-update");
    let mut manifest = feed();
    manifest["version"] = json!("v1.2.4");
    let signed = fixture();
    let pending = stage(&manifest, WINDOWS, &signed).unwrap();
    pending.retain(path.clone()).await.unwrap();

    let bytes = serde_json::to_vec(&manifest).unwrap();
    let fresh = candidate(&bytes, WINDOWS).unwrap().unwrap();
    assert_eq!(retained_version(&path).unwrap(), fresh.version.to_string());
    let payload = recovery::load_matching(&path, &fresh.manifest)
        .unwrap()
        .unwrap();
    let mut reopened = fixture();
    reopened["payload"] = Value::String(String::from_utf8(payload).unwrap());
    let update = stage(&fresh.manifest, WINDOWS, &reopened).unwrap();
    assert_eq!(
        update.verified_bytes().await.unwrap(),
        signed["payload"].as_str().unwrap().as_bytes()
    );
}

#[test]
fn rejects_mismatched_signed_identity_and_untrusted_bytes() {
    let signed = fixture();
    for signature in ["old", "legacy", "other_target"] {
        let mut wrong = feed();
        wrong["platforms"]["windows-x86_64"]["signature"] = signed[signature].clone();
        assert_eq!(
            stage(&wrong, WINDOWS, &signed).err().as_deref(),
            Some("wrong signed release identity")
        );
    }
    let mut changed = fixture();
    changed["payload"] = json!("modified");
    assert!(stage(&feed(), MAC, &changed).is_err());

    let settings: Value = serde_json::from_str(SETTINGS).unwrap();
    let mut production = signed;
    production["public_key"] = settings["plugins"]["updater"]["pubkey"].clone();
    assert_eq!(
        stage(&feed(), WINDOWS, &production).err().as_deref(),
        Some("update signature verification failed")
    );
}

#[test]
fn current_older_and_preview_releases_are_skipped() {
    for version in ["v1.2.3", "1.2.3+build", "1.2.2", "1.2.4-beta.1"] {
        let bytes = serde_json::to_vec(&json!({"version": version})).unwrap();
        assert!(candidate(&bytes, WINDOWS).unwrap().is_none());
    }
}

#[test]
fn refuses_malformed_or_oversized_manifests_and_missing_signatures() {
    for bytes in [
        b"{".as_slice(),
        b"{}",
        br#"{"version":"vv1.2.4"}"#,
        br#"{"version":"1.2.4"}"#,
    ] {
        assert!(candidate(bytes, MAC).is_err());
    }
    let mut bytes = serde_json::to_vec(&feed()).unwrap();
    bytes.resize(MAX_MANIFEST_BYTES + 1, b' ');
    assert!(candidate(&bytes, MAC).is_err());

    for signature in [
        Value::Null,
        json!(""),
        json!("invalid"),
        json!("A".repeat(4097)),
    ] {
        let mut bad = feed();
        bad["platforms"]["darwin-aarch64"]["signature"] = signature;
        assert!(candidate(&serde_json::to_vec(&bad).unwrap(), MAC).is_err());
    }
}

#[test]
fn rejects_wrong_origin_version_asset_and_unsupported_architecture() {
    let mut bad = feed();
    let url = bad["platforms"]["windows-x86_64"]["url"]
        .as_str()
        .unwrap()
        .to_owned();
    for replacement in [
        url.replace("https:", "http:"),
        url.replace("github.com", "example.invalid"),
        url.replace("v1.2.4", "v1.2.3"),
        format!("{url}?redirect"),
        bad["platforms"]["darwin-aarch64"]["url"]
            .as_str()
            .unwrap()
            .to_owned(),
    ] {
        bad["platforms"]["windows-x86_64"]["url"] = json!(replacement);
        assert!(candidate(&serde_json::to_vec(&bad).unwrap(), WINDOWS).is_err());
    }
    assert!(candidate(
        &serde_json::to_vec(&feed()).unwrap(),
        ("windows", "aarch64")
    )
    .is_err());
}
