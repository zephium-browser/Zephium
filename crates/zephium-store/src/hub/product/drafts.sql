CREATE TABLE field_drafts (
    workspace TEXT NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
    page TEXT NOT NULL,
    body TEXT NOT NULL CHECK(length(CAST(body AS BLOB)) BETWEEN 1 AND 65536),
    UNIQUE(workspace, page)
) STRICT;
PRAGMA user_version=62;
