//! A maintenance mutation may reuse an integrity proof only on the same,
//! unchanged database. Its write transaction cannot add or rewrite originals.
use crate::{db, recovery, Error, Result};
use rusqlite::{Connection, Transaction};

#[derive(PartialEq, Eq)]
pub(super) struct VerifiedSnapshot {
    // data_version is meaningful only on the same connection. SQLite holds its
    // value fixed while that connection has a read or write snapshot.
    data_version: i64,
    schema_version: i64,
    space: String,
    branch: String,
    policy_epoch: i64,
    data_revision: i64,
    history_revision: i64,
}

impl VerifiedSnapshot {
    fn version(conn: &Connection) -> Result<Self> {
        let (space, branch, policy_epoch, data_revision, history_revision) = conn.query_row(
            "SELECT space_id,branch_id,policy_epoch,data_revision,history_revision FROM space",
            [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        ).map_err(db)?;
        Ok(Self {
            space, branch, policy_epoch, data_revision, history_revision,
            data_version: conn.pragma_query_value(Some("main"), "data_version", |r| r.get(0)).map_err(db)?,
            schema_version: conn.pragma_query_value(Some("main"), "schema_version", |r| r.get(0)).map_err(db)?,
        })
    }

    pub(super) fn read<T>(conn: &Connection, select: impl FnOnce() -> Result<T>) -> Result<(T, Self)> {
        // BEGIN DEFERRED. The first SELECT pins a WAL snapshot; every read in
        // select and integrity uses this connection, without claiming a writer.
        let tx = conn.unchecked_transaction().map_err(db)?;
        let version = Self::version(&tx)?;
        let selected = select()?;
        recovery::integrity(&tx)?;
        tx.commit().map_err(db)?;
        Ok((selected, version))
    }

    pub(super) fn enter(self, tx: &Transaction<'_>, stale: &'static str) -> Result<VerifiedOriginals> {
        if Self::version(tx)? != self {
            return Err(Error::new(stale));
        }
        // Local to the owning connection and rolled back with the mutation.
        // Source deletions remain subject to the existing per-source erasure
        // guards. No new or altered original or SAVE confirmation can appear.
        tx.execute_batch("CREATE TEMP TRIGGER maintenance_original_insert BEFORE INSERT ON main.source
            BEGIN SELECT RAISE(ABORT,'MAINTENANCE_ORIGINAL_CHANGED'); END;
            CREATE TEMP TRIGGER maintenance_original_update BEFORE UPDATE ON main.source
            BEGIN SELECT RAISE(ABORT,'MAINTENANCE_ORIGINAL_CHANGED'); END;
            CREATE TEMP TRIGGER maintenance_save_insert BEFORE INSERT ON main.confirmation
            WHEN json_extract(NEW.body,'$.operation')='SAVE'
            BEGIN SELECT RAISE(ABORT,'MAINTENANCE_ORIGINAL_CHANGED'); END;
            CREATE TEMP TRIGGER maintenance_save_update BEFORE UPDATE ON main.confirmation
            BEGIN SELECT RAISE(ABORT,'MAINTENANCE_ORIGINAL_CHANGED'); END;").map_err(db)?;
        Ok(VerifiedOriginals(()))
    }
}

pub(super) struct VerifiedOriginals(());
impl VerifiedOriginals {
    pub(super) fn finish(self, tx: &Transaction<'_>) -> Result<()> {
        // Check the resulting structure, history, budgets, references and new
        // maintenance effects. Surviving source bytes and their existing SAVE
        // candidates were validated before the write and are immutable here.
        recovery::verify_after_maintenance(tx, &self)?;
        tx.execute_batch("DROP TRIGGER temp.maintenance_original_insert;
            DROP TRIGGER temp.maintenance_original_update;
            DROP TRIGGER temp.maintenance_save_insert;
            DROP TRIGGER temp.maintenance_save_update;").map_err(db)
    }
}
