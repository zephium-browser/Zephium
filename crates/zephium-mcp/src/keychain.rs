//! Connection secrets as login-Keychain generic passwords: one service per
//! profile and server, one account per secret (`bearer`, `oauth`,
//! `env.NAME`). Presence is answered from attributes, never by reading.
use std::sync::Arc;

use crate::oauth::TokenStore;

/// Content-free Keychain failures.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum KeychainError {
    Missing,
    Inaccessible,
}

/// Injectable boundary for connection secrets; tests provide an in-memory vault.
pub trait SecretVault {
    fn read(&self, profile: &str, server: &str, account: &str) -> Result<String, KeychainError>;
    fn write(
        &self,
        profile: &str,
        server: &str,
        account: &str,
        secret: &str,
    ) -> Result<(), KeychainError>;
    fn delete(&self, profile: &str, server: &str, account: &str) -> Result<(), KeychainError>;
    fn delete_server(&self, profile: &str, server: &str) -> Result<(), KeychainError>;
    /// Erases every account in this profile's exact service namespace.
    fn delete_profile(&self, _: &str) -> Result<(), KeychainError> {
        Err(KeychainError::Inaccessible)
    }
}

pub struct SystemVault;
impl SecretVault for SystemVault {
    fn read(&self, profile: &str, server: &str, account: &str) -> Result<String, KeychainError> {
        read(profile, server, account)
    }
    fn write(
        &self,
        profile: &str,
        server: &str,
        account: &str,
        secret: &str,
    ) -> Result<(), KeychainError> {
        write(profile, server, account, secret)
    }
    fn delete(&self, profile: &str, server: &str, account: &str) -> Result<(), KeychainError> {
        delete(profile, server, account)
    }
    fn delete_server(&self, profile: &str, server: &str) -> Result<(), KeychainError> {
        delete_server(profile, server)
    }
    fn delete_profile(&self, profile: &str) -> Result<(), KeychainError> {
        delete_profile(profile)
    }
}

fn service(profile: &str, server: &str) -> String {
    #[cfg(target_os = "windows")]
    {
        let encode =
            |value: &str| -> String { value.bytes().map(|byte| format!("{byte:02x}")).collect() };
        format!(
            "app.zephium.connection.{}.{}",
            encode(profile),
            encode(server)
        )
    }
    #[cfg(not(target_os = "windows"))]
    format!("app.zephium.connection.{profile}.{server}")
}

/// Reads one secret. Blocking.
pub fn read(profile: &str, server: &str, account: &str) -> Result<String, KeychainError> {
    platform::read(&service(profile, server), account)
}
/// Stores one secret, replacing an earlier one. Blocking.
pub fn write(
    profile: &str,
    server: &str,
    account: &str,
    secret: &str,
) -> Result<(), KeychainError> {
    platform::write(&service(profile, server), account, secret)
}
/// Removes one secret; removing a missing one succeeds. Blocking.
pub fn delete(profile: &str, server: &str, account: &str) -> Result<(), KeychainError> {
    platform::delete(&service(profile, server), account)
}
/// Removes every secret for a server, including accounts from earlier configurations.
pub fn delete_server(profile: &str, server: &str) -> Result<(), KeychainError> {
    platform::delete_server(&service(profile, server))
}

const MAX_PROFILE_VAULT_ITEMS: usize = 8192;
const MAX_VAULT_INVENTORY_ITEMS: usize = 131_072;

fn bounded_namespace(
    prefix: &str,
    names: impl IntoIterator<Item = Result<String, KeychainError>>,
) -> Result<Vec<String>, KeychainError> {
    let mut matched = Vec::new();
    for (index, name) in names.into_iter().enumerate() {
        if index >= MAX_VAULT_INVENTORY_ITEMS {
            return Err(KeychainError::Inaccessible);
        }
        let name = name?;
        if name.starts_with(prefix) {
            if matched.len() >= MAX_PROFILE_VAULT_ITEMS {
                return Err(KeychainError::Inaccessible);
            }
            matched.push(name);
        }
    }
    Ok(matched)
}

fn erase_namespace(
    prefix: &str,
    mut inventory: impl FnMut() -> Result<Vec<String>, KeychainError>,
    mut erase: impl FnMut(&str) -> Result<(), KeychainError>,
) -> Result<(), KeychainError> {
    let names = bounded_namespace(prefix, inventory()?.into_iter().map(Ok))?;
    for name in &names {
        erase(name)?;
    }
    let remaining = bounded_namespace(prefix, inventory()?.into_iter().map(Ok))?;
    if !remaining.is_empty() {
        return Err(KeychainError::Inaccessible);
    }
    Ok(())
}

/// Removes all profile-scoped services, including secrets whose configuration
/// was already removed. Inventory reads attributes only, never secret values.
pub fn delete_profile(profile: &str) -> Result<(), KeychainError> {
    if profile.is_empty()
        || profile.len() > 64
        || !profile.bytes().all(|byte| byte.is_ascii_alphanumeric())
    {
        return Err(KeychainError::Inaccessible);
    }
    let prefix = service(profile, "");
    #[cfg(target_os = "windows")]
    {
        let _turn = zephium_credentials::turn().map_err(|_| KeychainError::Inaccessible)?;
        erase_namespace(
            &prefix,
            || zephium_credentials::list(&prefix).map_err(|_| KeychainError::Inaccessible),
            |name| zephium_credentials::delete(name).map_err(|_| KeychainError::Inaccessible),
        )
    }
    #[cfg(not(target_os = "windows"))]
    platform::delete_profile(&prefix)
}
/// Whether a secret exists, from its attributes only. Blocking.
pub fn present(profile: &str, server: &str, account: &str) -> bool {
    platform::present(&service(profile, server), account)
}

/// A server's OAuth credentials in the Keychain.
pub fn oauth_store(profile: &str, server: &str) -> Arc<dyn TokenStore> {
    Arc::new(OAuthItem {
        profile: profile.to_owned(),
        server: server.to_owned(),
    })
}

struct OAuthItem {
    profile: String,
    server: String,
}
impl TokenStore for OAuthItem {
    fn load(&self) -> Option<String> {
        read(&self.profile, &self.server, "oauth").ok()
    }
    fn save(&self, value: &str) -> bool {
        write(&self.profile, &self.server, "oauth", value).is_ok()
    }
    fn clear(&self) {
        let _ = delete(&self.profile, &self.server, "oauth");
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use core_foundation::data::CFData;
    use security_framework::item::{
        update_item, ItemAddOptions, ItemAddValue, ItemClass, ItemSearchOptions, ItemUpdateOptions,
        ItemUpdateValue, Location,
    };
    use security_framework::os::macos::keychain::SecKeychain;
    use security_framework::os::macos::passwords::find_generic_password;
    use security_framework_sys::base::{errSecDuplicateItem, errSecItemNotFound};
    use zephium_credentials::{native_name, running_identity, LogicalName, NativeName};

    use super::KeychainError;

    fn name<'a>(
        service: &'a str,
        account: Option<&'a str>,
    ) -> Result<NativeName<'a>, KeychainError> {
        native_name(
            running_identity(),
            LogicalName::Keychain { service, account },
        )
        .map_err(|_| KeychainError::Inaccessible)
    }

    fn login() -> Result<SecKeychain, KeychainError> {
        let home = std::env::var_os("HOME").ok_or(KeychainError::Inaccessible)?;
        SecKeychain::open(std::path::Path::new(&home).join("Library/Keychains/login.keychain-db"))
            .map_err(|_| KeychainError::Inaccessible)
    }

    fn search(service: &str, account: &str, keychain: &SecKeychain) -> ItemSearchOptions {
        let mut options = ItemSearchOptions::new();
        options
            .class(ItemClass::generic_password())
            .keychains(std::slice::from_ref(keychain))
            .service(service)
            .account(account);
        options
    }

    pub(super) fn read(service: &str, account: &str) -> Result<String, KeychainError> {
        let name = name(service, Some(account))?;
        let account = name.account.ok_or(KeychainError::Inaccessible)?;
        let keychain = login()?;
        let (password, _) =
            find_generic_password(Some(&[keychain]), &name.name, account).map_err(|error| {
                if error.code() == errSecItemNotFound {
                    KeychainError::Missing
                } else {
                    KeychainError::Inaccessible
                }
            })?;
        String::from_utf8(password.as_ref().to_vec()).map_err(|_| KeychainError::Inaccessible)
    }

    pub(super) fn write(service: &str, account: &str, secret: &str) -> Result<(), KeychainError> {
        let name = name(service, Some(account))?;
        let account = name.account.ok_or(KeychainError::Inaccessible)?;
        let keychain = login()?;
        // An attribute-only update preserves the existing item on failure and
        // does not read its secret before writing the replacement.
        let mut replacement = ItemUpdateOptions::new();
        replacement.set_value(ItemUpdateValue::Data(CFData::from_buffer(
            secret.as_bytes(),
        )));
        replace_with(
            || {
                update_item(&search(&name.name, account, &keychain), &replacement)
                    .map_err(|error| error.code())
            },
            || {
                let result = if let Some(label) = &name.inventory_label {
                    ItemAddOptions::new(ItemAddValue::Data {
                        class: ItemClass::generic_password(),
                        data: CFData::from_buffer(secret.as_bytes()),
                    })
                    .set_location(Location::FileKeychain(keychain.clone()))
                    .set_service(&name.name)
                    .set_account_name(account)
                    .set_label(label)
                    .add()
                } else {
                    keychain.add_generic_password(&name.name, account, secret.as_bytes())
                };
                result.map_err(|error| error.code())
            },
        )
        .map_err(|_| KeychainError::Inaccessible)
    }

    fn replace_with(
        mut update: impl FnMut() -> Result<(), i32>,
        mut add: impl FnMut() -> Result<(), i32>,
    ) -> Result<(), i32> {
        match update() {
            Err(code) if code == errSecItemNotFound => match add() {
                Err(code) if code == errSecDuplicateItem => update(),
                result => result,
            },
            result => result,
        }
    }

    pub(super) fn delete(service: &str, account: &str) -> Result<(), KeychainError> {
        let name = name(service, Some(account))?;
        let account = name.account.ok_or(KeychainError::Inaccessible)?;
        let keychain = login()?;
        match search(&name.name, account, &keychain).delete() {
            Ok(()) => Ok(()),
            Err(error) if error.code() == errSecItemNotFound => Ok(()),
            Err(_) => Err(KeychainError::Inaccessible),
        }
    }

    pub(super) fn delete_server(service: &str) -> Result<(), KeychainError> {
        let name = name(service, None)?;
        delete_service(&login()?, &name.name)
    }

    fn delete_service(keychain: &SecKeychain, service: &str) -> Result<(), KeychainError> {
        let mut options = ItemSearchOptions::new();
        options
            .class(ItemClass::generic_password())
            .keychains(std::slice::from_ref(keychain))
            .service(service);
        match options.delete() {
            Ok(()) => Ok(()),
            Err(error) if error.code() == errSecItemNotFound => Ok(()),
            Err(_) => Err(KeychainError::Inaccessible),
        }
    }

    pub(super) fn delete_profile(prefix: &str) -> Result<(), KeychainError> {
        let scope = name(prefix, None)?;
        let keychain = login()?;
        super::erase_namespace(
            &scope.name,
            || {
                let mut options = ItemSearchOptions::new();
                options
                    .class(ItemClass::generic_password())
                    .keychains(std::slice::from_ref(&keychain))
                    .load_attributes(true)
                    .limit(super::MAX_VAULT_INVENTORY_ITEMS as i64 + 1);
                if let Some(label) = &scope.inventory_label {
                    options.label(label);
                }
                match options.search() {
                    Ok(items) => super::bounded_namespace(
                        &scope.name,
                        items.into_iter().map(|item| {
                            item.simplify_dict()
                                .map(|attributes| {
                                    attributes.get("svce").cloned().unwrap_or_default()
                                })
                                .ok_or(KeychainError::Inaccessible)
                        }),
                    ),
                    Err(error) if error.code() == errSecItemNotFound => Ok(Vec::new()),
                    _ => Err(KeychainError::Inaccessible),
                }
            },
            |service| {
                let suffix = service
                    .strip_prefix(&scope.name)
                    .ok_or(KeychainError::Inaccessible)?;
                let logical = format!("{prefix}{suffix}");
                delete_service(&keychain, &name(&logical, None)?.name)
            },
        )
    }

    pub(super) fn present(service: &str, account: &str) -> bool {
        let Ok(name) = name(service, Some(account)) else {
            return false;
        };
        let Some(account) = name.account else {
            return false;
        };
        let Ok(keychain) = login() else {
            return false;
        };
        let mut options = search(&name.name, account, &keychain);
        options.load_attributes(true);
        options.search().is_ok_and(|items| !items.is_empty())
    }

    #[cfg(test)]
    mod tests {
        use super::replace_with;

        struct MockItem {
            value: std::cell::RefCell<Option<Vec<u8>>>,
            fail_update: std::cell::Cell<bool>,
            updates: std::cell::Cell<usize>,
            additions: std::cell::Cell<usize>,
        }
        impl MockItem {
            fn update(&self, replacement: &[u8]) -> Result<(), i32> {
                self.updates.set(self.updates.get() + 1);
                if self.value.borrow().is_none() {
                    return Err(super::errSecItemNotFound);
                }
                if self.fail_update.get() {
                    return Err(-1);
                }
                self.value.replace(Some(replacement.to_vec()));
                Ok(())
            }
            fn add(&self, replacement: &[u8]) -> Result<(), i32> {
                self.additions.set(self.additions.get() + 1);
                if self.value.borrow().is_some() {
                    return Err(super::errSecDuplicateItem);
                }
                self.value.replace(Some(replacement.to_vec()));
                Ok(())
            }
        }

        #[test]
        fn failed_replacement_preserves_the_previous_secret_without_retrying_add() {
            let item = MockItem {
                value: std::cell::RefCell::new(Some(b"original".to_vec())),
                fail_update: std::cell::Cell::new(true),
                updates: std::cell::Cell::new(0),
                additions: std::cell::Cell::new(0),
            };
            assert_eq!(
                replace_with(|| item.update(b"replacement"), || item.add(b"replacement")),
                Err(-1)
            );
            assert_eq!(item.updates.get(), 1);
            assert_eq!(item.additions.get(), 0);
            assert_eq!(item.value.borrow().as_deref(), Some(b"original".as_slice()));
            item.fail_update.set(false);
            assert_eq!(
                replace_with(|| item.update(b"replacement"), || item.add(b"replacement")),
                Ok(())
            );
            assert_eq!(
                item.value.borrow().as_deref(),
                Some(b"replacement".as_slice())
            );
            assert_eq!(item.updates.get(), 2);
            assert_eq!(item.additions.get(), 0);
        }

        #[test]
        fn missing_items_are_added_and_creation_races_retry_an_atomic_update() {
            use super::{errSecDuplicateItem, errSecItemNotFound};
            let updates = std::cell::Cell::new(0);
            assert_eq!(replace_with(|| Err(errSecItemNotFound), || Ok(())), Ok(()));
            assert_eq!(
                replace_with(|| Err(errSecItemNotFound), || Err(-1)),
                Err(-1)
            );
            assert_eq!(
                replace_with(
                    || {
                        updates.set(updates.get() + 1);
                        if updates.get() == 1 {
                            Err(errSecItemNotFound)
                        } else {
                            Ok(())
                        }
                    },
                    || Err(errSecDuplicateItem)
                ),
                Ok(())
            );
            assert_eq!(updates.get(), 2);
        }
    }
}

#[cfg(target_os = "windows")]
#[path = "keychain_windows.rs"]
mod platform;

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
mod platform {
    use super::KeychainError;
    pub(super) fn read(_: &str, _: &str) -> Result<String, KeychainError> {
        Err(KeychainError::Missing)
    }
    pub(super) fn write(_: &str, _: &str, _: &str) -> Result<(), KeychainError> {
        Err(KeychainError::Inaccessible)
    }
    pub(super) fn delete(_: &str, _: &str) -> Result<(), KeychainError> {
        Ok(())
    }
    pub(super) fn delete_server(_: &str) -> Result<(), KeychainError> {
        Ok(())
    }
    pub(super) fn delete_profile(_: &str) -> Result<(), KeychainError> {
        Err(KeychainError::Inaccessible)
    }
    pub(super) fn present(_: &str, _: &str) -> bool {
        false
    }
}

#[cfg(all(test, any(target_os = "macos", target_os = "windows")))]
#[test]
fn alternate_profile_cleanup_leaves_release_and_other_identities_alone() {
    use std::cell::RefCell;
    use zephium_credentials::{native_name, CredentialIdentity, LogicalName};

    let release = CredentialIdentity::new("app.zephium").unwrap();
    let qa = CredentialIdentity::new("app.zephium.home-qa").unwrap();
    let dev = CredentialIdentity::new("app.zephium.dev").unwrap();
    let keychain = |service, account| LogicalName::Keychain { service, account };
    let windows = |target, inventory| LogicalName::CredentialManager { target, inventory };
    for (prefix, item, sibling) in [
        (
            keychain("app.zephium.connection.profile.", None),
            keychain("app.zephium.connection.profile.server", Some("bearer")),
            keychain("app.zephium.connection.other.server", Some("bearer")),
        ),
        (
            windows("app.zephium.connection.70726f66696c65.", true),
            windows(
                "app.zephium.connection.70726f66696c65.736572766572/626561726572/manifest",
                false,
            ),
            windows(
                "app.zephium.connection.6f74686572.736572766572/626561726572/manifest",
                false,
            ),
        ),
    ] {
        let scope = native_name(Some(&qa), prefix).unwrap();
        let release_item = native_name(Some(&release), item).unwrap();
        let dev_item = native_name(Some(&dev), item).unwrap();
        let qa_sibling = native_name(Some(&qa), sibling).unwrap();
        let entries = RefCell::new(vec![
            release_item.clone(),
            dev_item.clone(),
            qa_sibling.clone(),
            native_name(Some(&qa), item).unwrap(),
        ]);
        erase_namespace(
            &scope.name,
            || {
                Ok(entries
                    .borrow()
                    .iter()
                    .filter(|item| {
                        if let Some(label) = scope.inventory_label.as_ref() {
                            return item.inventory_label.as_ref() == Some(label);
                        }
                        item.name.starts_with(&scope.name)
                    })
                    .map(|item| item.name.clone())
                    .collect())
            },
            |name| {
                entries.borrow_mut().retain(|item| item.name != name);
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(entries.into_inner(), [release_item, dev_item, qa_sibling]);
    }
}

#[cfg(test)]
mod profile_erasure_tests {
    use super::*;

    #[test]
    fn unrelated_items_do_not_consume_the_profile_inventory_bound() {
        let unrelated = MAX_PROFILE_VAULT_ITEMS + 1;
        let mut inventory = vec![service("profile2", "server"); unrelated];
        inventory.push(service("profile", "legacy"));
        let names = std::cell::RefCell::new(inventory);
        erase_namespace(
            &service("profile", ""),
            || Ok(names.borrow().clone()),
            |name| {
                names.borrow_mut().retain(|item| item != name);
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(names.borrow().len(), unrelated);
        assert!(names
            .borrow()
            .iter()
            .all(|name| name == &service("profile2", "server")));
    }

    #[test]
    fn matching_accounts_are_bounded_before_any_deletion() {
        let prefix = service("profile", "");
        let item = service("profile", "server");
        assert_eq!(
            bounded_namespace(
                &prefix,
                std::iter::repeat_n(Ok(item.clone()), MAX_PROFILE_VAULT_ITEMS)
            )
            .unwrap()
            .len(),
            MAX_PROFILE_VAULT_ITEMS
        );
        assert_eq!(
            erase_namespace(
                &prefix,
                || Ok(vec![item.clone(); MAX_PROFILE_VAULT_ITEMS + 1]),
                |_| panic!("an overfull profile inventory cannot authorize deletion")
            ),
            Err(KeychainError::Inaccessible)
        );
    }

    #[test]
    fn total_inventory_safety_bound_cannot_hide_a_late_profile_item() {
        let prefix = service("profile", "");
        assert!(bounded_namespace(
            &prefix,
            std::iter::repeat_n(Ok("other.service".into()), MAX_VAULT_INVENTORY_ITEMS)
        )
        .unwrap()
        .is_empty());
        let mut names = vec!["other.service".into(); MAX_VAULT_INVENTORY_ITEMS];
        names.push(service("profile", "late"));
        assert_eq!(
            erase_namespace(
                &prefix,
                || Ok(names.clone()),
                |_| panic!("an incomplete inventory cannot authorize deletion")
            ),
            Err(KeychainError::Inaccessible)
        );
    }

    #[test]
    fn unreadable_inventory_attributes_fail_closed_even_after_a_match() {
        assert_eq!(
            bounded_namespace(
                &service("profile", ""),
                [
                    Ok(service("profile", "server")),
                    Err(KeychainError::Inaccessible),
                ]
            ),
            Err(KeychainError::Inaccessible)
        );
    }

    #[test]
    fn failed_verification_inventory_never_claims_erasure() {
        let scans = std::cell::Cell::new(0);
        assert_eq!(
            erase_namespace(
                &service("profile", ""),
                || {
                    scans.set(scans.get() + 1);
                    if scans.get() == 1 {
                        Ok(vec![service("profile", "server")])
                    } else {
                        Err(KeychainError::Inaccessible)
                    }
                },
                |_| Ok(())
            ),
            Err(KeychainError::Inaccessible)
        );
        assert_eq!(scans.get(), 2);
    }

    #[test]
    fn inventory_erases_vault_only_remnants_and_preserves_sibling_profiles() {
        let names = std::cell::RefCell::new(vec![
            service("profile", "orphan"),
            service("profile2", "server"),
            "other.service".into(),
        ]);
        let prefix = service("profile", "");
        erase_namespace(
            &prefix,
            || Ok(names.borrow().clone()),
            |name| {
                names.borrow_mut().retain(|item| item != name);
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(
            *names.borrow(),
            [service("profile2", "server"), "other.service".into()]
        );
    }

    #[test]
    fn inventory_and_delete_failures_never_claim_erasure() {
        let prefix = service("profile", "");
        let item = service("profile", "orphan");
        assert_eq!(
            erase_namespace(
                &prefix,
                || Ok(vec![item.clone()]),
                |_| Err(KeychainError::Inaccessible)
            ),
            Err(KeychainError::Inaccessible)
        );
        assert_eq!(
            erase_namespace(&prefix, || Ok(vec![item.clone()]), |_| Ok(())),
            Err(KeychainError::Inaccessible)
        );
        assert_eq!(
            erase_namespace(
                &prefix,
                || Err(KeychainError::Inaccessible),
                |_| panic!("unknown inventory cannot authorize deletion")
            ),
            Err(KeychainError::Inaccessible)
        );
    }
}

#[cfg(all(test, target_os = "windows"))]
mod windows_targets {
    use super::service;

    #[test]
    fn profile_server_identity_is_unambiguous_and_case_preserving() {
        assert_ne!(service("a.b", "c"), service("a", "b.c"));
        assert_ne!(service("Profile", "server"), service("profile", "server"));
        assert_ne!(service("profile", "Server"), service("profile", "server"));
    }
}
