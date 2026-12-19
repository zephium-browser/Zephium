ALTER TABLE field_drafts RENAME TO single_window_drafts;
CREATE TABLE field_drafts (
    slot INTEGER NOT NULL CHECK(slot BETWEEN 0 AND 31),
    workspace TEXT NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
    page TEXT NOT NULL,
    body TEXT NOT NULL CHECK(length(CAST(body AS BLOB)) BETWEEN 1 AND 65536),
    UNIQUE(slot,workspace,page)
) STRICT;
INSERT INTO field_drafts SELECT 0,workspace,page,body FROM single_window_drafts ORDER BY rowid;
DROP TABLE single_window_drafts;
PRAGMA user_version=64;
