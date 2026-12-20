use super::super::settings_owned::Row;
use super::*;
include!(concat!(env!("OUT_DIR"), "/messages.rs"));
const LANGUAGES: [(&str, &str); 14] = [
    ("system", "System"),
    ("de", "Deutsch"),
    ("en", "English"),
    ("es", "Español"),
    ("fr", "Français"),
    ("it", "Italiano"),
    ("ja", "日本語"),
    ("ko", "한국어"),
    ("pt-BR", "Português (Brasil)"),
    ("ru", "Русский"),
    ("tr", "Türkçe"),
    ("uk", "Українська"),
    ("zh-CN", "简体中文"),
    ("zh-TW", "繁體中文"),
];
fn system() -> &'static str {
    static TAG: std::sync::LazyLock<&'static str> = std::sync::LazyLock::new(|| {
        let locale = sys_locale::get_locale().unwrap_or_default();
        let lower = locale.to_ascii_lowercase();
        if lower.starts_with("zh")
            && (lower.contains("hant") || lower.contains("-tw") || lower.contains("-hk"))
        {
            return "zh-TW";
        }
        let primary = lower.split(['-', '_']).next().unwrap_or_default();
        LANGUAGES
            .iter()
            .find(|(tag, _)| tag.split('-').next() == Some(primary))
            .map_or("en", |v| v.0)
    });
    *TAG
}
impl Shell {
    pub(in crate::shell) fn tr(&self, label: &'static str) -> &'static str {
        match self.store.state.settings.value.values.get(&P::Language) {
            Some(V::Text(lang)) if lang != "system" => translate(lang, label),
            _ => translate(system(), label),
        }
    }
    pub(super) fn language_rows(&self, cx: &Context<Self>) -> Vec<Row> {
        let languages = |key, label, about: &str| {
            let selected = self.word(key, "system");
            self.choice(
                key,
                label,
                about.into(),
                LANGUAGES
                    .iter()
                    .map(|(tag, language)| (self.tr(language).into(), V::Text((*tag).into())))
                    .collect(),
                LANGUAGES
                    .iter()
                    .position(|(tag, _)| *tag == selected)
                    .unwrap_or_default(),
                cx,
            )
        };
        vec![
            (
                "language interface menus settings translation display system".into(),
                languages(
                    P::Language,
                    "Interface language",
                    "Navigation changes immediately. Untranslated text stays in English.",
                ),
            ),
            (
                "languages pages websites preferred browser translate".into(),
                languages(
                    P::PageLanguage,
                    "Preferred website languages",
                    "New pages that check your browser language see this choice first.",
                ),
            ),
            (
                "spelling check typing corrections dictionary".into(),
                self.switch(
                    P::Spelling,
                    "Check spelling",
                    self.is_on(P::Spelling, true),
                    "Use system spelling on new pages. Sites can choose their own settings.",
                    cx,
                ),
            ),
        ]
    }
}
