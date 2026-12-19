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

pub struct Settings {
    pub values: BTreeMap<Preference, PreferenceValue>,
    pub keymap: Arc<[KeymapEntry]>,
}
impl Settings {
    pub fn enabled(&self, key: Preference) -> bool {
        matches!(self.values.get(&key), Some(PreferenceValue::Switch(true)))
            || (!self.values.contains_key(&key)
                && matches!(
                    key,
                    Preference::Agents
                        | Preference::Work
                        | Preference::Time
                        | Preference::Notes
                        | Preference::Tasks
                        | Preference::Sleep
                        | Preference::History
                        | Preference::Suggestions
                        | Preference::Protection
                        | Preference::Updates
                ))
    }
    pub fn proxy(&self) -> Option<zephium_core::proxy::ProxyServer> {
        let text = |key| match self.values.get(&key) {
            Some(PreferenceValue::Text(s)) => s.as_str(),
            _ => "",
        };
        zephium_core::proxy::from_settings(text(Preference::Proxy), text(Preference::ProxyAddress))
    }
    pub(crate) fn may_sleep(&self, url: &str) -> bool {
        if matches!(
            self.values.get(&Preference::Sleep),
            Some(PreferenceValue::Switch(false))
        ) {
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
    pub fn zoom(&self) -> u16 {
        match self.values.get(&Preference::Zoom) {
            Some(PreferenceValue::Number(n)) => *n,
            _ => 100,
        }
    }
}
pub enum SettingChange {
    Refresh,
    Set(Preference, PreferenceValue),
    Bind {
        command: String,
        accelerator: Option<String>,
        /// Takes it from the command that has it now.
        replace: bool,
    },
    ResetKey(String),
    ResetKeys,
}
pub type SettingsOwner = Owner<SettingChange, Settings>;
const WRITE: &str = "Couldn’t save settings. Try again.";
fn read_values(store: &SqliteStore) -> Result<BTreeMap<Preference, PreferenceValue>> {
    let mut values = BTreeMap::new();
    for spec in SETTINGS {
        match store.app_setting_readback(spec.name) {
            AppSettingReadback::Value(text) => {
                if let Some(value) = spec.key.decode(&text) {
                    values.insert(spec.key, value);
                }
            }
            AppSettingReadback::Unavailable => return Err("Couldn’t read settings."),
            AppSettingReadback::Missing => {}
        }
    }
    Ok(values)
}

pub(crate) fn load(
    store: Arc<SqliteStore>,
    engine: Arc<OnceLock<Weak<WebviewEngine>>>,
) -> Result<(SettingsOwner, Arc<Keymap>)> {
    for (name, value) in migrations(|key| store.app_setting(key)) {
        if !store.set_app_setting(name.into(), value) {
            return Err(WRITE);
        }
    }
    if !store.flush() {
        return Err(WRITE);
    }
    let keys = Arc::new(Keymap::load(&store));
    let values = read_values(&store)?;
    let initial = Settings {
        values,
        keymap: keymap_entries(&keys, || true).into(),
    };
    let map = keys.clone();
    Ok((
        Owner::new(initial, move |change, old| {
            let mut values = old.values.clone();
            let mut proxy = false;
            match change {
                SettingChange::Refresh => {
                    values = read_values(&store)?;
                    map.reload(&store);
                    proxy = true;
                }
                SettingChange::Set(key, value) => {
                    let text = key
                        .encode(&value)
                        .ok_or("Check the value for this setting.")?;
                    let name = key.spec().name;
                    if !store.set_app_setting(name.into(), text.clone())
                        || !store.flush()
                        || store.app_setting_readback(name)
                            != AppSettingReadback::Value(text.clone())
                    {
                        return Err(WRITE);
                    }
                    map.follow_preference(name, &text);
                    values.insert(key, value);
                    proxy = matches!(key, Preference::Proxy | Preference::ProxyAddress);
                }
                SettingChange::Bind {
                    command,
                    accelerator,
                    replace,
                } => match keymap_bind(&store, &map, || true, command, accelerator, replace) {
                    KeymapOutcome::Applied => {}
                    KeymapOutcome::Conflict { .. } => {
                        return Err(
                            "Another command already uses this shortcut. Clear it there first.",
                        )
                    }
                    KeymapOutcome::Reserved => {
                        return Err("The system or a text editor needs this shortcut.")
                    }
                    KeymapOutcome::Fixed => return Err("This shortcut can’t be changed."),
                    KeymapOutcome::Unavailable => return Err(WRITE),
                    _ => return Err("Choose a command and a shortcut that won’t type text."),
                },
                SettingChange::ResetKey(command) => {
                    if !keymap_reset(&store, &map, || true, Some(command)) {
                        return Err(WRITE);
                    }
                }
                SettingChange::ResetKeys => {
                    if !keymap_reset(&store, &map, || true, None) {
                        return Err(WRITE);
                    }
                }
            }
            let next = Settings {
                values,
                keymap: keymap_entries(&map, || true).into(),
            };
            if let Some(engine) = engine.get().and_then(Weak::upgrade) {
                if proxy {
                    engine.set_proxy(next.proxy());
                }
                if matches!(
                    next.values.get(&Preference::Pip),
                    Some(PreferenceValue::Switch(false))
                ) && old.values.get(&Preference::Pip) != next.values.get(&Preference::Pip)
                {
                    engine.cancel_automatic_pip();
                }
            }
            Ok(next)
        }),
        keys,
    ))
}

#[tokio::test]
async fn shortcut_collision_preserves_the_original_binding_and_settings_reopen() {
    let store = Arc::new(SqliteStore::in_memory().unwrap());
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
            replace: false,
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
    assert!(reopened.drain().await);
}
