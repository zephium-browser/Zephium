-- Desks: the durable Work environment grows its searches, pages and pictures.
-- `work_environment_refs` is derived from each body and decides every deletion.
DROP TRIGGER work_environments_capacity;
CREATE TRIGGER work_environments_capacity BEFORE INSERT ON work_environments
WHEN (SELECT count(*) FROM work_environments)>=2048
BEGIN SELECT RAISE(ABORT,'Work environment capacity'); END;
ALTER TABLE work_environments ADD COLUMN created_ms INTEGER NOT NULL DEFAULT 0 CHECK(created_ms>=0);
ALTER TABLE work_environments ADD COLUMN opened_ms INTEGER NOT NULL DEFAULT 0 CHECK(opened_ms>=0);
ALTER TABLE work_environments ADD COLUMN pictures_dropped INTEGER NOT NULL DEFAULT 0 CHECK(pictures_dropped IN (0,1));
-- 0: the body could not be read at upgrade, so its references are unknown.
ALTER TABLE work_environments ADD COLUMN indexed INTEGER NOT NULL DEFAULT 1 CHECK(indexed IN (0,1));
CREATE INDEX work_environments_opened ON work_environments(space_id,opened_ms,id);
CREATE TABLE work_environment_refs (
    environment_id TEXT NOT NULL REFERENCES work_environments(id) ON DELETE CASCADE,
    kind TEXT NOT NULL CHECK(kind IN ('objective','resource','search','browser')),
    target TEXT NOT NULL CHECK(length(target) BETWEEN 16 AND 26),
    PRIMARY KEY(environment_id,kind,target)
) STRICT, WITHOUT ROWID;
CREATE INDEX work_environment_refs_target ON work_environment_refs(kind,target);
CREATE TABLE desk_payload_usage (
    id INTEGER PRIMARY KEY CHECK(id=1),
    bytes INTEGER NOT NULL CONSTRAINT desk_payload_budget CHECK(bytes BETWEEN 0 AND 67108864)
) STRICT;
INSERT INTO desk_payload_usage(id,bytes) VALUES (1,0);
CREATE TABLE desk_searches (
    id TEXT PRIMARY KEY NOT NULL CHECK(length(id)=16 AND id NOT GLOB '*[^0-9a-f]*' AND id!='0000000000000000'),
    environment_id TEXT NOT NULL REFERENCES work_environments(id) ON DELETE CASCADE,
    text TEXT NOT NULL CHECK(length(CAST(text AS BLOB)) BETWEEN 1 AND 2048),
    kind TEXT NOT NULL CHECK(kind IN ('place','compare','other','address')),
    engine TEXT NOT NULL CHECK(length(CAST(engine AS BLOB)) BETWEEN 1 AND 16),
    asked_ms INTEGER NOT NULL CHECK(asked_ms>=0),
    body TEXT NOT NULL CHECK(length(CAST(body AS BLOB)) BETWEEN 1 AND 65536 AND json_valid(body)),
    UNIQUE(environment_id,id)
) STRICT;
CREATE INDEX desk_searches_asked ON desk_searches(environment_id,asked_ms);
CREATE TRIGGER desk_searches_capacity BEFORE INSERT ON desk_searches
WHEN (SELECT count(*) FROM desk_searches WHERE environment_id=NEW.environment_id)>=32
BEGIN SELECT RAISE(ABORT,'Desk search capacity'); END;
CREATE TRIGGER desk_searches_usage_insert AFTER INSERT ON desk_searches BEGIN
    UPDATE desk_payload_usage SET bytes=bytes+length(CAST(NEW.text AS BLOB))+length(CAST(NEW.body AS BLOB)) WHERE id=1;
    SELECT CASE WHEN changes()!=1 THEN RAISE(ABORT,'missing desk payload accounting') END;
END;
CREATE TRIGGER desk_searches_usage_update AFTER UPDATE ON desk_searches BEGIN
    UPDATE desk_payload_usage SET bytes=bytes-length(CAST(OLD.text AS BLOB))-length(CAST(OLD.body AS BLOB))+length(CAST(NEW.text AS BLOB))+length(CAST(NEW.body AS BLOB)) WHERE id=1;
    SELECT CASE WHEN changes()!=1 THEN RAISE(ABORT,'missing desk payload accounting') END;
END;
CREATE TRIGGER desk_searches_usage_delete AFTER DELETE ON desk_searches BEGIN
    UPDATE desk_payload_usage SET bytes=bytes-length(CAST(OLD.text AS BLOB))-length(CAST(OLD.body AS BLOB)) WHERE id=1;
    SELECT CASE WHEN changes()!=1 THEN RAISE(ABORT,'missing desk payload accounting') END;
END;
CREATE TABLE desk_pages (
    id TEXT PRIMARY KEY NOT NULL CHECK(length(id)=26),
    environment_id TEXT NOT NULL REFERENCES work_environments(id) ON DELETE CASCADE,
    search_id TEXT,
    parent_id TEXT,
    row_slot INTEGER CHECK(row_slot IS NULL OR row_slot BETWEEN 0 AND 255),
    row_entry TEXT CHECK(row_entry IS NULL OR length(CAST(row_entry AS BLOB)) BETWEEN 1 AND 64),
    tab_id TEXT CHECK(tab_id IS NULL OR length(tab_id)=26),
    url TEXT NOT NULL CHECK(length(CAST(url AS BLOB)) BETWEEN 1 AND 8192),
    title TEXT NOT NULL CHECK(length(CAST(title AS BLOB))<=1024),
    host TEXT NOT NULL CHECK(length(CAST(host AS BLOB))<=253),
    opened_ms INTEGER NOT NULL CHECK(opened_ms>=0),
    closed_ms INTEGER CHECK(closed_ms IS NULL OR closed_ms>=opened_ms),
    CHECK((row_slot IS NULL)=(row_entry IS NULL)),
    CHECK(row_slot IS NULL OR search_id IS NOT NULL),
    CHECK(parent_id IS NULL OR parent_id!=id),
    UNIQUE(environment_id,id),
    FOREIGN KEY(environment_id,search_id) REFERENCES desk_searches(environment_id,id),
    FOREIGN KEY(environment_id,parent_id) REFERENCES desk_pages(environment_id,id)
) STRICT;
CREATE UNIQUE INDEX desk_pages_tab ON desk_pages(tab_id) WHERE tab_id IS NOT NULL;
CREATE INDEX desk_pages_opened ON desk_pages(environment_id,opened_ms);
CREATE INDEX desk_pages_search ON desk_pages(environment_id,search_id);
CREATE INDEX desk_pages_parent ON desk_pages(environment_id,parent_id);
CREATE TRIGGER desk_pages_capacity BEFORE INSERT ON desk_pages
WHEN (SELECT count(*) FROM desk_pages WHERE environment_id=NEW.environment_id)>=256
BEGIN SELECT RAISE(ABORT,'Desk page capacity'); END;
CREATE TRIGGER desk_pages_usage_insert AFTER INSERT ON desk_pages BEGIN
    UPDATE desk_payload_usage SET bytes=bytes+length(CAST(NEW.url AS BLOB))+length(CAST(NEW.title AS BLOB))+length(CAST(NEW.host AS BLOB)) WHERE id=1;
    SELECT CASE WHEN changes()!=1 THEN RAISE(ABORT,'missing desk payload accounting') END;
END;
CREATE TRIGGER desk_pages_usage_update AFTER UPDATE ON desk_pages BEGIN
    UPDATE desk_payload_usage SET bytes=bytes-length(CAST(OLD.url AS BLOB))-length(CAST(OLD.title AS BLOB))-length(CAST(OLD.host AS BLOB))+length(CAST(NEW.url AS BLOB))+length(CAST(NEW.title AS BLOB))+length(CAST(NEW.host AS BLOB)) WHERE id=1;
    SELECT CASE WHEN changes()!=1 THEN RAISE(ABORT,'missing desk payload accounting') END;
END;
CREATE TRIGGER desk_pages_usage_delete AFTER DELETE ON desk_pages BEGIN
    UPDATE desk_payload_usage SET bytes=bytes-length(CAST(OLD.url AS BLOB))-length(CAST(OLD.title AS BLOB))-length(CAST(OLD.host AS BLOB)) WHERE id=1;
    SELECT CASE WHEN changes()!=1 THEN RAISE(ABORT,'missing desk payload accounting') END;
END;
-- Rows only; the bytes live in desk-pictures/<profile>/<desk>/<name>.<ext>.
CREATE TABLE desk_pictures (
    environment_id TEXT NOT NULL REFERENCES work_environments(id) ON DELETE CASCADE,
    name TEXT NOT NULL CHECK(length(name)=32 AND name NOT GLOB '*[^0-9a-f]*'),
    node TEXT NOT NULL CHECK(length(CAST(node AS BLOB)) BETWEEN 1 AND 512),
    mime TEXT NOT NULL CHECK(mime IN ('image/jpeg','image/png')),
    bytes INTEGER NOT NULL CHECK(bytes BETWEEN 1 AND 1048576),
    seen_ms INTEGER NOT NULL CHECK(seen_ms>=0),
    PRIMARY KEY(environment_id,name)
) STRICT, WITHOUT ROWID;
CREATE INDEX desk_pictures_seen ON desk_pictures(seen_ms,environment_id,name);
-- Committed erasures whose files or Work record media are not yet removed.
CREATE TABLE desk_erasure (
    environment_id TEXT PRIMARY KEY NOT NULL CHECK(length(environment_id)=26),
    recorded_ms INTEGER NOT NULL CHECK(recorded_ms>=0),
    files_done INTEGER NOT NULL CHECK(files_done IN (0,1)),
    works_done INTEGER NOT NULL CHECK(works_done IN (0,1))
) STRICT, WITHOUT ROWID;
CREATE TRIGGER desk_erasure_capacity BEFORE INSERT ON desk_erasure
WHEN (SELECT count(*) FROM desk_erasure)>=4096
BEGIN SELECT RAISE(ABORT,'Desk erasure capacity'); END;
CREATE TABLE desk_erasure_works (
    environment_id TEXT NOT NULL REFERENCES desk_erasure(environment_id) ON DELETE CASCADE,
    work_id TEXT NOT NULL CHECK(length(work_id)=26),
    PRIMARY KEY(environment_id,work_id)
) STRICT, WITHOUT ROWID;
CREATE VIRTUAL TABLE desk_fts USING fts5(environment UNINDEXED, text, tokenize='unicode61 remove_diacritics 2', prefix='2 3');
INSERT INTO desk_fts(desk_fts, rank) VALUES ('secure-delete', 1);
CREATE TRIGGER desk_fts_forget AFTER DELETE ON work_environments BEGIN
    DELETE FROM desk_fts WHERE environment=OLD.id;
END;
