CREATE TABLE outside_questions (
    run TEXT PRIMARY KEY REFERENCES runs(id) ON DELETE CASCADE,
    id TEXT NOT NULL, client TEXT NOT NULL,
    words TEXT NOT NULL CHECK(length(CAST(words AS BLOB)) BETWEEN 1 AND 512),
    choices TEXT NOT NULL CHECK(json_valid(choices) AND json_array_length(choices)<=4 AND length(choices)<=4096),
    answer TEXT CHECK(answer IS NULL OR (json_valid(answer) AND length(answer)<=24592))
) STRICT, WITHOUT ROWID;
CREATE TRIGGER end_question AFTER UPDATE OF finished ON runs WHEN NEW.finished IS NOT NULL
AND EXISTS (SELECT 1 FROM outside_questions WHERE run=NEW.id)
BEGIN
    UPDATE remote_work SET line='' WHERE run=NEW.id;
    DELETE FROM outside_questions WHERE run=NEW.id;
END;
PRAGMA user_version=71;
