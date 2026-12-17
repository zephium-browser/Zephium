ALTER TABLE pages ADD COLUMN anonymous INTEGER NOT NULL DEFAULT 0 CHECK(anonymous IN (0,1));
UPDATE pages SET anonymous=1 WHERE id IN
    (SELECT kind ->> '$.Page' FROM cards WHERE origin ->> '$.Agent' IS NOT NULL);
CREATE TABLE run_checkpoints (
    run TEXT PRIMARY KEY REFERENCES runs(id) ON DELETE CASCADE,
    space TEXT NOT NULL REFERENCES spaces(id),
    workspace TEXT NOT NULL REFERENCES workspaces(id),
    generation INTEGER NOT NULL CHECK(generation>0),
    body BLOB NOT NULL CHECK(length(body) BETWEEN 1 AND 524288)
) STRICT;
PRAGMA user_version=60;
