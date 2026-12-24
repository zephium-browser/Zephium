//! Persisted global and per-Space (`storage_profile`) network configuration
//! (DoH DNS + Proxy with DPAPI-encrypted credentials).

use std::collections::HashMap;

use rusqlite::params;
use zephium_core::ids::ProfileId;
use zephium_core::network::{NetworkConfig, MAX_NETWORK_CONFIG_JSON_BYTES};
use zephium_core::session::{MAX_SESSION_PROFILES, MAX_SESSION_SPACES};

use super::*;

const GLOBAL_SCOPE_KEY: &str = "global";
const MAX_NETWORK_CONFIG_ROWS: usize = MAX_SESSION_PROFILES + MAX_SESSION_SPACES + 1;

impl Hub {
    /// Loads the global default network config and all per-Space overrides.
    pub(crate) fn load_network_configs(
        &self,
    ) -> rusqlite::Result<(NetworkConfig, HashMap<ProfileId, NetworkConfig>)> {
        let count: i64 =
            self.meta
                .query_row("SELECT count(*) FROM network_configs", [], |row| row.get(0))?;
        if !(0..=MAX_NETWORK_CONFIG_ROWS as i64).contains(&count) {
            return Err(invalid_data("network_configs exceeds persistence limit"));
        }

        let mut stmt = self.meta.prepare(
            "SELECT scope_key,
                    CASE WHEN length(CAST(payload AS BLOB)) <= ?1 THEN payload END
             FROM network_configs
             ORDER BY scope_key",
        )?;
        let rows = stmt.query_map([MAX_NETWORK_CONFIG_JSON_BYTES as i64], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?))
        })?;

        let mut global = NetworkConfig::default();
        let mut overrides = HashMap::new();
        for row in rows {
            let (scope_key, payload) = row?;
            let Some(payload) = payload else {
                continue;
            };
            let Ok(config) = serde_json::from_str::<NetworkConfig>(&payload) else {
                continue;
            };
            if config.validate().is_err() {
                continue;
            }
            if scope_key == GLOBAL_SCOPE_KEY {
                global = config;
            } else if let Some(profile) =
                ProfileId::parse(&scope_key).filter(|p| p.to_string() == scope_key)
            {
                if self.knows(profile) {
                    overrides.insert(profile, config);
                }
            }
        }
        Ok((global, overrides))
    }

    /// Saves or clears the Global (`scope = None`) or per-Space (`scope = Some(storage_profile)`)
    /// network configuration. Passing `config = None` resets Global to default or
    /// sets a Space back to `InheritGlobal`.
    pub(crate) fn save_network_config(
        &mut self,
        scope: Option<ProfileId>,
        config: Option<&NetworkConfig>,
    ) -> rusqlite::Result<bool> {
        if self.recovery_required.is_some() {
            return Ok(false);
        }
        let scope_key = match scope {
            None => GLOBAL_SCOPE_KEY.to_owned(),
            Some(profile) => {
                if !self.knows(profile) {
                    return Ok(false);
                }
                profile.to_string()
            }
        };

        let Some(config) = config else {
            self.meta.execute(
                "DELETE FROM network_configs WHERE scope_key = ?1",
                [scope_key],
            )?;
            return Ok(true);
        };

        if config.validate().is_err() {
            return Ok(false);
        }

        // For Global, deleting the row when back to system default keeps storage tidy.
        if scope.is_none() && config.is_system_default() {
            self.meta.execute(
                "DELETE FROM network_configs WHERE scope_key = ?1",
                [scope_key],
            )?;
            return Ok(true);
        }

        let payload = serde_json::to_string(config)
            .map_err(|_| invalid_data("cannot serialize network config"))?;
        if payload.len() < 2 || payload.len() > MAX_NETWORK_CONFIG_JSON_BYTES {
            return Ok(false);
        }

        let existing: bool = self.meta.query_row(
            "SELECT EXISTS(SELECT 1 FROM network_configs WHERE scope_key = ?1)",
            [&scope_key],
            |row| row.get(0),
        )?;
        if !existing {
            let count: i64 =
                self.meta
                    .query_row("SELECT count(*) FROM network_configs", [], |row| row.get(0))?;
            if count >= MAX_NETWORK_CONFIG_ROWS as i64 {
                return Ok(false);
            }
        }

        self.meta.execute(
            "INSERT INTO network_configs(scope_key, payload, updated_at)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(scope_key) DO UPDATE SET
                 payload = excluded.payload,
                 updated_at = excluded.updated_at",
            params![scope_key, payload, now_secs()],
        )?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zephium_core::network::{
        DnsConfig, DohFallback, DohMode, NetworkProxyConfig, PersistedProxyAuth, ProxyEndpoint,
        ProxyMode, ProxyProtocol, ValidatedBypassList,
    };
    use zephium_core::session::{PersistedProfile, PersistedSpace, SessionState};

    fn session_with_two_spaces(
        profile: ProfileId,
        space1: SpaceId,
        space2: SpaceId,
        storage2: ProfileId,
    ) -> SessionState {
        SessionState {
            profiles: vec![PersistedProfile {
                id: profile,
                name: "Default".into(),
                kind: ProfileKind::Default,
            }],
            spaces: vec![
                PersistedSpace {
                    id: space1,
                    profile,
                    storage_profile: Some(profile),
                    name: "Main".into(),
                    look: Default::default(),
                },
                PersistedSpace {
                    id: space2,
                    profile,
                    storage_profile: Some(storage2),
                    name: "Work".into(),
                    look: Default::default(),
                },
            ],
            items: Vec::new(),
            active_item: None,
            active_space: Some(space1),
            splits: None,
            recently_closed: Vec::new(),
        }
    }

    #[test]
    fn saves_global_and_per_space_configs_and_purges_deleted_space() {
        let mut hub = Hub::in_memory().unwrap();
        let profile = ProfileId::generate();
        let storage2 = ProfileId::generate();
        let space1 = SpaceId::generate();
        let space2 = SpaceId::generate();
        hub.save(&session_with_two_spaces(profile, space1, space2, storage2))
            .unwrap();

        let global_cfg = NetworkConfig {
            dns: DnsConfig {
                mode: DohMode::Preset,
                fallback: DohFallback::Secure,
                preset_id: Some("cloudflare".into()),
                nextdns_profile_id: None,
                custom_url: None,
            },
            proxy: NetworkProxyConfig::default(),
        };
        assert!(hub.save_network_config(None, Some(&global_cfg)).unwrap());

        let space_cfg = NetworkConfig {
            dns: DnsConfig::default(),
            proxy: NetworkProxyConfig {
                mode: ProxyMode::Manual,
                protocol: ProxyProtocol::Socks5,
                endpoint: Some(ProxyEndpoint::new("127.0.0.1", 1080).unwrap()),
                bypass_list: ValidatedBypassList::default(),
                auth: Some(PersistedProxyAuth::new("user", Some("ZW5j".into())).unwrap()),
                remote_dns_over_socks5: true,
                pac_url: None,
            },
        };
        assert!(hub
            .save_network_config(Some(storage2), Some(&space_cfg))
            .unwrap());

        let (loaded_global, loaded_overrides) = hub.load_network_configs().unwrap();
        assert_eq!(loaded_global, global_cfg);
        assert_eq!(loaded_overrides.get(&storage2), Some(&space_cfg));

        // Remove space2 from session and purge its storage_profile.
        let mut trimmed = session_with_two_spaces(profile, space1, space2, storage2);
        trimmed.spaces.retain(|s| s.id != space2);
        hub.save(&trimmed).unwrap();
        assert!(hub.purge_storage_profile_data(storage2).unwrap());

        let rows: i64 = hub
            .meta
            .query_row(
                "SELECT count(*) FROM network_configs WHERE scope_key = ?1",
                [storage2.to_string()],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(rows, 0);
        // Global remains intact.
        let (loaded_global_after, loaded_overrides_after) = hub.load_network_configs().unwrap();
        assert_eq!(loaded_global_after, global_cfg);
        assert!(loaded_overrides_after.is_empty());
    }
}
