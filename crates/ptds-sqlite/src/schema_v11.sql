-- Both parent tables are rebuilt within one exclusive, confirmed synthetic operation.
CREATE TABLE space_files11(
 singleton INTEGER PRIMARY KEY CHECK(singleton=1), space_id TEXT NOT NULL UNIQUE, principal_id TEXT NOT NULL,
 contract TEXT NOT NULL CHECK(contract='0.12.0'), policy TEXT NOT NULL CHECK(policy='R02-PROFILE/4'),
 timezone TEXT NOT NULL CHECK(timezone='UTC'), data_revision INTEGER NOT NULL CHECK(data_revision>=0),
 policy_epoch INTEGER NOT NULL CHECK(policy_epoch>0), business_events INTEGER NOT NULL CHECK(business_events BETWEEN 0 AND 1000000),
 raw_bytes INTEGER NOT NULL CHECK(raw_bytes BETWEEN 0 AND 104857600), version_count INTEGER NOT NULL CHECK(version_count BETWEEN 0 AND 100000),
 history_revision INTEGER NOT NULL CHECK(history_revision>=0), history_dirty INTEGER NOT NULL CHECK(history_dirty IN (0,1)),
 metadata_bound INTEGER NOT NULL CHECK(metadata_bound>=0 AND raw_bytes+metadata_bound<=535822336),
 schema_marker INTEGER NOT NULL CHECK(schema_marker=11), branch_id TEXT NOT NULL,
 origin_snapshot TEXT CHECK(origin_snapshot IS NULL OR json_valid(origin_snapshot)), admission TEXT NOT NULL CHECK(json_valid(admission))
) STRICT;
INSERT INTO space_files11 SELECT singleton,space_id,principal_id,'0.12.0',policy,timezone,data_revision,policy_epoch,business_events,raw_bytes,version_count,history_revision,history_dirty,metadata_bound,11,branch_id,origin_snapshot,admission FROM space;
CREATE TABLE source_files11(source_id TEXT PRIMARY KEY,source_kind TEXT NOT NULL CHECK(source_kind IN ('CSV','XLSX','MANUAL_CORRECTION','IMAGE_OCR','SYNTHETIC_EVENT','PROVIDER_API')),content_sha256 TEXT NOT NULL,byte_length INTEGER NOT NULL CHECK(byte_length BETWEEN 0 AND 10485760),original BLOB,availability TEXT NOT NULL CHECK(availability IN ('AVAILABLE','UNAVAILABLE')),locations TEXT NOT NULL CHECK(json_valid(locations)),bom INTEGER NOT NULL CHECK(bom IN (0,1)),replaces_source TEXT REFERENCES source(source_id),recorded_at TEXT NOT NULL,CHECK((original IS NOT NULL AND availability='AVAILABLE' AND length(original)=byte_length) OR (original IS NULL AND availability='UNAVAILABLE'))) STRICT;
INSERT INTO source_files11 SELECT * FROM source;
DROP TABLE source;
ALTER TABLE source_files11 RENAME TO source;
DROP TABLE space;
ALTER TABLE space_files11 RENAME TO space;
CREATE TABLE file11_migration(singleton INTEGER PRIMARY KEY CHECK(singleton=1),previous INTEGER NOT NULL CHECK(previous IN(8,9,10)),request_id TEXT NOT NULL UNIQUE REFERENCES confirmation(request_id),audit_seq INTEGER NOT NULL UNIQUE REFERENCES access_event(seq)) STRICT;
CREATE TRIGGER file11_fixed BEFORE UPDATE ON file11_migration BEGIN SELECT RAISE(ABORT,'APPEND_ONLY'); END;
CREATE TRIGGER file11_keep BEFORE DELETE ON file11_migration BEGIN SELECT RAISE(ABORT,'APPEND_ONLY'); END;
