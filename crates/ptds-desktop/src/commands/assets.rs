//! Read saved assets and analysis through the current Store and update local snapshots.
use super::*;

pub(super) fn refresh_sleep(s: &mut ConnectService, state: &mut Value, clock: &dyn ptds_app::ports::Clock) {
    if s.whoop_sleep_enabled() {
        match s.whoop_sleep_info(None,clock) {
            Ok(info)=>state["whoop_sleep"]=info,
            Err(e)=>{state["whoop_sleep"]=Value::Null;state["read_errors"]["whoop_sleep"]=json!(e.code);}
        }
    }
}

pub(super) fn refresh_local(s: &mut ConnectService, state: &mut Value, clock: &dyn ptds_app::ports::Clock) {
    if let Ok(rev)=s.flow.store.revision_for_confirmation(){state["catalog_revision"]=json!(rev);}
    #[cfg(feature="engineering")]
    if option_env!("PTDS_REPORT_FIXTURES").is_some() {
        match s.flow.store.recent_report_checks(&s.flow.session,&clock.utc()) {
            Ok(groups)=>state["report_groups"]=groups,
            Err(err)=>{state["report_groups"]=Value::Null;state["read_errors"]["reports"]=json!(err.code);}
        }
    }
    state["garmin_background"]=json!(super::garmin_personal::background_authority(s,clock).is_some());
    refresh_sleep(s, state, clock);
    for (key, result) in [("data", s.history_page(clock)), ("observations", s.observations(None, clock))] {
        match result {
            Ok(page) => { state[key] = page; state["read_errors"][key] = Value::Null; }
            Err(e) => { state[key] = Value::Null; state["read_errors"][key] = json!(e.code); }
        }
    }
}
// Retain successful local snapshots across unrelated state transitions. An explicit
// failed read carries null and must invalidate the old result instead of reviving it.
pub(super) fn retain_local(state: &mut Value, previous: &Value) {
    #[cfg(feature="engineering")]
    if let Some(device) = state.get("device_setup").cloned()
        && let Some(unit) = device["unit"].as_str() {
        let mut devices = previous.get("device_activity").cloned().unwrap_or_else(|| json!({}));
        devices[unit] = device.clone();
        state["device_activity"] = devices;
    }
    for key in ["standing","whoop_standing"]{
    if let Some(current) = state.get_mut(key)
        && current["control_request"].is_string()
        && current["control_request"] == previous[key]["control_request"]
        && current.get("last_poll").is_none() {
        for field in ["last_poll","last_poll_at","last_poll_page"] {
            if let Some(value) = previous[key].get(field) { current[field] = value.clone(); }
        }
    }
    }
    for key in ["garmin_background","whoop_standing","device_activity","connector_activity","data", "observations", "trend", "read_errors","standing","official_export","standing_history","standing_selected","whoop_sleep","report_groups","report_receipt","file_preview","file_preparing","catalog","catalog_revision","asset","analysis_cards","manual_result"] {
        if state.get(key).is_none() && let Some(value) = previous.get(key) { state[key] = value.clone(); }
    }
}

pub(super) fn read(service: &mut ConnectService, action: &str, query: Option<Value>, clock: &NativeClock) -> Result<Value> {
    match action {
        "HISTORY" => Ok(
            json!({"protocol":"CONNECT/1","state":"HISTORY","data":match query { Some(filters) => service.history_filtered(filters, clock)?, None => service.history(clock)? }}),
        ),
        "HISTORY_NEXT" => Ok(
            json!({"protocol":"CONNECT/1","state":"HISTORY","data":service.history_next(clock)?}),
        ),
        "HISTORY_PREVIOUS" => Ok(
            json!({"protocol":"CONNECT/1","state":"HISTORY","data":service.history_previous(clock)?}),
        ),
        "SEVEN_DAY_TREND" => {
            let end = query.as_ref().and_then(|q| q.get("end_day")).and_then(Value::as_str);
            let mut state = service.state();
            state["trend"] = service.flow.store.seven_day_trend(&service.flow.session, end, &clock.utc())?;
            Ok(state)
        }
        "OBSERVATIONS" | "OBSERVATIONS_NEXT" | "OBSERVATIONS_PREVIOUS" => {
            let metric = query.as_ref().and_then(|q| q.get("metric")).and_then(Value::as_str);
            let navigation = if action == "OBSERVATIONS" { None } else {
                Some((metric.ok_or_else(|| Error::new("INVALID_QUERY"))?, action == "OBSERVATIONS_NEXT"))
            };
            let mut state = service.state();
            state["observations"] = service.observations(navigation, clock)?;
            Ok(state)
        }
        _ => Err(Error::new("ACTION_NOT_AVAILABLE")),
    }
}
