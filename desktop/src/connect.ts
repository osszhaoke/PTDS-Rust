import {renderAssets,recordDate,recordValue,recordTime} from './assets.js';
import {msg} from './i18n.js';
import {FileImports} from './imports.js';
import {SourceCards} from './sources.js';
import {renderConfirmation,ReviewDelivery} from './confirmations.js';
import {connectionProviderName,fileReceiptState,fileReceiptText,localEventTime,OperationReceipt,renderSavedReceipts} from './receipt_view.js';
import {localToday} from './manual_time.js';
import {sourceName} from './measurement_display.js';
import {english, text, renderTrend} from './trends.js';
import {Snapshot,DataPage,labels,errorMessage} from './contract.js';
type API={invoke<T>(command:string,args?:Record<string,unknown>):Promise<T>};
export class Connect {
 private polling=false; private lastReview=''; private pending:Snapshot['review']=null;
 private readonly delivery = new ReviewDelivery();
 private readonly sending = new Set<string>();
 private latest:Snapshot|null=null;
 private data:DataPage|null=null; private observations:Record<string,DataPage>|null=null;
 private dataKey=''; private observationKey=''; private pageDirty=true;
 private filters={metric:'',source:'',date:'',kind:'',observation:'',revision:'',request:''};
 private trendEnd=''; private requested=new Map<string,Record<string,unknown>|undefined>();
 private readErrors:Record<string,string|null>={};
 enterPage(name:string){this.pageDirty=true;if(name==='analysis'){this.requested.set('OBSERVATIONS',undefined);this.refreshTrend(this.trendEnd)}if(name==='data')this.requested.set('HISTORY',this.historyQuery());this.renderData();this.renderObservations();this.applyActionAvailability()}
 refreshTrend(end:string){this.trendEnd=end;this.requested.set('SEVEN_DAY_TREND',{end_day:end||localToday()})}
 selectedEnd(){return this.trendEnd}
 openAssets(type:'observation'|'request',id:string,revision=''){
  this.filters={metric:'',source:'',date:'',kind:'',observation:'',revision,request:'',[type]:id};
  document.querySelector<HTMLButtonElement>('nav button[data-page="data"]')?.click();
 }
 historyQuery(){const {metric,source,date,kind,observation,revision,request}=this.filters;return {metric,source,date,...(kind?{kind}:{}),...(observation?{observation,revision}:{}),...(request?{request}:{})}}
 dataFilters(){return {...this.filters}}
 readonly files=new FileImports((op,q)=>this.action(op,q),request=>this.openAssets('request',request));
 private readonly cards=new SourceCards(()=>this.latest,(a,q)=>this.action(a,q),a=>this.actionDisabled(a),(type,id,rev)=>this.openAssets(type,id,rev));
 private readonly receipts:OperationReceipt;
 constructor(private api:API,private status:HTMLElement,private review:HTMLElement,private results:HTMLElement,operation?:HTMLElement){this.receipts=new OperationReceipt(operation,(type,id)=>this.openAssets(type,id))}
 private sendAction(action:string,query?:Record<string,unknown>){return this.api.invoke<void>('connect_action',{action,...(query?{query}:{})})}
 private lookupFileReceipt=(request:string)=>this.sendAction('FILE_QUERY',{request});
 async action(action:string,query?:Record<string,unknown>){try{await this.sendAction(action,query)}catch(e){this.status.textContent=msg("ui.action.unavailable")+errorMessage(e)}}
 async poll(){if(this.polling)return;this.polling=true;try{
 const readEpoch=this.delivery.readEpoch;
 const v=await this.api.invoke<Snapshot>('connect_state');this.latest=v;const engineering=v.environment!=='PRODUCTION';const sidebar=document.querySelector('aside small');if(sidebar)sidebar.textContent=engineering?msg("ui.engineering.demo.synthetic.data"):msg("ui.production.authorized.sources.only");const mode=document.querySelector('#runtime-mode');if(mode)mode.textContent=v.environment==='PRODUCTION'?(v.state?.standing?.enabled?msg("ui.production.oura.sync.is.on"):msg("ui.production.confirmed.operations.only")):msg("ui.engineering.mode.synthetic.sources");const state=v.state?.state??msg("ui.getting.ready");const receipt=v.state?.result?.receipt as Record<string,unknown>|undefined;const observations=receipt?.observations;const label=state==='COMMITTED' && Array.isArray(observations) && observations.length===0?msg("ui.sync.complete.no.new.records.committed"):state==='PUBLISHED'&&v.state?.result?.kind==='PROVIDER_TOKEN'?msg("state.connection_published"):(labels[state]??(v.state?.state?msg('state.unknown'):state));const connectedOnly=v.state?.health_capability==="NOT_ENABLED" && v.state.connected && ["AUTHORIZED_NOT_SAVED","REOPENED_NO_SAVE_PERMISSION"].includes(state);this.status.textContent=(v.state?.credential_update?.status==='VERIFIED'?connectionProviderName(v.state.credential_update.provider)+msg("connect.app.credential.updated.and.verified"):connectedOnly?(v.state?.health7?.installed?.operation==='HEALTH7_INSTALL'?msg("connect.connected.check.the.separate.health.permission.and"):msg("connect.connected.health.checks.and.saves.are.off")):label)+(v.error?` · ${errorMessage(v.error)}`:'');
 const languageButton=document.querySelector<HTMLButtonElement>('#ui-language');
 if(languageButton){languageButton.disabled=!!v.review || !!v.busy;const hint=document.querySelector('#language-hint');if(hint)hint.textContent=languageButton.disabled?msg('shell.language.busy'):'';}
 this.files.update(v.file_imports===true,!!v.busy,v.state?.file_preview,v.state?.file_result);
 this.delivery.observe(v,readEpoch);
 const r=v.review && !this.delivery.remembers(v.review.challenge) ? v.review : null;this.pending=r;
 if(r && r.challenge!==this.lastReview)this.delivery.newChallenge(r.challenge);
 const deliveryText=this.delivery.text();
 if(deliveryText)this.status.textContent+=' · '+deliveryText;
 this.delivery.controls(v,this.lookupFileReceipt);
 if((r?.challenge??'')!==this.lastReview){
  this.lastReview=r?.challenge??'';
  renderConfirmation(this.review,r,engineering,(decision,value,original)=>this.respond(decision,value,original));
 }
 this.receipts.render(v);
 this.readErrors=v.state?.read_errors??{};
 const data=v.state?.data??null;const observation=v.state?.observations??null;
 const original=v.state?.file_original;
 const dataKey=JSON.stringify([data,this.readErrors.data,original?.id,original?.revision,original?.request]);const observationKey=JSON.stringify([observation,v.state?.report_groups,v.state?.report_receipt,this.readErrors.observations,v.state?.trend,this.readErrors.trend]);
 if(dataKey!==this.dataKey||this.pageDirty){this.data=data;this.dataKey=dataKey;this.renderData()}
 if(observationKey!==this.observationKey||this.pageDirty){this.observations=observation;this.observationKey=observationKey;this.renderObservations()}
 this.pageDirty=false;
 // Recompute permissions and page boundaries together after every render. New nodes
 // never become briefly actionable while waiting for the next status poll.
 this.applyActionAvailability();
 if(!v.busy&&!v.review&&this.requested.size){const [action,query]=this.requested.entries().next().value!;
 if((v.state?.allowed_actions??[]).includes(action)||(action==='FILE_QUERY'&&v.file_imports)){this.requested.delete(action);await this.action(action,query)}}
 }catch{this.status.textContent=[msg("ui.the.desktop.service.is.unavailable.check.the"),this.delivery.text()].filter(Boolean).join(' · ')}finally{this.polling=false}}
 setDataFilters(metric:string,source:string,date:string,kind=''){this.filters={metric,source,date,kind,observation:'',revision:'',request:''};this.requested.set('HISTORY',this.historyQuery())}
 private async respond(decision:string,value?:string,r:Snapshot['review']=this.pending){
  if(!r || this.sending.has(r.challenge) || this.delivery.remembers(r.challenge))return;
  this.sending.add(r.challenge);
  try{
   await this.api.invoke('connect_review',{response:{challenge:r.challenge,request:r.request,operation:r.operation,decision,...(value===undefined?{}:{value})}});
  }catch(e){
   this.delivery.failed(r,e);
   if(this.pending?.challenge===r.challenge){
    this.pending=null;this.lastReview='';
    renderConfirmation(this.review,null,false,()=>Promise.resolve());
   }
   this.status.textContent=this.delivery.text();
   this.delivery.controls(this.latest,this.lookupFileReceipt);
  }finally{this.sending.delete(r.challenge)}
 }
 private actionDisabled(action:string,boundary?:string):boolean {
  if(action==='CANCEL')return false;
  const v=this.latest;if(!v)return true;
  const state=v.state?.state??'';
  const allowed=action==='CONFIGURE'&&v.environment==='PRODUCTION'&&state!=='CONFIGURATION_INSTALLED_RESTART_REQUIRED'||(v.state?.allowed_actions??[]).includes(action);
  return !!v.busy||!!v.review||!allowed||boundary==='blocked';
 }
 private applyActionAvailability(){
  this.cards.renderProviders();this.cards.renderDevicePicker();this.cards.renderHealth7();
  document.querySelectorAll<HTMLButtonElement>('button[data-report-lookup]').forEach(button=>{button.disabled=!!this.pending || !this.latest?.file_imports});
  const exports=document.querySelector<HTMLElement>('#member-export');
  if(exports){exports.hidden=!this.latest?.state?.allowed_actions?.includes('OURA_EXPORT_PICK');const p=exports.querySelector('p#member-receipt');const r=this.latest?.state?.official_export;if(p)p.textContent=r?msg("connect.member.export")+r.request+' · '+r.state+(r.unchanged?msg("connect.this.file.was.saved.previously"):''):'';}

  const panel=document.querySelector<HTMLElement>('#standing-panel');const standing=this.latest?.state?.standing;
  if(panel){panel.hidden=!standing;if(standing){const single=document.querySelector<HTMLElement>('#single-provider');if(single)single.hidden=true;
   renderSavedReceipts(panel,this.latest,(name,q)=>this.action(name,q));
   const p=panel.querySelector<HTMLElement>('#standing-status');const receipt=this.latest?.state?.standing_receipt;
   const result=receipt?.request_id===standing.save_request?receipt?.state:undefined;
   if(p){
    const fields=[standing.enabled?msg("ui.sync.is.on"):msg("ui.sync.is.stopped")];
    if(standing.save_request)fields.push('Oura API',msg("ui.save.request")+standing.save_request,
     msg("ui.saved.local.time.3")+localEventTime(standing.committed_at));
    else fields.push(msg("ui.no.save.receipt.yet"));
    if(result)fields.push(result);
    if(standing.last_poll){
     fields.push(msg("ui.last.sync.ended.local.time")+localEventTime(standing.last_poll_at));
     if(standing.last_poll==='UNCHANGED')fields.push(msg("ui.no.changes.2"));
     else if(standing.last_poll!=='COMMITTED'){
      fields.push(msg("ui.sync.did.not.complete"),errorMessage(standing.last_poll));
      if(Number.isSafeInteger(standing.last_poll_page)&&(standing.last_poll_page??0)>0)
       fields.push(msg('sync.page',{page:Number(standing.last_poll_page)}));
     }
    }
    p.textContent=fields.join(' · ');
   }
   panel.querySelectorAll<HTMLButtonElement>('button').forEach(b=>{b.dataset.boundary=(b.dataset.action==='STANDING_START'&&standing.enabled||b.dataset.action==='STANDING_STOP'&&!standing.enabled)?'blocked':'open';});
  }}
  document.querySelectorAll<HTMLButtonElement>('[data-action]').forEach(b=>{b.disabled=this.actionDisabled(b.dataset.action??'',b.dataset.boundary)});
 }
 private renderExamCards(host:HTMLElement){
  const groups=this.latest?.state?.report_groups;
  if(!groups)return;
  const card=document.createElement('section');card.className='card';
  const title=document.createElement('h3');title.textContent=msg("ui.recent.examinations");card.append(title);
  if(groups.length===0)card.append(msg("ui.no.examination.results.yet"));
  if(groups.length>1){const note=document.createElement('p');note.textContent=msg("ui.different.metrics.units.methods.or.time.zones");card.append(note)}
  for(const group of groups){
   const latest=group.records[0];if(!latest)continue;
   const header=document.createElement('h4');header.textContent=latest.method+' · '+latest.unit;card.append(header);
   for(const r of group.records){
    const btn=document.createElement('button');btn.textContent=r.day+' '+r.offset+' · '+r.value+' '+r.unit;
    btn.title=msg("ui.open.this.examination.record");
    btn.onclick=()=>this.openAssets('observation',r.id,r.revision);card.append(btn);
    const ref=document.createElement('p');ref.textContent=msg("ui.original.save.request")+r.original_request;card.append(ref);
    if(this.latest?.file_imports){
     const lookup=document.createElement('button');
     lookup.textContent=msg("ui.look.up.original.save");
     lookup.dataset.reportLookup='';
     lookup.onclick=()=>this.requested.set('FILE_QUERY',{request:r.original_request});
     card.append(lookup);
     const found=this.latest.state.report_receipt;
     if(found?.request===r.original_request){
      const outcome=document.createElement('p');
      outcome.textContent=found.state==='COMMITTED'?msg("ui.original.save.receipt")+found.request+' · '+found.state:fileReceiptText(found.request,fileReceiptState(found.state));card.append(outcome);
     }
    }
   }
   const change=document.createElement('p');const delta=group.change;
   const signed=delta===null?'':delta.startsWith('-')?'−'+delta.slice(1):delta==='0'?'0':'+'+delta;
   change.textContent=delta===null?(group.records.length===1?msg("ui.one.examination.is.available"):msg("ui.both.examinations.have.the.same.date.check")):msg("ui.change.since.prior.examination")+signed+' '+latest.unit;
   card.append(change);
  }
  host.append(card);
 }
 private renderObservations(){
  const trendHost=document.querySelector<HTMLElement>('#trend-result');
  if(trendHost)renderTrend(trendHost,this.latest?.state?.trend??null,(id,revision)=>this.openAssets('observation',id,revision));
  const host=document.querySelector<HTMLElement>('#analysis-cards');if(!host)return;
  host.replaceChildren();
  this.renderExamCards(host);
  for(const [metric,label,dictionary] of [['ACTIVITY.STEPS',msg("connect.daily.steps"),'activity-steps v1'],['SLEEP.PERIOD_DURATION',msg("connect.sleep.duration.per.episode"),'sleep-period-seconds v1']] as const){
   const card=document.createElement('div');card.className='card';const title=document.createElement('h3');title.textContent=metric==='ACTIVITY.STEPS'?text(label,'Daily steps'):text(label,'Sleep duration per episode');card.append(title);
   const basis=document.createElement('p');basis.textContent=dictionary+msg("ui.current.saved.values.by.source");card.append(basis);
   const page=this.observations?.[metric];
   if(!page){const p=document.createElement('p');p.textContent=this.readErrors.observations?msg("ui.could.not.read.observations.read.the.saved"):msg("ui.waiting.for.saved.inputs");card.append(p)}
   else {
    const info=document.createElement('p');info.textContent=msg(Number(page.total??page.rows.length)===1?'analysis.active.one':'analysis.active.count',{count: page.total??page.rows.length, offset:page.offset??'0', revision:page.data_revision??msg("connect.unknown")});card.append(info);
    if(!page.rows.length){const p=document.createElement('p');p.textContent=msg("ui.no.active.records.for.this.metric");card.append(p)}
    for(const record of page.rows){
     // DTO contract is authoritative; a malformed/non-effective row must not become an observation.
     if(record.is_effective!==true||record.status!=='ACTIVE')continue;
     const row=record.row as Record<string,unknown>;const p=document.createElement('p');
     p.textContent=[recordValue(row),recordDate(row),recordTime(row),sourceName(String(record.display_source_kind??record.source_kind)),String(record.source_id??msg("ui.source.unavailable")),String(row.nature??msg("ui.nature.unavailable")),String(row.trust_tier??msg("ui.trust.level.unavailable")),String(row.trust_basis||msg("ui.see.the.record.for.its.provenance")),msg("ui.revision")+String(record.revision)].join(' · ');card.append(p)
    }
    for(const [action,label,disabled] of [['OBSERVATIONS_PREVIOUS',msg("ui.previous.page"),Number(page.offset??0)===0],['OBSERVATIONS_NEXT',msg("ui.next.page"),page.end===true]] as const){const button=document.createElement('button');button.textContent=label;button.dataset.boundary=disabled?'blocked':'open';button.dataset.action=action;button.disabled=this.actionDisabled(action,button.dataset.boundary);button.onclick=()=>this.action(action,{metric});card.append(button)}
   }
   host.append(card)
  }
 }
 private renderData(){
  renderAssets(this.results,this.data,this.readErrors.data,this.latest,(name,boundary)=>this.actionDisabled(name,boundary),(name,args)=>void this.action(name,args));
 }
}
