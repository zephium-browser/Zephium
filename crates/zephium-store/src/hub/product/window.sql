ALTER TABLE workspaces ADD COLUMN sort_order INTEGER NOT NULL DEFAULT 0;
WITH ordered AS MATERIALIZED (
    SELECT id, row_number() OVER (PARTITION BY space_id ORDER BY opened_ms DESC,id) AS pos
    FROM workspaces WHERE day IS NULL
)
UPDATE workspaces SET sort_order=(SELECT pos FROM ordered WHERE ordered.id=workspaces.id)
WHERE day IS NULL;
ALTER TABLE product ADD COLUMN last_space TEXT;
ALTER TABLE product ADD COLUMN last_workspace TEXT;
CREATE TABLE canvas_undo (
    workspace TEXT NOT NULL REFERENCES workspaces(id),
    revision INTEGER NOT NULL, step TEXT NOT NULL,
    PRIMARY KEY (workspace, revision)
) STRICT, WITHOUT ROWID;
PRAGMA user_version=58;
