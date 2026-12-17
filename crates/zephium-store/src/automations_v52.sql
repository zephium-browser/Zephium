CREATE TABLE automations (
    id TEXT PRIMARY KEY NOT NULL CHECK(length(id)=26),
    area TEXT NOT NULL CHECK(length(area)=26),
    desk TEXT NOT NULL REFERENCES work_environments(id) ON DELETE CASCADE,
    revision INTEGER NOT NULL CHECK(revision BETWEEN 1 AND 4294967295),
    body TEXT NOT NULL CHECK(json_valid(body) AND length(CAST(body AS BLOB))<=65536),
    cursor_ms INTEGER NOT NULL,
    retry_ms INTEGER NOT NULL DEFAULT 0,
    failures INTEGER NOT NULL DEFAULT 0,
    baseline TEXT CHECK(length(CAST(baseline AS BLOB))<=98304),
    digest BLOB CHECK((digest IS NULL)=(baseline IS NULL) AND (digest IS NULL OR length(digest)=32)),
    result_version INTEGER NOT NULL DEFAULT 0
) STRICT;
CREATE INDEX automations_by_area ON automations(area,id);
CREATE TRIGGER automation_close_waiting BEFORE DELETE ON automations BEGIN
    UPDATE inbox_items SET state=CASE WHEN state='open' THEN 'expired' ELSE state END,
        closed_ms=coalesce(closed_ms,CAST(unixepoch('subsec')*1000 AS INTEGER)),
        revision=revision+1,dedupe=NULL WHERE dedupe='automation-wait:'||OLD.id;
END;
CREATE TRIGGER automations_capacity BEFORE INSERT ON automations
WHEN (SELECT count(*) FROM automations)>=64
BEGIN SELECT RAISE(ABORT,'automation capacity'); END;
CREATE TABLE automation_runs (
    id TEXT PRIMARY KEY NOT NULL CHECK(length(id)=26),
    automation TEXT NOT NULL REFERENCES automations(id) ON DELETE CASCADE,
    status TEXT NOT NULL CHECK(status IN ('queued','running','done','failed','waiting_on_you','skipped')),
    body TEXT NOT NULL CHECK(json_valid(body) AND length(CAST(body AS BLOB))<=65536),
    output_version INTEGER
) STRICT;
CREATE TABLE automation_versions (
    automation TEXT NOT NULL REFERENCES automations(id) ON DELETE CASCADE,
    version INTEGER NOT NULL,
    text TEXT NOT NULL CHECK(length(CAST(text AS BLOB)) BETWEEN 1 AND 8192),
    PRIMARY KEY (automation,version)
) STRICT, WITHOUT ROWID;
CREATE INDEX automation_runs_parent ON automation_runs(automation);
CREATE UNIQUE INDEX automation_active ON automation_runs(automation) WHERE status IN ('queued','running');
CREATE TRIGGER automation_run_retention AFTER INSERT ON automation_runs BEGIN
    DELETE FROM automation_runs WHERE rowid IN (SELECT rowid FROM automation_runs
        WHERE automation=NEW.automation ORDER BY rowid DESC LIMIT -1 OFFSET 200);
    DELETE FROM automation_versions WHERE automation=NEW.automation
        AND version!=(SELECT result_version FROM automations WHERE id=NEW.automation)
        AND version NOT IN (SELECT output_version FROM automation_runs WHERE automation=NEW.automation AND output_version IS NOT NULL);
END;
