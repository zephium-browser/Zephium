ALTER TABLE automations ADD COLUMN grant_hash BLOB CHECK(grant_hash IS NULL OR length(grant_hash)=32);
ALTER TABLE automations ADD COLUMN result_grant BLOB CHECK(result_grant IS NULL OR length(result_grant)=32);
ALTER TABLE automation_versions ADD COLUMN data TEXT CHECK(data IS NULL OR (json_valid(data) AND length(CAST(data AS BLOB)) <= 8192));
UPDATE automations SET body=json_set(body,'$.draft.enabled',json('false')) WHERE json_extract(body,'$.draft.enabled')=1;
UPDATE automation_runs SET status='failed',body=json_set(body,'$.status','failed','$.error','interrupted','$.summary',json_object('kind','refused','reason','interrupted'),'$.finished_at',CAST(max(unixepoch('subsec')*1000,CAST(json_extract(body,'$.started_at') AS INTEGER)) AS INTEGER)||'')
WHERE status IN ('queued','running','waiting_on_you');
UPDATE inbox_items SET state='expired',closed_ms=CAST(unixepoch('subsec')*1000 AS INTEGER),revision=revision+1,dedupe=NULL WHERE state='open' AND dedupe LIKE 'automation-wait:%';

ALTER TABLE automation_runs RENAME TO automation_runs_v52;
CREATE TABLE automation_runs (
    id TEXT PRIMARY KEY NOT NULL CHECK(length(id)=26),
    automation TEXT NOT NULL REFERENCES automations(id) ON DELETE CASCADE,
    status TEXT NOT NULL CHECK(status IN ('queued','running','done','failed','waiting_on_you','skipped','cancelled')),
    body TEXT NOT NULL CHECK(json_valid(body) AND length(CAST(body AS BLOB))<=65536),
    output_version INTEGER,
    pages INTEGER NOT NULL DEFAULT 0 CHECK(pages BETWEEN 0 AND 8),
    remaining_ms INTEGER NOT NULL DEFAULT 120000 CHECK(remaining_ms BETWEEN 0 AND 120000),
    pending TEXT CHECK(pending IS NULL OR (json_valid(pending) AND length(CAST(pending AS BLOB)) <= 8192))
) STRICT;
INSERT INTO automation_runs(rowid,id,automation,status,body,output_version)
SELECT rowid,id,automation,status,body,output_version FROM automation_runs_v52;
DROP TABLE automation_runs_v52;
CREATE INDEX automation_runs_parent ON automation_runs(automation);
CREATE UNIQUE INDEX automation_active ON automation_runs(automation) WHERE status IN ('queued','running','waiting_on_you');
CREATE TRIGGER automation_run_retention AFTER INSERT ON automation_runs BEGIN
    DELETE FROM automation_runs WHERE rowid IN (SELECT rowid FROM automation_runs
        WHERE automation=NEW.automation ORDER BY rowid DESC LIMIT -1 OFFSET 200);
    DELETE FROM automation_versions WHERE automation=NEW.automation
        AND version!=(SELECT result_version FROM automations WHERE id=NEW.automation)
        AND version NOT IN (SELECT output_version FROM automation_runs WHERE automation=NEW.automation AND output_version IS NOT NULL);
END;
