//! The actual CATALOG_ANALYSIS body. No caller-provided identity or pairing flags.
use ptds_app::{Result, commands::Session};
use ptds_sqlite::Store;
use serde_json::{Value, json};

pub(super) fn cards(store: &mut Store, session: &Session, day: &str, span: u64,
                    offset: u64, utc: &str, _clock: &dyn ptds_app::ports::Clock) -> Result<Value> {
    #[cfg(feature="engineering")]
    let pair = if store.scope().is_connect() && !store.scope().is_production()
        && option_env!("PTDS_SYNTHETIC_DUAL_STANDING")==Some("1") {
        option_env!("PTDS_SYNTHETIC_SLEEP_PAIR")
            .filter(|raw|raw.len()<=120_000)
            .and_then(|raw|serde_json::from_str::<ptds_app::device_comparison::export::SleepPair>(raw).ok())
    } else { None };
    // Selecting this fixture does not select a 7-day chart. Reuse the same
    // command and original-link guards, but read only the reviewed sleep days.
    #[cfg(feature="engineering")]
    if let Some(p) = &pair {
        let duration = (ptds_app::provider_api::date(&p.until)? - ptds_app::provider_api::date(&p.from)?)
            .whole_days()+1;
        if day==p.until && (1..=7).contains(&duration) && span==duration as u64 && offset==0 {
            return paired(store,session,p,day,span,_clock);
        }
    }
    let devices = store.device_calendar_page(session, day, span, offset, utc)?;
    let cards = json!({
        "trend": store.catalog_non_device_trend(session,utc)?,
        "device_series": devices["groups"],
        "device_more": devices["more"], "device_page_size": devices["page_size"],
        "reports": store.report_comparisons(session,utc)?,
        "exams": store.recent_report_checks(session,utc)?,
        "manual": store.manual_cards(session,utc)?,
        "availability": store.analysis_availability(session,utc)?
    });
    #[cfg(feature="engineering")]
    if store.scope().is_connect() && !store.scope().is_production() {
        if let Some(p) = pair {
            let mut result=cards;
            if p.binding.current(session.context()?,utc).is_some() {
                let n=(ptds_app::provider_api::date(&p.until)? - ptds_app::provider_api::date(&p.from)?)
                    .whole_days()+1;
                if (1..=7).contains(&n) {
                    result["device_comparison_fixture_day"]=json!(p.until);
                    result["device_comparison_fixture_span"]=json!(n);
                }
            }
            return Ok(result);
        }
        // Optional immutable engineering fixture. Missing/malformed/foreign evidence
        // cannot pair observations. Never read a runtime flag or an IPC witness.
        let witness = option_env!("PTDS_SYNTHETIC_COMPARISON")
            .filter(|raw| raw.len() <= 120_000)
            .and_then(|raw| serde_json::from_str(raw).ok());
        let mut result = cards;
        match store.device_comparison(session,day,span,witness.as_ref(),utc) {
            Ok(Some(view)) => {
                if view["revision"] != store.revision_for_confirmation()?
                    || view["history"] != store.history_for_confirmation()? {
                    return Err(ptds_app::Error::new("STALE"));
                }
                result["device_comparison"] = view;
            }
            Ok(None) => {}
            Err(e) if e.code == "COMPARISON_LIMIT" => {
                result["device_comparison_unavailable"] = json!("INCOMPLETE");
            }
            Err(e) => return Err(e),
        }
        if let Some(proof) = &witness {
            if let Some(target) = proof.fixture_day(session.context()?,utc) {
                result["device_comparison_fixture_day"] = json!(target);
            }
        }
        return Ok(result);
    }
    Ok(cards)
}

#[cfg(feature="engineering")]
pub(super) fn paired(store: &mut Store, session: &Session,
                      p: &ptds_app::device_comparison::export::SleepPair,
                      day: &str, span: u64, _clock: &dyn ptds_app::ports::Clock) -> Result<Value> {
    let mut result=json!({"device_comparison_fixture_day":day,"device_comparison_fixture_span":span});
    match store.synthetic_sleep_comparison(session,p,_clock) {
        Ok(Some(view)) => {
            if view["revision"]!=store.revision_for_confirmation()?
                || view["history"]!=store.history_for_confirmation()? {
                return Err(ptds_app::Error::new("STALE"));
            }
            result["device_comparison"]=view;
        }
        Ok(None) => result["device_comparison_unavailable"]=json!("PAIR_EVIDENCE"),
        Err(e) if e.code=="COMPARISON_LIMIT" => result["device_comparison_unavailable"]=json!("INCOMPLETE"),
        Err(e) => return Err(e),
    }
    Ok(result)
}
