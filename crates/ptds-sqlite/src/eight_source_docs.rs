//! Source documents and their stable, consent-bound identities share the observation transaction.
use super::*;
use ptds_app::eight_sleep::owned_fields::SourceRecord;
use std::collections::BTreeMap;

pub(super) const FORMAT:&str="EIGHT_PERSONAL_OWN_FIELDS_2";

fn group_digest(records:&[SourceRecord])->Result<String> {
    let mut hashes=records.iter().map(SourceRecord::comparison_digest).collect::<Result<Vec<_>>>()?;
    hashes.sort_unstable();
    canonical::digest("input/1",&json!(hashes))
}

fn allowed(doc:&SourceRecord,grant:&Grant,range:&Interval,kind:&str)->bool {
    if let Some(person)=&grant.personal{return doc.permitted(person,range,kind)}
    kind=="official" && matches!(doc.kind.as_str(),"mcp_sleep"|"mcp_window"|"mcp_status"|"mcp_settings")
        && doc.subject==grant.connection && doc.side==grant.side && doc.day>=range.start && doc.day<=range.end
}

pub(super) fn changed_documents(c:&Connection,ctx:&Context,grant:&Grant,range:&Interval,kind:&str,
    input:&[SourceRecord])->Result<BTreeMap<String,Vec<SourceRecord>>> {
    let mut groups=BTreeMap::<String,Vec<SourceRecord>>::new();
    if input.is_empty(){return Ok(groups)}
    for doc in input {
        if !allowed(doc,grant,range,kind) || doc.fields.is_empty(){return Err(invalid())}
        groups.entry(doc.key()?).or_default().push(doc.clone());
    }
    let mut known=c.prepare("SELECT x.value FROM confirmation f JOIN receipt r USING(request_id),
        json_each(f.body,'$.field_record_digests') x
        WHERE json_extract(f.body,'$.operation')=?1 AND json_extract(r.body,'$.principal')=?2
        AND json_extract(r.body,'$.space')=?3 AND json_extract(r.body,'$.branch_id')=?4
        AND x.key=?5 ORDER BY r.rowid DESC LIMIT 1").map_err(db)?;
    let mut changed=BTreeMap::new();
    for (key,docs) in groups {
        let prior:Option<String>=known.query_row(params![SAVE,ctx.principal,ctx.space,ctx.branch,key],|r|r.get(0)).optional().map_err(db)?;
        if prior.as_deref()!=Some(&group_digest(&docs)?) {changed.insert(key,docs);}
    }
    Ok(changed)
}

pub(super) fn encode(items:&[ObservationData],docs:&BTreeMap<String,Vec<SourceRecord>>,
                     proof:&mut Value)->Result<Option<Vec<u8>>> {
    let mapped=source_excerpt(items)?;
    if docs.is_empty(){return Ok(mapped)}
    let mut digests=serde_json::Map::new();
    for (key,group) in docs {digests.insert(key.clone(),json!(group_digest(group)?));}
    proof["field_record_digests"]=Value::Object(digests);
    let records=match mapped {
        Some(bytes)=>serde_json::from_slice::<Value>(&bytes).map_err(|_|invalid())?["records"].clone(),
        None=>json!([]),
    };
    let original=serde_json::to_vec(&json!({"format":FORMAT,"records":records,"documents":docs})).map_err(|_|invalid())?;
    if original.len()>16*1024*1024{return Err(Error::new("SOURCE_FIELD_LIMIT"))}
    proof["field_bytes_sha256"]=json!(canonical::sha256(&original));
    Ok(Some(original))
}

pub(super) fn verify(items:&[ObservationData],original:&[u8],proof:&Value,
    grant:&Grant,period:&Interval)->Result<bool>{
    if proof["field_bytes_sha256"]!=canonical::sha256(original){return Ok(false)}
    let value:Value=serde_json::from_slice(original).map_err(|_|corrupt())?;
    if value["format"]!=FORMAT{return Ok(false)}
    let docs:BTreeMap<String,Vec<SourceRecord>>=serde_json::from_value(value["documents"].clone()).map_err(|_|corrupt())?;
    if docs.is_empty(){return Ok(false)}
    for (key,group) in &docs {
        if group.is_empty(){return Ok(false)}
        for doc in group {
            let category=if grant.personal.is_some(){doc.kind.as_str()}else{"official"};
            if grant.personal.is_some()&&!matches!(category,"sleep"|"device"){return Ok(false)}
            if doc.key()?.as_str()!=key || !allowed(doc,grant,period,category) || doc.fields.is_empty(){return Ok(false)}
        }
    }
    let mut rebuilt=json!({});
    Ok(encode(items,&docs,&mut rebuilt)?.as_deref()==Some(original)
        && rebuilt["field_record_digests"]==proof["field_record_digests"])
}
