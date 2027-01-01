-- When somebody was last at a row: changed something in it, or looked at it.
CREATE TABLE rows_used (
    workspace TEXT NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
    row TEXT NOT NULL, at INTEGER NOT NULL, PRIMARY KEY(workspace,row)
) STRICT, WITHOUT ROWID;
INSERT INTO rows_used SELECT s.workspace,p.grouping,max(s.at) FROM steps s
    JOIN step_changes c ON c.step=s.id JOIN placements p ON p.workspace=s.workspace AND p.card=c.thing
    WHERE s.who<>'app' GROUP BY s.workspace,p.grouping;
-- Of an old day only how it ended is kept, as one step by 'day'.
CREATE INDEX steps_single ON steps(at) WHERE who<>'day';
-- What a search showed first, small, for when it is looked at again.
CREATE TABLE found_pictures (
    card TEXT NOT NULL REFERENCES cards(id) ON DELETE CASCADE,
    nth INTEGER NOT NULL CHECK(nth BETWEEN 0 AND 3), seen INTEGER NOT NULL,
    name TEXT NOT NULL, page TEXT,
    body BLOB NOT NULL CHECK(length(body) BETWEEN 1 AND 131072), PRIMARY KEY(card,nth)
) STRICT;
-- A subject somebody came back to is offered as a workspace on one day, and
-- never again. Its words are what was searched for.
CREATE TABLE subjects_offered (
    space TEXT NOT NULL REFERENCES spaces(id) ON DELETE CASCADE,
    about TEXT NOT NULL, at INTEGER NOT NULL,
    refused INTEGER NOT NULL DEFAULT 0 CHECK(refused IN (0,1)), PRIMARY KEY(space,about)
) STRICT, WITHOUT ROWID;
PRAGMA user_version=75;
