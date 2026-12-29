//! A single, explicit foreground selection. This is a bound on new input,
//! never a credential and never part of replaying a stored original.
use crate::{Error, Result, oura_calendar, ports::Clock, provider_api::{Window, date}};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalDays {
    window: Window,
    zone: String,
    // Keep the physical edges as well as the civil labels. A day may span
    // 23 or 25 hours. Only the host resolves the zone, not the web view.
    edges: Vec<(String, OffsetDateTime)>,
}

impl LocalDays {
    pub fn select(start: &str, end: &str, clock: &dyn Clock) -> Result<Self> {
        let window = Window {
            start_day: start.into(),
            end_day: end.into(),
            last_completed_vendor_day: end.into(),
        };
        window.validate_incremental()?;
        let zone = clock.oura_zone()?;
        let last = date(end)?;
        let utc = clock.utc();
        if last >= oura_calendar::vendor_today(&utc, &zone)? {
            return Err(Error::new("LOCAL_DAY_NOT_FINISHED"));
        }
        let until = last.next_day().ok_or_else(|| Error::new("INVALID_DATE"))?;
        let mut day = date(start)?;
        let mut edges = Vec::with_capacity(8);
        loop {
            let instant = parse(&oura_calendar::midnight(&zone, day)?)?;
            if edges.last().is_some_and(|(_, prev)| *prev >= instant) {
                return Err(Error::new("LOCAL_WINDOW_CHANGED"));
            }
            edges.push((day.to_string(), instant));
            if day == until {
                if instant > parse(&utc)? {
                    return Err(Error::new("LOCAL_DAY_NOT_FINISHED"));
                }
                break;
            }
            day = day.next_day().ok_or_else(|| Error::new("INVALID_DATE"))?;
        }
        Ok(Self { window, zone, edges })
    }

    pub fn zone(&self) -> &str { &self.zone }
    pub fn window(&self) -> &Window { &self.window }

    /// Reject drift, including a different zone with the same current offset.
    pub fn recheck(&self, clock: &dyn Clock) -> Result<()> {
        if Self::select(&self.window.start_day, &self.window.end_day, clock)? != *self {
            return Err(Error::new("LOCAL_WINDOW_CHANGED"));
        }
        Ok(())
    }

    /// The existing incremental reader overlaps the last committed day.
    /// Never advance, stretch or truncate an explicitly reviewed selection.
    pub fn check_progress(&self, previous: Option<&str>) -> Result<()> {
        if let Some(day) = previous {
            let actual = crate::connect_contract::foreground_window(&self.window.end_day, Some(day))?;
            if actual != self.window {
                return Err(Error::new("LOCAL_CURSOR_MISMATCH"));
            }
        }
        Ok(())
    }

    pub fn local_date(&self, instant: &str) -> Result<&str> {
        let at = parse(instant)?;
        self.edges.windows(2)
            .find(|pair| at >= pair[0].1 && at < pair[1].1)
            .map(|pair| pair[0].0.as_str())
            .ok_or_else(|| Error::new("OUTSIDE_WINDOW"))
    }

    /// Called immediately before every foreground page, including continuation
    /// pages. Use the reviewed instants, never freshly shifted wire values.
    pub fn sleep_query(&self, plan: &Window, clock: &dyn Clock) -> Result<crate::whoop::QueryPeriod> {
        if plan != &self.window { return Err(Error::new("LOCAL_WINDOW_CHANGED")); }
        self.recheck(clock)?;
        let (from, until) = self.bounds()?;
        crate::whoop::QueryPeriod::new(&from, &until)
    }

    pub fn bounds(&self) -> Result<(String, String)> {
        let format = |v: &(String, OffsetDateTime)| v.1.format(&Rfc3339)
            .map_err(|_| Error::new("INVALID_INSTANT"));
        Ok((format(&self.edges[0])?, format(&self.edges[self.edges.len() - 1])?))
    }
}

fn parse(input: &str) -> Result<OffsetDateTime> {
    if input.ends_with("-00:00") { return Err(Error::new("INVALID_OFFSET")); }
    OffsetDateTime::parse(input, &Rfc3339).map_err(|_| Error::new("INVALID_INSTANT"))
}
