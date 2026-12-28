//! The Windows `userScripts` extension preference.
//!
//! Chromium only exposes `chrome.userScripts` to an extension that declares
//! the permission and whose `extensions.settings.<id>.user_scripts_enabled`
//! preference is true. WebView2 has no API for that preference, so Zephium
//! writes it into the profile's Secure Preferences while no WebView2 browser
//! process for that profile is running, with the protected-preference hashes
//! Chromium validates on load. The extension registry records what the user
//! chose; this module applies it before the content engine creates a profile
//! environment at startup.

use std::collections::HashMap;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use base64::Engine as _;
use ring::aead;
use ring::digest::{self, SHA256};
use ring::rand::{SecureRandom, SystemRandom};
use serde_json::{Map, Value};
use zephium_core::ids::ProfileId;

const USER_SCRIPTS: &str = "user_scripts_enabled";
const ENCRYPTED_SUFFIX: &str = "_encrypted_hash";
const MAC_PREFIX: &str = "extensions.settings";

fn profile_pref_path(data_dir: &Path, profile: ProfileId) -> PathBuf {
    data_dir
        .join("web-content")
        .join("profiles")
        .join(profile.to_string())
        .join("EBWebView")
        .join("Default")
        .join("Secure Preferences")
}

fn local_state_path(pref: &Path) -> PathBuf {
    pref.parent()
        .and_then(Path::parent)
        .map(|udf| udf.join("Local State"))
        .unwrap_or_else(|| pref.with_file_name("Local State"))
}

/// Applies the registry's user-script choices to `profile`'s Secure
/// Preferences. Returns whether the file changed. A profile that has never
/// created its preferences, or an extension that has not stored settings yet,
/// is left alone; the next launch tries again.
pub(super) fn apply_user_scripts(
    data_dir: &Path,
    profile: ProfileId,
    desired: &[(String, bool)],
) -> Result<bool, String> {
    let path = profile_pref_path(data_dir, profile);
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(format!("could not read Secure Preferences: {error}")),
    };
    let mut root: Value = serde_json::from_slice(&bytes)
        .map_err(|error| format!("could not parse Secure Preferences: {error}"))?;
    if desired_changes(&root, desired).is_empty() {
        return Ok(false);
    }
    let key = load_platform_key(&local_state_path(&path))?;
    let device_id = machine_sid()?;
    apply_to_preferences(&mut root, desired, &key, &device_id)?;
    write_secure_preferences(&path, &root)?;
    Ok(true)
}

/// What each extension currently has on disk, for the restart notice.
pub(super) fn user_scripts_state(data_dir: &Path, profile: ProfileId) -> HashMap<String, bool> {
    let path = profile_pref_path(data_dir, profile);
    let Ok(bytes) = std::fs::read(path) else {
        return HashMap::new();
    };
    let Ok(root) = serde_json::from_slice::<Value>(&bytes) else {
        return HashMap::new();
    };
    let Some(settings) = nested(&root, &["extensions", "settings"]).and_then(Value::as_object)
    else {
        return HashMap::new();
    };
    settings
        .iter()
        .filter_map(|(id, entry)| {
            let enabled = entry.as_object()?.get(USER_SCRIPTS)?.as_bool()?;
            Some((id.clone(), enabled))
        })
        .collect()
}

fn nested<'a>(value: &'a Value, keys: &[&str]) -> Option<&'a Value> {
    keys.iter()
        .try_fold(value, |current, key| current.get(*key))
}

fn desired_changes(root: &Value, desired: &[(String, bool)]) -> Vec<(String, bool)> {
    let Some(settings) = nested(root, &["extensions", "settings"]).and_then(Value::as_object)
    else {
        return Vec::new();
    };
    let mut changes = Vec::new();
    for (id, wanted) in desired {
        let Some(entry) = settings.get(id).and_then(Value::as_object) else {
            continue;
        };
        // An extension that never loaded has no settings to amend safely.
        if entry.is_empty() {
            continue;
        }
        let current = entry
            .get(USER_SCRIPTS)
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if current != *wanted {
            changes.push((id.clone(), *wanted));
        }
    }
    changes
}

struct PreparedChange {
    id: String,
    settings: Value,
    legacy_mac: String,
    encrypted_hash: String,
}

fn apply_to_preferences(
    root: &mut Value,
    desired: &[(String, bool)],
    key: &[u8; 32],
    device_id: &str,
) -> Result<usize, String> {
    let changes = desired_changes(root, desired);
    if changes.is_empty() {
        return Ok(0);
    }
    let mut prepared = Vec::with_capacity(changes.len());
    for (id, wanted) in changes {
        let before = nested(root, &["extensions", "settings", &id])
            .cloned()
            .ok_or_else(|| format!("extension settings for {id} are missing"))?;
        let before_value = value_as_string(&before);
        verify_existing_auth(root, &id, &before_value, key, device_id)?;
        let mut after = before;
        let object = after
            .as_object_mut()
            .ok_or_else(|| format!("extension settings for {id} are not an object"))?;
        object.insert(USER_SCRIPTS.to_owned(), Value::Bool(wanted));
        let after_value = value_as_string(&after);
        let path = format!("{MAC_PREFIX}.{id}");
        let digest = pref_digest(&path, &after_value);
        let encrypted_hash = encrypt_digest(key, &digest)?;
        let legacy_mac = hmac_hex(device_id, &path, &after_value);
        prepared.push(PreparedChange {
            id,
            settings: after,
            legacy_mac,
            encrypted_hash,
        });
    }

    let Some(settings) =
        nested_mut(root, &["extensions", "settings"]).and_then(Value::as_object_mut)
    else {
        return Err("Secure Preferences has no extension settings".into());
    };
    for change in &prepared {
        settings.insert(change.id.clone(), change.settings.clone());
    }
    let Some(macs) = nested_mut(root, &["protection", "macs"]).and_then(Value::as_object_mut)
    else {
        return Err("Secure Preferences has no protected preference hashes".into());
    };
    for change in &prepared {
        ensure_object_at_mut(macs, &["extensions", "settings"])?
            .insert(change.id.clone(), Value::String(change.legacy_mac.clone()));
        ensure_object_at_mut(macs, &["extensions", "settings_encrypted_hash"])?.insert(
            change.id.clone(),
            Value::String(change.encrypted_hash.clone()),
        );
    }
    let macs_snapshot = nested(root, &["protection", "macs"])
        .cloned()
        .ok_or("Secure Preferences has no protected preference hashes")?;
    let filtered = filter_encrypted_hashes(&macs_snapshot);
    let filtered_value = value_as_string(&filtered);
    let super_encrypted_hash = encrypt_digest(key, &sha256_bytes(filtered_value.as_bytes()))?;
    let macs_value = value_as_string(&macs_snapshot);
    let super_mac = hmac_hex(device_id, "", &macs_value);
    let Some(protection) = nested_mut(root, &["protection"]).and_then(Value::as_object_mut) else {
        return Err("Secure Preferences has no protected preference hashes".into());
    };
    protection.insert(
        "super_encrypted_hash".to_owned(),
        Value::String(super_encrypted_hash),
    );
    protection.insert("super_mac".to_owned(), Value::String(super_mac));
    Ok(prepared.len())
}

fn nested_mut<'a>(root: &'a mut Value, keys: &[&str]) -> Option<&'a mut Value> {
    let mut current = root;
    for key in keys {
        current = current.as_object_mut()?.get_mut(*key)?;
    }
    Some(current)
}

fn ensure_object_at_mut<'a>(
    root: &'a mut Map<String, Value>,
    keys: &[&str],
) -> Result<&'a mut Map<String, Value>, String> {
    let Some((last, parents)) = keys.split_last() else {
        return Err("empty preference path".into());
    };
    let mut current = root;
    for key in parents {
        let entry = current
            .entry((*key).to_owned())
            .or_insert_with(|| Value::Object(Map::new()));
        current = entry
            .as_object_mut()
            .ok_or_else(|| format!("protected preference {key} is not an object"))?;
    }
    let entry = current
        .entry((*last).to_owned())
        .or_insert_with(|| Value::Object(Map::new()));
    entry
        .as_object_mut()
        .ok_or_else(|| format!("protected preference {last} is not an object"))
}

fn verify_existing_auth(
    root: &Value,
    id: &str,
    value: &str,
    key: &[u8; 32],
    device_id: &str,
) -> Result<(), String> {
    let path = format!("{MAC_PREFIX}.{id}");
    if let Some(stored) = nested(
        root,
        &[
            "protection",
            "macs",
            "extensions",
            "settings_encrypted_hash",
            id,
        ],
    )
    .and_then(Value::as_str)
    {
        let digest = decrypt_hash(key, stored).map_err(|error| {
            format!("could not verify the protected preferences for {id}: {error}")
        })?;
        if digest.as_slice() != pref_digest(&path, value).as_slice() {
            return Err(format!(
                "the protected preferences for {id} did not match; leaving them unchanged"
            ));
        }
        return Ok(());
    }
    if let Some(stored) =
        nested(root, &["protection", "macs", "extensions", "settings", id]).and_then(Value::as_str)
    {
        if stored.eq_ignore_ascii_case(&hmac_hex(device_id, &path, value)) {
            return Ok(());
        }
        return Err(format!(
            "the protected preferences for {id} did not match; leaving them unchanged"
        ));
    }
    Err(format!(
        "Secure Preferences has no protected hash for {id}; leaving it unchanged"
    ))
}

fn write_secure_preferences(path: &Path, root: &Value) -> Result<(), String> {
    let temporary = path.with_extension("zephium-tmp");
    let bytes = serde_json::to_vec(root)
        .map_err(|error| format!("could not encode Secure Preferences: {error}"))?;
    let written = (|| -> std::io::Result<()> {
        let mut file = std::fs::File::create(&temporary)?;
        file.write_all(&bytes)?;
        // Make sure the replacement is complete on disk before Chromium can
        // read a half-written file after a crash.
        file.sync_all()
    })();
    if let Err(error) = written {
        let _ = std::fs::remove_file(&temporary);
        return Err(format!("could not write Secure Preferences: {error}"));
    }
    // Keep the last file Chromium wrote as a backup; best effort, as Chromium
    // itself does with its preference backups.
    let _ = std::fs::copy(path, path.with_extension("bak"));
    if let Err(error) = std::fs::rename(&temporary, path) {
        let _ = std::fs::remove_file(&temporary);
        return Err(format!("could not replace Secure Preferences: {error}"));
    }
    Ok(())
}

fn load_platform_key(local_state_path: &Path) -> Result<[u8; 32], String> {
    let bytes = std::fs::read(local_state_path)
        .map_err(|error| format!("could not read Local State: {error}"))?;
    let state: Value = serde_json::from_slice(&bytes)
        .map_err(|error| format!("could not parse Local State: {error}"))?;
    let encoded = nested(&state, &["os_crypt", "encrypted_key"])
        .and_then(Value::as_str)
        .ok_or("Local State has no encrypted platform key")?;
    let encrypted = base64::engine::general_purpose::STANDARD
        .decode(encoded.trim())
        .map_err(|_| "the platform key is not valid base64".to_owned())?;
    let protected = encrypted
        .strip_prefix(b"DPAPI".as_slice())
        .ok_or("the platform key does not use Windows protection")?;
    let key: [u8; 32] = decrypt_dpapi(protected)?
        .try_into()
        .map_err(|_| "the platform key has the wrong size".to_owned())?;
    Ok(key)
}

fn decrypt_dpapi(encrypted: &[u8]) -> Result<Vec<u8>, String> {
    use windows::Win32::Foundation::{LocalFree, HLOCAL};
    use windows::Win32::Security::Cryptography::{
        CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };

    let input = CRYPT_INTEGER_BLOB {
        cbData: u32::try_from(encrypted.len())
            .map_err(|_| "the protected platform key is too large".to_owned())?,
        pbData: encrypted.as_ptr().cast_mut(),
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    // SAFETY: `input` borrows `encrypted` for the call; Windows allocates
    // `output.pbData` on success, which is copied and released below.
    unsafe {
        CryptUnprotectData(
            &input,
            None,
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
        .map_err(|error| format!("could not decrypt the platform key: {error}"))?;
    }
    if output.pbData.is_null() {
        return Err("Windows returned an empty platform key".into());
    }
    // SAFETY: Windows allocated `output.pbData` with `output.cbData` bytes.
    let decrypted =
        unsafe { std::slice::from_raw_parts(output.pbData, output.cbData as usize) }.to_vec();
    // SAFETY: `CryptUnprotectData` allocated the buffer with the local
    // allocator; it is released exactly once.
    unsafe {
        let _ = LocalFree(Some(HLOCAL(output.pbData.cast())));
    }
    Ok(decrypted)
}

fn machine_sid() -> Result<String, String> {
    use windows::core::{PCWSTR, PWSTR};
    use windows::Win32::Foundation::{LocalFree, HLOCAL};
    use windows::Win32::Security::Authorization::ConvertSidToStringSidW;
    use windows::Win32::Security::{LookupAccountNameW, PSID, SID_NAME_USE};
    use windows::Win32::System::WindowsProgramming::GetComputerNameW;

    let mut name = vec![0u16; 256];
    let mut name_len = name.len() as u32;
    // SAFETY: `name` is writable for `name_len` UTF-16 units.
    unsafe {
        GetComputerNameW(Some(PWSTR(name.as_mut_ptr())), &mut name_len)
            .map_err(|error| format!("could not read the computer name: {error}"))?;
    }
    name.truncate(name_len as usize);
    name.push(0);

    let mut sid_size = 0u32;
    let mut domain_size = 0u32;
    let mut use_kind = SID_NAME_USE::default();
    // SAFETY: null buffers are allowed to ask for the required sizes.
    unsafe {
        let _ = LookupAccountNameW(
            PCWSTR::null(),
            PCWSTR(name.as_ptr()),
            None,
            &mut sid_size,
            None,
            &mut domain_size,
            &mut use_kind,
        );
    }
    if sid_size == 0 {
        return Err("could not size the machine security identifier".into());
    }
    let mut sid_buffer = vec![0u8; sid_size as usize];
    let mut domain = vec![0u16; domain_size.max(1) as usize];
    let sid = PSID(sid_buffer.as_mut_ptr().cast());
    // SAFETY: the buffers match the sizes the sizing call reported.
    unsafe {
        LookupAccountNameW(
            PCWSTR::null(),
            PCWSTR(name.as_ptr()),
            Some(sid),
            &mut sid_size,
            Some(PWSTR(domain.as_mut_ptr())),
            &mut domain_size,
            &mut use_kind,
        )
        .map_err(|error| format!("could not look up the machine security identifier: {error}"))?;
    }
    let mut string_sid = PWSTR::null();
    // SAFETY: `sid` points into `sid_buffer`; Windows allocates `string_sid`,
    // released with `LocalFree` below.
    unsafe {
        ConvertSidToStringSidW(sid, &mut string_sid).map_err(|error| {
            format!("could not format the machine security identifier: {error}")
        })?;
    }
    let value = unsafe { string_sid.to_string() }
        .map_err(|_| "could not read the machine security identifier".to_owned());
    // SAFETY: the buffer was allocated by `ConvertSidToStringSidW`.
    unsafe {
        let _ = LocalFree(Some(HLOCAL(string_sid.0.cast())));
    }
    value
}

fn filter_encrypted_hashes(macs: &Value) -> Value {
    let mut filtered = Map::new();
    if let Some(object) = macs.as_object() {
        for (key, value) in object {
            if key.ends_with(ENCRYPTED_SUFFIX) {
                filtered.insert(key.clone(), value.clone());
            } else if value.is_object() {
                let nested = filter_encrypted_hashes(value);
                if nested.as_object().is_some_and(|object| !object.is_empty()) {
                    filtered.insert(key.clone(), nested);
                }
            }
        }
    }
    Value::Object(filtered)
}

fn clean_value(value: &Value) -> Option<Value> {
    match value {
        Value::Array(items) => {
            let mut cleaned = Vec::with_capacity(items.len());
            for item in items {
                if let Some(item) = clean_value(item) {
                    cleaned.push(item);
                }
            }
            (!cleaned.is_empty()).then_some(Value::Array(cleaned))
        }
        Value::Object(object) => {
            let mut cleaned = Map::new();
            for (key, child) in object {
                if let Some(child) = clean_value(child) {
                    cleaned.insert(key.clone(), child);
                }
            }
            (!cleaned.is_empty()).then_some(Value::Object(cleaned))
        }
        other => Some(other.clone()),
    }
}

/// Chromium's `ValueAsString`: compact sorted JSON with empty containers
/// dropped from inside values, and its escaping for `<`, control characters
/// and line separators. A top-level empty container still serializes as
/// `{}` or `[]`.
fn value_as_string(value: &Value) -> String {
    match clean_value(value) {
        Some(cleaned) => write_json(&cleaned),
        None if value.is_object() => "{}".to_owned(),
        None if value.is_array() => "[]".to_owned(),
        None => String::new(),
    }
}

fn write_json(value: &Value) -> String {
    let mut out = String::new();
    write_json_into(value, &mut out);
    out
}

fn write_json_into(value: &Value, out: &mut String) {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(true) => out.push_str("true"),
        Value::Bool(false) => out.push_str("false"),
        Value::Number(number) => {
            if let Some(integer) = number.as_i64() {
                out.push_str(&integer.to_string());
            } else if let Some(integer) = number.as_u64() {
                out.push_str(&integer.to_string());
            } else {
                out.push_str(&number.to_string());
            }
        }
        Value::String(text) => write_json_string(text, out),
        Value::Array(items) => {
            out.push('[');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                write_json_into(item, out);
            }
            out.push(']');
        }
        Value::Object(object) => {
            out.push('{');
            let mut keys: Vec<&String> = object.keys().collect();
            keys.sort();
            for (index, key) in keys.into_iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                write_json_string(key, out);
                out.push(':');
                write_json_into(&object[key], out);
            }
            out.push('}');
        }
    }
}

fn write_json_string(text: &str, out: &mut String) {
    out.push('"');
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0C}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '<' => out.push_str("\\u003C"),
            '\u{2028}' => out.push_str("\\u2028"),
            '\u{2029}' => out.push_str("\\u2029"),
            ch if (ch as u32) < 32 => {
                use std::fmt::Write as _;
                let _ = write!(out, "\\u{:04X}", ch as u32);
            }
            ch => out.push(ch),
        }
    }
    out.push('"');
}

fn sha256_bytes(data: &[u8]) -> [u8; 32] {
    let mut out = [0u8; 32];
    out.copy_from_slice(digest::digest(&SHA256, data).as_ref());
    out
}

fn pref_digest(path: &str, value: &str) -> [u8; 32] {
    let mut context = digest::Context::new(&SHA256);
    context.update(path.as_bytes());
    context.update(value.as_bytes());
    let mut out = [0u8; 32];
    out.copy_from_slice(context.finish().as_ref());
    out
}

/// Chromium's legacy pref MAC: HMAC-SHA256 with the empty WebView2 seed key.
fn hmac_hex(device_id: &str, path: &str, value: &str) -> String {
    let mut inner = digest::Context::new(&SHA256);
    inner.update(&[0x36u8; 64]);
    inner.update(device_id.as_bytes());
    inner.update(path.as_bytes());
    inner.update(value.as_bytes());
    let inner = inner.finish();
    let mut outer = digest::Context::new(&SHA256);
    outer.update(&[0x5cu8; 64]);
    outer.update(inner.as_ref());
    let digest = outer.finish();
    let mut out = String::with_capacity(64);
    for byte in digest.as_ref() {
        use std::fmt::Write as _;
        let _ = write!(out, "{byte:02X}");
    }
    out
}

fn encrypt_digest(key: &[u8; 32], digest: &[u8; 32]) -> Result<String, String> {
    let mut nonce = [0u8; 12];
    SystemRandom::new()
        .fill(&mut nonce)
        .map_err(|_| "could not generate a random nonce".to_owned())?;
    let payload = encrypt_digest_with_nonce(key, digest, &nonce)?;
    Ok(base64::engine::general_purpose::STANDARD.encode(payload))
}

fn encrypt_digest_with_nonce(
    key: &[u8; 32],
    digest: &[u8; 32],
    nonce: &[u8; 12],
) -> Result<Vec<u8>, String> {
    let unbound = aead::UnboundKey::new(&aead::AES_256_GCM, key)
        .map_err(|_| "invalid platform key".to_owned())?;
    let sealing = aead::LessSafeKey::new(unbound);
    let mut buffer = digest.to_vec();
    sealing
        .seal_in_place_append_tag(
            aead::Nonce::assume_unique_for_key(*nonce),
            aead::Aad::empty(),
            &mut buffer,
        )
        .map_err(|_| "could not protect the preferences".to_owned())?;
    let mut payload = Vec::with_capacity(3 + 12 + buffer.len());
    payload.extend_from_slice(b"v10");
    payload.extend_from_slice(nonce);
    payload.extend_from_slice(&buffer);
    Ok(payload)
}

fn decrypt_hash(key: &[u8; 32], stored: &str) -> Result<Vec<u8>, String> {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(stored.trim())
        .map_err(|_| "invalid base64".to_owned())?;
    if bytes.len() < 3 + 12 + 16 || &bytes[..3] != b"v10" {
        return Err("unsupported protected preference format".into());
    }
    let mut nonce = [0u8; 12];
    nonce.copy_from_slice(&bytes[3..15]);
    let mut payload = bytes[15..].to_vec();
    let unbound = aead::UnboundKey::new(&aead::AES_256_GCM, key)
        .map_err(|_| "invalid platform key".to_owned())?;
    let opening = aead::LessSafeKey::new(unbound);
    let plaintext = opening
        .open_in_place(
            aead::Nonce::assume_unique_for_key(nonce),
            aead::Aad::empty(),
            &mut payload,
        )
        .map_err(|_| "could not authenticate the protected preference".to_owned())?;
    Ok(plaintext.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const KEY: [u8; 32] = [
        0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0x0c, 0x0d, 0x0e,
        0x0f, 0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, 0x18, 0x19, 0x1a, 0x1b, 0x1c, 0x1d,
        0x1e, 0x1f,
    ];
    const SID: &str = "S-1-5-21-1907763215-2916859732-64164997";
    const ID: &str = "abcdefghijklmnopabcdefghijklmnop";
    const NONCE: [u8; 12] = [
        0xa0, 0xa1, 0xa2, 0xa3, 0xa4, 0xa5, 0xa6, 0xa7, 0xa8, 0xa9, 0xaa, 0xab,
    ];
    const BEFORE_VALUE: &str = r#"{"active_permissions":{"api":["storage","userScripts"],"explicit_host":["\u003Call_urls>"]},"label":"line\n\u2028\u003C>\"\\","path":"C:\\Users\\Example\\ext","version":2}"#;
    const AFTER_VALUE: &str = r#"{"active_permissions":{"api":["storage","userScripts"],"explicit_host":["\u003Call_urls>"]},"label":"line\n\u2028\u003C>\"\\","path":"C:\\Users\\Example\\ext","user_scripts_enabled":true,"version":2}"#;
    const BEFORE_MAC: &str = "B18533CA1203C69D8097BB99DDA5A7F8934439F126D55FDBCEA604694BE51343";
    const AFTER_MAC: &str = "17B19A40D8CB7BB66DBBF363ADC5EBAEB398FFC4D659083E8E6870294CA952AB";
    const BEFORE_ENCRYPTED: &str =
        "djEwoKGio6SlpqeoqaqrueTuajBs7Tr1EGSJjec3wSAX687fpmrwPpM7cN7cZHFjYStnPmSJ9+t4rkOT/HHv";
    const AFTER_DIGEST: &str = "fec4c970579ab7de9b5b6beddd1fe37128ffd323d85c6f94ff16ae02f5772f75";

    fn settings() -> Value {
        let label = "line\n\u{2028}<>\"\\";
        json!({
            "active_permissions": {"api": ["storage", "userScripts"], "explicit_host": ["<all_urls>"]},
            "content_settings": [],
            "empty_objects": {"a": {}, "b": []},
            "label": label,
            "path": "C:\\Users\\Example\\ext",
            "preferences": {},
            "version": 2
        })
    }

    fn preferences() -> Value {
        json!({
            "extensions": {
                "settings": {
                    "abcdefghijklmnopabcdefghijklmnop": settings(),
                    "other": {}
                }
            },
            "protection": {
                "macs": {
                    "extensions": {
                        "settings": { "abcdefghijklmnopabcdefghijklmnop": BEFORE_MAC },
                        "settings_encrypted_hash": { "abcdefghijklmnopabcdefghijklmnop": BEFORE_ENCRYPTED }
                    },
                    "homepage": "AABB",
                    "profile": { "content_settings": {} }
                },
                "super_encrypted_hash": "djEwsLGys7S1tre4ubq7leO5g+MjzgnoagXGvxd3La9hZH8mwnmU7D+Lx/hyYHad398kQVSa5XjNhTZoH6if",
                "super_mac": "DE0511DAA22A697ACFC376885783FA72D56666298F3B2864E5C89D36DD9BBBB0"
            }
        })
    }

    fn fixture_digest(hex: &str) -> [u8; 32] {
        let mut digest = [0u8; 32];
        for (index, byte) in digest.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&hex[index * 2..index * 2 + 2], 16).unwrap();
        }
        digest
    }

    #[test]
    fn value_as_string_matches_chromium_serialization() {
        assert_eq!(value_as_string(&settings()), BEFORE_VALUE);
        let mut after = settings();
        after["user_scripts_enabled"] = Value::Bool(true);
        assert_eq!(value_as_string(&after), AFTER_VALUE);
        assert_eq!(value_as_string(&json!({})), "{}");
        assert_eq!(value_as_string(&json!([])), "[]");
        assert_eq!(
            value_as_string(&json!({"empties": [], "nested": {"empty": {}}, "x": 1})),
            r#"{"x":1}"#
        );
    }

    #[test]
    fn marks_match_the_independent_fixture() {
        let path = format!("{MAC_PREFIX}.{ID}");
        assert_eq!(hmac_hex(SID, &path, BEFORE_VALUE), BEFORE_MAC);
        assert_eq!(hmac_hex(SID, &path, AFTER_VALUE), AFTER_MAC);
        let digest = pref_digest(&path, AFTER_VALUE);
        assert_eq!(digest.as_slice(), fixture_digest(AFTER_DIGEST).as_slice());
        let encrypted = base64::engine::general_purpose::STANDARD
            .encode(encrypt_digest_with_nonce(&KEY, &digest, &NONCE).unwrap());
        assert_eq!(
            decrypt_hash(&KEY, BEFORE_ENCRYPTED).unwrap(),
            pref_digest(&path, BEFORE_VALUE).to_vec()
        );
        // The encryption is randomized in production, so only decrypting the
        // fixture and our own output can be compared directly.
        assert_eq!(decrypt_hash(&KEY, &encrypted).unwrap(), digest.to_vec());
        assert_ne!(
            encrypt_digest(&KEY, &digest).unwrap(),
            encrypt_digest(&KEY, &digest).unwrap()
        );
        assert!(decrypt_hash(&KEY, "not base64").is_err());
    }

    #[test]
    fn super_hashes_match_the_independent_fixture() {
        let root = preferences();
        let macs = root["protection"]["macs"].clone();
        assert_eq!(
            root["protection"]["super_mac"],
            json!(hmac_hex(SID, "", &value_as_string(&macs)))
        );
        let filtered = filter_encrypted_hashes(&macs);
        let expected_super = sha256_bytes(value_as_string(&filtered).as_bytes()).to_vec();
        assert_eq!(
            decrypt_hash(
                &KEY,
                root["protection"]["super_encrypted_hash"].as_str().unwrap()
            )
            .unwrap(),
            expected_super
        );
    }

    #[test]
    fn patching_updates_entry_hashes_and_super_hashes() {
        let mut root = preferences();
        let changed = apply_to_preferences(
            &mut root,
            &[(ID.to_owned(), true), ("other".to_owned(), true)],
            &KEY,
            SID,
        )
        .unwrap();
        assert_eq!(changed, 1, "an extension with no settings is skipped");
        let entry = &root["extensions"]["settings"][ID];
        assert_eq!(entry["user_scripts_enabled"], Value::Bool(true));
        assert_eq!(entry["path"], json!("C:\\Users\\Example\\ext"));
        assert_eq!(value_as_string(entry), AFTER_VALUE);
        assert_eq!(
            root["protection"]["macs"]["extensions"]["settings"][ID],
            json!(AFTER_MAC)
        );

        let protected = root["protection"]["macs"]["extensions"]["settings_encrypted_hash"][ID]
            .as_str()
            .unwrap();
        assert_eq!(
            decrypt_hash(&KEY, protected).unwrap(),
            fixture_digest(AFTER_DIGEST).to_vec()
        );
        let macs = root["protection"]["macs"].clone();
        assert_eq!(
            root["protection"]["super_mac"],
            json!(hmac_hex(SID, "", &value_as_string(&macs)))
        );
        let filtered = filter_encrypted_hashes(&macs);
        let expected_super = sha256_bytes(value_as_string(&filtered).as_bytes()).to_vec();
        assert_eq!(
            decrypt_hash(
                &KEY,
                root["protection"]["super_encrypted_hash"].as_str().unwrap()
            )
            .unwrap(),
            expected_super
        );
        assert_eq!(
            value_as_string(&filtered),
            r#"{"extensions":{"settings_encrypted_hash":{"abcdefghijklmnopabcdefghijklmnop":"djEwoKGio6SlpqeoqaqrueTuajBs7Tr1EGSJjec3wSAX687fpmrwPpM7cN7cZHFjYStnPmSJ9+t4rkOT/HHv"}}}"#
                .replace("djEwoKGio6SlpqeoqaqrueTuajBs7Tr1EGSJjec3wSAX687fpmrwPpM7cN7cZHFjYStnPmSJ9+t4rkOT/HHv", protected)
        );
        // Applying the same choice again is a no-op.
        assert_eq!(
            apply_to_preferences(&mut root, &[(ID.to_owned(), true)], &KEY, SID).unwrap(),
            0
        );
        // Turning it off rewrites the entry and hashes again.
        assert_eq!(
            apply_to_preferences(&mut root, &[(ID.to_owned(), false)], &KEY, SID).unwrap(),
            1
        );
        assert_eq!(
            root["extensions"]["settings"][ID]["user_scripts_enabled"],
            Value::Bool(false)
        );
    }

    #[test]
    fn refuses_to_change_an_entry_whose_existing_hash_does_not_match() {
        let mut root = preferences();
        root["protection"]["macs"]["extensions"]["settings_encrypted_hash"][ID] =
            json!(base64::engine::general_purpose::STANDARD
                .encode(encrypt_digest_with_nonce(&KEY, &[7u8; 32], &NONCE).unwrap()));
        let before = root.clone();
        let error =
            apply_to_preferences(&mut root, &[(ID.to_owned(), true)], &KEY, SID).unwrap_err();
        assert!(error.contains("did not match"), "{error}");
        assert_eq!(root, before);
    }

    #[test]
    fn a_legacy_only_entry_gets_an_encrypted_hash_too() {
        let mut root = preferences();
        let macs = root["protection"]["macs"].as_object_mut().unwrap();
        macs.get_mut("extensions")
            .unwrap()
            .as_object_mut()
            .unwrap()
            .remove("settings_encrypted_hash");
        assert_eq!(
            apply_to_preferences(&mut root, &[(ID.to_owned(), true)], &KEY, SID).unwrap(),
            1
        );
        assert!(
            root["protection"]["macs"]["extensions"]["settings_encrypted_hash"][ID]
                .as_str()
                .is_some()
        );
    }

    #[test]
    fn a_missing_or_malformed_profile_is_tolerated_or_reported() {
        let temp = tempfile::tempdir().unwrap();
        let profile = ProfileId::generate();
        let data_dir = temp.path();
        assert!(!apply_user_scripts(data_dir, profile, &[("a".into(), true)]).unwrap());
        let pref = profile_pref_path(data_dir, profile);
        std::fs::create_dir_all(pref.parent().unwrap()).unwrap();
        std::fs::write(&pref, b"{not json").unwrap();
        assert!(apply_user_scripts(data_dir, profile, &[("a".into(), true)]).is_err());
        // No settings and no requested change leaves a valid file untouched.
        std::fs::write(&pref, br#"{"extensions":{"settings":{}}}"#).unwrap();
        assert!(!apply_user_scripts(data_dir, profile, &[("a".into(), true)]).unwrap());
        // A local state key that is not protected by DPAPI is refused before
        // touching the preferences.
        let local_state = local_state_path(&pref);
        let raw =
            base64::engine::general_purpose::STANDARD.encode(b"not-dpapi-key-material-32-bytes");
        std::fs::write(
            &local_state,
            format!(r#"{{"os_crypt":{{"encrypted_key":"{raw}"}}}}"#),
        )
        .unwrap();
        assert!(load_platform_key(&local_state).is_err());
    }

    #[test]
    fn user_scripts_state_reports_file_values_for_restart_notices() {
        let temp = tempfile::tempdir().unwrap();
        let profile = ProfileId::generate();
        let pref = profile_pref_path(temp.path(), profile);
        std::fs::create_dir_all(pref.parent().unwrap()).unwrap();
        std::fs::write(
            &pref,
            br#"{"extensions":{"settings":{"a":{"user_scripts_enabled":true},"b":{"user_scripts_enabled":false},"c":{"user_scripts_enabled":"yes"},"d":{}}}}"#,
        )
        .unwrap();
        let state = user_scripts_state(temp.path(), profile);
        assert_eq!(state.get("a"), Some(&true));
        assert_eq!(state.get("b"), Some(&false));
        assert_eq!(state.get("c"), None);
        assert_eq!(state.get("d"), None);
    }

    #[test]
    fn machine_sid_is_readable() {
        let sid = machine_sid().unwrap();
        assert!(sid.starts_with("S-1-5-"), "{sid}");
    }
}
