CREATE TABLE kept_pages (
    bookmark INTEGER PRIMARY KEY REFERENCES bookmarks(id) ON DELETE CASCADE,
    why TEXT NOT NULL DEFAULT '' CHECK (length(CAST(why AS BLOB)) <= 2048),
    later INTEGER CHECK (later IS NULL OR later >= 0),
    checked INTEGER CHECK (checked IS NULL OR checked >= 0),
    offline INTEGER CHECK (offline IS NULL OR offline >= 0),
    looked INTEGER CHECK (looked IS NULL OR looked >= 0),
    picture BLOB CHECK (picture IS NULL OR length(picture) BETWEEN 1 AND 131072)
) STRICT;
CREATE TABLE visit_searches (
    visit INTEGER PRIMARY KEY REFERENCES history(id) ON DELETE CASCADE,
    words TEXT NOT NULL CHECK (length(CAST(words AS BLOB)) BETWEEN 1 AND 1024)
) STRICT;
CREATE INDEX idx_history_url ON history(url);
CREATE TABLE page_words (
    id INTEGER PRIMARY KEY,
    url TEXT NOT NULL UNIQUE CHECK (length(CAST(url AS BLOB)) BETWEEN 1 AND 8192),
    seen INTEGER NOT NULL CHECK (seen >= 0),
    words TEXT NOT NULL CHECK (length(CAST(words AS BLOB)) BETWEEN 1 AND 12288)
) STRICT;
CREATE INDEX idx_page_words_seen ON page_words(seen);
CREATE VIRTUAL TABLE page_words_fts USING fts5(url, words, content='page_words', content_rowid='id',
    tokenize='unicode61 remove_diacritics 2');
INSERT INTO page_words_fts(page_words_fts, rank) VALUES ('secure-delete', 1);
CREATE TRIGGER page_words_ai AFTER INSERT ON page_words BEGIN
    INSERT INTO page_words_fts(rowid, url, words) VALUES (new.id, new.url, new.words);
END;
CREATE TRIGGER page_words_ad AFTER DELETE ON page_words BEGIN
    INSERT INTO page_words_fts(page_words_fts, rowid, url, words)
        VALUES ('delete', old.id, old.url, old.words);
END;
CREATE TRIGGER page_words_au AFTER UPDATE OF words ON page_words BEGIN
    INSERT INTO page_words_fts(page_words_fts, rowid, url, words)
        VALUES ('delete', old.id, old.url, old.words);
    INSERT INTO page_words_fts(rowid, url, words) VALUES (new.id, new.url, new.words);
END;
CREATE TRIGGER history_forgets_words AFTER DELETE ON history
WHEN NOT EXISTS (SELECT 1 FROM history WHERE url = old.url AND visited_at > old.visited_at)
 AND NOT EXISTS (SELECT 1 FROM bookmarks WHERE url = old.url) BEGIN
    DELETE FROM page_words WHERE url = old.url AND (seen >= old.visited_at
        OR NOT EXISTS (SELECT 1 FROM history WHERE url = old.url));
END;
CREATE TRIGGER bookmarks_forget_words AFTER DELETE ON bookmarks
WHEN old.url IS NOT NULL
 AND NOT EXISTS (SELECT 1 FROM history WHERE url = old.url)
 AND NOT EXISTS (SELECT 1 FROM bookmarks WHERE url = old.url) BEGIN
    DELETE FROM page_words WHERE url = old.url;
END;
CREATE TRIGGER bookmarks_move_on AFTER UPDATE OF url ON bookmarks WHEN new.url IS NOT old.url BEGIN
    UPDATE kept_pages SET checked = NULL, offline = NULL, looked = NULL, picture = NULL
    WHERE bookmark = new.id;
    DELETE FROM page_words WHERE url = old.url
        AND NOT EXISTS (SELECT 1 FROM history WHERE url = old.url)
        AND NOT EXISTS (SELECT 1 FROM bookmarks WHERE url = old.url);
END;
