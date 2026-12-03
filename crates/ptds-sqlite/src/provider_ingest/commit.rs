//! Publish the verified provider window and its receipt in one transaction.
use super::*;

impl Store {
    /// Parsing/mapping/ID allocation happen before acquiring the write transaction.
    pub fn provider_commit(
        &mut self,
        s: &Session,
        window: &CompleteWindow,
        ids: &dyn Ids,
        clock: &dyn Clock,
        cancel: &dyn Fn() -> bool,
    ) -> Result<Value> {
        window.revalidate()?;
        let companion=crate::local_whoop::companion_connection(&self.conn,&window.plan().connection_id,&window.plan().connection_generation)?;
        let health7=self.health7_access.as_ref().filter(|_|!companion).map(|a|a.0.clone());
        if !companion && crate::retirement::profile(&self.conn)?.is_connection_only() {
            let a=health7.as_ref().ok_or_else(||Error::new("HEALTH7_REQUIRED"))?;
            self.require_health7_access(s,a,clock)?;a.page(window.plan(),clock)?;window.validate_health7()?;
        }
        let plan = window.plan();
        if self.connect_provider(s, &plan.connection_id, &plan.connection_generation, clock)?
            != window.provider()
        {
            return Err(Error::new("PROVIDER_BINDING"));
        }
        let digest = plan.digest()?;
        self.context(s)?;
        let (kind, state, payload) = job(&self.conn, &plan.request_id)?
            .ok_or_else(|| Error::new("PROVIDER_NOT_ADMITTED"))?;
        if kind != "PROVIDER_SYNC" || payload["command_digest"] != digest {
            return Err(Error::new("REQUEST_CONFLICT"));
        }
        if state != "PENDING" {
            if state == "COMMITTED" {
                let r = body(
                    &self.conn,
                    "SELECT body FROM provider_receipt WHERE request_id=?1",
                    &plan.request_id,
                )?
                .ok_or_else(|| Error::new("PROVIDER_HISTORY"))?;
                let expected=if r["storage_format"]==metrics::FORMAT {
                    let selected=metrics::select(&self.conn,window)?;
                    let deferred = if selected.deferred.is_empty(){Value::Null}else{json!(selected.deferred)};
                    if r["deferred_observations"]!=deferred {return Err(Error::new("REQUEST_CONFLICT"));}
                    selected.digest()?
                }else{window.digest().into()};
                if r["window_digest"] != expected {
                    return Err(Error::new("REQUEST_CONFLICT"));
                }
            }
            return self.request_status(s, &plan.request_id, &clock.utc());
        }
        let standing = payload.get("standing_request").is_some();
        let whoop_projection = window.provider()=="WHOOP" && window.pages().first().is_some_and(|p|p.collection==provider_api::Collection::Cycle);
        let whoop_profile=companion || crate::retirement::profile(&self.conn)?.whoop_standing();
        if whoop_projection != whoop_profile || whoop_profile && !standing {return Err(Error::new("STANDING_BINDING"));}
        let minimal=standing && health7.is_some();
        let bytes = if minimal {0} else {window.pages().iter().map(|p| p.raw.len()).sum()};
        
        let result = (|| {
            if cancel() {
                return Err(Error::new("CANCELLED"));
            }
            if standing {
                self.standing_current(s,plan,clock)?;
            } else {
                self.provider_permission(s, plan, clock, window.count(), bytes)?;
            }
            
            let mut prepared = Vec::new();
            for page in window.pages().iter().filter(|_|!minimal) {
                let source = ids.next()?;
                opaque(&source)?;
                let mut rows = Vec::new();
                for (i, record) in page.records.iter().enumerate() {
                    let locator = ids.next()?;
                    opaque(&locator)?;
                    let row = provider_api::observation(plan, page, record, i + 1, locator)?;
                    let prev:Option<(String,i64,String,Option<String>)>=self.conn.query_row("SELECT observation_id,revision,content_version,json_extract(body,'$.record.provider_timestamp') FROM provider_version WHERE connection_id=?1 AND collection=?2 AND vendor_id=?3 ORDER BY revision DESC LIMIT 1",params![plan.connection_id,page.collection.label(),record.vendor_id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).optional().map_err(db)?;
                    let (id, rev, new) = match prev {
                        Some((id, rev, h, updated_at)) => {
                            let next = if h == record.content_version {
                                rev
                            } else {
                                if page.provider=="WHOOP" {
                                    ptds_app::whoop::check_sleep_revision(updated_at.as_deref(),record.provider_timestamp.as_deref()).map_err(|e| {
                                        if page.collection != ptds_app::provider_api::Collection::Cycle { return e; }
                                        match e.code {
                                            "WHOOP_SLEEP_REVISION_STALE" => Error::new("WHOOP_CYCLE_REVISION_STALE"),
                                            "WHOOP_SLEEP_REVISION_CONFLICT" => Error::new("WHOOP_CYCLE_REVISION_CONFLICT"),
                                            _ => e,
                                        }
                                    })?;
                                }
                                self.conn.query_row("SELECT max(revision)+1 FROM observation WHERE observation_id=?1",[&id],|r|r.get::<_,i64>(0)).map_err(db)?
                            };
                            (id, next, h != record.content_version)
                        }
                        None => (ids.next()?, 1, true),
                    };
                    opaque(&id)?;
                    rows.push((row, id, rev, new));
                }
                prepared.push((source, rows));
            }
            // Single owner prevents concurrent connection mutation. Recheck deadline/cancel at commit.
            let deadline = if standing {None} else {Some(self.provider_live.as_ref().ok_or_else(||Error::new("PROVIDER_PERMISSION_INACTIVE"))?.deadline)};
            let companion_authority=if companion {
                Some(self.runtime_admission.as_ref().ok_or_else(||Error::new("RUNTIME_ADMISSION_REQUIRED"))?.0.clone())
            } else {None};
            let ctx = plan.context.clone();
            let utc = clock.utc();
            self.transact(|tx|{
                check_context(tx,s,&ctx.space,&ctx.principal)?;business(tx)?;
                if let Some(a)=&health7 {a.current(clock)?;}
                if deadline.is_some_and(|limit|clock.millis()>=limit)||cancel(){return Err(Error::new("CANCELLED"));}
                if standing {
                    standing::check_at(tx,plan,i64::MAX-1,&utc)?;
                } else {
                let current=body(tx,"SELECT body FROM provider_permission WHERE permission_id=?1 ORDER BY revision DESC LIMIT 1",&plan.permission_id)?.ok_or_else(||Error::new("PROVIDER_PERMISSION_INACTIVE"))?;
                if current["state"]!="ACTIVE"||current["revision"]!=plan.permission_revision{return Err(Error::new("PROVIDER_PERMISSION_INACTIVE"));}
                }
                let (k,st,pl)=job(tx,&plan.request_id)?.ok_or_else(||Error::new("PROVIDER_NOT_ADMITTED"))?;
                if k!="PROVIDER_SYNC"||st!="PENDING"||pl["command_digest"]!=digest{return Err(Error::new("REQUEST_CONFLICT"));}
                let version=revision(tx)?+1;
                let selection=if minimal {metrics::select(tx,window)?}else{Default::default()};
                let metrics=&selection.fresh;
                let input_digest=if minimal{selection.digest()?}else{window.digest().into()};
                let accepted_count=if minimal{selection.accepted.len() as u64}else{window.count() as u64};
                let new_count=metrics.len()+prepared.iter().flat_map(|(_,rows)|rows).filter(|x|x.3).count();
                tx.execute("UPDATE space SET data_revision=?1,raw_bytes=raw_bytes+?2,version_count=version_count+?3,history_dirty=1",params![version,bytes as i64,new_count as i64]).map_err(db)?;
                let seq=audit(tx,&ctx,"PROVIDER_COMMIT",&plan.request_id,"BUSINESS","LOCAL_CONTROL",&utc)?;
                let mut facts=Vec::new();
                for (page,(source,rows)) in window.pages().iter().zip(&prepared){
                    if cancel(){return Err(Error::new("CANCELLED"));}
                    let locations=json!({"coordinates":rows.iter().map(|x|&x.0.location).collect::<Vec<_>>(),"ids":rows.iter().map(|x|&x.0.locator_id).collect::<Vec<_>>()});
                    tx.execute("INSERT INTO source VALUES(?1,'PROVIDER_API',?2,?3,?4,'AVAILABLE',?5,0,NULL,?6)",params![source,page.sha256,page.raw.len() as i64,page.raw,text(&locations)?,utc]).map_err(db)?;
                    let mut refs=Vec::new();
                    for (record,(row,id,rev,new)) in page.records.iter().zip(rows){
                        let reference=json!({"observation_id":id,"revision":rev.to_string()});refs.push(reference.clone());
                        if *new{
                            tx.execute("INSERT INTO observation(observation_id,revision,source_id,record_ordinal,status,previous_revision,recorded_at,row_json) VALUES(?1,?2,?3,?4,'ACTIVE',?5,?6,?7)",params![id,rev,source,row.ordinal.parse::<i64>().map_err(|_|Error::new("INVALID_INPUT"))?,if *rev==1{None}else{Some(*rev-1)},utc,text(&canonical::value(row)?)?]).map_err(db)?;
                            let b=json!({"connection_id":plan.connection_id,"collection":page.collection,"vendor_id":record.vendor_id,"content_version":record.content_version,"observation_id":id,"revision":rev.to_string(),"source_id":source,"ordinal":row.ordinal,"request_id":plan.request_id,"record":record});
                            tx.execute("INSERT INTO provider_version VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",params![plan.connection_id,page.collection.label(),record.vendor_id,id,rev,record.content_version,plan.request_id,text(&b)?]).map_err(db)?;facts.push(reference);
                        }
                    }
                    let b=json!({"provider":page.provider,"source_id":source,"request_id":plan.request_id,"collection":page.collection,"page_index":page.page_index,"requested_cursor":page.requested_cursor,"next_cursor":page.next_cursor,"sha256":page.sha256,"records":page.records,"observations":refs});
                    tx.execute("INSERT INTO provider_page VALUES(?1,?2,?3)",params![source,plan.request_id,text(&b)?]).map_err(db)?;
                }
                let mut sources:Vec<String>=prepared.iter().map(|x|x.0.clone()).collect();
                if minimal {
                    if metrics.is_empty(){return Err(Error::new("NO_NEW_METRICS"));}
                    (sources,facts)=metrics::commit(tx,plan,metrics,ids,&utc,cancel)?;
                }
                let mut receipt=json!({"request_id":plan.request_id,"kind":"PROVIDER_SYNC","state":"COMMITTED","space":ctx.space,"principal":ctx.principal,"branch_id":ctx.branch,"command_digest":digest,"window_digest":input_digest,"plan":plan,"sources":sources,"observations":facts,"record_count":accepted_count.to_string(),"committed_monotonic_ms":clock.millis().to_string(),"data_revision":version.to_string(),"history_revision":(history_revision(tx)?+1).to_string(),"audit_seq":seq.to_string()});
                if minimal {receipt["storage_format"]=json!(metrics::FORMAT);receipt["source"]=json!("Oura API");receipt["input_observations"]=json!(selection.refs(tx,&plan.connection_id)?); if !selection.deferred.is_empty(){receipt["deferred_observations"]=json!(selection.deferred);}}
                if let Some(a)=&health7 {receipt["health7_binding"]=canonical::value(&a.binding)?;}
                tx.execute("INSERT INTO provider_receipt VALUES(?1,?2)",params![plan.request_id,text(&receipt)?]).map_err(db)?;
                tx.execute("UPDATE job SET state='COMMITTED',payload=json_set(payload,'$.terminal_audit_seq',cast(?2 AS TEXT)) WHERE job_id=?1",params![plan.request_id,seq]).map_err(db)?;
                tx.execute("DELETE FROM current_projection",[]).map_err(db)?;
                if cancel()||deadline.is_some_and(|limit|clock.millis()>=limit){return Err(Error::new("CANCELLED"));}
                if let Some(a)=&health7 {a.current(clock)?;}
                if let Some(base)=&companion_authority {crate::local_whoop::verified_now(tx,base,clock)?;}
                crate::day_receipts::provider_result(tx,window,"SAVED",clock.oura_zone().ok().as_deref(),&utc)?;
                Ok(receipt)
            })
        })();
        match result {
            Ok(_) => {
                if !standing && let Some(l) = self.provider_live.as_mut() {
                    l.records += window.count() as u64;
                    l.bytes += bytes as u64;
                }
                if health7.is_some() {
                    self.health7_access.take();
                    self.current_check = None;
                    // Publication is durable. A failed audited delivery cannot be interpreted
                    // as a failed SAVE or cause the host to initiate another request.
                    return self.request_status(s, &plan.request_id, &clock.utc())
                        .map_err(|_| Error::new("REQUEST_STATUS_UNKNOWN"));
                }
                self.request_status(s, &plan.request_id, &clock.utc())
            }
            Err(e) => {
                if !self.poisoned {
                    self.provider_end(
                        s,
                        &plan.request_id,
                        if e.code == "CANCELLED" {
                            "CANCELLED"
                        } else {
                            "FAILED"
                        },
                        clock,
                    )?;
                }
                Err(e)
            }
        }
    }
}
