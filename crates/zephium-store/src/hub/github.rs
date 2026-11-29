use super::{
    resources::{parse, tag},
    *,
};
use zephium_core::{
    github::*,
    ports::store::{GithubSnapshot, IncomingGithubChange, SystemStoreReply as Reply, TaskCommit},
    resources::{ResourceError, ResourceResponse},
};

pub(super) fn attach(
    db: &Connection,
    id: &str,
    task: &str,
    item: GithubItem,
) -> rusqlite::Result<()> {
    db.execute(
        "INSERT INTO github_links(id,task,kind,owner,repo,number) VALUES(?1,?2,?3,?4,?5,?6)",
        params![
            id,
            task,
            tag(item.kind)?,
            item.owner,
            item.repo,
            item.number.get()
        ],
    )?;
    Ok(())
}
pub(super) fn links(db: &Connection, task: &str) -> rusqlite::Result<Vec<GithubLinkView>> {
    db.prepare_cached("SELECT id,kind,owner,repo,number,title,state,draft,author,synced_ms,error FROM github_links WHERE task=?1 ORDER BY id")?
        .query_map([task], |r| {
            Ok(GithubLinkView {
                id: r.get(0)?,
                item: GithubItem {
                    kind: parse(r.get(1)?)?,
                    owner: r.get(2)?,
                    repo: r.get(3)?,
                    number: std::num::NonZeroU32::new(r.get(4)?).ok_or(rusqlite::Error::InvalidQuery)?,
                },
                title: r.get(5)?,
                state: r.get::<_, Option<String>>(6)?.map(parse).transpose()?,
                draft: r.get(7)?,
                author: r.get(8)?,
                synced_at: r.get(9)?,
                error: r.get::<_, Option<String>>(10)?.map(parse).transpose()?,
            })
        })?
        .collect()
}

pub struct Database<'a>(pub(super) &'a mut Connection);

#[derive(Debug, PartialEq, Eq)]
pub struct Account {
    pub state: AccountState,
    pub login: Option<String>,
    pub user_id: Option<u64>,
    pub notifications_modified: Option<String>,
    pub poll_s: Option<u32>,
    pub rate_remaining: Option<u32>,
    pub rate_reset_ms: Option<i64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccountState {
    Disconnected,
    Connected,
    Paused,
}

#[derive(Debug, PartialEq, Eq)]
pub struct PendingWrite {
    pub id: i64,
    pub link: String,
    pub field: GithubField,
    pub value: String,
    pub queued_ms: i64,
    pub attempts: u32,
    pub next_ms: i64,
    pub failure: Option<String>,
}

const WRITE_COLUMNS: &str = "id,link,field,value,queued_ms,attempts,next_ms,failure";
fn pending_write(r: &rusqlite::Row) -> rusqlite::Result<PendingWrite> {
    Ok(PendingWrite {
        id: r.get(0)?,
        link: r.get(1)?,
        field: parse(r.get(2)?)?,
        value: r.get(3)?,
        queued_ms: r.get(4)?,
        attempts: r.get(5)?,
        next_ms: r.get(6)?,
        failure: r.get(7)?,
    })
}

pub struct SyncState {
    pub node: Option<String>,
    pub state_reason: Option<String>,
    pub remote_updated: Option<String>,
    pub last_comment: Option<String>,
}

pub(super) fn enqueue(
    db: &Connection,
    link: &str,
    field: GithubField,
    value: &str,
    now: i64,
) -> rusqlite::Result<bool> {
    Ok(db.execute(
            "INSERT INTO github_outbox(link,field,value,queued_ms,next_ms) SELECT id,?2,?3,?4,?4 FROM github_links WHERE id=?1
            ON CONFLICT(link,field) WHERE field!='comment' DO UPDATE SET value=excluded.value,queued_ms=max(queued_ms+1,excluded.queued_ms),next_ms=excluded.next_ms,attempts=0,failure=NULL",
            params![link, tag(field)?, value, now],
        )? == 1)
}
pub(super) fn update(db: &Connection, id: &str, remote: &GithubSnapshot) -> rusqlite::Result<bool> {
    if remote.remote_updated.len() > 128 {
        return Err(rusqlite::Error::InvalidQuery);
    }
    Ok(db.execute(
            "UPDATE github_links SET node=?2,title=?3,state=?4,state_reason=?5,draft=?6,author=?7,remote_updated=?8,last_comment=?9,synced_ms=max(?10,coalesce(synced_ms+1,?10)),error=NULL WHERE id=?1 AND (synced_ms IS NULL OR synced_ms<=?10)",
            params![id, remote.node, remote.title, tag(remote.state)?, remote.state_reason, remote.draft, remote.author, remote.remote_updated, remote.last_comment, remote.synced_ms],
        )? == 1)
}

pub(super) fn commit(
    tx: &rusqlite::Transaction,
    profile: ProfileId,
    change: IncomingGithubChange,
) -> rusqlite::Result<Reply> {
    let task = change.task.to_string();
    let link = change.link.to_string();
    let remote = &change.snapshot;
    let cursor = tx.query_row(
        "SELECT remote_updated IS ?3 AND last_comment IS ?4 AND synced_ms IS ?5,
                remote_updated IS ?6 AND last_comment IS ?7 AND node IS ?8 AND title=?9 AND state IS ?10
                AND state_reason IS ?11 AND draft=?12 AND author IS ?13 AND error IS NULL
         FROM github_links WHERE id=?1 AND task=?2 AND EXISTS (
             SELECT 1 FROM user_resources WHERE id=?2 AND kind='task' AND trashed=0
         )",
        params![
            link, task, change.expected_updated, change.expected_comment, change.expected_synced,
            remote.remote_updated, remote.last_comment, remote.node, remote.title, tag(remote.state)?,
            remote.state_reason, remote.draft, remote.author
        ],
        |r| Ok((r.get::<_, bool>(0)?, r.get::<_, bool>(1)?)),
    ).optional()?;
    let Some((expected, identical)) = cursor else {
        return Ok(Reply::Error(ResourceError::NotFound));
    };
    let unchanged = || Reply::Resource(Box::new(ResourceResponse::Acknowledged));
    if !expected {
        return Ok(if identical {
            unchanged()
        } else {
            Reply::Error(ResourceError::Conflict)
        });
    }

    let mut reply = Reply::Applied;
    if let Some(mut write) = change.write {
        for (node, entry) in change.comments {
            let inserted = tx.execute(
                "INSERT INTO github_seen_comments(task,node) VALUES(?1,?2) ON CONFLICT(task,node) DO NOTHING",
                params![task, node],
            )?;
            if inserted == 1 {
                write.outcome.activity.push(entry);
            }
        }
        if !write.outcome.activity.is_empty() || !write.outcome.effects.is_empty() {
            reply = resources::coordination::commit_tasks(tx, profile, TaskCommit {
                command: None, claim: None, answer: None, writes: vec![write]
            })?;
            if !matches!(reply, Reply::Committed(..)) {
                return Ok(reply);
            }
        } else if !tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM user_resources WHERE id=?1 AND revision=?2 AND kind='task' AND trashed=0)",
            params![task, write.expected], |r| r.get::<_, bool>(0),
        )? {
            return Ok(Reply::Error(ResourceError::Conflict));
        }
    }
    if identical && matches!(reply, Reply::Applied) {
        return Ok(unchanged());
    }
    if !update(tx, &link, remote)? {
        return Ok(Reply::Error(ResourceError::Conflict));
    }
    Ok(reply)
}

impl Database<'_> {
    pub fn notification_thread(
        &self,
        item: zephium_core::ids::ResourceId,
    ) -> rusqlite::Result<Option<String>> {
        let thread: Option<String> = self.0.query_row(
            "WITH notification AS (
                 SELECT substr(dedupe,4) AS token FROM inbox_items
                 WHERE id=?1 AND kind='update' AND state='open' AND (expires_ms IS NULL OR expires_ms>?2)
                   AND json_extract(body,'$.source.kind')='github' AND dedupe GLOB 'gh:*Z'
             ) SELECT substr(token,1,instr(token,':')-1) FROM notification
               WHERE julianday(substr(token,instr(token,':')+1)) IS NOT NULL",
            params![item.to_string(), now_ms()], |r| r.get(0),
        ).optional()?;
        Ok(thread.filter(|s| (1..=64).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit())))
    }

    pub fn account(&self) -> rusqlite::Result<Account> {
        self.0.query_row("SELECT state,login,user_id,notifications_modified,poll_s,rate_remaining,rate_reset_ms FROM github_account WHERE id=1", [], |r| {
            Ok(Account {
                state: parse(r.get(0)?)?,
                login: r.get(1)?,
                user_id: r.get(2)?,
                notifications_modified: r.get(3)?,
                poll_s: r.get(4)?,
                rate_remaining: r.get(5)?,
                rate_reset_ms: r.get(6)?,
            })
        })
    }
    pub fn save_account(&self, account: &Account) -> rusqlite::Result<()> {
        if account
            .notifications_modified
            .as_ref()
            .is_some_and(|s| s.len() > 256 || s.chars().any(char::is_control))
        {
            return Err(rusqlite::Error::InvalidQuery);
        }
        self.0.execute("UPDATE github_account SET state=?1,login=?2,user_id=?3,notifications_modified=?4,poll_s=?5,rate_remaining=?6,rate_reset_ms=?7 WHERE id=1", params![tag(account.state)?, account.login, account.user_id, account.notifications_modified, account.poll_s, account.rate_remaining, account.rate_reset_ms])?;
        Ok(())
    }
    pub fn linked_tasks(&self, after: Option<&str>, limit: u16) -> rusqlite::Result<Vec<String>> {
        if !(1..=100).contains(&limit) {
            return Err(rusqlite::Error::InvalidQuery);
        }
        self.0
            .prepare_cached(
                "SELECT DISTINCT task FROM github_links WHERE task>?1 ORDER BY task LIMIT ?2",
            )?
            .query_map(params![after.unwrap_or_default(), limit], |r| r.get(0))?
            .collect()
    }
    pub fn links(&self, task: &str) -> rusqlite::Result<Vec<GithubLinkView>> {
        links(self.0, task)
    }
    pub fn sync_state(&self, id: &str) -> rusqlite::Result<Option<SyncState>> {
        self.0.query_row(
            "SELECT node,state_reason,remote_updated,last_comment FROM github_links WHERE id=?1",
            [id],
            |r| Ok(SyncState { node: r.get(0)?, state_reason: r.get(1)?, remote_updated: r.get(2)?, last_comment: r.get(3)? }),
        ).optional()
    }
    pub fn set_error(&self, id: &str, error: GithubError) -> rusqlite::Result<bool> {
        Ok(self.0.execute(
            "UPDATE github_links SET error=?2 WHERE id=?1",
            params![id, tag(error)?],
        )? == 1)
    }
    pub fn enqueue(
        &self,
        link: &str,
        field: GithubField,
        value: &str,
        now: i64,
    ) -> rusqlite::Result<bool> {
        enqueue(self.0, link, field, value, now)
    }
    pub fn pending(&self, now: i64, limit: u16) -> rusqlite::Result<Vec<PendingWrite>> {
        if !(1..=100).contains(&limit) {
            return Err(rusqlite::Error::InvalidQuery);
        }
        self.0
            .prepare_cached(&format!("SELECT {WRITE_COLUMNS} FROM github_outbox WHERE next_ms<=?1 AND failure IS NULL ORDER BY next_ms,id LIMIT ?2"))?
            .query_map(params![now, limit], pending_write)?
            .collect()
    }
    pub fn failed(
        &self,
        link: &str,
        after: i64,
        limit: u16,
    ) -> rusqlite::Result<Vec<PendingWrite>> {
        if !(1..=100).contains(&limit) {
            return Err(rusqlite::Error::InvalidQuery);
        }
        self.0.prepare_cached(&format!("SELECT {WRITE_COLUMNS} FROM github_outbox WHERE link=?1 AND failure IS NOT NULL AND id>?2 ORDER BY id LIMIT ?3"))?
            .query_map(params![link, after, limit], pending_write)?.collect()
    }
    pub fn settle(&self, write: &PendingWrite) -> rusqlite::Result<bool> {
        Ok(self.0.execute("DELETE FROM github_outbox WHERE id=?1 AND link=?2 AND queued_ms=?3 AND attempts=?4 AND field=?5 AND value=?6", params![write.id, write.link, write.queued_ms, write.attempts, tag(write.field)?, write.value])? == 1)
    }
    pub fn retry(
        &self,
        write: &PendingWrite,
        next_ms: i64,
        terminal: Option<GithubError>,
    ) -> rusqlite::Result<bool> {
        Ok(self.0.execute("UPDATE github_outbox SET attempts=attempts+1,next_ms=?5,failure=?6 WHERE id=?1 AND link=?2 AND queued_ms=?3 AND attempts=?4 AND field=?7 AND value=?8", params![write.id, write.link, write.queued_ms, write.attempts, next_ms, terminal.map(tag).transpose()?, tag(write.field)?, write.value])? == 1)
    }
}

impl Hub {
    pub(crate) fn github_database(&mut self, profile: ProfileId) -> rusqlite::Result<Database<'_>> {
        self.profile_conn(profile).map(Database)
    }
}
