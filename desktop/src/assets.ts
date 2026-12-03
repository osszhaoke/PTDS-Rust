import {saveReceipt} from './receipt_labels.js';
import {msg,english} from './i18n.js';
import {sourceName,sleepValue,cyclePeriod} from './measurement_display.js';
import type {Snapshot,DataPage} from './contract.js';
export { FileImports, type FilePreview } from './imports.js';

export function recordDate(row:Record<string,unknown>):string {
  const locator=row.location as {location?:{vendor_day?:string};vendor_day?:string}|undefined;
  return String(locator?.location?.vendor_day||locator?.vendor_day||row.observed_date||row.observed_at||msg("ui.date.unavailable"));
 }
export function recordTime(row:Record<string,unknown>):string {
  const locator=row.location as {location?:{bedtime_start?:string;bedtime_end?:string;provider_timestamp?:string}}|undefined;
  const evidence=(row.location as {evidence?:{kind?:string;started?:string;ended?:string;at?:string}}|undefined)?.evidence;
  if(evidence?.kind==='SNAPSHOT')return english?'Locally checked device state; source time unavailable':'本机读取的设备状态，来源未提供观测时刻';
  if(evidence?.kind==='DAY')return english?'Sleep-day statistic':'睡眠日统计';
  if(evidence?.kind==='POINT'&&evidence.at)return evidence.at;
  if(evidence?.kind==='SESSION'&&evidence.started)return cyclePeriod(evidence.started,evidence.ended??null);
  const v=locator?.location;
  const cycle=(v as {cycle_interval?:{start?:string;end?:string|null}}|undefined)?.cycle_interval;
  if(cycle?.start)return cyclePeriod(cycle.start,cycle.end??null);
  return v?.bedtime_start&&v.bedtime_end?v.bedtime_start+msg("ui.to")+v.bedtime_end:String(row.observed_at||v?.provider_timestamp||msg("ui.time.unavailable.2"));
 }
export function recordValue(row:Record<string,unknown>):string {
  const state=String(row.value_state??'UNKNOWN');
  if(state==='EXACT')return sleepValue(String(row.metric_id),String(row.canonical_value??row.value),String(row.unit))?? `${String(row.canonical_value??row.value??msg("connect.unknown"))} ${String(row.unit??'')}`;
  if(state==='MISSING')return msg("ui.missing.value");if(state==='CONFLICT')return msg("ui.conflicting.value");return msg("asset.value.unknown", {state: state});
 }

export interface SavedFileOriginal {id:string;revision:string;request:string;source:string;csv?:string;png?:number[]}
function renderOriginal(detail:HTMLElement, original:SavedFileOriginal) {
  const title=document.createElement('h4');title.textContent=msg('asset.original.title');
  const receipt=document.createElement('p');receipt.textContent=msg('ui.original.save.receipt')+original.request+' · '+saveReceipt('COMMITTED');
  detail.append(title,receipt);
  if(original.csv!==undefined) {
    const contents=document.createElement('pre');contents.textContent=original.csv;detail.append(contents);
  } else if(original.png) {
    const image=document.createElement('img');
    image.alt=msg('asset.original.image');image.className='saved-original-image';
    // The Store supplies the original, audited PNG bytes for this exact row.
    const bytes=Uint8Array.from(original.png);
    let raw='';for(let i=0;i<bytes.length;i+=8192)raw+=String.fromCharCode(...bytes.subarray(i,i+8192));
    image.src='data:image/png;base64,'+btoa(raw);detail.append(image);
  }
}

export function renderAssets(results:HTMLElement, page:DataPage|null, error:string|null|undefined, source:Snapshot|null,
  actionDisabled:(action:string,boundary?:string)=>boolean, action:(operation:string,args:Record<string,unknown>)=>void) {
  results.hidden=document.body.dataset.page!=='data';if(results.hidden)return;
  const opened=new Set(Array.from(results.querySelectorAll<HTMLDetailsElement>('details[open]')).map(d=>d.dataset.identity));
  results.replaceChildren();
  const heading=document.createElement('h3');heading.textContent=page?msg(Number(page.total??page.rows.length)===1?'asset.page.one':'asset.page.count',{total:page.total??page.rows.length,visible:page.rows.length,offset:page.offset??'0'}):(error?msg("ui.could.not.read.these.records.read.them"):msg("ui.waiting.for.local.records"));results.append(heading);
  const controls=document.querySelectorAll<HTMLButtonElement>('[data-action="HISTORY_PREVIOUS"],[data-action="HISTORY_NEXT"]');
  controls.forEach(b=>{const blocked=!page||(b.dataset.action==='HISTORY_PREVIOUS'?Number(page.offset??0)===0:page.end===true);b.dataset.boundary=blocked?'blocked':'open';b.disabled=actionDisabled(b.dataset.action??'',b.dataset.boundary)});
  if(!page)return;
  for(const record of page.rows){const row=record.row as Record<string,unknown>;if(!row)continue;
   const detail=document.createElement('details');detail.dataset.identity=`${String(record.observation_id)}:${String(record.revision)}`;detail.open=opened.has(detail.dataset.identity);
   const summary=document.createElement('summary');summary.textContent=`${record.is_current===true?(record.is_effective===true?msg("ui.current"):msg("ui.retracted")):msg("ui.previous.version")} · ${String(row.metric_id)} · ${recordValue(row)} · ${recordDate(row)}`;detail.append(summary);
   const p=document.createElement('p');p.textContent=msg("asset.version.provenance", {status: String(record.status??msg("connect.status.unknown")), revision: String(record.revision??msg("connect.unknown")), currentRevision: String(record.current_revision??msg("connect.unknown")), sourceType: sourceName(String(record.display_source_kind??record.source_kind??msg("connect.unknown"))), sourceId: String(record.source_id??msg("connect.unknown")), nature: String(row.nature??msg("connect.nature.unknown")), trustTier: String(row.trust_tier??msg("connect.trust.level.unknown")), trustBasis: String(row.trust_basis||msg("connect.no.additional.basis")), recorded: String(record.recorded_at??msg("connect.time.unknown")), observed: recordTime(row)});detail.append(p);
   if(row.value_state==='EXACT' && row.metric_id==='SLEEP.PERIOD_DURATION' && row.unit==='s'){
    const precise=document.createElement('p');precise.textContent=(english?'Exact duration':'精确时长')+' · '+String(row.canonical_value??row.value)+(english?' s':' 秒');detail.append(precise);
   }
   if(source?.file_imports && record.file_origin_kind && row.nature==='SYNTHETIC'){
    const view=document.createElement('button');view.type='button';view.textContent=msg('asset.original.view');
    view.disabled=!!source.review||!!source.busy;
    view.onclick=()=>action('REPORT_ORIGINAL',{id:record.observation_id,revision:record.revision});
    detail.append(view);
    const original=source.state.file_original;
    if(original&&original.id===record.observation_id&&original.revision===record.revision)renderOriginal(detail,original);
   }
   if(source?.file_imports && record.is_effective===true && ['Exam: length','Exam: elapsed time'].includes(String(row.note))){
    const input=document.createElement('input');input.type='text';input.inputMode='decimal';
    input.setAttribute('aria-label',msg("ui.corrected.examination.value"));input.placeholder=String(row.unit);
    const change=document.createElement('button');change.textContent=msg("ui.correct.this.examination");
    change.onclick=()=>action('REPORT_CORRECT',{id:record.observation_id,revision:record.revision,value:input.value});
    const remove=document.createElement('button');remove.textContent=msg("ui.retract.this.examination");
    remove.onclick=()=>action('REPORT_RETRACT',{id:record.observation_id,revision:record.revision});
    change.disabled=remove.disabled=!!source?.review||!!source?.busy;detail.append(input,change,remove);
   }
   const provenance=document.createElement('pre');provenance.textContent=JSON.stringify({observation_id:record.observation_id,previous_revision:record.previous_revision,location:row.location},null,2);detail.append(provenance);results.append(detail)
  }
  const info=document.createElement('p');info.textContent=page.end?msg("ui.end.of.the.results"):msg("ui.up.to.200.records.per.page.filters");results.append(info)
 }
