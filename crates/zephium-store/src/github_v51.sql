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
INSERT INTO github_account(id,state) VALUES(1,'disconnected');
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
