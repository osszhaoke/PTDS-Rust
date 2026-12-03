mod files;
#[cfg(feature = "storage")]
mod framing;
#[cfg(feature = "storage")]
mod host;
#[cfg(feature = "storage")]
mod lease;
#[cfg(feature = "storage")]
mod ocr;
#[cfg(feature = "storage")]
pub mod oura;
#[cfg(feature = "storage")]
pub mod oura_credentials;
#[cfg(feature = "storage")]
pub mod oura_http;
#[cfg(feature = "storage")]
mod replay;
#[cfg(feature = "storage")]
mod terminal;
use ptds_app::{Error, Result, canonical, csv_input};
use std::{collections::BTreeMap, env, path::Path, process::ExitCode};
fn execute() -> Result<()> {
    let args: Vec<String> = env::args().collect();
    #[cfg(feature = "live-oura")]
    if args.len() == 4 && args[1] == "oura-real-retirement" {
        return ptds_cli::oura_real_host::retirement(&args[2], &args[3]);
    }
    #[cfg(feature = "live-oura")]
    if args.len() == 5 && args[1] == "oura-real" {
        return ptds_cli::oura_real_host::run(&args[2], Path::new(&args[3]), &args[4]);
    }
    #[cfg(feature = "live-oura")]
    if args.len() == 5 && args[1] == "oura-o3" {
        return ptds_cli::oura_o3_host::run(&args[2], Path::new(&args[3]), &args[4]);
    }
    #[cfg(feature = "live-oura")]
    if args.len() == 6 && args[1] == "oura-o3" && args[2] == "retirement" {
        return ptds_cli::oura_o3_host::retirement(Path::new(&args[3]), &args[4], &args[5]);
    }
    #[cfg(feature = "storage")]
    if args.len() == 4
        && args[1] == "ocr-host"
        && matches!(args[2].as_str(), "create" | "open-existing")
    {
        return ocr::run(&args[2], &args[3]);
    }
    if args.len() == 2 && args[1] == "--help" {
        println!(
            "ptds validate|compute-ephemeral <synthetic.csv>\nStorage build: create|open-existing <absolute-space>; restore <backup-dir> <new-space>. SYNTHETIC ONLY; persistent commands require TTY."
        );
        return Ok(());
    }
    #[cfg(feature = "storage")]
    if (args.len() == 3 && matches!(args[1].as_str(), "create" | "open-existing"))
        || (args.len() == 4 && args[1] == "restore")
    {
        return host::run(&args[1], &args[2..]);
    }
    if args.len() != 3 || !matches!(args[1].as_str(), "validate" | "compute-ephemeral") {
        return Err(Error::new("INVALID_COMMAND"));
    }
    let bytes = files::read_csv(Path::new(&args[2]), &|| false)?;
    let defs = ptds_app::definitions()?;
    let parsed = csv_input::parse(bytes, &defs, &|| false)?;
    if args[1] == "validate" {
        println!(
            "{}",
            serde_json::json!({"status":"VALID","records":parsed.rows.len().to_string(),"nature":"SYNTHETIC"})
        );
        return Ok(());
    }
    let mut groups = BTreeMap::<_, Vec<_>>::new();
    for row in &parsed.rows {
        groups
            .entry((&row.metric_id, &row.nature, &row.time_key))
            .or_default()
            .push(row.observation(row.ordinal.clone(), 1)?);
    }
    let mut results = Vec::new();
    for ((metric, nature, time_key), rows) in groups {
        let def = defs
            .iter()
            .find(|d| &d.metric_id == metric)
            .ok_or_else(|| Error::new("UNKNOWN_METRIC"))?;
        let result = ptds_core::selection::calculate(&def.validate()?, &rows, None, &|| false)?;
        let (status, value, rounded) = match result.result {
            ptds_core::model::ResultValue::Exact { value, rounded } => {
                ("EXACT", Some(value.canonical()), rounded)
            }
            ptds_core::model::ResultValue::Missing => ("MISSING", None, false),
            ptds_core::model::ResultValue::Unknown => ("UNKNOWN", None, false),
            ptds_core::model::ResultValue::Conflict => ("CONFLICT", None, false),
        };
        let refs: Vec<_> = result
            .inputs
            .iter()
            .map(|r| serde_json::json!({"record":r.id,"revision":r.revision.to_string()}))
            .collect();
        results.push(serde_json::json!({"status":status,"value":value,"rounded":rounded,"unit":def.to_unit,"definition":def.id,"version":def.version,"nature":nature,"time_key":time_key,"inputs":refs}));
    }
    let bytes = canonical::bytes(
        &serde_json::json!({"nature":"SYNTHETIC","mode":"EPHEMERAL","results":results}),
    )?;
    println!(
        "{}",
        String::from_utf8(bytes).map_err(|_| Error::new("ENCODING"))?
    );
    Ok(())
}
fn main() -> ExitCode {
    match execute() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{}", e.code);
            ExitCode::from(2)
        }
    }
}
