CREATE TABLE workspace_hours(
    hour INTEGER NOT NULL, workspace TEXT NOT NULL, spent INTEGER NOT NULL,
    PRIMARY KEY(hour,workspace)
) STRICT, WITHOUT ROWID;
-- The old sessions live in the global database. These refer to profile
-- resources and must stay with their owning profile.
CREATE TABLE focus_sessions(
    started_ms INTEGER PRIMARY KEY,
    ended_ms INTEGER NOT NULL,
    day INTEGER NOT NULL,
    focused_ms INTEGER NOT NULL CHECK(focused_ms >= 0),
    rounds INTEGER NOT NULL CHECK(rounds >= 0),
    completed INTEGER NOT NULL CHECK(completed IN (0, 1)),
    workspace TEXT, task TEXT
) STRICT;
CREATE TABLE focus_options(
    id INTEGER PRIMARY KEY CHECK(id=1), body TEXT NOT NULL
) STRICT;
PRAGMA user_version=67;
