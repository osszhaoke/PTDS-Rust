//! Public regional destinations and per-space account-service preferences.
//! A selection directs setup. A signed project capability and a user grant admit data.
use ptds_app::{Error, Result, commands::Context, ports::Ids};
use ptds_cli::connect_service::NativeIds;
use ptds_sqlite::HostStorageScope;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{fs, io::{Read, Write}, os::unix::fs::OpenOptionsExt, path::PathBuf, sync::OnceLock};

#[derive(Deserialize, Serialize)]
pub struct Place {
    id: String, market: String, zh: String, en: String, account: Option<String>,
}
pub fn places() -> &'static [Place] {
    static PLACES: OnceLock<Vec<Place>> = OnceLock::new();
    PLACES.get_or_init(|| serde_json::from_str(include_str!("region_places.json")).expect("checked region catalogue"))
}
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Choice { pub place: String, pub service: String }
fn invalid() -> Error { Error::new("REGION_INVALID") }
fn io() -> Error { Error::new("REGION_STORAGE_UNAVAILABLE") }
pub fn validate(brand: &str, c: &Choice) -> Result<()> {
    let service = match brand {
        "GARMIN" => matches!(c.service.as_str(),"CN"|"GLOBAL"),
        "OURA" | "WHOOP" => c.service == "OFFICIAL",
        _ => false,
    };
    if service && (brand == "GARMIN" && c.place == "UNSPECIFIED" || places().iter().any(|v|v.id==c.place)) { Ok(()) } else { Err(invalid()) }
}
pub fn destination(key: &str, place: Option<&str>) -> Result<&'static str> {
    Ok(match key {
        "account" => places().iter().find(|p|Some(p.id.as_str())==place)
            .and_then(|p|p.account.as_deref()).ok_or_else(invalid)?,
        "account_help" => "https://support.garmin.com/zh-CN/?faq=96tQDOurKa5XYlXZVr0ZL6",
        "locations" => "https://support.garmin.com/en-US/?faq=JotN1WAuYF7UBw3nP79MD7",
        "partner_cn" => "https://www.garmin.cn/zh-CN/forms/GarminConnectDeveloperAccess-China/",
        "partner_global" => "https://www.garmin.com/en-US/forms/StarterGarminConnectDeveloperAccess/",
        "garmin_docs" => "https://developer.garmin.com/gc-developer-program/overview/",
        "garmin_global_account" => "https://connect.garmin.com/",
        "garmin_personal_cn" => ptds_app::garmin_personal::KEY_PAGE,
        "garmin_personal_docs" => "https://developer.garmin.com/gc-developer-program/personal/swagger-docs/",
        "eight_help" => "https://public-api.8slp.net/connectors",
        "whoop_docs" => "https://developer.whoop.com/api/",
        "whoop_help" => "https://support.whoop.com/",
        "oura_help" if place==Some("CN") => "https://support.ouraring.com/hc/zh-cn",
        "oura_help" => "https://support.ouraring.com/hc/en-us",
        "oura_docs" => "https://cloud.ouraring.com/v2/docs",
        _ => return Err(invalid()),
    })
}
pub fn unit(service: &str) -> Result<&'static str> {
    match service { "CN"=>Ok("garmin-cn"), "GLOBAL"=>Ok("garmin-global"), _=>Err(invalid()) }
}
fn file(scope:&HostStorageScope, ctx:&Context, brand:&str)->Result<PathBuf>{
    if !matches!(brand,"GARMIN"|"OURA"|"WHOOP"){return Err(invalid());}
    // A restore, another branch or another principal must not pick up someone else's selection.
    let identity=ptds_app::canonical::digest("input/1",&serde_json::json!([ctx.space,ctx.branch,ctx.principal,brand]))?;
    let path=scope.root().join(format!("device-region-{identity}.json"));
    scope.directory(&path,true)?;
    Ok(path)
}
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Saved { choice:Choice, generation:String }
fn saved(scope:&HostStorageScope, ctx:&Context, brand:&str)->Result<Option<Saved>> {
    let path=file(scope,ctx,brand)?;
    match fs::symlink_metadata(&path) {
        Err(e) if e.kind()==std::io::ErrorKind::NotFound => return Ok(None),
        Ok(meta) if meta.len() <= 512 => scope.file(&path)?,
        _ => return Err(io()),
    }
    let mut bytes=Vec::new();
    fs::File::open(path).map_err(|_|io())?.take(513).read_to_end(&mut bytes).map_err(|_|io())?;
    let value:Saved=serde_json::from_slice(&bytes).map_err(|_|invalid())?;
    validate(brand,&value.choice)?;
    ptds_app::grants::id(&value.generation)?;
    Ok(Some(value))
}
pub fn read(scope:&HostStorageScope,ctx:&Context,brand:&str)->Result<Option<Choice>> {
    Ok(saved(scope,ctx,brand)?.map(|v|v.choice))
}
pub fn generation(scope:&HostStorageScope,ctx:&Context)->Result<String> {
    saved(scope,ctx,"GARMIN")?.map(|v|v.generation).ok_or(Error::new("REGION_REQUIRED"))
}
pub fn store(scope:&HostStorageScope,ctx:&Context,brand:&str,c:&Choice)->Result<()>{
    validate(brand,c)?;
    let path=file(scope,ctx,brand)?;
    let prior=saved(scope,ctx,brand)?;
    let generation=match prior {Some(v) if v.choice.service==c.service=>v.generation,_=>NativeIds.next()?};
    let entry=Saved{choice:c.clone(),generation};
    let temp=scope.root().join(format!(".region-{}.tmp",NativeIds.next()?));
    let mut f=fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&temp).map_err(|_|io())?;
    let result=(||{
        f.write_all(&serde_json::to_vec(&entry).map_err(|_|invalid())?).map_err(|_|io())?;
        f.sync_all().map_err(|_|io())?;
        fs::rename(&temp,path).map_err(|_|io())?;
        fs::File::open(scope.root()).and_then(|d|d.sync_all()).map_err(|_|io())
    })();
    if result.is_err(){let _=fs::remove_file(temp);}
    result
}
pub fn decode(value: &Value, brand:&str)->Result<Choice>{
    let c=serde_json::from_value(value.clone()).map_err(|_|invalid())?;
    validate(brand,&c)?;
    Ok(c)
}

