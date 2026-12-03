PRAGMA application_id=1347699795;
PRAGMA user_version=7;
CREATE TABLE space(singleton INTEGER PRIMARY KEY CHECK(singleton=1),space_id TEXT NOT NULL UNIQUE,principal_id TEXT NOT NULL,contract TEXT NOT NULL CHECK(contract='0.8.0'),policy TEXT NOT NULL CHECK(policy='R02-PROFILE/3'),timezone TEXT NOT NULL CHECK(timezone='UTC'),data_revision INTEGER NOT NULL CHECK(data_revision>=0),policy_epoch INTEGER NOT NULL CHECK(policy_epoch>0),business_events INTEGER NOT NULL CHECK(business_events BETWEEN 0 AND 1000000),raw_bytes INTEGER NOT NULL CHECK(raw_bytes BETWEEN 0 AND 104857600),version_count INTEGER NOT NULL CHECK(version_count BETWEEN 0 AND 100000),history_revision INTEGER NOT NULL CHECK(history_revision>=0),history_dirty INTEGER NOT NULL CHECK(history_dirty IN (0,1)),metadata_bound INTEGER NOT NULL CHECK(metadata_bound>=0 AND raw_bytes+metadata_bound<=535822336),schema_marker INTEGER NOT NULL CHECK(schema_marker=7),branch_id TEXT NOT NULL,origin_snapshot TEXT CHECK(origin_snapshot IS NULL OR json_valid(origin_snapshot)),admission TEXT NOT NULL CHECK(json_valid(admission))) STRICT;
CREATE TABLE source(source_id TEXT PRIMARY KEY,source_kind TEXT NOT NULL CHECK(source_kind IN ('CSV','MANUAL_CORRECTION','IMAGE_OCR','SYNTHETIC_EVENT','PROVIDER_API')),content_sha256 TEXT NOT NULL,byte_length INTEGER NOT NULL CHECK(byte_length BETWEEN 0 AND 10485760),original BLOB,availability TEXT NOT NULL CHECK(availability IN ('AVAILABLE','UNAVAILABLE')),locations TEXT NOT NULL CHECK(json_valid(locations)),bom INTEGER NOT NULL CHECK(bom IN (0,1)),replaces_source TEXT REFERENCES source(source_id),recorded_at TEXT NOT NULL,CHECK((original IS NOT NULL AND availability='AVAILABLE' AND length(original)=byte_length) OR (original IS NULL AND availability='UNAVAILABLE'))) STRICT;
CREATE TABLE observation(observation_id TEXT NOT NULL,revision INTEGER NOT NULL CHECK(revision>0),source_id TEXT NOT NULL REFERENCES source(source_id),record_ordinal INTEGER NOT NULL CHECK(record_ordinal>0),status TEXT NOT NULL CHECK(status IN ('ACTIVE','RETRACTED')),previous_revision INTEGER,recorded_at TEXT NOT NULL,row_json TEXT NOT NULL CHECK(json_valid(row_json) AND json_extract(row_json,'$.nature') IN ('SYNTHETIC','REAL')),layer TEXT NOT NULL DEFAULT 'FACT' CHECK(layer='FACT'),PRIMARY KEY(observation_id,revision),FOREIGN KEY(observation_id,previous_revision) REFERENCES observation(observation_id,revision),CHECK((revision=1 AND previous_revision IS NULL) OR previous_revision=revision-1)) STRICT;
CREATE UNIQUE INDEX observation_source_active ON observation(source_id,record_ordinal) WHERE status='ACTIVE';
CREATE TABLE definition(definition_id TEXT NOT NULL,version INTEGER NOT NULL CHECK(version>0),body TEXT NOT NULL CHECK(json_valid(body)),PRIMARY KEY(definition_id,version)) STRICT;
CREATE TABLE confirmation(request_id TEXT PRIMARY KEY,body TEXT NOT NULL CHECK(json_valid(body)),recorded_at TEXT NOT NULL) STRICT;
CREATE TABLE receipt(request_id TEXT PRIMARY KEY,digest TEXT NOT NULL,body TEXT NOT NULL CHECK(json_valid(body))) STRICT;
CREATE TABLE access_event(seq INTEGER PRIMARY KEY,class TEXT NOT NULL CHECK(class IN ('BUSINESS','MAINTENANCE')),actor TEXT NOT NULL,session TEXT NOT NULL,operation TEXT NOT NULL,scope TEXT NOT NULL,channel TEXT NOT NULL,epoch INTEGER NOT NULL,snapshot INTEGER NOT NULL,history_snapshot INTEGER NOT NULL,branch_snapshot TEXT NOT NULL,decision TEXT NOT NULL,recorded_at TEXT NOT NULL) STRICT;
CREATE TABLE job(job_id TEXT PRIMARY KEY,kind TEXT NOT NULL CHECK(kind IN ('COMPUTE','MAINTENANCE','PROVIDER_SYNC','PROVIDER_CONTROL','PROVIDER_TOKEN','PROVIDER_CHECK','ADMISSION','RETIREMENT')),state TEXT NOT NULL CHECK(state IN ('COMMITTED','PENDING','PUBLISHED','STALE','CANCELLED','FAILED','INTERRUPTED','DELIVERY_UNKNOWN')),context TEXT NOT NULL,snapshot INTEGER NOT NULL,payload TEXT NOT NULL CHECK(json_valid(payload)),audit_seq INTEGER NOT NULL REFERENCES access_event(seq)) STRICT;
CREATE UNIQUE INDEX maintenance_one_active ON job(kind) WHERE kind='MAINTENANCE' AND state='PENDING';
CREATE UNIQUE INDEX compute_one_active ON job(kind) WHERE kind='COMPUTE' AND state='PENDING';
CREATE TABLE calculation(run_id TEXT PRIMARY KEY REFERENCES job(job_id),body TEXT NOT NULL CHECK(json_valid(body))) STRICT;
CREATE TABLE current_projection(slot INTEGER PRIMARY KEY CHECK(slot=1),run_id TEXT NOT NULL REFERENCES calculation(run_id)) STRICT;
CREATE TRIGGER history_source_INSERT AFTER INSERT ON source BEGIN UPDATE space SET history_dirty=1; END;
CREATE TRIGGER history_source_UPDATE AFTER UPDATE ON source BEGIN UPDATE space SET history_dirty=1; END;
CREATE TRIGGER history_source_DELETE AFTER DELETE ON source BEGIN UPDATE space SET history_dirty=1; END;
CREATE TRIGGER history_observation_INSERT AFTER INSERT ON observation BEGIN UPDATE space SET history_dirty=1; END;
CREATE TRIGGER history_observation_UPDATE AFTER UPDATE ON observation BEGIN UPDATE space SET history_dirty=1; END;
CREATE TRIGGER history_observation_DELETE AFTER DELETE ON observation BEGIN UPDATE space SET history_dirty=1; END;
CREATE TRIGGER history_definition_INSERT AFTER INSERT ON definition BEGIN UPDATE space SET history_dirty=1; END;
CREATE TRIGGER history_definition_UPDATE AFTER UPDATE ON definition BEGIN UPDATE space SET history_dirty=1; END;
CREATE TRIGGER history_definition_DELETE AFTER DELETE ON definition BEGIN UPDATE space SET history_dirty=1; END;
CREATE TRIGGER history_confirmation_INSERT AFTER INSERT ON confirmation BEGIN UPDATE space SET history_dirty=1; END;
CREATE TRIGGER history_confirmation_UPDATE AFTER UPDATE ON confirmation BEGIN UPDATE space SET history_dirty=1; END;
CREATE TRIGGER history_confirmation_DELETE AFTER DELETE ON confirmation BEGIN UPDATE space SET history_dirty=1; END;
CREATE TRIGGER history_receipt_INSERT AFTER INSERT ON receipt BEGIN UPDATE space SET history_dirty=1; END;
CREATE TRIGGER history_receipt_UPDATE AFTER UPDATE ON receipt BEGIN UPDATE space SET history_dirty=1; END;
CREATE TRIGGER history_receipt_DELETE AFTER DELETE ON receipt BEGIN UPDATE space SET history_dirty=1; END;
CREATE TRIGGER history_job_INSERT AFTER INSERT ON job BEGIN UPDATE space SET history_dirty=1; END;
CREATE TRIGGER history_job_UPDATE AFTER UPDATE ON job BEGIN UPDATE space SET history_dirty=1; END;
CREATE TRIGGER history_job_DELETE AFTER DELETE ON job BEGIN UPDATE space SET history_dirty=1; END;
CREATE TRIGGER history_calculation_INSERT AFTER INSERT ON calculation BEGIN UPDATE space SET history_dirty=1; END;
CREATE TRIGGER history_calculation_UPDATE AFTER UPDATE ON calculation BEGIN UPDATE space SET history_dirty=1; END;
CREATE TRIGGER history_calculation_DELETE AFTER DELETE ON calculation BEGIN UPDATE space SET history_dirty=1; END;
CREATE TRIGGER history_current_projection_INSERT AFTER INSERT ON current_projection BEGIN UPDATE space SET history_dirty=1; END;
CREATE TRIGGER history_current_projection_UPDATE AFTER UPDATE ON current_projection BEGIN UPDATE space SET history_dirty=1; END;
CREATE TRIGGER history_current_projection_DELETE AFTER DELETE ON current_projection BEGIN UPDATE space SET history_dirty=1; END;

CREATE TABLE grant_history(grant_id TEXT NOT NULL,revision INTEGER NOT NULL CHECK(revision>0),state TEXT NOT NULL CHECK(state IN ('ACTIVE','PAUSED','REVOKED','EXPIRED','INTERRUPTED')),body TEXT NOT NULL CHECK(json_valid(body)),control_request TEXT UNIQUE,audit_seq INTEGER NOT NULL REFERENCES access_event(seq),PRIMARY KEY(grant_id,revision)) STRICT;
CREATE TABLE grant_control(request_id TEXT PRIMARY KEY,digest TEXT NOT NULL,body TEXT NOT NULL CHECK(json_valid(body)),grant_id TEXT NOT NULL,revision INTEGER NOT NULL,FOREIGN KEY(grant_id,revision) REFERENCES grant_history(grant_id,revision)) STRICT;
CREATE TABLE batch_intent(request_id TEXT PRIMARY KEY,digest TEXT NOT NULL,grant_id TEXT NOT NULL,grant_revision INTEGER NOT NULL,state TEXT NOT NULL CHECK(state IN ('PENDING','COMMITTED','FAILED','INTERRUPTED','CANCELLED')),body TEXT NOT NULL CHECK(json_valid(body)),audit_seq INTEGER NOT NULL REFERENCES access_event(seq),terminal_audit_seq INTEGER REFERENCES access_event(seq),FOREIGN KEY(grant_id,grant_revision) REFERENCES grant_history(grant_id,revision)) STRICT;
CREATE UNIQUE INDEX batch_one_pending ON batch_intent(grant_id) WHERE state='PENDING';
CREATE TABLE batch_receipt(request_id TEXT PRIMARY KEY REFERENCES batch_intent(request_id),digest TEXT NOT NULL,body TEXT NOT NULL CHECK(json_valid(body))) STRICT;
CREATE TABLE ingest_event(event_id TEXT PRIMARY KEY,batch_id TEXT NOT NULL REFERENCES batch_receipt(request_id),source_id TEXT NOT NULL UNIQUE REFERENCES source(source_id),observation_id TEXT NOT NULL UNIQUE,body TEXT NOT NULL CHECK(json_valid(body))) STRICT;
CREATE TRIGGER history_grant_history_INSERT AFTER INSERT ON grant_history BEGIN UPDATE space SET history_dirty=1; END;
CREATE TRIGGER history_grant_history_UPDATE AFTER UPDATE ON grant_history BEGIN UPDATE space SET history_dirty=1; END;
CREATE TRIGGER history_grant_history_DELETE AFTER DELETE ON grant_history BEGIN UPDATE space SET history_dirty=1; END;
CREATE TRIGGER history_grant_control_INSERT AFTER INSERT ON grant_control BEGIN UPDATE space SET history_dirty=1; END;
CREATE TRIGGER history_grant_control_UPDATE AFTER UPDATE ON grant_control BEGIN UPDATE space SET history_dirty=1; END;
CREATE TRIGGER history_grant_control_DELETE AFTER DELETE ON grant_control BEGIN UPDATE space SET history_dirty=1; END;
CREATE TRIGGER history_batch_intent_INSERT AFTER INSERT ON batch_intent BEGIN UPDATE space SET history_dirty=1; END;
CREATE TRIGGER history_batch_intent_UPDATE AFTER UPDATE ON batch_intent BEGIN UPDATE space SET history_dirty=1; END;
CREATE TRIGGER history_batch_intent_DELETE AFTER DELETE ON batch_intent BEGIN UPDATE space SET history_dirty=1; END;
CREATE TRIGGER history_batch_receipt_INSERT AFTER INSERT ON batch_receipt BEGIN UPDATE space SET history_dirty=1; END;
CREATE TRIGGER history_batch_receipt_UPDATE AFTER UPDATE ON batch_receipt BEGIN UPDATE space SET history_dirty=1; END;
CREATE TRIGGER history_batch_receipt_DELETE AFTER DELETE ON batch_receipt BEGIN UPDATE space SET history_dirty=1; END;
CREATE TRIGGER history_ingest_event_INSERT AFTER INSERT ON ingest_event BEGIN UPDATE space SET history_dirty=1; END;
CREATE TRIGGER history_ingest_event_UPDATE AFTER UPDATE ON ingest_event BEGIN UPDATE space SET history_dirty=1; END;
CREATE TRIGGER history_ingest_event_DELETE AFTER DELETE ON ingest_event BEGIN UPDATE space SET history_dirty=1; END;

CREATE TABLE provider_permission(permission_id TEXT NOT NULL,revision INTEGER NOT NULL CHECK(revision>0),state TEXT NOT NULL CHECK(state IN ('ACTIVE','PAUSED','REVOKED','EXPIRED','INTERRUPTED')),body TEXT NOT NULL CHECK(json_valid(body)),audit_seq INTEGER NOT NULL REFERENCES access_event(seq),PRIMARY KEY(permission_id,revision)) STRICT;
CREATE TABLE provider_page(source_id TEXT PRIMARY KEY REFERENCES source(source_id),request_id TEXT NOT NULL REFERENCES job(job_id),body TEXT NOT NULL CHECK(json_valid(body))) STRICT;
CREATE TABLE provider_version(connection_id TEXT NOT NULL,collection TEXT NOT NULL,vendor_id TEXT NOT NULL,observation_id TEXT NOT NULL,revision INTEGER NOT NULL,content_version TEXT NOT NULL,request_id TEXT NOT NULL REFERENCES job(job_id),body TEXT NOT NULL CHECK(json_valid(body)),PRIMARY KEY(observation_id,revision),UNIQUE(connection_id,collection,vendor_id,revision),FOREIGN KEY(observation_id,revision) REFERENCES observation(observation_id,revision)) STRICT;
CREATE TABLE provider_receipt(request_id TEXT PRIMARY KEY REFERENCES job(job_id),body TEXT NOT NULL CHECK(json_valid(body))) STRICT;
CREATE UNIQUE INDEX provider_one_sync ON job(kind) WHERE kind='PROVIDER_SYNC' AND state='PENDING';
CREATE UNIQUE INDEX provider_one_token ON job(kind) WHERE kind='PROVIDER_TOKEN' AND state='PENDING';
CREATE TRIGGER history_provider_permission_INSERT AFTER INSERT ON provider_permission BEGIN UPDATE space SET history_dirty=1; END;
CREATE TRIGGER history_provider_permission_UPDATE AFTER UPDATE ON provider_permission BEGIN UPDATE space SET history_dirty=1; END;
CREATE TRIGGER history_provider_permission_DELETE AFTER DELETE ON provider_permission BEGIN UPDATE space SET history_dirty=1; END;
CREATE TRIGGER history_provider_page_INSERT AFTER INSERT ON provider_page BEGIN UPDATE space SET history_dirty=1; END;
CREATE TRIGGER history_provider_page_UPDATE AFTER UPDATE ON provider_page BEGIN UPDATE space SET history_dirty=1; END;
CREATE TRIGGER history_provider_page_DELETE AFTER DELETE ON provider_page BEGIN UPDATE space SET history_dirty=1; END;
CREATE TRIGGER history_provider_version_INSERT AFTER INSERT ON provider_version BEGIN UPDATE space SET history_dirty=1; END;
CREATE TRIGGER history_provider_version_UPDATE AFTER UPDATE ON provider_version BEGIN UPDATE space SET history_dirty=1; END;
CREATE TRIGGER history_provider_version_DELETE AFTER DELETE ON provider_version BEGIN UPDATE space SET history_dirty=1; END;
CREATE TRIGGER history_provider_receipt_INSERT AFTER INSERT ON provider_receipt BEGIN UPDATE space SET history_dirty=1; END;
CREATE TRIGGER history_provider_receipt_UPDATE AFTER UPDATE ON provider_receipt BEGIN UPDATE space SET history_dirty=1; END;
CREATE TRIGGER history_provider_receipt_DELETE AFTER DELETE ON provider_receipt BEGIN UPDATE space SET history_dirty=1; END;

CREATE UNIQUE INDEX one_admission ON job(kind) WHERE kind='ADMISSION';
CREATE TRIGGER immutable_admission BEFORE UPDATE OF admission ON space BEGIN SELECT RAISE(ABORT,'IMMUTABLE_ADMISSION'); END;

-- Both source() and entity_sets() resolve legacy SAVE originals through this key.
-- Provider pages have no SAVE confirmation; an indexed miss must remain bounded.
CREATE INDEX confirmation_source ON confirmation(json_extract(body,'$.source'));
CREATE INDEX provider_window_connection ON job(json_extract(payload,'$.plan.connection_id'),audit_seq) WHERE kind='PROVIDER_SYNC';

-- Data nature comes from the authoritative immutable admission, never the input row alone.
CREATE TRIGGER observation_profile BEFORE INSERT ON observation
WHEN json_extract(NEW.row_json,'$.nature') != (SELECT json_extract(admission,'$.nature') FROM space)
BEGIN SELECT RAISE(ABORT,'NATURE_PROFILE_MISMATCH'); END;
CREATE TRIGGER source_profile BEFORE INSERT ON source
WHEN (SELECT json_extract(admission,'$.nature') FROM space)='REAL' AND NEW.source_kind NOT IN ('PROVIDER_API','MANUAL_CORRECTION')
BEGIN SELECT RAISE(ABORT,'SOURCE_NOT_ADMITTED'); END;

-- Immutable release identities are history, not live access capabilities.
CREATE TABLE connect_app(app_id TEXT NOT NULL,version TEXT NOT NULL,body TEXT NOT NULL CHECK(json_valid(body)),PRIMARY KEY(app_id,version)) STRICT;
CREATE TABLE connect_policy(policy_id TEXT NOT NULL,version TEXT NOT NULL,body TEXT NOT NULL CHECK(json_valid(body)),PRIMARY KEY(policy_id,version)) STRICT;
CREATE TABLE connect_connection(token_request TEXT PRIMARY KEY REFERENCES job(job_id),connection_id TEXT NOT NULL,generation TEXT NOT NULL,provider TEXT NOT NULL,app_id TEXT NOT NULL,app_version TEXT NOT NULL,policy_id TEXT NOT NULL,policy_version TEXT NOT NULL,installation TEXT NOT NULL,body TEXT NOT NULL CHECK(json_valid(body)),UNIQUE(connection_id,generation),FOREIGN KEY(app_id,app_version) REFERENCES connect_app(app_id,version),FOREIGN KEY(policy_id,policy_version) REFERENCES connect_policy(policy_id,version)) STRICT;
CREATE TRIGGER history_connect_app_INSERT AFTER INSERT ON connect_app BEGIN UPDATE space SET history_dirty=1; END;
CREATE TRIGGER history_connect_app_UPDATE AFTER UPDATE ON connect_app BEGIN UPDATE space SET history_dirty=1; END;
CREATE TRIGGER history_connect_app_DELETE AFTER DELETE ON connect_app BEGIN UPDATE space SET history_dirty=1; END;
CREATE TRIGGER history_connect_policy_INSERT AFTER INSERT ON connect_policy BEGIN UPDATE space SET history_dirty=1; END;
CREATE TRIGGER history_connect_policy_UPDATE AFTER UPDATE ON connect_policy BEGIN UPDATE space SET history_dirty=1; END;
CREATE TRIGGER history_connect_policy_DELETE AFTER DELETE ON connect_policy BEGIN UPDATE space SET history_dirty=1; END;
CREATE TRIGGER history_connect_connection_INSERT AFTER INSERT ON connect_connection BEGIN UPDATE space SET history_dirty=1; END;
CREATE TRIGGER history_connect_connection_UPDATE AFTER UPDATE ON connect_connection BEGIN UPDATE space SET history_dirty=1; END;
CREATE TRIGGER history_connect_connection_DELETE AFTER DELETE ON connect_connection BEGIN UPDATE space SET history_dirty=1; END;
