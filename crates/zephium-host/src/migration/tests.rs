use super::*;
use crate::{cards::Profile, contract::Window};
use zephium_core::{
    bookmarks::*,
    item::{Placement, SpaceSection},
    ports::store::*,
    product::*,
    profiles::ProfileKind,
    session::*,
};
use zephium_store::SqliteStore;

async fn ask(owner: &MigrationOwner, ask: MigrationAsk) -> Result<u64> {
    owner.ask(ask).unwrap().await.unwrap()
}

#[tokio::test]
async fn recovery_refuses_a_journal_that_names_an_existing_profile() {
    let (source, _keep) = ProfileDirectory::throwaway().unwrap();
    let (destination, _dest) = ProfileDirectory::throwaway().unwrap();
    let root = destination.path.clone();
    let profile = Profile::prepare(destination).await.unwrap();
    let current = profile.id();
    let ready = root.join(".carry-stage/ready");
    fs::create_dir_all(ready.join("product/media")).unwrap();
    let pending = ready.join("partial");
    fs::write(&pending, b"unfinished").unwrap();
    let store = profile.fixture_store();
    let journal = serde_json::json!([{"id": current, "files": [null, null, null]}]).to_string();
    assert!(store.set_app_setting("migration.moving".into(), journal.clone()));
    assert!(store.flush());
    let owner = new(
        root,
        Some(source.path.clone()),
        store.clone(),
        &profile.profiles,
        &profile.settings,
    );
    assert_eq!(ask(&owner, MigrationAsk::Check).await, Err(FAILED));
    assert_eq!(store.app_setting("migration.moving"), Some(journal));
    assert_eq!(store.app_setting(IMPORT_REPORT), None);
    assert_eq!(fs::read(pending).unwrap(), b"unfinished");
    assert_eq!(profile.profiles.latest().value.selected, current);
    assert!(owner.drain().await);
    drop(store);
    assert!(profile.close().await);
}

#[test]
fn display_snapshot_accepts_only_valid_display_choices_for_the_imported_profiles() {
    let ids = (0..MAX_SESSION_PROFILES)
        .map(|_| ProfileId::generate())
        .collect::<Vec<_>>();
    let id = ids[0];
    let report = Migration {
        profiles: ids.len(),
        ..Default::default()
    };
    assert!(display(&serde_json::to_string(&report).unwrap(), id).is_none());
    let mut saved = SavedMigration {
        local_sites: 0,
        report,
        imported: ids,
        display: BTreeMap::from([
            ("appearance".into(), "dark".into()),
            ("zoom.default".into(), "101".into()),
            ("sidebar.width".into(), "461".into()),
            ("sidebar.mode".into(), "minimized".into()),
            ("work.answer-model".into(), "ignored".into()),
            ("outside.enabled".into(), "true".into()),
        ]),
    };
    let raw = serde_json::to_string(&saved).unwrap();
    let values = display(&raw, id).unwrap();
    assert_eq!(values.len(), 1);
    assert!(
        matches!(values.get(&Preference::Appearance), Some(PreferenceValue::Text(s)) if s == "dark")
    );
    saved.report.profiles -= 1;
    assert!(display(&serde_json::to_string(&saved).unwrap(), id).is_none());
}

#[tokio::test]
async fn locked_interrupted_then_reopened() {
    let (source, _keep) = ProfileDirectory::throwaway().unwrap();
    let (destination, _dest) = ProfileDirectory::throwaway().unwrap();
    let root = &destination.path;
    let old = &source.path;
    let id = ProfileId::generate();
    let space = SpaceId::generate();
    let url = "https://example.org/";
    let state = SessionState {
        profiles: vec![PersistedProfile {
            id,
            name: "Mine".into(),
            kind: ProfileKind::Default,
        }],
        spaces: vec![PersistedSpace {
            profile: id,
            id: space,
            name: "Research".into(),
            look: Default::default(),
        }],
        items: [
            (SpaceSection::Pinned, "Reading"),
            (SpaceSection::Pinned, "Reference"),
            (SpaceSection::Today, "Article"),
        ]
        .into_iter()
        .map(|(section, title)| PersistedItem {
            id: ItemId::generate(),
            parent: None,
            placement: Placement::Space { space, section },
            kind: PersistedKind::Tab {
                url: url.into(),
                title: title.into(),
                zoom: 1.,
                last_active_ms: None,
                desk: None,
            },
        })
        .collect(),
        active_space: Some(space),
        ..Default::default()
    };
    let store = SqliteStore::open(old).unwrap();
    store.save_session(state);
    assert!(store.flush());
    store.record_visit(id, url.into(), "Article".into());
    assert!(store.set_app_setting("zoom.default".into(), "125".into()));
    assert!(store.set_app_setting("ui.reduce-motion".into(), "true".into()));
    assert!(store.set_app_setting("ui.text-size".into(), "large".into()));
    assert!(store.set_app_setting("ui.density".into(), "invalid".into()));
    assert!(store.set_app_setting("sidebar.mode".into(), "compact".into()));
    assert!(store.set_app_setting("sidebar.width".into(), "326".into()));
    // The first visit opens and migrates the profile database. Wait for
    // durability before starting the interactive bookmark request's timeout.
    assert!(store.flush());
    assert!(matches!(
        store.bookmarks(
            id,
            BookmarkRequest::AddLink {
                parent: None,
                title: "Article".into(),
                url: url.into(),
                if_absent: true
            }
        ),
        BookmarkReply::Added(_)
    ));
    assert!(store.set_download_site(
        id,
        zephium_core::permissions::PageOrigin::parse_exact("https://example.org").unwrap(),
        Some(false)
    ));
    let open = || Profile::prepare(ProfileDirectory::open(root.clone()).unwrap());
    let first = open().await.unwrap();
    let original = first.id();
    let live = first.fixture_store();
    assert!(live.set_app_setting("sidebar.width".into(), "410".into()));
    assert!(live.flush());
    drop(live);
    let (window, writer) = Window::connect(&first).await.unwrap();
    let owner = new(
        root.clone(),
        Some(old.clone()),
        first.fixture_store(),
        &first.profiles,
        &first.settings,
    );
    ask(&owner, MigrationAsk::Check).await.unwrap();
    assert!(matches!(&*owner.latest(), MigrationState::Available));
    ask(&owner, MigrationAsk::NotNow).await.unwrap();
    assert!(owner.drain().await);
    let owner = new(
        root.clone(),
        Some(old.clone()),
        first.fixture_store(),
        &first.profiles,
        &first.settings,
    );
    ask(&owner, MigrationAsk::Check).await.unwrap();
    assert!(matches!(&*owner.latest(), MigrationState::NotNow));
    assert_eq!(ask(&owner, MigrationAsk::Bring).await, Err(BUSY));
    assert!(matches!(&*owner.latest(), MigrationState::Open { .. }));
    assert_eq!(first.profiles.latest().value.profiles.len(), 1);
    assert_eq!(
        store.shutdown_until(Instant::now() + Duration::from_secs(30)),
        StoreShutdownOutcome::Clean
    );
    drop(store);
    let notes = old.join("notes").join(id.to_string()).join("Notes");
    fs::create_dir_all(&notes).unwrap();
    fs::write(notes.join("One.md"), "A short note").unwrap();
    let pinned = ResourceId::generate().to_string();
    {
        let db = rusqlite::Connection::open(notes.parent().unwrap().join("index.sqlite")).unwrap();
        db.execute_batch("CREATE TABLE notes(id TEXT,path TEXT,pinned INTEGER);")
            .unwrap();
        db.execute("INSERT INTO notes VALUES(?,'One.md',1)", [&pinned])
            .unwrap();
    }
    fs::create_dir(notes.join("Clips")).unwrap();
    fs::write(notes.join("Clips/Large.md"), vec![b'a'; 65537]).unwrap();
    fs::write(notes.join("Clips/Photo.jpg"), [0, 1, 2]).unwrap();
    let before = fs::read(old.join("meta.sqlite")).unwrap();
    let interrupted = root.join(".carry-stage/ready/product");
    fs::create_dir_all(&interrupted).unwrap();
    fs::write(interrupted.join("partial"), "interrupted").unwrap();
    let mut feed = owner.feed();
    feed.mark_unchanged();
    let ticket = owner.ask(MigrationAsk::Bring).unwrap();
    loop {
        feed.changed().await.unwrap();
        match &**feed.borrow_and_update() {
            MigrationState::Bringing {
                part:
                    MigrationPart::ReadProfiles | MigrationPart::Browser | MigrationPart::Workspaces,
                ..
            } => break,
            MigrationState::Bringing { .. } => continue,
            state => panic!("Copy stopped before conversion: {state:?}"),
        }
    }
    // 1.0 can reopen during conversion, even if the user then cancels.
    let exclusive = fs::File::options()
        .read(true)
        .write(true)
        .open(old.join(".store-lock"))
        .unwrap();
    exclusive.try_lock().unwrap();
    ask(&owner, MigrationAsk::Cancel).await.unwrap();
    assert_eq!(ticket.await.unwrap(), Err(CANCELLED));
    assert!(!root.join(".carry-stage").exists());
    drop(exclusive);
    assert_eq!(first.profiles.latest().value.profiles.len(), 1);
    // Neither a direct request nor a stale confirmation can bypass review.
    ask(&owner, MigrationAsk::Bring).await.unwrap();
    assert!(matches!(&*owner.latest(), MigrationState::Review(m) if m.hidden == 0));
    fs::write(notes.join(".hidden"), "private").unwrap();
    fs::write(notes.join("One.zephium-save"), "temporary").unwrap();
    fs::write(notes.join("Upper.MD"), "preserved").unwrap();
    let deleted = old
        .join("notes")
        .join(ProfileId::generate().to_string())
        .join("Notes");
    fs::create_dir_all(&deleted).unwrap();
    fs::write(deleted.join("Old.md"), "removed").unwrap();
    fs::write(deleted.join("File.jpg"), [1]).unwrap();
    ask(&owner, MigrationAsk::Bring).await.unwrap();
    assert!(matches!(&*owner.latest(), MigrationState::Review(m) if m.hidden == 1));
    assert_eq!(first.profiles.latest().value.profiles.len(), 1);
    ask(&owner, MigrationAsk::Bring).await.unwrap();
    let value = owner.latest();
    let MigrationState::Done(report) = &*value else {
        panic!()
    };
    assert_eq!(
        (report.pages, report.notes, report.skipped_notes),
        (3, 2, 1)
    );
    assert_eq!(
        (
            report.temporary_saves,
            report.outside_library,
            report.deleted_attachments,
            report.over_limit
        ),
        (1, 1, 1, 0)
    );
    let clips = root.join("notes").join(id.to_string()).join("Notes/Clips");
    assert_eq!(
        fs::read(clips.parent().unwrap().join("Upper.MD")).unwrap(),
        b"preserved"
    );
    assert_eq!(fs::read(clips.join("Large.md")).unwrap(), vec![b'a'; 65537]);
    assert_eq!(fs::read(clips.join("Photo.jpg")).unwrap(), [0, 1, 2]);
    assert_eq!(
        (report.attachments, report.hidden, report.damaged_indexes),
        (1, 1, 0)
    );
    {
        let db = rusqlite::Connection::open(
            root.join("notes").join(id.to_string()).join("index.sqlite"),
        )
        .unwrap();
        assert_eq!(
            db.query_row(
                "SELECT id FROM notes WHERE pinned=1 AND path='One.md'",
                [],
                |r| r.get::<_, String>(0)
            )
            .unwrap(),
            pinned
        );
    }
    assert_eq!((report.visits, report.bookmarks), (1, 1));
    assert_eq!(fs::read(old.join("meta.sqlite")).unwrap(), before);
    assert!(!root.join(".carry-stage").exists());
    assert_eq!(first.id(), original);
    assert_eq!(first.profiles.latest().value.selected, id);
    assert_eq!(first.profiles.latest().value.profiles.len(), 2);
    assert_eq!(first.settings.latest().value.zoom(), 125);
    assert_eq!(ask(&owner, MigrationAsk::Bring).await, Err(DUPLICATE));
    assert!(matches!(&*owner.latest(), MigrationState::Done(m) if m.profiles == 1));
    assert_eq!(first.profiles.latest().value.profiles.len(), 2);
    assert!(owner.drain().await);
    drop(window);
    assert!(writer.finish().await);
    assert!(first.close().await);
    let store = SqliteStore::open(root).unwrap();
    assert_eq!(
        store
            .history_page_checked(id, "Article", None, None, 100)
            .unwrap()
            .len(),
        1
    );
    assert_eq!(store.download_sites(id).unwrap().len(), 1);
    assert!(
        matches!(store.bookmarks(id,BookmarkRequest::Children{parent:None}),BookmarkReply::Nodes(v) if v.len()==1)
    );
    assert_eq!(store.app_setting("zoom.default").as_deref(), Some("125"));
    assert_eq!(store.app_setting(&format!("{id}.zoom.default")), None);
    assert_eq!(store.app_setting(&format!("{id}.sidebar.mode")), None);
    assert_eq!(store.app_setting(&format!("{id}.sidebar.width")), None);
    assert_eq!(store.app_setting("sidebar.mode").as_deref(), Some("hidden"));
    assert_eq!(store.app_setting("sidebar.width").as_deref(), Some("410"));
    assert_eq!(store.app_setting("ui.density"), None);
    assert!(store.set_app_setting("zoom.default".into(), "150".into()));
    assert!(store.flush());
    assert_eq!(
        store.shutdown_until(Instant::now() + Duration::from_secs(30)),
        StoreShutdownOutcome::Clean
    );
    drop(store);
    let profile = open().await.unwrap();
    assert_eq!(profile.id(), id);
    let settings = profile.settings.latest();
    assert_eq!(settings.value.zoom(), 125);
    assert!(settings.value.enabled(Preference::Motion));
    assert!(matches!(
        settings.value.value(Preference::FontSize),
        PreferenceValue::Number(15)
    ));
    assert!(!settings.value.values.contains_key(&Preference::Density));
    assert!(matches!(
        settings.value.value(Preference::Width),
        PreferenceValue::Number(326)
    ));
    assert!(
        matches!(settings.value.value(Preference::Sidebar), PreferenceValue::Text(mode) if mode == "hidden")
    );
    profile
        .settings
        .ask(SettingChange::Set(
            Preference::Sidebar,
            PreferenceValue::Text("default".into()),
        ))
        .unwrap()
        .await
        .unwrap()
        .unwrap();
    profile
        .settings
        .ask(SettingChange::Set(
            Preference::Zoom,
            PreferenceValue::Number(100),
        ))
        .unwrap()
        .await
        .unwrap()
        .unwrap();
    profile
        .settings
        .ask(SettingChange::Refresh)
        .unwrap()
        .await
        .unwrap()
        .unwrap();
    assert_eq!(profile.settings.latest().value.zoom(), 100);
    let owner = new(
        root.clone(),
        Some(old.join("missing")),
        profile.fixture_store(),
        &profile.profiles,
        &profile.settings,
    );
    ask(&owner, MigrationAsk::Check).await.unwrap();
    assert!(matches!(&*owner.latest(),MigrationState::Done(m) if m.notes==2));
    assert!(owner.drain().await);
    let snap = profile
        .product()
        .snapshot(Scope {
            profile: id,
            space,
            workspace: None,
        })
        .await
        .unwrap();
    assert_eq!(snap.apps.len(), 2);
    assert_eq!(snap.apps[0].title, "Reading");
    assert_eq!(snap.apps[1].title, "Reference");
    assert!(snap.apps.iter().all(|app| app.url == url));
    assert_eq!(snap.home.pages.len(), 2);
    assert_ne!(snap.home.pages[0].page, snap.home.pages[1].page);
    assert_eq!(snap.active.len(), 2);
    let workspace = snap.active.iter().find(|w| w.name == "Imported").unwrap();
    let scope = Scope {
        profile: id,
        space,
        workspace: Some(workspace.id),
    };
    let canvas = profile
        .product()
        .snapshot(scope)
        .await
        .unwrap()
        .canvas
        .unwrap();
    let card = canvas.cards.first().unwrap().id;
    let history = &profile.history;
    let visit = history
        .record(scope, card, url.into(), Default::default())
        .unwrap();
    history
        .title(visit, "Arrived later".into())
        .unwrap()
        .await
        .unwrap()
        .unwrap();
    let alien = Scope {
        profile: ProfileId::generate(),
        ..scope
    };
    let missing = CardId::generate();
    for (scope, card) in [(alien, card), (scope, missing)] {
        drop(
            history
                .record(scope, card, url.into(), Default::default())
                .unwrap(),
        );
    }
    history
        .ask(crate::history::HistoryAsk::Find(Default::default()))
        .unwrap()
        .await
        .unwrap()
        .unwrap();
    let page = history.feed().borrow().value.clone();
    assert_eq!(page.visits.len(), 2);
    assert_eq!(page.visits.parts()[0][0].title, "Arrived later");
    assert!(profile.close().await);
    let reopened = open().await.unwrap();
    assert_eq!(reopened.id(), id);
    assert_eq!(reopened.settings.latest().value.zoom(), 100);
    assert!(reopened.settings.latest().value.enabled(Preference::Motion));
    let settings = reopened.settings.latest();
    assert!(matches!(
        settings.value.value(Preference::Width),
        PreferenceValue::Number(326)
    ));
    assert!(
        matches!(settings.value.values.get(&Preference::Sidebar), Some(PreferenceValue::Text(mode)) if mode == "default")
    );
    assert_eq!(
        reopened
            .fixture_store()
            .app_setting("sidebar.mode")
            .as_deref(),
        Some("hidden")
    );
    assert_eq!(
        reopened
            .fixture_store()
            .app_setting("zoom.default")
            .as_deref(),
        Some("150")
    );
    assert!(reopened.close().await);
}

#[tokio::test]
async fn interrupted_lock_aware_copy_resumes_without_transferring_private_state_or_code() {
    let (parent, _keep) = ProfileDirectory::throwaway().unwrap();
    let source = parent.path.join("legacy");
    let id = zephium_store::legacy_fixture::create_with_lock(&source).unwrap();
    let browser = format!("profile-{id}.sqlite");
    let registry = format!("webext/profiles/{id}.json");
    let snapshot = || {
        ["meta.sqlite", &browser, &registry, ".store-lock"]
            .map(|name| fs::read(source.join(name)).unwrap())
    };
    let before = snapshot();
    let (destination, _dest) = ProfileDirectory::throwaway().unwrap();
    let root = destination.path.clone();
    let stage = root.join(".carry-stage");
    fs::create_dir_all(stage.join("copy")).unwrap();
    fs::write(stage.join("copy/meta.sqlite"), b"unfinished").unwrap();
    let profile = Profile::prepare(destination).await.unwrap();
    let migration = || {
        new(
            root.clone(),
            Some(source.clone()),
            profile.fixture_store(),
            &profile.profiles,
            &profile.settings,
        )
    };
    let owner = migration();
    let other = zephium_store::lock_import_destination(&root).unwrap();
    assert_eq!(
        ask(&owner, MigrationAsk::Check).await,
        Err("Another window is bringing over profiles.")
    );
    assert!(matches!(
        &*owner.latest(),
        MigrationState::Failed {
            action: "Try again",
            ..
        }
    ));
    assert_eq!(
        fs::read(stage.join("copy/meta.sqlite")).unwrap(),
        b"unfinished"
    );
    assert_eq!(profile.fixture_store().app_setting(IMPORT_REPORT), None);
    drop(other);
    ask(&owner, MigrationAsk::Check).await.unwrap();
    assert!(matches!(&*owner.latest(), MigrationState::Interrupted));
    assert!(!stage.exists());
    assert_eq!(profile.profiles.latest().value.profiles.len(), 1);
    assert!(owner.drain().await);
    let owner = migration();
    ask(&owner, MigrationAsk::Check).await.unwrap();
    assert!(matches!(&*owner.latest(), MigrationState::Interrupted));

    let main = source.join(&browser);
    let saved = parent.path.join(&browser);
    fs::rename(&main, &saved).unwrap();
    for suffix in ["-wal", "-journal"] {
        let sidecar = source.join(format!("{browser}{suffix}"));
        fs::write(&sidecar, b"unfinished").unwrap();
        for empty in [false, true] {
            if empty {
                fs::write(&main, []).unwrap();
            }
            assert_eq!(ask(&owner, MigrationAsk::Bring).await, Err(FAILED));
            assert_eq!(profile.profiles.latest().value.profiles.len(), 1);
            assert!(!stage.exists());
            assert_eq!(main.exists(), empty);
            assert_eq!(fs::read(&sidecar).unwrap(), b"unfinished");
        }
        fs::remove_file(&main).unwrap();
        fs::remove_file(sidecar).unwrap();
    }
    for damaged in [Vec::new(), b"broken".to_vec(), {
        let mut future = fs::read(&saved).unwrap();
        future[60..64].copy_from_slice(&999_u32.to_be_bytes());
        future
    }] {
        fs::write(&main, &damaged).unwrap();
        assert_eq!(ask(&owner, MigrationAsk::Bring).await, Err(FAILED));
        assert!(fs::read(&main).unwrap() == damaged);
        assert_eq!(profile.profiles.latest().value.profiles.len(), 1);
        assert!(!stage.exists());
        fs::remove_file(&main).unwrap();
    }
    fs::rename(saved, &main).unwrap();
    ask(&owner, MigrationAsk::Review).await.unwrap();
    assert!(matches!(&*owner.latest(), MigrationState::Review(_)));
    ask(&owner, MigrationAsk::Bring).await.unwrap();
    assert!(matches!(&*owner.latest(), MigrationState::Done(m)
        if (m.profiles, m.bookmarks, m.visits, m.pages, m.extensions_to_reinstall) == (1, 2, 1, 2, 1)));
    assert_eq!(profile.settings.latest().value.zoom(), 125);
    let raw = profile.fixture_store().app_setting(IMPORT_REPORT).unwrap();
    let saved: SavedMigration = serde_json::from_str(&raw).unwrap();
    assert_eq!(saved.imported, vec![id]);
    assert_eq!(
        saved.display,
        BTreeMap::from([("zoom.default".into(), "125".into())])
    );
    assert!(display(&raw, profile.id()).is_none());
    assert_eq!(
        profile.fixture_store().app_setting("unrelated.private"),
        None
    );
    assert_eq!(profile.profiles.latest().value.profiles.len(), 2);

    fs::create_dir_all(stage.join("ready")).unwrap();
    ask(&owner, MigrationAsk::Check).await.unwrap();
    assert!(
        matches!(&*owner.latest(), MigrationState::Done(m) if m.profiles == 1
        && m.extensions.len()==1 && m.extensions[&id].len()==1)
    );
    assert!(!stage.exists());
    assert!(owner.drain().await);

    let other = parent.path.join("other");
    let other_id = zephium_store::legacy_fixture::create_with_lock(&other).unwrap();
    assert_ne!(other_id, id);
    let store = profile.fixture_store();
    let stale = new(
        root.clone(),
        Some(other),
        store.clone(),
        &profile.profiles,
        &profile.settings,
    );
    assert_eq!(ask(&stale, MigrationAsk::Bring).await, Err(DUPLICATE));
    assert!(matches!(&*stale.latest(), MigrationState::Done(m) if m.profiles == 1));
    let lock = zephium_store::lock_import_destination(&root).unwrap();
    assert_eq!(
        ask(&stale, MigrationAsk::NotNow).await,
        Err("Another window is bringing over profiles.")
    );
    drop(lock);
    ask(&stale, MigrationAsk::NotNow).await.unwrap();
    assert!(matches!(&*stale.latest(), MigrationState::Done(_)));
    assert_eq!(store.app_setting(IMPORT_REPORT), Some(raw));
    assert_eq!(profile.profiles.latest().value.profiles.len(), 2);
    assert!(!root.join(format!("profile-{other_id}.sqlite")).exists());
    assert!(!stage.exists());
    let counts = serde_json::to_string(&saved.report).unwrap();
    assert!(store.set_app_setting(IMPORT_REPORT.into(), counts.clone()));
    assert!(store.flush());
    assert_eq!(ask(&stale, MigrationAsk::Bring).await, Err(DUPLICATE));
    assert_eq!(store.app_setting(IMPORT_REPORT), Some(counts));
    assert!(stale.drain().await);
    drop(store);
    assert!(profile.close().await);
    assert!(snapshot() == before, "the 1.0 files changed during import");
    assert!(!root.join(registry).exists());

    let db = |file| {
        rusqlite::Connection::open_with_flags(file, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .unwrap()
    };
    let browser = db(root.join(browser));
    let product = db(root.join(format!("product/product-{id}.sqlite")));
    let has = |db: &rusqlite::Connection, sql: &str| db.prepare(sql).unwrap().exists([]).unwrap();
    assert!(has(
        &browser,
        "SELECT 1 FROM history WHERE title='Trail map' AND url='https://example.org/map'"
    ));
    assert!(has(&browser, "SELECT 1 FROM bookmarks b JOIN bookmarks f ON b.parent_id=f.id WHERE f.title='Trips' AND b.title='Trail map'"));
    assert!(has(
        &product,
        "SELECT 1 FROM pages WHERE url='https://example.org/coast' AND zoom=1.25"
    ));
    assert!(has(
        &product,
        "SELECT 1 FROM apps WHERE title='Coastal walks'"
    ));
    for db in [&browser, &product] {
        assert!(!has(db, "SELECT 1 FROM userscripts"));
        assert!(!has(
            db,
            "SELECT 1 FROM settings WHERE key='legacy.private'"
        ));
    }
}

#[tokio::test]
async fn late_import_keeps_the_open_work_and_explicit_settings() {
    use crate::contract::{Ask, Content, Outcome};
    let (source, _keep) = ProfileDirectory::throwaway().unwrap();
    let (destination, _dest) = ProfileDirectory::throwaway().unwrap();
    let root = destination.path.clone();
    let old = SqliteStore::open(&source.path).unwrap();
    let ids = [ProfileId::generate(), ProfileId::generate()];
    old.save_session(SessionState {
        profiles: ids
            .iter()
            .map(|&id| PersistedProfile {
                id,
                name: "Personal".into(),
                kind: ProfileKind::Named,
            })
            .collect(),
        ..Default::default()
    });
    assert!(old.set_app_setting("zoom.default".into(), "125".into()));
    assert!(old.set_app_setting("search.suggestions".into(), "false".into()));
    assert!(old.set_app_setting("sidebar.mode".into(), "invalid".into()));
    assert!(old.set_app_setting("sidebar.width".into(), "0180".into()));
    assert!(old.flush());
    assert_eq!(
        old.shutdown_until(Instant::now() + Duration::from_secs(30)),
        StoreShutdownOutcome::Clean
    );
    drop(old);
    let registries = source.path.join("webext/profiles");
    fs::create_dir_all(&registries).unwrap();
    let registry = |id| registries.join(format!("{id}.json"));
    let extension = serde_json::json!({"id": "abcdefghijklmnopabcdefghijklmnop"});
    let limit = zephium_core::extensions::MAX_EXTENSION_INSTALLS_PER_PROFILE;
    let too_many = serde_json::json!({"extensions": vec![extension.clone(); limit + 1]});
    fs::write(registry(ids[0]), too_many.to_string()).unwrap();
    let valid = serde_json::json!({"extensions": [extension]}).to_string();
    let linked = source.path.join("unrelated.json");
    fs::write(&linked, &valid).unwrap();
    fs::hard_link(&linked, registry(ids[1])).unwrap();
    fs::write(registry(ProfileId::generate()), &valid).unwrap();
    let first = Profile::prepare(destination).await.unwrap();
    let original = first.id();
    let (mut link, writer) = Window::connect(&first).await.unwrap();
    let Outcome::Done(saved) = link
        .ask(Ask::Note {
            note: None,
            text: "Keep me".into(),
        })
        .settled
        .await
        .unwrap()
    else {
        panic!()
    };
    link.advance();
    let card = saved.card.unwrap();
    let store = first.fixture_store();
    assert!(store.set_app_setting("zoom.default".into(), "100".into()));
    assert!(store.flush());
    let owner = new(
        root.clone(),
        Some(source.path.clone()),
        store.clone(),
        &first.profiles,
        &first.settings,
    );
    let lock = source.path.join(".store-lock");
    fs::remove_file(&lock).unwrap();
    ask(&owner, MigrationAsk::Check).await.unwrap();
    assert!(matches!(&*owner.latest(), MigrationState::Available));
    ask(&owner, MigrationAsk::Review).await.unwrap();
    assert!(matches!(&*owner.latest(), MigrationState::Review(_)));
    assert!(!lock.exists());
    assert_eq!(first.profiles.latest().value.profiles.len(), 1);
    let collision = root.join(format!("product/product-{}.sqlite", ids[1]));
    fs::write(&collision, b"existing").unwrap();
    assert!(ask(&owner, MigrationAsk::Bring).await.is_err());
    assert_eq!(fs::read(&collision).unwrap(), b"existing");
    assert_eq!(store.app_setting("search.suggestions"), None);
    assert!(!lock.exists());
    assert!(!root.join(format!("profile-{}.sqlite", ids[0])).exists());
    fs::remove_file(collision).unwrap();
    ask(&owner, MigrationAsk::Review).await.unwrap();
    assert!(matches!(&*owner.latest(), MigrationState::Review(_)));
    ask(&owner, MigrationAsk::Bring).await.unwrap();
    assert!(
        matches!(&*owner.latest(), MigrationState::Done(m) if m.extensions_to_reinstall == 0 && m.unreadable_lists == 2 && m.skipped_settings>=2)
    );
    assert_eq!(fs::read_to_string(&linked).unwrap(), valid);
    for id in ids {
        assert!(!root.join(format!("webext/profiles/{id}.json")).exists());
    }
    assert_eq!(first.profiles.latest().value.profiles.len(), 3);
    assert_eq!(first.profiles.latest().value.selected, original);
    assert_eq!(store.app_setting("zoom.default").as_deref(), Some("100"));
    let raw = store.app_setting(IMPORT_REPORT).unwrap();
    for id in ids {
        let defaults = display(&raw, id).unwrap();
        assert!(matches!(
            defaults.get(&Preference::Zoom),
            Some(PreferenceValue::Number(125))
        ));
        assert!(!defaults.contains_key(&Preference::Suggestions));
        assert!(!defaults.contains_key(&Preference::Sidebar));
        assert!(!defaults.contains_key(&Preference::Width));
    }
    assert!(display(&raw, original).is_none());
    assert_eq!(store.app_setting("sidebar.mode"), None);
    assert_eq!(store.app_setting("sidebar.width"), None);
    assert_eq!(
        store.app_setting("search.suggestions").as_deref(),
        Some("false")
    );
    assert!(matches!(link.content(card).await.unwrap(),Content::Note(s) if &*s=="Keep me"));
    assert!(owner.drain().await);
    drop(store);
    drop(link);
    assert!(writer.finish().await);
    assert!(first.close().await);
    let next = Profile::prepare(ProfileDirectory::open(root).unwrap())
        .await
        .unwrap();
    assert_eq!(next.id(), original);
    assert_eq!(next.profiles.latest().value.profiles.len(), 3);
    assert!(next.close().await);
}

#[tokio::test]
async fn saved_window_reopens_the_original_profile_and_imported_zoom_stays_separate() {
    use crate::{
        cards::SavedWindow,
        contract::{Ask, Outcome},
    };
    let (parent, _keep) = ProfileDirectory::throwaway().unwrap();
    let source = parent.path.join("legacy");
    let imported = zephium_store::legacy_fixture::create_with_lock(&source).unwrap();
    let (destination, temp) = ProfileDirectory::throwaway().unwrap();
    let root = destination.path.clone();
    let mut first = Profile::prepare(destination).await.unwrap();
    let original = first.id();
    let migration = new(
        root,
        Some(source),
        first.fixture_store(),
        &first.profiles,
        &first.settings,
    );
    let idle = std::mem::replace(&mut first.migration, migration);
    assert!(idle.drain().await);
    let (mut link, writer) = Window::connect(&first).await.unwrap();
    for request in [
        Ask::Set(SettingChange::Set(
            Preference::Zoom,
            PreferenceValue::Number(150),
        )),
        Ask::Bring(MigrationAsk::Review),
        Ask::Bring(MigrationAsk::Bring),
    ] {
        assert!(matches!(
            link.ask(request).settled.await.unwrap(),
            Outcome::Done(_)
        ));
        link.advance();
    }
    let frame = link.current();
    assert_eq!(frame.profiles.value.selected, imported);
    assert_eq!(frame.profiles.value.current, original);
    let saved = SavedWindow {
        slot: link.slot(),
        scope: frame.canvas.scope,
        camera: frame.canvas.workspace.camera,
        front: None,
        screen: String::new(),
        frame: [0., 0., 900., 540.],
        maximized: false,
    };
    assert!(first.save_windows(vec![saved]).await.unwrap());
    drop(link);
    assert!(writer.finish().await && first.close().await);

    let mut reopened = Profile::fixture_with_layout(ProfileDirectory::temporary(&temp).unwrap())
        .await
        .unwrap();
    assert_eq!(reopened.id(), original);
    assert_eq!(reopened.profiles.latest().value.selected, imported);
    let mut windows = reopened.take_windows();
    assert_eq!(windows.len(), 1);
    let saved = windows.pop().unwrap();
    let (here, writer) = Window::restore(
        &reopened,
        Some(saved.slot),
        Some(saved.scope),
        Some(saved.camera),
    )
    .await
    .unwrap();
    assert_eq!(here.current().canvas.scope.profile, original);
    assert_eq!(here.current().settings.value.zoom(), 150);
    let other = reopened.named(imported).await.unwrap();
    let (there, second) = Window::connect(&other).await.unwrap();
    assert_eq!(there.current().canvas.scope.profile, imported);
    assert_eq!(there.current().settings.value.zoom(), 125);
    let store = reopened.fixture_store();
    assert_eq!(
        store.app_setting("profile.original"),
        Some(original.to_string())
    );
    assert_eq!(store.app_setting("zoom.default").as_deref(), Some("150"));
    drop(store);
    drop(there);
    assert!(second.finish().await && other.close().await);
    drop(here);
    assert!(writer.finish().await && reopened.close().await);
}

#[tokio::test]
async fn reopen_guidance_survives_checks_and_deferral_only_for_the_live_owner() {
    let (parent, _keep) = ProfileDirectory::throwaway().unwrap();
    let source = parent.path.join("legacy");
    zephium_store::legacy_fixture::create_with_lock(&source).unwrap();
    let (destination, temp) = ProfileDirectory::throwaway().unwrap();
    let root = destination.path.clone();
    let profile = Profile::prepare(destination).await.unwrap();
    let migration = |profile: &Profile, settings: &SettingsOwner| {
        new(
            root.clone(),
            Some(source.clone()),
            profile.fixture_store(),
            &profile.profiles,
            settings,
        )
    };
    let offline = Arc::new(SqliteStore::in_memory().unwrap());
    let (settings, _) = crate::settings::load(offline.clone(), Arc::default()).unwrap();
    assert_eq!(
        offline.shutdown_until(Instant::now() + Duration::from_secs(30)),
        StoreShutdownOutcome::Clean
    );
    let owner = migration(&profile, &settings);
    ask(&owner, MigrationAsk::Review).await.unwrap();
    assert!(matches!(&*owner.latest(), MigrationState::Review(_)));
    ask(&owner, MigrationAsk::Bring).await.unwrap();
    let saved = profile.fixture_store().app_setting(IMPORT_REPORT).unwrap();
    for request in [MigrationAsk::Check, MigrationAsk::NotNow] {
        assert!(matches!(&*owner.latest(), MigrationState::Done(m) if m.reopen_for_changes));
        ask(&owner, request).await.unwrap();
    }
    assert!(matches!(&*owner.latest(), MigrationState::Done(m) if m.reopen_for_changes));
    assert!(owner.drain().await);
    assert!(settings.drain().await);

    assert!(profile.close().await);
    let profile = Profile::prepare(ProfileDirectory::temporary(&temp).unwrap())
        .await
        .unwrap();
    let reopened = migration(&profile, &profile.settings);
    ask(&reopened, MigrationAsk::Check).await.unwrap();
    assert!(matches!(&*reopened.latest(), MigrationState::Done(m) if !m.reopen_for_changes));
    assert_eq!(
        profile.fixture_store().app_setting(IMPORT_REPORT),
        Some(saved)
    );
    assert_eq!(profile.profiles.latest().value.profiles.len(), 2);
    assert!(reopened.drain().await);
    assert!(profile.close().await);
}

#[tokio::test]
async fn a_new_legacy_profile_without_a_browser_database_is_still_a_profile() {
    let (source, _keep) = ProfileDirectory::throwaway().unwrap();
    let (destination, _dest) = ProfileDirectory::throwaway().unwrap();
    let id = ProfileId::generate();
    let old = SqliteStore::open(&source.path).unwrap();
    old.save_session(SessionState {
        profiles: vec![PersistedProfile {
            id,
            name: "Empty".into(),
            kind: ProfileKind::Default,
        }],
        ..Default::default()
    });
    assert!(old.flush());
    assert_eq!(
        old.shutdown_until(Instant::now() + Duration::from_secs(30)),
        StoreShutdownOutcome::Clean
    );
    drop(old);
    let path = source.path.join(format!("profile-{id}.sqlite"));
    assert!(!path.exists());
    let root = destination.path.clone();
    let profile = Profile::prepare(destination).await.unwrap();
    let owner = new(
        root,
        Some(source.path),
        profile.fixture_store(),
        &profile.profiles,
        &profile.settings,
    );
    ask(&owner, MigrationAsk::Review).await.unwrap();
    ask(&owner, MigrationAsk::Bring).await.unwrap();
    assert!(
        matches!(&*owner.latest(),MigrationState::Done(n) if (n.profiles,n.notes,n.visits,n.pages)==(1,0,0,0))
    );
    assert!(!path.exists());
    assert!(owner.drain().await);
    assert!(profile.close().await);
}

#[tokio::test]
async fn empty_then_heavy_copy_retries_a_damaged_middle_profile() {
    use rusqlite::Connection;
    let (source, _keep) = ProfileDirectory::throwaway().unwrap();
    let (destination, _dest) = ProfileDirectory::throwaway().unwrap();
    let root = destination.path.clone();
    let profile = Profile::prepare(destination).await.unwrap();
    let owner = new(
        root.clone(),
        Some(source.path.clone()),
        profile.fixture_store(),
        &profile.profiles,
        &profile.settings,
    );
    ask(&owner, MigrationAsk::Check).await.unwrap();
    assert!(matches!(&*owner.latest(), MigrationState::Absent));
    let ids = [
        ProfileId::generate(),
        ProfileId::generate(),
        ProfileId::generate(),
    ];
    let space = SpaceId::generate();
    let old = SqliteStore::open(&source.path).unwrap();
    old.save_session(SessionState {
        profiles: ids
            .iter()
            .map(|&id| PersistedProfile {
                id,
                name: "Mine".into(),
                kind: ProfileKind::Named,
            })
            .collect(),
        spaces: vec![PersistedSpace {
            profile: ids[1],
            id: space,
            name: "Reading".into(),
            look: Default::default(),
        }],
        active_space: Some(space),
        recently_closed: vec![PersistedClosedTab {
            profile: ids[1],
            space,
            url: "https://example.org/".into(),
            title: "Article".into(),
            zoom: 1.,
            session_id: None,
            closed_at_ms: None,
            position: None,
        }],
        ..Default::default()
    });
    assert!(old.flush());
    for id in ids {
        old.record_visit(id, "https://example.org/".into(), "Article".into());
        assert!(old.flush());
    }
    assert_eq!(
        old.shutdown_until(Instant::now() + Duration::from_secs(30)),
        StoreShutdownOutcome::Clean
    );
    drop(old);
    let path = |id| source.path.join(format!("profile-{id}.sqlite"));
    let middle = path(ids[1]);
    let backup = source.path.join("backup");
    fs::rename(&middle, &backup).unwrap();
    fs::write(&middle, b"broken").unwrap();
    assert!(ask(&owner, MigrationAsk::Review).await.is_err());
    assert_eq!(profile.profiles.latest().value.profiles.len(), 1);
    assert!(!root.join(".carry-stage").exists());
    assert_eq!(fs::read(&middle).unwrap(), b"broken");
    fs::remove_file(&middle).unwrap();
    fs::rename(&backup, &middle).unwrap();
    let meta = source.path.join("meta.sqlite");
    let db = Connection::open(&meta).unwrap();
    db.execute_batch("INSERT INTO focus_sessions VALUES(100,300,1,200,2,1); UPDATE profile_blocker_settings SET enabled=0;").unwrap();
    db.execute(
        "UPDATE profile_blocker_settings SET enabled=1 WHERE profile_id=?",
        [ids[1].to_string()],
    )
    .unwrap();
    drop(db);
    let db = Connection::open(path(ids[0])).unwrap();
    db.execute_batch("WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<99997)
        INSERT INTO history(url,title,visited_at) SELECT 'https://example.org/'||i,'Read',1790000000 FROM n;
        INSERT INTO downloads VALUES('00000000000000000000000001','00000000000000000000000002',1,1,'{}');").unwrap();
    let payload = serde_json::json!({"id":"00000000000000000000000003","session":"00000000000000000000000002","revision":1,"state":"receiving","created_at":1,"received":1,"filename":"part.txt","source":"https://example.org","staging":source.path.join("private")});
    db.execute("INSERT INTO downloads VALUES('00000000000000000000000003','00000000000000000000000002',1,0,?)",[payload.to_string()]).unwrap();
    drop(db);
    let notes = PathBuf::from("notes")
        .join(ids[2].to_string())
        .join("Notes/Folder");
    fs::create_dir_all(source.path.join(&notes)).unwrap();
    for i in 0..3000 {
        fs::write(
            source.path.join(&notes).join(format!("{i}.md")),
            format!("# Note {i}"),
        )
        .unwrap();
    }
    let before = fs::read(&meta).unwrap();
    ask(&owner, MigrationAsk::Review).await.unwrap();
    assert!(
        matches!(&*owner.latest(),MigrationState::Review(n) if (n.notes,n.visits,n.skipped_downloads,n.unfinished)==(3000,100000,1,1))
    );
    assert_eq!(profile.profiles.latest().value.profiles.len(), 1);
    ask(&owner, MigrationAsk::Bring).await.unwrap();
    assert!(
        matches!(&*owner.latest(),MigrationState::Done(n) if (n.profiles,n.notes,n.visits,n.rounds,n.closed)==(3,3000,100000,2,1))
    );
    assert!(owner.drain().await);
    assert!(profile.close().await);
    assert!(before == fs::read(meta).unwrap());
    assert_eq!(fs::read_dir(root.join(notes)).unwrap().count(), 3000);
    let db = Connection::open(root.join("meta.sqlite")).unwrap();
    for (i, id) in ids.iter().enumerate() {
        assert_eq!(
            db.query_row(
                "SELECT enabled FROM profile_blocker_settings WHERE profile_id=?",
                [id.to_string()],
                |r| r.get::<_, bool>(0)
            )
            .unwrap(),
            i == 1
        );
        let product = Connection::open(root.join(format!("product/product-{id}.sqlite"))).unwrap();
        for table in ["focus_sessions", "canvas_undo"] {
            assert_eq!(
                product
                    .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r
                        .get::<_, usize>(0))
                    .unwrap(),
                usize::from(i == 1)
            );
        }
    }
    let db = Connection::open(root.join(format!("profile-{}.sqlite", ids[0]))).unwrap();
    assert_eq!(db.query_row("SELECT count(*) FROM downloads WHERE terminal=1 AND payload->>'$.state'='interrupted' AND payload->>'$.staging' IS NULL",[],|r|r.get::<_,usize>(0)).unwrap(),1);
    assert!(!db
        .prepare("SELECT 1 FROM download_cleanup")
        .unwrap()
        .exists([])
        .unwrap());
}

#[tokio::test]
async fn consent_binds_the_original_store_and_excludes_a_cooperating_writer_until_shutdown() {
    use crate::profiles::OpenProfiles;
    let (parent, _keep) = ProfileDirectory::throwaway().unwrap();
    let source = parent.path.join("legacy");
    let id = zephium_store::legacy_fixture::create(&source).unwrap();
    let (destination, _dest) = ProfileDirectory::throwaway().unwrap();
    let root = destination.path.clone();
    let profile = Profile::prepare(destination).await.unwrap();
    let owner = new(
        root.clone(),
        Some(source.clone()),
        profile.fixture_store(),
        &profile.profiles,
        &profile.settings,
    );
    let path = source.join(".store-lock");
    let web = source.join("web-content");
    ask(&owner, MigrationAsk::Check).await.unwrap();
    ask(&owner, MigrationAsk::NotNow).await.unwrap();
    ask(&owner, MigrationAsk::Review).await.unwrap();
    assert!(!path.exists() && !web.exists());
    assert!(profile.profiles.latest().value.shared.is_empty());
    let writer = fs::File::create_new(&path).unwrap();
    ask(&owner, MigrationAsk::Review).await.unwrap();
    assert!(!web.exists());
    writer.try_lock().unwrap();
    assert_eq!(ask(&owner, MigrationAsk::Bring).await, Err(BUSY));
    assert!(!web.exists());
    writer.unlock().unwrap();
    ask(&owner, MigrationAsk::Review).await.unwrap();
    ask(&owner, MigrationAsk::Bring).await.unwrap();
    assert_eq!(profile.profiles.latest().value.shared, [id]);
    assert!(owner.drain().await);
    assert!(matches!(
        writer.try_lock(),
        Err(fs::TryLockError::WouldBlock)
    ));
    assert!(profile.close().await);
    writer.try_lock().unwrap();
    let store = SqliteStore::open(root).unwrap();
    let open = OpenProfiles::default();
    assert_eq!(try_restore_shared(&store, Some(&source), &open), Err(BUSY));
    writer.unlock().unwrap();
    #[cfg(target_os = "macos")]
    {
        let missing = OpenProfiles::default();
        restore_shared(&store, None, &missing);
        assert_eq!(missing.shared.get().unwrap().profiles(), [id]);
    }
    #[cfg(windows)]
    fs::create_dir_all(web.join("profiles").join(id.to_string())).unwrap();
    restore_shared(&store, Some(&source), &open);
    assert_eq!(open.shared.get().unwrap().profiles(), [id]);
    assert!(matches!(
        writer.try_lock(),
        Err(fs::TryLockError::WouldBlock)
    ));
    drop(open);
    writer.try_lock().unwrap();
    drop(writer);
    fs::remove_file(&path).unwrap();
    fs::create_dir(&path).unwrap();
    let local = OpenProfiles::default();
    restore_shared(&store, Some(&source), &local);
    assert!(local.shared.get().is_none());
    assert!(local.register(id).is_ok());
    assert!(store.set_app_setting(IMPORT_REPORT.into(), "{".into()));
    assert!(store.flush());
    restore_shared(&store, Some(&source), &local);
    assert!(local.shared.get().is_none());
    assert!(local.register(id).is_ok());
    assert_eq!(
        store.shutdown_until(Instant::now() + Duration::from_secs(30)),
        StoreShutdownOutcome::Clean
    );
}

#[test]
fn missing_site_folder_warns_once_and_never_switches_a_working_profile_back() {
    let store = SqliteStore::in_memory().unwrap();
    let ids = (0..MAX_SESSION_PROFILES)
        .map(|_| ProfileId::generate())
        .collect::<Vec<_>>();
    let mut saved = SavedMigration {
        local_sites: 0,
        report: Migration {
            profiles: ids.len(),
            ..Default::default()
        },
        imported: ids.clone(),
        display: Default::default(),
    };
    let active = [ids[0], ids[ids.len() - 1]];
    assert!(saved.detach(&store, &active, &[ids[0]]).unwrap());
    let mut restored = saved_import(&store).unwrap().unwrap();
    assert!(!restored.detach(&store, &active, &[ids[0]]).unwrap());
    assert!(!restored.detach(&store, &active, &active).unwrap());
    let shared = restored.shared_ids().collect::<Vec<_>>();
    assert_eq!(&*shared, &ids[..ids.len() - 1]);
}
