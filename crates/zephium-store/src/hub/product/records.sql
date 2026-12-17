CREATE TABLE outside_runs (
    id TEXT NOT NULL,
    ordinal INTEGER NOT NULL CHECK(ordinal>=0),
    body TEXT NOT NULL CHECK(json_valid(body) AND length(CAST(body AS BLOB)) BETWEEN 1 AND 4194304),
    PRIMARY KEY(id,ordinal)
) STRICT, WITHOUT ROWID;
CREATE TABLE agent_results (
    id TEXT NOT NULL,
    ordinal INTEGER NOT NULL CHECK(ordinal>=0),
    body TEXT NOT NULL CHECK(json_valid(body) AND length(CAST(body AS BLOB)) BETWEEN 1 AND 4194304),
    PRIMARY KEY(id,ordinal)
) STRICT, WITHOUT ROWID;
CREATE TABLE agent_log (
    id TEXT NOT NULL,
    ordinal INTEGER NOT NULL CHECK(ordinal>=0),
    body TEXT NOT NULL CHECK(json_valid(body) AND length(CAST(body AS BLOB)) BETWEEN 1 AND 4194304),
    PRIMARY KEY(id,ordinal)
) STRICT, WITHOUT ROWID;
CREATE TABLE task_details (
    id TEXT NOT NULL,
    ordinal INTEGER NOT NULL CHECK(ordinal>=0),
    body TEXT NOT NULL CHECK(json_valid(body) AND length(CAST(body AS BLOB)) BETWEEN 1 AND 4194304),
    PRIMARY KEY(id,ordinal)
) STRICT, WITHOUT ROWID;
CREATE TABLE task_evidence (
    id TEXT NOT NULL,
    ordinal INTEGER NOT NULL CHECK(ordinal>=0),
    body TEXT NOT NULL CHECK(json_valid(body) AND length(CAST(body AS BLOB)) BETWEEN 1 AND 4194304),
    PRIMARY KEY(id,ordinal)
) STRICT, WITHOUT ROWID;
CREATE TABLE proposals (
    id TEXT NOT NULL,
    ordinal INTEGER NOT NULL CHECK(ordinal>=0),
    body TEXT NOT NULL CHECK(json_valid(body) AND length(CAST(body AS BLOB)) BETWEEN 1 AND 4194304),
    PRIMARY KEY(id,ordinal)
) STRICT, WITHOUT ROWID;
CREATE TABLE knowledge_details (
    id TEXT NOT NULL,
    ordinal INTEGER NOT NULL CHECK(ordinal>=0),
    body TEXT NOT NULL CHECK(json_valid(body) AND length(CAST(body AS BLOB)) BETWEEN 1 AND 4194304),
    PRIMARY KEY(id,ordinal)
) STRICT, WITHOUT ROWID;
CREATE TABLE skills (
    id TEXT NOT NULL,
    ordinal INTEGER NOT NULL CHECK(ordinal>=0),
    body TEXT NOT NULL CHECK(json_valid(body) AND length(CAST(body AS BLOB)) BETWEEN 1 AND 4194304),
    PRIMARY KEY(id,ordinal)
) STRICT, WITHOUT ROWID;
CREATE TABLE product_owners (
    id TEXT NOT NULL,
    ordinal INTEGER NOT NULL CHECK(ordinal>=0),
    body TEXT NOT NULL CHECK(json_valid(body) AND length(CAST(body AS BLOB)) BETWEEN 1 AND 4194304),
    PRIMARY KEY(id,ordinal)
) STRICT, WITHOUT ROWID;
CREATE TABLE knowledge_revisions (
    id TEXT NOT NULL,
    ordinal INTEGER NOT NULL CHECK(ordinal>=0),
    body TEXT NOT NULL CHECK(json_valid(body) AND length(CAST(body AS BLOB)) BETWEEN 1 AND 4194304),
    PRIMARY KEY(id,ordinal)
) STRICT, WITHOUT ROWID;
CREATE TABLE workflow_revisions (
    id TEXT NOT NULL,
    ordinal INTEGER NOT NULL CHECK(ordinal>=0),
    body TEXT NOT NULL CHECK(json_valid(body) AND length(CAST(body AS BLOB)) BETWEEN 1 AND 4194304),
    PRIMARY KEY(id,ordinal)
) STRICT, WITHOUT ROWID;
UPDATE pages SET anonymous=1 WHERE id IN
    (SELECT kind ->> '$.Page' FROM cards WHERE origin = '"External"');
PRAGMA user_version=61;
