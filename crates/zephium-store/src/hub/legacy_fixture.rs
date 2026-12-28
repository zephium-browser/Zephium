use super::*;
use std::path::Path;

/// The released schema, plus an explicitly cooperating lifetime lock.
pub fn create_with_lock(root: &Path) -> rusqlite::Result<ProfileId> {
    let id = create(root)?;
    std::fs::File::create_new(root.join(".store-lock"))
        .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
    Ok(id)
}

/// The shipped 1.0.5 layout has no .store-lock.
pub fn create(root: &Path) -> rusqlite::Result<ProfileId> {
    let io = |e| rusqlite::Error::ToSqlConversionFailure(Box::new(e));
    std::fs::create_dir(root).map_err(io)?;

    let id = ProfileId::generate();
    let space = SpaceId::generate();
    let state = SessionState {
        profiles: vec![PersistedProfile {
            id,
            name: "Field notes".into(),
            kind: ProfileKind::Default,
        }],
        spaces: vec![PersistedSpace {
            profile: id,
            id: space,
            name: "Reading".into(),
            look: Default::default(),
        }],
        active_space: Some(space),
        items: [SpaceSection::Pinned, SpaceSection::Today]
            .into_iter()
            .map(|section| PersistedItem {
                id: ItemId::generate(),
                parent: None,
                placement: Placement::Space { space, section },
                kind: PersistedKind::Tab {
                    url: "https://example.org/coast".into(),
                    title: "Coastal walks".into(),
                    zoom: 1.25,
                    last_active_ms: None,
                    desk: None,
                },
            })
            .collect(),
        ..Default::default()
    };
    let mut meta = Connection::open(root.join("meta.sqlite"))?;
    migrations::apply(&mut meta, &migrations::META[..28])?;
    let tx = meta.transaction()?;
    tx.execute(
        "INSERT INTO profiles VALUES(?1,'Field notes','default',0)",
        [id.to_string()],
    )?;
    Hub::reconcile_blocker_cohort_for_session_commit(&tx, &HashSet::from([id]))?;
    tx.execute(
        "INSERT INTO state(id,last_profile) VALUES(1,?1)",
        [id.to_string()],
    )?;
    tx.execute(
        "INSERT INTO session_snapshot VALUES(1,2,?1)",
        [serde_json::to_string(&state).map_err(|_| rusqlite::Error::InvalidQuery)?],
    )?;
    tx.execute_batch(
        "INSERT INTO settings VALUES ('zoom.default','125'), ('unrelated.private','excluded')",
    )?;
    tx.commit()?;
    let mut db = Connection::open(root.join(format!("profile-{id}.sqlite")))?;
    migrations::apply(&mut db, &migrations::PROFILE[..41])?;
    db.execute_batch("INSERT INTO history(url,title,visited_at) VALUES ('https://example.org/map','Trail map',1790000000);
        INSERT INTO bookmarks VALUES (1,NULL,0,'Trips',NULL,1790000000),
            (2,1,0,'Trail map','https://example.org/map',1790000000);
        INSERT INTO settings VALUES('legacy.private','excluded');
        INSERT INTO userscripts VALUES ('00000000000000000000000001',1,1,1,'// fixture',zeroblob(32));")?;
    let registry = root.join("webext/profiles");
    std::fs::create_dir_all(&registry).map_err(io)?;
    std::fs::write(
        registry.join(format!("{id}.json")),
        br#"{"extensions":[{"id":"abcdefghijklmnopabcdefghijklmnop","name":"Field guide","enabled":true,"hosts":["<all_urls>"]}]}"#,
    )
    .map_err(io)?;
    Ok(id)
}
