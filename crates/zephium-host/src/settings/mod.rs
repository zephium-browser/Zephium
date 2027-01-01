pub mod account;
pub mod provider;
pub mod rules;
pub mod services;
use crate::{
    keymap::*,
    owner::{Owner, Result},
};
use std::{
    collections::BTreeMap,
    sync::{Arc, OnceLock, Weak},
};
use zephium_core::{
    ports::{
        engine::Engine,
        store::{AppSettingReadback, Store},
    },
    preferences::*,
};
use zephium_engine::WebviewEngine;
use zephium_store::SqliteStore;

#[derive(Clone, Default)]
pub struct Settings {
    rules: Arc<rules::Rules>,
    pub values: BTreeMap<Preference, PreferenceValue>,
    pub keymap: Arc<[KeymapEntry]>,
}
pub const PROXY_ERROR: &str =
    "Couldn’t use this profile’s proxy. Check the proxy settings and try again.";

impl Settings {
    pub(crate) fn private(&self) -> Self {
        use Preference::*;
        let mut values = BTreeMap::new();
        for spec in SETTINGS {
            let key = spec.key;
            match key {
                Appearance | Accent | Material | Motion | Styles | VoiceLanguage | Language
                | PageLanguage | Spelling | Density | Contrast | Theme | CustomTheme
                | ThemeContrast | Tint | Font | FontSize | CodeFont | Sidebar | Width | Engine
                | Map | Shortcuts | CustomSearch | Zoom | Position | External | Close
                | CloseButton | SwitchOpen | Proxy | ProxyAddress | Protection | Sleep | After
                | Memory | Exceptions | Blocked | Character | CharacterName | Coders => {
                    if let Some(value) = self.values.get(&key) {
                        values.insert(key, value.clone());
                    }
                }
                SpeakAnswers | CurrencyRates | ShortAnswers | Suggestions | History | Updates
                | Outside | Agents | Work | Screenshots | Notes | Tasks | Time | Track | Breaks
                | Pip | KeepPasswords | PageWords | SessionTools => {
                    values.insert(key, PreferenceValue::Switch(false));
                }
                OwnSetup | AgentRules | AnswerModel | Thinking | FirstStart | Startup
                | StartupPages | Home | NewPage | Archive | Models | SidebarRows | Tools
                | Retention | Minutes | Goal | ClearOnQuit | SystemTold => {}
            }
        }
        Self {
            rules: Default::default(),
            values,
            keymap: self.keymap.clone(),
        }
    }

    pub(crate) fn checked_proxy(&self) -> Result<Option<zephium_core::proxy::ProxyServer>> {
        match self.value(Preference::Proxy) {
            PreferenceValue::Text(mode) if mode == "system" => Ok(None),
            _ => self.proxy().map(Some).ok_or(PROXY_ERROR),
        }
    }

    fn startup_pages(&self) -> &str {
        match self.values.get(&Preference::StartupPages) {
            Some(PreferenceValue::Text(pages)) => pages,
            _ => "",
        }
    }

    pub fn value(&self, key: Preference) -> PreferenceValue {
        if key == Preference::Startup
            && self.startup_pages().is_empty()
            && matches!(self.values.get(&key), Some(PreferenceValue::Text(mode)) if mode == "pages")
        {
            return key.spec().default_value();
        }
        self.values
            .get(&key)
            .cloned()
            .unwrap_or_else(|| key.spec().default_value())
    }
    pub fn shortcuts(&self) -> zephium_core::search::ShortcutRegistry {
        use zephium_core::search::ShortcutRegistry;
        match self.values.get(&Preference::Shortcuts) {
            Some(PreferenceValue::Text(raw)) => {
                ShortcutRegistry::from_setting(raw).unwrap_or_default()
            }
            _ => ShortcutRegistry::default(),
        }
    }
    pub fn search_engine(&self) -> zephium_core::search::SearchEngine {
        use zephium_core::search::SearchEngine;
        match self.value(Preference::Engine) {
            PreferenceValue::Text(name) => SearchEngine::from_id(&name).unwrap_or_default(),
            _ => SearchEngine::default(),
        }
    }

    pub fn enabled(&self, key: Preference) -> bool {
        matches!(self.value(key), PreferenceValue::Switch(true))
    }
    pub fn proxy(&self) -> Option<zephium_core::proxy::ProxyServer> {
        let text = |key| match self.values.get(&key) {
            Some(PreferenceValue::Text(s)) => s.as_str(),
            _ => "",
        };
        zephium_core::proxy::from_settings(text(Preference::Proxy), text(Preference::ProxyAddress))
    }
    pub(crate) fn may_sleep(&self, url: &str) -> bool {
        if !self.enabled(Preference::Sleep) {
            return false;
        }
        let Some(PreferenceValue::Text(sites)) = self.values.get(&Preference::Exceptions) else {
            return true;
        };
        !url::Url::parse(url).is_ok_and(|url| {
            url.host_str().is_some_and(|host| {
                sites
                    .lines()
                    .any(|site| zephium_core::time::site_covers(site, host))
            })
        })
    }
    pub(crate) fn sleep_after(&self) -> std::time::Duration {
        let minutes = match self.values.get(&Preference::After) {
            Some(PreferenceValue::Number(n)) => *n,
            _ => match self.values.get(&Preference::Memory) {
                Some(PreferenceValue::Text(mode)) if mode == "save-memory" => 5,
                Some(PreferenceValue::Text(mode)) if mode == "keep-ready" => 60,
                _ => 15,
            },
        };
        std::time::Duration::from_secs(u64::from(minutes) * 60)
    }
    pub(crate) fn page_languages(
        &self,
        engine: &WebviewEngine,
        profile: zephium_core::ids::ProfileId,
    ) {
        if let PreferenceValue::Text(language) = self.value(Preference::PageLanguage) {
            engine.page_languages(profile, language, self.enabled(Preference::Spelling));
        }
    }
    /// Whether pages are found by what stands on them.
    pub fn remembers_words(&self) -> bool {
        self.enabled(Preference::PageWords)
    }
    pub fn zoom(&self) -> u16 {
        match self.value(Preference::Zoom) {
            PreferenceValue::Number(n) => n,
            _ => unreachable!(),
        }
    }
}
pub fn search_shortcuts(
    entries: &[zephium_core::search::SearchShortcut],
) -> Option<PreferenceValue> {
    let encoded = serde_json::to_string(entries).ok()?;
    Preference::Shortcuts.decode(&encoded)
}

#[derive(Clone)]
pub enum SettingChange {
    Refresh,
    Rule(rules::Rule, Option<rules::Access>),
    Set(Preference, PreferenceValue),
    Bind {
        command: String,
        accelerator: Option<String>,
        replace: Option<&'static str>,
    },
    ResetKey(String),
    ResetKeys,
    StartupPages {
        before: String,
        after: String,
    },
    ReloadStartup,
}
pub type SettingsOwner = Owner<SettingChange, Settings>;
const WRITE: &str = "Couldn’t save settings. Try again.";
fn check_binding(outcome: KeymapOutcome) -> Result<()> {
    match outcome {
        KeymapOutcome::Applied => Ok(()),
        KeymapOutcome::Stale => Err(crate::owner::STALE),
        KeymapOutcome::Conflict { .. } => {
            Err("Another command already uses this shortcut. Clear it there first.")
        }
        KeymapOutcome::Reserved => Err("The system or a text editor needs this shortcut."),
        KeymapOutcome::Fixed => Err("This shortcut can’t be changed."),
        KeymapOutcome::Unavailable => Err(WRITE),
        _ => Err("Choose a command and a shortcut that won’t type text."),
    }
}

fn imported_display(
    store: &SqliteStore,
    profile: zephium_core::ids::ProfileId,
) -> Result<BTreeMap<Preference, PreferenceValue>> {
    match store.app_setting_readback(zephium_store::IMPORT_REPORT) {
        AppSettingReadback::Value(raw) => {
            Ok(crate::migration::display(&raw, profile).unwrap_or_default())
        }
        AppSettingReadback::Missing => Ok(BTreeMap::new()),
        AppSettingReadback::Unavailable => Err("Couldn’t read settings."),
    }
}

/// Only the look, before the profile opens. Leave migrations to the owner.
#[cfg(windows)]
pub(crate) fn opening(
    store: &SqliteStore,
    profile: zephium_core::ids::ProfileId,
    prefix: &str,
) -> Settings {
    let imported = if prefix.is_empty() {
        BTreeMap::new()
    } else {
        imported_display(store, profile).unwrap_or_default()
    };
    let keys = [Preference::Styles, Preference::Appearance];
    Settings {
        values: read_specs(store, prefix, &imported, keys.map(Preference::spec))
            .unwrap_or_default(),
        ..Settings::default()
    }
}

fn read_values(
    store: &SqliteStore,
    prefix: &str,
    imported: &BTreeMap<Preference, PreferenceValue>,
) -> Result<BTreeMap<Preference, PreferenceValue>> {
    read_specs(store, prefix, imported, SETTINGS)
}

fn read_specs(
    store: &SqliteStore,
    prefix: &str,
    imported: &BTreeMap<Preference, PreferenceValue>,
    specs: impl IntoIterator<Item = &'static SettingSpec>,
) -> Result<BTreeMap<Preference, PreferenceValue>> {
    let mut values = BTreeMap::new();
    for spec in specs {
        if !spec.available {
            continue;
        }
        match store.app_setting_readback(&format!("{prefix}{}", spec.name)) {
            AppSettingReadback::Value(text) => {
                if let Some(value) = spec.key.decode(&text) {
                    values.insert(spec.key, value);
                } else if spec.key == Preference::AgentRules {
                    return Err("Couldn’t read agent permissions.");
                } else if spec.key == Preference::Proxy {
                    return Err(PROXY_ERROR);
                }
            }
            AppSettingReadback::Unavailable => return Err("Couldn’t read settings."),
            AppSettingReadback::Missing => {
                if let Some(value) = imported.get(&spec.key) {
                    values.insert(spec.key, value.clone());
                }
            }
        }
    }
    Ok(values)
}

#[cfg(test)]
pub(crate) fn load(
    store: Arc<SqliteStore>,
    engine: Arc<OnceLock<Weak<WebviewEngine>>>,
) -> Result<(SettingsOwner, Arc<Keymap>)> {
    load_scoped(
        store,
        engine,
        String::new(),
        zephium_core::ids::ProfileId::generate(),
        Arc::default(),
    )
}
pub(crate) fn load_scoped(
    store: Arc<SqliteStore>,
    engine: Arc<OnceLock<Weak<WebviewEngine>>>,
    prefix: String,
    profile: zephium_core::ids::ProfileId,
    network: Arc<OnceLock<zephium_public_fetch::RouteSource>>,
) -> Result<(SettingsOwner, Arc<Keymap>)> {
    for (name, value) in migrations(|key| store.app_setting(&format!("{prefix}{key}"))) {
        if !store.set_app_setting(format!("{prefix}{name}"), value) {
            return Err(WRITE);
        }
    }
    if !store.flush() {
        return Err(WRITE);
    }
    let keys = Arc::new(Keymap::scoped(&store, prefix.clone()));
    let imported = if prefix.is_empty() {
        BTreeMap::new()
    } else {
        imported_display(&store, profile).unwrap_or_default()
    };
    let values = read_values(&store, &prefix, &imported)?;
    let initial = Settings {
        rules: rules::read(&values)?,
        values,
        keymap: keymap_entries(&keys, || true).into(),
    };
    let map = keys.clone();
    Ok((
        Owner::new(initial, move |change, old| {
            let mut values = old.values.clone();
            let mut proxy = false;
            let mut pending = None;
            let mut keys_changed = true;
            match change {
                SettingChange::Refresh => {
                    values = read_values(&store, &prefix, &imported)?;
                    map.reload(&store);
                    proxy = true;
                }
                SettingChange::Rule(rule, access) => {
                    let raw = old
                        .changed_rule(rule, access)
                        .ok_or("Couldn’t save this rule.")?;
                    pending = Some((Preference::AgentRules.spec().name, raw.clone()));
                    keys_changed = false;
                    values.insert(Preference::AgentRules, PreferenceValue::Text(raw));
                }
                SettingChange::ReloadStartup => {
                    for key in [Preference::Startup, Preference::StartupPages] {
                        let name = format!("{prefix}{}", key.spec().name);
                        values.remove(&key);
                        match store.app_setting_readback(&name) {
                            AppSettingReadback::Missing => {}
                            AppSettingReadback::Value(text) => {
                                values.insert(
                                    key,
                                    key.decode(&text).ok_or(
                                        "The saved startup settings are invalid. Nothing changed.",
                                    )?,
                                );
                            }
                            AppSettingReadback::Unavailable => {
                                return Err("Couldn’t read startup settings.")
                            }
                        }
                    }
                    keys_changed = false;
                }
                SettingChange::StartupPages { before, after } => {
                    if before != old.startup_pages() {
                        return Err(crate::owner::STALE);
                    }
                    let key = Preference::StartupPages;
                    let value = key
                        .decode(&after)
                        .ok_or("Check the value for this setting.")?;
                    pending = Some((key.spec().name, after));
                    keys_changed = false;
                    values.insert(key, value);
                }
                SettingChange::Set(key, value) => {
                    if key == Preference::AgentRules {
                        return Err("Change one rule at a time.");
                    }
                    if key == Preference::StartupPages {
                        return Err("Change startup pages from the list.");
                    }
                    if !key.spec().available {
                        return Err("This setting isn’t available on this system.");
                    }
                    let text = key
                        .encode(&value)
                        .ok_or("Check the value for this setting.")?;
                    if key == Preference::Startup
                        && text == "pages"
                        && old.startup_pages().is_empty()
                    {
                        return Err("Add a startup page first.");
                    }
                    let name = key.spec().name;
                    pending = Some((name, text));
                    keys_changed = false;
                    values.insert(key, value);
                    proxy = matches!(key, Preference::Proxy | Preference::ProxyAddress);
                }
                SettingChange::Bind {
                    command,
                    accelerator,
                    replace,
                } => check_binding(keymap_bind(
                    &store,
                    &map,
                    || true,
                    command,
                    accelerator,
                    replace,
                ))?,
                SettingChange::ResetKey(command) => {
                    check_binding(keymap_reset(&store, &map, || true, Some(command)))?
                }
                SettingChange::ResetKeys => {
                    check_binding(keymap_reset(&store, &map, || true, None))?
                }
            }
            let mut next = Settings {
                rules: if old.values.get(&Preference::AgentRules)
                    == values.get(&Preference::AgentRules)
                {
                    old.rules.clone()
                } else {
                    rules::read(&values)?
                },
                values,
                keymap: if keys_changed {
                    keymap_entries(&map, || true).into()
                } else {
                    old.keymap.clone()
                },
            };
            let engine = engine.get().and_then(Weak::upgrade);
            let install = |settings: &Settings| -> Result<()> {
                let Some(engine) = &engine else { return Ok(()) };
                let (send, recv) = std::sync::mpsc::sync_channel(1);
                engine.profile_proxy(
                    profile,
                    settings.checked_proxy()?,
                    Box::new(move |ok| {
                        let _ = send.send(ok);
                    }),
                );
                if recv.recv_timeout(std::time::Duration::from_secs(8)) != Ok(true) {
                    return Err("Couldn’t switch proxies while pages are open.");
                }
                Ok(())
            };
            if proxy {
                install(&next)?;
            }
            if let Some((name, text)) = pending {
                let key = format!("{prefix}{name}");
                use Preference::{Startup, StartupPages};
                if name == StartupPages.spec().name || name == Startup.spec().name {
                    if name == StartupPages.spec().name
                        && (text.is_empty() || old.startup_pages().is_empty())
                        && matches!(old.values.get(&Startup), Some(PreferenceValue::Text(mode)) if mode == "pages")
                    {
                        next.values.insert(Startup, Startup.spec().default_value());
                    }
                    let mut pair = [Startup, StartupPages].map(|p| {
                        let raw =
                            |settings: &Settings| settings.values.get(&p).and_then(|v| p.encode(v));
                        (format!("{prefix}{}", p.spec().name), raw(old), raw(&next))
                    });
                    if name == Startup.spec().name {
                        for (p, (key, before, after)) in
                            [Startup, StartupPages].into_iter().zip(&mut pair)
                        {
                            if before.is_none()
                                && let AppSettingReadback::Value(raw) =
                                    store.app_setting_readback(key)
                                && p.decode(&raw).is_none()
                            {
                                if after.is_none() {
                                    *after = Some(raw.clone());
                                }
                                *before = Some(raw);
                            }
                        }
                    }
                    return match store.replace_setting_pair(pair) {
                        Some(true) => Ok(next),
                        Some(false) => Err(crate::owner::STALE),
                        None => Err(WRITE),
                    };
                }
                if !store.set_app_setting(key.clone(), text.clone())
                    || !store.flush()
                    || store.app_setting_readback(&key) != AppSettingReadback::Value(text.clone())
                {
                    if proxy {
                        install(old)?;
                    }
                    return Err(WRITE);
                }
                if map.follow_preference(name, &text) {
                    next.keymap = keymap_entries(&map, || true).into();
                }
            }
            if let Some(engine) = &engine
                && [Preference::PageLanguage, Preference::Spelling]
                    .iter()
                    .any(|k| next.values.get(k) != old.values.get(k))
            {
                next.page_languages(engine, profile);
            }
            // A half-typed manual proxy leaves our requests on the route they
            // had; the engine has already refused it where pages exist.
            if proxy
                && let Some(routes) = network.get()
                && let Ok(chosen) = next.checked_proxy()
            {
                routes.set_app_proxy(chosen);
            }
            if let Some(engine) = engine
                && matches!(
                    next.values.get(&Preference::Pip),
                    Some(PreferenceValue::Switch(false))
                )
                && old.values.get(&Preference::Pip) != next.values.get(&Preference::Pip)
            {
                engine.cancel_automatic_pip();
            }
            Ok(next)
        }),
        keys,
    ))
}

#[cfg(windows)]
#[test]
fn opening_look_reads_only_the_selected_profiles_display_settings() {
    let store = SqliteStore::in_memory().unwrap();
    let id = zephium_core::ids::ProfileId::generate();
    let prefix = format!("{id}.");
    assert!(store.set_app_setting("appearance".into(), "dark".into()));
    assert!(store.set_app_setting("ui.styles".into(), "{}".into()));
    assert!(store.set_app_setting(format!("{prefix}appearance"), "light".into()));
    let sidebar = Preference::Sidebar.spec().name;
    assert!(store.set_app_setting(format!("{prefix}{sidebar}"), "hidden".into()));
    assert!(store.flush());
    let look = opening(&store, id, &prefix);
    assert_eq!(look.values.len(), 1);
    assert!(matches!(
        look.value(Preference::Appearance),
        PreferenceValue::Text(value) if value == "light"
    ));
}

#[test]
fn unavailable_import_report_is_not_a_missing_default() {
    use std::time::{Duration, Instant};
    use zephium_core::ports::store::StoreShutdownOutcome;
    let store = SqliteStore::in_memory().unwrap();
    let id = zephium_core::ids::ProfileId::generate();
    assert!(imported_display(&store, id).unwrap().is_empty());
    assert_eq!(
        store.shutdown_until(Instant::now() + Duration::from_secs(30)),
        StoreShutdownOutcome::Clean
    );
    assert!(imported_display(&store, id).is_err());
}

#[tokio::test]
async fn shortcut_collision_preserves_the_original_binding_and_settings_reopen() {
    let store = Arc::new(SqliteStore::in_memory().unwrap());
    assert!(store.set_app_setting("ui.text-size".into(), "large".into()));
    let open = || load(store.clone(), Arc::default()).unwrap().0;
    let settings = open();
    let initial = settings.latest();
    let mut keys = initial
        .value
        .keymap
        .iter()
        .filter(|k| k.customizable && k.accelerator.is_some());
    let a = keys.next().unwrap();
    let b = keys.next().unwrap();
    let reply = settings
        .ask(SettingChange::Bind {
            command: a.id.clone(),
            accelerator: b.accelerator.clone(),
            replace: None,
        })
        .unwrap()
        .await
        .unwrap();
    assert!(reply.unwrap_err().contains("already uses"));
    assert!(settings
        .ask(SettingChange::Set(
            Preference::Zoom,
            PreferenceValue::Number(125)
        ))
        .unwrap()
        .await
        .unwrap()
        .is_ok());
    assert!(settings.drain().await);
    let reopened = open();
    let value = reopened.latest();
    assert_eq!(value.value.zoom(), 125);
    for expected in [a, b] {
        assert_eq!(
            value
                .value
                .keymap
                .iter()
                .find(|k| k.id == expected.id)
                .unwrap()
                .accelerator,
            expected.accelerator
        );
    }
    assert!(matches!(
        value.value.value(Preference::FontSize),
        PreferenceValue::Number(15)
    ));
    assert!(reopened
        .ask(SettingChange::Set(
            Preference::Zoom,
            Preference::Zoom.spec().default_value()
        ))
        .unwrap()
        .await
        .unwrap()
        .is_ok());
    assert!(reopened.drain().await);
    let restored = open();
    assert_eq!(restored.latest().value.zoom(), 100);
    assert!(matches!(
        restored.latest().value.value(Preference::FontSize),
        PreferenceValue::Number(15)
    ));
    assert!(restored.drain().await);
}

#[tokio::test]
async fn resetting_a_displaced_shortcut_cannot_duplicate_a_saved_binding() {
    let store = Arc::new(SqliteStore::in_memory().unwrap());
    let open = || load(store.clone(), Arc::default()).unwrap().0;
    let settings = open();
    let keys = settings
        .latest()
        .value
        .keymap
        .iter()
        .find(|e| e.id == "tab.close")
        .unwrap()
        .accelerator
        .clone()
        .unwrap();
    let take = |command: &str, from: &'static str| SettingChange::Bind {
        command: command.into(),
        accelerator: Some(keys.clone()),
        replace: Some(from),
    };
    let ask = async |change| settings.ask(change).unwrap().await.unwrap();
    ask(take("tab.new", "tab.close")).await.unwrap();
    let saved = store.app_setting("keymap").unwrap();
    let reset = SettingChange::ResetKey("tab.close".into());
    assert!(ask(reset).await.unwrap_err().contains("already uses"));
    assert_eq!(store.app_setting("keymap").as_deref(), Some(saved.as_str()));
    assert!(settings.drain().await);
    let reopened = open();
    let owners = || {
        reopened
            .latest()
            .value
            .keymap
            .iter()
            .filter(|e| e.accelerator.as_ref() == Some(&keys))
            .map(|e| e.id.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(owners(), ["tab.new"]);
    reopened
        .ask(take("tab.close", "tab.new"))
        .unwrap()
        .await
        .unwrap()
        .unwrap();
    assert_eq!(owners(), ["tab.close"]);
    assert!(reopened.drain().await);
}

#[tokio::test]
async fn freeing_a_shortcut_invalidates_approval_and_preserves_the_other_binding() {
    let store = Arc::new(SqliteStore::in_memory().unwrap());
    let open = || load(store.clone(), Arc::default()).unwrap().0;
    let settings = open();
    let alternate = if cfg!(target_os = "macos") {
        "tab.next.alt"
    } else {
        "nav.reload.alt"
    };
    let initial = settings.latest();
    let keys = |id: &str| {
        initial
            .value
            .keymap
            .iter()
            .find(|e| e.id == id)
            .unwrap()
            .accelerator
            .clone()
            .unwrap()
    };
    let other = keys(alternate);
    let close = keys("tab.close");
    let ask = async |change| settings.ask(change).unwrap().await.unwrap();
    ask(SettingChange::Bind {
        command: "tab.new".into(),
        accelerator: Some(other.clone()),
        replace: Some(alternate),
    })
    .await
    .unwrap();
    let pending = SettingChange::Bind {
        command: "tab.new".into(),
        accelerator: Some(close.clone()),
        replace: Some("tab.close"),
    };
    ask(SettingChange::Bind {
        command: "tab.close".into(),
        accelerator: None,
        replace: None,
    })
    .await
    .unwrap();
    let saved = store.app_setting("keymap").unwrap();
    assert_eq!(ask(pending).await, Err(crate::owner::STALE));
    assert_eq!(store.app_setting("keymap").as_deref(), Some(saved.as_str()));
    ask(SettingChange::ResetKey("tab.close".into()))
        .await
        .unwrap();
    assert!(settings.drain().await);
    let reopened = open();
    let latest = reopened.latest();
    let entry = |id: &str| latest.value.keymap.iter().find(|e| e.id == id).unwrap();
    assert_eq!(entry("tab.close").accelerator, Some(close));
    assert_eq!(entry("tab.new").accelerator, Some(other));
    assert!(entry(alternate).customized && entry(alternate).accelerator.is_none());
    assert!(reopened.drain().await);
}

#[tokio::test]
async fn fixed_pane_shortcut_cannot_be_taken() {
    let store = Arc::new(SqliteStore::in_memory().unwrap());
    let open = || load(store.clone(), Arc::default()).unwrap().0;
    let settings = open();
    let initial = settings.latest();
    let fixed = "work.pane.openInBrowse";
    let keys = |view: &Settings, id: &str| {
        view.keymap
            .iter()
            .find(|e| e.id == id)
            .unwrap()
            .accelerator
            .clone()
    };
    let chord = keys(&initial.value, fixed);
    assert!(chord.is_some());
    let usual = keys(&initial.value, "tab.new");
    let saved = store.app_setting("keymap");
    for replace in [None, Some(fixed)] {
        let reply = settings
            .ask(SettingChange::Bind {
                command: "tab.new".into(),
                accelerator: chord.clone(),
                replace,
            })
            .unwrap()
            .await
            .unwrap();
        assert_eq!(reply, Err("This shortcut can’t be changed."));
        assert_eq!(store.app_setting("keymap"), saved);
    }
    assert!(settings.drain().await);
    let reopened = open();
    let view = reopened.latest();
    assert_eq!(keys(&view.value, "tab.new"), usual);
    assert_eq!(keys(&view.value, fixed), chord);
    assert!(reopened.drain().await);
}

#[tokio::test]
async fn removing_the_last_startup_page_commits_both_choices_or_neither() {
    use Preference::{Startup, StartupPages};
    let store = Arc::new(SqliteStore::in_memory().unwrap());
    let id = zephium_core::ids::ProfileId::generate();
    let prefix = format!("{id}.");
    let mode = format!("{prefix}{}", Startup.spec().name);
    let list = format!("{prefix}{}", StartupPages.spec().name);
    let first = "https://first.example/";
    let other = "https://other.example/";
    for (name, value) in [
        (Startup.spec().name, "new-tab"),
        (StartupPages.spec().name, first),
        (mode.as_str(), "pages"),
        (list.as_str(), first),
    ] {
        assert!(store.set_app_setting(name.into(), value.into()));
    }
    let open = || {
        load_scoped(
            store.clone(),
            Arc::default(),
            prefix.clone(),
            id,
            Arc::default(),
        )
        .unwrap()
        .0
    };
    let edit = |before: &str, after: &str| SettingChange::StartupPages {
        before: before.into(),
        after: after.into(),
    };
    let owner = open();
    let ask = async |change| owner.ask(change).unwrap().await.unwrap();
    let select = |name: &str| SettingChange::Set(Startup, PreferenceValue::Text(name.into()));
    assert_eq!(ask(edit(other, "")).await, Err(crate::owner::STALE));
    assert_eq!(
        ask(edit(first, "\n")).await,
        Err("Check the value for this setting.")
    );
    assert_eq!(store.app_setting(&mode).as_deref(), Some("pages"));
    assert_eq!(store.app_setting(&list).as_deref(), Some(first));
    assert!(store.set_app_setting(list.clone(), other.into()));
    assert!(store.flush());
    assert_eq!(ask(edit(first, "")).await, Err(crate::owner::STALE));
    assert_eq!(ask(select("new-tab")).await, Err(crate::owner::STALE));
    assert_eq!(store.app_setting(&mode).as_deref(), Some("pages"));
    assert_eq!(store.app_setting(&list).as_deref(), Some(other));
    ask(SettingChange::ReloadStartup).await.unwrap();
    assert_eq!(owner.latest().value.startup_pages(), other);
    ask(edit(other, "")).await.unwrap();
    assert_eq!(ask(select("pages")).await, Err("Add a startup page first."));
    assert_eq!(store.app_setting(&mode).as_deref(), Some("continue"));
    assert_eq!(store.app_setting(&list).as_deref(), Some(""));
    ask(select("new-tab")).await.unwrap();
    ask(edit("", first)).await.unwrap();
    ask(edit(first, "")).await.unwrap();
    assert!(owner.drain().await);
    let reopened = open();
    assert!(reopened.latest().value.value(Startup) == PreferenceValue::Text("new-tab".into()));
    assert_eq!(reopened.latest().value.startup_pages(), "");
    assert!(reopened.drain().await);
    assert_eq!(
        store.app_setting(Startup.spec().name).as_deref(),
        Some("new-tab")
    );
    assert_eq!(
        store.app_setting(StartupPages.spec().name).as_deref(),
        Some(first)
    );
}

#[tokio::test]
async fn adding_a_startup_page_never_reactivates_saved_pages_or_replaces_invalid_data() {
    use Preference::{Startup, StartupPages};
    let mode = Startup.spec().name;
    let list = StartupPages.spec().name;
    for (prior, prior_mode) in [
        (None, None),
        (None, Some("pages")),
        (Some(""), Some("pages")),
        (Some("not a page"), Some("pages")),
    ] {
        let store = Arc::new(SqliteStore::in_memory().unwrap());
        if let Some(text) = prior_mode {
            assert!(store.set_app_setting(mode.into(), text.into()));
        }
        if let Some(text) = prior {
            assert!(store.set_app_setting(list.into(), text.into()));
        }
        let owner = load(store.clone(), Arc::default()).unwrap().0;
        assert!(owner.latest().value.value(Startup) == Startup.spec().default_value());
        let ask = async |change| owner.ask(change).unwrap().await.unwrap();
        let page = "https://first.example/";
        let change = SettingChange::StartupPages {
            before: String::new(),
            after: page.into(),
        };
        if prior == Some("not a page") {
            assert_eq!(ask(change).await, Err(crate::owner::STALE));
            assert_eq!(
                ask(SettingChange::ReloadStartup).await,
                Err("The saved startup settings are invalid. Nothing changed.")
            );
            assert_eq!(store.app_setting(mode).as_deref(), Some("pages"));
            assert_eq!(store.app_setting(list).as_deref(), prior);
            ask(SettingChange::Set(
                Startup,
                PreferenceValue::Text("new-tab".into()),
            ))
            .await
            .unwrap();
            assert_eq!(store.app_setting(mode).as_deref(), Some("new-tab"));
            assert_eq!(store.app_setting(list).as_deref(), prior);
        } else {
            ask(change).await.unwrap();
            assert_eq!(
                store.app_setting(mode).as_deref(),
                prior_mode.map(|_| "continue")
            );
            assert_eq!(store.app_setting(list).as_deref(), Some(page));
            if prior_mode.is_none() {
                ask(SettingChange::Set(
                    Startup,
                    PreferenceValue::Text("pages".into()),
                ))
                .await
                .unwrap();
                assert_eq!(store.app_setting(mode).as_deref(), Some("pages"));
                ask(SettingChange::StartupPages {
                    before: page.into(),
                    after: String::new(),
                })
                .await
                .unwrap();
                assert_eq!(store.app_setting(mode).as_deref(), Some("continue"));
                assert_eq!(store.app_setting(list).as_deref(), Some(""));
            }
        }
        assert!(owner.drain().await);
    }
}
