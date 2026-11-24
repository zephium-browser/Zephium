ALTER TABLE work_environments ADD COLUMN confirmation_gen INTEGER CHECK(confirmation_gen IS NULL OR confirmation_gen>=0);
ALTER TABLE works ADD COLUMN legacy_frame_custody INTEGER NOT NULL DEFAULT 0 CHECK(legacy_frame_custody IN (0,1));

DROP TRIGGER desk_erasure_capacity;
CREATE TRIGGER desk_erasure_capacity BEFORE INSERT ON desk_erasure
WHEN NOT EXISTS(SELECT 1 FROM desk_erasure WHERE environment_id=NEW.environment_id)
 AND (SELECT count(*) FROM desk_erasure)>=4096
BEGIN SELECT RAISE(ABORT,'Desk erasure capacity'); END;

DROP TRIGGER desk_pages_usage_insert;
DROP TRIGGER desk_pages_usage_update;
DROP TRIGGER desk_pages_usage_delete;
DROP TRIGGER desk_searches_usage_insert;
DROP TRIGGER desk_searches_usage_update;
DROP TRIGGER desk_searches_usage_delete;
DROP TABLE desk_payload_usage;
CREATE TABLE desk_payload_usage (
    id INTEGER PRIMARY KEY CHECK(id=1),
    bytes INTEGER NOT NULL CHECK(bytes>=0)
) STRICT;
INSERT INTO desk_payload_usage(id,bytes) VALUES (1,0);

CREATE TRIGGER desk_pages_usage_insert AFTER INSERT ON desk_pages BEGIN
    UPDATE desk_payload_usage SET bytes=bytes+length(CAST(NEW.url AS BLOB))+length(CAST(NEW.title AS BLOB))+length(CAST(NEW.host AS BLOB))+coalesce(length(CAST(NEW.row_entry AS BLOB)),0) WHERE id=1;
    SELECT CASE WHEN changes()!=1 THEN RAISE(ABORT,'missing desk payload accounting') END;
END;
CREATE TRIGGER desk_pages_usage_update AFTER UPDATE OF url,title,host,row_entry ON desk_pages BEGIN
    UPDATE desk_payload_usage SET bytes=bytes-length(CAST(OLD.url AS BLOB))-length(CAST(OLD.title AS BLOB))-length(CAST(OLD.host AS BLOB))-coalesce(length(CAST(OLD.row_entry AS BLOB)),0)+length(CAST(NEW.url AS BLOB))+length(CAST(NEW.title AS BLOB))+length(CAST(NEW.host AS BLOB))+coalesce(length(CAST(NEW.row_entry AS BLOB)),0) WHERE id=1;
    SELECT CASE WHEN changes()!=1 THEN RAISE(ABORT,'missing desk payload accounting') END;
END;
CREATE TRIGGER desk_pages_usage_delete AFTER DELETE ON desk_pages BEGIN
    UPDATE desk_payload_usage SET bytes=bytes-length(CAST(OLD.url AS BLOB))-length(CAST(OLD.title AS BLOB))-length(CAST(OLD.host AS BLOB))-coalesce(length(CAST(OLD.row_entry AS BLOB)),0) WHERE id=1;
    SELECT CASE WHEN changes()!=1 THEN RAISE(ABORT,'missing desk payload accounting') END;
END;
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

ALTER TABLE work_environments ADD COLUMN incarnation TEXT CHECK(incarnation IS NULL OR length(CAST(incarnation AS BLOB))=26);

CREATE TABLE desk_fetched_cleanup (
    resource_id TEXT PRIMARY KEY REFERENCES user_resources(id) ON DELETE CASCADE,
    environment_id TEXT NOT NULL REFERENCES desk_erasure(environment_id) ON DELETE RESTRICT
) STRICT, WITHOUT ROWID;

CREATE INDEX desk_resource_receipts ON user_resource_receipts(resource_id, request_id);
ALTER TABLE user_resources ADD COLUMN unsigned_history_unknown INTEGER NOT NULL DEFAULT 0 CHECK(unsigned_history_unknown IN (0,1));

CREATE TRIGGER desk_fetched_confirmation_delete AFTER DELETE ON desk_fetched_cleanup BEGIN
    DELETE FROM settings WHERE key='desk_fetched_confirmation-'||OLD.resource_id;
END;

CREATE TABLE desk_held_cleanup (
    raw_id BLOB PRIMARY KEY,
    reason INTEGER NOT NULL CHECK(reason IN (0,1))
) STRICT, WITHOUT ROWID;
CREATE TRIGGER desk_held_cleanup_capacity BEFORE INSERT ON desk_held_cleanup
WHEN NOT EXISTS(SELECT 1 FROM desk_held_cleanup WHERE raw_id=NEW.raw_id)
 AND (SELECT count(*) FROM desk_held_cleanup)>=4096
BEGIN SELECT RAISE(ABORT,'Held desk cleanup capacity'); END;

CREATE TABLE desk_protected_erasure (
    environment_id TEXT NOT NULL,
    work_id TEXT NOT NULL,
    PRIMARY KEY(environment_id,work_id),
    FOREIGN KEY(environment_id,work_id) REFERENCES desk_erasure_works(environment_id,work_id) ON DELETE CASCADE
) STRICT, WITHOUT ROWID;

CREATE TRIGGER desk_record_media_confirmation_delete AFTER DELETE ON desk_erasure_works BEGIN
    DELETE FROM settings WHERE key='desk_record_media_confirmation-'||OLD.environment_id||'-'||OLD.work_id;
END;

CREATE TABLE desk_record_media_cleanup (
    work_id TEXT PRIMARY KEY CHECK(length(CAST(work_id AS BLOB))=26),
    protected_media INTEGER NOT NULL CHECK(protected_media IN (0,1))
) STRICT, WITHOUT ROWID;
CREATE TRIGGER desk_record_media_cleanup_capacity BEFORE INSERT ON desk_record_media_cleanup
WHEN NOT EXISTS(SELECT 1 FROM desk_record_media_cleanup WHERE work_id=NEW.work_id)
 AND (SELECT count(*) FROM desk_record_media_cleanup)>=4096
BEGIN SELECT RAISE(ABORT,'Record media cleanup capacity'); END;
