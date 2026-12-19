DROP INDEX one_today;
CREATE UNIQUE INDEX one_today ON workspaces(space_id,day)
    WHERE day IS NOT NULL AND removed=0 AND archived=0;

CREATE TABLE app_pages (
    app TEXT PRIMARY KEY REFERENCES apps(id) ON DELETE CASCADE,
    view_id TEXT NOT NULL UNIQUE,
    page TEXT NOT NULL UNIQUE REFERENCES pages(id),
    opened INTEGER NOT NULL CHECK(opened IN (0,1)),
    muted INTEGER NOT NULL DEFAULT 0 CHECK(muted IN (0,1))
) STRICT;
CREATE TABLE space_home (
    space TEXT PRIMARY KEY REFERENCES spaces(id) ON DELETE CASCADE,
    workspace TEXT REFERENCES workspaces(id),
    app TEXT REFERENCES app_pages(app) ON DELETE SET NULL,
    scroll INTEGER NOT NULL DEFAULT 0 CHECK(scroll BETWEEN 0 AND 4294967295)
) STRICT;
CREATE TABLE workflow_occurrences (
    workflow TEXT PRIMARY KEY REFERENCES workflows(id) ON DELETE CASCADE,
    day TEXT NOT NULL, minute INTEGER NOT NULL CHECK(minute BETWEEN 0 AND 1439)
) STRICT;
ALTER TABLE placements ADD COLUMN ordinal INTEGER NOT NULL DEFAULT 0;
ALTER TABLE placements ADD COLUMN kept INTEGER NOT NULL DEFAULT 0 CHECK(kept IN (0,1));
-- A child opened by the person uses their session. A run's children are anonymous.
UPDATE placements SET kept=1 WHERE card IN (
    SELECT c.id FROM cards c LEFT JOIN pages u ON u.id=c.kind ->> '$.Page'
    WHERE c.origin ->> '$.Agent' IS NULL AND (c.kind ->> '$.Answer' IS NOT NULL
        OR (u.id IS NOT NULL AND (c.origin ->> '$.Card' IS NULL OR u.anonymous=0)))
);
WITH ranked AS MATERIALIZED (
    SELECT workspace,card,row_number() OVER (PARTITION BY workspace ORDER BY card) AS n
    FROM placements
)
UPDATE placements SET ordinal=(SELECT n FROM ranked r
    WHERE r.workspace=placements.workspace AND r.card=placements.card);
CREATE INDEX outline_order ON placements(workspace,ordinal) WHERE removed=0;

-- The last document wins when the same tile used to have several cards.
WITH ranked AS (
    SELECT a.id app,c.id view_id,u.id page,p.removed=0 opened,
        row_number() OVER (PARTITION BY a.id ORDER BY p.removed=0 DESC,
            p.opened DESC,p.changed DESC,c.id DESC) AS priority
    FROM cards c JOIN apps a ON a.id=c.origin ->> '$.App'
    JOIN pages u ON u.id=c.kind ->> '$.Page' AND u.anonymous=0
    JOIN placements p ON p.card=c.id
)
INSERT INTO app_pages(app,view_id,page,opened)
    SELECT app,view_id,page,opened FROM ranked WHERE priority=1;

INSERT INTO space_home(space,workspace,app)
    SELECT w.space_id,w.id,(
        SELECT a.app FROM placements p JOIN cards c ON c.id=p.card
        JOIN app_pages a ON a.app=c.origin ->> '$.App' AND a.opened=1
        WHERE p.workspace=w.id AND p.removed=0 AND p.opened=1
        ORDER BY p.changed DESC LIMIT 1)
    FROM live_workspaces w WHERE w.archived=0 AND w.id=(
        SELECT b.id FROM live_workspaces b WHERE b.space_id=w.space_id AND b.archived=0
        ORDER BY b.id IS (SELECT last_workspace FROM product) DESC,b.opened_ms DESC,b.id LIMIT 1);
UPDATE product SET last_workspace=(SELECT workspace FROM space_home WHERE space=last_space);

CREATE TEMP TABLE former_app(id TEXT PRIMARY KEY) WITHOUT ROWID;
INSERT INTO former_app SELECT c.id FROM cards c JOIN app_pages a ON a.app=c.origin ->> '$.App'
    WHERE c.kind ->> '$.Page' IS NOT NULL;
DELETE FROM connections WHERE source IN former_app OR target IN former_app;
DELETE FROM canvas_undo WHERE EXISTS(
    SELECT 1 FROM json_tree(step) WHERE atom IN former_app
) OR (step='"Opened"' AND revision IN (SELECT revision FROM opened_cards WHERE card IN former_app)
    AND revision NOT IN (SELECT revision FROM opened_cards WHERE card NOT IN former_app));
DELETE FROM opened_cards WHERE card IN former_app;
DELETE FROM placements WHERE card IN former_app;
DELETE FROM cards WHERE id IN former_app;
UPDATE cards SET origin='"Field"' WHERE origin ->> '$.Card' IN former_app
    OR origin ->> '$.App' IS NOT NULL;
DROP TABLE former_app;
PRAGMA user_version=65;
