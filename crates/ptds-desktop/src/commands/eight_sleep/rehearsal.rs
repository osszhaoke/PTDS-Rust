//! The same desktop commands used by the device card, exercised in a dedicated
//! synthetic Store. An existing user space is never accepted by this entry.
use super::*;
struct ExerciseReview;
impl Review for ExerciseReview {
    fn confirm(&mut self, _: &str, _: &str, _: &str) -> Result<ReviewKind> {
        Ok(ReviewKind::Engineering)
    }
}
fn idle(
    lane: &mut Lane,
    s: &mut ConnectService,
    v: &mut dyn Vault,
    clock: &NativeClock,
) -> Result<Value> {
    let deadline = Instant::now() + Duration::from_secs(25);
    while lane.running() {
        lane.poll(s, v, clock);
        if Instant::now() > deadline {
            return Err(Error::new("REHEARSAL_TIMEOUT"));
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    if let Some(e) = lane.personal.error {
        return Err(Error::new(e));
    }
    lane.action(s, v, clock, "EIGHT_STATE", &json!({}))
}
pub(crate) fn run(offline: bool) -> Result<String> {
    let clock = NativeClock::default();
    let (scope, _, admission, mut vault) =
        crate::platform::launch(&clock, Arc::new(AtomicBool::new(false)))?;
    if scope.is_production() || !exercise_scope(&scope) {
        return Err(invalid());
    }
    let path = scope.target("spaces", "eight-personal-rehearsal")?;
    let mut s = if path.exists() {
        ConnectService::open_desktop(scope, &path, admission, &mut vault, &NativeIds, &clock)?
    } else if !offline {
        ConnectService::create_desktop(
            scope,
            &path,
            admission,
            &mut vault,
            &mut ExerciseReview,
            &NativeIds,
            &clock,
        )?
    } else {
        return Err(Error::new("REHEARSAL_NO_SAVE"));
    };
    eprintln!("REHEARSAL_SPACE_READY");
    let mut lane = Lane::new();
    if !offline {
        lane.personal.fixture = Some(
            ptds_cli::eight_sleep::personal::fixture::Server::with_discovery_denial(
                true,
                json!({"error":"insufficient_scope"}),
            )?,
        );
        let a = s.flow.store.eight_authority(&s.flow.session, &clock)?;
        if !a.as_ref().is_some_and(|a| a.1.enabled()) {
            if a.as_ref().is_some_and(|a| a.1.connected()) {
                return Err(Error::new("REHEARSAL_PAUSED"));
            }
            lane.action(
                &mut s,
                &mut vault,
                &clock,
                "EIGHT_PERSONAL_CONNECT",
                &json!({}),
            )?;
            eprintln!("REHEARSAL_CONNECT_SUBMITTED");
            let view = idle(&mut lane, &mut s, &mut vault, &clock)?;
            eprintln!("REHEARSAL_CONNECT_RETURNED");
            let auth = &view["eight_sleep"];
            let id = auth["verified_login"].as_str().ok_or_else(invalid)?;
            if auth["auth_receipt"]["outcome"] != "AUTHENTICATED" || auth["auth_receipt"]["http_status"] != 200 ||
                !auth["personal_pending"].is_null() || s.flow.store.eight_authority(&s.flow.session, &clock)? != a {
                return Err(Error::new("REHEARSAL_EARLY_DISCOVERY"));
            }
            if lane.personal.fixture.as_ref().ok_or_else(invalid)?.counts()!=[1,0] {return Err(Error::new("REHEARSAL_WIRE_COUNT"));}
            eprintln!("SAMPLE_AUTH_HTTP_200 POST=1 GET=0");
            let bad = lane.action(&mut s,&mut vault,&clock,"EIGHT_PERSONAL_DISCOVER",&json!({"id":"wrong"}));
            if bad.is_ok() || lane.personal.fixture.as_ref().ok_or_else(invalid)?.counts()!=[1,0] {return Err(invalid());}
            lane.action(&mut s,&mut vault,&clock,"EIGHT_PERSONAL_DISCOVER",&json!({"id":id}))?;
            let view=idle(&mut lane,&mut s,&mut vault,&clock)?;
            let pending = &view["eight_sleep"]["personal_pending"];
            if pending["sides"] != json!(["left"]) || pending["zone"] != "Etc/UTC" {
                return Err(Error::new("REHEARSAL_SUBJECT"));
            }
            if pending["discovery_reasons"] != json!(["EIGHT_SCOPE_DENIED"])
                || view["eight_sleep"]["diagnostic"]["stage"] != "DEVICE_DISCOVERY"
                || view["eight_sleep"]["diagnostic"]["status"] != 403
            {
                return Err(Error::new("REHEARSAL_DISCOVERY_DIAGNOSIS"));
            }
            eprintln!("REHEARSAL_DISCOVERY_LIMIT DEVICE_DISCOVERY 403");
            if s.flow.store.eight_authority(&s.flow.session, &clock)? != a {
                return Err(Error::new("REHEARSAL_EARLY_SAVE"));
            }
            lane.action(
                &mut s,
                &mut vault,
                &clock,
                "EIGHT_PERSONAL_CONFIRM",
                &json!({"id":pending["id"]}),
            )?;
        }
        eprintln!("REHEARSAL_CONFIRMED");
        let mut last = Value::Null;
        for op in [
            "EIGHT_PERSONAL_SLEEP",
            "EIGHT_PERSONAL_SLEEP",
            "EIGHT_PERSONAL_DEVICE",
        ] {
            eprintln!("REHEARSAL_ACTION {op}");
            lane.action(&mut s, &mut vault, &clock, op, &json!({}))?;
            eprintln!("REHEARSAL_DISPATCHED {op}");
            let v = idle(&mut lane, &mut s, &mut vault, &clock)?;
            if op == "EIGHT_PERSONAL_SLEEP" {
                let b = &v["eight_sleep"]["batches"]["sleep"];
                if !v["eight_sleep"]["diagnostic"].is_null()
                    || b["total"] != 6
                    || b["next"] != 6
                    || b["last_save"].is_null()
                    || (!last.is_null() && last != b["last_save"])
                {
                    return Err(Error::new("REHEARSAL_REPLAY"));
                }
                last = b["last_save"].clone();
            } else if v["eight_sleep"]["batches"]["device"]["total"] != 2
                || v["eight_sleep"]["progress"]["outcome"] != "PARTIAL_DEVICE_SCOPE"
                || v["eight_sleep"]["diagnostic"]["stage"] != "DEVICE_DISCOVERY"
            {
                return Err(Error::new("REHEARSAL_DEVICE"));
            }
        }
    }
    let a = s
        .flow
        .store
        .eight_authority(&s.flow.session, &clock)?
        .ok_or_else(invalid)?;
    eprintln!("REHEARSAL_READBACK");
    let progress = s.flow.store.eight_progress(&s.flow.session, &a, &clock)?;
    let request = progress
        .batches
        .get("sleep")
        .and_then(|b| b.last_save.clone())
        .ok_or_else(|| Error::new("REHEARSAL_NO_SAVE"))?;
    if s.flow
        .store
        .request_status(&s.flow.session, &request, &clock.utc())?["state"]
        != "COMMITTED"
    {
        return Err(invalid());
    }
    s.flow
        .store
        .catalog_detail(&s.flow.session, &request, 0, &clock.utc())?;
    drop(lane);
    s.close()?;
    Ok(request)
}
