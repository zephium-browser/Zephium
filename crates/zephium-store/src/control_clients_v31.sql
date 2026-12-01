ALTER TABLE profiles ADD COLUMN control_cli_browser_access INTEGER NOT NULL DEFAULT 0
    CHECK (control_cli_browser_access IN (0, 1));

CREATE TABLE control_clients (
    id TEXT PRIMARY KEY CHECK (length(id) = 26),
    profile_id TEXT NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
    name TEXT NOT NULL CHECK (length(name) BETWEEN 1 AND 40),
    preset TEXT NOT NULL CHECK (preset IN ('cli', 'read', 'read_and_change')),
    browser_access INTEGER NOT NULL CHECK (browser_access IN (0, 1)),
    ask_start_stop INTEGER NOT NULL CHECK (ask_start_stop IN (0, 1)),
    token_hash BLOB UNIQUE CHECK (length(token_hash) = 32),
    last_used INTEGER CHECK (last_used >= 0),
    revoked_at INTEGER CHECK (revoked_at >= 0),
    CHECK ((token_hash IS NULL) = (revoked_at IS NOT NULL)),
    CHECK (preset <> 'cli' OR (browser_access = 0 AND ask_start_stop = 0))
) STRICT;
CREATE INDEX control_clients_profile ON control_clients(profile_id, revoked_at);
CREATE UNIQUE INDEX control_clients_live_cli ON control_clients(profile_id)
    WHERE preset = 'cli' AND revoked_at IS NULL;

CREATE TABLE control_audit (
    seq INTEGER PRIMARY KEY,
    profile_id TEXT NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
    at INTEGER NOT NULL CHECK (at >= 0),
    client_id TEXT NOT NULL CHECK (length(client_id) = 26),
    action TEXT NOT NULL CHECK (length(action) BETWEEN 1 AND 40),
    class TEXT NOT NULL CHECK (class IN ('read', 'write', 'act')),
    outcome TEXT NOT NULL CHECK (length(outcome) BETWEEN 1 AND 40),
    ms INTEGER NOT NULL CHECK (ms BETWEEN 0 AND 4294967295)
) STRICT;
CREATE INDEX control_audit_profile ON control_audit(profile_id, seq DESC);
