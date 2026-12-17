//! Native menu text in the interface language. The shared translations are
//! embedded; only the language shown is parsed, when it is chosen. A string
//! not yet translated, or English itself, is the text the menu was built with.

use std::collections::HashMap;
use std::sync::RwLock;

const DICTIONARIES: &[(&str, &str)] = &[
    ("de", include_str!("../../../locales/de.json")),
    ("es", include_str!("../../../locales/es.json")),
    ("fr", include_str!("../../../locales/fr.json")),
    ("it", include_str!("../../../locales/it.json")),
    ("ja", include_str!("../../../locales/ja.json")),
    ("ko", include_str!("../../../locales/ko.json")),
    ("pt-BR", include_str!("../../../locales/pt-BR.json")),
    ("ru", include_str!("../../../locales/ru.json")),
    ("tr", include_str!("../../../locales/tr.json")),
    ("uk", include_str!("../../../locales/uk.json")),
    ("zh-CN", include_str!("../../../locales/zh-CN.json")),
    ("zh-TW", include_str!("../../../locales/zh-TW.json")),
];

static SHOWN: RwLock<Option<(&'static str, HashMap<String, String>)>> = RwLock::new(None);

fn translated(tag: &str) -> Option<&'static str> {
    let normalized = tag.to_ascii_lowercase().replace('_', "-");
    let mut tag = normalized.as_str();
    loop {
        match tag {
            // English ends the search even though it has no menu dictionary.
            "en" => return Some("en"),
            "zh-hant" => return Some("zh-TW"),
            "zh-hans" => return Some("zh-CN"),
            _ => {}
        }
        if let Some((locale, _)) = DICTIONARIES
            .iter()
            .find(|(locale, _)| locale.eq_ignore_ascii_case(tag))
        {
            return Some(*locale);
        }
        tag = tag.rsplit_once('-')?.0;
    }
}

/// Follows `ui.language`, resolving "system" the way the frame does: the
/// first of the system's languages Zephium is translated into. Returns
/// whether the language shown changed, so the menus can be rebuilt.
pub fn set_language(preference: Option<&str>) -> bool {
    let wanted = match preference {
        Some(tag) if tag != "system" => translated(tag),
        _ => zephium_voice::preferred_languages()
            .iter()
            .find_map(|tag| translated(tag)),
    }
    .filter(|locale| *locale != "en");
    let mut shown = SHOWN
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if shown.as_ref().map(|(locale, _)| *locale) == wanted {
        return false;
    }
    *shown = wanted.and_then(|locale| {
        let (_, text) = DICTIONARIES.iter().find(|(known, _)| *known == locale)?;
        Some((locale, serde_json::from_str(text).ok()?))
    });
    true
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
pub fn shutdown_reason() -> String {
    text("shutdown_saving_session", "Saving your browsing session")
}

/// The menu text for `key`, or `english` while the interface is English or
/// the key has no translation.
fn text(key: &str, english: &str) -> String {
    SHOWN
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .as_ref()
        .and_then(|(_, strings)| strings.get(key))
        .filter(|text| !text.is_empty())
        .cloned()
        .unwrap_or_else(|| english.to_owned())
}

/// A longer native text under its own key, or `english` while the interface
/// is English or the key has no translation.
pub fn message(key: &str, english: &str) -> String {
    text(key, english)
}

pub fn new_task() -> String {
    label("New Task…")
}

/// A menu label in the interface language, looked up by its English text:
/// "Split View…" is `native_split_view_more` in `locales`.
pub fn label(english: &str) -> String {
    text(&key(english), english)
}

pub fn key(english: &str) -> String {
    let mut key = String::from("native");
    for word in english
        .replace('…', " more")
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
    {
        key.push('_');
        key.push_str(&word.to_ascii_lowercase());
    }
    key
}
