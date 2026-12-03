import {sleepValue} from './measurement_display.js';
import {msg, english, text} from './i18n.js';
import type {Snapshot} from './contract.js';
import {callbackErrors} from './contract.js';

export type FileReceiptState =
 'ABSENT_CONFIRMED' | 'COMMITTED' | 'FAILED' | 'CANCELLED' | 'ERASED' | 'PENDING' | 'UNKNOWN';

export function fileReceiptState(value: string): FileReceiptState {
 switch (value) {
  case 'ABSENT_CONFIRMED': case 'COMMITTED': case 'FAILED': case 'CANCELLED':
  case 'ERASED': case 'PENDING': return value;
  default: return 'UNKNOWN';
 }
}

export function fileReceiptSettled(state?: FileReceiptState) {
 return state !== undefined && state !== 'PENDING' && state !== 'UNKNOWN';
}

export function fileReceiptText(request: string, state: FileReceiptState) {
 switch (state) {
  case 'ABSENT_CONFIRMED': return msg('review.reply.absent', {request});
  case 'PENDING': return msg('review.reply.pending', {request});
  case 'UNKNOWN': return msg('review.reply.unresolved', {request});
  default: return msg('review.reply.found', {request, state});
 }
}

function eventFormatter(useEnglish:boolean){
 return new Intl.DateTimeFormat(useEnglish?'en-US':'zh-CN',{
  year:'numeric',month:useEnglish?'short':'2-digit',day:'2-digit',hour:'2-digit',minute:'2-digit',
  hourCycle:'h23',timeZoneName:'shortOffset'
 });
}
const eventFormats={en:eventFormatter(true),zh:eventFormatter(false)};
export function localEventTime(value:unknown):string {
 if(typeof value!=='string' || !/^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d(?:\.\d+)?(?:Z|[+-]\d\d:\d\d)$/.test(value))return msg("ui.time.unavailable");
 const event=new Date(value);
 return Number.isFinite(event.getTime())?eventFormats[english?'en':'zh'].format(event):msg("ui.time.unavailable");
}

/** Format a connection label without changing its provider identifier. */
export function connectionProviderName(id:unknown):string {
 if(id==='OURA')return 'Oura';
 return typeof id==='string'?id:msg('ui.current.source');
}

export function ouraProfileLabel(format:unknown):string|null {
 if(format==='PTDS-CONNECT-RELEASE/4-OURA-API-V2-1')return 'Oura API v2';
 if(format==='PTDS-CONNECT-RELEASE/4-OURA-MOI-1')return 'Oura MOI';
 return null;
}

function oauthDiagnosticText(request:Record<string,unknown>|null|undefined):string|null {
 if(request?.provider!=='OURA')return null;
 const profile=ouraProfileLabel(request.oauth_profile);
 if(!profile)return null;
 const value=request.oauth_diagnostic;
 if(!value || typeof value!=='object')return null;
 const d=value as Record<string,unknown>;
 const label=(raw:unknown,names:Record<string,string>)=>typeof raw==='string'&&Object.hasOwn(names,raw)?names[raw]:msg("connect.unverified");
 const scopes={Unobserved:msg("connect.unverified"),Missing:msg("connect.not.returned"),ExtapiDaily:msg("connect.extapi.daily.match"),LegacyDaily:msg("connect.daily.mismatch"),Multiple:msg("connect.multiple.scopes.mismatch"),Other:msg("connect.other.mismatch")};
 const stage=label(d.stage,{Intent:msg("connect.request.recorded"),Callback:msg("connect.authorization.callback"),TokenRequest:msg("connect.token.request"),TokenResponse:msg("connect.token.response")});
 const moi=profile==='Oura MOI';
 const issuer=label(d.issuer,{Missing:msg("connect.missing"),OuraApi:moi?msg("connect.oura.api.mismatch"):msg("connect.oura.api.match"),OuraMoi:moi?msg("connect.oura.moi.match"):msg("connect.oura.moi.mismatch"),Other:msg("connect.other.mismatch")});
 const started=d.token_request_started===true?msg("connect.started"):d.token_request_started===false?msg("connect.not.started"):msg("connect.unknown");
 return msg("oauth.diagnostic", {profile: profile, stage: stage, issuer: issuer, callbackScope: label(d.callback_scope,scopes), exchange: started, tokenScope: label(d.token_scope,scopes)});
}

export function renderSavedReceipts(panel:HTMLElement, latest:Snapshot|null, dispatch:(name:string, query:Record<string,unknown>)=>Promise<void>){
  const container=panel.querySelector<HTMLElement>('#standing-history');if(!container)return;
  const list=latest?.state?.standing_history;const selected=latest?.state?.standing_selected;
  const key=JSON.stringify([list,selected]);
  if(container.dataset.view===key)return;
  container.dataset.view=key;container.replaceChildren();
  const add=(label:string,action:string,query:Record<string,unknown>)=>{
   const b=document.createElement('button');b.textContent=label;b.dataset.action=action;
   b.onclick=()=>dispatch(action,query);container.append(b);
  };
  const line=(value:string)=>{const p=document.createElement('p');p.textContent=value;container.append(p)};
  if(list&&!list.requests.length)line(msg("ui.this.space.has.no.oura.api.sync"));
  for(const request of list?.requests??[]){
   line(msg("ui.saved.local.time")+localEventTime(list?.committed_at?.[request]));
   add(msg("ui.view.save")+request,'STANDING_RECEIPT',{request});
  }
  if(list?.more)add(msg("ui.earlier.saves"),'STANDING_MORE',{request:list.requests[list.requests.length-1]});
  if(selected){
   const source=/^whoop(?: api)?$/i.test(selected.source)?'WHOOP API':/^oura(?: api)?$/i.test(selected.source)?'Oura API':selected.source;
   line(source+msg("ui.original.save")+selected.request+' · '+selected.state+msg("ui.saved.local.time.2")+localEventTime(selected.committed_at));
   if(selected.changes_deferred)line(msg("ui.new.records.were.saved.earlier.values.are"));
   for(const row of selected.rows){
    let summary=row.metric+' '+row.value+' '+row.unit;
    if(row.metric==='ACTIVITY.STEPS'&&row.unit==='count'){
     summary=(source==='WHOOP API'?msg("whoop.cycle.steps")+' · ':msg("ui.daily.steps"))+row.value+text(msg("connect.steps"),row.value==='1'?' step':' steps');
    } else if(row.metric==='SLEEP.PERIOD_DURATION'&&row.unit==='s'){
     summary=msg("ui.sleep.per.episode")+(sleepValue(row.metric,row.value,row.unit)??(row.value+msg("ui.s")));
    }
    line(row.day+' · '+summary);
   }
   if(selected.more)add(msg("ui.next.page.of.saved.records"),'STANDING_RECEIPT',{request:selected.request,offset:selected.offset+50});
  }
 }
export class OperationReceipt {
 private operationKey='';
 constructor(private operation:HTMLElement|undefined,private openAssets:(type:'observation'|'request',id:string)=>void){}
 render(v:Snapshot){
  if(!this.operation)return;
  const result=v.state?.result;const receipt=result?.receipt as Record<string,unknown>|undefined;
  // Only audited synchronization/CHECK receipts and explicitly selected delivery fields.
  // Authorization transport responses and secrets never become a generic JSON viewer.
  const printable=receipt&&(result?.kind==='PROVIDER_SYNC'||result?.kind==='PROVIDER_CHECK')?result:
   result?.kind!=='PROVIDER_TOKEN'&&['PUBLISHED','BACKED_UP','RESTORED_ISOLATED'].includes(v.state?.state??'')?{state:v.state.state,request_id:result?.request_id,manifest_digest:result?.manifest_digest,target:result?.target,restoration: v.state.state==='RESTORED_ISOLATED'?result:undefined}:null;
  const assets=v.state?.local_assets;
  const dual=!!v.state?.providers;
  const id=v.state?.active_provider;
  const selected=id?v.state.providers?.[id]:undefined;
  const provider=id==='OURA'||id==='WHOOP'?connectionProviderName(id):undefined;
  const token=result?.kind==='PROVIDER_TOKEN'&&typeof result.request_id==='string'?result:null;
  const request=dual && (v.busy||!selected||selected.request_id!==token?.request_id||selected.receipt_state!==token?.state||(token?.provider!==undefined&&token.provider!==id))?null:token;
  const hint = v.state?.callback_diagnostic;
  const failedOura = dual && id === 'OURA' && request?.state === 'FAILED';
  const reason = failedOura && hint?.provider === id && hint.request_id === request?.request_id
    && Object.hasOwn(callbackErrors, hint.code) ? callbackErrors[hint.code] : null;
  const diagnostic=oauthDiagnosticText(request);
  const healthInstalled=provider==='Oura'&&v.state?.health7?.installed?.operation==='HEALTH7_INSTALL';
  const key=JSON.stringify([healthInstalled,diagnostic,dual,provider,v.busy,v.state?.connected,printable,assets,request?.request_id,request?.state,request?.connection_state,request?.outcome_at,reason]);
  if(key===this.operationKey)return;
  this.operationKey=key;
  this.operation.replaceChildren();
  if(dual && (!provider || v.busy))return;
  const status=document.createElement('p');
  if(!dual&&v.state?.allowed_actions?.includes('WHOOP_SAVES'))return;
  status.textContent=dual?provider+(healthInstalled?msg("connect.health.supplement.installed.checking.and.saving.require"):msg("connect.health.checks.and.saves.are.off")):msg("oauth.connection.summary", {status: v.state?.connected===true?msg("connect.connection.binding.exists.see.the.current.action"):msg("connect.no.usable.connection.confirmed")});
  this.operation.append(status);
  if(request){const line=document.createElement('p');line.textContent=(dual?provider+' ':'')+msg("connect.original.connection.request")+String(request.request_id)+' · '+String(request.state);this.operation.append(line);
   if(request.state==='PUBLISHED'){
    const time=document.createElement('p');
    time.textContent=msg("connect.connection.receipt.published.local.time")+localEventTime(request.outcome_at)+msg("connect.see.my.sources.save.history.for.the");
    this.operation.append(time);
   }
  }
  if(diagnostic){const detail=document.createElement('p');detail.textContent=diagnostic;this.operation.append(detail)}
  if(failedOura && (reason || !diagnostic)){
   const detail=document.createElement('p');
   detail.textContent=reason ?? msg("connect.this.original.request.failed.no.detailed.reason");
   this.operation.append(detail);
  }
  if(assets){const line=document.createElement('p');line.textContent=assets.observations_present||assets.originals_present?msg("connect.this.space.contains.local.records.or.source"):msg("connect.this.space.has.no.saved.health.records");this.operation.append(line)}
  const saved = result?.kind==='PROVIDER_SYNC' && result?.state==='COMMITTED' ? result.request_id : undefined;
  if(typeof saved==='string'){const open=document.createElement('button');open.textContent=msg("ui.view.records.from.this.save");open.onclick=()=>this.openAssets('request',saved);this.operation.append(open)}
  if(!printable)return;
  const detail=document.createElement('details');const title=document.createElement('summary');
  const committed=receipt?.state==='COMMITTED'&&result?.kind==='PROVIDER_SYNC';
  title.textContent=committed?msg("connect.full.committed.receipt"):result?.kind==='PROVIDER_CHECK'?msg("connect.check.result.no.observations.or.source.documents"):msg("connect.export.backup.or.isolated.restore.result");
  const plan=receipt?.plan as {window?:{start_day:string;end_day:string}}|undefined;
  if(plan?.window){const window=document.createElement('p');window.textContent=msg("receipt.window", {start: plan.window.start_day, end: plan.window.end_day, outcome: committed?msg("connect.this.receipt.belongs.to.the.saved.original"):msg("connect.checking.does.not.save.records.or.source")});this.operation.append(window)}
  const pre=document.createElement('pre');pre.textContent=JSON.stringify(printable,null,2);detail.append(title,pre);this.operation.append(detail);
  if(result?.target){const target=document.createElement('p');target.textContent=msg("receipt.local.location", {target: String(result.target), effect: v.state.state==='BACKED_UP'?msg("connect.keep.the.encrypted.backup.recovery.passphrase.separately"):v.state.state==='RESTORED_ISOLATED'?msg("connect.the.isolated.space.inherits.no.account.access"):msg("connect.a.readable.export.does.not.include.a")});this.operation.append(target)}
 }
}
