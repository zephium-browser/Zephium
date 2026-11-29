CREATE TABLE agent_sessions(
    id TEXT PRIMARY KEY NOT NULL CHECK(length(id)=26),
    space TEXT NOT NULL CHECK(length(space)=26), task TEXT NOT NULL CHECK(length(task)=26),
    provider TEXT NOT NULL CHECK(provider IN ('codex','claude','acp')), acp_agent TEXT,
    program TEXT NOT NULL, version TEXT, native_id TEXT,
    origin TEXT NOT NULL CHECK(origin IN ('new','continued','forked')), origin_native TEXT,
    folder TEXT NOT NULL, title TEXT NOT NULL, model TEXT, effort TEXT, mode TEXT NOT NULL,
    state TEXT NOT NULL, failure TEXT, browser_access INTEGER NOT NULL DEFAULT 0,
    pair TEXT, pair_role TEXT, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
    last_text TEXT NOT NULL DEFAULT '', attention TEXT, last_turn_at TEXT
) STRICT;
CREATE UNIQUE INDEX agent_native_identity ON agent_sessions(provider,ifnull(acp_agent,''),native_id);
CREATE INDEX agent_sessions_space ON agent_sessions(space,updated_at);
CREATE TRIGGER agent_session_capacity BEFORE INSERT ON agent_sessions
WHEN (SELECT count(*) FROM agent_sessions)>=512
BEGIN SELECT RAISE(ABORT,'session capacity'); END;
CREATE TABLE agent_session_items(
    session TEXT NOT NULL REFERENCES agent_sessions(id) ON DELETE CASCADE,
    seq INTEGER NOT NULL, item_id TEXT NOT NULL, status TEXT NOT NULL,
    body BLOB NOT NULL CHECK(length(body) BETWEEN 1 AND 65536),
    PRIMARY KEY(session,seq)
) STRICT;
CREATE TABLE agent_pairs(id TEXT PRIMARY KEY NOT NULL,name TEXT NOT NULL,builder TEXT NOT NULL,
    reviewer TEXT NOT NULL,prompt TEXT NOT NULL,max_rounds INTEGER NOT NULL CHECK(max_rounds BETWEEN 1 AND 6)) STRICT;
CREATE TABLE agent_folder_trust(folder TEXT PRIMARY KEY NOT NULL,trusted_at TEXT NOT NULL) STRICT;
CREATE TABLE agent_acp_agents(id TEXT PRIMARY KEY NOT NULL,name TEXT NOT NULL,program TEXT NOT NULL,args TEXT NOT NULL) STRICT;
