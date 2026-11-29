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
