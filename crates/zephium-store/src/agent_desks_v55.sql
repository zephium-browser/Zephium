ALTER TABLE agent_sessions ADD COLUMN home_desk TEXT REFERENCES work_environments(id) ON DELETE SET NULL;
ALTER TABLE agent_sessions ADD COLUMN parent_native TEXT CHECK(length(CAST(parent_native AS BLOB)) <= 512);
CREATE INDEX agent_sessions_home_desk ON agent_sessions(home_desk) WHERE home_desk IS NOT NULL;
CREATE TABLE agent_links(
    id TEXT PRIMARY KEY NOT NULL CHECK(length(id)=26),
    desk TEXT NOT NULL REFERENCES work_environments(id) ON DELETE CASCADE,
    source TEXT NOT NULL REFERENCES agent_sessions(id) ON DELETE CASCADE,
    target TEXT NOT NULL REFERENCES agent_sessions(id) ON DELETE CASCADE CHECK(target<>source),
    back INTEGER NOT NULL CHECK(back IN (0,1)),
    max_rounds INTEGER NOT NULL CHECK(max_rounds BETWEEN 1 AND 8),
    round INTEGER NOT NULL CHECK(round BETWEEN 1 AND 8),
    state TEXT NOT NULL CHECK(state IN ('idle','passing','reviewing','returning','passed','stopped','needs_you')),
    UNIQUE(desk,source,target)
) STRICT;
