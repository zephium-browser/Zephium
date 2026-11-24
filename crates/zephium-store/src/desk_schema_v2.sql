-- created_gen orders a desk against session saves and process starts without
-- the clock; NULL is unknown and protects the desk from automatic erasure.
ALTER TABLE work_environments ADD COLUMN created_gen INTEGER CHECK(created_gen IS NULL OR created_gen>=0);
UPDATE work_environments SET created_gen=0;
-- Search and page saves since creation; a delete confirms revision+content_writes.
ALTER TABLE work_environments ADD COLUMN content_writes INTEGER NOT NULL DEFAULT 0 CHECK(content_writes>=0);
-- A picture's file is <name>.<ext> at version 0 and <name>.<version>.<ext> after.
ALTER TABLE desk_pictures ADD COLUMN version INTEGER NOT NULL DEFAULT 0 CHECK(version>=0);
-- 0 while the erased work may still hold protected record media to remove.
ALTER TABLE desk_erasure_works ADD COLUMN media_done INTEGER NOT NULL DEFAULT 0 CHECK(media_done IN (0,1));
