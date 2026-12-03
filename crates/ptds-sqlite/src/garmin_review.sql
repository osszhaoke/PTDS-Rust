CREATE TABLE garmin_summary_review (
    proposal TEXT PRIMARY KEY CHECK(length(proposal)=32),
    event TEXT NOT NULL REFERENCES ingest_event(event_id),
    grant_id TEXT NOT NULL,
    grant_revision INTEGER NOT NULL CHECK(grant_revision>0),
    generation INTEGER NOT NULL CHECK(generation>0),
    digest TEXT NOT NULL CHECK(length(digest)=64),
    raw BLOB NOT NULL CHECK(length(raw) BETWEEN 1 AND 4096),
    locator TEXT NOT NULL CHECK(length(locator)<=2048 AND json_valid(locator)),
    audit_seq INTEGER NOT NULL UNIQUE REFERENCES access_event(seq),
    UNIQUE(event,digest,grant_id,grant_revision,generation),
    FOREIGN KEY(grant_id,grant_revision) REFERENCES grant_history(grant_id,revision)
) STRICT;
CREATE INDEX garmin_review_grant ON garmin_summary_review(grant_id,audit_seq);
CREATE UNIQUE INDEX garmin_one_decision ON confirmation(json_extract(body,'$.payload.proposal'))
    WHERE json_extract(body,'$.operation') IN ('GARMIN_ACCEPT','GARMIN_KEEP');
CREATE TRIGGER garmin_review_append BEFORE UPDATE ON garmin_summary_review BEGIN SELECT RAISE(ABORT,'immutable'); END;
CREATE TRIGGER garmin_review_retain BEFORE DELETE ON garmin_summary_review BEGIN SELECT RAISE(ABORT,'immutable'); END;
CREATE TRIGGER garmin_review_budget AFTER INSERT ON garmin_summary_review BEGIN
    UPDATE space SET metadata_bound=metadata_bound+length(NEW.raw)+length(CAST(NEW.locator AS BLOB))+512,history_dirty=1;
END;
