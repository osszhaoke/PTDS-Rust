use crate::{
    Error, Result, canonical,
    ports::{PackageRead, PackageSink},
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
pub const MAX_PACKAGE: u64 = 512 * 1024 * 1024;
/// One mapping for producers and consumers; v2 remains an explicit historical format.
pub fn format_label(operation: &str, schema: &str) -> Result<String> {
    if !["2", "3", "4", "5", "6", "7", "8", "13"].contains(&schema) {
        return Err(Error::new("UNSUPPORTED_SCHEMA"));
    }
    let prefix = match operation {
        "EXPORT_JSON" => "JSON-PACKAGE",
        "EXPORT_CSV" => "CSV-PROJECTION",
        "BACKUP" => "SQLITE-BACKUP",
        _ => return Err(Error::new("NOT_SUPPORTED")),
    };
    Ok(format!("{prefix}/{schema}"))
}

struct Writer<'a> {
    sink: &'a mut dyn PackageSink,
    total: u64,
    length: u64,
    hash: Sha256,
    files: Vec<Value>,
    current: String,
}
impl Writer<'_> {
    fn start(&mut self, name: &str) -> Result<()> {
        self.sink.start(name)?;
        self.length = 0;
        self.hash = Sha256::new();
        self.current = name.into();
        Ok(())
    }
    fn write(&mut self, bytes: &[u8], cancel: &dyn Fn() -> bool) -> Result<()> {
        for chunk in bytes.chunks(65536) {
            if cancel() {
                return Err(Error::new("CANCELLED"));
            }
            self.total = self
                .total
                .checked_add(chunk.len() as u64)
                .ok_or_else(|| Error::new("OVERFLOW"))?;
            if self.total > MAX_PACKAGE {
                return Err(Error::new("EXPORT_LIMIT"));
            }
            self.sink.write(chunk)?;
            self.length += chunk.len() as u64;
            self.hash.update(chunk);
        }
        Ok(())
    }
    fn finish(&mut self) -> Result<()> {
        self.sink.finish()?;
        self.files.push(json!({"path":self.current,"bytes":self.length.to_string(),"sha256":format!("{:x}",self.hash.clone().finalize())}));
        Ok(())
    }
}
pub fn package(
    reader: &mut dyn PackageRead,
    sink: &mut dyn PackageSink,
    package_id: &str,
    format: &str,
    related_json: Option<&str>,
    cancel: &dyn Fn() -> bool,
) -> Result<Value> {
    let metadata = reader.metadata()?;
    let version = match (metadata["schema"].as_str(), metadata["contract"].as_str()) {
        (Some("2"), Some("0.3.0")) => "2",
        (Some("3"), Some("0.4.0")) => "3",
        (Some("4"), Some("0.5.0")) => "4",
        (Some("5"), Some("0.6.0")) => "5",
        (Some("6"), Some("0.7.0")) => "6",
        (Some("7"), Some("0.8.0")) => "7",
        (Some("8"), Some("0.9.0")) => "8",
        (Some("13"), Some("0.9.0")) => "13",
        _ => return Err(Error::new("UNSUPPORTED_SCHEMA")),
    };
    let mut w = Writer {
        sink,
        total: 0,
        length: 0,
        hash: Sha256::new(),
        files: Vec::new(),
        current: String::new(),
    };
    let mut complete = true;
    if format == "EXPORT_JSON" {
        let mut offset = 0;
        loop {
            let ids = reader.page("source_ids", offset)?;
            if ids.is_empty() {
                break;
            }
            offset += ids.len() as u64;
            for entry in ids {
                let id = entry["source_id"]
                    .as_str()
                    .ok_or_else(|| Error::new("STORAGE_CORRUPT"))?;
                let (_, bytes) = reader.source(id)?;
                if let Some(b) = bytes {
                    w.start(&format!("originals/{id}.bin"))?;
                    w.write(&b, cancel)?;
                    w.finish()?;
                } else {
                    complete = false;
                }
            }
        }
        w.start("data.json")?;
        w.write(b"{", cancel)?;
        let mut tables = vec![
            "access_events",
            "confirmations",
            "definitions",
            "explanations",
            "jobs",
            "observations",
            "receipts",
            "runs",
            "sources",
        ];
        if version == "3" || ["4", "5", "6", "7", "8", "13"].contains(&version) {
            tables.extend([
                "batch_intents",
                "batch_receipts",
                "grant_controls",
                "grant_history",
                "ingest_events",
            ]);
            tables.sort();
        }
        if ["4", "5", "6", "7", "8", "13"].contains(&version) {
            tables.extend([
                "provider_permissions",
                "provider_pages",
                "provider_versions",
                "provider_receipts",
            ]);
            tables.sort();
        }
        if matches!(version, "7" | "8" | "13") {
            tables.extend(["connect_apps", "connect_policies", "connect_connections"]);
            tables.sort();
        }
        if version=="13"{
            tables.extend(["clinical_active_resources","clinical_current_run","clinical_observation_version","clinical_receipt_observation",
                           "clinical_report_revision","clinical_resource_set","clinical_run","clinical_run_input"]);tables.sort();
        }
        for (index, table) in tables.iter().enumerate() {
            if index > 0 {
                w.write(b",", cancel)?
            }
            w.write(&canonical::bytes(&Value::String((*table).into()))?, cancel)?;
            w.write(b":[", cancel)?;
            let mut offset = 0;
            let mut first = true;
            if *table != "explanations" {
                loop {
                    let rows = reader.page(
                        if *table == "sources" {
                            "source_ids"
                        } else if *table == "runs" {
                            "run_headers"
                        } else {
                            table
                        },
                        offset,
                    )?;
                    if rows.is_empty() {
                        break;
                    }
                    offset += rows.len() as u64;
                    for row in rows {
                        if !first {
                            w.write(b",", cancel)?
                        }
                        first = false;
                        if *table == "runs" {
                            write_run(&mut w, reader, &row, cancel)?;
                            continue;
                        }
                        let value = if *table == "sources" {
                            reader
                                .source(
                                    row["source_id"]
                                        .as_str()
                                        .ok_or_else(|| Error::new("STORAGE_CORRUPT"))?,
                                )?
                                .0
                        } else {
                            row
                        };
                        w.write(&canonical::bytes(&value)?, cancel)?;
                    }
                }
            }
            w.write(b"]", cancel)?;
        }
        w.write(b",\"space\":", cancel)?;
        w.write(&canonical::bytes(&metadata)?, cancel)?;
        w.write(b"}", cancel)?;
        w.finish()?;
    } else if format == "EXPORT_CSV" {
        w.start("observations.csv")?;
        let mut csv = csv::WriterBuilder::new().from_writer(Vec::new());
        csv.write_record([
            "space_id",
            "observation_id",
            "revision",
            "status",
            "source_id",
            "record_ordinal",
            "source_kind",
            "locator",
            "metric_id",
            "value_state",
            "raw_value",
            "canonical_value",
            "unit",
            "time_kind",
            "observed_at",
            "observed_date",
            "utc_offset",
            "nature",
            "trust_tier",
            "recorded_at",
        ])
        .map_err(|_| Error::new("EXPORT_IO"))?;
        w.write(
            &csv.into_inner().map_err(|_| Error::new("EXPORT_IO"))?,
            cancel,
        )?;
        let mut offset = 0;
        loop {
            let rows = reader.page("observations", offset)?;
            if rows.is_empty() {
                break;
            }
            offset += rows.len() as u64;
            let mut csv = csv::WriterBuilder::new().from_writer(Vec::new());
            for obs in rows {
                let row = &obs["row"];
                let s = |v: &Value| v.as_str().unwrap_or("").to_owned();
                csv.write_record([
                    s(&metadata["space_id"]),
                    s(&obs["observation_id"]),
                    s(&obs["revision"]),
                    s(&obs["status"]),
                    s(&obs["source_id"]),
                    s(&row["ordinal"]),
                    s(&reader
                        .source(
                            obs["source_id"]
                                .as_str()
                                .ok_or_else(|| Error::new("STORAGE_CORRUPT"))?,
                        )?
                        .0["source_kind"]),
                    String::from_utf8(canonical::bytes(&row["location"])?)
                        .map_err(|_| Error::new("ENCODING"))?,
                    s(&row["metric_id"]),
                    s(&row["value_state"]),
                    s(&row["value"]),
                    s(&row["canonical_value"]),
                    s(&row["unit"]),
                    s(&row["time_kind"]),
                    s(&row["observed_at"]),
                    s(&row["observed_date"]),
                    s(&row["utc_offset"]),
                    s(&row["nature"]),
                    s(&row["trust_tier"]),
                    s(&obs["recorded_at"]),
                ])
                .map_err(|_| Error::new("EXPORT_IO"))?;
            }
            w.write(
                &csv.into_inner().map_err(|_| Error::new("EXPORT_IO"))?,
                cancel,
            )?;
        }
        w.finish()?;
        if version=="13"{
            fn s(v:&Value)->&str{v.as_str().unwrap_or("")}
            w.start("clinical-observations.csv")?;
            let mut offset=0;
            let mut csv=csv::Writer::from_writer(Vec::new());
            csv.write_record(["observation_id","revision","status","confirmation","source","row","metric","unit","clinical_time","typed_value"]).map_err(|_|Error::new("EXPORT_IO"))?;
            loop{
                let items=reader.page("clinical_observation_version",offset)?;
                if items.is_empty(){break;}
                offset+=items.len() as u64;
                for r in items{
                    let b=&r["body"];
                    let value=String::from_utf8(canonical::bytes(&b["typed"]["value"])?).map_err(|_|Error::new("ENCODING"))?;
                    csv.write_record([s(&r["observation_id"]),s(&r["revision"]),s(&r["status"]),s(&r["confirmation_id"]),s(&r["original_id"]),s(&r["item_key"]),
                       s(&r["metric_id"]),s(&b["unit"]),s(&b["clinical_time"]["value"]),&value]).map_err(|_|Error::new("EXPORT_IO"))?;
                }
                w.write(&csv.into_inner().map_err(|_|Error::new("EXPORT_IO"))?,cancel)?;
                csv=csv::Writer::from_writer(Vec::new());
            }
            w.write(&csv.into_inner().map_err(|_|Error::new("EXPORT_IO"))?,cancel)?;w.finish()?;
        }
    } else {
        return Err(Error::new("NOT_SUPPORTED"));
    }
    w.files
        .sort_by(|a, b| a["path"].as_str().cmp(&b["path"].as_str()));
    let mut manifest = json!({"format":format_label(format,version)?,"contract":metadata["contract"],"schema":metadata["schema"],"canonical":"PTDS-C14N/1","numeric":"NUM-DEC18-S6/1","time":"TIME-FIXED-OFFSET/1","package_id":package_id,"space_id":metadata["space_id"],"principal_id":metadata["principal_id"],"data_revision":metadata["data_revision"],"history_revision":metadata["history_revision"],"branch_id":metadata["branch_id"],"policy_epoch":metadata["policy_epoch"],"snapshot_protocol":metadata["snapshot_protocol"],"snapshot_operation_state":"PENDING","entity_sets_digest":canonical::digest("input/1",&metadata["entity_sets"] )?,"audit_cutoff":metadata["audit_cutoff"],"scope":"COMPLETE_SPACE","integrity":if format=="EXPORT_CSV"{"LIMITED_PROJECTION_NOT_BACKUP"}else if complete{"COMPLETE_WITH_ORIGINALS"}else{"COMPLETE_METADATA_ORIGINALS_UNAVAILABLE"},"complete_json_manifest_digest":related_json,"spreadsheet_safe":false,"encoding":"UTF-8","omitted":if format=="EXPORT_CSV"{json!(["originals","definitions","runs","confirmations","receipts","audit","relationships"])}else{json!([])},"files":w.files});
    if matches!(version, "5" | "6" | "7" | "8") {
        manifest["admission"] = metadata["admission"].clone();
        manifest["admission_digest"] = metadata["admission_digest"].clone();
    }
    w.start("manifest.json")?;
    w.write(&canonical::bytes(&manifest)?, cancel)?;
    w.finish()?;
    Ok(manifest)
}

fn write_run(
    w: &mut Writer<'_>,
    reader: &mut dyn PackageRead,
    header: &Value,
    cancel: &dyn Fn() -> bool,
) -> Result<()> {
    w.write(b"{", cancel)?;
    for (index, key) in [
        "data_revision",
        "definitions_digest",
        "explicit_ref",
        "input_digest",
        "job_id",
    ]
    .iter()
    .enumerate()
    {
        if index > 0 {
            w.write(b",", cancel)?
        }
        w.write(&canonical::bytes(&Value::String((*key).into()))?, cancel)?;
        w.write(b":", cancel)?;
        w.write(&canonical::bytes(&header[*key])?, cancel)?;
    }
    w.write(b",\"results\":[", cancel)?;
    let id = header["job_id"]
        .as_str()
        .ok_or_else(|| Error::new("STORAGE_CORRUPT"))?;
    let mut offset = 0;
    let mut first = true;
    loop {
        let rows = reader.page(&format!("run_results:{id}"), offset)?;
        if rows.is_empty() {
            break;
        }
        offset += rows.len() as u64;
        for row in rows {
            if !first {
                w.write(b",", cancel)?
            }
            first = false;
            w.write(&canonical::bytes(&row)?, cancel)?;
        }
    }
    w.write(b"],\"status\":", cancel)?;
    w.write(&canonical::bytes(&header["status"])?, cancel)?;
    w.write(b"}", cancel)
}
