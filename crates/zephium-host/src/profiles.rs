//! Profile roster, mutations and avatars. Crop and downscale each photo before
//! staging it under the token used for preview and save.
use crate::Client;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use zephium_app::Command;
use zephium_core::ids::ProfileId;
use zephium_core::profiles::{ProfileAvatar, ProfileAvatarStyle};
use zephium_ipc::{OperationAdmission, ProfileAvatarStyleView, ProfilesView};

const MAX_PICKED_BYTES: u64 = 32 * 1024 * 1024;

#[derive(Clone, Debug, serde::Deserialize, specta::Type)]
pub struct ProfileAvatarInputV1 {
    pub style: ProfileAvatarStyleView,
    pub color: u8,
    pub symbol: u8,
    /// The token `profile_avatar_pick` returned, for a photo style.
    pub photo: Option<String>,
}

#[derive(Clone, Debug, serde::Serialize, specta::Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ProfileAvatarPickV1 {
    Picked { token: String },
    Cancelled,
    Unsupported,
    Unavailable,
}

/// One staged photo at a time: a newer pick replaces an unsaved one.
struct Pick {
    owner: std::sync::Weak<zephium_ipc::PanelOwner>,
    token: String,
    bytes: Arc<Vec<u8>>,
}
static STAGED: Mutex<Option<Pick>> = Mutex::new(None);

pub fn staged(client: &Client, token: &str) -> Option<Arc<Vec<u8>>> {
    STAGED
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .as_ref()
        .filter(|pick| {
            client.current()
                && pick.token == token
                && pick.owner.ptr_eq(&Arc::downgrade(&client.owner))
        })
        .map(|pick| pick.bytes.clone())
}

fn profile_of(value: &str) -> Option<ProfileId> {
    ProfileId::parse(value).filter(|id| id.to_string() == value)
}

fn avatar_of(
    client: &Client,
    input: &ProfileAvatarInputV1,
) -> Option<(ProfileAvatar, Option<Arc<Vec<u8>>>)> {
    let style = match input.style {
        ProfileAvatarStyleView::Initials => ProfileAvatarStyle::Initials,
        ProfileAvatarStyleView::Symbol => ProfileAvatarStyle::Symbol,
        ProfileAvatarStyleView::Photo => ProfileAvatarStyle::Photo,
    };
    let photo = match (style, input.photo.as_deref()) {
        (ProfileAvatarStyle::Photo, Some(token)) if token.len() <= 64 => {
            Some(staged(client, token)?)
        }
        (ProfileAvatarStyle::Photo, _) => return None,
        (_, _) => None,
    };
    let avatar = ProfileAvatar {
        style,
        color: input.color,
        symbol: input.symbol,
        revision: 0,
    };
    avatar.valid().then_some((avatar, photo))
}

pub async fn profiles_get(caller: &Client) -> Result<Option<ProfilesView>, crate::Unavailable> {
    let shell = caller.services.shell.clone();
    if !caller.current() {
        return Ok(None);
    }
    let receiver = shell.profiles();
    Ok(
        tokio::task::spawn_blocking(move || receiver.recv_timeout(Duration::from_secs(4)))
            .await
            .ok()
            .and_then(Result::ok)
            .flatten(),
    )
}

pub fn profiles_create(
    caller: &Client,
    name: String,
    avatar: ProfileAvatarInputV1,
    and_switch: bool,
) -> OperationAdmission {
    let shell = caller.services.shell.clone();
    if !caller.current() || !super::bounded(&name, super::MAX_PROFILE_NAME_BYTES) {
        return super::rejected_operation();
    }
    let Some((avatar, photo)) = avatar_of(caller, &avatar) else {
        return super::rejected_operation();
    };
    super::dispatch_operation(
        caller,
        &shell,
        Command::CreateProfile {
            name,
            avatar,
            photo,
            switch: and_switch,
        },
    )
}

pub fn profiles_switch(caller: &Client, profile: String) -> OperationAdmission {
    let shell = caller.services.shell.clone();
    let Some(profile) = profile_of(&profile).filter(|_| caller.current()) else {
        return super::rejected_operation();
    };
    super::dispatch_operation(caller, &shell, Command::SwitchProfile(profile))
}

pub fn profiles_rename(caller: &Client, profile: String, name: String) -> OperationAdmission {
    let shell = caller.services.shell.clone();
    let Some(profile) = profile_of(&profile)
        .filter(|_| caller.current() && super::bounded(&name, super::MAX_PROFILE_NAME_BYTES))
    else {
        return super::rejected_operation();
    };
    super::dispatch_operation(caller, &shell, Command::RenameProfile { profile, name })
}

pub fn profiles_set_avatar(
    caller: &Client,
    profile: String,
    avatar: ProfileAvatarInputV1,
) -> OperationAdmission {
    let shell = caller.services.shell.clone();
    let (Some(profile), Some((avatar, photo))) = (profile_of(&profile), avatar_of(caller, &avatar))
    else {
        return super::rejected_operation();
    };
    if !caller.current() {
        return super::rejected_operation();
    }
    super::dispatch_operation(
        caller,
        &shell,
        Command::SetProfileAvatar {
            profile,
            avatar,
            photo,
        },
    )
}

/// Picks a picture natively and stages its 256px square copy.
pub async fn profile_avatar_pick(
    caller: &Client,
    path: std::path::PathBuf,
) -> Result<ProfileAvatarPickV1, crate::Unavailable> {
    if !caller.current() {
        return Ok(ProfileAvatarPickV1::Unavailable);
    }
    let prepared = tokio::task::spawn_blocking(move || -> Option<Vec<u8>> {
        let file = std::fs::File::open(&path).ok()?;
        let metadata = file.metadata().ok()?;
        if !metadata.is_file() || metadata.len() > MAX_PICKED_BYTES {
            return None;
        }
        let bytes = crate::media::read_import_bytes(file, MAX_PICKED_BYTES).ok()?;
        zephium_store::prepare_avatar_photo(&bytes).ok()
    })
    .await
    .map_err(|_| crate::Unavailable)?;
    let Some(bytes) = prepared else {
        return Ok(ProfileAvatarPickV1::Unsupported);
    };
    if !caller.current() {
        return Ok(ProfileAvatarPickV1::Unavailable);
    }
    let token = ProfileId::generate().to_string();
    *STAGED
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(Pick {
        token: token.clone(),
        owner: Arc::downgrade(&caller.owner),
        bytes: Arc::new(bytes),
    });
    Ok(ProfileAvatarPickV1::Picked { token })
}

pub async fn profile_avatar(client: &Client, profile: ProfileId) -> Option<Vec<u8>> {
    if !client.current() {
        return None;
    }
    let rx = client.services.shell.profile_avatar_photo(profile);
    let bytes = tokio::task::spawn_blocking(move || rx.recv_timeout(Duration::from_secs(3)))
        .await
        .ok()?
        .ok()??;
    client.current().then_some(bytes)
}
