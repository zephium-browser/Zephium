use super::*;
use crate::hub::work_document::desk_store;
use zephium_core::{
    ids::ProfileId,
    work::{WorkAreaId, WorkEnvironmentId},
};
use zephium_ipc::agent_session::{
    AgentLinkStateV1 as StateOfLink, AgentLinkV1, AgentRefusalV1 as R,
};

type Reply<T> = Result<std::result::Result<T, R>>;

pub(super) fn active(
    conn: &Connection,
    profile: ProfileId,
    space: &str,
    desk: &str,
) -> Result<bool> {
    conn.query_row("SELECT EXISTS(SELECT 1 FROM work_environments WHERE id=?1 AND indexed=1 AND space_id=?2
        AND json_extract(body,'$.lifecycle')='active' AND json_extract(body,'$.profile')=?3 AND json_extract(body,'$.space')=?2 AND json_extract(body,'$.id')=?1)",
        params![desk,space,profile.to_string()], |r|r.get(0))
}

fn read_links(conn: &Connection, desk: &str) -> Result<Vec<AgentLinkV1>> {
    let mut statement = conn.prepare_cached(
        "SELECT id,desk,source,target,back,max_rounds,round,json_quote(state)
         FROM agent_links WHERE desk=?1 ORDER BY id LIMIT 17",
    )?;
    let rows = statement.query_map([desk], |r| {
        Ok(AgentLinkV1 {
            id: r.get(0)?,
            desk: r.get(1)?,
            from: r.get(2)?,
            to: r.get(3)?,
            back: r.get(4)?,
            limit: r.get(5)?,
            round: r.get(6)?,
            state: decode(&r.get::<_, String>(7)?)?,
        })
    })?;
    let links = rows.collect::<Result<Vec<_>>>()?;
    if links.len() > 16 {
        return Err(rusqlite::Error::InvalidQuery);
    }
    Ok(links)
}

// Ignore the link's own reverse edge when looking for a path back to its source.
fn reaches(links: &[AgentLinkV1], skip: &str, start: &str, end: &str) -> bool {
    let mut pending = vec![start];
    let mut seen = std::collections::HashSet::new();
    while let Some(node) = pending.pop() {
        if node == end {
            return true;
        }
        if seen.insert(node) {
            for link in links.iter().filter(|l| l.id != skip) {
                if link.from == node {
                    pending.push(&link.to);
                }
                if link.back && link.to == node {
                    pending.push(&link.from);
                }
            }
        }
    }
    false
}

impl Database<'_> {
    pub fn has_task_area(&self, space: &str, area: &str, task: &str) -> Result<bool> {
        self.0.query_row(
            "SELECT EXISTS(SELECT 1 FROM work_environments d, json_each(d.body,'$.areas') a
             WHERE d.space_id=?1 AND d.indexed=1 AND json_extract(d.body,'$.profile')=?2
             AND json_extract(d.body,'$.space')=?1 AND json_extract(d.body,'$.lifecycle')='active'
             AND json_extract(a.value,'$.id')=?3 AND json_extract(a.value,'$.task')=?4)",
            params![space, self.1.to_string(), area, task],
            |r| r.get(0),
        )
    }
    pub fn session_home(&self, space: &str, id: &str) -> Result<Option<String>> {
        Ok(self
            .0
            .query_row(
                "SELECT home_desk FROM agent_sessions WHERE space=?1 AND id=?2",
                params![space, id],
                |r| r.get(0),
            )
            .optional()?
            .flatten())
    }
    pub fn active_desk(&self, space: &str, desk: &str) -> Result<bool> {
        active(self.0, self.1, space, desk)
    }

    pub fn set_home(
        &mut self,
        space: &str,
        session: &str,
        desk: Option<&str>,
    ) -> Reply<Option<String>> {
        let tx = self.0.transaction()?;
        if let Some(id) = desk {
            if !active(&tx, self.1, space, id)? {
                return Ok(Err(R::NotFound));
            }
        }
        let Some(old) = tx
            .query_row(
                "SELECT home_desk FROM agent_sessions WHERE space=?1 AND id=?2",
                params![space, session],
                |r| r.get::<_, Option<String>>(0),
            )
            .optional()?
        else {
            return Ok(Err(R::NotFound));
        };
        if old.as_deref() != desk {
            if let Some(id) = old.as_deref() {
                let id = WorkEnvironmentId::parse(id).ok_or(rusqlite::Error::InvalidQuery)?;
                desk_store::remove_session_placement(&tx, self.1, id, session)
                    .map_err(|_| rusqlite::Error::InvalidQuery)?;
                tx.execute(
                    "DELETE FROM agent_links WHERE source=?1 OR target=?1",
                    [session],
                )?;
            }
            tx.execute(
                "UPDATE agent_sessions SET home_desk=?2 WHERE id=?1",
                params![session, desk],
            )?;
        }
        tx.commit()?;
        Ok(Ok(old))
    }

    pub fn links(&self, space: &str, desk: &str) -> Reply<Vec<AgentLinkV1>> {
        if !self.active_desk(space, desk)? {
            return Ok(Err(R::NotFound));
        }
        Ok(Ok(read_links(self.0, desk)?))
    }

    pub fn create_link(
        &mut self,
        space: &str,
        desk: &str,
        from: &str,
        to: &str,
    ) -> Reply<AgentLinkV1> {
        if from == to {
            return Ok(Err(R::Invalid));
        }
        let tx = self.0.transaction()?;
        let members = tx.query_row(
            "SELECT count(*) FROM agent_sessions WHERE space=?1 AND home_desk=?2 AND id IN (?3,?4)",
            params![space, desk, from, to],
            |r| r.get::<_, usize>(0),
        )?;
        if members != 2 || !active(&tx, self.1, space, desk)? {
            return Ok(Err(R::NotFound));
        }
        let links = read_links(&tx, desk)?;
        if links
            .iter()
            .any(|l| (l.from == from && l.to == to) || (l.from == to && l.to == from))
            || reaches(&links, "", to, from)
        {
            return Ok(Err(R::Invalid));
        }
        if links.len() >= 16 {
            return Ok(Err(R::Full));
        }
        let link = AgentLinkV1 {
            id: WorkAreaId::generate().to_string(),
            desk: desk.into(),
            from: from.into(),
            to: to.into(),
            back: false,
            limit: 3,
            round: 1,
            state: StateOfLink::Idle,
        };
        tx.execute(
            "INSERT INTO agent_links VALUES(?1,?2,?3,?4,0,?5,1,'idle')",
            params![link.id, desk, from, to, link.limit],
        )?;
        tx.commit()?;
        Ok(Ok(link))
    }

    pub fn edit_link(
        &mut self,
        space: &str,
        id: &str,
        edit: Option<(bool, Option<u8>)>,
    ) -> Reply<AgentLinkV1> {
        let tx = self.0.transaction()?;
        let Some(desk) = tx
            .query_row("SELECT desk FROM agent_links WHERE id=?1", [id], |r| {
                r.get::<_, String>(0)
            })
            .optional()?
        else {
            return Ok(Err(R::NotFound));
        };
        if !active(&tx, self.1, space, &desk)? {
            return Ok(Err(R::NotFound));
        }
        let links = read_links(&tx, &desk)?;
        let mut link = links
            .iter()
            .find(|l| l.id == id)
            .cloned()
            .ok_or(rusqlite::Error::InvalidQuery)?;
        if let Some((back, limit)) = edit {
            let limit = limit.unwrap_or(link.limit);
            if !(1..=8).contains(&limit) || (back && reaches(&links, id, &link.from, &link.to)) {
                return Ok(Err(R::Invalid));
            }
            tx.execute(
                "UPDATE agent_links SET back=?2,max_rounds=?3 WHERE id=?1",
                params![id, back, limit],
            )?;
            link.back = back;
            link.limit = limit;
        } else {
            tx.execute("DELETE FROM agent_links WHERE id=?1", [id])?;
        }
        tx.commit()?;
        Ok(Ok(link))
    }

    pub fn advance_link(
        &self,
        space: &str,
        link: &AgentLinkV1,
        previous: StateOfLink,
    ) -> Result<bool> {
        if !self.active_desk(space, &link.desk)? {
            return Ok(false);
        }
        let changed=self.0.execute(
            "UPDATE agent_links SET state=json_extract(?2,'$'),round=?3
             WHERE id=?1 AND desk=?4 AND state=json_extract(?5,'$') AND 2=(
                 SELECT count(*) FROM agent_sessions WHERE home_desk=?4 AND space=?6 AND id IN (source,target)
             )",
            params![link.id,encode(&link.state)?,link.round,link.desk,encode(&previous)?,space],
        )?;
        Ok(changed == 1)
    }
}
