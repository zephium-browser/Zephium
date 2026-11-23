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

CREATE TRIGGER desk_objective_changed AFTER UPDATE OF objective_revision,objective ON works
WHEN NEW.objective_revision!=OLD.objective_revision OR NEW.objective!=OLD.objective
BEGIN
    SELECT CASE WHEN EXISTS(
        SELECT 1 FROM work_environment_refs r JOIN work_environments e ON e.id=r.environment_id
        WHERE r.kind='objective' AND r.target=NEW.id AND e.content_writes>=9223372036854775807-e.revision
    ) THEN RAISE(ABORT,'Desk confirmation capacity') END;
    UPDATE work_environments SET content_writes=content_writes+1
    WHERE id IN (SELECT environment_id FROM work_environment_refs WHERE kind='objective' AND target=NEW.id);
END;
