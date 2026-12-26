//! Both paths are private staging directories. Import only browser records,
//! never download paths, API clients, application sessions or their grants.
use super::*;
use std::collections::BTreeMap;
use std::path::Path;
use zephium_core::preferences::Preference;
use zephium_core::session::SessionState;

/// Return false to interrupt staging. SQLite and the backup loop also tick
/// during a single large profile.
pub type ImportProgress = std::sync::Arc<dyn Fn() -> bool + Send + Sync>;

pub struct StagedProfiles {
    pub(super) profiles: Vec<PersistedProfile>,
    pub(super) selected: Option<ProfileId>,
    pub(super) keys: HashSet<String>,
}
impl StagedProfiles {
    pub fn profiles(&self) -> &[PersistedProfile] {
        &self.profiles
    }
}

pub struct BrowserImport {
    pub staged: StagedProfiles,
    pub state: SessionState,
    pub visits: usize,
    pub bookmarks: usize,
    pub notes: usize,
    pub display: BTreeMap<String, String>,
}
impl BrowserImport {
    pub const DISPLAY: [Preference; 9] = [
        Preference::Appearance,
        Preference::Motion,
        Preference::Contrast,
        Preference::FontSize,
        Preference::Density,
        Preference::Material,
        Preference::Sidebar,
        Preference::Width,
        Preference::Zoom,
    ];
}
pub fn import_browser(
    copy: &Path,
    destination: &Path,
    progress: ImportProgress,
    mut profile: impl FnMut(usize, usize),
) -> Result<BrowserImport, StoreOpenError> {
    if copy.file_name() != Some(std::ffi::OsStr::new("copy"))
        || destination.file_name() != Some(std::ffi::OsStr::new("ready"))
        || copy.parent() != destination.parent()
        || copy.parent().and_then(Path::file_name) != Some(std::ffi::OsStr::new(".carry-stage"))
    {
        return Err(rusqlite::Error::InvalidQuery.into());
    }
    let mut visits = 0;
    let mut bookmarks = 0;
    let mut notes = 0;
    let mut source = Hub::open(copy.to_owned())?;
    let state = source.load()?.ok_or(rusqlite::Error::InvalidQuery)?;
    if !source.degraded_profile_ids().is_empty()
        || state.profiles.is_empty()
        || zephium_core::session::canonicalize(state.clone()) != state
    {
        return Err(rusqlite::Error::InvalidQuery.into());
    }
    let mut target = Hub::open(destination.to_owned())?;
    if target.has_authoritative_snapshot()? {
        return Err(rusqlite::Error::InvalidQuery.into());
    }
    target.save(&SessionState {
        profiles: state.profiles.clone(),
        ..Default::default()
    })?;
    for (name, value) in zephium_core::preferences::migrations(|key| source.app_setting(key)) {
        if !source.set_app_setting(name, &value)? {
            return Err(rusqlite::Error::InvalidQuery.into());
        }
    }
    let mut display = BTreeMap::new();
    for key in zephium_core::preferences::KEYS
        .iter()
        .copied()
        .chain(["keymap"])
    {
        let Some(mut value) = source.app_setting(key) else {
            continue;
        };
        if let Some(pref) = Preference::named(key)
            && BrowserImport::DISPLAY.contains(&pref)
        {
            if !pref.spec().accepts(&value) {
                continue;
            }
            if pref == Preference::Sidebar && value == "compact" {
                value = "hidden".into();
            }
            display.insert(key.to_owned(), value.clone());
        }
        if !target.set_app_setting(key, &value)? {
            return Err(rusqlite::Error::InvalidQuery.into());
        }
    }
    let selected = state
        .spaces
        .iter()
        .find(|s| Some(s.id) == state.active_space)
        .map(|s| s.profile);
    for (index, p) in state.profiles.iter().enumerate() {
        profile(index, state.profiles.len());
        if !progress() {
            return Err(rusqlite::Error::InvalidQuery.into());
        }
        let id = p.id;
        let previous = source.profile_conn(id)?;
        notes += previous.query_row(
            "SELECT count(*) FROM user_resources WHERE kind='note' AND trashed=0",
            [],
            |row| row.get::<_, usize>(0),
        )?;
        let db = target.profile_conn(id)?;
        let tick = progress.clone();
        db.progress_handler(20_000, Some(move || !tick()))?;
        let path = copy.join(format!("profile-{id}.sqlite"));
        db.execute(
            "ATTACH DATABASE ? AS previous",
            [path
                .to_str()
                .ok_or(rusqlite::Error::InvalidPath(path.clone()))?],
        )?;
        let tx = db.transaction()?;
        tx.execute_batch("PRAGMA defer_foreign_keys=ON;
            INSERT INTO history SELECT * FROM previous.history ORDER BY id;
            INSERT INTO bookmarks SELECT * FROM previous.bookmarks;
            INSERT INTO site_zoom SELECT * FROM previous.site_zoom;
            INSERT INTO page_favicons SELECT * FROM previous.page_favicons;
            INSERT INTO search_queries SELECT * FROM previous.search_queries;
            INSERT INTO popup_sites SELECT * FROM previous.popup_sites;
            INSERT INTO download_sites SELECT * FROM previous.download_sites;
            INSERT INTO app_link_sites SELECT * FROM previous.app_link_sites;
            UPDATE page_permission_catalog SET revision=(SELECT revision FROM previous.page_permission_catalog WHERE id=1) WHERE id=1;
            INSERT INTO page_permission_grants SELECT * FROM previous.page_permission_grants;")?;
        visits += tx.query_row("SELECT count(*) FROM history", [], |row| {
            row.get::<_, usize>(0)
        })?;
        bookmarks += tx.query_row("SELECT count(*) FROM bookmarks", [], |row| {
            row.get::<_, usize>(0)
        })?;
        tx.commit()?;
        db.execute_batch("DETACH DATABASE previous; PRAGMA wal_checkpoint(TRUNCATE);")?;
        if !matches!(
            target.load_page_permission_catalog(id)?,
            zephium_core::ports::store::PagePermissionCatalogLoadOutcome::Loaded(_)
        ) {
            return Err(rusqlite::Error::InvalidQuery.into());
        }
    }
    target.meta.execute(
        "ATTACH DATABASE ? AS previous",
        [copy
            .join("meta.sqlite")
            .to_str()
            .ok_or(rusqlite::Error::InvalidQuery)?],
    )?;
    target.meta.execute_batch(
        "INSERT OR REPLACE INTO profile_blocker_sites SELECT * FROM previous.profile_blocker_sites;
        INSERT OR REPLACE INTO profile_avatars SELECT * FROM previous.profile_avatars;
        DETACH DATABASE previous;",
    )?;
    Ok(BrowserImport {
        display,
        staged: StagedProfiles {
            profiles: state.profiles.clone(),
            selected,
            keys: target.app_setting_keys()?,
        },
        state,
        visits,
        bookmarks,
        notes,
    })
}
