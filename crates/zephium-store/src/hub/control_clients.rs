use rusqlite::{params, Connection, OptionalExtension, Row};
use zephium_core::ids::ProfileId;

use super::Hub;
use crate::SqliteStore;

const MAX_CLIENTS: usize = 64;
const MAX_CLIENT_LABEL: usize = 40;
const MAX_AUDIT: usize = 10_000;
const RECENT_AUDIT: usize = 50;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ControlClientPreset {
    CommandLine,
    Read,
    ReadAndChange,
}

impl ControlClientPreset {
    fn as_str(self) -> &'static str {
        match self {
            Self::CommandLine => "cli",
            Self::Read => "read",
            Self::ReadAndChange => "read_and_change",
        }
    }

    fn from_row(row: &Row<'_>, index: usize) -> rusqlite::Result<Self> {
        match row.get_ref(index)?.as_str()? {
            "cli" => Ok(Self::CommandLine),
            "read" => Ok(Self::Read),
            "read_and_change" => Ok(Self::ReadAndChange),
            _ => Err(rusqlite::Error::InvalidQuery),
        }
    }
}

pub struct ControlClientRecord {
    pub id: String,
    pub name: String,
    pub preset: ControlClientPreset,
    pub browser_access: bool,
    pub ask_start_stop: bool,
    pub last_used: Option<i64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ControlAuditClass {
    Read,
    Write,
    Act,
}

impl ControlAuditClass {
    fn as_str(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Write => "write",
            Self::Act => "act",
        }
    }

    fn from_row(row: &Row<'_>, index: usize) -> rusqlite::Result<Self> {
        match row.get_ref(index)?.as_str()? {
            "read" => Ok(Self::Read),
            "write" => Ok(Self::Write),
            "act" => Ok(Self::Act),
            _ => Err(rusqlite::Error::InvalidQuery),
        }
    }
}

pub struct ControlAuditRecord<A = String> {
    pub at: i64,
    pub client: String,
    pub action: A,
    pub class: ControlAuditClass,
    pub outcome: A,
    pub ms: u32,
}

pub struct ControlStoreSnapshot {
    pub cli_browser_access: bool,
    pub clients: Vec<ControlClientRecord>,
    pub recent_actions: Vec<ControlAuditRecord>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ControlStoreError {
    Invalid,
    ProfileClosed,
    Capacity,
    Conflict,
    Unavailable,
}

impl From<rusqlite::Error> for ControlStoreError {
    fn from(_: rusqlite::Error) -> Self {
        Self::Unavailable
    }
}

type Result<T> = std::result::Result<T, ControlStoreError>;

fn valid_id(id: &str) -> bool {
    id.len() == 26
        && id
            .parse::<ulid::Ulid>()
            .is_ok_and(|value| value.to_string() == id)
}

fn valid_label(label: &str) -> bool {
    !label.trim().is_empty()
        && label.len() <= 4 * MAX_CLIENT_LABEL
        && label.chars().count() <= MAX_CLIENT_LABEL
        && !label.chars().any(char::is_control)
}

fn valid_audit_tag(tag: &str) -> bool {
    (1..=40).contains(&tag.len())
        && tag
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || matches!(byte, b'.' | b'_'))
}

impl SqliteStore {
    pub fn control_snapshot(&self, profile: ProfileId) -> Result<ControlStoreSnapshot> {
        self.control_request(move |hub| snapshot(hub.control_meta()?, profile))
            .ok_or(ControlStoreError::Unavailable)?
    }

    pub fn control_register(
        &self,
        profile: ProfileId,
        client: ControlClientRecord,
        token_hash: [u8; 32],
    ) -> Result<()> {
        if client.id.len() != 26 || client.name.len() > 4 * MAX_CLIENT_LABEL {
            return Err(ControlStoreError::Invalid);
        }
        self.control_request(move |hub| register(hub.control_meta()?, profile, client, token_hash))
            .ok_or(ControlStoreError::Unavailable)?
    }

    pub fn control_active_client(
        &self,
        id: String,
    ) -> Result<Option<(ProfileId, ControlClientRecord, [u8; 32])>> {
        if id.len() != 26 {
            return Err(ControlStoreError::Invalid);
        }
        self.control_request(move |hub| active_client(hub.control_meta()?, ClientKey::Id(&id)))
            .ok_or(ControlStoreError::Unavailable)?
    }

    pub fn control_client_for_hash(
        &self,
        hash: [u8; 32],
    ) -> Result<Option<(ProfileId, ControlClientRecord, [u8; 32])>> {
        self.control_request(move |hub| active_client(hub.control_meta()?, ClientKey::Hash(&hash)))
            .ok_or(ControlStoreError::Unavailable)?
    }

    pub fn control_set_cli_browser_access(&self, profile: ProfileId, on: bool) -> Result<()> {
        self.control_request(move |hub| set_cli_browser_access(hub.control_meta()?, profile, on))
            .ok_or(ControlStoreError::Unavailable)?
    }

    pub fn control_revoke(&self, profile: ProfileId, id: String, at: i64) -> Result<bool> {
        if id.len() != 26 {
            return Err(ControlStoreError::Invalid);
        }
        self.control_request(move |hub| revoke(hub.control_meta()?, profile, &id, at))
            .ok_or(ControlStoreError::Unavailable)?
    }

    pub fn control_append_audit(
        &self,
        profile: ProfileId,
        event: ControlAuditRecord<&'static str>,
    ) -> Result<()> {
        if event.client.len() != 26 {
            return Err(ControlStoreError::Invalid);
        }
        self.control_request(move |hub| append_audit(hub.control_meta()?, profile, event))
            .ok_or(ControlStoreError::Unavailable)?
    }
}

impl Hub {
    fn control_meta(&mut self) -> Result<&mut Connection> {
        if self.recovery_required.is_some() {
            return Err(ControlStoreError::Unavailable);
        }
        Ok(&mut self.meta)
    }
}

fn cli_browser_access(db: &Connection, profile: ProfileId) -> Result<bool> {
    db.query_row(
        "SELECT control_cli_browser_access FROM profiles WHERE id = ?1",
        [profile.to_string()],
        |row| row.get(0),
    )
    .optional()?
    .ok_or(ControlStoreError::ProfileClosed)
}

fn set_cli_browser_access(db: &Connection, profile: ProfileId, on: bool) -> Result<()> {
    let rows = db.execute(
        "UPDATE profiles SET control_cli_browser_access = ?2 WHERE id = ?1",
        params![profile.to_string(), on],
    )?;
    if rows == 0 {
        return Err(ControlStoreError::ProfileClosed);
    }
    Ok(())
}

fn register(
    db: &mut Connection,
    profile: ProfileId,
    client: ControlClientRecord,
    token_hash: [u8; 32],
) -> Result<()> {
    if !valid_id(&client.id)
        || !valid_label(&client.name)
        || client.last_used.is_some()
        || (client.preset == ControlClientPreset::CommandLine
            && (client.browser_access || client.ask_start_stop))
    {
        return Err(ControlStoreError::Invalid);
    }
    cli_browser_access(db, profile)?;
    let profile = profile.to_string();
    let tx = db.transaction()?;
    let live: usize = tx.query_row(
        "SELECT count(*) FROM control_clients WHERE profile_id = ?1 AND revoked_at IS NULL",
        [&profile],
        |row| row.get(0),
    )?;
    if live >= MAX_CLIENTS {
        return Err(ControlStoreError::Capacity);
    }
    let changed = tx.execute(
        "INSERT INTO control_clients (id, profile_id, name, preset, browser_access, ask_start_stop, token_hash)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7) ON CONFLICT DO NOTHING",
        params![
            client.id, profile, client.name, client.preset.as_str(),
            client.browser_access, client.ask_start_stop, token_hash.as_slice()
        ],
    )?;
    if changed == 0 {
        return Err(ControlStoreError::Conflict);
    }
    tx.commit()?;
    Ok(())
}

fn client_row(row: &Row<'_>) -> rusqlite::Result<ControlClientRecord> {
    Ok(ControlClientRecord {
        id: row.get(0)?,
        name: row.get(1)?,
        preset: ControlClientPreset::from_row(row, 2)?,
        browser_access: row.get(3)?,
        ask_start_stop: row.get(4)?,
        last_used: row.get(5)?,
    })
}

enum ClientKey<'a> {
    Id(&'a str),
    Hash(&'a [u8; 32]),
}

fn active_client(
    db: &Connection,
    key: ClientKey<'_>,
) -> Result<Option<(ProfileId, ControlClientRecord, [u8; 32])>> {
    let (id, hash) = match key {
        ClientKey::Id(id) if valid_id(id) => (Some(id), None),
        ClientKey::Id(_) => return Err(ControlStoreError::Invalid),
        ClientKey::Hash(hash) => (None, Some(hash.as_slice())),
    };
    Ok(db
        .query_row(
            "SELECT c.id, c.name, c.preset, CASE WHEN c.preset = 'cli'
            THEN p.control_cli_browser_access ELSE c.browser_access END,
            c.ask_start_stop, c.last_used, c.profile_id, c.token_hash
         FROM control_clients c JOIN profiles p ON p.id = c.profile_id
         WHERE (c.id = ?1 OR c.token_hash = ?2) AND c.revoked_at IS NULL",
            params![id, hash],
            |row| {
                let profile = ProfileId::parse(row.get_ref(6)?.as_str()?)
                    .ok_or(rusqlite::Error::InvalidQuery)?;
                Ok((profile, client_row(row)?, row.get(7)?))
            },
        )
        .optional()?)
}

fn revoke(db: &mut Connection, profile: ProfileId, id: &str, at: i64) -> Result<bool> {
    if !valid_id(id) || at < 0 {
        return Err(ControlStoreError::Invalid);
    }
    let profile = profile.to_string();
    let tx = db.transaction()?;
    let changed = tx.execute(
        "UPDATE control_clients SET token_hash = NULL, revoked_at = ?3
         WHERE profile_id = ?1 AND id = ?2 AND revoked_at IS NULL",
        params![profile, id, at],
    )?;
    if changed == 0 {
        return Ok(false);
    }
    tx.execute(
        "DELETE FROM control_clients WHERE id IN (
            SELECT id FROM control_clients WHERE profile_id = ?1 AND revoked_at IS NOT NULL
            ORDER BY revoked_at DESC, id DESC LIMIT -1 OFFSET ?2
        )",
        params![profile, MAX_CLIENTS],
    )?;
    tx.commit()?;
    Ok(true)
}

fn snapshot(db: &Connection, profile: ProfileId) -> Result<ControlStoreSnapshot> {
    let cli_browser_access = cli_browser_access(db, profile)?;
    let profile = profile.to_string();
    let mut clients = db.prepare(
        "SELECT id, name, preset, CASE WHEN preset = 'cli' THEN ?2 ELSE browser_access END,
            ask_start_stop, last_used FROM control_clients
         WHERE profile_id = ?1 AND revoked_at IS NULL
         ORDER BY last_used DESC, id DESC LIMIT ?3",
    )?;
    let clients = clients
        .query_map(
            params![profile, cli_browser_access, MAX_CLIENTS],
            client_row,
        )?
        .collect::<rusqlite::Result<_>>()?;
    let mut audit = db.prepare(
        "SELECT at, client_id, action, class, outcome, ms FROM control_audit
         WHERE profile_id = ?1 ORDER BY seq DESC LIMIT ?2",
    )?;
    let recent_actions = audit
        .query_map(params![profile, RECENT_AUDIT], |row| {
            Ok(ControlAuditRecord {
                at: row.get(0)?,
                client: row.get(1)?,
                action: row.get(2)?,
                class: ControlAuditClass::from_row(row, 3)?,
                outcome: row.get(4)?,
                ms: row.get(5)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(ControlStoreSnapshot {
        cli_browser_access,
        clients,
        recent_actions,
    })
}

fn append_audit(
    db: &mut Connection,
    profile: ProfileId,
    event: ControlAuditRecord<&'static str>,
) -> Result<()> {
    if !valid_id(&event.client)
        || !valid_audit_tag(event.action)
        || !valid_audit_tag(event.outcome)
        || event.at < 0
    {
        return Err(ControlStoreError::Invalid);
    }
    let profile = profile.to_string();
    let tx = db.transaction()?;
    tx.execute(
        "INSERT INTO control_audit (profile_id, at, client_id, action, class, outcome, ms)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            profile,
            event.at,
            event.client,
            event.action,
            event.class.as_str(),
            event.outcome,
            event.ms
        ],
    )?;
    tx.execute(
        "UPDATE control_clients SET last_used = max(coalesce(last_used, 0), ?3)
         WHERE id = ?1 AND profile_id = ?2 AND revoked_at IS NULL",
        params![event.client, profile, event.at],
    )?;
    tx.execute(
        "DELETE FROM control_audit WHERE seq <= (
            SELECT seq FROM control_audit ORDER BY seq DESC LIMIT 1 OFFSET ?1
        )",
        [MAX_AUDIT],
    )?;
    tx.commit()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::migrations;

    fn id(number: usize) -> String {
        ulid::Ulid::from(number as u128).to_string()
    }

    fn client(number: usize, preset: ControlClientPreset) -> ControlClientRecord {
        ControlClientRecord {
            id: id(number),
            name: "Client".to_owned(),
            preset,
            browser_access: false,
            ask_start_stop: false,
            last_used: None,
        }
    }

    fn migrated(db: &mut Connection) -> [ProfileId; 2] {
        let profiles = [ProfileId::from(1), ProfileId::from(2)];
        db.pragma_update(None, "foreign_keys", true).unwrap();
        migrations::apply(db, &migrations::META[..30]).unwrap();
        for profile in profiles {
            db.execute(
                "INSERT INTO profiles(id, name, kind, position) VALUES (?1, 'Example', 'named', 0)",
                [profile.to_string()],
            )
            .unwrap();
        }
        migrations::apply(db, migrations::META).unwrap();
        profiles
    }

    #[test]
    fn upgrade_defaults_browser_access_and_revocation_survives_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("meta.sqlite");
        let mut db = Connection::open(&path).unwrap();
        let [profile, other] = migrated(&mut db);
        let preset = ControlClientPreset::CommandLine;
        assert!(!snapshot(&db, profile).unwrap().cli_browser_access);
        assert_eq!(
            register(&mut db, ProfileId::from(7), client(1, preset), [1; 32]),
            Err(ControlStoreError::ProfileClosed)
        );
        register(&mut db, profile, client(1, preset), [1; 32]).unwrap();
        assert_eq!(
            register(&mut db, profile, client(2, preset), [2; 32]),
            Err(ControlStoreError::Conflict)
        );
        set_cli_browser_access(&db, profile, true).unwrap();
        let (actual, record, hash) = active_client(&db, ClientKey::Id(&id(1))).unwrap().unwrap();
        assert_eq!(
            (actual, record.browser_access, hash),
            (profile, true, [1; 32])
        );
        let (actual, record, hash) = active_client(&db, ClientKey::Hash(&[1; 32]))
            .unwrap()
            .unwrap();
        assert_eq!((actual, record.id, hash), (profile, id(1), [1; 32]));
        assert!(active_client(&db, ClientKey::Hash(&[2; 32]))
            .unwrap()
            .is_none());
        assert!(!snapshot(&db, other).unwrap().cli_browser_access);
        assert!(!revoke(&mut db, other, &id(1), 1).unwrap());
        assert!(revoke(&mut db, profile, &id(1), 2).unwrap());
        drop(db);

        let db = Connection::open(path).unwrap();
        assert!(active_client(&db, ClientKey::Id(&id(1))).unwrap().is_none());
        assert!(active_client(&db, ClientKey::Hash(&[1; 32]))
            .unwrap()
            .is_none());
        assert!(snapshot(&db, profile).unwrap().clients.is_empty());
        assert_eq!(
            db.query_row(
                "SELECT revoked_at FROM control_clients WHERE token_hash IS NULL",
                [],
                |row| row.get::<_, i64>(0)
            )
            .unwrap(),
            2
        );
    }

    #[test]
    fn clients_refuse_malformed_input_and_respect_live_limits_per_profile() {
        let mut db = Connection::open_in_memory().unwrap();
        let [profile, other] = migrated(&mut db);
        let preset = ControlClientPreset::ReadAndChange;
        let mut invalid = client(0, preset);
        invalid.name = "a\nb".to_owned();
        assert_eq!(
            register(&mut db, profile, invalid, [0; 32]),
            Err(ControlStoreError::Invalid)
        );
        assert!(matches!(
            active_client(&db, ClientKey::Id("bad")),
            Err(ControlStoreError::Invalid)
        ));
        for index in 0..MAX_CLIENTS {
            register(&mut db, profile, client(index, preset), [index as u8; 32]).unwrap();
        }
        assert_eq!(
            register(&mut db, profile, client(64, preset), [64; 32]),
            Err(ControlStoreError::Capacity)
        );
        register(&mut db, other, client(65, preset), [65; 32]).unwrap();
        assert!(revoke(&mut db, profile, &id(0), 1).unwrap());
        register(&mut db, profile, client(64, preset), [64; 32]).unwrap();
        assert_eq!(snapshot(&db, profile).unwrap().clients.len(), MAX_CLIENTS);
        assert_eq!(snapshot(&db, other).unwrap().clients.len(), 1);
    }

    #[test]
    fn audit_keeps_the_latest_10000_and_exposes_50_in_the_callers_profile() {
        let mut db = Connection::open_in_memory().unwrap();
        let [profile, other] = migrated(&mut db);
        register(
            &mut db,
            profile,
            client(1, ControlClientPreset::Read),
            [1; 32],
        )
        .unwrap();
        let event = |at, action| ControlAuditRecord {
            at,
            client: id(1),
            action,
            class: ControlAuditClass::Read,
            outcome: "ok",
            ms: 0,
        };
        assert_eq!(
            append_audit(&mut db, profile, event(0, "https://example.test/")),
            Err(ControlStoreError::Invalid)
        );
        for at in 0..=MAX_AUDIT as i64 {
            append_audit(&mut db, profile, event(at, "tasks.read")).unwrap();
        }
        append_audit(&mut db, other, event(0, "status")).unwrap();
        assert_eq!(
            db.query_row("SELECT count(*), min(seq) FROM control_audit", [], |row| {
                Ok((row.get::<_, usize>(0)?, row.get::<_, usize>(1)?))
            })
            .unwrap(),
            (MAX_AUDIT, 3)
        );
        let first = snapshot(&db, profile).unwrap();
        assert_eq!(first.recent_actions.len(), RECENT_AUDIT);
        assert_eq!(first.recent_actions[0].at, MAX_AUDIT as i64);
        assert_eq!(first.clients[0].last_used, Some(MAX_AUDIT as i64));
        let second = snapshot(&db, other).unwrap();
        assert_eq!(second.recent_actions.len(), 1);
        assert_eq!(second.recent_actions[0].action, "status");
    }
}
