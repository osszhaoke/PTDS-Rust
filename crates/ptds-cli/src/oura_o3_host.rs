//! Foreground synthetic O3 host. Services remain callable without a terminal.
use crate::{
    oura::{Binding, Client},
    oura_browser::Browser,
    oura_callback::Callback,
    oura_credentials::{PlatformVault, ScopedVault, Secret, local_data_key},
    oura_flow::{Flow, authorize, sync_authorized},
    oura_live_http::LiveWire,
    oura_secure_input::{SecretInput, TerminalSecretInput, recovery_key},
    terminal::{self, Control, Envelope},
};
use ptds_app::{
    Error, Result, canonical,
    ports::{Clock, Ids, Review, ReviewKind},
    provider_api::Window,
};
use ptds_sqlite::{HostStorageScope, Store, encryption::DataKey};
use serde_json::{Value, json};
use std::{
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::Ordering,
        mpsc::{self, Receiver},
    },
    time::{Duration, Instant},
};
struct HostClock(Instant);
struct Personal {
    governance: PathBuf,
    owner: Option<ptds_app::provider_admission::OwnerOperation>,
}
impl Clock for HostClock {
    fn millis(&self) -> u64 {
        self.0.elapsed().as_millis().min(u64::MAX as u128) as u64
    }
    fn utc(&self) -> String {
        ptds_app::time_profile::utc_now()
    }
}
struct RandomIds;
impl Ids for RandomIds {
    fn next(&self) -> Result<String> {
        let mut b = [0; 16];
        getrandom::fill(&mut b).map_err(|_| Error::new("RANDOM_UNAVAILABLE"))?;
        Ok(b.iter().map(|v| format!("{v:02x}")).collect())
    }
}
struct Confirm<'a> {
    rx: &'a Receiver<Envelope>,
    control: Arc<Control>,
    generation: u64,
    last: &'a mut Option<String>,
}
impl Review for Confirm<'_> {
    fn confirm(&mut self, op: &str, id: &str, summary: &str) -> Result<ReviewKind> {
        *self.last = Some(id.into());
        terminal::line(&format!("REVIEW {summary}"))?;
        let expected = format!("CONFIRM {op} {}", &id[..8]);
        terminal::line("请核对以上范围；完整输入下一行确认，输入 cancel 取消：")?;
        terminal::line(&expected)?;
        loop {
            if self.control.cancelled(self.generation) {
                return Err(Error::new("CANCELLED"));
            }
            match self.rx.recv_timeout(Duration::from_millis(25)) {
                Ok(v) if v.generation == self.generation && v.line == expected => {
                    return Ok(ReviewKind::InteractiveUnverified);
                }
                Ok(_) => return Err(Error::new("CONFIRMATION_DECLINED")),
                Err(mpsc::RecvTimeoutError::Timeout) => (),
                Err(_) => return Err(Error::new("CANCELLED")),
            }
        }
    }
}
/// Engineering callback adapter only: it cannot open a provider login page.
struct SyntheticBrowser;
impl Browser for SyntheticBrowser {
    fn open(&mut self, url: &Secret) -> Result<()> {
        let u = oauth2::url::Url::parse(
            std::str::from_utf8(&url.0).map_err(|_| Error::new("CALLBACK_FORMAT"))?,
        )
        .map_err(|_| Error::new("CALLBACK_FORMAT"))?;
        let q = u
            .query_pairs()
            .into_owned()
            .collect::<std::collections::BTreeMap<_, _>>();
        if q.get("client_id")
            .is_none_or(|v| !v.starts_with("SYNTHETIC-"))
        {
            return Err(Error::new("REAL_ENABLE_NOT_ADMITTED"));
        }
        let mut callback = oauth2::url::Url::parse(
            q.get("redirect_uri")
                .ok_or_else(|| Error::new("CALLBACK_FORMAT"))?,
        )
        .map_err(|_| Error::new("CALLBACK_FORMAT"))?;
        if callback.host_str() != Some("127.0.0.1") {
            return Err(Error::new("CALLBACK_FORMAT"));
        }
        callback
            .query_pairs_mut()
            .append_pair(
                "state",
                q.get("state")
                    .ok_or_else(|| Error::new("CALLBACK_FORMAT"))?,
            )
            .append_pair("code", "SYNTHETIC-code");
        let address = format!(
            "127.0.0.1:{}",
            callback
                .port()
                .ok_or_else(|| Error::new("CALLBACK_FORMAT"))?
        );
        let mut stream =
            std::net::TcpStream::connect(&address).map_err(|_| Error::new("CALLBACK_IO"))?;
        stream
            .set_write_timeout(Some(Duration::from_secs(1)))
            .map_err(|_| Error::new("CALLBACK_IO"))?;
        write!(
            stream,
            "GET {}?{} HTTP/1.1\r\nHost: {}\r\n\r\n",
            callback.path(),
            callback.query().unwrap_or(""),
            address
        )
        .map_err(|_| Error::new("CALLBACK_IO"))
    }
}
#[expect(
    clippy::too_many_arguments,
    reason = "Single worker receives ownership of space, secrets and bounded command channel"
)]
fn worker(
    mode: String,
    scope: HostStorageScope,
    path: PathBuf,
    key: Option<DataKey>,
    recovery: DataKey,
    client_secret: Secret,
    rx: Receiver<Envelope>,
    control: Arc<Control>,
    mut personal: Option<Personal>,
    started: Instant,
) -> Result<()> {
    let clock = HostClock(started);
    let mut vault = ScopedVault::for_scope(&scope);
    let ids = RandomIds;
    let mut last = None;
    let (mut flow, mut retiring) = if let Some(id) = mode.strip_prefix("retirement:") {
        last = Some(id.into());
        (
            None,
            Some(ptds_sqlite::Retirement::resume(
                scope.clone(),
                &path,
                id,
                &recovery,
                key.as_ref(),
            )?),
        )
    } else {
        let initial = if mode == "create" && scope.is_production() {
            let owner = personal
                .as_ref()
                .and_then(|p| p.owner.as_ref())
                .ok_or_else(|| Error::new("OWNER_OPERATION_REQUIRED"))?;
            Flow::create_owner(
                scope.clone(),
                &path,
                &mut vault,
                owner,
                &mut Confirm {
                    rx: &rx,
                    control: control.clone(),
                    generation: 0,
                    last: &mut last,
                },
                &ids,
                &clock,
            )?
        } else if matches!(mode.as_str(), "create" | "create-real-fixture") {
            Flow::create_fixture_with_vault(
                scope.clone(),
                &path,
                &mut vault,
                &if mode == "create-real-fixture" {
                    ptds_app::provider_admission::AssetProfile::synthetic_real()
                } else {
                    ptds_app::provider_admission::AssetProfile::synthetic()
                },
                &mut Confirm {
                    rx: &rx,
                    control: control.clone(),
                    generation: 0,
                    last: &mut last,
                },
                &ids,
                &clock,
            )?
        } else {
            Flow::open(
                scope.clone(),
                &path,
                key.as_ref()
                    .ok_or_else(|| Error::new("ENCRYPTION_KEY_REQUIRED"))?,
                &ids,
            )?
        };
        (Some(initial), None)
    };
    if let Some(owner) = personal.as_ref().and_then(|p| p.owner.as_ref())
        && let Some(f) = flow.as_mut()
    {
        f.store.activate_owner(&f.session, owner, &clock)?;
    }
    let mut binding: Option<Binding> = None;
    if scope.is_production()
        && let Some(f) = flow.as_mut()
        && let Some(v) = f.store.provider_connection(&f.session, &clock.utc())?
    {
        binding = Some(Binding {
            context: f.session.context()?.clone(),
            connection_id: v["connection_id"]
                .as_str()
                .ok_or_else(|| Error::new("PROVIDER_HISTORY"))?
                .into(),
            generation: v["connection_generation"]
                .as_str()
                .ok_or_else(|| Error::new("PROVIDER_HISTORY"))?
                .into(),
        });
    }
    let mut wire = None;
    let mut cursor = None;
    terminal::json(
        &json!({"event":"READY","schema":"6","contract":"0.7.0","scope":if scope.is_production(){"PERSONAL_LOCAL"}else{"SYNTHETIC_ONLY"},"real_connection":"NOT_CONNECTED","human":"NOT_RUN","pid":std::process::id().to_string(),"space":flow.as_ref().map(|f|f.store.identity().0),"retirement_request":last}),
    )?;
    if scope.is_production() {
        terminal::line(
            "本人前台操作：connect；check；save；refresh；query；page；history；pause；revoke；disconnect；export-json <标签>；export-csv <标签> <JSON标签>；backup <标签>；restore <备份标签> <新标签>；retire；cancel；quit。CHECK不保存健康记录；SAVE须另行批准。",
        )?;
    } else {
        terminal::line(
            "命令：connect-synthetic <本机夹具端口>；allow <起日> <止日> <已结束厂商日>；sync；query；page；history；pause；revoke；export-json <标签>；export-csv <标签> <完整JSON标签>；backup <标签>；restore <备份标签> <新空间标签>；retire [已发布产物类别/标签...]；retire-continue；cancel；quit。仅合成，不登录真实Oura。",
        )?;
    }
    let mut handled_generation = 0;
    let outcome: Result<()> = (|| {
        loop {
            let generation = control.generation.load(Ordering::SeqCst);
            if generation != handled_generation {
                if let Some(f) = flow.as_mut() {
                    f.cancel_check(&clock)?;
                }
                handled_generation = generation;
            }
            if control.quit.load(Ordering::SeqCst) {
                break;
            }
            let e = match rx.recv_timeout(Duration::from_millis(25)) {
                Ok(e) => e,
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(_) => break,
            };
            if control.cancelled(e.generation) {
                continue;
            }
            let args = e.line.split_whitespace().collect::<Vec<_>>();
            if args.is_empty() {
                continue;
            }
            let cancel = || control.cancelled(e.generation);
            let result: Result<Value> = (|| {
                if let Some(r) = retiring.as_mut() {
                    return match args.as_slice() {
                        ["query"] => r.status(&clock.utc()),
                        ["retire-continue"] => {
                            crate::oura_assets::execute_retirement(r, &mut vault, &clock, &cancel)
                        }
                        _ => Err(Error::new("ASSET_RETIREMENT_PENDING")),
                    };
                }
                let f = flow.as_mut().ok_or_else(|| Error::new("SPACE_CLOSED"))?;
                match args.as_slice() {
                    ["connect-synthetic", port] if !scope.is_production() => {
                        let port: u16 = port.parse().map_err(|_| Error::new("INVALID_PORT"))?;
                        let next = LiveWire::synthetic_loopback(std::net::SocketAddr::from((
                            [127, 0, 0, 1],
                            port,
                        )))
                        .map_err(|_| Error::new("ENDPOINT"))?;
                        let callback = Callback::bind(0)?;
                        let c = Client {
                            client_id: "SYNTHETIC-PTDS-O3".into(),
                            secret: Secret::new(client_secret.0.to_vec())?,
                            registered_redirect: callback.redirect(),
                        };
                        let b = Binding {
                            context: f.session.context()?.clone(),
                            connection_id: ids.next()?,
                            generation: "1".into(),
                        };
                        let id = ids.next()?;
                        last = Some(id.clone());
                        let v = authorize(
                            f,
                            &c,
                            callback,
                            &b,
                            &id,
                            &mut SyntheticBrowser,
                            &mut vault,
                            &next,
                            &clock,
                            &cancel,
                        )?;
                        binding = Some(b);
                        wire = Some(next);
                        Ok(v)
                    }
                    ["check-synthetic", start, end, anchor] if !scope.is_production() => {
                        f.cancel_check(&clock)?;
                        let b = binding
                            .as_ref()
                            .ok_or_else(|| Error::new("CONNECTION_REQUIRED"))?;
                        let w = wire
                            .as_ref()
                            .ok_or_else(|| Error::new("CONNECTION_REQUIRED"))?;
                        let access =
                            crate::oura::access_token(b, &vault, &mut f.store, &f.session, &clock)?;
                        f.check(
                            &b.connection_id,
                            &b.generation,
                            Window {
                                start_day: (*start).into(),
                                end_day: (*end).into(),
                                last_completed_vendor_day: (*anchor).into(),
                            },
                            &mut crate::oura_http::Pages {
                                wire: w,
                                access: &access,
                            },
                            &mut Confirm {
                                rx: &rx,
                                control: control.clone(),
                                generation: e.generation,
                                last: &mut last,
                            },
                            &ids,
                            &clock,
                            &cancel,
                        )
                    }
                    ["allow", start, end, anchor] if !scope.is_production() => {
                        let b = binding
                            .as_ref()
                            .ok_or_else(|| Error::new("CONNECTION_REQUIRED"))?;
                        f.allow(
                            &b.connection_id,
                            &b.generation,
                            Window {
                                start_day: (*start).into(),
                                end_day: (*end).into(),
                                last_completed_vendor_day: (*anchor).into(),
                            },
                            &mut Confirm {
                                rx: &rx,
                                control: control.clone(),
                                generation: e.generation,
                                last: &mut last,
                            },
                            &ids,
                            &clock,
                        )
                    }
                    ["sync"] if !scope.is_production() => {
                        let r = sync_authorized(
                            f,
                            binding
                                .as_ref()
                                .ok_or_else(|| Error::new("CONNECTION_REQUIRED"))?,
                            &vault,
                            wire.as_ref()
                                .ok_or_else(|| Error::new("CONNECTION_REQUIRED"))?,
                            &ids,
                            &clock,
                            &cancel,
                        );
                        last = f.status()["request_id"].as_str().map(str::to_owned);
                        r
                    }
                    [op @ ("connect" | "check" | "save" | "refresh")] if scope.is_production() => {
                        if *op == "check" {
                            f.cancel_check(&clock)?;
                        }
                        use ptds_app::provider_admission::{Operation, OwnerOperation};
                        let p = personal
                            .as_mut()
                            .ok_or_else(|| Error::new("OWNER_OPERATION_REQUIRED"))?;
                        let owner = OwnerOperation::load(
                            &p.governance,
                            &mut Confirm {
                                rx: &rx,
                                control: control.clone(),
                                generation: e.generation,
                                last: &mut last,
                            },
                            &ids,
                            &clock,
                        )?;
                        if (*op == "check" && owner.mode() != Operation::ConformityCheck)
                            || (*op == "save" && owner.mode() != Operation::Save)
                        {
                            return Err(Error::new("OWNER_OPERATION_SCOPE"));
                        }
                        f.store.activate_owner(&f.session, &owner, &clock)?;
                        let next = LiveWire::production(&owner, &clock)
                            .map_err(|_| Error::new("NOT_ADMITTED"))?;
                        let window = owner.window().clone();
                        p.owner = Some(owner.clone());
                        match *op {
                            "connect" => {
                                if client_secret.0.is_empty() {
                                    return Err(Error::new("REOPEN_WITH_SECURE_INPUT"));
                                }
                                let callback = Callback::bind(8765)?;
                                let client = Client {
                                    client_id: owner.client_id().into(),
                                    registered_redirect: owner.redirect().into(),
                                    secret: Secret::new(client_secret.0.to_vec())?,
                                };
                                let b = Binding {
                                    context: f.session.context()?.clone(),
                                    connection_id: ids.next()?,
                                    generation: "1".into(),
                                };
                                let id = ids.next()?;
                                last = Some(id.clone());
                                let v = authorize(
                                    f,
                                    &client,
                                    callback,
                                    &b,
                                    &id,
                                    &mut crate::oura_browser::PlatformBrowser,
                                    &mut vault,
                                    &next,
                                    &clock,
                                    &cancel,
                                )?;
                                binding = Some(b);
                                wire = Some(next);
                                Ok(v)
                            }
                            "check" => {
                                let b = binding
                                    .as_ref()
                                    .ok_or_else(|| Error::new("CONNECTION_REQUIRED"))?;
                                let access = crate::oura::access_token(
                                    b,
                                    &vault,
                                    &mut f.store,
                                    &f.session,
                                    &clock,
                                )?;
                                let result = f.check(
                                    &b.connection_id,
                                    &b.generation,
                                    window,
                                    &mut crate::oura_http::Pages {
                                        wire: &next,
                                        access: &access,
                                    },
                                    &mut Confirm {
                                        rx: &rx,
                                        control: control.clone(),
                                        generation: e.generation,
                                        last: &mut last,
                                    },
                                    &ids,
                                    &clock,
                                    &cancel,
                                );
                                wire = Some(next);
                                result
                            }
                            "save" => {
                                let b = binding
                                    .as_ref()
                                    .ok_or_else(|| Error::new("CONNECTION_REQUIRED"))?;
                                f.allow(
                                    &b.connection_id,
                                    &b.generation,
                                    window,
                                    &mut Confirm {
                                        rx: &rx,
                                        control: control.clone(),
                                        generation: e.generation,
                                        last: &mut last,
                                    },
                                    &ids,
                                    &clock,
                                )?;
                                let result =
                                    sync_authorized(f, b, &vault, &next, &ids, &clock, &cancel);
                                last = f.status()["request_id"].as_str().map(str::to_owned);
                                wire = Some(next);
                                result
                            }
                            _ => {
                                if client_secret.0.is_empty() {
                                    return Err(Error::new("REOPEN_WITH_SECURE_INPUT"));
                                }
                                let b = binding
                                    .as_ref()
                                    .ok_or_else(|| Error::new("CONNECTION_REQUIRED"))?;
                                let client = Client {
                                    client_id: owner.client_id().into(),
                                    registered_redirect: owner.redirect().into(),
                                    secret: Secret::new(client_secret.0.to_vec())?,
                                };
                                let id = ids.next()?;
                                last = Some(id.clone());
                                let result = crate::oura::OAuth::default().refresh(
                                    &client,
                                    b,
                                    &mut f.store,
                                    &f.session,
                                    &id,
                                    &mut vault,
                                    &next,
                                    &clock,
                                    &cancel,
                                );
                                wire = Some(next);
                                result
                            }
                        }
                    }
                    ["disconnect"] => {
                        let b = binding
                            .as_ref()
                            .ok_or_else(|| Error::new("CONNECTION_REQUIRED"))?;
                        // If an active local permission exists, close it before removing credentials.
                        if f.status()["permission_id"].is_string() {
                            f.control(
                                "GRANT_DISCONNECT",
                                &mut Confirm {
                                    rx: &rx,
                                    control: control.clone(),
                                    generation: e.generation,
                                    last: &mut last,
                                },
                                &ids,
                                &clock,
                            )?;
                        }
                        let id = ids.next()?;
                        Confirm {
                            rx: &rx,
                            control: control.clone(),
                            generation: e.generation,
                            last: &mut last,
                        }
                        .confirm(
                            "DISCONNECT",
                            &id,
                            "断开仅删除本分支账号凭据，保留历史资产",
                        )?;
                        crate::oura::OAuth::default().disconnect(
                            b,
                            &mut vault,
                            &mut f.store,
                            &f.session,
                            &clock,
                        )?;
                        binding = None;
                        wire = None;
                        Ok(json!({"state":"DISCONNECTED","history_preserved":true}))
                    }
                    ["query"] => match &last {
                        Some(id) => f.store.request_status(&f.session, id, &clock.utc()),
                        None => f.query(&clock),
                    },
                    ["page"] => {
                        Ok(json!({"event":"PAGE","rows":f.store.page(&f.session,0,&clock.utc())?}))
                    }
                    ["restoration-status"] => f.store.restoration_status(&f.session, &clock.utc()),
                    ["query-restore", label] => {
                        let target = scope.target("spaces", label)?;
                        let k = local_data_key(&mut vault, &target, false)?;
                        let mut restored = Flow::open(scope.clone(), &target, &k, &ids)?;
                        let r = restored
                            .store
                            .restoration_status(&restored.session, &clock.utc());
                        restored.close()?;
                        r
                    }
                    ["history"] => {
                        if cursor.is_none() {
                            cursor = Some(f.store.begin_history(&f.session, &clock.utc())?);
                        }
                        f.store
                            .history_page(&f.session, cursor.as_mut().unwrap(), &clock.utc())
                    }
                    ["pause"] | ["revoke"] => f.control(
                        if args[0] == "pause" {
                            "GRANT_PAUSE"
                        } else {
                            "GRANT_REVOKE"
                        },
                        &mut Confirm {
                            rx: &rx,
                            control: control.clone(),
                            generation: e.generation,
                            last: &mut last,
                        },
                        &ids,
                        &clock,
                    ),
                    ["export-json", label] | ["backup", label] => {
                        let op = if args[0] == "backup" {
                            "BACKUP"
                        } else {
                            "EXPORT_JSON"
                        };
                        let target = scope
                            .target(if op == "BACKUP" { "backups" } else { "exports" }, label)?;
                        crate::oura_assets::deliver(
                            &mut f.store,
                            &f.session,
                            op,
                            &target,
                            if op == "BACKUP" {
                                Some(&recovery)
                            } else {
                                None
                            },
                            &mut Confirm {
                                rx: &rx,
                                control: control.clone(),
                                generation: e.generation,
                                last: &mut last,
                            },
                            &ids,
                            &clock,
                            &cancel,
                        )
                    }
                    ["export-csv", label, related] => crate::oura_assets::deliver_csv(
                        &mut f.store,
                        &f.session,
                        &scope.target("exports", label)?,
                        &scope.target("exports", related)?,
                        &mut Confirm {
                            rx: &rx,
                            control: control.clone(),
                            generation: e.generation,
                            last: &mut last,
                        },
                        &ids,
                        &clock,
                        &cancel,
                    ),
                    ["restore", backup, label] => {
                        let b = scope.target("backups", backup)?;
                        let target = scope.target("spaces", label)?;
                        if target.exists() {
                            return Err(Error::new("CREATE_INCOMPLETE_OR_EXISTS"));
                        }
                        let bytes = crate::oura_assets::read_manifest(&scope, &b, &cancel)?;
                        let mut a = f.session.prepare_action(
                            "RESTORE",
                            json!({"target":target,"manifest_sha256":canonical::sha256(&bytes)}),
                            &mut Confirm {
                                rx: &rx,
                                control: control.clone(),
                                generation: e.generation,
                                last: &mut last,
                            },
                            &ids,
                            &clock,
                        )?;
                        let mut attempt = crate::oura_credentials::DataKeyAttempt::new(
                            &mut vault, &scope, &target,
                        )?;
                        let result = Store::restore_encrypted_with_key(
                            scope.clone(),
                            &b,
                            &target,
                            &f.session,
                            &mut a,
                            &clock,
                            &cancel,
                            &recovery,
                            || attempt.supply(),
                        );
                        attempt.finish(result)?;
                        Ok(
                            json!({"event":"RESTORED_ISOLATED","target":target,"account_capability_restored":false}),
                        )
                    }
                    ["retire", selected @ ..] => {
                        let mut targets = Vec::new();
                        for x in selected {
                            let (kind, label) = x
                                .split_once('/')
                                .ok_or_else(|| Error::new("INVALID_TARGET_NAME"))?;
                            if !matches!(kind, "exports" | "backups") {
                                return Err(Error::new("PATH_NOT_ADMITTED"));
                            }
                            targets.push(scope.target(kind, label)?);
                        }
                        let preview =
                            f.store
                                .retirement_preview(&f.session, &targets, &clock.utc())?;
                        let mut a = f.session.prepare_profile_action(
                            "RETIRE_ASSETS",
                            preview,
                            &serde_json::from_value(
                                f.store.asset_profile(&f.session, &clock.utc())?["profile"].clone(),
                            )
                            .map_err(|_| Error::new("ASSET_PROFILE_NOT_ADMITTED"))?,
                            &mut Confirm {
                                rx: &rx,
                                control: control.clone(),
                                generation: e.generation,
                                last: &mut last,
                            },
                            &ids,
                            &clock,
                        )?;
                        let f = flow.take().unwrap();
                        let mut r = f
                            .store
                            .begin_retirement(&f.session, &mut a, &recovery, &clock)?;
                        let result = crate::oura_assets::execute_retirement(
                            &mut r, &mut vault, &clock, &cancel,
                        );
                        retiring = Some(r);
                        result
                    }
                    _ => Err(Error::new("INVALID_COMMAND")),
                }
            })();
            match result {
                Ok(v) => terminal::json(&v)?,
                Err(err) => terminal::json(
                    &json!({"event":"ERROR","code":err.code,"request_id":last,"retry_action":"QUERY_ORIGINAL_REQUEST","human":"NOT_RUN"}),
                )?,
            }
        }
        Ok(())
    })();
    let close = if let Some(f) = flow {
        f.close()
    } else if let Some(r) = retiring {
        r.close()
    } else {
        Ok(())
    };
    outcome?;
    close?;
    terminal::line("EXIT_READY CLOSED_UNLOCKED")
}
/// Secrets are read before the sole command reader is started. This is an
/// explicitly synthetic entry, never a fallback for unavailable real credentials.
pub fn run(mode: &str, run_root: &Path, label: &str) -> Result<()> {
    terminal::require_tty()?;
    let scope = HostStorageScope::o3_synthetic(run_root)?;
    crate::lease::admit(&scope)?;
    let path = scope.target("spaces", label)?;
    if matches!(mode, "create" | "create-real-fixture") && path.exists() {
        return Err(Error::new("CREATE_INCOMPLETE_OR_EXISTS"));
    }
    if !matches!(mode, "create" | "open-existing" | "create-real-fixture") {
        return Err(Error::new("INVALID_COMMAND"));
    }
    terminal::line("仅合成模式。请输入 SYNTHETIC- 开头的虚构客户端秘密（不回显）：")?;
    let secret = TerminalSecretInput.read_secret()?;
    if !secret.0.starts_with(b"SYNTHETIC-") {
        return Err(Error::new("REAL_ENABLE_NOT_ADMITTED"));
    }
    terminal::line("请输入独立备份/清退恢复口令两次（每次至少24字节，不回显；由你保管）：")?;
    let recovery = recovery_key(&mut TerminalSecretInput)?;
    let key = if matches!(mode, "create" | "create-real-fixture") {
        None
    } else {
        Some(local_data_key(&mut PlatformVault, &path, false)?)
    };
    let (tx, rx) = mpsc::sync_channel(32);
    let control = Arc::new(Control::new());
    let c = control.clone();
    let mode = mode.to_owned();
    let handle = std::thread::spawn(move || {
        worker(
            mode,
            scope,
            path,
            key,
            recovery,
            secret,
            rx,
            c,
            None,
            Instant::now(),
        )
    });
    interact(handle, control, tx)
}
fn interact(
    handle: std::thread::JoinHandle<Result<()>>,
    control: Arc<Control>,
    tx: mpsc::SyncSender<Envelope>,
) -> Result<()> {
    use std::os::fd::{AsFd, AsRawFd};
    let mut input = std::fs::File::from(
        io::stdin()
            .as_fd()
            .try_clone_to_owned()
            .map_err(|_| Error::new("INPUT_IO"))?,
    );
    let mut pending = Vec::new();
    let mut overlong = false;
    let mut bytes = [0; 4096];
    let result: Result<()> = (|| {
        while !handle.is_finished() && !control.quit.load(Ordering::SeqCst) {
            if !terminal::input_ready(input.as_raw_fd())? {
                continue;
            }
            let n = input.read(&mut bytes).map_err(|_| Error::new("INPUT_IO"))?;
            if n == 0 {
                break;
            }
            for b in &bytes[..n] {
                if *b != b'\n' {
                    if pending.len() < 4096 {
                        pending.push(*b);
                    } else {
                        overlong = true;
                    }
                    continue;
                }
                if overlong {
                    pending.clear();
                    overlong = false;
                    terminal::line("COMMAND_LIMIT")?;
                    continue;
                }
                let line = std::str::from_utf8(&pending)
                    .map_err(|_| Error::new("INVALID_UTF8"))?
                    .trim_end_matches('\r')
                    .to_owned();
                pending.clear();
                if line == "quit" {
                    control.quit.store(true, Ordering::SeqCst);
                    terminal::line("QUIT_ACK")?;
                    break;
                }
                if line == "cancel" {
                    control.generation.fetch_add(1, Ordering::SeqCst);
                    terminal::line("CANCEL_ACK")?;
                    continue;
                }
                let e = Envelope {
                    line,
                    generation: control.generation.load(Ordering::SeqCst),
                };
                if tx.try_send(e).is_err() {
                    terminal::line("COMMAND_QUEUE_FULL")?;
                }
            }
        }
        Ok(())
    })();
    control.quit.store(true, Ordering::SeqCst);
    drop(tx);
    let worker = handle.join().map_err(|_| Error::new("HOST_FAILED"))?;
    result?;
    worker
}

/// Reopens only the encrypted terminal journal. It never resumes erasure automatically.
pub fn retirement(run_root: &Path, label: &str, request: &str) -> Result<()> {
    terminal::require_tty()?;
    let scope = HostStorageScope::o3_synthetic(run_root)?;
    crate::lease::admit(&scope)?;
    retirement_in_scope(scope, label, request)
}
pub(crate) fn personal_retirement(label: &str, request: &str) -> Result<()> {
    terminal::require_tty()?;
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .ok_or_else(|| Error::new("PLATFORM_HOME"))?;
    retirement_in_scope(HostStorageScope::personal(&home)?, label, request)
}
fn retirement_in_scope(scope: HostStorageScope, label: &str, request: &str) -> Result<()> {
    let path = scope.target("spaces", label)?;
    terminal::line(
        "清退结果回查：请输入独立恢复口令两次。进入后 query 只回查，retire-continue 才续行原决定；quit 退出。",
    )?;
    let recovery = recovery_key(&mut TerminalSecretInput)?;
    let key = match local_data_key(&mut ScopedVault::for_scope(&scope), &path, false) {
        Ok(k) => Some(k),
        Err(e) if e.code == "CREDENTIAL_MISSING" => None,
        Err(e) => return Err(e),
    };
    let (tx, rx) = mpsc::sync_channel(32);
    let control = Arc::new(Control::new());
    let c = control.clone();
    let mode = format!("retirement:{request}");
    let handle = std::thread::spawn(move || {
        worker(
            mode,
            scope,
            path,
            key,
            recovery,
            Secret::new(b"SYNTHETIC-NOT-USED".to_vec())?,
            rx,
            c,
            None,
            Instant::now(),
        )
    });
    interact(handle, control, tx)
}

/// Personal launcher shares the same worker, queue and resource termination.
/// No fixture URL, CA, vault override or private-root argument is exposed.
pub(crate) fn personal(mode: &str, governance: &Path, label: &str) -> Result<()> {
    use ptds_app::provider_admission::OwnerOperation;
    use std::os::unix::fs::DirBuilderExt;
    terminal::require_tty()?;
    if !matches!(mode, "create" | "open-existing" | "authorize-existing") {
        return Err(Error::new("INVALID_COMMAND"));
    }
    struct InitialReview;
    impl Review for InitialReview {
        fn confirm(&mut self, op: &str, id: &str, summary: &str) -> Result<ReviewKind> {
            terminal::line(&format!("REVIEW {summary}"))?;
            let expected = format!("CONFIRM {op} {}", &id[..8]);
            terminal::line(&expected)?;
            let mut line = String::new();
            io::stdin()
                .read_line(&mut line)
                .map_err(|_| Error::new("INPUT_IO"))?;
            if line.trim() != expected {
                return Err(Error::new("CONFIRMATION_DECLINED"));
            }
            Ok(ReviewKind::InteractiveUnverified)
        }
    }
    let started = Instant::now();
    let clock = HostClock(started);
    let owner = if mode == "open-existing" {
        None
    } else {
        Some(OwnerOperation::load(
            governance,
            &mut InitialReview,
            &RandomIds,
            &clock,
        )?)
    };
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .ok_or_else(|| Error::new("PLATFORM_HOME"))?;
    if !home.is_absolute()
        || home
            .canonicalize()
            .map_err(|_| Error::new("PLATFORM_HOME"))?
            != home
    {
        return Err(Error::new("PLATFORM_HOME"));
    }
    if mode == "create" {
        for part in [
            "Library",
            "Library/Application Support",
            "Library/Application Support/PTDS",
            "Library/Application Support/PTDS/Oura",
            "Library/Application Support/PTDS/Oura/spaces",
            "Library/Application Support/PTDS/Oura/exports",
            "Library/Application Support/PTDS/Oura/backups",
        ] {
            let dir = home.join(part);
            if dir.exists() {
                if dir
                    .canonicalize()
                    .map_err(|_| Error::new("PATH_NOT_ADMITTED"))?
                    != dir
                    || !dir.is_dir()
                {
                    return Err(Error::new("PATH_NOT_ADMITTED"));
                }
            } else {
                std::fs::DirBuilder::new()
                    .mode(0o700)
                    .create(dir)
                    .map_err(|_| Error::new("STORAGE_IO"))?;
            }
        }
    }
    let scope = HostStorageScope::personal(&home)?;
    let path = scope.target("spaces", label)?;
    if mode == "create" && path.exists() {
        return Err(Error::new("CREATE_INCOMPLETE_OR_EXISTS"));
    }
    let secret = if mode == "open-existing" {
        Secret(Vec::new().into())
    } else {
        terminal::line("请输入本人新应用的客户端秘密（不回显；不接受旧工程凭据）：")?;
        let v = TerminalSecretInput.read_secret()?;
        if v.0.starts_with(b"SYNTHETIC-") {
            return Err(Error::new("TEST_CREDENTIAL_REJECTED"));
        }
        v
    };
    terminal::line("独立备份/恢复口令输入两次（不回显，由本人保管；不恢复账号许可）：")?;
    let recovery = recovery_key(&mut TerminalSecretInput)?;
    let key = if mode == "create" {
        None
    } else {
        Some(local_data_key(
            &mut ScopedVault::for_scope(&scope),
            &path,
            false,
        )?)
    };
    let (tx, rx) = mpsc::sync_channel(32);
    let control = Arc::new(Control::new());
    let c = control.clone();
    let mode = if mode == "authorize-existing" {
        "open-existing"
    } else {
        mode
    }
    .to_owned();
    let p = Personal {
        governance: governance.to_owned(),
        owner,
    };
    let handle = std::thread::spawn(move || {
        worker(
            mode,
            scope,
            path,
            key,
            recovery,
            secret,
            rx,
            c,
            Some(p),
            started,
        )
    });
    interact(handle, control, tx)
}
