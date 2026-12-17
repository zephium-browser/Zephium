ALTER TABLE spaces ADD COLUMN removed INTEGER NOT NULL DEFAULT 0;
ALTER TABLE workspaces ADD COLUMN removed INTEGER NOT NULL DEFAULT 0;
DROP INDEX one_today;
CREATE UNIQUE INDEX one_today ON workspaces(day) WHERE day IS NOT NULL AND removed=0 AND archived=0;
CREATE VIEW live_workspaces AS SELECT * FROM workspaces WHERE removed=0;

CREATE TABLE edit_revisions (
    key TEXT PRIMARY KEY, changed INTEGER NOT NULL
) STRICT, WITHOUT ROWID;
INSERT INTO edit_revisions SELECT 'base',revision FROM product;

CREATE TABLE opened_cards (
    revision INTEGER NOT NULL, workspace TEXT NOT NULL REFERENCES workspaces(id),
    card TEXT NOT NULL REFERENCES cards(id), PRIMARY KEY(revision,card)
) STRICT, WITHOUT ROWID;
PRAGMA user_version=57;

CREATE TRIGGER workspace_birth AFTER INSERT ON workspaces BEGIN
    INSERT INTO edit_revisions SELECT 'workspace:'||NEW.id,revision+1 FROM product;
END;
CREATE TRIGGER workspace_lifecycle AFTER UPDATE OF removed ON workspaces BEGIN
    INSERT OR REPLACE INTO edit_revisions SELECT 'workspace:'||NEW.id,revision+1 FROM product;
END;
