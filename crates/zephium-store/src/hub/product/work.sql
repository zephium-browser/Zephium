CREATE TABLE assignments (
 task TEXT PRIMARY KEY, workspace TEXT NOT NULL, token TEXT NOT NULL UNIQUE,
 spec TEXT NOT NULL CHECK(json_valid(spec)), deps TEXT NOT NULL CHECK(json_valid(deps)),
 state TEXT NOT NULL, line TEXT NOT NULL, at_ms INTEGER NOT NULL,
 batch INTEGER NOT NULL, position INTEGER NOT NULL, run TEXT UNIQUE,
 due INTEGER, client TEXT, lease INTEGER
) STRICT, WITHOUT ROWID;
CREATE INDEX work_queue ON assignments(state,batch,position);
CREATE INDEX work_place ON assignments(workspace,batch,position);
CREATE INDEX work_due ON assignments(due) WHERE state='planned';
CREATE TABLE remote_work (run TEXT PRIMARY KEY, client TEXT NOT NULL, lease INTEGER, line TEXT NOT NULL, updated INTEGER NOT NULL) STRICT, WITHOUT ROWID;
CREATE UNIQUE INDEX remote_active ON remote_work(client) WHERE lease IS NOT NULL;
CREATE INDEX remote_lease ON remote_work(lease) WHERE lease IS NOT NULL;
CREATE TABLE stop_requests (run TEXT PRIMARY KEY, workspace TEXT NOT NULL, space TEXT NOT NULL, workflow TEXT) STRICT, WITHOUT ROWID;
CREATE INDEX work_lease ON assignments(lease) WHERE lease IS NOT NULL;
CREATE TABLE work_limit (id INTEGER PRIMARY KEY CHECK(id=1), slots INTEGER NOT NULL CHECK(slots BETWEEN 1 AND 16)) STRICT;
INSERT INTO work_limit VALUES(1,3);
CREATE TABLE planner_events (
 seq INTEGER PRIMARY KEY, workspace TEXT NOT NULL, source TEXT NOT NULL,
 state TEXT NOT NULL, line TEXT NOT NULL, at_ms INTEGER NOT NULL
) STRICT;
CREATE INDEX work_recent ON planner_events(workspace,at_ms DESC,seq DESC);
CREATE INDEX work_since ON planner_events(at_ms DESC,seq DESC);
CREATE INDEX run_time ON runs(started);
CREATE INDEX run_end ON runs(finished,started);
CREATE INDEX run_long ON runs(finished,started) WHERE finished-started>86400000;
CREATE INDEX run_active ON runs(context->>'$.workspace',state,started) WHERE state IN ('running','waiting','needs_you') OR review=1;
CREATE INDEX run_place ON runs(context->>'$.workspace',state,started);
CREATE INDEX work_tasks ON user_resources(task_context->>'$.workspace',status,task_changed) WHERE kind='task' AND trashed=0;
CREATE INDEX work_days ON user_resources(coalesce(due_date,task_deadline),due_time) WHERE kind='task' AND trashed=0;
-- Older versions allowed more than one pointer to a run. Keep the latest.
UPDATE user_resources SET task_run=NULL WHERE id IN (
 SELECT id FROM (SELECT id,row_number() OVER(PARTITION BY task_run ORDER BY task_changed DESC,id) AS n
 FROM user_resources WHERE task_run IS NOT NULL) WHERE n>1);
CREATE UNIQUE INDEX one_task_per_run ON user_resources(task_run) WHERE task_run IS NOT NULL;
INSERT INTO assignments
 SELECT u.id,r.context->>'$.workspace',u.id,
 '{"doer":"Zephium","review":true,"start_ms":null}','[]',
 CASE WHEN u.status='done' THEN 'done' WHEN r.state='done' THEN 'review'
 WHEN r.state='cancelled' THEN 'failed' ELSE 'paused' END,
 substr(coalesce(r.result->>'$.summary',r.title),1,240),coalesce(r.finished,r.started),0,0,r.id,NULL,NULL,NULL
 FROM user_resources u JOIN runs r ON r.id=u.task_run
 WHERE u.kind='task' AND u.trashed=0 AND r.context->>'$.workspace' IS NOT NULL;
PRAGMA user_version=69;
