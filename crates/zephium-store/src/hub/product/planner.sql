-- Keep the original resource bodies and project identities intact.
ALTER TABLE projects ADD COLUMN headings TEXT NOT NULL DEFAULT '[]';
ALTER TABLE user_resources ADD COLUMN task_run TEXT;
ALTER TABLE user_resources ADD COLUMN labels TEXT NOT NULL DEFAULT '[]';
ALTER TABLE user_resources ADD COLUMN heading TEXT;
ALTER TABLE user_resources ADD COLUMN someday INTEGER NOT NULL DEFAULT 0;
ALTER TABLE user_resources ADD COLUMN today_order INTEGER NOT NULL DEFAULT 0;
ALTER TABLE user_resources ADD COLUMN upcoming_order INTEGER NOT NULL DEFAULT 0;
ALTER TABLE user_resources ADD COLUMN anytime_order INTEGER NOT NULL DEFAULT 0;
ALTER TABLE user_resources ADD COLUMN someday_order INTEGER NOT NULL DEFAULT 0;
ALTER TABLE user_resources ADD COLUMN done_order INTEGER NOT NULL DEFAULT 0;
ALTER TABLE user_resources ADD COLUMN project_order INTEGER NOT NULL DEFAULT 0;

CREATE INDEX planner_decisions ON user_resources(task_changed DESC,id DESC)
 WHERE kind='task' AND trashed=0 AND task_unreadable=0 AND status='needs_you';
CREATE INDEX planner_latest ON user_resources(task_changed DESC,id DESC)
 WHERE kind='task' AND trashed=0 AND task_unreadable=0;
CREATE INDEX planner_today ON user_resources(today_order,day_due,id)
 WHERE kind='task' AND trashed=0 AND task_unreadable=0 AND completed=0 AND day_due IS NOT NULL;
CREATE INDEX planner_upcoming ON user_resources(upcoming_order,day_due,id)
 WHERE kind='task' AND trashed=0 AND task_unreadable=0 AND completed=0 AND day_due IS NOT NULL;
CREATE INDEX planner_any ON user_resources(someday,anytime_order,sort_key,id)
 WHERE kind='task' AND trashed=0 AND task_unreadable=0 AND completed=0 AND day_due IS NULL;
CREATE INDEX planner_some ON user_resources(someday,someday_order,sort_key,id)
 WHERE kind='task' AND trashed=0 AND task_unreadable=0 AND completed=0 AND someday=1;
CREATE INDEX planner_done ON user_resources(done_order,task_completed_at DESC,id)
 WHERE kind='task' AND trashed=0 AND task_unreadable=0 AND status='done';
CREATE INDEX planner_project ON user_resources(task_project,project_order,sort_key,id)
 WHERE kind='task' AND trashed=0 AND task_unreadable=0 AND completed=0;
CREATE TABLE task_undo(space TEXT PRIMARY KEY, changed INTEGER NOT NULL, body TEXT NOT NULL) STRICT, WITHOUT ROWID;
-- Keep wall-clock times local through zone changes and daylight saving.
CREATE VIEW task_times AS
 SELECT id AS task,due_date||' '||due_time AS at FROM user_resources
 WHERE kind='task' AND task_unreadable=0 AND due_date IS NOT NULL AND due_time IS NOT NULL
 AND task_has_reminders=0
 UNION ALL
 SELECT u.id,CASE r.value->>'$.kind'
   WHEN 'at' THEN (r.value->>'$.date')||' '||(r.value->>'$.time')
   WHEN 'before_due' THEN strftime('%Y-%m-%d %H:%M',due_date||' '||due_time,
       '-'||(r.value->>'$.minutes')||' minutes') END
 FROM user_resources u,json_each(u.body,'$.content.reminders') r
 WHERE u.kind='task' AND u.task_unreadable=0 AND u.task_has_reminders=1;
CREATE TABLE task_alerts(task TEXT NOT NULL,at TEXT NOT NULL,seen INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY(task,at)) STRICT, WITHOUT ROWID;
CREATE INDEX planner_alerts ON task_alerts(at,task) WHERE seen=0;
INSERT OR IGNORE INTO task_alerts(task,at) SELECT task,at FROM task_times WHERE at IS NOT NULL;
CREATE TRIGGER planner_times AFTER UPDATE OF someday ON user_resources
WHEN NEW.kind='task' BEGIN
 DELETE FROM task_alerts WHERE task=NEW.id AND at NOT IN
   (SELECT at FROM task_times WHERE task=NEW.id AND at IS NOT NULL);
 INSERT OR IGNORE INTO task_alerts(task,at) SELECT task,at FROM task_times WHERE task=NEW.id AND at IS NOT NULL;
END;
PRAGMA user_version=66;
