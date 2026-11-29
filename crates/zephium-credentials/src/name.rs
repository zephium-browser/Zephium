use crate::VaultError;

/// The identity whose credential names must remain compatible with releases.
pub const RELEASE_IDENTITY: &str = "app.zephium";

const LOGICAL_PREFIX: &str = "app.zephium.";
const BUILD_PREFIX: &str = "app.zephium-build/";
const CONNECTION_PREFIX: &str = "app.zephium.connection.";
pub(crate) const MAX_TARGET_UNITS: usize = 32767;
const MAX_IDENTITY_BYTES: usize =
    (MAX_TARGET_UNITS - BUILD_PREFIX.len() - LOGICAL_PREFIX.len() - 2) / 2;

/// A validated application identity, supplied by trusted startup code.
pub struct CredentialIdentity {
    prefix: String,
}

impl CredentialIdentity {
    /// Parses a bundle identifier or Windows application identifier.
    pub fn new(identifier: &str) -> Result<Self, VaultError> {
        if identifier.is_empty()
            || identifier.len() > MAX_IDENTITY_BYTES
            || !identifier
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-'))
        {
            return Err(VaultError::Invalid);
        }
        let prefix = if identifier == RELEASE_IDENTITY {
            String::new()
        } else {
            use std::fmt::Write as _;

            let mut prefix = String::from(BUILD_PREFIX);
            for byte in identifier.bytes() {
                write!(prefix, "{byte:02x}").map_err(|_| VaultError::Invalid)?;
            }
            prefix.push('/');
            prefix
        };
        Ok(Self { prefix })
    }
}

/// The logical item or inventory requested by a native adapter.
#[derive(Clone, Copy)]
pub enum LogicalName<'a> {
    /// A Keychain service, with an account for exact item operations.
    Keychain {
        /// Legacy service or service prefix.
        service: &'a str,
        /// Legacy account, omitted for server or profile cleanup.
        account: Option<&'a str>,
    },
    /// A Credential Manager target or enumeration prefix.
    CredentialManager {
        /// Legacy target or target prefix.
        target: &'a str,
        /// Whether the native filter needs a trailing wildcard.
        inventory: bool,
    },
}

/// Physical name and native inventory constraints for a scoped operation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NativeName<'a> {
    /// Service or target, without the Windows inventory wildcard.
    pub name: String,
    /// Exact macOS account, when requested.
    pub account: Option<&'a str>,
    /// Exact macOS label to apply when adding or enumerating scoped MCP items.
    pub inventory_label: Option<String>,
}

/// Resolves the native name. Absence of a trusted identity fails closed.
pub fn native_name<'a>(
    identity: Option<&CredentialIdentity>,
    logical: LogicalName<'a>,
) -> Result<NativeName<'a>, VaultError> {
    let identity = identity.ok_or(VaultError::Inaccessible)?;
    let (name, account, inventory) = match logical {
        LogicalName::Keychain { service, account } => (service, account, false),
        LogicalName::CredentialManager { target, inventory } => (target, None, inventory),
    };
    if !name.starts_with(LOGICAL_PREFIX)
        || name.contains(['\0', '*'])
        || name.encode_utf16().take(MAX_TARGET_UNITS + 1).count()
            > MAX_TARGET_UNITS - identity.prefix.len() - usize::from(inventory)
    {
        return Err(VaultError::Invalid);
    }
    let inventory_label = (matches!(logical, LogicalName::Keychain { .. })
        && !identity.prefix.is_empty()
        && name.starts_with(CONNECTION_PREFIX))
    .then(|| format!("{}{CONNECTION_PREFIX}", identity.prefix));
    Ok(NativeName {
        name: format!("{}{name}", identity.prefix),
        account,
        inventory_label,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_keeps_exact_provider_account_and_connection_names() {
        let identity = CredentialIdentity::new(RELEASE_IDENTITY).unwrap();
        let providers = [
            "openai",
            "anthropic",
            "google",
            "deepseek",
            "openrouter",
            "xai",
            "mistral",
            "groq",
            "cerebras",
            "compatible",
            "typesafe",
        ];
        let mut items: Vec<_> = providers
            .into_iter()
            .map(|provider| {
                (
                    format!("app.zephium.agent-provider.{provider}"),
                    "development",
                )
            })
            .collect();
        items.extend([
            (
                "app.zephium.account|https://api.zephium.app".into(),
                "zephium",
            ),
            ("app.zephium.account".into(), "zephium"),
            ("app.zephium.connection.profile.server".into(), "bearer"),
            ("app.zephium.connection.profile.server".into(), "oauth"),
            ("app.zephium.connection.profile.server".into(), "env.TOKEN"),
        ]);
        for (service, account) in items {
            let mac = native_name(
                Some(&identity),
                LogicalName::Keychain {
                    service: &service,
                    account: Some(account),
                },
            )
            .unwrap();
            assert_eq!(mac.name.as_bytes(), service.as_bytes());
            assert_eq!(mac.account.unwrap().as_bytes(), account.as_bytes());
            assert_eq!(mac.inventory_label, None);
            if !service.starts_with(CONNECTION_PREFIX) {
                assert_eq!(
                    windows(&identity, &service, false).unwrap().as_bytes(),
                    service.as_bytes()
                );
            }
        }
        for target in [
            "app.zephium.connection.70726f66696c65.736572766572/626561726572/manifest",
            "app.zephium.connection.70726f66696c65.736572766572/626561726572/01ARZ3NDEKTSV4RRFFQ69G5FAV003",
        ] {
            assert_eq!(windows(&identity, target, false).unwrap().as_bytes(), target.as_bytes());
        }
    }

    fn windows(
        identity: &CredentialIdentity,
        target: &str,
        inventory: bool,
    ) -> Result<String, VaultError> {
        native_name(
            Some(identity),
            LogicalName::CredentialManager { target, inventory },
        )
        .map(|name| name.name)
    }

    #[test]
    fn provider_targets_are_isolated_for_every_non_release_identity() {
        let service = "app.zephium.agent-provider.anthropic";
        let mut seen = std::collections::HashSet::new();
        for id in [RELEASE_IDENTITY, "app.zephium.dev", "org.example.qa"] {
            let identity = CredentialIdentity::new(id).unwrap();
            let mac = native_name(
                Some(&identity),
                LogicalName::Keychain {
                    service,
                    account: Some("development"),
                },
            )
            .unwrap();
            assert_eq!(mac.account, Some("development"));
            assert_eq!(mac.name == service, id == RELEASE_IDENTITY);
            assert_eq!(windows(&identity, service, false).unwrap(), mac.name);
            assert!(seen.insert(mac.name));
        }
    }

    #[test]
    fn development_and_qa_have_distinct_names_on_both_platforms() {
        let service = "app.zephium.connection.profile.server";
        for (id, prefix) in [
            (
                "app.zephium.dev",
                "app.zephium-build/6170702e7a65706869756d2e646576/",
            ),
            (
                "app.zephium.home-qa",
                "app.zephium-build/6170702e7a65706869756d2e686f6d652d7161/",
            ),
            ("QA", "app.zephium-build/5141/"),
            ("qa", "app.zephium-build/7161/"),
        ] {
            let identity = CredentialIdentity::new(id).unwrap();
            let mac = native_name(
                Some(&identity),
                LogicalName::Keychain {
                    service,
                    account: Some("oauth"),
                },
            )
            .unwrap();
            assert_eq!(mac.name, format!("{prefix}{service}"));
            assert_eq!(mac.account, Some("oauth"));
            assert_eq!(
                mac.inventory_label.unwrap(),
                format!("{prefix}{CONNECTION_PREFIX}")
            );
            assert_eq!(windows(&identity, service, true).unwrap(), mac.name);
        }
        assert_eq!(
            native_name(
                None,
                LogicalName::Keychain {
                    service,
                    account: None
                }
            ),
            Err(VaultError::Inaccessible)
        );
        assert_eq!(
            native_name(
                None,
                LogicalName::CredentialManager {
                    target: service,
                    inventory: true
                }
            ),
            Err(VaultError::Inaccessible)
        );
    }

    #[test]
    fn invalid_identities_and_targets_are_refused_before_native_access() {
        for id in [
            "",
            "app.zephium*",
            "app.zephium\0",
            "app.zephium/qa",
            &"x".repeat(MAX_IDENTITY_BYTES + 1),
        ] {
            assert!(matches!(
                CredentialIdentity::new(id),
                Err(VaultError::Invalid)
            ));
        }
        let qa = CredentialIdentity::new("qa").unwrap();
        let release = CredentialIdentity::new(RELEASE_IDENTITY).unwrap();
        for target in [
            "other.application",
            "app.zephium.a*",
            "app.zephium.a\0b",
            "app.zephium-build/7161/app.zephium.account",
        ] {
            assert_eq!(windows(&qa, target, false), Err(VaultError::Invalid));
        }
        let target = format!(
            "{LOGICAL_PREFIX}{}",
            "é".repeat(MAX_TARGET_UNITS - LOGICAL_PREFIX.len())
        );
        assert_eq!(windows(&release, &target, false).unwrap(), target);
        assert_eq!(windows(&release, &target, true), Err(VaultError::Invalid));
        assert_eq!(windows(&qa, &target, false), Err(VaultError::Invalid));
    }
}
