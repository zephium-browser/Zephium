//! Native menu text in the interface language. The frame's translations are
//! embedded; only the language shown is parsed, when it is chosen. A string
//! not yet translated, or English itself, is the text the menu was built with.

use std::collections::HashMap;
use std::sync::RwLock;

const DICTIONARIES: &[(&str, &str)] = &[
    ("de", include_str!("../../frame/messages/de.json")),
    ("es", include_str!("../../frame/messages/es.json")),
    ("fr", include_str!("../../frame/messages/fr.json")),
    ("it", include_str!("../../frame/messages/it.json")),
    ("ja", include_str!("../../frame/messages/ja.json")),
    ("ko", include_str!("../../frame/messages/ko.json")),
    ("pt-BR", include_str!("../../frame/messages/pt-BR.json")),
    ("ru", include_str!("../../frame/messages/ru.json")),
    ("tr", include_str!("../../frame/messages/tr.json")),
    ("uk", include_str!("../../frame/messages/uk.json")),
    ("zh-CN", include_str!("../../frame/messages/zh-CN.json")),
    ("zh-TW", include_str!("../../frame/messages/zh-TW.json")),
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
pub(crate) fn set_language(preference: Option<&str>) -> bool {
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
pub(crate) fn shutdown_reason() -> String {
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
pub(crate) fn message(key: &str, english: &str) -> String {
    text(key, english)
}

/// A menu label in the interface language, looked up by its English text:
/// "Split View…" is `native_split_view_more` in `frame/messages`.
pub(crate) fn label(english: &str) -> String {
    text(&key(english), english)
}

pub(crate) fn key(english: &str) -> String {
    if english == "New window" {
        return "menu_new_window".into();
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_language_uses_the_first_matching_tag() {
        for (tags, expected) in [
            (["pt-br", "fr"], "pt-BR"),
            (["pt-BR-u-nu-latn", "fr"], "pt-BR"),
            (["zh-cn", "de"], "zh-CN"),
            (["ZH_hAnT_HK", "it"], "zh-TW"),
            (["zh-Hans-SG", "en"], "zh-CN"),
            (["DE-at", "fr"], "de"),
            (["EN-us", "fr"], "en"),
            (["enochian", "uk"], "uk"),
            (["pt-PT", "fr-CA"], "fr"),
            (["zh-Hantish", "fr"], "fr"),
            (["es-419", "en"], "es"),
        ] {
            assert_eq!(
                tags.into_iter().find_map(translated),
                Some(expected),
                "{tags:?}"
            );
        }
    }

    #[test]
    fn every_shipped_language_is_embedded_and_parses() {
        for (locale, text) in DICTIONARIES {
            let strings: HashMap<String, String> = serde_json::from_str(text).unwrap();
            assert!(strings.len() > 1000, "{locale}");
        }
        assert_eq!(translated("de-AT"), Some("de"));
        assert_eq!(translated("pt-BR"), Some("pt-BR"));
        assert_eq!(translated("zh-Hant-TW"), Some("zh-TW"));
        assert_eq!(translated("zh-Hans-CN"), Some("zh-CN"));
        assert_eq!(translated("nl"), None);
        assert_eq!(key("Split View…"), "native_split_view_more");
        assert_eq!(key("New window"), "menu_new_window");
        assert_eq!(key("Appearance: System"), "native_appearance_system");
    }

    #[test]
    fn a_chosen_language_translates_and_english_falls_back() {
        assert!(set_language(Some("fr")));
        assert!(!set_language(Some("fr")));
        assert_eq!(text("new_tab", "New Tab"), "Nouvel onglet");
        assert_eq!(text("native_not_a_key", "Fallback"), "Fallback");
        assert!(set_language(Some("en")));
        assert_eq!(text("new_tab", "New Tab"), "New Tab");
    }

    #[test]
    fn shutdown_and_update_prompts_are_translated_into_every_language() {
        for (locale, text) in DICTIONARIES {
            let strings: HashMap<String, String> = serde_json::from_str(text).unwrap();
            for key in [
                "native_unsaved_changes",
                "native_unsaved_changes_message",
                "shutdown_saving_session",
                "native_relaunch_to_update",
                "native_relaunch",
                "native_relaunch_stops_downloads_work",
                "native_relaunch_stops_downloads",
                "native_relaunch_stops_work",
                "native_zephium_update_postponed",
                "native_update_postponed_message",
                "native_quit_anyway",
                "native_cancel",
                "native_recently_closed",
            ] {
                assert!(
                    strings.get(key).is_some_and(|text| !text.is_empty()),
                    "{locale} lacks {key}"
                );
            }
        }
    }

    #[test]
    fn every_native_label_has_an_english_message_to_translate() {
        let english: HashMap<String, String> =
            serde_json::from_str(include_str!("../../frame/messages/en.json")).unwrap();
        let sources = [
            include_str!("lib.rs"),
            include_str!("spaces.rs"),
            include_str!("help.rs"),
            include_str!("recently_closed.rs"),
            include_str!("resource_close.rs"),
            include_str!("updates.rs"),
        ];
        let labels = sources.iter().flat_map(|source| {
            source
                .split("menu_text::label(\"")
                .skip(1)
                // The tab and bookmark menus: `item(0, "Refresh", …)`.
                .chain(source.split("item(").skip(1).filter_map(|rest| {
                    let (index, rest) = rest.split_once(", \"")?;
                    index.parse::<usize>().is_ok().then_some(rest)
                }))
                .filter_map(|rest| rest.split_once('"').map(|(label, _)| label))
                .filter(|label| label.chars().next().is_some_and(char::is_uppercase))
        });
        for label in labels.chain(
            zephium_core::commands::REGISTRY
                .iter()
                .map(|command| command.title),
        ) {
            assert_eq!(
                english.get(&key(label)).map(String::as_str),
                Some(label),
                "{label}"
            );
        }
    }
}
