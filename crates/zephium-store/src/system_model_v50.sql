ALTER TABLE user_resource_receipts ADD COLUMN batch_ids TEXT
    CHECK(batch_ids IS NULL OR (json_valid(batch_ids) AND json_array_length(batch_ids) BETWEEN 1 AND 20 AND length(batch_ids)<=600));

CREATE TABLE areas (
  space TEXT PRIMARY KEY NOT NULL CHECK(length(space)=26),
  revision INTEGER NOT NULL CHECK(revision>0),
  body TEXT NOT NULL CHECK(json_valid(body) AND length(CAST(body AS BLOB))<=65536),  -- AreaSettings minus space/revision
  updated_ms INTEGER NOT NULL
) STRICT, WITHOUT ROWID;
CREATE TRIGGER areas_capacity BEFORE INSERT ON areas WHEN (SELECT count(*) FROM areas)>=128 AND NOT EXISTS(SELECT 1 FROM areas WHERE space=NEW.space)
BEGIN SELECT RAISE(ABORT,'area capacity'); END;

ALTER TABLE task_lists RENAME TO projects;
ALTER TABLE projects ADD COLUMN area TEXT CHECK(area IS NULL OR length(area)=26);
ALTER TABLE projects ADD COLUMN goal TEXT NOT NULL DEFAULT '' CHECK(length(CAST(goal AS BLOB))<=1024);
ALTER TABLE projects ADD COLUMN state TEXT NOT NULL DEFAULT 'active' CHECK(state IN ('planned','active','paused','done'));
ALTER TABLE projects ADD COLUMN start_date TEXT;  ALTER TABLE projects ADD COLUMN target_date TEXT;
ALTER TABLE projects ADD COLUMN sort_key TEXT;
ALTER TABLE projects ADD COLUMN created_ms INTEGER NOT NULL DEFAULT 0;  ALTER TABLE projects ADD COLUMN updated_ms INTEGER NOT NULL DEFAULT 0;
ALTER TABLE task_list_receipts RENAME TO project_receipts;
ALTER TABLE project_receipts RENAME COLUMN list_id TO project_id;
CREATE INDEX projects_area ON projects(area,deleted,state);
CREATE TRIGGER projects_capacity BEFORE INSERT ON projects WHEN (SELECT count(*) FROM projects)>=512
BEGIN SELECT RAISE(ABORT,'project capacity'); END;

ALTER TABLE user_resources RENAME COLUMN task_list TO task_project;
ALTER TABLE user_resources RENAME COLUMN assignee TO task_owner;
ALTER TABLE user_resources ADD COLUMN task_agent TEXT CHECK(task_agent IS NULL OR (json_valid(task_agent) AND length(CAST(task_agent AS BLOB))<=2048));
ALTER TABLE user_resources ADD COLUMN task_has_reminders INTEGER NOT NULL DEFAULT 0 CHECK(task_has_reminders IN (0,1));
ALTER TABLE user_resources ADD COLUMN task_unreadable INTEGER NOT NULL DEFAULT 0 CHECK(task_unreadable IN (0,1));
ALTER TABLE user_resources ADD COLUMN task_area TEXT CHECK(task_area IS NULL OR length(task_area)=26);
ALTER TABLE user_resources ADD COLUMN task_next TEXT CHECK(task_next IS NULL OR length(CAST(task_next AS BLOB))<=1200);
ALTER TABLE user_resources ADD COLUMN task_repeat INTEGER NOT NULL DEFAULT 0 CHECK(task_repeat IN (0,1));
ALTER TABLE user_resources ADD COLUMN task_pickup_ms INTEGER;
ALTER TABLE user_resources ADD COLUMN pickup_request TEXT CHECK(pickup_request IS NULL OR length(pickup_request) BETWEEN 16 AND 128);
ALTER TABLE user_resources ADD COLUMN pickup_resume TEXT CHECK(pickup_resume IS NULL OR length(pickup_resume)=26);
ALTER TABLE user_resources ADD COLUMN pickup_claim TEXT CHECK(pickup_claim IS NULL OR length(pickup_claim)=26);
ALTER TABLE user_resources ADD COLUMN pickup_retries INTEGER NOT NULL DEFAULT 0 CHECK(pickup_retries BETWEEN 0 AND 10);
ALTER TABLE user_resources ADD COLUMN stop_request TEXT CHECK(stop_request IS NULL OR (json_valid(stop_request) AND length(CAST(stop_request AS BLOB))<=524288));
ALTER TABLE user_resource_receipts ADD COLUMN operation_applied INTEGER CHECK(operation_applied IN (0,1));
ALTER TABLE user_resource_receipts ADD COLUMN operation_pending INTEGER NOT NULL DEFAULT 0 CHECK(operation_pending IN (0,1));
CREATE INDEX task_operation_settlements ON user_resource_receipts(request_id) WHERE operation_pending=1;
CREATE TRIGGER task_pickup_settled AFTER UPDATE OF task_pickup_ms,pickup_claim,pickup_request ON user_resources
WHEN OLD.pickup_request IS NOT NULL AND (NEW.pickup_request IS NOT OLD.pickup_request OR
     ((OLD.task_pickup_ms IS NOT NULL OR OLD.pickup_claim IS NOT NULL) AND NEW.task_pickup_ms IS NULL AND NEW.pickup_claim IS NULL))
BEGIN
    UPDATE user_resource_receipts SET revision=NEW.revision,operation_pending=1,operation_applied=(NEW.status='running' AND NEW.trashed=0)
    WHERE request_id=OLD.pickup_request;
END;
CREATE INDEX user_tasks_claimed ON user_resources(id) WHERE pickup_claim IS NOT NULL;
CREATE INDEX user_tasks_stopping ON user_resources(id) WHERE stop_request IS NOT NULL;
ALTER TABLE user_resources ADD COLUMN task_reminder_ms INTEGER;
ALTER TABLE user_resources ADD COLUMN task_done_by TEXT CHECK(task_done_by IS NULL OR task_done_by IN ('you','agent','github'));
UPDATE user_resources SET
  status = CASE WHEN status='done' THEN 'done' WHEN task_inbox=1 THEN 'inbox' WHEN status='blocked' THEN 'waiting' ELSE 'ready' END,
  task_owner = CASE WHEN task_owner='agent' THEN 'agent' ELSE 'you' END
WHERE kind='task';

CREATE TEMP TABLE task_homes_v49 AS
SELECT e.space_id, e.id AS desk, a.key AS position,
       json_extract(a.value,'$.task') AS task, json_extract(a.value,'$.id') AS desk_area
FROM work_environments e, json_each(CASE WHEN json_valid(e.body) THEN e.body ELSE '{}' END,'$.areas') a
WHERE a.type='object' AND length(json_extract(a.value,'$.task'))=26;
CREATE INDEX temp.task_homes_by_task ON task_homes_v49(task,desk,position);
CREATE INDEX temp.task_homes_by_area ON task_homes_v49(space_id,desk_area,desk,position);
UPDATE user_resources SET task_area=(
    SELECT space_id FROM task_homes_v49 WHERE task=user_resources.id ORDER BY desk,position LIMIT 1)
WHERE kind='task' AND status!='inbox';
CREATE INDEX user_tasks_home ON user_resources(kind,trashed,completed,task_area,task_project,status);
CREATE INDEX user_tasks_pickup ON user_resources(task_pickup_ms) WHERE task_pickup_ms IS NOT NULL;
CREATE INDEX user_tasks_reminder ON user_resources(task_reminder_ms) WHERE task_reminder_ms IS NOT NULL;

CREATE TABLE task_activity (
  id INTEGER PRIMARY KEY,
  task TEXT NOT NULL CHECK(length(task)=26),
  at_ms INTEGER NOT NULL,
  actor TEXT NOT NULL CHECK(actor IN ('you','agent','github','system')),
  actor_ref TEXT CHECK(actor_ref IS NULL OR length(CAST(actor_ref AS BLOB))<=128),
  kind TEXT NOT NULL CHECK(length(kind) BETWEEN 1 AND 24),
  body TEXT NOT NULL CHECK(json_valid(body) AND length(CAST(body AS BLOB))<=8192),
  dedupe TEXT UNIQUE CHECK(dedupe IS NULL OR length(CAST(dedupe AS BLOB))<=128)
) STRICT;
CREATE INDEX task_activity_task ON task_activity(task,at_ms DESC,id DESC);
CREATE TABLE task_activity_usage (id INTEGER PRIMARY KEY CHECK(id=1),
  bytes INTEGER NOT NULL CONSTRAINT task_activity_budget CHECK(bytes BETWEEN 0 AND 67108864)) STRICT;
INSERT INTO task_activity_usage VALUES(1,0);

CREATE TABLE task_links (
  task TEXT NOT NULL CHECK(length(task)=26), id TEXT NOT NULL CHECK(length(id)=26),
  kind TEXT NOT NULL CHECK(kind IN ('page','file','github')),
  target TEXT NOT NULL CHECK(length(CAST(target AS BLOB)) BETWEEN 1 AND 4096 AND instr(target,X'00')=0),
  title TEXT NOT NULL DEFAULT '' CHECK(length(CAST(title AS BLOB))<=1024),
  created_ms INTEGER NOT NULL, PRIMARY KEY(task,id), UNIQUE(task,kind,target)
) STRICT, WITHOUT ROWID;

CREATE TABLE inbox_items (
  id TEXT PRIMARY KEY NOT NULL CHECK(length(id)=26),
  kind TEXT NOT NULL CHECK(kind IN ('needs_you','result','update')),
  area TEXT CHECK(area IS NULL OR length(area)=26),
  task TEXT CHECK(task IS NULL OR length(task)=26),
  revision INTEGER NOT NULL CHECK(revision>0),
  body TEXT NOT NULL CHECK(json_valid(body) AND length(CAST(body AS BLOB))<=16384), -- source, title, detail, options, recommendation
  group_key TEXT CHECK(group_key IS NULL OR length(CAST(group_key AS BLOB))<=256),
  dedupe TEXT UNIQUE CHECK(dedupe IS NULL OR length(CAST(dedupe AS BLOB))<=256),
  state TEXT NOT NULL CHECK(state IN ('open','answered','dismissed','expired')),
  created_ms INTEGER NOT NULL, closed_ms INTEGER, expires_ms INTEGER
) STRICT;
CREATE INDEX inbox_open ON inbox_items(state,kind,created_ms);
CREATE INDEX inbox_task ON inbox_items(task) WHERE task IS NOT NULL;

ALTER TABLE agent_sessions ADD COLUMN home_task TEXT CHECK(home_task IS NULL OR length(home_task)=26);
UPDATE agent_sessions SET home_task=(SELECT task FROM task_homes_v49
    WHERE space_id=agent_sessions.space AND desk_area=agent_sessions.task ORDER BY desk,position LIMIT 1);
DROP TABLE temp.task_homes_v49;
ALTER TABLE agent_sessions ADD COLUMN desk_area TEXT CHECK(desk_area IS NULL OR length(desk_area)=26);
UPDATE agent_sessions SET desk_area=task;
ALTER TABLE agent_sessions DROP COLUMN task;
ALTER TABLE agent_sessions RENAME COLUMN desk_area TO task;
CREATE INDEX agent_sessions_home ON agent_sessions(home_task) WHERE home_task IS NOT NULL;
ALTER TABLE work_environments ADD COLUMN project TEXT CHECK(project IS NULL OR length(project)=26);

DROP TRIGGER user_resources_capacity;
CREATE TRIGGER user_resources_capacity BEFORE INSERT ON user_resources
WHEN (SELECT count(*) FROM user_resources)>=30000 AND NOT EXISTS(SELECT 1 FROM user_resources WHERE id=NEW.id)
BEGIN SELECT RAISE(ABORT,'resource capacity'); END;
CREATE TRIGGER projects_area_insert BEFORE INSERT ON projects
WHEN (SELECT count(*) FROM projects WHERE area=NEW.area)>=128
BEGIN SELECT RAISE(ABORT,'area project capacity'); END;
CREATE TRIGGER projects_area_update BEFORE UPDATE OF area ON projects
WHEN OLD.area IS NOT NEW.area AND (SELECT count(*) FROM projects WHERE area=NEW.area)>=128
BEGIN SELECT RAISE(ABORT,'area project capacity'); END;

CREATE TRIGGER task_activity_insert AFTER INSERT ON task_activity BEGIN
    DELETE FROM task_activity WHERE id=(
        SELECT id FROM task_activity WHERE task=NEW.task AND kind!='created'
        ORDER BY at_ms,id LIMIT 1)
        AND (SELECT count(*) FROM task_activity WHERE task=NEW.task)>500;
    UPDATE task_activity_usage SET bytes=bytes+length(CAST(NEW.body AS BLOB)) WHERE id=1;
END;
CREATE TRIGGER task_activity_delete AFTER DELETE ON task_activity BEGIN
    UPDATE task_activity_usage SET bytes=bytes-length(CAST(OLD.body AS BLOB)) WHERE id=1;
END;
CREATE UNIQUE INDEX task_created ON task_activity(task) WHERE kind='created';
CREATE TRIGGER task_links_capacity BEFORE INSERT ON task_links
WHEN (SELECT count(*) FROM task_links WHERE task=NEW.task)>=32 OR (SELECT count(*) FROM task_links)>=20000
BEGIN SELECT RAISE(ABORT,'link capacity'); END;
CREATE TRIGGER inbox_capacity BEFORE INSERT ON inbox_items
WHEN (SELECT count(*) FROM inbox_items)>=5000 OR (NEW.state='open' AND (SELECT count(*) FROM inbox_items WHERE state='open')>=1000)
BEGIN SELECT RAISE(ABORT,'inbox capacity'); END;
CREATE TRIGGER delete_task_dependents AFTER DELETE ON user_resources WHEN OLD.kind='task' BEGIN
    DELETE FROM task_activity WHERE task=OLD.id;
    DELETE FROM task_links WHERE task=OLD.id;
    UPDATE inbox_items SET task=NULL,revision=revision+1,
        closed_ms=CASE WHEN state='open' THEN unixepoch()*1000 ELSE closed_ms END,
        state=CASE WHEN state='open' THEN 'expired' ELSE state END WHERE task=OLD.id;
END;
ALTER TABLE user_resources ADD COLUMN day_due TEXT GENERATED ALWAYS AS
    (CASE WHEN task_deadline IS NULL THEN due_date WHEN due_date IS NULL OR task_deadline<due_date THEN task_deadline ELSE due_date END) VIRTUAL;
ALTER TABLE user_resources ADD COLUMN priority_rank INTEGER GENERATED ALWAYS AS
    (CASE task_priority WHEN 'urgent' THEN 0 WHEN 'high' THEN 1 WHEN 'medium' THEN 2 WHEN 'low' THEN 3 ELSE 4 END) VIRTUAL;
CREATE INDEX task_day ON user_resources(day_due,ifnull(due_time,'24:00'),priority_rank,ifnull(sort_key,char(127)),id)
    WHERE kind='task' AND task_unreadable=0 AND trashed=0 AND completed=0;
CREATE INDEX task_states ON user_resources(status,task_owner,day_due) WHERE kind='task' AND task_unreadable=0 AND trashed=0;
CREATE INDEX task_project_state ON user_resources(task_project,status,ifnull(sort_key,char(127)),id) WHERE kind='task' AND task_unreadable=0 AND trashed=0;
CREATE INDEX task_area_state ON user_resources(task_area,task_project,status,ifnull(sort_key,char(127)),id) WHERE kind='task' AND task_unreadable=0 AND trashed=0;
CREATE INDEX task_finished ON user_resources(task_done_by,CAST(task_completed_at AS INTEGER)) WHERE kind='task' AND task_unreadable=0 AND trashed=0;

CREATE INDEX task_person_day ON user_resources(day_due,ifnull(due_time,'24:00'),priority_rank,ifnull(sort_key,char(127)),id,status)
    WHERE kind='task' AND task_unreadable=0 AND trashed=0 AND completed=0 AND task_owner IN ('you','both');
CREATE INDEX task_agent_state ON user_resources(status,ifnull(sort_key,char(127)),id)
    WHERE kind='task' AND task_unreadable=0 AND trashed=0 AND task_owner IN ('agent','both');
CREATE INDEX task_search_area ON user_resources(task_area,ifnull(sort_key,char(127)),id)
    WHERE kind='task' AND task_unreadable=0 AND trashed=0;
