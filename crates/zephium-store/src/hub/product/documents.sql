ALTER TABLE pages ADD COLUMN local_pdf TEXT CHECK(local_pdf IS NULL OR
    (url='about:blank' AND anonymous=1 AND length(CAST(local_pdf AS BLOB))<=65536 AND json_valid(local_pdf)));
PRAGMA user_version=72;
