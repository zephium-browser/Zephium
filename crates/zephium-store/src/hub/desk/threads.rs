use super::*;
use zephium_core::work::threads::*;

pub(crate) fn migrate_threads(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch(include_str!("../../threads_v53.sql"))?;
    let mut statement = tx.prepare(
        "SELECT environment_id,id,text,asked_ms,1 FROM desk_searches WHERE kind!='address'
         UNION ALL SELECT c.environment_id,w.id,w.objective,w.created_unix_ms,0 FROM desk_agent_commands c JOIN works w ON w.id=c.work_id
         ORDER BY 1,4,2")?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let text = |index| row.get_ref(index).ok()?.as_str().ok();
        let (Some(desk), Some(id), Some(query)) = (text(0), text(1), text(2)) else {
            continue;
        };
        if WorkEnvironmentId::parse(desk).is_some() && valid_moment(id) {
            record(tx, desk, id, query, row.get(3)?, None, row.get(4)?)?;
        }
    }
    Ok(())
}

pub(super) fn record(
    tx: &Transaction<'_>,
    desk: &str,
    id: &str,
    query: &str,
    at: i64,
    source: Option<&str>,
    search: bool,
) -> rusqlite::Result<()> {
    let thread = if let Some(source) = source {
        Some(tx.query_row(
            "SELECT thread FROM desk_moments WHERE desk=?1 AND id=?2",
            params![desk, source],
            |r| r.get(0),
        )?)
    } else {
        let current = tx.query_row(
            "SELECT id,title FROM desk_threads WHERE desk=?1 ORDER BY updated DESC,id DESC LIMIT 1",
            [desk], |r| Ok((r.get::<_,String>(0)?, r.get_ref(1)?.as_str().unwrap_or_default().to_owned())),
        ).optional()?;
        if let Some((id, title)) = current {
            let mut statement = tx.prepare_cached(
                "WITH recent AS (
                    SELECT id,at,search,work FROM desk_moments WHERE thread=?1 ORDER BY at DESC,id DESC LIMIT 8
                 )
                 SELECT coalesce(s.text,w.objective) AS text,m.at AS at,m.id AS id FROM recent m
                 LEFT JOIN desk_searches s ON s.id=m.search LEFT JOIN works w ON w.id=m.work
                 UNION ALL SELECT p.title,p.opened_ms,p.id FROM desk_pages p
                 WHERE p.environment_id=?2 AND p.opened_ms<=?3 AND p.title!='' AND
                 (p.search_id IN (SELECT search FROM recent) OR substr(p.agent_origin,1,26) IN (SELECT work FROM recent))
                 ORDER BY at DESC,id DESC LIMIT 8",
            )?;
            let mut recent = Vec::with_capacity(9);
            let mut queries = statement.query(params![id, desk, at])?;
            while let Some(row) = queries.next()? {
                if let Ok(text) = row.get_ref(0)?.as_str() {
                    recent.push(text.to_owned());
                }
            }
            recent.push(title);
            follows_topic(query, &recent).then_some(id)
        } else {
            None
        }
    };
    let thread = match thread {
        Some(id) => {
            tx.execute(
                "UPDATE desk_threads SET updated=max(updated,?2) WHERE id=?1",
                params![id, at],
            )?;
            id
        }
        None => new_thread(tx, desk, query, at)?,
    };
    tx.execute(
        "INSERT INTO desk_moments(id,desk,thread,at,source,search,work) VALUES(?1,?2,?3,?4,?5,?6,?7)",
        params![id, desk, thread, at, source, search.then_some(id), (!search).then_some(id)],
    )?;
    Ok(())
}

fn new_thread(tx: &Transaction<'_>, desk: &str, query: &str, at: i64) -> rusqlite::Result<String> {
    let id = ThreadId::generate().to_string();
    tx.execute(
        "INSERT INTO desk_threads VALUES (?1,?2,?3,?4,?4)",
        params![id, desk, query, at],
    )?;
    Ok(id)
}

fn move_moment(
    tx: &Transaction<'_>,
    desk: &str,
    moment: &str,
    destination: Option<ThreadId>,
) -> Result<(), WorkError> {
    let (old, query, at): (String, String, i64) = tx
        .query_row(
            "SELECT m.thread,coalesce(s.text,w.objective),m.at FROM desk_moments m
         LEFT JOIN desk_searches s ON m.search=s.id LEFT JOIN works w ON w.id=m.work
         WHERE m.desk=?1 AND m.id=?2",
            params![desk, moment],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()
        .map_err(db)?
        .ok_or(WorkError::NotFound)?;
    let target = match destination {
        Some(id) => id.to_string(),
        None => new_thread(tx, desk, &query, at).map_err(db)?,
    };
    if old == target {
        return Ok(());
    }
    let changed = tx
        .execute(
            "UPDATE desk_moments SET thread=?3,source=NULL WHERE desk=?1 AND id=?2
         AND EXISTS(SELECT 1 FROM desk_threads WHERE id=?3 AND desk=?1)",
            params![desk, moment, target],
        )
        .map_err(db)?;
    if changed != 1 {
        return Err(WorkError::NotFound);
    }
    tx.execute(
        "UPDATE desk_moments SET source=NULL WHERE source=?1 AND thread!=?2",
        params![moment, target],
    )
    .map_err(db)?;
    tx.execute("DELETE FROM desk_threads WHERE id=?1 AND NOT EXISTS(SELECT 1 FROM desk_moments WHERE thread=?1)",[&old]).map_err(db)?;
    tx.execute("UPDATE desk_threads SET updated=(SELECT max(at) FROM desk_moments WHERE thread=desk_threads.id) WHERE id IN (?1,?2)",params![old,target]).map_err(db)?;
    Ok(())
}

fn contact_kind(kind: i64) -> rusqlite::Result<ContactKind> {
    match kind {
        0 => Ok(ContactKind::Engine),
        1 => Ok(ContactKind::CookielessRead),
        2 => Ok(ContactKind::EngineIcon),
        3 => Ok(ContactKind::FallbackIcon),
        _ => Err(rusqlite::Error::InvalidQuery),
    }
}

fn pages(conn: &Connection, desk: &str, moment: &str) -> Result<Vec<OpenedPageView>, WorkError> {
    let mut statement = conn.prepare_cached(
        "SELECT p.id,p.title,p.host,f.name,p.scroll,p.opened_ms,p.pinned,coalesce(f.captured,0)
         FROM desk_pages p LEFT JOIN page_frames f ON f.page=p.id
         WHERE p.environment_id=?1 AND ((p.search_id=?2 AND (p.row_slot IS NOT NULL OR p.parent_id IS NOT NULL))
           OR substr(p.agent_origin,1,26)=?2) ORDER BY p.opened_ms,p.id LIMIT 256"
    ).map_err(db)?;
    let pages = statement
        .query_map(params![desk, moment], |r| {
            Ok(OpenedPageView {
                id: DeskPageId::parse(&r.get::<_, String>(0)?)
                    .ok_or(rusqlite::Error::InvalidQuery)?,
                title: r.get(1)?,
                host: r.get(2)?,
                frame_ref: r.get(3)?,
                frame_revision: r.get(7)?,
                scroll: r.get(4)?,
                opened_at: r.get::<_, i64>(5)? as f64,
                pinned: r.get(6)?,
            })
        })
        .map_err(db)?
        .collect::<rusqlite::Result<_>>()
        .map_err(db)?;
    Ok(pages)
}

fn list(
    conn: &Connection,
    profile: ProfileId,
    desk: WorkEnvironmentId,
    after: Option<String>,
    limit: u16,
) -> Result<DeskThreads, WorkError> {
    if !valid_thread_page(after.as_deref(), limit) {
        return Err(WorkError::Invalid);
    }
    let key = desk.to_string();
    let mut statement = conn.prepare_cached(
        "SELECT t.id,t.title,t.created,t.updated,m.id,m.source,m.at,s.text,s.engine,w.objective,
                (SELECT count(DISTINCT host) FROM moment_contacts WHERE moment=m.id),
                CASE WHEN json_valid(s.body) AND json_type(s.body,'$.changes')='array' THEN s.id END,
                CASE WHEN json_valid(e.body) THEN json_extract(e.body,'$.artifacts[#-1].id') END,
                CASE WHEN json_valid(e.body) THEN coalesce(json_extract(e.body,'$.spec.nodes[0].capability.grant.lead.model'),
                    json_extract(e.body,'$.spec.nodes[0].capability.grant.model')) END
         FROM desk_moments m JOIN desk_threads t ON m.thread=t.id
         LEFT JOIN desk_searches s ON s.id=m.search LEFT JOIN works w ON w.id=m.work
         LEFT JOIN work_executions e ON e.work_id=m.work AND e.execution_id=(
             SELECT execution_id FROM work_executions WHERE work_id=m.work
             ORDER BY approved_unix_ms DESC,execution_id DESC LIMIT 1)
         WHERE m.desk=?1 AND (?2 IS NULL OR (m.at,m.id)<(SELECT at,id FROM desk_moments WHERE desk=?1 AND id=?2))
         ORDER BY m.at DESC,m.id DESC LIMIT ?3"
    ).map_err(db)?;
    let mut rows = statement
        .query(params![key, after, limit + 1])
        .map_err(db)?;
    let mut threads: Vec<ThreadView> = Vec::new();
    let mut last = None;
    let mut next = None;
    for i in 0..=limit {
        let Some(r) = rows.next().map_err(db)? else {
            break;
        };
        if i == limit {
            next = last;
            break;
        }
        let thread =
            ThreadId::parse(&r.get::<_, String>(0).map_err(db)?).ok_or(WorkError::Invalid)?;
        let index = match threads.iter().position(|t| t.id == thread) {
            Some(n) => n,
            None => {
                threads.push(ThreadView {
                    id: thread,
                    title: r.get(1).map_err(db)?,
                    created: r.get::<_, i64>(2).map_err(db)? as f64,
                    updated: r.get::<_, i64>(3).map_err(db)? as f64,
                    moments: Vec::new(),
                });
                threads.len() - 1
            }
        };
        let id: String = r.get(4).map_err(db)?;
        let text: Option<String> = r.get(7).map_err(db)?;
        let search = text.is_some();
        let engine: Option<String> = r.get(8).map_err(db)?;
        last = Some(id.clone());
        threads[index].moments.push(MomentView {
            source_moment: r.get(5).map_err(db)?,
            at: r.get::<_, i64>(6).map_err(db)? as f64,
            kind: if search {
                MomentKind::Search
            } else {
                MomentKind::Agent
            },
            query: match text {
                Some(t) => t,
                None => r.get(9).map_err(db)?,
            },
            engine: engine.as_deref().and_then(SearchEngine::from_id),
            agent: r.get(13).map_err(db)?,
            map_ref: r.get(11).map_err(db)?,
            result_ref: r.get(12).map_err(db)?,
            contacted_hosts: r.get(10).map_err(db)?,
            pages: pages(conn, &key, &id)?,
            id,
        });
    }
    Ok(DeskThreads {
        profile,
        desk,
        threads,
        next,
        pin_limit: MAP_PIN_LIMIT,
    })
}

impl Hub {
    pub(super) fn thread_action(
        &mut self,
        profile: ProfileId,
        desk: WorkEnvironmentId,
        action: ThreadAction,
    ) -> Result<DeskReply, WorkError> {
        let key = desk.to_string();
        match action {
            ThreadAction::List { after, limit } => {
                list(self.desk_read_conn(profile)?, profile, desk, after, limit)
                    .map(DeskReply::Threads)
            }
            ThreadAction::Ledger { moment } => {
                let conn = self.desk_read_conn(profile)?;
                let exists: bool = conn
                    .query_row(
                        "SELECT EXISTS(SELECT 1 FROM desk_moments WHERE desk=?1 AND id=?2)",
                        params![key, moment],
                        |r| r.get(0),
                    )
                    .map_err(db)?;
                if !exists {
                    return Err(WorkError::NotFound);
                }
                let mut stmt=conn.prepare_cached("SELECT host,kind FROM moment_contacts WHERE moment=?1 ORDER BY host,kind LIMIT ?2").map_err(db)?;
                let contacts = stmt
                    .query_map(params![moment, LEDGER_LIMIT], |r| {
                        Ok(MomentContact {
                            host: r.get(0)?,
                            kind: contact_kind(r.get(1)?)?,
                        })
                    })
                    .map_err(db)?
                    .collect::<rusqlite::Result<_>>()
                    .map_err(db)?;
                Ok(DeskReply::Ledger(contacts))
            }
            action => {
                self.require_writable_desk(profile, desk)?;
                self.desk_write(profile, |tx| {
                    match action {
                        ThreadAction::Move { moment, thread } => move_moment(tx, &key, &moment, Some(thread))?,
                        ThreadAction::Split { moment } => move_moment(tx, &key, &moment, None)?,
                        ThreadAction::Pin { page, pinned } => {
                            let page = page.to_string();
                            let current: bool = tx.query_row(
                                "SELECT pinned FROM desk_pages WHERE environment_id=?1 AND id=?2
                                 AND search_id IS NOT NULL AND (row_slot IS NOT NULL OR parent_id IS NOT NULL)",
                                params![key,page], |row| row.get(0),
                            ).optional().map_err(db)?.ok_or(WorkError::NotFound)?;
                            if pinned == current {return Ok(());}
                            let changed = tx.execute(
                                "UPDATE desk_pages SET pinned=?2 WHERE id=?1 AND
                                 (?2=0 OR (SELECT count(*) FROM desk_pages WHERE pinned=1)<?3)",
                                params![page,pinned,MAP_PIN_LIMIT],
                            ).map_err(db)?;
                            if changed == 0 {return Err(WorkError::Capacity);}
                        }
                        ThreadAction::Contact { moment, contact } => {
                            tx.execute(
                                "INSERT OR IGNORE INTO moment_contacts SELECT id,?3,?4 FROM desk_moments
                                 WHERE desk=?1 AND id=?2 AND (SELECT count(*) FROM moment_contacts WHERE moment=?2)<?5",
                                params![key,moment,contact.host,contact.kind as i64,LEDGER_LIMIT],
                            ).map_err(db)?;
                            return Ok(());
                        }
                        _ => return Err(WorkError::Invalid)
                    }
                    content_written(tx,desk)
                })
            }
        }
    }
}

const FRAME_BUDGET: i64 = 64 * 1024 * 1024;
pub(super) fn require_frame_target(
    conn: &Connection,
    binding: TabDesk,
    tab: ItemId,
    url: &str,
) -> Result<(), WorkError> {
    let owned:bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM desk_pages p JOIN work_environments e ON e.id=p.environment_id
         WHERE p.id=?1 AND p.tab_id=?2 AND p.environment_id=?3 AND e.space_id=?4 AND e.indexed=1
           AND p.url=?5 AND p.closed_ms IS NULL AND (p.agent_origin IS NOT NULL OR
             (p.search_id IS NOT NULL AND (p.row_slot IS NOT NULL OR p.parent_id IS NOT NULL))))",
        params![binding.page.to_string(),tab.to_string(),binding.desk.to_string(),binding.space.to_string(),url], |row| row.get(0),
    ).map_err(db)?;
    owned.then_some(()).ok_or(WorkError::Conflict)
}

pub(super) fn put_frame(
    conn: &mut Connection,
    binding: TabDesk,
    tab: ItemId,
    url: &str,
    bytes: &[u8],
    scroll: Option<i32>,
) -> Result<DeskPictureName, WorkError> {
    let mime = DeskPictureMime::sniff(bytes).ok_or(WorkError::Invalid)?;
    if bytes.len() > 80 * 1024 {
        return Err(WorkError::Capacity);
    }
    dimensions(mime, bytes, 480)?;
    let tx = conn.transaction().map_err(db)?;
    require_frame_target(&tx, binding, tab, url)?;
    let page = binding.page.to_string();
    let name = DeskPictureName::of(&DeskPictureNode::Page { page: binding.page })?;
    write_frame(&tx, &page, name.as_str(), bytes, FRAME_BUDGET)?;
    if let Some(y) = scroll {
        tx.execute(
            "UPDATE desk_pages SET scroll=?2 WHERE id=?1",
            params![page, y],
        )
        .map_err(db)?;
    }
    content_written(&tx, binding.desk)?;
    tx.commit().map_err(|_| WorkError::OutcomeUnknown)?;
    Ok(name)
}

fn write_frame(
    tx: &Transaction<'_>,
    page: &str,
    name: &str,
    bytes: &[u8],
    budget: i64,
) -> Result<(), WorkError> {
    let size = i64::try_from(bytes.len()).map_err(|_| WorkError::Capacity)?;
    if size > budget {
        return Err(WorkError::Capacity);
    }
    tx.execute("DELETE FROM page_frames WHERE page=?1", [page])
        .map_err(db)?;
    let mut usage: i64 = tx
        .query_row("SELECT bytes FROM page_frame_usage WHERE id=1", [], |r| {
            r.get(0)
        })
        .map_err(db)?;
    while usage > budget - size {
        let removed: i64 = tx.query_row(
            "DELETE FROM page_frames WHERE page=(SELECT page FROM page_frames ORDER BY used,page LIMIT 1)
             RETURNING length(bytes)",
            [], |row| row.get(0),
        ).map_err(db)?;
        usage -= removed;
    }
    tx.execute(
        "INSERT INTO page_frames(page,name,bytes,captured,used)
         SELECT ?1,?2,?3,?4,coalesce(max(used),0)+1 FROM page_frames",
        params![page, name, bytes, now_ms()?],
    )
    .map_err(db)?;
    Ok(())
}

pub(super) fn read_frame(
    conn: &Connection,
    desk: WorkEnvironmentId,
    name: &DeskPictureName,
) -> Result<Option<DeskReply>, WorkError> {
    let bytes: Option<Vec<u8>> = conn.query_row(
        "UPDATE page_frames SET used=(SELECT max(used)+1 FROM page_frames)
         WHERE name=?1 AND page IN(SELECT id FROM desk_pages WHERE environment_id=?2) RETURNING bytes",
        params![name.as_str(), desk.to_string()], |row| row.get(0),
    ).optional().map_err(db)?;
    bytes
        .map(|b| {
            Ok(DeskReply::Picture {
                mime: DeskPictureMime::sniff(&b).ok_or(WorkError::Invalid)?,
                bytes: DeskPictureBytes(b),
            })
        })
        .transpose()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn frame_budget_evicts_the_least_recently_read_page() {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "PRAGMA foreign_keys=OFF; CREATE TABLE desk_pages(id TEXT,environment_id TEXT);",
        )
        .unwrap();
        conn.execute_batch(include_str!("../../threads_v53.sql"))
            .unwrap();
        let desk = WorkEnvironmentId::from(1u128);
        let name = DeskPictureName::of(&DeskPictureNode::Page {
            page: DeskPageId::from(1u128),
        })
        .unwrap();
        let mut bytes = vec![0u8; 80 * 1024];
        bytes[..3].copy_from_slice(&[0xff, 0xd8, 0xff]);
        let tx = conn.transaction().unwrap();
        tx.execute(
            "INSERT INTO desk_pages(id,environment_id) VALUES('0',?1)",
            [desk.to_string()],
        )
        .unwrap();
        for n in 0..819 {
            let id = n.to_string();
            let key = if n == 0 { name.as_str() } else { &id };
            write_frame(&tx, &id, key, &bytes, FRAME_BUDGET).unwrap();
        }
        tx.commit().unwrap();
        assert!(read_frame(&conn, desk, &name).unwrap().is_some());
        let tx = conn.transaction().unwrap();
        write_frame(&tx, "819", "819", &bytes, FRAME_BUDGET).unwrap();
        let (total, count, oldest): (i64, i64, String) = tx.query_row(
            "SELECT sum(length(bytes)),count(*),(SELECT page FROM page_frames ORDER BY used LIMIT 1)
             FROM page_frames",
            [], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        ).unwrap();
        assert_eq!((total, count, oldest.as_str()), (67_092_480, 819, "2"));
        assert_eq!(
            total,
            tx.query_row("SELECT bytes FROM page_frame_usage", [], |r| r
                .get::<_, i64>(0))
                .unwrap()
        );
    }

    #[test]
    fn v53_backfills_legacy_searches_and_cascades_a_desk_erasure() {
        use crate::migrations::{apply, PROFILE};
        let mut conn = Connection::open_in_memory().unwrap();
        conn.pragma_update(None, "foreign_keys", true).unwrap();
        apply(&mut conn, &PROFILE[..PROFILE.len() - 1]).unwrap();
        let desk = WorkEnvironmentId::from(1u128);
        conn.execute("INSERT INTO work_environments(id,space_id,revision,view_revision,body,view) VALUES(?1,?1,1,1,'{}','{}')",[desk.to_string()]).unwrap();
        for (n, kind, text) in [
            (1, "other", "stone fruit"),
            (2, "other", "stone fruit trees"),
            (3, "address", "fruit.example"),
        ] {
            conn.execute("INSERT INTO desk_searches(id,environment_id,text,kind,engine,asked_ms,body) VALUES(?1,?2,?3,?4,'bing',?5,'{\"v\":1}')",params![SearchId(n).to_string(),desk.to_string(),text,kind,n]).unwrap();
        }
        apply(&mut conn, PROFILE).unwrap();
        let view = list(&conn, ProfileId::from(1u128), desk, None, 32).unwrap();
        assert_eq!(view.threads.len(), 1);
        assert_eq!(view.threads[0].moments.len(), 2);
        conn.execute(
            "DELETE FROM work_environments WHERE id=?1",
            [desk.to_string()],
        )
        .unwrap();
        assert!(list(&conn, ProfileId::from(1u128), desk, None, 32)
            .unwrap()
            .threads
            .is_empty());
    }
}
