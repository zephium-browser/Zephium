-- A list is told by a colour. Those there are take one after the other.
ALTER TABLE projects ADD COLUMN ink INTEGER NOT NULL DEFAULT 1 CHECK(ink BETWEEN 0 AND 255);
UPDATE projects SET ink=1+(SELECT count(*) FROM projects p WHERE p.area IS projects.area AND p.id<projects.id)%9;
PRAGMA user_version=73;
