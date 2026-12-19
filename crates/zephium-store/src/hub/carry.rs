//! Both paths are private staging directories. Import only browser records,
//! never download paths, API clients, application sessions or their grants.
use super::*;
use std::path::Path;
use zephium_core::session::SessionState;

pub struct BrowserImport {
    pub state: SessionState,
    pub visits: usize,
    pub bookmarks: usize,
    pub notes: usize,
}
pub fn import_browser(copy: &Path, destination: &Path) -> Result<BrowserImport, StoreOpenError> {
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
    for key in zephium_core::preferences::KEYS
        .iter()
        .copied()
        .chain(["keymap"])
    {
        if let Some(value) = source.app_setting(key)
            && !target.set_app_setting(key, &value)?
        {
            return Err(rusqlite::Error::InvalidQuery.into());
        }
    }
    if let Some(active) = state
        .spaces
        .iter()
        .find(|s| Some(s.id) == state.active_space)
    {
        target.set_app_setting("profile.selected", &active.profile.to_string())?;
    }
    for p in &state.profiles {
        let id = p.id;
        let previous = source.profile_conn(id)?;
        notes += previous.query_row(
            "SELECT count(*) FROM user_resources WHERE kind='note' AND trashed=0",
            [],
            |row| row.get::<_, usize>(0),
        )?;
        let db = target.profile_conn(id)?;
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
        db.execute_batch("DETACH DATABASE previous")?;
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
        state,
        visits,
        bookmarks,
        notes,
    })
}
