use rusqlite::{params, Connection, OptionalExtension, Result};
use zephium_agents::{Item, ItemBody, ItemStatus, Launch, Level, State, StopReason};
use zephium_ipc::agent_session::{AgentAcpV1, AgentAttentionReasonV1, AgentPairV1};

pub(crate) const STARTUP_DRAFT: crate::migrations::Migration = crate::migrations::Migration {
    version: 48,
    up: |tx| {
        tx.execute_batch("ALTER TABLE agent_sessions ADD COLUMN startup_draft BLOB CHECK(length(startup_draft)<=2097152)")
    },
};

mod desks;
pub struct Database<'a>(&'a mut Connection, zephium_core::ids::ProfileId);
impl super::Hub {
    pub(crate) fn session_database(
        &mut self,
        profile: zephium_core::ids::ProfileId,
    ) -> Result<Database<'_>> {
        if !self.knows(profile) {
            return Err(rusqlite::Error::InvalidQuery);
        }
        self.profile_conn(profile)
            .map(|conn| Database(conn, profile))
    }
}

#[derive(Clone)]
pub struct Record {
    pub created_at: String,
    pub request: String,
    pub tail: Vec<zephium_ipc::agent_session::AgentTailEntryV1>,
    pub id: String,
    pub space: String,
    pub desk_area: Option<String>,
    pub home_desk: Option<String>,
    pub parent_native: Option<String>,
    pub home_task: Option<String>,
    pub provider: String,
    pub acp_agent: Option<String>,
    pub program: String,
    pub version: Option<String>,
    pub native: Option<String>,
    pub origin: String,
    pub origin_native: Option<String>,
    pub folder: String,
    pub title: String,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub mode: String,
    pub state: State,
    pub browser_access: bool,
    pub pair: Option<String>,
    pub pair_role: Option<String>,
    pub updated_at: String,
    pub last_turn_at: Option<String>,
    pub last_text: String,
    pub attention: Option<AgentAttentionReasonV1>,
}

fn encode<T: serde::Serialize>(value: &T) -> Result<String> {
    serde_json::to_string(value).map_err(|_| rusqlite::Error::InvalidQuery)
}

fn decode<T: serde::de::DeserializeOwned>(s: &str) -> Result<T> {
    serde_json::from_str(s).map_err(|_| rusqlite::Error::InvalidQuery)
}

pub(super) fn reconcile(conn: &mut Connection) -> Result<()> {
    let tx = conn.transaction()?;
    tx.execute(
        "UPDATE agent_sessions SET state=?1, attention=NULL, browser_access=0,
            updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now')
         WHERE json_extract(state,'$.kind') NOT IN ('stopped','failed')",
        [encode(&State::Stopped(StopReason::AppClosed))?],
    )?;
    tx.execute(
        "UPDATE agent_sessions SET browser_access=0 WHERE browser_access<>0",
        [],
    )?;
    tx.execute(
        "DELETE FROM agent_session_items WHERE session IN (
            SELECT id FROM agent_sessions WHERE json_extract(state,'$.kind')='stopped'
            AND julianday(updated_at)<julianday('now','-30 days'))",
        [],
    )?;
    tx.execute(
        "UPDATE agent_sessions SET attention=?1 WHERE id IN (
            SELECT CASE state WHEN 'returning' THEN source ELSE target END FROM agent_links
            WHERE state IN ('passing','reviewing','returning'))",
        [encode(&AgentAttentionReasonV1::Asked)?],
    )?;
    tx.execute("UPDATE agent_links SET state='needs_you' WHERE state IN ('passing','reviewing','returning')",[])?;
    tx.commit()
}

#[derive(Clone)]
pub struct FinishedItem {
    seq: u64,
    id: String,
    status: &'static str,
    body: std::sync::Arc<[u8]>,
}
impl FinishedItem {
    pub fn new(mut item: Item) -> Result<Self> {
        let status = match item.status {
            ItemStatus::Running => return Err(rusqlite::Error::InvalidQuery),
            ItemStatus::Done => "done",
            ItemStatus::Failed => "failed",
            ItemStatus::Declined => "declined",
            ItemStatus::Interrupted => "interrupted",
        };
        let body = bounded_item(&mut item)?.into();
        Ok(Self {
            seq: item.seq,
            id: item.id.0,
            status,
            body,
        })
    }
}

impl Database<'_> {
    pub fn recent_folders(&self, space: &str, task: Option<&str>) -> Result<Vec<String>> {
        let mut query = self.0.prepare(
            "SELECT folder FROM agent_sessions GROUP BY folder
             ORDER BY MAX(CASE WHEN space=?1 AND task=?2
                               THEN julianday(coalesce(last_turn_at,created_at)) END) DESC,
                      MAX(julianday(coalesce(last_turn_at,created_at))) DESC, MAX(id) DESC
             LIMIT 512",
        )?;
        let folders = query.query_map(params![space, task], |row| row.get(0))?;
        folders.collect()
    }

    pub fn working_view(&self, session: &str) -> Result<Option<(String, Option<String>)>> {
        self.0
            .prepare_cached("SELECT space,task FROM agent_sessions WHERE id=?1")?
            .query_row([session], |row| Ok((row.get(0)?, row.get(1)?)))
            .optional()
    }

    pub fn list(&self, space: &str) -> Result<Vec<Record>> {
        let mut statement = self.0.prepare(
            "SELECT id,space,task,provider,acp_agent,program,version,native_id,origin,origin_native,
                    folder,title,model,effort,mode,state,browser_access,pair,pair_role,updated_at,
                    last_turn_at,last_text,attention,created_at,request,tail,home_task,home_desk,parent_native
             FROM agent_sessions WHERE space=?1 ORDER BY updated_at DESC,id LIMIT 512")?;
        let rows = statement.query_map([space], |r| {
            Ok(Record {
                created_at: r.get(23)?,
                request: r.get(24)?,
                tail: decode(&r.get::<_, String>(25)?)?,
                id: r.get(0)?,
                space: r.get(1)?,
                desk_area: r.get(2)?,
                home_task: r.get(26)?,
                home_desk: r.get(27)?,
                parent_native: r.get(28)?,
                provider: r.get(3)?,
                acp_agent: r.get(4)?,
                program: r.get(5)?,
                version: r.get(6)?,
                native: r.get(7)?,
                origin: r.get(8)?,
                origin_native: r.get(9)?,
                folder: r.get(10)?,
                title: r.get(11)?,
                model: r.get(12)?,
                effort: r.get(13)?,
                mode: r.get(14)?,
                state: decode(&r.get::<_, String>(15)?)?,
                browser_access: r.get(16)?,
                pair: r.get(17)?,
                pair_role: r.get(18)?,
                updated_at: r.get(19)?,
                last_turn_at: r.get(20)?,
                last_text: r.get(21)?,
                attention: r
                    .get::<_, Option<String>>(22)?
                    .as_deref()
                    .map(decode)
                    .transpose()?,
            })
        })?;
        rows.collect()
    }

    pub fn startup_draft(&self, space: &str, session: &str) -> Result<Option<Launch>> {
        let bytes: Option<Vec<u8>> = self.0.query_row(
            "SELECT startup_draft FROM agent_sessions WHERE space=?1 AND id=?2",
            params![space, session],
            |r| r.get(0),
        )?;
        bytes
            .map(|data| serde_json::from_slice(&data).map_err(|_| rusqlite::Error::InvalidQuery))
            .transpose()
    }

    pub fn insert(&mut self, row: &Record) -> Result<bool> {
        self.insert_start(row, None)
    }

    pub fn admits_pickup(
        &self,
        row: &Record,
        revision: &str,
        rules: u64,
        claim: Option<zephium_core::ids::ResourceId>,
    ) -> Result<bool> {
        self.0.query_row("SELECT EXISTS(SELECT 1 FROM user_resources WHERE id=?1 AND revision=?2 AND status='ready' AND task_owner IN ('agent','both') AND trashed=0 AND task_area=?3 AND stop_request IS NULL AND (?4 IS NULL OR pickup_claim=?4) AND coalesce((SELECT revision FROM areas WHERE space=?3),0)=?5)",params![row.home_task,revision,row.space,claim.map(|c|c.to_string()),rules],|r|r.get(0))
    }
    pub fn insert_start(&mut self, row: &Record, draft: Option<&Launch>) -> Result<bool> {
        self.insert_placed(row, draft, None)
    }
    /// Inserts a start and, with `place`, puts its card on its home desk in the same commit.
    pub fn insert_placed(
        &mut self,
        row: &Record,
        draft: Option<&Launch>,
        place: Option<Option<zephium_core::work::desk::DeskPoint>>,
    ) -> Result<bool> {
        if row
            .desk_area
            .as_deref()
            .is_some_and(|id| zephium_core::work::WorkAreaId::parse(id).is_none())
            || (row.desk_area.is_none() && row.home_task.is_none())
        {
            return Ok(false);
        }
        let draft = draft
            .map(serde_json::to_vec)
            .transpose()
            .map_err(|_| rusqlite::Error::InvalidQuery)?;
        let tx = self.0.transaction()?;
        if let Some(id) = &row.home_desk
            && !desks::active(&tx, self.1, &row.space, id)?
        {
            return Ok(false);
        }
        if let Some(task) = &row.home_task
            && !tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM user_resources WHERE kind='task' AND id=?1
                    AND task_area=?2 AND trashed=0 AND stop_request IS NULL)",
                params![task, row.space],
                |r| r.get(0),
            )?
        {
            return Ok(false);
        }
        if tx.query_row("SELECT count(*) FROM agent_sessions", [], |r| {
            r.get::<_, usize>(0)
        })? >= 512
        {
            let removed = tx.execute(
                "DELETE FROM agent_sessions WHERE id=(
                    SELECT id FROM agent_sessions WHERE home_desk IS NULL AND json_extract(state,'$.kind') IN ('stopped','failed')
                    ORDER BY updated_at,id LIMIT 1)",
                [],
            )?;
            if removed == 0 {
                return Ok(false);
            }
        }
        tx.execute(
            "INSERT INTO agent_sessions(id,space,task,provider,acp_agent,program,version,native_id,
                origin,origin_native,folder,title,model,effort,mode,state,browser_access,pair,pair_role,
                created_at,updated_at,request,startup_draft,home_task,home_desk)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,?21,?22,?23,?24,?25)",
            params![
                row.id, row.space, row.desk_area, row.provider, row.acp_agent, row.program, row.version,
                row.native, row.origin, row.origin_native, row.folder, row.title, row.model,
                row.effort, row.mode, encode(&row.state)?, row.browser_access, row.pair,
                row.pair_role, row.created_at, row.updated_at, row.request, draft,row.home_task,row.home_desk,
            ],
        )?;
        if let (Some(near), Some(desk)) = (place, row.home_desk.as_deref()) {
            let desk = zephium_core::work::WorkEnvironmentId::parse(desk)
                .ok_or(rusqlite::Error::InvalidQuery)?;
            match super::work_document::desk_store::place_new_session(
                &tx, self.1, desk, &row.id, near,
            ) {
                Ok(_) | Err(zephium_core::work::WorkError::Capacity) => {}
                Err(_) => return Err(rusqlite::Error::InvalidQuery),
            }
        }
        tx.commit()?;
        Ok(true)
    }

    pub fn update(&self, row: &Record) -> Result<()> {
        let failure = if let State::Failed(f) = &row.state {
            Some(encode(f)?)
        } else {
            None
        };
        let changed = self.0.execute(
            "UPDATE agent_sessions SET program=?2,version=?3,native_id=?4,title=?5,model=?6,
                effort=?7,mode=?8,state=?9,failure=?10,browser_access=?11,updated_at=?12,
                last_turn_at=?13,pair=?14,pair_role=?15,last_text=?16,attention=?17,tail=?18,folder=?19,parent_native=?20,
                startup_draft=CASE WHEN ?4 IS NULL THEN startup_draft END WHERE id=?1",
            params![
                row.id,
                row.program,
                row.version,
                row.native,
                row.title,
                row.model,
                row.effort,
                row.mode,
                encode(&row.state)?,
                failure,
                row.browser_access,
                row.updated_at,
                row.last_turn_at,
                row.pair,
                row.pair_role,
                row.last_text,
                row.attention.as_ref().map(encode).transpose()?,
                encode(&row.tail)?,
                row.folder,
                row.parent_native,
            ],
        )?;
        if changed != 1 {
            return Err(rusqlite::Error::QueryReturnedNoRows);
        }
        Ok(())
    }

    pub fn trust(&self, folder: &str) -> Result<()> {
        self.0.execute("INSERT OR IGNORE INTO agent_folder_trust VALUES(?1,strftime('%Y-%m-%dT%H:%M:%fZ','now'))",[folder])?;
        Ok(())
    }
    pub fn trusted(&self, folder: &str) -> Result<bool> {
        self.0.query_row(
            "SELECT EXISTS(SELECT 1 FROM agent_folder_trust WHERE folder=?1)",
            [folder],
            |r| r.get(0),
        )
    }
    pub fn write_items(&mut self, session: &str, items: Vec<Item>) -> Result<()> {
        if items.len() > 32 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        let rows = items
            .into_iter()
            .map(FinishedItem::new)
            .collect::<Result<Vec<_>>>()?;
        self.write_finished(session, &rows)
    }

    pub fn write_finished(&mut self, session: &str, rows: &[FinishedItem]) -> Result<()> {
        if rows.len() > 32 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        let tx = self.0.transaction()?;
        for row in rows {
            tx.execute("INSERT INTO agent_session_items VALUES(?1,?2,?3,?4,?5)
                ON CONFLICT(session,seq) DO UPDATE SET body=excluded.body,status=excluded.status
                WHERE item_id=excluded.item_id AND json_extract(CAST(excluded.body AS TEXT),'$.rev')>=json_extract(CAST(body AS TEXT),'$.rev')",
                params![session,row.seq,row.id,row.status,&*row.body])?;
        }
        tx.execute(
            "DELETE FROM agent_session_items WHERE session=?1 AND seq<=(
                SELECT max(seq) FROM (
                    SELECT seq,row_number() OVER recent AS n,sum(length(body)) OVER recent AS bytes
                    FROM agent_session_items WHERE session=?1 WINDOW recent AS (ORDER BY seq DESC)
                ) WHERE n>500 OR bytes>4194304)",
            [session],
        )?;
        tx.commit()
    }
    pub fn items(&self, session: &str, before: Option<u64>, limit: usize) -> Result<Vec<Item>> {
        if limit > 100 {
            return Err(rusqlite::Error::InvalidQuery);
        }
        let mut query = self.0.prepare(
            "SELECT body FROM agent_session_items WHERE session=?1 AND (?2 IS NULL OR seq<?2)
             ORDER BY seq DESC LIMIT ?3",
        )?;
        let mut rows = query
            .query_map(params![session, before, limit], |r| {
                serde_json::from_slice(&r.get::<_, Vec<u8>>(0)?)
                    .map_err(|_| rusqlite::Error::InvalidQuery)
            })?
            .collect::<Result<Vec<_>>>()?;
        rows.reverse();
        Ok(rows)
    }
    pub fn pairs(&self) -> Result<Vec<AgentPairV1>> {
        let mut query = self.0.prepare(
            "SELECT id,name,builder,reviewer,prompt,max_rounds FROM agent_pairs ORDER BY name,id",
        )?;
        let rows = query.query_map([], |r| {
            Ok(AgentPairV1 {
                id: r.get(0)?,
                name: r.get(1)?,
                builder: decode(&r.get::<_, String>(2)?)?,
                reviewer: decode(&r.get::<_, String>(3)?)?,
                prompt: r.get(4)?,
                max_rounds: r.get(5)?,
            })
        })?;
        rows.collect()
    }
    pub fn save_pair(&self, p: &AgentPairV1) -> Result<()> {
        self.0.execute("INSERT INTO agent_pairs VALUES(?1,?2,?3,?4,?5,?6) ON CONFLICT(id) DO UPDATE SET name=excluded.name,builder=excluded.builder,reviewer=excluded.reviewer,prompt=excluded.prompt,max_rounds=excluded.max_rounds", params![p.id,p.name,encode(&p.builder)?,encode(&p.reviewer)?,p.prompt,p.max_rounds])?;
        Ok(())
    }
    pub fn acp(&self, id: &str) -> Result<Option<AgentAcpV1>> {
        self.0
            .query_row(
                "SELECT name,program,args FROM agent_acp_agents WHERE id=?1",
                [id],
                |r| {
                    Ok(AgentAcpV1 {
                        id: id.into(),
                        name: r.get(0)?,
                        program: r.get(1)?,
                        args: decode(&r.get::<_, String>(2)?)?,
                    })
                },
            )
            .optional()
    }
    pub fn acp_labels(&self) -> Result<Vec<(String, String)>> {
        let mut query = self
            .0
            .prepare("SELECT id,name FROM agent_acp_agents ORDER BY name,id LIMIT 64")?;
        let rows = query.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        rows.collect()
    }
    pub fn save_acp(&self, a: &AgentAcpV1) -> Result<()> {
        if self.acp(&a.id)?.is_none()
            && self
                .0
                .query_row("SELECT count(*) FROM agent_acp_agents", [], |r| {
                    r.get::<_, usize>(0)
                })?
                >= 64
        {
            return Err(rusqlite::Error::InvalidQuery);
        }
        self.0.execute("INSERT INTO agent_acp_agents VALUES(?1,?2,?3,?4) ON CONFLICT(id) DO UPDATE SET name=excluded.name,program=excluded.program,args=excluded.args",params![a.id,a.name,a.program,encode(&a.args)?])?;
        Ok(())
    }
    pub fn remove_acp(&self, id: &str) -> Result<bool> {
        Ok(self
            .0
            .execute("DELETE FROM agent_acp_agents WHERE id=?1", [id])?
            == 1)
    }
}

fn bounded_item(item: &mut Item) -> Result<Vec<u8>> {
    let mut bytes = encode(item)?.into_bytes();
    while bytes.len() > 65536 {
        let tail = matches!(item.body, ItemBody::Command { .. });
        let text = match &mut item.body {
            ItemBody::Agent { markdown } => Some(markdown),
            ItemBody::Reasoning { summary } => Some(summary),
            ItemBody::Command { output_tail, .. } => Some(output_tail),
            ItemBody::User { text, .. } | ItemBody::Notice { text, .. } => Some(text),
            ItemBody::FileChange { files } => files
                .iter_mut()
                .max_by_key(|f| f.diff.len())
                .map(|f| &mut f.diff),
            _ => None,
        };
        if let Some(text) = text.filter(|s| s.len() > 16) {
            let keep = text.len().saturating_sub((bytes.len() - 65536).max(16));
            if tail {
                let at = text.ceil_char_boundary(text.len() - keep);
                text.replace_range(..at, "…(trimmed)");
            } else {
                text.truncate(text.floor_char_boundary(keep));
                text.push_str("…(trimmed)");
            }
        } else {
            if matches!(&item.body,ItemBody::Notice{text,..} if text=="…(trimmed)") {
                return Err(rusqlite::Error::InvalidQuery);
            }
            item.body = ItemBody::Notice {
                level: Level::Info,
                text: "…(trimmed)".into(),
            };
        }
        bytes = encode(item)?.into_bytes();
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use zephium_agents::{ItemId, Phase, TurnId};
    pub(super) fn row(i: u128) -> Record {
        let id = ulid::Ulid::from(i).to_string();
        let stamp = "2026-11-29T12:00:00Z".to_owned();
        Record {
            id: id.clone(),
            space: id.clone(),
            desk_area: Some(id),
            home_desk: None,
            parent_native: None,
            home_task: None,
            provider: "codex".into(),
            acp_agent: None,
            program: "fixture".into(),
            version: None,
            native: None,
            origin: "new".into(),
            origin_native: None,
            folder: "fixture".into(),
            title: "session".into(),
            model: None,
            effort: None,
            mode: "ask".into(),
            state: State::Starting(Phase::Launching),
            browser_access: true,
            pair: None,
            pair_role: None,
            created_at: stamp.clone(),
            request: "original".into(),
            tail: vec![],
            updated_at: stamp,
            last_turn_at: None,
            last_text: String::new(),
            attention: None,
        }
    }
    pub(super) fn conn() -> Connection {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("PRAGMA foreign_keys=ON").unwrap();
        crate::migrations::apply(&mut conn, &crate::migrations::PROFILE[..45]).unwrap();
        crate::migrations::apply(&mut conn, crate::migrations::PROFILE).unwrap();
        conn
    }
    fn item(seq: u64, text: String) -> Item {
        Item {
            id: ItemId(seq.to_string()),
            turn: TurnId("turn".into()),
            seq,
            rev: 1,
            status: ItemStatus::Done,
            body: ItemBody::Agent { markdown: text },
            parent: None,
        }
    }
    #[test]
    fn retry_draft_survives_reconciliation_and_clears_when_a_native_session_is_known() {
        let mut conn = conn();
        let mut db = Database(&mut conn, 1.into());
        let mut session = row(1);
        let draft = Launch::New {
            prompt: Some(zephium_agents::TurnInput {
                text: "long request".repeat(500),
                ..Default::default()
            }),
        };
        assert!(db.insert_start(&session, Some(&draft)).unwrap());
        reconcile(db.0).unwrap();
        assert!(
            matches!(db.startup_draft(&session.space, &session.id).unwrap(), Some(Launch::New{prompt:Some(input)}) if input.text.len()==6000)
        );
        assert!(db.startup_draft("other", &session.id).is_err());
        db.0.execute("UPDATE agent_sessions SET startup_draft=x'00'", [])
            .unwrap();
        assert!(db.startup_draft(&session.space, &session.id).is_err());
        session.native = Some("native".into());
        db.update(&session).unwrap();
        assert!(db
            .startup_draft(&session.space, &session.id)
            .unwrap()
            .is_none());
    }

    #[test]
    fn migration_reconciles_active_rows_and_bounds_profile_capacity() {
        let mut conn = conn();
        let mut db = Database(&mut conn, 1.into());
        for i in 1..=512 {
            assert!(db.insert(&row(i)).unwrap())
        }
        assert!(!db.insert(&row(513)).unwrap());
        reconcile(db.0).unwrap();
        assert!(db
            .list(&row(1).space)
            .unwrap()
            .iter()
            .all(|r| r.state == State::Stopped(StopReason::AppClosed) && !r.browser_access));
        assert!(db.insert(&row(513)).unwrap());
        assert_eq!(
            db.0.query_row("SELECT count(*) FROM agent_sessions", [], |r| r
                .get::<_, usize>(0))
                .unwrap(),
            512
        );
    }
    #[test]
    fn recovery_prunes_old_stopped_items_and_preserves_recent_and_live_history() {
        let mut conn = conn();
        let mut db = Database(&mut conn, 1.into());
        let mut old = row(1);
        old.state = State::Stopped(StopReason::Person);
        old.updated_at = "2000-01-01T00:00:00Z".into();
        let recent = row(2);
        for session in [&old, &recent] {
            db.insert(session).unwrap();
            db.write_items(&session.id, vec![item(1, "saved".into())])
                .unwrap();
        }
        reconcile(db.0).unwrap();
        assert!(db.items(&old.id, None, 5).unwrap().is_empty());
        assert_eq!(db.items(&recent.id, None, 5).unwrap().len(), 1);
        assert!(matches!(
            db.list(&recent.space).unwrap()[0].state,
            State::Stopped(StopReason::AppClosed)
        ));
    }
    #[test]
    fn native_identity_uniqueness_includes_providers_without_an_acp_id() {
        let mut conn = conn();
        let mut db = Database(&mut conn, 1.into());
        let mut first = row(1);
        first.native = Some("native-session".into());
        db.insert(&first).unwrap();
        let mut second = row(2);
        second.native = first.native.clone();
        assert!(db.insert(&second).is_err());
        second.provider = "claude".into();
        assert!(db.insert(&second).unwrap());
    }
    #[test]
    fn transaction_retains_newest_items_and_bounds_encoded_bytes() {
        let mut conn = conn();
        let mut db = Database(&mut conn, 1.into());
        let r = row(1);
        db.insert(&r).unwrap();
        for start in (0..512).step_by(32) {
            db.write_items(
                &r.id,
                (start..start + 32).map(|i| item(i, "a".into())).collect(),
            )
            .unwrap()
        }
        let first: usize =
            db.0.query_row("SELECT min(seq) FROM agent_session_items", [], |r| r.get(0))
                .unwrap();
        assert_eq!(first, 12);
        let mut invalid = item(513, "running".into());
        invalid.status = ItemStatus::Running;
        assert!(db
            .write_items(&r.id, vec![item(512, "done".into()), invalid])
            .is_err());
        assert_eq!(db.items(&r.id, None, 1).unwrap()[0].seq, 511);
        for start in (512..608).step_by(32) {
            db.write_items(
                &r.id,
                (start..start + 32)
                    .map(|i| item(i, "🦀".repeat(21000)))
                    .collect(),
            )
            .unwrap();
        }
        let (rows, bytes, max): (usize, usize, usize) =
            db.0.query_row(
                "SELECT count(*),sum(length(body)),max(length(body)) FROM agent_session_items",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        println!("retained rows={rows} body_bytes={bytes} largest_item={max}");
        assert!(bytes <= 4194304 && max <= 65536);
        assert!((64..100).contains(&rows));
        let got = db.items(&r.id, Some(607), 2).unwrap();
        assert_eq!([got[0].seq, got[1].seq], [605, 606]);
        assert!(
            matches!(&got[1].body,ItemBody::Agent{markdown} if markdown.ends_with("…(trimmed)"))
        );
        assert!(db.items(&r.id, None, 101).is_err());
    }
}

#[cfg(test)]
mod link_tests {
    use super::tests::{conn, row};
    use super::*;
    use zephium_core::{
        ids::{ProfileId, SpaceId},
        work::{environment::WorkEnvironmentSnapshot, WorkEnvironmentId},
    };
    use zephium_ipc::agent_session::{AgentLinkStateV1 as Phase, AgentRefusalV1 as R};

    fn id(n: u128) -> String {
        WorkEnvironmentId::from(n).to_string()
    }

    fn desk(conn: &Connection, n: u128, space: u128) {
        let d = WorkEnvironmentSnapshot::create(
            n.into(),
            ProfileId::from(1),
            SpaceId::from(space),
            "Desk".into(),
        )
        .unwrap();
        conn.execute("INSERT INTO work_environments(id,space_id,revision,view_revision,body,view) VALUES(?1,?2,1,1,?3,?4)",params![id(n),id(space),encode(&d).unwrap(),encode(&d.view).unwrap()]).unwrap();
    }
    fn members(db: &mut Database<'_>, count: u128) {
        desk(db.0, 100, 1);
        for n in 1..=count {
            let mut r = row(n);
            r.space = id(1);
            r.home_desk = Some(id(100));
            assert!(db.insert(&r).unwrap());
        }
    }

    #[test]
    fn graph_refuses_nonmembers_duplicate_pairs_cycles_invalid_limits_and_the_seventeenth_edge() {
        let mut c = conn();
        let db = &mut Database(&mut c, 1.into());
        members(db, 19);
        desk(db.0, 101, 2);
        let edge = |db: &mut Database<'_>, from, to| {
            db.create_link(&id(1), &id(100), &id(from), &id(to))
                .unwrap()
        };
        assert_eq!(edge(db, 1, 1), Err(R::Invalid));
        assert_eq!(edge(db, 1, 20), Err(R::NotFound));
        assert_eq!(
            db.create_link(&id(2), &id(100), &id(1), &id(2)).unwrap(),
            Err(R::NotFound)
        );
        assert_eq!(
            db.create_link(&id(2), &id(101), &id(1), &id(2)).unwrap(),
            Err(R::NotFound)
        );
        let ab = edge(db, 1, 2).unwrap();
        for (x, y) in [(1, 2), (2, 1)] {
            assert_eq!(edge(db, x, y), Err(R::Invalid));
        }
        edge(db, 2, 3).unwrap();
        assert_eq!(edge(db, 3, 1), Err(R::Invalid));
        let ac = edge(db, 1, 3).unwrap();
        assert_eq!(
            db.edit_link(&id(1), &ac.id, Some((true, None))).unwrap(),
            Err(R::Invalid)
        );
        for limit in [0, 9] {
            assert_eq!(
                db.edit_link(&id(1), &ab.id, Some((true, Some(limit))))
                    .unwrap(),
                Err(R::Invalid)
            );
        }
        db.edit_link(&id(1), &ab.id, Some((true, Some(8))))
            .unwrap()
            .unwrap();
        assert_eq!(
            db.edit_link(&id(2), &ab.id, None).unwrap(),
            Err(R::NotFound)
        );
        for n in 4..=16 {
            edge(db, 1, n).unwrap();
        }
        assert_eq!(db.links(&id(1), &id(100)).unwrap().unwrap().len(), 16);
        assert_eq!(edge(db, 1, 17), Err(R::Full));
        db.edit_link(&id(1), &ab.id, None).unwrap().unwrap();
        edge(db, 1, 17).unwrap();
    }

    #[test]
    fn recovery_never_requeues_an_unsettled_handoff() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("profile.db");
        let mut c = Connection::open(&path).unwrap();
        crate::migrations::apply(&mut c, crate::migrations::PROFILE).unwrap();
        let db = &mut Database(&mut c, 1.into());
        members(db, 6);
        for (i, state) in [
            Phase::Passing,
            Phase::Reviewing,
            Phase::Returning,
            Phase::Passed,
            Phase::Idle,
        ]
        .into_iter()
        .enumerate()
        {
            let mut link = db
                .create_link(&id(1), &id(100), &id(1), &id(i as u128 + 2))
                .unwrap()
                .unwrap();
            link.state = state;
            assert!(db.advance_link(&id(1), &link, Phase::Idle).unwrap());
        }
        drop(c);
        for _ in 0..2 {
            let mut c = Connection::open(&path).unwrap();
            let db = Database(&mut c, 1.into());
            reconcile(db.0).unwrap();
            let links = db.links(&id(1), &id(100)).unwrap().unwrap();
            assert_eq!(
                links.iter().filter(|l| l.state == Phase::NeedsYou).count(),
                3
            );
            assert_eq!(links.iter().filter(|l| l.state == Phase::Idle).count(), 1);
            assert_eq!(links.iter().filter(|l| l.state == Phase::Passed).count(), 1);
        }
    }
}
