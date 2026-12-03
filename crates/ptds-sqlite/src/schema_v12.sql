-- Executed only inside the exclusive, confirmed migration transaction.
CREATE TABLE space_whoop12(
 singleton INTEGER PRIMARY KEY CHECK(singleton=1), space_id TEXT NOT NULL UNIQUE, principal_id TEXT NOT NULL,
 contract TEXT NOT NULL CHECK(contract='0.13.0'), policy TEXT NOT NULL CHECK(policy='R02-PROFILE/4'),
 timezone TEXT NOT NULL CHECK(timezone='UTC'), data_revision INTEGER NOT NULL CHECK(data_revision>=0),
 policy_epoch INTEGER NOT NULL CHECK(policy_epoch>0), business_events INTEGER NOT NULL CHECK(business_events BETWEEN 0 AND 1000000),
 raw_bytes INTEGER NOT NULL CHECK(raw_bytes BETWEEN 0 AND 104857600), version_count INTEGER NOT NULL CHECK(version_count BETWEEN 0 AND 100000),
 history_revision INTEGER NOT NULL CHECK(history_revision>=0), history_dirty INTEGER NOT NULL CHECK(history_dirty IN (0,1)),
 metadata_bound INTEGER NOT NULL CHECK(metadata_bound>=0 AND raw_bytes+metadata_bound<=535822336),
 schema_marker INTEGER NOT NULL CHECK(schema_marker=12), branch_id TEXT NOT NULL,
 origin_snapshot TEXT CHECK(origin_snapshot IS NULL OR json_valid(origin_snapshot)), admission TEXT NOT NULL CHECK(json_valid(admission))
) STRICT;
INSERT INTO space_whoop12 SELECT singleton,space_id,principal_id,'0.13.0',policy,timezone,data_revision,policy_epoch,
 business_events,raw_bytes,version_count,history_revision,history_dirty,metadata_bound,12,branch_id,origin_snapshot,admission FROM space;
DROP TABLE space;
ALTER TABLE space_whoop12 RENAME TO space;
CREATE TRIGGER immutable_admission BEFORE UPDATE OF admission ON space BEGIN SELECT RAISE(ABORT,'IMMUTABLE_ADMISSION'); END;
