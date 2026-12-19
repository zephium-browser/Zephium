ALTER TABLE workspaces ADD COLUMN last_visit_ms INTEGER;
CREATE INDEX workspace_visits ON workspaces(last_visit_ms DESC,id)
    WHERE removed=0 AND archived=0 AND last_visit_ms IS NOT NULL;
-- Product revision orders events even when the wall clock moves backwards.
CREATE INDEX unseen_runs ON runs(changed DESC,id DESC) WHERE state='done' AND review=1;
CREATE INDEX waiting_runs ON runs(changed DESC,id DESC) WHERE state='needs_you';
CREATE INDEX other_runs ON runs(id DESC) WHERE review=0 AND state<>'needs_you';

-- Before v63 an agent saved its answer only in the checkpoint. Extract
-- the heading and a placed image once, never read evidence on feed refresh.
UPDATE runs AS r SET result=(
    SELECT json_object('pieces',json_array(),'summary',coalesce((
        SELECT substr(b.value ->> '$.part.title',1,240)
        FROM json_each(CAST(k.body AS TEXT),'$.answer.blocks') b
        WHERE b.type='object' AND json_type(b.value,'$.part.title')='text'
            AND trim(b.value ->> '$.part.title')<>'' LIMIT 1
    ),r.title),'picture',(
        SELECT c.kind ->> '$.Image'
        FROM json_each(CAST(k.body AS TEXT),'$.answer.blocks') b
        JOIN cards c ON c.id=json_extract(CAST(k.body AS TEXT),
            printf('$.sources[%d].card',max(0,(b.value ->> '$.part.source')-1)))
        JOIN placements p ON p.card=c.id AND p.workspace=k.workspace AND p.removed=0
        WHERE b.type='object' AND b.value ->> '$.part.kind'='image'
            AND b.value ->> '$.part.source' BETWEEN 1 AND 32
            AND c.kind ->> '$.Image' IS NOT NULL LIMIT 1
    ))
    FROM run_checkpoints k
    WHERE k.run=r.id AND k.workspace=r.context ->> '$.workspace'
        AND CASE WHEN json_valid(CAST(k.body AS TEXT)) THEN
            CAST(k.body AS TEXT) ->> '$.version'=1
            AND CAST(k.body AS TEXT) ->> '$.key.run'=k.run
            AND CAST(k.body AS TEXT) ->> '$.key.space'=k.space
            AND CAST(k.body AS TEXT) ->> '$.key.workspace'=k.workspace
            AND CAST(k.body AS TEXT) ->> '$.key.profile'=(SELECT profile FROM product)
        END
) WHERE r.state='done' AND r.review=1 AND r.result IS NULL AND r.workflow IS NULL;

-- Keep the imported session and execution projections available without
-- walking every run to assemble the ordinary task list.
DROP VIEW task_index;
CREATE VIEW other_tasks(id,title,state,day_due,review,context,run) AS
    SELECT id,title,status,day_due,0,task_context,0 FROM user_resources
    WHERE kind='task' AND trashed=0 AND task_unreadable=0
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

CREATE VIEW task_index AS
    SELECT * FROM other_tasks
UNION ALL
    SELECT id,title,state,NULL,review,context,1 FROM runs;
PRAGMA user_version=63;
