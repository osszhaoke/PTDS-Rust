CREATE TABLE whoop10_migration(
 singleton INTEGER PRIMARY KEY CHECK(singleton=1),
 request_id TEXT NOT NULL UNIQUE REFERENCES confirmation(request_id),
 audit_seq INTEGER NOT NULL UNIQUE REFERENCES access_event(seq),
 grant_file TEXT NOT NULL CHECK(length(CAST(grant_file AS BLOB)) BETWEEN 1 AND 16384 AND json_valid(grant_file))
) STRICT;
CREATE TRIGGER whoop10_migration_no_update BEFORE UPDATE ON whoop10_migration BEGIN SELECT RAISE(ABORT,'APPEND_ONLY'); END;
CREATE TRIGGER whoop10_migration_no_delete BEFORE DELETE ON whoop10_migration BEGIN SELECT RAISE(ABORT,'APPEND_ONLY'); END;
