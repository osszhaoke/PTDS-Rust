-- P0 domain tables for a synthetic node. Install only inside the Store's separately
-- admitted migration transaction; the caller owns the existing header and space record.
CREATE TABLE clinical_report_revision (
    original_id TEXT NOT NULL REFERENCES source(source_id),
    transcription_id TEXT NOT NULL REFERENCES confirmation(request_id) DEFERRABLE INITIALLY DEFERRED,
    PRIMARY KEY (original_id, transcription_id),
    UNIQUE (transcription_id)
) STRICT;

CREATE TABLE clinical_observation_version (
    observation_id TEXT NOT NULL,
    revision INTEGER NOT NULL CHECK(revision >= 1),
    previous_revision INTEGER,
    confirmation_id TEXT NOT NULL REFERENCES confirmation(request_id) DEFERRABLE INITIALLY DEFERRED,
    evidence_kind TEXT NOT NULL CHECK(evidence_kind IN ('REPORT_ROW','MANUAL')),
    original_id TEXT,
    transcription_id TEXT,
    item_key TEXT NOT NULL CHECK(length(item_key) BETWEEN 1 AND 256),
    metric_id TEXT NOT NULL,
    semantic_digest TEXT NOT NULL CHECK(length(semantic_digest)=64 AND semantic_digest NOT GLOB '*[^0-9a-f]*'),
    status TEXT NOT NULL CHECK(status IN ('ACTIVE','RETRACTED')),
    body TEXT NOT NULL CHECK(json_valid(body) AND json_type(body)='object'),
    PRIMARY KEY (observation_id,revision),
    FOREIGN KEY (original_id,transcription_id) REFERENCES clinical_report_revision(original_id,transcription_id) DEFERRABLE INITIALLY DEFERRED,
    FOREIGN KEY (observation_id,previous_revision) REFERENCES clinical_observation_version(observation_id,revision),
    CHECK ((revision=1 AND previous_revision IS NULL) OR
           (revision>1 AND previous_revision IS NOT NULL AND previous_revision=revision-1)),
    CHECK ((evidence_kind='REPORT_ROW' AND original_id IS NOT NULL AND transcription_id IS NOT NULL AND
            metric_id IN ('ANC','AST','FERRITIN','FIB','HB','LDH','PLT','SCD25','TEMP','TG')) OR
           (evidence_kind='MANUAL' AND original_id IS NULL AND transcription_id IS NULL AND
            metric_id IN ('ARTHRITIS','CNS_INVOLVEMENT','FEVER','HEMOPHAGOCYTOSIS','HEMORRHAGE',
            'LAB_NOT_OTHERWISE_EXPLAINED','NK_LOW','SJIA_KNOWN_OR_SUSPECTED','SPLENOMEGALY')))
) STRICT;
CREATE INDEX clinical_evidence_rows ON clinical_observation_version(original_id,item_key,metric_id);
CREATE INDEX clinical_confirmations ON clinical_observation_version(confirmation_id);

-- A second request referring to unchanged facts gets its own receipt links only.
CREATE TABLE clinical_receipt_observation (
    request_id TEXT NOT NULL REFERENCES receipt(request_id) DEFERRABLE INITIALLY DEFERRED,
    observation_id TEXT NOT NULL,
    revision INTEGER NOT NULL,
    PRIMARY KEY(request_id,observation_id),
    FOREIGN KEY(observation_id,revision) REFERENCES clinical_observation_version(observation_id,revision)
) STRICT;

CREATE TABLE clinical_resource_set (
    resource_digest TEXT PRIMARY KEY CHECK(length(resource_digest)=64 AND resource_digest NOT GLOB '*[^0-9a-f]*'),
    body TEXT NOT NULL CHECK(json_valid(body) AND json_type(body)='object')
) STRICT;
CREATE TABLE clinical_active_resources (
    resource_slot TEXT PRIMARY KEY,
    resource_digest TEXT NOT NULL REFERENCES clinical_resource_set(resource_digest)
) STRICT;

CREATE TABLE clinical_run (
    run_id TEXT PRIMARY KEY,
    space_id TEXT NOT NULL REFERENCES space(space_id),
    branch_id TEXT NOT NULL,
    principal_id TEXT NOT NULL,
    nature TEXT NOT NULL CHECK(nature='SYNTHETIC'),
    clinical_day TEXT NOT NULL,
    timezone TEXT NOT NULL,
    rulepack TEXT NOT NULL,
    resource_digest TEXT NOT NULL REFERENCES clinical_resource_set(resource_digest),
    input_digest TEXT NOT NULL CHECK(length(input_digest)=64 AND input_digest NOT GLOB '*[^0-9a-f]*'),
    body TEXT NOT NULL CHECK(json_valid(body) AND json_type(body)='object'),
    UNIQUE(space_id,branch_id,principal_id,nature,clinical_day,timezone,rulepack,run_id)
) STRICT;
CREATE TABLE clinical_run_input (
    run_id TEXT NOT NULL REFERENCES clinical_run(run_id),
    observation_id TEXT NOT NULL,
    revision INTEGER NOT NULL,
    disposition TEXT NOT NULL CHECK(disposition IN ('USED','EXCLUDED')),
    reason TEXT NOT NULL,
    PRIMARY KEY(run_id,observation_id,revision),
    FOREIGN KEY(observation_id,revision) REFERENCES clinical_observation_version(observation_id,revision)
) STRICT;
CREATE TABLE clinical_current_run (
    space_id TEXT NOT NULL,
    branch_id TEXT NOT NULL,
    principal_id TEXT NOT NULL,
    nature TEXT NOT NULL CHECK(nature='SYNTHETIC'),
    clinical_day TEXT NOT NULL,
    timezone TEXT NOT NULL,
    rulepack TEXT NOT NULL,
    run_id TEXT NOT NULL,
    PRIMARY KEY(space_id,branch_id,principal_id,nature,clinical_day,timezone,rulepack),
    FOREIGN KEY(space_id,branch_id,principal_id,nature,clinical_day,timezone,rulepack,run_id)
        REFERENCES clinical_run(space_id,branch_id,principal_id,nature,clinical_day,timezone,rulepack,run_id)
) STRICT;

CREATE TRIGGER immutable_clinical_report_revision_update BEFORE UPDATE ON clinical_report_revision
BEGIN SELECT RAISE(ABORT,'IMMUTABLE_CLINICAL_HISTORY'); END;

CREATE TRIGGER immutable_clinical_report_revision_delete BEFORE DELETE ON clinical_report_revision
BEGIN SELECT RAISE(ABORT,'IMMUTABLE_CLINICAL_HISTORY'); END;

CREATE TRIGGER immutable_clinical_observation_version_update BEFORE UPDATE ON clinical_observation_version
BEGIN SELECT RAISE(ABORT,'IMMUTABLE_CLINICAL_HISTORY'); END;

CREATE TRIGGER immutable_clinical_observation_version_delete BEFORE DELETE ON clinical_observation_version
BEGIN SELECT RAISE(ABORT,'IMMUTABLE_CLINICAL_HISTORY'); END;

CREATE TRIGGER immutable_clinical_receipt_observation_update BEFORE UPDATE ON clinical_receipt_observation
BEGIN SELECT RAISE(ABORT,'IMMUTABLE_CLINICAL_HISTORY'); END;

CREATE TRIGGER immutable_clinical_receipt_observation_delete BEFORE DELETE ON clinical_receipt_observation
BEGIN SELECT RAISE(ABORT,'IMMUTABLE_CLINICAL_HISTORY'); END;

CREATE TRIGGER immutable_clinical_resource_set_update BEFORE UPDATE ON clinical_resource_set
BEGIN SELECT RAISE(ABORT,'IMMUTABLE_CLINICAL_HISTORY'); END;

CREATE TRIGGER immutable_clinical_resource_set_delete BEFORE DELETE ON clinical_resource_set
BEGIN SELECT RAISE(ABORT,'IMMUTABLE_CLINICAL_HISTORY'); END;

CREATE TRIGGER immutable_clinical_run_update BEFORE UPDATE ON clinical_run
BEGIN SELECT RAISE(ABORT,'IMMUTABLE_CLINICAL_HISTORY'); END;

CREATE TRIGGER immutable_clinical_run_delete BEFORE DELETE ON clinical_run
BEGIN SELECT RAISE(ABORT,'IMMUTABLE_CLINICAL_HISTORY'); END;

CREATE TRIGGER immutable_clinical_run_input_update BEFORE UPDATE ON clinical_run_input
BEGIN SELECT RAISE(ABORT,'IMMUTABLE_CLINICAL_HISTORY'); END;

CREATE TRIGGER immutable_clinical_run_input_delete BEFORE DELETE ON clinical_run_input
BEGIN SELECT RAISE(ABORT,'IMMUTABLE_CLINICAL_HISTORY'); END;
