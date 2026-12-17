CREATE TABLE product (
    profile TEXT PRIMARY KEY CHECK(length(profile)=26), revision INTEGER NOT NULL CHECK(revision>=0)
) STRICT;
ALTER TABLE spaces ADD COLUMN look TEXT NOT NULL DEFAULT '{}' CHECK(json_valid(look));
ALTER TABLE spaces ADD COLUMN context TEXT NOT NULL DEFAULT '';
CREATE TABLE apps (
    id TEXT PRIMARY KEY, title TEXT NOT NULL, url TEXT NOT NULL, position INTEGER NOT NULL
) STRICT;
CREATE TABLE pages (
    id TEXT PRIMARY KEY, url TEXT NOT NULL, title TEXT NOT NULL, zoom REAL NOT NULL DEFAULT 1,
    scroll INTEGER NOT NULL DEFAULT 0
) STRICT;
INSERT INTO pages(id,url,title,scroll) SELECT coalesce(tab_id,id),url,title,scroll FROM desk_pages;
CREATE TABLE searches (
    id TEXT PRIMARY KEY, query TEXT NOT NULL, asked_ms INTEGER NOT NULL, results TEXT
) STRICT;
INSERT INTO searches SELECT id,text,asked_ms,body FROM desk_searches;

CREATE TABLE cards (
    id TEXT PRIMARY KEY, kind TEXT NOT NULL CHECK(json_valid(kind)), title TEXT NOT NULL,
    origin TEXT NOT NULL CHECK(json_valid(origin)), choice TEXT
) STRICT;
CREATE UNIQUE INDEX one_page ON cards(json_extract(kind,'$.Page')) WHERE json_extract(kind,'$.Page') IS NOT NULL;
CREATE TABLE card_groups (
    workspace TEXT NOT NULL REFERENCES work_environments(id), id TEXT NOT NULL,
    name TEXT NOT NULL, PRIMARY KEY(workspace,id)
) STRICT, WITHOUT ROWID;
CREATE TABLE placements (
    workspace TEXT NOT NULL, card TEXT NOT NULL REFERENCES cards(id), grouping TEXT NOT NULL,
    bounds TEXT NOT NULL CHECK(json_valid(bounds)), personal INTEGER NOT NULL, opened INTEGER NOT NULL,
    removed INTEGER NOT NULL DEFAULT 0, changed INTEGER NOT NULL,
    PRIMARY KEY(workspace,card), FOREIGN KEY(workspace,grouping) REFERENCES card_groups(workspace,id)
) STRICT, WITHOUT ROWID;
CREATE INDEX placements_card ON placements(card);
CREATE INDEX placements_group ON placements(workspace,grouping);
CREATE TABLE connections (
    source TEXT NOT NULL REFERENCES cards(id), target TEXT NOT NULL REFERENCES cards(id),
    PRIMARY KEY(source,target), CHECK(source<>target)
) STRICT, WITHOUT ROWID;
CREATE TABLE folders (id TEXT PRIMARY KEY, path TEXT NOT NULL) STRICT;
CREATE TABLE workflows (
    id TEXT PRIMARY KEY, command TEXT NOT NULL COLLATE NOCASE UNIQUE,
    definition TEXT NOT NULL CHECK(json_valid(definition)), last_good TEXT
) STRICT;
CREATE TABLE runs (
    id TEXT PRIMARY KEY, title TEXT NOT NULL, workflow TEXT REFERENCES workflows(id),
    context TEXT NOT NULL CHECK(json_valid(context)), state TEXT NOT NULL,
    started INTEGER NOT NULL, finished INTEGER, review INTEGER NOT NULL DEFAULT 0,
    changed INTEGER NOT NULL DEFAULT 0, result TEXT CHECK(json_valid(result))
) STRICT;
CREATE INDEX runs_workflow ON runs(workflow,started DESC);
CREATE UNIQUE INDEX running_workflow ON runs(workflow) WHERE state IN ('running','needs_you','waiting');
ALTER TABLE user_resources ADD COLUMN task_changed INTEGER NOT NULL DEFAULT 0;
ALTER TABLE user_resources ADD COLUMN task_context TEXT CHECK(json_valid(task_context));
ALTER TABLE work_memories ADD COLUMN source TEXT NOT NULL DEFAULT '';
ALTER TABLE work_memories ADD COLUMN learned_by TEXT NOT NULL DEFAULT '"Agent"';
ALTER TABLE work_memories ADD COLUMN applies TEXT NOT NULL DEFAULT '"Profile"';
UPDATE work_memories SET source=coalesce(work||coalesce('/'||execution,''),kind);
INSERT INTO work_memories_fts(work_memories_fts,rank) VALUES('secure-delete',1);
CREATE TABLE reviewed_runs (id TEXT PRIMARY KEY) STRICT;
CREATE TRIGGER workflows_capacity BEFORE INSERT ON workflows
WHEN NOT EXISTS(SELECT 1 FROM workflows WHERE id=NEW.id) AND (SELECT count(*) FROM workflows)>=64
BEGIN SELECT RAISE(ABORT,'workflow capacity'); END;
CREATE TRIGGER apps_capacity BEFORE INSERT ON apps
WHEN NOT EXISTS(SELECT 1 FROM apps WHERE id=NEW.id) AND (SELECT count(*) FROM apps)>=1024
BEGIN SELECT RAISE(ABORT,'app capacity'); END;
CREATE TRIGGER placement_capacity BEFORE INSERT ON placements
WHEN (SELECT count(*) FROM placements WHERE workspace=NEW.workspace AND removed=0)>=4096
BEGIN SELECT RAISE(ABORT,'canvas capacity'); END;
CREATE TRIGGER connection_capacity BEFORE INSERT ON connections
WHEN (SELECT count(*) FROM connections WHERE source=NEW.source)>=256
BEGIN SELECT RAISE(ABORT,'connection capacity'); END;
