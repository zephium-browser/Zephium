-- The old unique column becomes a space-qualified lookup key.
ALTER TABLE workflows RENAME COLUMN command TO command_key;
ALTER TABLE workflows ADD COLUMN space TEXT REFERENCES spaces(id);
UPDATE workflows SET space=coalesce(
    (SELECT ws.space_id FROM runs r JOIN workspaces ws ON ws.id=r.context ->> '$.workspace'
     WHERE r.workflow=workflows.id ORDER BY r.started DESC,r.id DESC LIMIT 1),
    (SELECT id FROM spaces WHERE removed=0 ORDER BY position,id LIMIT 1)
);
UPDATE workflows SET command_key=space||':'||command_key WHERE space IS NOT NULL;
CREATE TRIGGER claim_imported_workflows AFTER INSERT ON spaces BEGIN
    UPDATE workflows SET space=NEW.id,command_key=NEW.id||':'||command_key WHERE space IS NULL;
END;
CREATE TABLE workflow_pictures (
    picture TEXT NOT NULL, workflow TEXT NOT NULL REFERENCES workflows(id),
    PRIMARY KEY (picture,workflow)
) STRICT, WITHOUT ROWID;
INSERT OR IGNORE INTO workflow_pictures
    SELECT j.value ->> '$.picture',r.workflow FROM runs r,json_each(r.result,'$.pieces') j
    WHERE r.workflow IS NOT NULL;
PRAGMA user_version=59;
