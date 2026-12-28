use super::super::{automations, session, work_document::environment_store};
use super::*;
use crate::migrations;
use rusqlite::backup::{Backup, StepResult};
use std::collections::{BTreeMap, HashMap, HashSet};
use zephium_core::{
    automations::{AutomationRecipe, AutomationTrigger, TriggerV1},
    item::Placement,
    session::{PersistedKind, SessionState},
    work::environment::WorkEnvironmentReference as Ref,
};

pub(super) fn verify(db: &Connection, profile: ProfileId) -> Result<()> {
    migrations::verify_product(db)?;
    revision(db, profile)?;
    require(!db.prepare("PRAGMA foreign_key_check")?.exists([])?)?;
    require(db.query_row("PRAGMA quick_check", [], |r| r.get::<_, String>(0))? == "ok")
}

pub(super) struct CopyGuard(std::path::PathBuf);
impl Drop for CopyGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Keep a checked, WAL-inclusive copy until the upgrade commits or rolls back.
pub(super) fn verified_copy(db: &Connection, root: &Path, profile: ProfileId) -> Result<CopyGuard> {
    let path = root.join(format!(".product-{profile}-{}.tmp", ResourceId::generate()));
    let guard = CopyGuard(path);
    let mut copy = filesystem::open_database(&guard.0)?;
    {
        let backup = Backup::new(db, &mut copy)?;
        loop {
            match backup.step(256)? {
                StepResult::Done => break,
                StepResult::More => continue,
                _ => return Err(DbError::InvalidQuery),
            }
        }
    }
    copy.execute_batch("PRAGMA journal_mode=DELETE;")?;
    verify(&copy, profile)?;
    require(revision(&copy, profile)? == revision(db, profile)?)?;
    copy.close().map_err(|(_, e)| e)?;
    Ok(guard)
}

fn session_for(root: &Path, profile: ProfileId) -> Result<SessionState> {
    let db = filesystem::read_only(&root.join("meta.sqlite"))?;
    migrations::validate_current(&db, migrations::META)?;
    let state=db.query_row("SELECT schema_version,CASE WHEN length(CAST(data AS BLOB))<=?1 THEN data END FROM session_snapshot WHERE id=1",
        [super::super::MAX_SESSION_SNAPSHOT_BYTES],|r|{
            let version=r.get(0)?;
            require(session::readable_session_version(version))?;
            session::decode_snapshot(r.get_ref(1)?.as_str()?,version).ok_or(DbError::InvalidQuery)
        })?;
    let profiles = db
        .prepare("SELECT id FROM profiles LIMIT 65")?
        .query_map([], |r| parse(r.get(0)?))?
        .collect::<Result<HashSet<ProfileId>>>()?;
    found(profiles.contains(&profile))?;
    require(
        profiles.len() == state.profiles.len()
            && state.profiles.iter().all(|p| profiles.contains(&p.id)),
    )?;
    let canonical = zephium_core::session::canonicalize(state.clone());
    require(canonical == state)?;
    Ok(state)
}

pub(super) fn create(
    path: &Path,
    profile: ProfileId,
    source: Option<&Path>,
    progress: super::super::ImportProgress,
) -> Result<()> {
    let stage = path.with_extension(format!("{}.tmp", ResourceId::generate()));
    let result = (|| {
        let mut db = filesystem::open_database(&stage)?;
        let tick = progress.clone();
        db.progress_handler(20_000, Some(move || !tick()))?;
        let state = if let Some(root) = source {
            let state = session_for(root, profile)?;
            if let Some(from) = filesystem::open_inventory_database(
                &root.join(format!("profile-{profile}.sqlite")),
            )? {
                // SQLite's backup includes committed WAL pages. Never copy a live main file alone.
                let backup = Backup::new(&from, &mut db)?;
                loop {
                    require(progress())?;
                    match backup.step(256)? {
                        StepResult::Done => break,
                        StepResult::More => continue,
                        _ => return Err(DbError::InvalidQuery),
                    }
                }
            }
            state
        } else {
            SessionState::default()
        };
        filesystem::configure(&db)?;
        db.execute_batch("PRAGMA journal_mode=DELETE;")?;
        let tx = db.transaction()?;
        migrations::product_prefix(&tx)?;
        tx.execute_batch(include_str!("schema.sql"))?;
        tx.execute("INSERT INTO product VALUES(?1,0)", [profile.to_string()])?;
        // Browser data has its own owner. Never retain a second searchable
        // history, download path or permission grant in the product copy.
        if source.is_some() {
            tx.execute_batch("DELETE FROM history; DELETE FROM search_queries;
                DELETE FROM userscripts; DELETE FROM settings;
                DELETE FROM page_favicons; DELETE FROM site_zoom; DELETE FROM bookmarks;
                DELETE FROM page_permission_grants; DELETE FROM download_sites;
                DELETE FROM popup_sites; DELETE FROM app_link_sites;
                DELETE FROM downloads; DELETE FROM download_cleanup; DELETE FROM download_preferences;")?;
        }
        import_spaces(&tx, profile, &state)?;
        import_desks(&tx, profile)?;
        import_workflows(&tx)?;
        import_items(&tx, profile)?;
        tx.execute_batch(include_str!("retire.sql"))?;
        import_session(&tx, profile, &state)?;
        if source.is_some() {
            import_loose_notes(&tx)?;
        }
        tx.pragma_update(None, "user_version", 56)?;
        migrations::verify_product(&tx)?;
        require(!tx.prepare("PRAGMA foreign_key_check")?.exists([])?)?;
        require(tx.query_row("PRAGMA quick_check", [], |r| r.get::<_, String>(0))? == "ok")?;
        if let Some(root) = source {
            copy_media(
                &tx,
                profile,
                root,
                path.parent().ok_or(DbError::InvalidQuery)?,
                &progress,
            )?;
        }
        tx.commit()?;
        db.close().map_err(|(_, e)| e)?;
        super::super::publish::move_new(&stage, path)?;
        Ok(())
    })();
    let _ = std::fs::remove_file(stage);
    result
}

fn copy_media(
    db: &Connection,
    profile: ProfileId,
    source: &Path,
    destination: &Path,
    progress: &super::super::ImportProgress,
) -> Result<()> {
    use sha2::{Digest, Sha256};
    let from = crate::MediaStore::new(source.join("media"));
    let to = crate::MediaStore::new(destination.join("media"));
    for digest in super::super::media::referenced_digests(db)? {
        require(progress())?;
        let bytes = from
            .read(
                profile,
                &digest,
                zephium_core::resources::MAX_MEDIA_FILE_BYTES as usize,
            )
            .ok_or(DbError::InvalidQuery)?;
        require(format!("{:x}", Sha256::digest(&bytes)) == digest)?;
        to.put(profile, &digest, &bytes)
            .map_err(|e| DbError::ToSqlConversionFailure(Box::new(e)))?;
    }
    Ok(())
}

fn import_spaces(db: &Connection, profile: ProfileId, state: &SessionState) -> Result<()> {
    for (i, s) in state
        .spaces
        .iter()
        .filter(|s| s.profile == profile)
        .enumerate()
    {
        db.execute("INSERT INTO spaces(id,name,position,look) VALUES(?1,?2,?3,?4)
            ON CONFLICT(id) DO UPDATE SET name=excluded.name,position=excluded.position,look=excluded.look",
            params![s.id.to_string(),s.name,i,json(&s.look)?])?;
    }
    Ok(())
}

fn seed(kind: CardKind, title: String, index: usize) -> Card {
    Card {
        id: CardId::generate(),
        kind,
        title,
        origin: Origin::Field,
        group: GroupId::generate(),
        bounds: Bounds {
            x: (index % 6) as i32 * 392,
            y: (index / 6) as i32 * 288,
            width: 360,
            height: 240,
        },
        placed_by: PlacedBy::System,
        open: false,
        changed: 0,
    }
}

fn import_desks(db: &Connection, profile: ProfileId) -> Result<()> {
    let mut statement = db.prepare("SELECT id FROM work_environments")?;
    for id in statement.query_map([], |r| parse(r.get(0)?))? {
        let w: WorkspaceId = id?;
        let key = w.to_string();
        let desk = environment_store::read(db, profile, w).map_err(|_| DbError::InvalidQuery)?;
        let mut cards = BTreeMap::new();
        let mut parents = HashMap::new();
        let mut names = HashMap::new();
        for row in db
            .prepare(
                "SELECT id,text FROM desk_searches WHERE environment_id=?1 ORDER BY asked_ms,id",
            )?
            .query_map([&key], |r| Ok((r.get::<_, String>(0)?, r.get(1)?)))?
        {
            let (id, text) = row?;
            let search = SearchId::parse(&id).ok_or(DbError::InvalidQuery)?;
            cards.insert(id, seed(CardKind::Search(search), text, cards.len()));
        }
        let mut pages=db.prepare("SELECT id,coalesce(tab_id,id),title,coalesce(parent_id,substr(agent_origin,1,26),search_id),closed_ms IS NULL
            FROM desk_pages WHERE environment_id=?1 ORDER BY opened_ms,id")?;
        let mut rows = pages.query([&key])?;
        while let Some(row) = rows.next()? {
            let id: String = row.get(0)?;
            let mut card = seed(
                CardKind::Page(parse(row.get(1)?)?),
                row.get(2)?,
                cards.len(),
            );
            card.open = row.get(4)?;
            if let Some(source) = row.get::<_, Option<String>>(3)? {
                parents.insert(id.clone(), source);
            }
            cards.insert(id, card);
        }
        for row in db
            .prepare("SELECT id,title FROM agent_sessions WHERE home_desk=?1")?
            .query_map([&key], |r| Ok((r.get::<_, String>(0)?, r.get(1)?)))?
        {
            let (id, title) = row?;
            cards.insert(
                id.clone(),
                seed(CardKind::AgentSession(parse(id)?), title, cards.len()),
            );
        }
        let mut elements = HashMap::new();
        for e in &desk.elements {
            let name = match &e.reference {
                Ref::Search { search } => search.to_string(),
                Ref::DeskPage { page } => page.to_string(),
                Ref::Objective { objective } => objective.to_string(),
                Ref::Session { session } => session.clone(),
                Ref::Browser { tab } => cards
                    .iter()
                    .find(|(_, c)| c.kind == CardKind::Page(*tab))
                    .map(|(key, _)| key.clone())
                    .unwrap_or_else(|| e.id.to_string()),
                _ => e.id.to_string(),
            };
            if !cards.contains_key(&name) {
                let (kind, title) = reference(db, &e.reference)?;
                cards.insert(name.clone(), seed(kind, title, cards.len()));
            }
            let card = cards.get_mut(&name).ok_or(DbError::InvalidQuery)?;
            elements.insert(e.id, card.id);
            if let Some(p) = desk.view.placements.iter().find(|p| p.element == e.id) {
                card.bounds = Bounds {
                    x: p.x,
                    y: p.y,
                    width: p.width,
                    height: p.height,
                };
                card.placed_by = PlacedBy::Person;
            }
            if let Some(area) = desk.areas.iter().find(|a| Some(a.id) == e.area) {
                card.group = parse(area.id.to_string())?;
                names.insert(card.group, area.title.clone());
            }
        }
        let mut moments=db.prepare("SELECT m.id,m.source,m.thread,t.title FROM desk_moments m JOIN desk_threads t ON t.id=m.thread WHERE m.desk=?1")?;
        let mut rows = moments.query([&key])?;
        while let Some(r) = rows.next()? {
            let id: String = r.get(0)?;
            if let Some(card) = cards.get_mut(&id) {
                card.group = parse(r.get(2)?)?;
                names.insert(card.group, r.get(3)?);
                if let Some(source) = r.get::<_, Option<String>>(1)? {
                    parents.insert(id, source);
                }
            }
        }
        for (id, card) in &cards {
            let mut card = card.clone();
            if let Some(parent) = parents.get(id).and_then(|p| cards.get(p)) {
                card.origin = match parent.kind {
                    CardKind::Search(_) => Origin::Search(parent.id),
                    CardKind::Objective(_) | CardKind::AgentSession(_) => Origin::Agent(parent.id),
                    _ => Origin::Card(parent.id),
                };
                if !names.contains_key(&card.group) {
                    let mut root = parent;
                    let mut cursor = parents.get(id);
                    let mut hops = 0;
                    while let Some(next) = cursor.and_then(|k| parents.get(k)) {
                        hops += 1;
                        require(hops <= cards.len())?;
                        let Some(ancestor) = cards.get(next) else {
                            break;
                        };
                        if names.contains_key(&root.group) {
                            break;
                        }
                        root = ancestor;
                        cursor = Some(next);
                    }
                    card.group = root.group;
                    names
                        .entry(root.group)
                        .or_insert_with(|| root.title.clone());
                }
            }
            canvas::group(
                db,
                w,
                card.group,
                names.get(&card.group).unwrap_or(&card.title),
            )?;
            canvas::insert(db, w, &card)?;
        }
        for rel in desk.relations {
            db.execute(
                "INSERT OR IGNORE INTO connections VALUES(?1,?2)",
                params![
                    elements
                        .get(&rel.from)
                        .ok_or(DbError::InvalidQuery)?
                        .to_string(),
                    elements
                        .get(&rel.to)
                        .ok_or(DbError::InvalidQuery)?
                        .to_string()
                ],
            )?;
        }
        for decision in desk.decisions {
            db.execute(
                "UPDATE cards SET choice=?2 WHERE id=?1",
                params![
                    elements
                        .get(&decision.element)
                        .ok_or(DbError::InvalidQuery)?
                        .to_string(),
                    decision.choice
                ],
            )?;
        }
        for area in desk.areas {
            if let Some(task) = area.task {
                let cards = desk
                    .elements
                    .iter()
                    .filter(|e| e.area == Some(area.id))
                    .filter_map(|e| elements.get(&e.id).copied())
                    .collect();
                let ctx = TaskContext {
                    owner: Owner::Person,
                    workspace: Some(w),
                    cards,
                    source: None,
                    watch: None,
                };
                db.execute("UPDATE user_resources SET task_context=?2 WHERE kind='task' AND id=?1 AND task_context IS NULL",params![task.to_string(),json(&ctx)?])?;
            }
        }
    }
    Ok(())
}

fn reference(db: &Connection, r: &Ref) -> Result<(CardKind, String)> {
    let kind = match r {
        Ref::Resource { resource } | Ref::DeskResource { resource, .. } => {
            let rec = db
                .query_row(
                    "SELECT CASE WHEN kind='media' THEN body ->> '$.content.asset.kind' ELSE kind END,title
                    FROM user_resources WHERE id=?1",
                    [resource.to_string()],
                    |r| Ok((r.get::<_, String>(0)?, r.get(1)?)),
                )
                .optional()?;
            let (kind, title) = rec.unwrap_or_default();
            let kind = match kind.as_str() {
                "object" => CardKind::Table(*resource),
                "image" => CardKind::Image(*resource),
                "file" | "pdf" => CardKind::File(*resource),
                _ => CardKind::Note(*resource),
            };
            return Ok((kind, title));
        }
        Ref::Browser { tab } => CardKind::Page(*tab),
        Ref::Objective { objective } => {
            return Ok((
                CardKind::Objective(*objective),
                db.query_row(
                    "SELECT objective FROM works WHERE id=?1",
                    [objective.to_string()],
                    |r| r.get(0),
                )?,
            ))
        }
        Ref::Session { session } => CardKind::AgentSession(parse(session.clone())?),
        Ref::Link { url, title } => {
            require(valid_url(url))?;
            let id = ItemId::generate();
            db.execute(
                "INSERT INTO pages(id,url,title) VALUES(?1,?2,?3)",
                params![id.to_string(), url, title],
            )?;
            return Ok((CardKind::Page(id), title.clone()));
        }
        Ref::Folder { path, name } => {
            let id = ResourceId::generate();
            db.execute(
                "INSERT INTO folders VALUES(?1,?2)",
                params![id.to_string(), path],
            )?;
            return Ok((CardKind::File(id), name.clone()));
        }
        Ref::Artifact {
            objective,
            execution,
            artifact,
        }
        | Ref::Subject {
            objective,
            execution,
            artifact,
            ..
        }
        | Ref::Finding {
            objective,
            execution,
            artifact,
            ..
        }
        | Ref::Source {
            objective,
            execution,
            artifact,
            ..
        } => {
            let part = match r {
                Ref::Subject { index, .. } => Some(ArtifactPart::Subject(*index)),
                Ref::Finding { index, .. } => Some(ArtifactPart::Finding(*index)),
                Ref::Source { index, .. } => Some(ArtifactPart::Source(*index)),
                _ => None,
            };
            CardKind::Artifact {
                work: *objective,
                execution: *execution,
                artifact: *artifact,
                part,
            }
        }
        _ => return Err(DbError::InvalidQuery),
    };
    Ok((kind, String::new()))
}

fn import_workflows(db: &Connection) -> Result<()> {
    for id in db
        .prepare("SELECT id FROM automations")?
        .query_map([], |r| parse(r.get(0)?))?
    {
        let id = id?;
        let a = automations::record(db, id)?.ok_or(DbError::InvalidQuery)?;
        let AutomationRecipe::V1 { instruction, desk } = a.draft.recipe;
        let schedule = match a.draft.trigger {
            AutomationTrigger::V1(TriggerV1::Schedule {
                hour,
                minute,
                weekdays,
            }) => Some(Schedule {
                hour,
                minute,
                weekdays,
            }),
            _ => None,
        };
        let w = Workflow {
            id,
            name: a.draft.name,
            command: format!("/{id}"),
            steps: vec![Step::Instruction(instruction)],
            collects: vec![],
            schedule,
        };
        db.execute(
            "INSERT INTO workflows(id,command,definition) VALUES(?1,?2,?3)",
            params![id.to_string(), w.command, json(&w)?],
        )?;
        let context = TaskContext {
            owner: Owner::Workflow(id),
            workspace: Some(desk),
            cards: vec![],
            source: None,
            watch: None,
        };
        db.execute("INSERT INTO runs(id,title,workflow,context,state,started,finished,result,review)
            SELECT r.id,?2,r.automation,?3,CASE WHEN status='done' THEN 'done' WHEN status IN ('cancelled','skipped','failed') THEN 'cancelled' ELSE 'needs_you' END,
            CAST(r.body ->> '$.started_at' AS INTEGER),CAST(r.body ->> '$.finished_at' AS INTEGER),
            CASE WHEN v.text IS NOT NULL THEN json_object('summary',v.text,'pieces',json_array()) END,status IN ('done','failed')
            FROM automation_runs r LEFT JOIN automation_versions v ON v.automation=r.automation AND v.version=r.output_version WHERE r.automation=?1",
            params![id.to_string(),w.name,json(&context)?])?;
        db.execute("UPDATE workflows SET last_good=(SELECT id FROM runs WHERE workflow=?1 AND state='done' AND result IS NOT NULL ORDER BY started DESC LIMIT 1) WHERE id=?1",[id.to_string()])?;
    }
    Ok(())
}

fn import_items(db: &Connection, profile: ProfileId) -> Result<()> {
    // Older releases stored the tree locally. Feed remaining tabs through
    // the same mapping as the shared session, before retiring the tree.
    let mut statement=db.prepare(
        "SELECT i.id,i.space_id,i.section,i.position,i.url,coalesce(i.title,''),i.zoom,i.parent_id,f.name
         FROM items i LEFT JOIN items f ON f.id=i.parent_id
         WHERE i.kind='tab' AND i.url IS NOT NULL ORDER BY i.position,i.id")?;
    let mut rows = statement.query([])?;
    let mut homes = HashMap::new();
    let mut index = 0;
    while let Some(row) = rows.next()? {
        let key: String = row.get(0)?;
        let url: String = row.get(4)?;
        let title: String = row.get(5)?;
        require(valid_url(&url) && text(&title, 4096))?;
        let id: ItemId = parse(key.clone())?;
        if row.get_ref(2)?.as_str()? != "today" {
            db.execute(
                "INSERT OR IGNORE INTO apps VALUES(?1,?2,?3,?4)",
                params![
                    key,
                    if title.is_empty() { &url } else { &title },
                    url,
                    row.get::<_, i32>(3)?
                ],
            )?;
            continue;
        }
        let space: SpaceId = parse(row.get(1)?)?;
        let kind = CardKind::Page(id);
        db.execute(
            "INSERT OR IGNORE INTO pages(id,url,title,zoom) VALUES(?1,?2,?3,?4)",
            params![key, url, title, row.get::<_, f64>(6)?],
        )?;
        if contains(db, "SELECT 1 FROM cards WHERE kind=?1", json(&kind)?)? {
            continue;
        }
        let w = match homes.get(&space) {
            Some(id) => *id,
            None => {
                let w = WorkspaceId::generate();
                let desk = zephium_core::work::environment::WorkEnvironmentSnapshot::create(
                    w,
                    profile,
                    space,
                    "Imported".into(),
                )
                .map_err(|_| DbError::InvalidQuery)?;
                db.execute("INSERT INTO work_environments(id,space_id,revision,view_revision,body,view) VALUES(?1,?2,1,1,?3,?4)",params![w.to_string(),space.to_string(),json(&desk)?,json(&desk.view)?])?;
                homes.insert(space, w);
                w
            }
        };
        let mut c = seed(kind, title, index);
        if let Some(parent) = row.get::<_, Option<String>>(7)? {
            c.group = parse(parent)?;
        }
        canvas::group(
            db,
            w,
            c.group,
            row.get::<_, Option<String>>(8)?
                .as_ref()
                .unwrap_or(&c.title),
        )?;
        canvas::insert(db, w, &c)?;
        index += 1;
    }
    Ok(())
}

fn import_session(db: &Connection, profile: ProfileId, state: &SessionState) -> Result<()> {
    let spaces: HashSet<_> = state
        .spaces
        .iter()
        .filter(|s| s.profile == profile)
        .map(|s| s.id)
        .collect();
    let mut folders = HashMap::new();
    let mut homes = HashMap::new();
    for (index, item) in state.items.iter().enumerate() {
        let space = match item.placement {
            Placement::Space { space, .. } | Placement::Favorites { space }
                if spaces.contains(&space) =>
            {
                space
            }
            _ => continue,
        };
        if let PersistedKind::Folder { name } = &item.kind {
            folders.insert(item.id, name);
            continue;
        }
        let PersistedKind::Tab {
            url, title, zoom, ..
        } = &item.kind
        else {
            continue;
        };
        let key = item.id.to_string();
        if matches!(
            item.placement,
            Placement::Favorites { .. }
                | Placement::Space {
                    section: zephium_core::item::SpaceSection::Pinned,
                    ..
                }
        ) {
            db.execute(
                "INSERT INTO apps VALUES(?1,?2,?3,?4) ON CONFLICT(id) DO NOTHING",
                params![key, if title.is_empty() { url } else { title }, url, index],
            )?;
            if !contains(
                db,
                "SELECT 1 FROM cards WHERE kind=?1",
                json(&CardKind::Page(item.id))?,
            )? {
                continue;
            }
        }
        db.execute("INSERT INTO pages(id,url,title,zoom) VALUES(?1,?2,?3,?4) ON CONFLICT(id) DO UPDATE SET url=excluded.url,title=excluded.title,zoom=excluded.zoom",params![key,url,title,zoom])?;
        let kind = CardKind::Page(item.id);
        if db.execute(
            "UPDATE cards SET title=?2 WHERE kind=?1",
            params![json(&kind)?, title],
        )? > 0
        {
            continue;
        }
        let w = match homes.get(&space) {
            Some(id) => *id,
            None => {
                // This is still schema 56. Removal and ordering columns are
                // added only after the verified copy has been published.
                let w = WorkspaceId::generate();
                db.execute("INSERT INTO workspaces(id,space_id,name,created_ms) VALUES(?1,?2,'Imported',0)",params![w.to_string(),space.to_string()])?;
                homes.insert(space, w);
                w
            }
        };
        let mut c = seed(kind, title.clone(), index);
        c.open = state.active_item == Some(item.id);
        let mut name = title;
        if let Some(parent) = item.parent
            && let Some(folder) = folders.get(&parent)
        {
            c.group = parse(parent.to_string())?;
            name = folder;
        }
        canvas::group(db, w, c.group, name)?;
        canvas::insert(db, w, &c)?;
    }
    Ok(())
}

// Older profiles can contain notes saved before Markdown files, outside any desk.
// Reference those resources in place, keeping their rich documents and identities.
fn import_loose_notes(db: &Connection) -> Result<()> {
    let mut notes = db.prepare(
        "SELECT id,title FROM user_resources
        WHERE kind='note' AND trashed=0 AND id NOT IN
        (SELECT kind ->> '$.Note' FROM cards WHERE kind ->> '$.Note' IS NOT NULL)
        ORDER BY pinned DESC, updated_at DESC,id",
    )?;
    let mut workspace = None;
    let mut rows = notes.query([])?;
    let mut index = 0;
    while let Some(row) = rows.next()? {
        let id: ResourceId = parse(row.get(0)?)?;
        let title: String = row.get(1)?;
        require(text(&title, 4096))?;
        let w = match workspace {
            Some(w) => w,
            None => {
                let space = match db
                    .query_row(
                        "SELECT id FROM spaces ORDER BY position,id LIMIT 1",
                        [],
                        |row| row.get::<_, String>(0),
                    )
                    .optional()?
                {
                    Some(space) => space,
                    None => {
                        let key = SpaceId::generate().to_string();
                        db.execute(
                            "INSERT INTO spaces(id,name,position) VALUES(?1,'Personal',0)",
                            [&key],
                        )?;
                        key
                    }
                };
                let w = WorkspaceId::generate();
                db.execute("INSERT INTO workspaces(id,space_id,name,created_ms) VALUES(?1,?2,'Saved notes',0)",params![w.to_string(),space])?;
                workspace = Some(w);
                w
            }
        };
        let card = seed(CardKind::Note(id), title, index);
        canvas::group(db, w, card.group, &card.title)?;
        canvas::insert(db, w, &card)?;
        index += 1;
    }
    Ok(())
}

impl ProductStore {
    /// Finish the private conversion after the time and undo tables exist.
    /// 1.0 recorded focus globally. Keep it once with the selected profile.
    pub fn carry_activity(
        &mut self,
        copy: &Path,
        state: &SessionState,
    ) -> std::result::Result<usize, Error> {
        let stage = copy.parent().ok_or(Error::Invalid)?;
        if copy.file_name() != Some("copy".as_ref())
            || stage.file_name() != Some(".carry-stage".as_ref())
            || self
                .db
                .path()
                .and_then(|path| Path::new(path).canonicalize().ok())
                != Some(
                    stage
                        .join("ready/product")
                        .join(format!("product-{}.sqlite", self.profile)),
                )
        {
            return Err(Error::Invalid);
        }
        let profile = self.profile;
        let selected = state
            .spaces
            .iter()
            .find(|space| Some(space.id) == state.active_space)
            .map(|space| space.profile)
            .or_else(|| state.profiles.first().map(|p| p.id));
        let mut rounds = 0;
        if selected == Some(profile) {
            let path = copy.join("meta.sqlite");
            self.db
                .execute(
                    "ATTACH DATABASE ? AS legacy",
                    [path.to_str().ok_or(Error::Invalid)?],
                )
                .map_err(error)?;
            self.db
                .execute_batch(
                    "INSERT INTO focus_sessions SELECT *,NULL,NULL FROM legacy.focus_sessions;
                DETACH DATABASE legacy;",
                )
                .map_err(error)?;
            rounds = self
                .db
                .query_row(
                    "SELECT coalesce(sum(rounds),0) FROM focus_sessions",
                    [],
                    |row| row.get(0),
                )
                .map_err(error)?;
        }
        self.carry_closed(state).map_err(error)?;
        Ok(rounds)
    }

    fn carry_closed(&mut self, state: &SessionState) -> Result<()> {
        let tx = self.db.transaction()?;
        // Staging file references is not an edit by the person. Undo must
        // never make imported notes vanish on the first keystroke.
        tx.execute_batch("DELETE FROM opened_cards; DELETE FROM canvas_undo;")?;
        let mut rev = revision(&tx, self.profile)?;
        for (index, page) in state
            .recently_closed
            .iter()
            .filter(|p| p.profile == self.profile)
            .enumerate()
        {
            let space = page.space.to_string();
            let existing = tx
                .query_row(
                    "SELECT id FROM live_workspaces WHERE space_id=?1 AND name='Imported'
                 ORDER BY created_ms,id LIMIT 1",
                    [&space],
                    |r| parse(r.get(0)?),
                )
                .optional()?;
            let workspace = match existing {
                Some(id) => id,
                None => {
                    let id = WorkspaceId::generate();
                    tx.execute(
                        "INSERT INTO workspaces(id,space_id,name,created_ms) VALUES(?1,?2,'Imported',0)",
                        params![id.to_string(),space]
                    )?;
                    id
                }
            };
            let id = ItemId::generate();
            tx.execute(
                "INSERT INTO pages(id,url,title,zoom) VALUES(?,?,?,?)",
                params![id.to_string(), page.url, page.title, page.zoom],
            )?;
            let mut card = seed(
                CardKind::Page(id),
                page.title.clone(),
                state.items.len() + index,
            );
            rev += 1;
            card.changed = rev;
            canvas::group(&tx, workspace, card.group, &card.title)?;
            canvas::insert(&tx, workspace, &card)?;
            tx.execute(
                "UPDATE placements SET removed=1,kept=1 WHERE card=?",
                [card.id.to_string()],
            )?;
            tx.execute(
                "INSERT INTO canvas_undo(workspace,revision,step,at) VALUES(?,?,?,?)",
                params![
                    workspace.to_string(),
                    rev,
                    json(&window::Step::Removed(vec![card.id]))?,
                    page.closed_at_ms.unwrap_or_default() / 1000
                ],
            )?;
        }
        tx.execute("UPDATE product SET revision=?", [rev])?;
        tx.commit()
    }
}
