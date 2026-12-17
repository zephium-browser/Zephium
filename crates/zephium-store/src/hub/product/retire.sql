INSERT OR IGNORE INTO spaces(id,name,position) SELECT DISTINCT space_id,'',512 FROM work_environments;
INSERT OR IGNORE INTO spaces(id,name,position) SELECT space,'',512 FROM areas;
UPDATE spaces SET context=coalesce((SELECT body ->> '$.rules.text' FROM areas WHERE space=spaces.id),'');
UPDATE areas SET body=json_remove(body,'$.rules.text');
ALTER TABLE areas RENAME TO space_settings;
DROP TABLE focus;
DROP TABLE items;
DROP TABLE moment_contacts;
DROP TABLE desk_moments;
DROP TABLE desk_threads;
CREATE TABLE frames (
    page TEXT PRIMARY KEY REFERENCES pages(id) ON DELETE CASCADE,
    name TEXT UNIQUE NOT NULL, bytes BLOB NOT NULL CHECK(length(bytes) BETWEEN 1 AND 81920),
    captured INTEGER NOT NULL, used INTEGER NOT NULL
) STRICT;
INSERT INTO frames SELECT coalesce(p.tab_id,p.id),f.name,f.bytes,f.captured,f.used
    FROM page_frames f JOIN desk_pages p ON p.id=f.page;
DROP TABLE page_frames;
DROP TABLE page_frame_usage;
DROP TABLE desk_pages;
DROP TABLE desk_searches;
DROP TABLE desk_payload_usage;
UPDATE agent_sessions SET browser_access=0;
DROP TABLE automation_runs;
DROP TABLE automation_versions;
DROP TABLE automations;
DROP TABLE work_environment_selection;
DROP TABLE work_environment_refs;
DROP TABLE work_environment_checkpoints;
DROP TABLE work_environment_commands;
DROP TRIGGER desk_fts_forget;
DROP TABLE desk_fts;
DROP TRIGGER desk_agents_capacity_insert;
DROP TRIGGER desk_agents_capacity_update;
DROP TRIGGER work_environments_capacity;
DROP TRIGGER work_environments_usage_insert;
DROP TRIGGER work_environments_usage_update;
DROP TRIGGER work_environments_usage_delete;
UPDATE work_payload_usage SET bytes=bytes-(SELECT coalesce(sum(length(CAST(body AS BLOB))+length(CAST(view AS BLOB))),0) FROM work_environments);
ALTER TABLE work_environments RENAME TO workspaces;
ALTER TABLE workspaces ADD COLUMN name TEXT NOT NULL DEFAULT '';
ALTER TABLE workspaces ADD COLUMN camera TEXT NOT NULL DEFAULT '{"x":0,"y":0,"zoom_milli":1000}';
ALTER TABLE workspaces ADD COLUMN day TEXT;
ALTER TABLE workspaces ADD COLUMN archived INTEGER NOT NULL DEFAULT 0;
ALTER TABLE workspaces ADD COLUMN seen INTEGER NOT NULL DEFAULT 0;
ALTER TABLE workspaces ADD COLUMN changed INTEGER NOT NULL DEFAULT 0;
CREATE UNIQUE INDEX one_today ON workspaces(day) WHERE day IS NOT NULL;
UPDATE workspaces SET name=body ->> '$.title', archived=(body ->> '$.lifecycle')='archived',
    camera=json_object('x',view ->> '$.x','y',view ->> '$.y','zoom_milli',view ->> '$.zoom_milli');
ALTER TABLE workspaces DROP COLUMN body;
ALTER TABLE workspaces DROP COLUMN view;
ALTER TABLE workspaces DROP COLUMN revision;
ALTER TABLE workspaces DROP COLUMN view_revision;
ALTER TABLE workspaces DROP COLUMN pictures_dropped;
ALTER TABLE workspaces DROP COLUMN indexed;
ALTER TABLE workspaces DROP COLUMN created_gen;
ALTER TABLE workspaces DROP COLUMN confirmation_gen;
ALTER TABLE workspaces DROP COLUMN content_writes;
ALTER TABLE workspaces DROP COLUMN incarnation;

CREATE VIEW task_index(id,title,state,day_due,review,context,run) AS
    SELECT id,title,status,day_due,0,task_context,0 FROM user_resources
    WHERE kind='task' AND trashed=0 AND task_unreadable=0
UNION ALL
    SELECT id,title,state,NULL,review,context,1 FROM runs
UNION ALL
    SELECT a.id,a.title,CASE
        WHEN a.attention IS NOT NULL OR a.state ->> '$.kind' IN ('needs_you','failed') THEN 'needs_you'
        WHEN a.state ->> '$.kind' IN ('working','starting','stopping') THEN 'running'
        ELSE 'done' END,NULL,0,
        json_object('owner',json_object('OutsideAgent',a.id),'workspace',a.home_desk,
            'cards',json((SELECT json_group_array(c.id) FROM cards c WHERE c.kind ->> '$.AgentSession'=a.id))),1
    FROM agent_sessions a
UNION ALL
    SELECT e.execution_id,w.objective,CASE
        WHEN e.body ->> '$.status' IN ('completed','needs_review') THEN 'done'
        WHEN e.body ->> '$.status'='cancelled' THEN 'cancelled'
        WHEN e.body ->> '$.status' IN ('approved','running','cancel_requested') THEN 'running'
        ELSE 'needs_you' END,NULL,
        e.body ->> '$.status' IN ('completed','needs_review') AND NOT EXISTS(SELECT 1 FROM reviewed_runs WHERE id=e.execution_id),
        json_object('owner','Agent','workspace',(SELECT environment_id FROM desk_agent_commands WHERE work_id=w.id),
          'cards',json((SELECT json_group_array(c.id) FROM cards c WHERE c.kind ->> '$.Objective'=w.id))),1
    FROM work_executions e JOIN works w ON w.id=e.work_id;
