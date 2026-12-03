//! A terminal source response can establish absence without creating an observation or save.
use super::*;
use ptds_app::eight_sleep::compat::CompletedEmptyDays;

pub(super) fn record(
    tx: &Connection, ctx: &Context, grant: &Grant, window: &Interval,
    evidence: &CompletedEmptyDays, completed_at: &str,
) -> Result<()> {
    let owner = grant.personal.as_ref().ok_or_else(invalid)?;
    let zone = grant.zone.as_deref().ok_or_else(invalid)?;
    if evidence.subject() != owner.subject { return Err(changed()); }
    tx.execute_batch("CREATE TABLE IF NOT EXISTS eight_personal_empty_day (
        space TEXT NOT NULL, principal TEXT NOT NULL, branch TEXT NOT NULL,
        connection TEXT NOT NULL, subject TEXT NOT NULL, zone TEXT NOT NULL, day TEXT NOT NULL,
        query_start TEXT NOT NULL, query_end TEXT NOT NULL, basis TEXT NOT NULL,
        proof TEXT NOT NULL, completed_at TEXT NOT NULL,
        PRIMARY KEY (space,principal,branch,connection,subject,zone,day,query_start,query_end,basis)
    ) STRICT, WITHOUT ROWID").map_err(db)?;
    for (day, basis) in evidence.days() {
        if day < &window.start || day > &window.end { return Err(invalid()); }
        tx.execute("INSERT INTO eight_personal_empty_day
            (space,principal,branch,connection,subject,zone,day,query_start,query_end,basis,proof,completed_at)
            VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12) ON CONFLICT DO NOTHING",
            params![ctx.space,ctx.principal,ctx.branch,grant.connection,owner.subject,zone,day,
                window.start,window.end,basis,evidence.proof(),completed_at]).map_err(db)?;
    }
    Ok(())
}

impl Store {
    /// Read the latest progress, last personal save and independently retained historical
    /// empty-day evidence in one snapshot. Old spaces with no evidence return an empty list.
    pub fn eight_day_history(&self, s: &Session, a: &Authority, day: &str, clock: &dyn Clock) -> Result<Value> {
        ptds_app::provider_api::date(day)?;
        let who = a.1.personal.as_ref().ok_or_else(invalid)?;
        let zone = a.1.zone.as_deref().ok_or_else(invalid)?;
        let tx = self.conn.unchecked_transaction().map_err(db)?;
        let progress = self.eight_progress_raw(s, a, clock)?;
        let ctx = self.context(s)?;
        let latest = latest_personal_save(&tx, &ctx, a, "sleep")?;
        let exists: bool = tx.query_row("SELECT EXISTS (SELECT 1 FROM sqlite_schema
            WHERE type='table' AND name='eight_personal_empty_day')", [], |r| r.get(0)).map_err(db)?;
        let mut windows = Vec::new();
        if exists {
            let mut read = tx.prepare("SELECT query_start,query_end,basis,proof,completed_at
                FROM eight_personal_empty_day WHERE space=?1 AND principal=?2 AND branch=?3
                AND connection=?4 AND subject=?5 AND zone=?6 AND day=?7
                ORDER BY query_start,query_end,basis").map_err(db)?;
            let rows = read.query_map(params![ctx.space,ctx.principal,ctx.branch,a.1.connection,
                who.subject,zone,day], |row| Ok(json!({
                    "start":row.get::<_,String>(0)?, "end":row.get::<_,String>(1)?,
                    "basis":row.get::<_,String>(2)?, "proof":row.get::<_,String>(3)?,
                    "completed_at":row.get::<_,String>(4)?
                }))).map_err(db)?;
            for row in rows { windows.push(row.map_err(db)?); }
        }
        tx.commit().map_err(db)?;
        Ok(json!({"day":day,"zone":zone,"progress":progress,"latest_personal_save":latest,
            "confirmed_empty_windows":windows}))
    }
}
