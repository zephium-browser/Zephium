-- Empty PROFILE v55, in sqlite_schema rowid order, omitting implicit
-- indexes, sqlite_sequence and FTS shadow tables created by SQLite.
-- Frozen at this boundary. Later changes belong in new migrations.
CREATE TABLE spaces (
                 id TEXT PRIMARY KEY,
                 name TEXT NOT NULL,
                 position INTEGER NOT NULL
             ) STRICT;
CREATE TABLE items (
                 id TEXT PRIMARY KEY,
                 parent_id TEXT REFERENCES items(id) ON DELETE CASCADE,
                 space_id TEXT REFERENCES spaces(id) ON DELETE CASCADE,
                 section TEXT NOT NULL CHECK (section IN ('favorites', 'pinned', 'today')),
                 position INTEGER NOT NULL,
                 kind TEXT NOT NULL CHECK (kind IN ('folder', 'tab')),
                 name TEXT,
                 url TEXT,
                 title TEXT, zoom REAL NOT NULL DEFAULT 1,
                 CHECK ((space_id IS NULL) = (section = 'favorites'))
             ) STRICT;
CREATE INDEX idx_items_container ON items(space_id, section, position);
CREATE TABLE focus (
                 id INTEGER PRIMARY KEY CHECK (id = 1),
                 active_space TEXT,
                 active_item TEXT,
                 splits TEXT
             ) STRICT;
CREATE TABLE history (
                 id INTEGER PRIMARY KEY AUTOINCREMENT,
                 url TEXT NOT NULL,
                 title TEXT NOT NULL,
                 visited_at INTEGER NOT NULL
             ) STRICT;
CREATE INDEX idx_history_visited_at ON history(visited_at);
CREATE TABLE settings (
                 key TEXT PRIMARY KEY,
                 value TEXT NOT NULL
             ) STRICT;
CREATE VIRTUAL TABLE history_fts USING fts5(url, title, content='history', content_rowid='id');
CREATE TRIGGER history_ai AFTER INSERT ON history BEGIN
                 INSERT INTO history_fts(rowid, url, title) VALUES (new.id, new.url, new.title);
             END;
CREATE TRIGGER history_ad AFTER DELETE ON history BEGIN
                 INSERT INTO history_fts(history_fts, rowid, url, title)
                 VALUES ('delete', old.id, old.url, old.title);
             END;
CREATE TRIGGER history_au AFTER UPDATE ON history BEGIN
                 INSERT INTO history_fts(history_fts, rowid, url, title)
                 VALUES ('delete', old.id, old.url, old.title);
                 INSERT INTO history_fts(rowid, url, title) VALUES (new.id, new.url, new.title);
             END;
CREATE TABLE favicons (
                     origin TEXT PRIMARY KEY,
                     content_type TEXT,
                     icon BLOB NOT NULL,
                     fetched_at INTEGER NOT NULL
                 ) STRICT;
CREATE TABLE history_usage (
                     id INTEGER PRIMARY KEY CHECK (id = 1),
                     bytes INTEGER NOT NULL CHECK (bytes >= 0)
                 ) STRICT;
CREATE TRIGGER history_usage_ai AFTER INSERT ON history BEGIN
                     UPDATE history_usage
                     SET bytes = bytes
                         + length(CAST(new.url AS BLOB))
                         + length(CAST(new.title AS BLOB))
                     WHERE id = 1;
                 END;
CREATE TRIGGER history_usage_ad AFTER DELETE ON history BEGIN
                     UPDATE history_usage
                     SET bytes = MAX(0, bytes
                         - length(CAST(old.url AS BLOB))
                         - length(CAST(old.title AS BLOB)))
                     WHERE id = 1;
                 END;
CREATE TRIGGER history_usage_au AFTER UPDATE OF url, title ON history BEGIN
                     UPDATE history_usage
                     SET bytes = MAX(0, bytes
                         - length(CAST(old.url AS BLOB))
                         - length(CAST(old.title AS BLOB))
                         + length(CAST(new.url AS BLOB))
                         + length(CAST(new.title AS BLOB)))
                     WHERE id = 1;
                 END;
CREATE TABLE userscript_catalog (
                     id INTEGER PRIMARY KEY CHECK (id = 1),
                     revision INTEGER NOT NULL
                         CHECK (revision BETWEEN 1 AND 9223372036854775807)
                 ) STRICT;
CREATE TABLE userscripts (
                     id TEXT PRIMARY KEY
                         CHECK (length(CAST(id AS BLOB)) = 26),
                     revision INTEGER NOT NULL
                         CHECK (revision BETWEEN 1 AND 9223372036854775807),
                     enabled INTEGER NOT NULL
                         CHECK (enabled IN (0, 1)),
                     metadata_format INTEGER NOT NULL
                         CHECK (metadata_format BETWEEN 1 AND 2147483647),
                     source TEXT NOT NULL
                         CHECK (length(CAST(source AS BLOB)) BETWEEN 1 AND 2097152
                                AND instr(CAST(source AS BLOB), X'00') = 0),
                     -- SHA-256("zephium-userscript-source-v1" || UTF-8 source).
                     -- The versioned name prevents a future digest change
                     -- from silently reinterpreting durable bytes.
                     source_sha256_v1 BLOB NOT NULL
                         CHECK (length(source_sha256_v1) = 32)
                 ) STRICT;
CREATE TABLE page_permission_catalog (
                     id INTEGER PRIMARY KEY CHECK (id = 1),
                     revision INTEGER NOT NULL
                         CHECK (revision BETWEEN 1 AND 9223372036854775807)
                 ) STRICT;
CREATE TABLE page_permission_grants (
                     id TEXT PRIMARY KEY
                         CHECK (length(CAST(id AS BLOB)) = 26),
                     revision INTEGER NOT NULL
                         CHECK (revision BETWEEN 1 AND 9223372036854775807),
                     origin TEXT NOT NULL
                         CHECK (length(CAST(origin AS BLOB)) BETWEEN 1 AND 512
                                AND instr(CAST(origin AS BLOB), X'00') = 0),
                     kind TEXT NOT NULL
                         CHECK (kind IN (
                             'geolocation', 'camera', 'microphone',
                             'notifications', 'clipboard_read'
                         )),
                     decision TEXT NOT NULL
                         CHECK (decision IN ('allow', 'deny')),
                     UNIQUE(origin, kind)
                 ) STRICT;
CREATE TABLE user_resource_usage (id INTEGER PRIMARY KEY CHECK(id=1),bytes INTEGER NOT NULL CHECK(bytes>=0)) STRICT;
CREATE VIRTUAL TABLE resource_titles_fts USING fts5(title, content='user_resources', content_rowid='rowid', prefix='2 3');
CREATE TABLE search_queries (query_key TEXT PRIMARY KEY NOT NULL, query TEXT NOT NULL CHECK(length(CAST(query AS BLOB))<=512), url TEXT NOT NULL CHECK(length(CAST(url AS BLOB))<=8192), last_used INTEGER NOT NULL, use_count INTEGER NOT NULL CHECK(use_count>0)) STRICT;
CREATE TABLE "projects"(id TEXT PRIMARY KEY NOT NULL CHECK(length(id)=26),title TEXT NOT NULL,revision INTEGER NOT NULL CHECK(revision>0),deleted INTEGER NOT NULL DEFAULT 0 CHECK(deleted IN (0,1)), area TEXT CHECK(area IS NULL OR length(area)=26), goal TEXT NOT NULL DEFAULT '' CHECK(length(CAST(goal AS BLOB))<=1024), state TEXT NOT NULL DEFAULT 'active' CHECK(state IN ('planned','active','paused','done')), start_date TEXT, target_date TEXT, sort_key TEXT, created_ms INTEGER NOT NULL DEFAULT 0, updated_ms INTEGER NOT NULL DEFAULT 0) STRICT;
CREATE TABLE "project_receipts"(request_id TEXT PRIMARY KEY NOT NULL,digest BLOB NOT NULL CHECK(length(digest)=32),project_id TEXT NOT NULL REFERENCES "projects"(id),retained INTEGER NOT NULL CHECK(retained IN (0,1))) STRICT;
CREATE TABLE downloads (id TEXT PRIMARY KEY NOT NULL CHECK(length(id)=26), session TEXT NOT NULL CHECK(length(session)=26), revision INTEGER NOT NULL CHECK(revision>0), terminal INTEGER NOT NULL CHECK(terminal IN (0,1)), payload TEXT NOT NULL CHECK(length(CAST(payload AS BLOB))<=24576 AND json_valid(payload))) STRICT;
CREATE TABLE download_preferences (id INTEGER PRIMARY KEY CHECK(id=1), payload TEXT NOT NULL CHECK(length(CAST(payload AS BLOB))<=8192 AND json_valid(payload))) STRICT;
CREATE TRIGGER downloads_capacity BEFORE INSERT ON downloads WHEN NOT EXISTS(SELECT 1 FROM downloads WHERE id=NEW.id) AND (SELECT count(*) FROM downloads)>=10000 BEGIN SELECT RAISE(ABORT,'download history capacity'); END;
CREATE TABLE download_cleanup (id TEXT PRIMARY KEY NOT NULL CHECK(length(id)=26), session TEXT NOT NULL CHECK(length(session)=26), terminal INTEGER NOT NULL CHECK(terminal IN (0,1)), payload TEXT NOT NULL CHECK(length(CAST(payload AS BLOB))<=24576 AND json_valid(payload))) STRICT;
CREATE TRIGGER download_cleanup_capacity BEFORE INSERT ON download_cleanup WHEN NOT EXISTS(SELECT 1 FROM download_cleanup WHERE id=NEW.id) AND (SELECT count(*) FROM download_cleanup)>=10000 BEGIN SELECT RAISE(ABORT,'download cleanup capacity'); END;
CREATE TABLE blocker_statistics (
                id INTEGER PRIMARY KEY CHECK(id = 1),
                payload TEXT NOT NULL CHECK(length(CAST(payload AS BLOB)) BETWEEN 1 AND 512)
             ) STRICT;
CREATE TABLE works (
    id TEXT PRIMARY KEY CHECK (length(id) = 26),
    schema_version INTEGER NOT NULL CHECK (schema_version = 2),
    revision INTEGER NOT NULL CHECK (revision >= 1),
    status TEXT NOT NULL CHECK (status IN ('draft', 'needs_input', 'plan_ready')),
    objective TEXT NOT NULL CHECK (length(CAST(objective AS BLOB)) BETWEEN 1 AND 8192),
    created_unix_ms INTEGER NOT NULL CHECK (created_unix_ms >= 0),
    updated_unix_ms INTEGER NOT NULL CHECK (updated_unix_ms >= created_unix_ms),
    current_plan INTEGER,
    lifecycle TEXT NOT NULL CHECK (lifecycle IN ('active', 'archived')),
    objective_revision INTEGER NOT NULL CHECK (objective_revision BETWEEN 1 AND revision),
    context_revision INTEGER NOT NULL CHECK (context_revision BETWEEN objective_revision AND revision),
    objective_author TEXT NOT NULL CHECK (objective_author IN ('user', 'primary_agent', 'other_agent', 'legacy_unknown')),
    event_floor INTEGER NOT NULL DEFAULT 1 CHECK (event_floor BETWEEN 1 AND revision), legacy_frame_custody INTEGER NOT NULL DEFAULT 0 CHECK(legacy_frame_custody IN (0,1)),
    FOREIGN KEY (id, current_plan) REFERENCES work_plans(work_id, revision)
) STRICT;
CREATE TABLE work_plans (
    work_id TEXT NOT NULL REFERENCES works(id) ON DELETE CASCADE,
    revision INTEGER NOT NULL CHECK (revision >= 2),
    plan_id TEXT NOT NULL CHECK (length(plan_id) = 26),
    author TEXT NOT NULL CHECK (author IN ('user', 'primary_agent', 'other_agent', 'legacy_unknown')),
    basis_revision INTEGER NOT NULL CHECK (basis_revision = revision - 1),
    PRIMARY KEY (work_id, revision)
) STRICT, WITHOUT ROWID;
CREATE TABLE work_plan_nodes (
    work_id TEXT NOT NULL,
    plan_revision INTEGER NOT NULL,
    node_id TEXT NOT NULL CHECK (length(node_id) = 26),
    position INTEGER NOT NULL CHECK (position BETWEEN 0 AND 63),
    body TEXT NOT NULL CHECK (length(CAST(body AS BLOB)) BETWEEN 1 AND 131072),
    PRIMARY KEY (work_id, plan_revision, node_id),
    UNIQUE (work_id, plan_revision, position),
    FOREIGN KEY (work_id, plan_revision) REFERENCES work_plans(work_id, revision) ON DELETE CASCADE
) STRICT, WITHOUT ROWID;
CREATE TABLE work_questions (
    work_id TEXT NOT NULL REFERENCES works(id) ON DELETE CASCADE,
    question_id TEXT NOT NULL CHECK (length(question_id) = 26),
    position INTEGER NOT NULL CHECK (position BETWEEN 0 AND 31),
    body TEXT NOT NULL CHECK (length(CAST(body AS BLOB)) BETWEEN 1 AND 131072),
    PRIMARY KEY (work_id, question_id),
    UNIQUE (work_id, position)
) STRICT, WITHOUT ROWID;
CREATE TRIGGER work_plans_capacity BEFORE INSERT ON work_plans
WHEN (SELECT count(*) FROM work_plans WHERE work_id = NEW.work_id) >= 32
BEGIN SELECT RAISE(ABORT, 'Work plan capacity exceeded'); END;
CREATE TRIGGER work_plans_immutable BEFORE UPDATE ON work_plans
BEGIN SELECT RAISE(ABORT, 'Work plan revisions are immutable'); END;
CREATE TRIGGER work_plan_nodes_immutable BEFORE UPDATE ON work_plan_nodes
BEGIN SELECT RAISE(ABORT, 'Work plan nodes are immutable'); END;
CREATE TABLE work_payload_usage (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    bytes INTEGER NOT NULL CONSTRAINT work_payload_budget CHECK (bytes BETWEEN 0 AND 41943040)
) STRICT;
CREATE TRIGGER works_payload_insert AFTER INSERT ON works
BEGIN
    UPDATE work_payload_usage SET bytes = bytes + length(CAST(NEW.objective AS BLOB)) WHERE id = 1;
    SELECT CASE WHEN changes() != 1 THEN RAISE(ABORT, 'missing Work payload accounting') END;
END;
CREATE TRIGGER works_payload_delete AFTER DELETE ON works
BEGIN
    UPDATE work_payload_usage SET bytes = bytes + -length(CAST(OLD.objective AS BLOB)) WHERE id = 1;
    SELECT CASE WHEN changes() != 1 THEN RAISE(ABORT, 'missing Work payload accounting') END;
END;
CREATE TRIGGER works_payload_update AFTER UPDATE ON works
BEGIN
    UPDATE work_payload_usage SET bytes = bytes + length(CAST(NEW.objective AS BLOB)) - length(CAST(OLD.objective AS BLOB)) WHERE id = 1;
    SELECT CASE WHEN changes() != 1 THEN RAISE(ABORT, 'missing Work payload accounting') END;
END;
CREATE TRIGGER work_plan_nodes_payload_insert AFTER INSERT ON work_plan_nodes
BEGIN
    UPDATE work_payload_usage SET bytes = bytes + length(CAST(NEW.body AS BLOB)) WHERE id = 1;
    SELECT CASE WHEN changes() != 1 THEN RAISE(ABORT, 'missing Work payload accounting') END;
END;
CREATE TRIGGER work_plan_nodes_payload_delete AFTER DELETE ON work_plan_nodes
BEGIN
    UPDATE work_payload_usage SET bytes = bytes + -length(CAST(OLD.body AS BLOB)) WHERE id = 1;
    SELECT CASE WHEN changes() != 1 THEN RAISE(ABORT, 'missing Work payload accounting') END;
END;
CREATE TRIGGER work_questions_payload_insert AFTER INSERT ON work_questions
BEGIN
    UPDATE work_payload_usage SET bytes = bytes + length(CAST(NEW.body AS BLOB)) WHERE id = 1;
    SELECT CASE WHEN changes() != 1 THEN RAISE(ABORT, 'missing Work payload accounting') END;
END;
CREATE TRIGGER work_questions_payload_delete AFTER DELETE ON work_questions
BEGIN
    UPDATE work_payload_usage SET bytes = bytes + -length(CAST(OLD.body AS BLOB)) WHERE id = 1;
    SELECT CASE WHEN changes() != 1 THEN RAISE(ABORT, 'missing Work payload accounting') END;
END;
CREATE TRIGGER work_questions_payload_update AFTER UPDATE ON work_questions
BEGIN
    UPDATE work_payload_usage SET bytes = bytes + length(CAST(NEW.body AS BLOB)) - length(CAST(OLD.body AS BLOB)) WHERE id = 1;
    SELECT CASE WHEN changes() != 1 THEN RAISE(ABORT, 'missing Work payload accounting') END;
END;
CREATE TRIGGER works_active_capacity_insert BEFORE INSERT ON works
WHEN NEW.lifecycle = 'active' AND (SELECT count(*) FROM works WHERE lifecycle = 'active') >= 256
BEGIN SELECT RAISE(ABORT, 'Active Work capacity exceeded'); END;
CREATE TRIGGER works_active_capacity_update BEFORE UPDATE OF lifecycle ON works
WHEN NEW.lifecycle = 'active' AND OLD.lifecycle != 'active' AND (SELECT count(*) FROM works WHERE lifecycle = 'active') >= 256
BEGIN SELECT RAISE(ABORT, 'Active Work capacity exceeded'); END;
CREATE TABLE work_events (
    work_id TEXT NOT NULL REFERENCES works(id) ON DELETE CASCADE,
    revision INTEGER NOT NULL CHECK (revision >= 1),
    author TEXT NOT NULL CHECK (author IN ('user', 'primary_agent', 'other_agent', 'legacy_unknown')),
    recorded_unix_ms INTEGER NOT NULL CHECK (recorded_unix_ms >= 0),
    kind TEXT NOT NULL CHECK (kind IN ('created', 'objective_edited', 'question_opened', 'question_answered', 'draft_replaced', 'archived', 'restored', 'history_compacted', 'question_dismissed', 'runtime_changed')),
    PRIMARY KEY (work_id, revision)
) STRICT, WITHOUT ROWID;
CREATE TRIGGER work_events_immutable BEFORE UPDATE ON work_events
BEGIN SELECT RAISE(ABORT, 'Work events are immutable'); END;
CREATE TRIGGER work_events_capacity BEFORE INSERT ON work_events
WHEN (SELECT count(*) FROM work_events WHERE work_id = NEW.work_id) >= 2048
BEGIN SELECT RAISE(ABORT, 'Work event capacity exceeded'); END;
CREATE TABLE work_executions (
    work_id TEXT NOT NULL REFERENCES works(id) ON DELETE CASCADE,
    execution_id TEXT NOT NULL CHECK (length(execution_id) = 26),
    plan_revision INTEGER NOT NULL,
    owner_session TEXT NOT NULL CHECK (length(owner_session) = 26),
    approved_unix_ms INTEGER NOT NULL CHECK (approved_unix_ms >= 0),
    expires_unix_ms INTEGER NOT NULL CHECK (expires_unix_ms > approved_unix_ms),
    approved_tick_ms INTEGER NOT NULL DEFAULT 0 CHECK (approved_tick_ms >= 0),
    expires_tick_ms INTEGER NOT NULL DEFAULT 1 CHECK (expires_tick_ms > approved_tick_ms),
    body TEXT NOT NULL CHECK (length(CAST(body AS BLOB)) BETWEEN 1 AND 524288),
    PRIMARY KEY (work_id, execution_id),
    FOREIGN KEY (work_id, plan_revision) REFERENCES work_plans(work_id, revision) DEFERRABLE INITIALLY DEFERRED
) STRICT, WITHOUT ROWID;
CREATE TRIGGER work_executions_binding_immutable BEFORE UPDATE ON work_executions
WHEN NEW.work_id != OLD.work_id OR NEW.execution_id != OLD.execution_id
    OR NEW.plan_revision != OLD.plan_revision OR NEW.owner_session != OLD.owner_session
    OR NEW.approved_unix_ms != OLD.approved_unix_ms OR NEW.expires_unix_ms != OLD.expires_unix_ms
    OR NEW.approved_tick_ms != OLD.approved_tick_ms OR NEW.expires_tick_ms != OLD.expires_tick_ms
BEGIN SELECT RAISE(ABORT, 'Work execution binding is immutable'); END;
CREATE TRIGGER work_executions_capacity BEFORE INSERT ON work_executions
WHEN (SELECT count(*) FROM work_executions WHERE work_id = NEW.work_id) >= 16
BEGIN SELECT RAISE(ABORT, 'Work execution capacity exceeded'); END;
CREATE TABLE work_commands (
    work_id TEXT NOT NULL REFERENCES works(id) ON DELETE CASCADE,
    command_id TEXT NOT NULL CHECK (length(command_id) = 26),
    request_digest BLOB NOT NULL CHECK (length(request_digest) = 32),
    body TEXT NOT NULL CHECK (length(CAST(body AS BLOB)) BETWEEN 1 AND 512),
    PRIMARY KEY (work_id, command_id)
) STRICT, WITHOUT ROWID;
CREATE TRIGGER work_commands_capacity BEFORE INSERT ON work_commands
WHEN (SELECT count(*) FROM work_commands WHERE work_id = NEW.work_id) >= 256
BEGIN SELECT RAISE(ABORT, 'Work command capacity exceeded'); END;
CREATE TRIGGER work_commands_immutable BEFORE UPDATE ON work_commands
BEGIN SELECT RAISE(ABORT, 'Work command receipts are immutable'); END;
CREATE TRIGGER work_executions_payload_insert AFTER INSERT ON work_executions
BEGIN
 UPDATE work_payload_usage SET bytes = bytes + length(CAST(NEW.body AS BLOB)) WHERE id = 1;
 SELECT CASE WHEN changes() != 1 THEN RAISE(ABORT, 'missing Work payload accounting') END;
END;
CREATE TRIGGER work_executions_payload_update AFTER UPDATE ON work_executions
BEGIN
 UPDATE work_payload_usage SET bytes = bytes + length(CAST(NEW.body AS BLOB)) - length(CAST(OLD.body AS BLOB)) WHERE id = 1;
 SELECT CASE WHEN changes() != 1 THEN RAISE(ABORT, 'missing Work payload accounting') END;
END;
CREATE TRIGGER work_executions_payload_delete AFTER DELETE ON work_executions
BEGIN
 UPDATE work_payload_usage SET bytes = bytes - length(CAST(OLD.body AS BLOB)) WHERE id = 1;
 SELECT CASE WHEN changes() != 1 THEN RAISE(ABORT, 'missing Work payload accounting') END;
END;
CREATE TRIGGER work_commands_payload_insert AFTER INSERT ON work_commands
BEGIN
 UPDATE work_payload_usage SET bytes = bytes + length(CAST(NEW.body AS BLOB)) + 32 WHERE id = 1;
 SELECT CASE WHEN changes() != 1 THEN RAISE(ABORT, 'missing Work payload accounting') END;
END;
CREATE TRIGGER work_commands_payload_delete AFTER DELETE ON work_commands
BEGIN
 UPDATE work_payload_usage SET bytes = bytes - length(CAST(OLD.body AS BLOB)) - 32 WHERE id = 1;
 SELECT CASE WHEN changes() != 1 THEN RAISE(ABORT, 'missing Work payload accounting') END;
END;
CREATE TABLE work_authoring_commands (
    command_id TEXT PRIMARY KEY CHECK (length(command_id) = 26),
    request_digest BLOB NOT NULL CHECK (length(request_digest) = 32),
    body TEXT NOT NULL CHECK (length(CAST(body AS BLOB)) BETWEEN 1 AND 512)
) STRICT, WITHOUT ROWID;
CREATE TRIGGER work_authoring_commands_capacity BEFORE INSERT ON work_authoring_commands
WHEN (SELECT count(*) FROM work_authoring_commands) >= 4096
BEGIN SELECT RAISE(ABORT, 'Work authoring command capacity exceeded'); END;
CREATE TRIGGER work_authoring_commands_immutable BEFORE UPDATE ON work_authoring_commands
BEGIN SELECT RAISE(ABORT, 'Work command receipts are immutable'); END;
CREATE TRIGGER work_authoring_commands_payload_insert AFTER INSERT ON work_authoring_commands
BEGIN
 UPDATE work_payload_usage SET bytes = bytes + length(CAST(NEW.body AS BLOB)) + 32 WHERE id = 1;
 SELECT CASE WHEN changes() != 1 THEN RAISE(ABORT, 'missing Work payload accounting') END;
END;
CREATE TRIGGER work_authoring_commands_payload_delete AFTER DELETE ON work_authoring_commands
BEGIN
 UPDATE work_payload_usage SET bytes = bytes - length(CAST(OLD.body AS BLOB)) - 32 WHERE id = 1;
 SELECT CASE WHEN changes() != 1 THEN RAISE(ABORT, 'missing Work payload accounting') END;
END;
CREATE TABLE work_environments (
    id TEXT PRIMARY KEY NOT NULL CHECK(length(id)=26),
    space_id TEXT NOT NULL CHECK(length(space_id)=26),
    revision INTEGER NOT NULL CHECK(revision>0),
    view_revision INTEGER NOT NULL CHECK(view_revision>0),
    body TEXT NOT NULL CHECK(length(CAST(body AS BLOB)) BETWEEN 1 AND 262144),
    view TEXT NOT NULL CHECK(length(CAST(view AS BLOB)) BETWEEN 1 AND 65536)
, created_ms INTEGER NOT NULL DEFAULT 0 CHECK(created_ms>=0), opened_ms INTEGER NOT NULL DEFAULT 0 CHECK(opened_ms>=0), pictures_dropped INTEGER NOT NULL DEFAULT 0 CHECK(pictures_dropped IN (0,1)), indexed INTEGER NOT NULL DEFAULT 1 CHECK(indexed IN (0,1)), created_gen INTEGER CHECK(created_gen IS NULL OR created_gen>=0), content_writes INTEGER NOT NULL DEFAULT 0 CHECK(content_writes>=0), confirmation_gen INTEGER CHECK(confirmation_gen IS NULL OR confirmation_gen>=0), incarnation TEXT CHECK(incarnation IS NULL OR length(CAST(incarnation AS BLOB))=26), project TEXT CHECK(project IS NULL OR length(project)=26)) STRICT;
CREATE INDEX work_environments_space ON work_environments(space_id,id);
CREATE TABLE work_environment_selection (
    space_id TEXT PRIMARY KEY NOT NULL CHECK(length(space_id)=26),
    environment_id TEXT NOT NULL REFERENCES work_environments(id) ON DELETE CASCADE
) STRICT, WITHOUT ROWID;
CREATE TRIGGER work_environments_usage_insert AFTER INSERT ON work_environments BEGIN
    UPDATE work_payload_usage SET bytes=bytes+length(CAST(NEW.body AS BLOB))+length(CAST(NEW.view AS BLOB)) WHERE id=1;
    SELECT CASE WHEN changes()!=1 THEN RAISE(ABORT,'missing Work payload accounting') END;
END;
CREATE TRIGGER work_environments_usage_update AFTER UPDATE ON work_environments BEGIN
    UPDATE work_payload_usage SET bytes=bytes-length(CAST(OLD.body AS BLOB))-length(CAST(OLD.view AS BLOB))+length(CAST(NEW.body AS BLOB))+length(CAST(NEW.view AS BLOB)) WHERE id=1;
    SELECT CASE WHEN changes()!=1 THEN RAISE(ABORT,'missing Work payload accounting') END;
END;
CREATE TRIGGER work_environments_usage_delete AFTER DELETE ON work_environments BEGIN
    UPDATE work_payload_usage SET bytes=bytes-length(CAST(OLD.body AS BLOB))-length(CAST(OLD.view AS BLOB)) WHERE id=1;
    SELECT CASE WHEN changes()!=1 THEN RAISE(ABORT,'missing Work payload accounting') END;
END;
CREATE TABLE work_environment_commands (
    command_id TEXT PRIMARY KEY NOT NULL CHECK(length(command_id)=26),
    digest BLOB NOT NULL CHECK(length(digest)=32),
    environment_id TEXT NOT NULL CHECK(length(environment_id)=26),
    revision INTEGER NOT NULL CHECK(revision>0),
    view_revision INTEGER NOT NULL CHECK(view_revision>0)
) STRICT, WITHOUT ROWID;
CREATE TRIGGER work_environment_commands_capacity BEFORE INSERT ON work_environment_commands
WHEN (SELECT count(*) FROM work_environment_commands)>=8192
BEGIN SELECT RAISE(ABORT,'Work environment receipt capacity'); END;
CREATE TRIGGER work_environment_commands_immutable BEFORE UPDATE ON work_environment_commands
BEGIN SELECT RAISE(ABORT,'Work environment receipts are immutable'); END;
CREATE TABLE work_environment_checkpoints (
    environment_id TEXT NOT NULL REFERENCES work_environments(id) ON DELETE CASCADE,
    expected_revision INTEGER NOT NULL CHECK(expected_revision>0),
    digest BLOB NOT NULL CHECK(length(digest)=32),
    applied_revision INTEGER NOT NULL CHECK(applied_revision=expected_revision+1),
    PRIMARY KEY(environment_id,expected_revision)
) STRICT, WITHOUT ROWID;
CREATE TRIGGER work_environment_checkpoints_capacity BEFORE INSERT ON work_environment_checkpoints
WHEN (SELECT count(*) FROM work_environment_checkpoints WHERE environment_id=NEW.environment_id)>=64
BEGIN SELECT RAISE(ABORT,'Work checkpoint replay window capacity'); END;
CREATE TRIGGER work_environment_checkpoints_immutable BEFORE UPDATE ON work_environment_checkpoints
BEGIN SELECT RAISE(ABORT,'Work checkpoint receipts are immutable'); END;
CREATE TABLE "user_resources" (
    id TEXT PRIMARY KEY NOT NULL CHECK(length(id)=26),
    kind TEXT NOT NULL CHECK(kind IN ('note','task','object','media')),
    revision INTEGER NOT NULL CHECK(revision>0),
    title TEXT NOT NULL,
    completed INTEGER CHECK(completed IS NULL OR completed IN (0,1)),
    due_date TEXT,
    pinned INTEGER NOT NULL CHECK(pinned IN (0,1)),
    trashed INTEGER NOT NULL CHECK(trashed IN (0,1)),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    body TEXT NOT NULL CHECK(length(CAST(body AS BLOB))<=524288),
    search_text TEXT NOT NULL,
    status TEXT,
    task_owner TEXT,
    origin TEXT,
    context_url TEXT,
    context_title TEXT,
    sort_key TEXT,
    work TEXT,
    due_time TEXT,
    task_project TEXT,
    task_inbox INTEGER NOT NULL DEFAULT 0 CHECK(task_inbox IN (0,1)),
    task_priority TEXT NOT NULL DEFAULT 'none',
    task_steps INTEGER NOT NULL DEFAULT 0,
    task_steps_done INTEGER NOT NULL DEFAULT 0,
    task_completed_at TEXT,
    task_deadline TEXT,
    task_duration INTEGER
, unsigned_history_unknown INTEGER NOT NULL DEFAULT 0 CHECK(unsigned_history_unknown IN (0,1)), task_agent TEXT CHECK(task_agent IS NULL OR (json_valid(task_agent) AND length(CAST(task_agent AS BLOB))<=2048)), task_has_reminders INTEGER NOT NULL DEFAULT 0 CHECK(task_has_reminders IN (0,1)), task_unreadable INTEGER NOT NULL DEFAULT 0 CHECK(task_unreadable IN (0,1)), task_area TEXT CHECK(task_area IS NULL OR length(task_area)=26), task_next TEXT CHECK(task_next IS NULL OR length(CAST(task_next AS BLOB))<=1200), task_repeat INTEGER NOT NULL DEFAULT 0 CHECK(task_repeat IN (0,1)), task_pickup_ms INTEGER, pickup_request TEXT CHECK(pickup_request IS NULL OR length(pickup_request) BETWEEN 16 AND 128), pickup_resume TEXT CHECK(pickup_resume IS NULL OR length(pickup_resume)=26), pickup_claim TEXT CHECK(pickup_claim IS NULL OR length(pickup_claim)=26), pickup_retries INTEGER NOT NULL DEFAULT 0 CHECK(pickup_retries BETWEEN 0 AND 10), stop_request TEXT CHECK(stop_request IS NULL OR (json_valid(stop_request) AND length(CAST(stop_request AS BLOB))<=524288)), task_reminder_ms INTEGER, task_done_by TEXT CHECK(task_done_by IS NULL OR task_done_by IN ('you','agent','github')), day_due TEXT GENERATED ALWAYS AS
    (CASE WHEN task_deadline IS NULL THEN due_date WHEN due_date IS NULL OR task_deadline<due_date THEN task_deadline ELSE due_date END) VIRTUAL, priority_rank INTEGER GENERATED ALWAYS AS
    (CASE task_priority WHEN 'urgent' THEN 0 WHEN 'high' THEN 1 WHEN 'medium' THEN 2 WHEN 'low' THEN 3 ELSE 4 END) VIRTUAL) STRICT;
CREATE TABLE "user_resource_receipts" (
    request_id TEXT PRIMARY KEY NOT NULL,
    digest BLOB NOT NULL CHECK(length(digest)=32),
    retained INTEGER NOT NULL CHECK(retained IN (0,1)),
    resource_id TEXT NOT NULL REFERENCES "user_resources"(id),
    revision INTEGER NOT NULL CHECK(revision>0)
, batch_ids TEXT
    CHECK(batch_ids IS NULL OR (json_valid(batch_ids) AND json_array_length(batch_ids) BETWEEN 1 AND 20 AND length(batch_ids)<=600)), operation_applied INTEGER CHECK(operation_applied IN (0,1)), operation_pending INTEGER NOT NULL DEFAULT 0 CHECK(operation_pending IN (0,1))) STRICT;
CREATE TRIGGER user_resource_usage_insert AFTER INSERT ON user_resources BEGIN
    UPDATE user_resource_usage SET bytes=bytes+length(CAST(NEW.body AS BLOB)) WHERE id=1; END;
CREATE TRIGGER user_resource_usage_update AFTER UPDATE OF body ON user_resources BEGIN
    UPDATE user_resource_usage SET bytes=bytes-length(CAST(OLD.body AS BLOB))+length(CAST(NEW.body AS BLOB)) WHERE id=1; END;
CREATE TRIGGER user_resource_usage_delete AFTER DELETE ON user_resources BEGIN
    UPDATE user_resource_usage SET bytes=bytes-length(CAST(OLD.body AS BLOB)) WHERE id=1; END;
CREATE INDEX user_resources_listing ON user_resources(kind,trashed,pinned DESC,id DESC);
CREATE INDEX user_tasks_list ON user_resources(task_project,trashed,completed);
CREATE INDEX user_tasks_date ON user_resources(kind,trashed,completed,due_date);
CREATE INDEX user_tasks_deadline ON user_resources(kind,trashed,completed,task_deadline);
CREATE TRIGGER user_resource_receipts_capacity BEFORE INSERT ON user_resource_receipts
WHEN (SELECT count(*) FROM user_resource_receipts)>=100000
BEGIN SELECT RAISE(ABORT,'resource receipt capacity'); END;
CREATE TRIGGER resource_titles_insert AFTER INSERT ON user_resources BEGIN INSERT INTO resource_titles_fts(rowid,title) VALUES(NEW.rowid,NEW.title); END;
CREATE TRIGGER resource_titles_delete AFTER DELETE ON user_resources BEGIN INSERT INTO resource_titles_fts(resource_titles_fts,rowid,title) VALUES('delete',OLD.rowid,OLD.title); END;
CREATE TRIGGER resource_titles_update AFTER UPDATE OF title ON user_resources WHEN OLD.title IS NOT NEW.title BEGIN
    INSERT INTO resource_titles_fts(resource_titles_fts,rowid,title) VALUES('delete',OLD.rowid,OLD.title);
    INSERT INTO resource_titles_fts(rowid,title) VALUES(NEW.rowid,NEW.title); END;
CREATE TABLE work_memories (
    id TEXT PRIMARY KEY NOT NULL CHECK (length(id) = 26),
    text TEXT NOT NULL CHECK (length(CAST(text AS BLOB)) BETWEEN 1 AND 1120),
    kind TEXT NOT NULL CHECK (kind IN ('preference', 'person', 'project', 'fact')),
    work TEXT REFERENCES works(id) ON DELETE SET NULL,
    execution TEXT CHECK (execution IS NULL OR length(execution) = 26),
    created_ms INTEGER NOT NULL CHECK (created_ms >= 0),
    used_ms INTEGER CHECK (used_ms IS NULL OR used_ms >= 0)
) STRICT;
CREATE INDEX work_memories_work ON work_memories(work, created_ms);
CREATE TRIGGER work_memories_capacity BEFORE INSERT ON work_memories
    WHEN (SELECT count(*) FROM work_memories) >= 500
    BEGIN SELECT RAISE(ABORT, 'work memory capacity'); END;
CREATE VIRTUAL TABLE work_memories_fts USING fts5(text, content='work_memories', content_rowid='rowid', prefix='2 3');
CREATE TRIGGER work_memories_fts_insert AFTER INSERT ON work_memories BEGIN
    INSERT INTO work_memories_fts(rowid, text) VALUES (NEW.rowid, NEW.text);
END;
CREATE TRIGGER work_memories_fts_delete AFTER DELETE ON work_memories BEGIN
    INSERT INTO work_memories_fts(work_memories_fts, rowid, text) VALUES ('delete', OLD.rowid, OLD.text);
END;
CREATE TRIGGER work_memories_fts_update AFTER UPDATE OF text ON work_memories BEGIN
    INSERT INTO work_memories_fts(work_memories_fts, rowid, text) VALUES ('delete', OLD.rowid, OLD.text);
    INSERT INTO work_memories_fts(rowid, text) VALUES (NEW.rowid, NEW.text);
END;
CREATE TABLE work_context_consent (
    work TEXT NOT NULL REFERENCES works(id) ON DELETE CASCADE,
    source TEXT NOT NULL CHECK (source IN ('history', 'notes', 'tabs')),
    allowed INTEGER NOT NULL CHECK (allowed IN (0, 1)),
    PRIMARY KEY (work, source)
) STRICT, WITHOUT ROWID;
CREATE TABLE bookmarks (
                     id INTEGER PRIMARY KEY,
                     parent_id INTEGER REFERENCES bookmarks(id) ON DELETE CASCADE,
                     position INTEGER NOT NULL,
                     title TEXT NOT NULL CHECK (length(CAST(title AS BLOB)) <= 512),
                     url TEXT CHECK (url IS NULL OR length(CAST(url AS BLOB)) <= 8192),
                     added_at INTEGER NOT NULL
                 ) STRICT;
CREATE INDEX idx_bookmarks_parent ON bookmarks(parent_id, position);
CREATE INDEX idx_bookmarks_url ON bookmarks(url) WHERE url IS NOT NULL;
CREATE TABLE time_spent (
                     hour INTEGER NOT NULL,
                     place TEXT NOT NULL CHECK (length(CAST(place AS BLOB)) <= 253),
                     spent_ms INTEGER NOT NULL CHECK (spent_ms >= 0),
                     opens INTEGER NOT NULL CHECK (opens >= 0),
                     PRIMARY KEY (hour, place)
                 ) STRICT, WITHOUT ROWID;
CREATE TABLE time_batch_receipts (
                     sequence INTEGER PRIMARY KEY AUTOINCREMENT,
                     batch_id BLOB NOT NULL UNIQUE CHECK (typeof(batch_id) = 'blob' AND length(batch_id) = 16),
                     digest BLOB NOT NULL CHECK (typeof(digest) = 'blob' AND length(digest) = 32)
                 ) STRICT;
CREATE TRIGGER time_batch_receipt_retention AFTER INSERT ON time_batch_receipts
                 BEGIN
                     DELETE FROM time_batch_receipts WHERE sequence IN (
                         SELECT sequence FROM time_batch_receipts
                         ORDER BY sequence DESC LIMIT -1 OFFSET 128
                     );
                 END;
CREATE TABLE chats (
                     id TEXT PRIMARY KEY NOT NULL CHECK (
                         length(CAST(id AS BLOB)) BETWEEN 1 AND 40
                         AND id NOT GLOB '*[^A-Za-z0-9-]*'
                     ),
                     space TEXT NOT NULL CHECK (length(CAST(space AS BLOB)) <= 128),
                     title TEXT NOT NULL CHECK (length(CAST(title AS BLOB)) <= 200),
                     updated_ms INTEGER NOT NULL,
                     body TEXT NOT NULL CHECK (length(CAST(body AS BLOB)) <= 524288)
                 ) STRICT;
CREATE INDEX idx_chats_updated ON chats(updated_ms DESC, id DESC);
CREATE TABLE page_favicons (
                     page TEXT PRIMARY KEY NOT NULL CHECK (length(CAST(page AS BLOB)) <= 1024),
                     icon BLOB NOT NULL CHECK (length(icon) = 4096),
                     fetched_at INTEGER NOT NULL
                 ) STRICT;
CREATE TABLE site_zoom (
                     site TEXT PRIMARY KEY NOT NULL
                         CHECK (length(CAST(site AS BLOB)) BETWEEN 1 AND 253),
                     percent INTEGER NOT NULL CHECK (percent BETWEEN 30 AND 300),
                     set_at INTEGER NOT NULL
                 ) STRICT;
CREATE TABLE popup_sites (
                     origin TEXT PRIMARY KEY NOT NULL
                         CHECK (length(CAST(origin AS BLOB)) BETWEEN 1 AND 512
                                AND instr(CAST(origin AS BLOB), X'00') = 0)
                 ) STRICT, WITHOUT ROWID;
CREATE TABLE download_sites (
                     origin TEXT PRIMARY KEY NOT NULL
                         CHECK (length(CAST(origin AS BLOB)) BETWEEN 1 AND 512
                                AND instr(CAST(origin AS BLOB), X'00') = 0),
                     allowed INTEGER NOT NULL CHECK (allowed IN (0, 1))
                 ) STRICT, WITHOUT ROWID;
CREATE TABLE app_link_sites (
                     origin TEXT NOT NULL
                         CHECK (length(CAST(origin AS BLOB)) BETWEEN 1 AND 512
                                AND instr(CAST(origin AS BLOB), X'00') = 0),
                     scheme TEXT NOT NULL
                         CHECK (length(CAST(scheme AS BLOB)) BETWEEN 1 AND 64
                                AND instr(CAST(scheme AS BLOB), X'00') = 0),
                     PRIMARY KEY (origin, scheme)
                 ) STRICT, WITHOUT ROWID;
CREATE TRIGGER work_environments_capacity BEFORE INSERT ON work_environments
WHEN (SELECT count(*) FROM work_environments)>=2048
BEGIN SELECT RAISE(ABORT,'Work environment capacity'); END;
CREATE INDEX work_environments_opened ON work_environments(space_id,opened_ms,id);
CREATE TABLE work_environment_refs (
    environment_id TEXT NOT NULL REFERENCES work_environments(id) ON DELETE CASCADE,
    kind TEXT NOT NULL CHECK(kind IN ('objective','resource','search','browser')),
    target TEXT NOT NULL CHECK(length(target) BETWEEN 16 AND 26),
    PRIMARY KEY(environment_id,kind,target)
) STRICT, WITHOUT ROWID;
CREATE INDEX work_environment_refs_target ON work_environment_refs(kind,target);
CREATE TABLE desk_searches (
    id TEXT PRIMARY KEY NOT NULL CHECK(length(id)=16 AND id NOT GLOB '*[^0-9a-f]*' AND id!='0000000000000000'),
    environment_id TEXT NOT NULL REFERENCES work_environments(id) ON DELETE CASCADE,
    text TEXT NOT NULL CHECK(length(CAST(text AS BLOB)) BETWEEN 1 AND 2048),
    kind TEXT NOT NULL CHECK(kind IN ('place','compare','other','address')),
    engine TEXT NOT NULL CHECK(length(CAST(engine AS BLOB)) BETWEEN 1 AND 16),
    asked_ms INTEGER NOT NULL CHECK(asked_ms>=0),
    body TEXT NOT NULL CHECK(length(CAST(body AS BLOB)) BETWEEN 1 AND 65536 AND json_valid(body)),
    UNIQUE(environment_id,id)
) STRICT;
CREATE INDEX desk_searches_asked ON desk_searches(environment_id,asked_ms);
CREATE TRIGGER desk_searches_capacity BEFORE INSERT ON desk_searches
WHEN (SELECT count(*) FROM desk_searches WHERE environment_id=NEW.environment_id)>=32
BEGIN SELECT RAISE(ABORT,'Desk search capacity'); END;
CREATE TABLE desk_pages (
    id TEXT PRIMARY KEY NOT NULL CHECK(length(id)=26),
    environment_id TEXT NOT NULL REFERENCES work_environments(id) ON DELETE CASCADE,
    search_id TEXT,
    parent_id TEXT,
    row_slot INTEGER CHECK(row_slot IS NULL OR row_slot BETWEEN 0 AND 255),
    row_entry TEXT CHECK(row_entry IS NULL OR length(CAST(row_entry AS BLOB)) BETWEEN 1 AND 64),
    tab_id TEXT CHECK(tab_id IS NULL OR length(tab_id)=26),
    url TEXT NOT NULL CHECK(length(CAST(url AS BLOB)) BETWEEN 1 AND 8192),
    title TEXT NOT NULL CHECK(length(CAST(title AS BLOB))<=1024),
    host TEXT NOT NULL CHECK(length(CAST(host AS BLOB))<=253),
    opened_ms INTEGER NOT NULL CHECK(opened_ms>=0),
    closed_ms INTEGER CHECK(closed_ms IS NULL OR closed_ms>=opened_ms), agent_origin TEXT
             CHECK(agent_origin IS NULL OR length(CAST(agent_origin AS BLOB))=53), scroll INTEGER NOT NULL DEFAULT 0, pinned INTEGER NOT NULL DEFAULT 0 CHECK(pinned IN (0,1)),
    CHECK((row_slot IS NULL)=(row_entry IS NULL)),
    CHECK(row_slot IS NULL OR search_id IS NOT NULL),
    CHECK(parent_id IS NULL OR parent_id!=id),
    UNIQUE(environment_id,id),
    FOREIGN KEY(environment_id,search_id) REFERENCES desk_searches(environment_id,id),
    FOREIGN KEY(environment_id,parent_id) REFERENCES desk_pages(environment_id,id)
) STRICT;
CREATE UNIQUE INDEX desk_pages_tab ON desk_pages(tab_id) WHERE tab_id IS NOT NULL;
CREATE INDEX desk_pages_opened ON desk_pages(environment_id,opened_ms);
CREATE INDEX desk_pages_search ON desk_pages(environment_id,search_id);
CREATE INDEX desk_pages_parent ON desk_pages(environment_id,parent_id);
CREATE TRIGGER desk_pages_capacity BEFORE INSERT ON desk_pages
WHEN (SELECT count(*) FROM desk_pages WHERE environment_id=NEW.environment_id)>=256
BEGIN SELECT RAISE(ABORT,'Desk page capacity'); END;
CREATE TABLE desk_pictures (
    environment_id TEXT NOT NULL REFERENCES work_environments(id) ON DELETE CASCADE,
    name TEXT NOT NULL CHECK(length(name)=32 AND name NOT GLOB '*[^0-9a-f]*'),
    node TEXT NOT NULL CHECK(length(CAST(node AS BLOB)) BETWEEN 1 AND 512),
    mime TEXT NOT NULL CHECK(mime IN ('image/jpeg','image/png')),
    bytes INTEGER NOT NULL CHECK(bytes BETWEEN 1 AND 1048576),
    seen_ms INTEGER NOT NULL CHECK(seen_ms>=0), version INTEGER NOT NULL DEFAULT 0 CHECK(version>=0),
    PRIMARY KEY(environment_id,name)
) STRICT, WITHOUT ROWID;
CREATE INDEX desk_pictures_seen ON desk_pictures(seen_ms,environment_id,name);
CREATE TABLE desk_erasure (
    environment_id TEXT PRIMARY KEY NOT NULL CHECK(length(environment_id)=26),
    recorded_ms INTEGER NOT NULL CHECK(recorded_ms>=0),
    files_done INTEGER NOT NULL CHECK(files_done IN (0,1)),
    works_done INTEGER NOT NULL CHECK(works_done IN (0,1))
) STRICT, WITHOUT ROWID;
CREATE TABLE desk_erasure_works (
    environment_id TEXT NOT NULL REFERENCES desk_erasure(environment_id) ON DELETE CASCADE,
    work_id TEXT NOT NULL CHECK(length(work_id)=26), media_done INTEGER NOT NULL DEFAULT 0 CHECK(media_done IN (0,1)),
    PRIMARY KEY(environment_id,work_id)
) STRICT, WITHOUT ROWID;
CREATE VIRTUAL TABLE desk_fts USING fts5(environment UNINDEXED, text, tokenize='unicode61 remove_diacritics 2', prefix='2 3');
CREATE TRIGGER desk_fts_forget AFTER DELETE ON work_environments BEGIN
    DELETE FROM desk_fts WHERE environment=OLD.id;
END;
CREATE TRIGGER desk_erasure_capacity BEFORE INSERT ON desk_erasure
WHEN NOT EXISTS(SELECT 1 FROM desk_erasure WHERE environment_id=NEW.environment_id)
 AND (SELECT count(*) FROM desk_erasure)>=4096
BEGIN SELECT RAISE(ABORT,'Desk erasure capacity'); END;
CREATE TABLE desk_payload_usage (
    id INTEGER PRIMARY KEY CHECK(id=1),
    bytes INTEGER NOT NULL CHECK(bytes>=0)
) STRICT;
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
CREATE TABLE desk_fetched_cleanup (
    resource_id TEXT PRIMARY KEY REFERENCES user_resources(id) ON DELETE CASCADE,
    environment_id TEXT NOT NULL REFERENCES desk_erasure(environment_id) ON DELETE RESTRICT
) STRICT, WITHOUT ROWID;
CREATE INDEX desk_resource_receipts ON user_resource_receipts(resource_id, request_id);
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
CREATE TRIGGER desk_payload_growth BEFORE UPDATE ON desk_payload_usage
WHEN NEW.bytes>67108864 AND NEW.bytes>OLD.bytes
BEGIN SELECT RAISE(ABORT,'CHECK constraint failed: desk_payload_budget'); END;
CREATE TRIGGER works_capacity BEFORE INSERT ON works
         WHEN (SELECT count(*) FROM works)>=2048
         BEGIN SELECT RAISE(ABORT,'Work capacity exceeded'); END;
CREATE TRIGGER desk_agents_capacity_insert BEFORE INSERT ON work_environments
         WHEN (SELECT count(*) FROM json_each(CASE WHEN json_valid(NEW.body)
              THEN NEW.body ELSE '{}' END, '$.elements')
              WHERE json_extract(CASE WHEN type='object' THEN value ELSE '{}' END,
                                 '$.reference.kind')='objective')>32
         BEGIN SELECT RAISE(ABORT,'Desk agent capacity'); END;
CREATE TRIGGER desk_agents_capacity_update BEFORE UPDATE OF body ON work_environments
         WHEN (SELECT count(*) FROM json_each(CASE WHEN json_valid(NEW.body)
              THEN NEW.body ELSE '{}' END, '$.elements')
              WHERE json_extract(CASE WHEN type='object' THEN value ELSE '{}' END,
                                 '$.reference.kind')='objective')>32 AND (SELECT count(*) FROM json_each(CASE WHEN json_valid(NEW.body)
              THEN NEW.body ELSE '{}' END, '$.elements')
              WHERE json_extract(CASE WHEN type='object' THEN value ELSE '{}' END,
                                 '$.reference.kind')='objective')>(SELECT count(*) FROM json_each(CASE WHEN json_valid(OLD.body)
              THEN OLD.body ELSE '{}' END, '$.elements')
              WHERE json_extract(CASE WHEN type='object' THEN value ELSE '{}' END,
                                 '$.reference.kind')='objective')
         BEGIN SELECT RAISE(ABORT,'Desk agent capacity'); END;
CREATE TABLE desk_agent_commands (
            command_id TEXT PRIMARY KEY CHECK(length(CAST(command_id AS BLOB))=26),
            environment_id TEXT NOT NULL REFERENCES work_environments(id) ON DELETE CASCADE,
            work_id TEXT UNIQUE REFERENCES works(id) ON DELETE SET NULL,
            digest BLOB NOT NULL CHECK(length(digest)=32),
            root_id TEXT CHECK(root_id IS NULL OR length(CAST(root_id AS BLOB))=26),
            about_id TEXT CHECK(about_id IS NULL OR length(CAST(about_id AS BLOB))=26),
            context TEXT NOT NULL CHECK(length(CAST(context AS BLOB))<=4096)
         ) STRICT, WITHOUT ROWID;
CREATE INDEX desk_agent_commands_by_desk
            ON desk_agent_commands(environment_id, root_id);
CREATE TRIGGER desk_agent_commands_capacity BEFORE INSERT ON desk_agent_commands
         WHEN (SELECT count(*) FROM desk_agent_commands)>=8192
         BEGIN SELECT RAISE(ABORT,'Desk command capacity'); END;
CREATE TRIGGER desk_agent_commands_scrub AFTER UPDATE OF work_id ON desk_agent_commands
         WHEN NEW.work_id IS NULL
         BEGIN UPDATE desk_agent_commands SET digest=zeroblob(32),root_id=NULL,about_id=NULL,context='[]'
               WHERE command_id=NEW.command_id; END;
CREATE TABLE desk_agent_starts (
            command_id TEXT PRIMARY KEY CHECK(length(command_id)=26),
            profile_id TEXT NOT NULL CHECK(length(profile_id)=26),
            space_id TEXT NOT NULL CHECK(length(space_id)=26),
            environment_id TEXT NOT NULL CHECK(length(environment_id)=26),
            work_id TEXT NOT NULL REFERENCES works(id) ON DELETE CASCADE,
            owner_session TEXT NOT NULL CHECK(length(owner_session)=26),
            state TEXT NOT NULL CHECK(state IN ('pending','cancelled','consumed')),
            execution_id TEXT CHECK(execution_id IS NULL OR length(execution_id)=26),
            cancel_command_id TEXT CHECK(cancel_command_id IS NULL OR length(cancel_command_id)=26),
            CHECK((state='consumed')=(execution_id IS NOT NULL)),
            CHECK(cancel_command_id IS NULL OR state='cancelled')
         ) STRICT, WITHOUT ROWID;
CREATE INDEX desk_agent_starts_by_work ON desk_agent_starts(work_id,state);
CREATE UNIQUE INDEX desk_agent_one_pending_start
            ON desk_agent_starts(work_id,owner_session) WHERE state='pending';
CREATE INDEX desk_agent_starts_by_desk ON desk_agent_starts(environment_id,state);
CREATE TRIGGER desk_agent_starts_capacity BEFORE INSERT ON desk_agent_starts
         WHEN (SELECT count(*) FROM desk_agent_starts)>=8192
         BEGIN SELECT RAISE(ABORT,'Desk command capacity'); END;
CREATE TABLE work_human_waits (
            work_id TEXT NOT NULL REFERENCES works(id) ON DELETE CASCADE,
            execution_id TEXT NOT NULL CHECK(length(execution_id)=26),
            step_id TEXT NOT NULL CHECK(length(step_id)=26),
            deadline_tick_ms INTEGER NOT NULL CHECK(deadline_tick_ms>=0),
            PRIMARY KEY (work_id,execution_id,step_id)
         ) STRICT, WITHOUT ROWID;
CREATE TABLE agent_sessions(
    id TEXT PRIMARY KEY NOT NULL CHECK(length(id)=26),
    space TEXT NOT NULL CHECK(length(space)=26), provider TEXT NOT NULL CHECK(provider IN ('codex','claude','acp')), acp_agent TEXT,
    program TEXT NOT NULL, version TEXT, native_id TEXT,
    origin TEXT NOT NULL CHECK(origin IN ('new','continued','forked')), origin_native TEXT,
    folder TEXT NOT NULL, title TEXT NOT NULL, model TEXT, effort TEXT, mode TEXT NOT NULL,
    state TEXT NOT NULL, failure TEXT, browser_access INTEGER NOT NULL DEFAULT 0,
    pair TEXT, pair_role TEXT, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
    last_text TEXT NOT NULL DEFAULT '', attention TEXT, last_turn_at TEXT
, request TEXT NOT NULL DEFAULT '' CHECK(length(request)<=2000), tail TEXT NOT NULL DEFAULT '[]' CHECK(length(CAST(tail AS BLOB))<=16384), startup_draft BLOB CHECK(length(startup_draft)<=2097152), home_task TEXT CHECK(home_task IS NULL OR length(home_task)=26), task TEXT CHECK(task IS NULL OR length(task)=26), home_desk TEXT REFERENCES work_environments(id) ON DELETE SET NULL, parent_native TEXT CHECK(length(CAST(parent_native AS BLOB)) <= 512)) STRICT;
CREATE UNIQUE INDEX agent_native_identity ON agent_sessions(provider,ifnull(acp_agent,''),native_id);
CREATE INDEX agent_sessions_space ON agent_sessions(space,updated_at);
CREATE TRIGGER agent_session_capacity BEFORE INSERT ON agent_sessions
WHEN (SELECT count(*) FROM agent_sessions)>=512
BEGIN SELECT RAISE(ABORT,'session capacity'); END;
CREATE TABLE agent_session_items(
    session TEXT NOT NULL REFERENCES agent_sessions(id) ON DELETE CASCADE,
    seq INTEGER NOT NULL, item_id TEXT NOT NULL, status TEXT NOT NULL,
    body BLOB NOT NULL CHECK(length(body) BETWEEN 1 AND 65536),
    PRIMARY KEY(session,seq)
) STRICT;
CREATE TABLE agent_pairs(id TEXT PRIMARY KEY NOT NULL,name TEXT NOT NULL,builder TEXT NOT NULL,
    reviewer TEXT NOT NULL,prompt TEXT NOT NULL,max_rounds INTEGER NOT NULL CHECK(max_rounds BETWEEN 1 AND 6)) STRICT;
CREATE TABLE agent_folder_trust(folder TEXT PRIMARY KEY NOT NULL,trusted_at TEXT NOT NULL) STRICT;
CREATE TABLE agent_acp_agents(id TEXT PRIMARY KEY NOT NULL,name TEXT NOT NULL,program TEXT NOT NULL,args TEXT NOT NULL) STRICT;
CREATE TABLE map_glance (
    key BLOB PRIMARY KEY CHECK(typeof(key)='blob' AND length(key)=8),
    at INTEGER NOT NULL,
    glance BLOB NOT NULL CHECK(typeof(glance)='blob' AND length(glance) BETWEEN 1 AND 4096),
    node_picture TEXT CHECK(length(node_picture)=64 AND node_picture NOT GLOB '*[^0-9a-f]*'),
    card_picture TEXT CHECK(length(card_picture)=64 AND card_picture NOT GLOB '*[^0-9a-f]*'),
    colour INTEGER CHECK(colour BETWEEN 0 AND 16777215)
) WITHOUT ROWID;
CREATE INDEX map_glance_age ON map_glance(at);
CREATE TABLE map_robots (
    origin TEXT PRIMARY KEY CHECK(length(origin) BETWEEN 1 AND 261),
    at INTEGER NOT NULL,
    rules BLOB NOT NULL CHECK(typeof(rules)='blob' AND length(rules)<=65536)
) WITHOUT ROWID;
CREATE INDEX map_robots_age ON map_robots(at);
CREATE TABLE map_site (
    place TEXT PRIMARY KEY CHECK(length(place)=64 AND place NOT GLOB '*[^0-9a-f]*'),
    at INTEGER NOT NULL,
    memo BLOB NOT NULL CHECK(typeof(memo)='blob' AND length(memo) BETWEEN 1 AND 262144)
) WITHOUT ROWID;
CREATE INDEX map_site_age ON map_site(at);
CREATE TABLE map_picture (
    digest TEXT PRIMARY KEY CHECK(length(digest)=64 AND digest NOT GLOB '*[^0-9a-f]*'),
    used INTEGER NOT NULL,
    bytes INTEGER NOT NULL CHECK(bytes BETWEEN 1 AND 73728)
) WITHOUT ROWID;
CREATE TABLE tab_preview (
    tab BLOB PRIMARY KEY CHECK(length(tab)=16),
    address BLOB NOT NULL CHECK(length(address)=32),
    digest TEXT NOT NULL CHECK(length(digest)=64 AND digest NOT GLOB '*[^0-9a-f]*'),
    used INTEGER NOT NULL,
    bytes INTEGER NOT NULL CHECK(bytes BETWEEN 1 AND 81920)
) WITHOUT ROWID;
CREATE TABLE areas (
  space TEXT PRIMARY KEY NOT NULL CHECK(length(space)=26),
  revision INTEGER NOT NULL CHECK(revision>0),
  body TEXT NOT NULL CHECK(json_valid(body) AND length(CAST(body AS BLOB))<=65536),  -- AreaSettings minus space/revision
  updated_ms INTEGER NOT NULL
) STRICT, WITHOUT ROWID;
CREATE TRIGGER areas_capacity BEFORE INSERT ON areas WHEN (SELECT count(*) FROM areas)>=128 AND NOT EXISTS(SELECT 1 FROM areas WHERE space=NEW.space)
BEGIN SELECT RAISE(ABORT,'area capacity'); END;
CREATE INDEX projects_area ON projects(area,deleted,state);
CREATE TRIGGER projects_capacity BEFORE INSERT ON projects WHEN (SELECT count(*) FROM projects)>=512
BEGIN SELECT RAISE(ABORT,'project capacity'); END;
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
CREATE INDEX agent_sessions_home ON agent_sessions(home_task) WHERE home_task IS NOT NULL;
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
CREATE TABLE github_links (
  id TEXT PRIMARY KEY NOT NULL CHECK(length(id)=26),           -- = task_links.id of kind 'github'
  task TEXT NOT NULL CHECK(length(task)=26),
  kind TEXT NOT NULL CHECK(kind IN ('issue','pull')),
  owner TEXT NOT NULL CHECK(length(owner) BETWEEN 1 AND 100), repo TEXT NOT NULL CHECK(length(repo) BETWEEN 1 AND 100),
  number INTEGER NOT NULL CHECK(number BETWEEN 1 AND 4294967295),
  node TEXT CHECK(node IS NULL OR length(node)<=64),
  title TEXT NOT NULL DEFAULT '' CHECK(length(CAST(title AS BLOB))<=1024),
  state TEXT CHECK(state IS NULL OR state IN ('open','closed','merged')),
  state_reason TEXT CHECK(state_reason IS NULL OR state_reason IN ('completed','not_planned','reopened')),
  draft INTEGER NOT NULL DEFAULT 0 CHECK(draft IN (0,1)),
  author TEXT CHECK(author IS NULL OR length(author)<=64),
  remote_updated TEXT, last_comment TEXT CHECK(last_comment IS NULL OR length(last_comment)<=64),
  synced_ms INTEGER, error TEXT CHECK(error IS NULL OR error IN ('auth','not_found','forbidden','rate','offline','invalid')),
  UNIQUE(owner COLLATE NOCASE, repo COLLATE NOCASE, number)
) STRICT;
CREATE INDEX github_links_task ON github_links(task);
CREATE TABLE github_outbox (
  id INTEGER PRIMARY KEY, link TEXT NOT NULL CHECK(length(link)=26),
  field TEXT NOT NULL CHECK(field IN ('title','state','comment')),
  value TEXT NOT NULL CHECK(length(CAST(value AS BLOB)) BETWEEN 1 AND 8192),
  queued_ms INTEGER NOT NULL, attempts INTEGER NOT NULL DEFAULT 0, next_ms INTEGER NOT NULL,
  failure TEXT
) STRICT;
CREATE UNIQUE INDEX github_outbox_coalesce ON github_outbox(link,field) WHERE field!='comment';
CREATE TABLE github_account (
  id INTEGER PRIMARY KEY CHECK(id=1), login TEXT CHECK(login IS NULL OR length(login)<=64), user_id INTEGER,
  state TEXT NOT NULL CHECK(state IN ('disconnected','connected','paused')),
  notifications_modified TEXT, poll_s INTEGER, rate_remaining INTEGER, rate_reset_ms INTEGER
) STRICT;
CREATE TRIGGER github_links_capacity BEFORE INSERT ON github_links
WHEN (SELECT count(*) FROM github_links)>=2000 OR (SELECT count(*) FROM github_links WHERE task=NEW.task)>=4
BEGIN SELECT RAISE(ABORT,'github link capacity'); END;
CREATE TRIGGER github_outbox_capacity BEFORE INSERT ON github_outbox
WHEN (SELECT count(*) FROM github_outbox)>=256 AND
    (NEW.field='comment' OR NOT EXISTS(SELECT 1 FROM github_outbox WHERE link=NEW.link AND field=NEW.field))
BEGIN SELECT RAISE(ABORT,'github outbox capacity'); END;
CREATE TRIGGER remove_github_link AFTER DELETE ON task_links WHEN OLD.kind='github' BEGIN
    DELETE FROM github_outbox WHERE link=OLD.id;
    DELETE FROM github_links WHERE id=OLD.id;
END;
CREATE TABLE github_seen_comments (
    task TEXT NOT NULL CHECK(length(task)=26),
    node TEXT NOT NULL CHECK(length(node) BETWEEN 1 AND 64),
    PRIMARY KEY(task,node)
) STRICT, WITHOUT ROWID;
CREATE TRIGGER remove_github_comments AFTER DELETE ON user_resources WHEN OLD.kind='task' BEGIN
    DELETE FROM github_seen_comments WHERE task=OLD.id;
END;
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
, grant_hash BLOB CHECK(grant_hash IS NULL OR length(grant_hash)=32), result_grant BLOB CHECK(result_grant IS NULL OR length(result_grant)=32)) STRICT;
CREATE INDEX automations_by_area ON automations(area,id);
CREATE TRIGGER automation_close_waiting BEFORE DELETE ON automations BEGIN
    UPDATE inbox_items SET state=CASE WHEN state='open' THEN 'expired' ELSE state END,
        closed_ms=coalesce(closed_ms,CAST(unixepoch('subsec')*1000 AS INTEGER)),
        revision=revision+1,dedupe=NULL WHERE dedupe='automation-wait:'||OLD.id;
END;
CREATE TRIGGER automations_capacity BEFORE INSERT ON automations
WHEN (SELECT count(*) FROM automations)>=64
BEGIN SELECT RAISE(ABORT,'automation capacity'); END;
CREATE TABLE automation_versions (
    automation TEXT NOT NULL REFERENCES automations(id) ON DELETE CASCADE,
    version INTEGER NOT NULL,
    text TEXT NOT NULL CHECK(length(CAST(text AS BLOB)) BETWEEN 1 AND 8192), data TEXT CHECK(data IS NULL OR (json_valid(data) AND length(CAST(data AS BLOB)) <= 8192)),
    PRIMARY KEY (automation,version)
) STRICT, WITHOUT ROWID;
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
CREATE INDEX automation_runs_parent ON automation_runs(automation);
CREATE UNIQUE INDEX automation_active ON automation_runs(automation) WHERE status IN ('queued','running','waiting_on_you');
CREATE TRIGGER automation_run_retention AFTER INSERT ON automation_runs BEGIN
    DELETE FROM automation_runs WHERE rowid IN (SELECT rowid FROM automation_runs
        WHERE automation=NEW.automation ORDER BY rowid DESC LIMIT -1 OFFSET 200);
    DELETE FROM automation_versions WHERE automation=NEW.automation
        AND version!=(SELECT result_version FROM automations WHERE id=NEW.automation)
        AND version NOT IN (SELECT output_version FROM automation_runs WHERE automation=NEW.automation AND output_version IS NOT NULL);
END;
CREATE TABLE desk_threads (
    id TEXT PRIMARY KEY CHECK(length(id)=26),
    desk TEXT NOT NULL REFERENCES work_environments(id) ON DELETE CASCADE,
    title TEXT NOT NULL,
    created INTEGER NOT NULL,
    updated INTEGER NOT NULL,
    UNIQUE(desk,id)
) STRICT;
CREATE INDEX desk_threads_recent ON desk_threads(desk,updated DESC,id DESC);
CREATE TABLE desk_moments (
    id TEXT PRIMARY KEY,
    desk TEXT NOT NULL,
    thread TEXT NOT NULL,
    at INTEGER NOT NULL,
    source TEXT REFERENCES desk_moments(id) ON DELETE SET NULL,
    search TEXT UNIQUE REFERENCES desk_searches(id) ON DELETE CASCADE,
    work TEXT UNIQUE REFERENCES works(id) ON DELETE CASCADE,
    CHECK((search IS NULL)!=(work IS NULL) AND id=coalesce(search,work)),
    FOREIGN KEY(desk,thread) REFERENCES desk_threads(desk,id) ON DELETE CASCADE
) STRICT;
CREATE INDEX desk_moments_recent ON desk_moments(desk,at DESC,id DESC);
CREATE INDEX desk_thread_moments ON desk_moments(thread,at DESC,id DESC);
CREATE TRIGGER desk_moment_removed AFTER DELETE ON desk_moments BEGIN
    DELETE FROM desk_threads WHERE id=OLD.thread AND NOT EXISTS(SELECT 1 FROM desk_moments WHERE thread=OLD.thread);
END;
CREATE TABLE moment_contacts (
    moment TEXT NOT NULL REFERENCES desk_moments(id) ON DELETE CASCADE,
    host TEXT NOT NULL CHECK(length(CAST(host AS BLOB)) BETWEEN 1 AND 253),
    kind INTEGER NOT NULL CHECK(kind BETWEEN 0 AND 3),
    PRIMARY KEY(moment,host,kind)
) STRICT, WITHOUT ROWID;
CREATE TABLE page_frames (
    page TEXT PRIMARY KEY REFERENCES desk_pages(id) ON DELETE CASCADE,
    name TEXT UNIQUE NOT NULL,
    bytes BLOB NOT NULL CHECK(length(bytes) BETWEEN 1 AND 81920),
    captured INTEGER NOT NULL,
    used INTEGER NOT NULL
) STRICT;
CREATE INDEX page_frames_lru ON page_frames(used,page);
CREATE TABLE page_frame_usage (
    id INTEGER PRIMARY KEY CHECK(id=1), bytes INTEGER NOT NULL CHECK(bytes>=0)
) STRICT;
CREATE TRIGGER page_frame_added AFTER INSERT ON page_frames BEGIN
    UPDATE page_frame_usage SET bytes=bytes+length(NEW.bytes) WHERE id=1;
END;
CREATE TRIGGER page_frame_removed AFTER DELETE ON page_frames BEGIN
    UPDATE page_frame_usage SET bytes=bytes-length(OLD.bytes) WHERE id=1;
END;
CREATE INDEX agent_sessions_home_desk ON agent_sessions(home_desk) WHERE home_desk IS NOT NULL;
CREATE TABLE agent_links(
    id TEXT PRIMARY KEY NOT NULL CHECK(length(id)=26),
    desk TEXT NOT NULL REFERENCES work_environments(id) ON DELETE CASCADE,
    source TEXT NOT NULL REFERENCES agent_sessions(id) ON DELETE CASCADE,
    target TEXT NOT NULL REFERENCES agent_sessions(id) ON DELETE CASCADE CHECK(target<>source),
    back INTEGER NOT NULL CHECK(back IN (0,1)),
    max_rounds INTEGER NOT NULL CHECK(max_rounds BETWEEN 1 AND 8),
    round INTEGER NOT NULL CHECK(round BETWEEN 1 AND 8),
    state TEXT NOT NULL CHECK(state IN ('idle','passing','reviewing','returning','passed','stopped','needs_you')),
    UNIQUE(desk,source,target)
) STRICT;
INSERT INTO github_account VALUES(1,NULL,NULL,'disconnected',NULL,NULL,NULL,NULL);
INSERT INTO page_permission_catalog VALUES(1,1);
INSERT INTO userscript_catalog VALUES(1,1);
INSERT INTO page_frame_usage VALUES(1,0);
INSERT INTO desk_payload_usage VALUES(1,0);
INSERT INTO work_payload_usage VALUES(1,0);
INSERT INTO user_resource_usage VALUES(1,0);
INSERT INTO task_activity_usage VALUES(1,0);
INSERT INTO history_usage VALUES(1,0);
INSERT INTO desk_fts(desk_fts, rank) VALUES ('secure-delete', 1);
INSERT INTO resource_titles_fts(resource_titles_fts) VALUES ('rebuild');
INSERT INTO resource_titles_fts(resource_titles_fts, rank) VALUES ('secure-delete', 1);
PRAGMA user_version=55;
