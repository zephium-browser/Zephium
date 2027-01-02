-- Every change of a canvas is kept as one small step: what was there before,
-- what is there since, when, and by whom. The triggers write them, so that no
-- edit can forget to. Words of notes are not among them.
CREATE TABLE steps (
    id INTEGER PRIMARY KEY,
    workspace TEXT NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
    revision INTEGER NOT NULL,
    at INTEGER NOT NULL,
    who TEXT NOT NULL,
    -- 'did', or 'undid' and 'redid' where it only plays another one.
    kind TEXT NOT NULL DEFAULT 'did' CHECK(kind IN ('did','undid','redid')),
    -- The revision it was taken back in.
    undone INTEGER NOT NULL DEFAULT 0,
    -- What it changed elsewhere than on a canvas.
    also TEXT CHECK(also IS NULL OR json_valid(also)),
    UNIQUE(workspace,revision)
) STRICT;
CREATE INDEX steps_revision ON steps(revision);
CREATE INDEX steps_at ON steps(workspace,at);
CREATE TABLE step_changes (
    step INTEGER NOT NULL REFERENCES steps(id) ON DELETE CASCADE,
    thing TEXT NOT NULL, field TEXT NOT NULL, before ANY, after ANY,
    PRIMARY KEY(step,thing,field)
) STRICT, WITHOUT ROWID;
CREATE INDEX step_things ON step_changes(thing,field);
-- `removed` is 0 for what is there, 1 for what was closed, 2 for what moved to
-- another workspace, 3 for what became an app, 4 for what was not there yet.
-- The edit that is under way. Nothing is kept while there is none.
CREATE TABLE step_now (
    one INTEGER PRIMARY KEY CHECK(one=1),
    workspace TEXT, revision INTEGER NOT NULL, at INTEGER NOT NULL,
    who TEXT NOT NULL, kind TEXT NOT NULL, titles INTEGER NOT NULL
) STRICT;

CREATE TRIGGER step_laid AFTER INSERT ON placements WHEN EXISTS(SELECT 1 FROM step_now)
BEGIN
    INSERT INTO steps(workspace,revision,at,who,kind)
        SELECT NEW.workspace,revision,at,who,kind FROM step_now WHERE true ON CONFLICT DO NOTHING;
    INSERT INTO step_changes
        SELECT s.id,NEW.card,'removed',4,NEW.removed FROM step_now n
        JOIN steps s ON s.workspace=NEW.workspace AND s.revision=n.revision WHERE true
        ON CONFLICT DO UPDATE SET after=excluded.after;
END;
CREATE TRIGGER step_placed AFTER UPDATE OF grouping,bounds,personal,removed,ordinal,kept ON placements
WHEN EXISTS(SELECT 1 FROM step_now) AND (OLD.grouping<>NEW.grouping OR OLD.bounds<>NEW.bounds
    OR OLD.personal<>NEW.personal OR OLD.removed<>NEW.removed OR OLD.ordinal<>NEW.ordinal
    OR OLD.kept<>NEW.kept)
BEGIN
    INSERT INTO steps(workspace,revision,at,who,kind)
        SELECT NEW.workspace,revision,at,who,kind FROM step_now WHERE true ON CONFLICT DO NOTHING;
    INSERT INTO step_changes
        SELECT s.id,NEW.card,f.field,f.before,f.after FROM step_now n
        JOIN steps s ON s.workspace=NEW.workspace AND s.revision=n.revision
        JOIN (SELECT 'row' field,OLD.grouping before,NEW.grouping after
            UNION ALL SELECT 'x',OLD.bounds ->> '$.x',NEW.bounds ->> '$.x'
            UNION ALL SELECT 'y',OLD.bounds ->> '$.y',NEW.bounds ->> '$.y'
            UNION ALL SELECT 'width',OLD.bounds ->> '$.width',NEW.bounds ->> '$.width'
            UNION ALL SELECT 'height',OLD.bounds ->> '$.height',NEW.bounds ->> '$.height'
            UNION ALL SELECT 'hand',OLD.personal,NEW.personal
            UNION ALL SELECT 'removed',OLD.removed,NEW.removed
            UNION ALL SELECT 'order',OLD.ordinal,NEW.ordinal
            UNION ALL SELECT 'kept',OLD.kept,NEW.kept) f
        -- One that only came in this step brings everything with it.
        WHERE f.before IS NOT f.after AND (f.field='removed' OR NOT EXISTS(
            SELECT 1 FROM step_changes c WHERE c.step=s.id AND c.thing=NEW.card
            AND c.field='removed' AND c.before=4))
        ON CONFLICT DO UPDATE SET after=excluded.after;
END;
CREATE TRIGGER step_tied AFTER INSERT ON connections WHEN EXISTS(SELECT 1 FROM step_now WHERE workspace IS NOT NULL)
BEGIN
    INSERT INTO steps(workspace,revision,at,who,kind)
        SELECT workspace,revision,at,who,kind FROM step_now WHERE true ON CONFLICT DO NOTHING;
    INSERT INTO step_changes
        SELECT s.id,NEW.source||'>'||NEW.target,'line',0,1 FROM step_now n
        JOIN steps s ON s.workspace=n.workspace AND s.revision=n.revision WHERE true
        ON CONFLICT DO UPDATE SET after=excluded.after;
END;
CREATE TRIGGER step_untied AFTER DELETE ON connections WHEN EXISTS(SELECT 1 FROM step_now WHERE workspace IS NOT NULL)
BEGIN
    INSERT INTO steps(workspace,revision,at,who,kind)
        SELECT workspace,revision,at,who,kind FROM step_now WHERE true ON CONFLICT DO NOTHING;
    INSERT INTO step_changes
        SELECT s.id,OLD.source||'>'||OLD.target,'line',1,0 FROM step_now n
        JOIN steps s ON s.workspace=n.workspace AND s.revision=n.revision WHERE true
        ON CONFLICT DO UPDATE SET after=excluded.after;
END;
CREATE TRIGGER step_row_named AFTER UPDATE OF name ON card_groups
WHEN OLD.name<>NEW.name AND EXISTS(SELECT 1 FROM step_now)
BEGIN
    INSERT INTO steps(workspace,revision,at,who,kind)
        SELECT NEW.workspace,revision,at,who,kind FROM step_now WHERE true ON CONFLICT DO NOTHING;
    INSERT INTO step_changes
        SELECT s.id,NEW.id,'row_name',OLD.name,NEW.name FROM step_now n
        JOIN steps s ON s.workspace=NEW.workspace AND s.revision=n.revision WHERE true
        ON CONFLICT DO UPDATE SET after=excluded.after;
END;
CREATE TRIGGER step_named AFTER UPDATE OF name ON workspaces
WHEN OLD.name<>NEW.name AND EXISTS(SELECT 1 FROM step_now)
BEGIN
    INSERT INTO steps(workspace,revision,at,who,kind)
        SELECT NEW.id,revision,at,who,kind FROM step_now WHERE true ON CONFLICT DO NOTHING;
    INSERT INTO step_changes
        SELECT s.id,NEW.id,'name',OLD.name,NEW.name FROM step_now n
        JOIN steps s ON s.workspace=NEW.id AND s.revision=n.revision WHERE true
        ON CONFLICT DO UPDATE SET after=excluded.after;
END;
-- A page and a note bring their own names. Only one that somebody gives is a
-- change.
CREATE TRIGGER step_titled AFTER UPDATE OF title ON cards
WHEN OLD.title<>NEW.title AND EXISTS(SELECT 1 FROM step_now WHERE titles AND workspace IS NOT NULL)
BEGIN
    INSERT INTO steps(workspace,revision,at,who,kind)
        SELECT workspace,revision,at,who,kind FROM step_now WHERE true ON CONFLICT DO NOTHING;
    INSERT INTO step_changes
        SELECT s.id,NEW.id,'title',OLD.title,NEW.title FROM step_now n
        JOIN steps s ON s.workspace=n.workspace AND s.revision=n.revision WHERE true
        ON CONFLICT DO UPDATE SET after=excluded.after;
END;
-- What could be taken back until now still can.
INSERT INTO steps(workspace,revision,at,who,also)
    SELECT workspace,revision,at*1000,'person',
        CASE WHEN step ->> '$.AppOrder' IS NOT NULL OR step ->> '$.RemovedApp' IS NOT NULL
            OR step ->> '$.WorkspaceOrder' IS NOT NULL OR step ->> '$.MadeApp' IS NOT NULL
        THEN step END
    FROM canvas_undo WHERE workspace IN (SELECT id FROM workspaces)
    AND (step='"Opened"' OR json_type(step,'$.Removed') IS NOT NULL OR json_type(step,'$.Moved') IS NOT NULL
        OR json_type(step,'$.AppOrder') IS NOT NULL OR json_type(step,'$.RemovedApp') IS NOT NULL
        OR json_type(step,'$.WorkspaceOrder') IS NOT NULL OR json_type(step,'$.MadeApp') IS NOT NULL);
INSERT OR IGNORE INTO step_changes
    SELECT s.id,o.card,'removed',4,0 FROM canvas_undo u JOIN steps s USING(workspace,revision)
    JOIN opened_cards o USING(workspace,revision) WHERE u.step='"Opened"';
INSERT OR IGNORE INTO step_changes
    SELECT s.id,j.value,'removed',0,1 FROM canvas_undo u JOIN steps s USING(workspace,revision)
    JOIN json_each(u.step,'$.Removed') j WHERE json_type(u.step,'$.Removed') IS NOT NULL;
INSERT OR IGNORE INTO step_changes
    SELECT s.id,j.value ->> '$[0]',f.field,
        CASE f.field WHEN 'x' THEN j.value ->> '$[1].x' WHEN 'y' THEN j.value ->> '$[1].y'
            ELSE j.value ->> '$[2]'='Person' END,
        CASE f.field WHEN 'x' THEN j.value ->> '$[3].x' WHEN 'y' THEN j.value ->> '$[3].y' ELSE 1 END
    FROM canvas_undo u JOIN steps s USING(workspace,revision) JOIN json_each(u.step,'$.Moved') j
    JOIN (SELECT 'x' field UNION ALL SELECT 'y' UNION ALL SELECT 'hand') f
    WHERE json_type(u.step,'$.Moved') IS NOT NULL;
DROP TABLE canvas_undo;
-- There is room between two cards, so that one put there moves no other.
UPDATE placements SET ordinal=ordinal*4294967296;
PRAGMA user_version=74;
