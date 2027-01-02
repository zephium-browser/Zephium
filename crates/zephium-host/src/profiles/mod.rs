//! Only a fully closed profile can be replaced. Selection records the next
//! profile to open, never changes an existing engine partition in place.
mod links;
use crate::cards::Event;
use crate::owner::{Owner, Result, STALE};
pub use links::{LinkRule, LinkSource};
use std::{
    sync::{Arc, OnceLock, Weak},
    time::{Duration, Instant},
};
use zephium_core::ports::engine::{Engine, ProfileDataErasureOutcome};
use zephium_core::{ids::ProfileId, ports::store::*, profiles::*, session::*};
use zephium_engine::WebviewEngine;
use zephium_store::SqliteStore;

pub(crate) type Native = Arc<OnceLock<(Weak<WebviewEngine>, async_channel::Sender<Event>)>>;

#[derive(Default, Clone)]
pub(crate) struct OpenProfiles {
    ids: Arc<std::sync::Mutex<std::collections::HashSet<ProfileId>>>,
    pub(crate) shared: Arc<OnceLock<zephium_engine::SharedStores>>,
    pub(crate) fresh: Arc<std::sync::atomic::AtomicBool>,
}
pub(crate) struct Registration {
    pub profiles: OpenProfiles,
    id: ProfileId,
}
impl Drop for Registration {
    fn drop(&mut self) {
        if let Ok(mut ids) = self.profiles.ids.lock() {
            ids.remove(&self.id);
        }
    }
}
impl OpenProfiles {
    pub fn register(&self, id: ProfileId) -> Result<Registration> {
        if !self.ids.lock().map_err(|_| STALE)?.insert(id) {
            return Err("This profile is already open.");
        }
        Ok(Registration {
            profiles: self.clone(),
            id,
        })
    }
}
#[derive(Clone)]
pub enum ProfileAsk {
    Refresh,
    RememberLink(LinkSource),
    ForgetLink(LinkRule),
    /// Profiles that were brought over, taken once by their owner.
    Publish(Arc<std::sync::Mutex<Option<crate::migration::Ready>>>),
    Create(String),
    Rename(ProfileId, String),
    Move(ProfileId, usize),
    Select(ProfileId),
    Avatar(ProfileId, ProfileAvatar, Option<std::path::PathBuf>),
    Photo(ProfileId, u32),
    Remove(ProfileId),
    RetryRemoval(ProfileId),
}
pub struct ProfilesView {
    pub current: ProfileId,
    pub links: Vec<LinkRule>,
    pub links_available: bool,
    pub shared: Vec<ProfileId>,
    pub selected: ProfileId,
    pub profiles: Vec<PersistedProfile>,
    pub avatars: Vec<(ProfileId, ProfileAvatar)>,
    pub photo: Option<(ProfileId, u32, Arc<[u8]>)>,
    pub pending_removal: Vec<PendingProfileDeletion>,
    pub cleanup_error: Option<&'static str>,
}
pub type ProfileOwner = Owner<ProfileAsk, ProfilesView>;
const ACTIVE: &str = "profile.selected";
const WRITE: &str = "Couldn’t save profiles.";
fn name(value: String) -> Result<String> {
    profile_name(&value).ok_or("Enter a profile name.")
}
pub(crate) fn selected(store: &SqliteStore, state: &SessionState) -> Option<PersistedProfile> {
    let choice = store
        .app_setting(ACTIVE)
        .and_then(|id| ProfileId::parse(&id));
    state
        .profiles
        .iter()
        .find(|p| Some(p.id) == choice)
        .or_else(|| state.profiles.first())
        .cloned()
}
fn read(store: &SqliteStore) -> Result<SessionState> {
    let SessionLoad::Loaded { state, .. } = store.load_session() else {
        return Err("Couldn’t read profiles.");
    };
    if !state.items.is_empty()
        || !state.spaces.is_empty()
        || state
            .profiles
            .iter()
            .any(|p| p.kind == ProfileKind::Incognito)
    {
        return Err("This profile needs migration.");
    }
    Ok(state)
}
fn view(
    store: &SqliteStore,
    current: ProfileId,
    shared: &OnceLock<zephium_engine::SharedStores>,
) -> Result<ProfilesView> {
    let state = read(store)?;
    let ProfileDeletionLoad::Loaded(pending_removal) = store.pending_profile_deletions() else {
        return Err("Couldn’t check profile cleanup.");
    };
    let links = links::read_rules(store, &state.profiles);
    Ok(ProfilesView {
        current,
        links_available: links.is_ok(),
        links: links.unwrap_or_default(),
        shared: shared
            .get()
            .map(|s| s.profiles().to_vec())
            .unwrap_or_default(),
        selected: selected(store, &state).ok_or(STALE)?.id,
        profiles: state.profiles,
        avatars: store.load_profile_avatars(),
        photo: None,
        pending_removal,
        cleanup_error: None,
    })
}
fn settle(
    store: &SqliteStore,
    id: ProfileId,
    target: ProfileId,
    shared: &OnceLock<zephium_engine::SharedStores>,
    native: &Native,
    forget: &dyn Fn(ProfileId) -> bool,
) -> Result<ProfilesView> {
    let mut before = view(store, id, shared)?;
    let row = before
        .pending_removal
        .iter()
        .find(|p| p.profile == target)
        .ok_or(STALE)?;
    if target == id || before.profiles.iter().any(|p| p.id == target) {
        return Err(STALE);
    }
    // The registry already excludes the removed profile. Retry a failed
    // rule write with the rest of cleanup, without delaying native erasure.
    let cleaned = before.links_available && links::write_rules(store, &before.links).is_ok();
    if !row.native_erasure_verified {
        let (engine, events) = native.get().ok_or("Finish opening this profile first.")?;
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        engine
            .upgrade()
            .ok_or(crate::owner::CLOSED)?
            .erase_profile_data(
                target,
                Box::new(move |result| {
                    let _ = tx.send(result);
                }),
            );
        if !matches!(
            rx.recv_timeout(Duration::from_secs(30)),
            Ok(ProfileDataErasureOutcome::Verified)
        ) {
            crate::cards::emit(events, Event::Failed);
            before.cleanup_error =
                Some("Couldn’t verify site data removal. Restart Zephium to retry.");
            return Ok(before);
        }
    }
    // Its passwords, and the key to them.
    if !forget(target)
        || !store.forget_copies()
        || !cleaned
        || store.finalize_profile_deletion(target, Instant::now() + Duration::from_secs(8))
            != ProfileDeletionFinalizeOutcome::Completed
    {
        before = view(store, id, shared)?;
        before.cleanup_error = Some("Some profile files may remain. Retry removal.");
        return Ok(before);
    }
    view(store, id, shared)
}

/// A picture the person chose, small and square as it is kept.
pub fn photo(path: &std::path::Path) -> Result<Vec<u8>> {
    use std::io::Read;
    const BAD: &str = "Choose a local image up to 32 MB.";
    const LIMIT: u64 = 32 << 20;
    let mut options = std::fs::File::options();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW);
    }
    let file = options.open(path).map_err(|_| BAD)?;
    let meta = file.metadata().map_err(|_| BAD)?;
    if !meta.is_file() || meta.len() > LIMIT {
        return Err(BAD);
    }
    let mut v = Vec::with_capacity(meta.len() as usize);
    file.take(meta.len() + 1)
        .read_to_end(&mut v)
        .map_err(|_| BAD)?;
    if v.len() as u64 != meta.len() {
        return Err(BAD);
    }
    zephium_store::prepare_avatar_photo(&v).map_err(|_| "Choose a smaller image.")
}

pub(crate) fn new(
    store: Arc<SqliteStore>,
    id: ProfileId,
    native: Native,
    open: OpenProfiles,
    forget: Box<dyn Fn(ProfileId) -> bool + Send>,
) -> Result<ProfileOwner> {
    let shared = open.shared.clone();
    let initial = view(&store, id, &shared)?;
    Ok(Owner::new(initial, move |ask, old| {
        // Serialize registry edits across profile owners and opening a sibling.
        let open = open.ids.lock().map_err(|_| STALE)?;
        let mut state = read(&store)?;
        if state.profiles != old.profiles
            && !matches!(
                ask,
                ProfileAsk::Refresh
                    | ProfileAsk::Publish(_)
                    | ProfileAsk::RememberLink(_)
                    | ProfileAsk::ForgetLink(_)
            )
        {
            return Err(STALE);
        }
        let rows = &mut state.profiles;
        let index = |id| rows.iter().position(|p| p.id == id).ok_or(STALE);
        match ask {
            ProfileAsk::Publish(ready) => {
                let ready = ready.lock().ok().and_then(|mut r| r.take());
                let ready = ready.ok_or(crate::owner::STALE)?;
                if ready
                    .staged
                    .profiles()
                    .iter()
                    .any(|added| rows.iter().any(|p| p.id == added.id))
                {
                    return Err(crate::migration::DUPLICATE);
                }
                if rows.len() + ready.staged.profiles().len() > MAX_SESSION_PROFILES {
                    return Err("There isn’t room for that many profiles.");
                }
                if shared.get().is_some() {
                    return Err(crate::migration::DUPLICATE);
                }
                if !store.publish_import(zephium_store::ImportPlan {
                    current: id,
                    default_apps: &crate::contract::DEFAULT_APPS,
                    staged: ready.staged,
                    report: ready.report,
                }) {
                    return Err("Couldn’t save the new profiles.");
                }
                // No named profile can open between the registry commit and
                // installing the shared stores while this gate is held.
                shared
                    .set(ready.shared)
                    .map_err(|_| crate::migration::REGISTERED)?;
                return view(&store, id, &shared).map_err(|_| crate::migration::REGISTERED);
            }
            ProfileAsk::Refresh => return view(&store, id, &shared),
            ProfileAsk::RememberLink(source) => {
                index(id)?;
                links::edit(
                    &store,
                    rows,
                    LinkRule {
                        source,
                        profile: id,
                    },
                    true,
                )?;
                return view(&store, id, &shared);
            }
            ProfileAsk::ForgetLink(rule) => {
                links::edit(&store, rows, rule, false)?;
                return view(&store, id, &shared);
            }
            ProfileAsk::Create(value) => {
                if rows.len() >= MAX_SESSION_PROFILES {
                    return Err("The profile list is full.");
                }
                rows.push(PersistedProfile {
                    id: ProfileId::generate(),
                    name: name(value)?,
                    kind: ProfileKind::Named,
                })
            }
            ProfileAsk::Rename(target, value) => {
                let i = index(target)?;
                rows[i].name = name(value)?
            }
            ProfileAsk::Move(target, to) => {
                if to >= rows.len() {
                    return Err(STALE);
                }
                let row = rows.remove(index(target)?);
                rows.insert(to, row);
                if store.app_setting(ACTIVE).is_none()
                    && !store.set_app_setting(ACTIVE.into(), id.to_string())
                {
                    return Err(WRITE);
                }
            }
            ProfileAsk::Select(target) => {
                index(target)?;
                if !store.set_app_setting(ACTIVE.into(), target.to_string()) || !store.flush() {
                    return Err(WRITE);
                }
                let current = view(&store, id, &shared)?;
                if current.selected != target {
                    return Err(WRITE);
                }
                return Ok(current);
            }
            ProfileAsk::Photo(target, revision) => {
                index(target)?;
                let mut snapshot = view(&store, id, &shared)?;
                if !snapshot.avatars.iter().any(|(p, a)| {
                    *p == target && a.revision == revision && a.style == ProfileAvatarStyle::Photo
                }) {
                    return Err(STALE);
                }
                let (send, recv) = std::sync::mpsc::sync_channel(1);
                store.profile_avatar_photo(
                    target,
                    Box::new(move |result| {
                        let _ = send.send(result);
                    }),
                );
                let photo = recv
                    .recv_timeout(Duration::from_secs(8))
                    .ok()
                    .flatten()
                    .ok_or("Couldn’t load the profile picture.")?;
                snapshot.photo = Some((target, revision, photo.into()));
                return Ok(snapshot);
            }
            ProfileAsk::Avatar(target, mut avatar, path) => {
                index(target)?;
                if !avatar.valid() {
                    return Err("Choose a valid avatar.");
                }
                let revision = old
                    .avatars
                    .iter()
                    .find(|(p, _)| *p == target)
                    .map_or(0, |(_, v)| v.revision);
                if avatar.revision != revision {
                    return Err(STALE);
                }
                avatar.revision = revision.checked_add(1).ok_or(WRITE)?;
                if path.is_some() != (avatar.style == ProfileAvatarStyle::Photo) {
                    return Err("Choose a picture for this avatar.");
                }
                let photo = path.map(|path| photo(&path).map(Arc::new)).transpose()?;
                let (tx, rx) = std::sync::mpsc::sync_channel(1);
                store.save_profile_avatar(
                    target,
                    avatar,
                    photo,
                    Box::new(move |ok| {
                        let _ = tx.send(ok);
                    }),
                );
                if rx.recv_timeout(std::time::Duration::from_secs(8)) != Ok(true) {
                    return Err(WRITE);
                }
                return view(&store, id, &shared);
            }
            ProfileAsk::RetryRemoval(target) => {
                return settle(&store, id, target, &shared, &native, &forget)
            }
            ProfileAsk::Remove(target) => {
                let i = index(target)?;
                if open.contains(&target)
                    || target == old.selected
                    || rows.len() == 1
                    || rows[i].kind == ProfileKind::Default
                {
                    return Err("Keep the default profile and switch away from the profile you want to remove.");
                }
                if native.get().and_then(|(e, _)| e.upgrade()).is_none() {
                    return Err("Finish opening this profile first.");
                }
                rows.remove(i);
                if !matches!(
                    store.authorize_profile_deletion(
                        target,
                        state,
                        std::time::Instant::now() + std::time::Duration::from_secs(8)
                    ),
                    ProfileDeletionAuthorizeOutcome::Authorized
                        | ProfileDeletionAuthorizeOutcome::AlreadyAuthorized
                ) {
                    return Err("Couldn’t confirm profile removal. Refresh profiles.");
                }
                crate::memory::erase(&store, target);
                crate::own_keys::erase(&store, target);
                return settle(&store, id, target, &shared, &native, &forget);
            }
        }
        store.save_session(state.clone());
        if !store.flush() || read(&store)? != state {
            return Err(WRITE);
        }
        view(&store, id, &shared)
    }))
}

#[tokio::test]
async fn selecting_another_profile_preserves_the_open_partition_until_reopen() {
    use crate::{cards::Profile, ProfileDirectory};
    let (_dir, temp) = ProfileDirectory::throwaway().unwrap();
    let open = || Profile::prepare(ProfileDirectory::open(temp.path().to_owned()).unwrap());
    let first = open().await.unwrap();
    let original = first.id();
    let owner = &first.profiles;
    owner
        .ask(ProfileAsk::Create("Work".into()))
        .unwrap()
        .await
        .unwrap()
        .unwrap();
    let target = owner
        .latest()
        .value
        .profiles
        .iter()
        .find(|row| row.id != original)
        .unwrap()
        .id;
    owner
        .ask(ProfileAsk::Select(target))
        .unwrap()
        .await
        .unwrap()
        .unwrap();
    assert_eq!(original, owner.latest().value.current);
    assert!(owner
        .ask(ProfileAsk::Remove(original))
        .unwrap()
        .await
        .unwrap()
        .is_err());
    assert!(owner
        .ask(ProfileAsk::Remove(target))
        .unwrap()
        .await
        .unwrap()
        .is_err());
    assert!(first.close().await);
    let next = open().await.unwrap();
    assert_eq!(target, next.id());
    assert!(next.close().await);
}
