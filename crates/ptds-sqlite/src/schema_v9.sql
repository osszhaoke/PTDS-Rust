-- Executed only inside the exclusive, confirmed migration transaction.
CREATE TABLE space_health9(
 singleton INTEGER PRIMARY KEY CHECK(singleton=1), space_id TEXT NOT NULL UNIQUE, principal_id TEXT NOT NULL,
 contract TEXT NOT NULL CHECK(contract='0.10.0'), policy TEXT NOT NULL CHECK(policy='R02-PROFILE/4'),
 timezone TEXT NOT NULL CHECK(timezone='UTC'), data_revision INTEGER NOT NULL CHECK(data_revision>=0),
 policy_epoch INTEGER NOT NULL CHECK(policy_epoch>0), business_events INTEGER NOT NULL CHECK(business_events BETWEEN 0 AND 1000000),
 raw_bytes INTEGER NOT NULL CHECK(raw_bytes BETWEEN 0 AND 104857600), version_count INTEGER NOT NULL CHECK(version_count BETWEEN 0 AND 100000),
 history_revision INTEGER NOT NULL CHECK(history_revision>=0), history_dirty INTEGER NOT NULL CHECK(history_dirty IN (0,1)),
 metadata_bound INTEGER NOT NULL CHECK(metadata_bound>=0 AND raw_bytes+metadata_bound<=535822336),
 schema_marker INTEGER NOT NULL CHECK(schema_marker=9), branch_id TEXT NOT NULL,
 origin_snapshot TEXT CHECK(origin_snapshot IS NULL OR json_valid(origin_snapshot)), admission TEXT NOT NULL CHECK(json_valid(admission))
) STRICT;
INSERT INTO space_health9 SELECT singleton,space_id,principal_id,'0.10.0',policy,timezone,data_revision,policy_epoch,
 business_events,raw_bytes,version_count,history_revision,history_dirty,metadata_bound,9,branch_id,origin_snapshot,admission FROM space;
DROP TABLE space;
ALTER TABLE space_health9 RENAME TO space;
CREATE TRIGGER immutable_admission BEFORE UPDATE OF admission ON space BEGIN SELECT RAISE(ABORT,'IMMUTABLE_ADMISSION'); END;

CREATE TABLE health9_migration(
 singleton INTEGER PRIMARY KEY CHECK(singleton=1), request_id TEXT NOT NULL UNIQUE REFERENCES confirmation(request_id),
 grant_request TEXT NOT NULL REFERENCES job(job_id), audit_seq INTEGER NOT NULL UNIQUE REFERENCES access_event(seq)
) STRICT;

CREATE TABLE health9_erasure(
 request_id TEXT PRIMARY KEY CHECK(length(request_id)=32), recorded_at TEXT NOT NULL,
 state TEXT NOT NULL CHECK(state IN ('INTENT','APPLYING','CLEANUP_PENDING','ERASED')),
 connection_id TEXT CHECK(connection_id IS NULL OR length(connection_id)=32),
 intent_seq INTEGER NOT NULL UNIQUE REFERENCES access_event(seq), applied_seq INTEGER UNIQUE REFERENCES access_event(seq),
 view_device INTEGER, view_inode INTEGER,
 finished_seq INTEGER UNIQUE REFERENCES access_event(seq), intent TEXT CHECK(intent IS NULL OR json_valid(intent)),
 CHECK((state IN ('INTENT','APPLYING'))=(intent IS NOT NULL)),
 CHECK((state IN ('INTENT','APPLYING'))=(applied_seq IS NULL)),
 CHECK((state='CLEANUP_PENDING')=(view_device IS NOT NULL)), CHECK((state='CLEANUP_PENDING')=(view_inode IS NOT NULL)),
 CHECK((state='ERASED')=(finished_seq IS NOT NULL)), CHECK((state='ERASED')=(connection_id IS NULL))
) STRICT;
CREATE UNIQUE INDEX health9_one_erasure ON health9_erasure((1)) WHERE state!='ERASED';
CREATE TABLE health9_erased_request(
 old_id TEXT PRIMARY KEY, erasure_id TEXT NOT NULL REFERENCES health9_erasure(request_id),
 kind TEXT NOT NULL CHECK(kind IN ('PROVIDER_SYNC','PROVIDER_CHECK','PROVIDER_CONTROL')),
 data_revision INTEGER UNIQUE CHECK(data_revision IS NULL OR (kind='PROVIDER_SYNC' AND data_revision>0)),
 link_seq INTEGER NOT NULL UNIQUE REFERENCES access_event(seq)
) STRICT;
CREATE INDEX health9_by_erasure ON health9_erased_request(erasure_id);
-- Used only within the atomic application transaction. No entry may survive a commit.
CREATE TABLE health9_work(
 erasure_id TEXT NOT NULL REFERENCES health9_erasure(request_id), relation TEXT NOT NULL,
 object_id TEXT NOT NULL, PRIMARY KEY(erasure_id,relation,object_id)
) STRICT;
CREATE TRIGGER health9_work_scope BEFORE INSERT ON health9_work WHEN NOT EXISTS
 (SELECT 1 FROM health9_erasure WHERE request_id=NEW.erasure_id AND state='APPLYING')
 BEGIN SELECT RAISE(ABORT,'ERASURE_NOT_ACTIVE'); END;
CREATE TRIGGER health9_transition BEFORE UPDATE ON health9_erasure WHEN
 OLD.request_id!=NEW.request_id OR OLD.intent_seq!=NEW.intent_seq OR (NEW.state!='ERASED' AND NEW.connection_id IS NOT OLD.connection_id) OR OLD.recorded_at!=NEW.recorded_at OR
 NOT ((OLD.state='INTENT' AND NEW.state='APPLYING' AND NEW.intent=OLD.intent)
 OR (OLD.state='APPLYING' AND NEW.state='CLEANUP_PENDING')
 OR (OLD.state='CLEANUP_PENDING' AND NEW.state='ERASED' AND OLD.applied_seq=NEW.applied_seq))
 BEGIN SELECT RAISE(ABORT,'ERASURE_TRANSITION'); END;
CREATE TRIGGER health9_member BEFORE INSERT ON health9_erased_request WHEN NOT EXISTS
 (SELECT 1 FROM health9_work WHERE erasure_id=NEW.erasure_id AND relation='request' AND object_id=NEW.old_id)
 BEGIN SELECT RAISE(ABORT,'ERASURE_NOT_ACTIVE'); END;
