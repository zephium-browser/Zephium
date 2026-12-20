CREATE TABLE watches (
    id TEXT NOT NULL,
    ordinal INTEGER NOT NULL CHECK(ordinal=0),
    body TEXT NOT NULL CHECK(json_valid(body) AND length(CAST(body AS BLOB)) BETWEEN 1 AND 4194304),
    PRIMARY KEY(id,ordinal)
) STRICT, WITHOUT ROWID;
PRAGMA user_version=68;
