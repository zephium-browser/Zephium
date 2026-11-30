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
ALTER TABLE desk_pages ADD COLUMN scroll INTEGER NOT NULL DEFAULT 0;
ALTER TABLE desk_pages ADD COLUMN pinned INTEGER NOT NULL DEFAULT 0 CHECK(pinned IN (0,1));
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
INSERT INTO page_frame_usage VALUES(1,0);
CREATE TRIGGER page_frame_added AFTER INSERT ON page_frames BEGIN
    UPDATE page_frame_usage SET bytes=bytes+length(NEW.bytes) WHERE id=1;
END;
CREATE TRIGGER page_frame_removed AFTER DELETE ON page_frames BEGIN
    UPDATE page_frame_usage SET bytes=bytes-length(OLD.bytes) WHERE id=1;
END;
