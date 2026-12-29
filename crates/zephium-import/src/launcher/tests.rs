//! Every file here is made here.
use super::*;
use aes_gcm::aes::cipher::BlockEncrypt;
use flate2::{write::GzEncoder, Compression};
use serde_json::json;
use std::io::Write as _;

const PASSWORD: &str = "correct horse";

fn zipped(bytes: &[u8]) -> Vec<u8> {
    let mut out = GzEncoder::new(Vec::new(), Compression::default());
    out.write_all(bytes).unwrap();
    out.finish().unwrap()
}

/// As the version of now writes it.
fn now(what: &Value, password: Option<&str>) -> Vec<u8> {
    let mut body = zipped(what.to_string().as_bytes());
    let mut header = json!({
        "schemaVersion": 3, "appVersion": "2.3.4", "exportedAt": "2026-12-01", "osName": "macOS",
    });
    if let Some(password) = password {
        let (salt, iv) = ([7u8; 16], [9u8; 16]);
        let mut key = [0; 32];
        let params = scrypt::Params::new(14, 8, 1, 32).unwrap();
        scrypt::scrypt(password.as_bytes(), &salt, &params, &mut key).unwrap();
        let cipher = AesGcm::<Aes256, U16>::new(GenericArray::from_slice(&key));
        let nonce = GenericArray::from_slice(&iv);
        let tag = cipher
            .encrypt_in_place_detached(nonce, b"", &mut body)
            .unwrap();
        body.extend(tag);
        header["encryption"] = json!({ "iv": "09".repeat(16), "salt": "07".repeat(16) });
    }
    let header = zipped(header.to_string().as_bytes());
    let mut out = MAGIC.to_vec();
    out.extend((header.len() as u32).to_le_bytes());
    out.extend(header);
    out.extend(body);
    out
}

/// And as the one before did.
fn before(what: &Value, password: &str) -> Vec<u8> {
    let mut body = zipped(what.to_string().as_bytes());
    let pad = BLOCK - body.len() % BLOCK;
    body.extend(vec![pad as u8; pad]);
    let key = Sha256::digest(password.as_bytes());
    let cipher = Aes256::new(&key);
    let mut out = vec![3u8; BLOCK];
    for (n, block) in body.as_chunks::<BLOCK>().0.iter().enumerate() {
        let mut block: Vec<u8> = block
            .iter()
            .zip(&out[n * BLOCK..])
            .map(|(a, b)| a ^ b)
            .collect();
        cipher.encrypt_block(GenericArray::from_mut_slice(&mut block));
        out.extend(block);
    }
    out
}

fn read(bytes: Vec<u8>, password: &str) -> Result<Export, Wrong> {
    Sealed::of(bytes, true)?.read(password)
}

fn press(code: u16, with: &[&str]) -> Value {
    let with: Vec<_> = with
        .iter()
        .map(|with| json!({ "modifier": with }))
        .collect();
    json!({
        "locality": "Global",
        "kind": { "type": "SingleStep", "shortcut": {
            "key": { "type": "LayoutIndependent", "code": code }, "modifiers": with,
        }},
    })
}

fn a_week() -> Value {
    let app = |name: &str| format!("c:r:applications::*::application::=::/Applications/{name}.app");
    let twice = json!({ "kind": { "type": "DoubleTap", "modifier": "Meta" } });
    json!({
        "settings": {
            "general": { "globalHotkey": press(49, &["Alt"]) },
            "commands": [
                { "id": app("Music"), "extensionId": "e:r:applications", "favoriteOrder": 1 },
                { "id": app("Mail"), "alias": "m", "favoriteOrder": 0,
                  "macosHotkey": press(46, &["Meta", "Shift"]) },
                { "id": app("Maps"), "macosHotkey": twice },
                { "id": app("Chess") },
                { "id": "c:r:clipboard-history::-::history", "macosHotkey": press(9, &["Alt"]) },
                { "id": "c:r:quicklinks::-::8c1f6f0e-films", "alias": "f" },
                { "id": "c:other/person/thing", "alias": "x" },
            ],
        },
        "quicklinks": { "quicklinks": [
            { "id": "8c1f6f0e-films", "name": "Films", "link": "https://films.example/find?q={Query}" },
            { "name": "Handbook", "link": "https://handbook.example/" },
            { "name": "Downloads", "link": "~/Downloads" },
            { "name": "Both", "link": "https://two.example/{argument name=\"a\"}/{clipboard}" },
        ]},
        "snippets": { "snippets": [
            { "title": "Address", "text": "Harbour Street 12\nLisbon", "keyword": ";a" },
            { "title": "Today", "text": "It is {date format=\"yyyy\"}." },
            { "title": "Code", "text": "fn main() { }" },
        ]},
        "clipboardHistory": { "items": [{ "text": "a thing" }] },
        "windowLayouts": { "layouts": [] },
        "nodeExtensions": { "installed": ["one"] },
    })
}

#[test]
fn it_reads_what_it_can_and_says_what_stays() {
    let export = read(now(&a_week(), Some(PASSWORD)), PASSWORD).unwrap();
    assert!(export.of_a_mac);
    let apps: Vec<_> = export.apps.iter().map(|app| app.path.as_str()).collect();
    // What was pinned comes first, in its order, and what nobody touched not.
    let at = |name: &str| format!("/Applications/{name}.app");
    assert_eq!(apps, [at("Mail"), at("Music"), at("Maps")]);
    assert_eq!(export.apps[0].own.word.as_deref(), Some("m"));
    assert_eq!(
        export.apps[0].own.keys,
        Some(Keys::At(46, [true, true, false, false]))
    );
    assert_eq!(export.apps[2].own.keys, Some(Keys::Other));
    assert_eq!(
        export.opens,
        Some(Keys::At(49, [false, false, true, false]))
    );
    assert_eq!(
        export.copied,
        Some(Keys::At(9, [false, false, true, false]))
    );
    let links: Vec<_> = export.links.iter().map(|link| &link.leads).collect();
    assert_eq!(
        links,
        [
            &Leads::Search("https://films.example/find?q={query}".into()),
            &Leads::Page("https://handbook.example/".into()),
            &Leads::Elsewhere,
            &Leads::Elsewhere,
        ]
    );
    assert_eq!(export.links[0].own.word.as_deref(), Some("f"));
    let fills: Vec<_> = export.words.iter().map(|words| words.fills).collect();
    assert_eq!(fills, [false, true, false]);
    assert_eq!(export.words[0].short.as_deref(), Some(";a"));
    assert_eq!(export.commands, 1);
    assert_eq!(export.stays, [Part::Extensions, Part::Copied]);
}

/// The same week as a file, for those that bring it over. Written by
/// [`it_is_written`].
const MADE: &[u8] = include_bytes!("made.export");

#[test]
#[ignore = "writes the file the other tests bring over"]
fn it_is_written() {
    let at = concat!(env!("CARGO_MANIFEST_DIR"), "/src/launcher/made.export");
    std::fs::write(at, now(&a_week(), Some(PASSWORD))).unwrap();
}

#[test]
fn the_made_file_is_that_week() {
    let made = read(MADE.to_vec(), PASSWORD).unwrap();
    assert_eq!(made, read(now(&a_week(), None), "").unwrap());
}

#[test]
fn a_wrong_password_gives_nothing_and_the_right_one_still_opens_it() {
    let sealed = Sealed::of(now(&a_week(), Some(PASSWORD)), true).unwrap();
    assert!(sealed.is_locked());
    for wrong in ["", "correct hors", "correct horse "] {
        assert_eq!(sealed.read(wrong), Err(Wrong::Password));
    }
    assert_eq!(sealed.read(PASSWORD).unwrap().apps.len(), 3);
    let open = Sealed::of(now(&a_week(), None), true).unwrap();
    assert!(!open.is_locked());
    assert_eq!(open.read("").unwrap().apps.len(), 3);
}

#[test]
fn the_version_before_is_read_too() {
    let was = json!({
        "raycast_version": "1.104.0",
        "builtin_package_rootSearch": { "rootSearch": [
            { "key": "application_/Applications/Mail.app", "type": "app",
              "hotkey": "Command-Shift-46", "alias": "m" },
            { "key": "builtin_command_clipboardHistory", "hotkey": "Option-9" },
        ]},
        "builtin_package_snippets": { "snippets": [{ "name": "Address", "text": "Harbour Street" }] },
        "builtin_package_quicklinks": { "quicklinks": [
            { "name": "Films", "link": "https://films.example/?q=%7Bquery%7D" },
        ]},
        "builtin_package_windowManagement": { "layouts": [1] },
    });
    let sealed = Sealed::of(before(&was, PASSWORD), true).unwrap();
    assert_eq!(sealed.read("another one"), Err(Wrong::Password));
    let export = sealed.read(PASSWORD).unwrap();
    assert_eq!(export.apps[0].path, "/Applications/Mail.app");
    assert_eq!(
        export.apps[0].own.keys,
        Some(Keys::At(46, [true, true, false, false]))
    );
    assert_eq!(
        export.copied,
        Some(Keys::At(9, [false, false, true, false]))
    );
    assert_eq!(export.words[0].name, "Address");
    assert_eq!(
        export.links[0].leads,
        Leads::Search("https://films.example/?q={query}".into())
    );
    assert_eq!(export.stays, [Part::Windows]);
}

#[test]
fn a_file_that_is_something_else_or_was_cut_is_refused() {
    let whole = now(&a_week(), Some(PASSWORD));
    for cut in [0, 5, 9, 14, 40, whole.len() / 2, whole.len() - 1] {
        assert!(read(whole[..cut].to_vec(), PASSWORD).is_err(), "{cut}");
    }
    assert_eq!(read(b"RAYCFG4\nmore".to_vec(), ""), Err(Wrong::Newer));
    assert_eq!(read(zipped(b"[1, 2]"), ""), Err(Wrong::Other));
    assert_eq!(read(zipped(b"{\"a\": 1}"), ""), Err(Wrong::Other));
    // Only a file of that name can be an old one that is locked.
    assert_eq!(Sealed::of(vec![1; 64], false).err(), Some(Wrong::Other));
    let mut long = MAGIC.to_vec();
    long.extend(u32::MAX.to_le_bytes());
    assert_eq!(read(long, ""), Err(Wrong::Other));
}
