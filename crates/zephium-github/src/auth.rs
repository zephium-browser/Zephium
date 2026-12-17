use crate::{api::Api, model::User, Error};
use serde::Deserialize;
use std::{path::Path, process::Stdio, sync::Arc, time::Duration};
use tokio::{io::AsyncReadExt, process::Command};
use zephium_core::ids::ProfileId;
pub use zephium_credentials::VaultError;
use zeroize::Zeroizing;

pub struct Token(Zeroizing<String>);
impl Token {
    fn parse(bytes: &[u8]) -> Result<Self, Error> {
        let text = std::str::from_utf8(bytes).map_err(|_| Error::Invalid)?;
        let suffix = ["gho_", "ghp_", "ghu_", "ghs_", "ghr_", "github_pat_"]
            .iter()
            .find_map(|prefix| text.strip_prefix(prefix))
            .ok_or(Error::Invalid)?;
        if !(20..=255).contains(&text.len())
            || !suffix
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_')
        {
            return Err(Error::Invalid);
        }
        Ok(Self(Zeroizing::new(text.to_owned())))
    }
    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }
}

pub trait Vault: Send + Sync {
    fn read(&self, profile: ProfileId) -> Result<Zeroizing<Vec<u8>>, VaultError>;
    fn write(&self, profile: ProfileId, bytes: &[u8]) -> Result<(), VaultError>;
    fn remove(&self, profile: ProfileId) -> Result<(), VaultError>;
}
pub struct NativeVault;
fn service(profile: ProfileId) -> String {
    format!("app.zephium.github.{profile}")
}
fn account(profile: ProfileId) -> String {
    format!("Zephium GitHub {profile}")
}
impl Vault for NativeVault {
    fn read(&self, profile: ProfileId) -> Result<Zeroizing<Vec<u8>>, VaultError> {
        let _turn = zephium_credentials::turn()?;
        #[cfg(windows)]
        return zephium_credentials::read_password(
            zephium_credentials::running_identity(),
            &service(profile),
            &account(profile),
        );
        #[cfg(target_os = "macos")]
        {
            use security_framework::{
                item::{ItemClass, ItemSearchOptions, SearchResult},
                os::macos::keychain::SecKeychain,
            };
            use zephium_credentials::{native_name, running_identity, LogicalName};
            let service = service(profile);
            let account = account(profile);
            let name = native_name(
                running_identity(),
                LogicalName::Keychain {
                    service: &service,
                    account: Some(&account),
                },
            )?;
            let path = dirs::home_dir()
                .ok_or(VaultError::Inaccessible)?
                .join("Library/Keychains/login.keychain-db");
            let keychain = SecKeychain::open(path).map_err(|_| VaultError::Inaccessible)?;
            let result = ItemSearchOptions::new()
                .class(ItemClass::generic_password())
                .keychains(&[keychain])
                .service(&name.name)
                .account(&account)
                .load_data(true)
                .skip_authenticated_items(true)
                .search();
            match result {
                Ok(mut items) => match items.pop() {
                    Some(SearchResult::Data(bytes)) => Ok(Zeroizing::new(bytes)),
                    _ => Err(VaultError::Inaccessible),
                },
                Err(e) if e.code() == security_framework_sys::base::errSecItemNotFound => {
                    Err(VaultError::Missing)
                }
                Err(_) => Err(VaultError::Inaccessible),
            }
        }
    }
    fn write(&self, profile: ProfileId, bytes: &[u8]) -> Result<(), VaultError> {
        let _turn = zephium_credentials::turn()?;
        zephium_credentials::write_password(&service(profile), &account(profile), bytes)
    }
    fn remove(&self, profile: ProfileId) -> Result<(), VaultError> {
        let _turn = zephium_credentials::turn()?;
        zephium_credentials::delete_password(&service(profile), &account(profile))
    }
}

pub struct Auth {
    profile: ProfileId,
    vault: Arc<dyn Vault>,
    cached: Option<Result<Arc<Token>, Error>>,
}
impl Auth {
    pub fn new(profile: ProfileId, vault: Arc<dyn Vault>) -> Self {
        Self {
            profile,
            vault,
            cached: None,
        }
    }
    pub async fn token(&mut self) -> Result<Arc<Token>, Error> {
        if let Some(cached) = &self.cached {
            return cached.clone();
        }
        let (vault, profile) = (self.vault.clone(), self.profile);
        let read = tokio::task::spawn_blocking(move || {
            Token::parse(&vault.read(profile).map_err(Error::Vault)?).map(Arc::new)
        })
        .await
        .unwrap_or(Err(Error::Unavailable));
        self.cached = Some(read.clone());
        read
    }
    pub fn signed_out(&mut self) {
        self.cached = Some(Err(Error::SignedOut));
    }
    async fn connect(
        &mut self,
        api: &mut Api,
        token: Token,
        expected_user: Option<u64>,
    ) -> Result<User, Error> {
        let user = api.user(&token).await?;
        if expected_user.is_some_and(|id| id != user.id) {
            return Err(Error::Forbidden);
        }
        let (vault, profile, token) = (self.vault.clone(), self.profile, Arc::new(token));
        let write = token.clone();
        tokio::task::spawn_blocking(move || vault.write(profile, write.as_str().as_bytes()))
            .await
            .map_err(|_| Error::Unavailable)?
            .map_err(Error::Vault)?;
        self.cached = Some(Ok(token));
        Ok(user)
    }
    pub async fn disconnect(&mut self) -> Result<(), Error> {
        let (vault, profile) = (self.vault.clone(), self.profile);
        tokio::task::spawn_blocking(move || vault.remove(profile))
            .await
            .map_err(|_| Error::Unavailable)?
            .map_err(Error::Vault)?;
        self.cached = Some(Err(Error::Vault(VaultError::Missing)));
        Ok(())
    }
    pub async fn import_gh(
        &mut self,
        api: &mut Api,
        program: &Path,
        person_initiated: bool,
        expected_user: Option<u64>,
    ) -> Result<User, Error> {
        if !person_initiated {
            return Err(Error::Forbidden);
        }
        let token = gh_token(program).await?;
        self.connect(api, token, expected_user).await
    }
}

const GH_ARGS: [&str; 4] = ["auth", "token", "--hostname", "github.com"];
async fn gh_token(program: &Path) -> Result<Token, Error> {
    let expected = if cfg!(windows) { "gh.exe" } else { "gh" };
    if !program.is_absolute()
        || !program
            .file_name()
            .and_then(|s| s.to_str())
            .is_some_and(|s| s.eq_ignore_ascii_case(expected))
    {
        return Err(Error::Invalid);
    }
    let mut command = Command::new(program);
    #[cfg(windows)]
    command.creation_flags(0x0800_0000);
    command
        .args(GH_ARGS)
        .env("GH_PROMPT_DISABLED", "1")
        .env("GH_NO_UPDATE_NOTIFIER", "1")
        .env_remove("GH_TOKEN")
        .env_remove("GITHUB_TOKEN")
        .env_remove("GH_DEBUG")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .kill_on_drop(true);
    let mut child = command.spawn().map_err(|_| Error::Unavailable)?;
    tokio::time::timeout(Duration::from_secs(5), async {
        let mut bytes = Zeroizing::new(Vec::with_capacity(513));
        child
            .stdout
            .take()
            .ok_or(Error::Unavailable)?
            .take(513)
            .read_to_end(&mut bytes)
            .await
            .map_err(|_| Error::Unavailable)?;
        if bytes.len() > 512 {
            return Err(Error::Invalid);
        }
        if !child
            .wait()
            .await
            .map_err(|_| Error::Unavailable)?
            .success()
        {
            return Err(Error::SignedOut);
        }
        let bytes = bytes.strip_suffix(b"\n").unwrap_or(&bytes);
        Token::parse(bytes.strip_suffix(b"\r").unwrap_or(bytes))
    })
    .await
    .map_err(|_| Error::Unavailable)?
}

#[derive(Deserialize)]
struct DeviceResponse {
    device_code: String,
    user_code: String,
    verification_uri: String,
    expires_in: u32,
    interval: u32,
}
pub const VERIFICATION_PAGE: &str = "https://github.com/login/device";
pub struct DeviceFlow {
    client_id: String,
    secret: Zeroizing<String>,
    pub user_code: String,
    pub expires_in: u32,
    expires: tokio::time::Instant,
    next: tokio::time::Instant,
    interval: Duration,
    finished: bool,
}
impl DeviceFlow {
    pub async fn start(api: &mut Api, client_id: &str) -> Result<Self, Error> {
        if client_id.is_empty()
            || client_id.len() > 128
            || !client_id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_')
        {
            return Err(Error::Unavailable);
        }
        let response: DeviceResponse = api
            .oauth(
                "/login/device/code",
                &[("client_id", client_id), ("scope", "repo")],
            )
            .await?;
        if response.verification_uri != VERIFICATION_PAGE
            || !(1..=3600).contains(&response.expires_in)
            || !(1..=300).contains(&response.interval)
            || !(4..=32).contains(&response.user_code.len())
            || !response
                .user_code
                .bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'-')
            || response.device_code.is_empty()
            || response.device_code.len() > 256
            || !response.device_code.bytes().all(|b| b.is_ascii_graphic())
            || response.user_code == response.device_code
        {
            return Err(Error::Invalid);
        }
        let now = tokio::time::Instant::now();
        let interval = Duration::from_secs(response.interval.into());
        Ok(Self {
            client_id: client_id.into(),
            secret: Zeroizing::new(response.device_code),
            user_code: response.user_code,
            expires_in: response.expires_in,
            expires: now + Duration::from_secs(response.expires_in.into()),
            next: now + interval,
            interval,
            finished: false,
        })
    }

    pub async fn poll(
        &mut self,
        api: &mut Api,
        auth: &mut Auth,
        expected_user: Option<u64>,
    ) -> Result<User, Error> {
        let now = tokio::time::Instant::now();
        if self.finished || now >= self.expires {
            return Err(Error::Expired);
        }
        if now < self.next {
            return Err(Error::Pending);
        }
        self.next = now + self.interval;
        #[derive(Deserialize)]
        struct Answer {
            error: Option<String>,
            access_token: Option<String>,
            token_type: Option<String>,
        }
        let answer: Answer = api
            .oauth(
                "/login/oauth/access_token",
                &[
                    ("client_id", &self.client_id),
                    ("device_code", &self.secret),
                    ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
                ],
            )
            .await?;
        match answer.error.as_deref() {
            Some("authorization_pending") => Err(Error::Pending),
            Some("slow_down") => {
                self.interval += Duration::from_secs(5);
                self.next = tokio::time::Instant::now() + self.interval;
                Err(Error::Pending)
            }
            error => {
                self.finished = true;
                match error {
                    Some("expired_token") => Err(Error::Expired),
                    Some("access_denied") => Err(Error::Declined),
                    None if answer.token_type.as_deref() == Some("bearer") => {
                        let raw = Zeroizing::new(answer.access_token.ok_or(Error::Invalid)?);
                        auth.connect(api, Token::parse(raw.as_bytes())?, expected_user)
                            .await
                    }
                    _ => Err(Error::Invalid),
                }
            }
        }
    }
}

#[cfg(test)]
mod github_runner_tests {
    use super::*;

    #[test]
    fn fixed_argv_and_token_shapes() {
        assert_eq!(GH_ARGS, ["auth", "token", "--hostname", "github.com"]);
        for prefix in ["gho_", "ghp_", "ghs_", "ghr_", "ghu_", "github_pat_"] {
            assert!(Token::parse(format!("{prefix}{}", "a".repeat(24)).as_bytes()).is_ok());
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn fixture_executable_receives_only_fixed_arguments_and_bounded_stdout() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("gh");
        std::fs::write(
            &path,
            br#"#!/bin/sh
[ "$#" = 4 ] && [ "$1 $2 $3 $4" = "auth token --hostname github.com" ] || exit 1
[ "$GH_NO_UPDATE_NOTIFIER:$GH_PROMPT_DISABLED" = "1:1" ] || exit 1
read -r input && exit 1
echo gho_inert00000000000000000000000
"#,
        )
        .unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
        assert!(gh_token(&path).await.is_ok());
        std::fs::write(&path, format!("#!/bin/sh\necho {}\n", "a".repeat(513))).unwrap();
        assert!(matches!(gh_token(&path).await, Err(Error::Invalid)));
    }
}
