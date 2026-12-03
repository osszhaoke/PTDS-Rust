import {Connect} from '../src/connect.js';
import {Snapshot,labels} from '../src/contract.js';
function assert(v:unknown,message:string):asserts v{if(!v)throw new Error(message)}
class Element {
 textContent='';className='';value='';type='';id='';tag='';hidden=false;open=false;
 attributes:Record<string,string>={};setAttribute(k:string,v:string){this.attributes[k]=v};focus(){(document as unknown as {activeElement:unknown}).activeElement=this};onkeydown:((e:{key:string,shiftKey:boolean,preventDefault:()=>void})=>void)|null=null;children:Element[]=[];disabled=false;dataset:Record<string,string>={};onclick:(()=>unknown)|null=null;
 showModal(){this.open=true}
 close(){this.open=false}
 reportValidity(){return this.type!=='date'||/^\d{4}-\d{2}-\d{2}$/.test(this.value)}
 replaceChildren(...v:Element[]){this.children=v}append(...v:Element[]){this.children.push(...v)}
 querySelector(selector:string):Element|null{return this.children.find(x=>x.tag===selector||selector==='#'+x.id||selector==='[data-provider="'+x.dataset.provider+'"]')??null}
 querySelectorAll(selector:string):Element[]{return this.children.flatMap(c=>[(selector==='details[open]'?c.tag==='details'&&c.open:selector==='details'?c.tag==='details':selector==='button'?c.tag==='button':selector==='input,button'?['input','button'].includes(c.tag):false)?c:null,...c.querySelectorAll(selector)]).filter((x):x is Element=>x!==null)}
}
const buttons=['SAVE','CHECK','CANCEL','QUERY','AUTHORIZE','HISTORY_PREVIOUS','HISTORY_NEXT'].map(action=>{const b=new Element();b.dataset.action=action;return b});
const body=new Element();body.dataset.page='data';const cards=new Element();
const dualPanel=new Element(),legacyPanel=new Element();let showDual=false;
const picker=new Element();
const standingPanel=new Element(),standingHistory=new Element(),standingStatus=new Element();
standingHistory.id='standing-history';standingStatus.id='standing-status';standingPanel.append(standingHistory,standingStatus);
let showStanding=false;
const descendants=(e:Element):Element[]=>e.children.flatMap(c=>[c,...descendants(c)]);
(globalThis as unknown as {document:unknown}).document={body,createElement:(tag:string)=>{const e=new Element();e.tag=tag;return e},querySelector:(s:string)=>showDual&&s==='#device-picker'?picker:showStanding&&s==='#standing-panel'?standingPanel:s==='#analysis-cards'?cards:showDual&&s==='#direct-providers'?dualPanel:showDual&&s==='#single-provider'?legacyPanel:null,querySelectorAll:(s:string)=>{
 const all=[...buttons,...descendants(cards),...descendants(dualPanel)];if(s==='[data-action]')return all.filter(b=>b.dataset.action);
 if(s==='[data-boundary]')return all.filter(b=>b.dataset.boundary);
 if(s.includes('HISTORY_PREVIOUS'))return buttons.filter(b=>b.dataset.action.startsWith('HISTORY_'));return [];
}};
let snapshot:Snapshot={state:{state:'DELIVERY_UNKNOWN',allowed_actions:['QUERY','CANCEL']},review:null,error:null};const calls:Array<{command:string,args?:Record<string,unknown>}>=[];
const api={async invoke<T>(command:string,args?:Record<string,unknown>):Promise<T>{calls.push({command,args});return snapshot as T}};
const status=new Element(),review=new Element(),results=new Element(),operation=new Element();const connect=new Connect(api,status as unknown as HTMLElement,review as unknown as HTMLElement,results as unknown as HTMLElement,operation as unknown as HTMLElement);
await connect.poll();assert(status.textContent.includes('结果未知'),'unknown status must not imply success');assert(buttons[0].disabled && buttons[1].disabled && !buttons[3].disabled,'unknown allows query, not new save');
for(const state of ['PENDING','COMMITTED','AUTHORIZED_NOT_SAVED','CHECKED_NOT_SAVED','REAUTH_REQUIRED','PAUSED','DISCONNECTED','CANCELLED','ACK_PENDING']){snapshot={state:{state,allowed_actions:['QUERY']},review:null,error:null};await connect.poll();assert(status.textContent===labels[state],'semantic state label '+state)}
snapshot={busy:true,state:{state:'CHECKED_NOT_SAVED',allowed_actions:['SAVE']},error:null,review:{challenge:'c1',request:'r1',operation:'GRANT_START',provider:'WHOOP',summary:{window:{start_day:'2026-11-06',end_day:'2026-11-12'}}}};await connect.poll();assert(buttons[0].disabled,'busy review cannot race second action');assert(review.children[1].textContent.includes('WHOOP') && !review.children[1].textContent.includes('步数') && !review.children[1].textContent.includes('两集合') && review.children[1].textContent.includes('睡眠集合'),'WHOOP approval names only the sleep collection');await review.children[2].onclick!();const response=calls[calls.length-1];assert(response.command==='connect_review','typed IPC');assert(JSON.stringify(response.args)==='{"response":{"challenge":"c1","request":"r1","operation":"GRANT_START","decision":"approve"}}','exact challenge no confirmed boolean');
snapshot={state:{state:'HISTORY',data:{rows:[{row:{metric_id:'ACTIVITY.STEPS',value:'1234',unit:'count'}}]},allowed_actions:['QUERY']},review:null,error:null};await connect.poll();assert(results.children[0].textContent.includes('1 条'),'record count from actual DTO');assert(review.children.length===0,'completed review cleared');
console.log('FRONTEND_COMPONENT_PASS: semantic statuses, action gating, provider summary, exact response and actual count; not native runtime proof');

snapshot={state:{state:"COMMITTED",result:{receipt:{observations:[]}},allowed_actions:["QUERY"]},review:null,error:null};await connect.poll();assert(status.textContent.includes("无新增记录") && status.textContent.includes("COMMITTED"),"empty committed result is not new data or failure");

snapshot={state:null,error:"CREDENTIAL_STORE_UNAVAILABLE",review:null} as unknown as Snapshot;await connect.poll();assert(status.textContent.includes("CREDENTIAL_STORE_UNAVAILABLE") && !status.textContent.includes("本机入口暂不可用"),"bootstrap failure must preserve structured cause");

snapshot={busy:true,state:{state:'CHECKING'},error:null,review:{challenge:'date1',request:'date-r1',operation:'INPUT_COMPLETED_DAY',summary:{}}};await connect.poll();
assert(review.children[2].type==='date','date is in shared page, not hidden native prompt');
review.children[2].value='2026-11-12';await review.children[3].onclick!();
assert(JSON.stringify(calls.at(-1)?.args)==='{"response":{"challenge":"date1","request":"date-r1","operation":"INPUT_COMPLETED_DAY","decision":"approve","value":"2026-11-12"}}','date bound to active challenge');
await review.children[4].onclick!();assert(!JSON.stringify(calls.at(-1)?.args).includes('value'),'cancel does not submit date');
console.log('DATE_COMPONENT_PASS');

const oldApprove=review.children[3].onclick!;
snapshot={busy:true,state:{state:'CHECKING'},error:null,review:{challenge:'date2',request:'date-r2',operation:'INPUT_COMPLETED_DAY',summary:{}}};await connect.poll();
await oldApprove();const delayed=calls.at(-1)?.args as {response:{challenge:string}};
assert(delayed.response.challenge==='date1','delayed old form must not acquire new challenge');
console.log('DELAYED_DATE_BINDING_PASS');

const row=(revision:string,status='ACTIVE',current=true,effective=true)=>({observation_id:'id-1',revision,current_revision:'2',source_id:'source-1',status,is_current:current,is_effective:effective,recorded_at:'2026-11-13T00:00:00Z',row:{metric_id:'ACTIVITY.STEPS',value_state:'EXACT',canonical_value:'1234',unit:'count',nature:'SYNTHETIC',observed_date:'2026-11-12'}});
const page={rows:[row('1','ACTIVE',false,false)],offset:'200',page_size:'200',total:'201',end:true,data_revision:'7',filters:{metric:'ACTIVITY.STEPS'},effective_only:false};
snapshot={state:{state:'HISTORY',data:page,allowed_actions:['HISTORY','HISTORY_NEXT','HISTORY_PREVIOUS','OBSERVATIONS','OBSERVATIONS_NEXT','OBSERVATIONS_PREVIOUS']},review:null,error:null};
await connect.poll();
const detail=results.children.find(c=>c.tag==='details')!;detail.open=true;
assert(detail.children[0].textContent.startsWith('历史版本'),'page-local revision is not global current');
assert(buttons[6].disabled&&!buttons[5].disabled,'authoritative offset/end controls');
const before=calls.length;await connect.poll();await connect.poll();
assert(results.children.includes(detail)&&detail.open,'identical polls preserve node and expanded reading state');
assert(buttons[6].disabled,'poll cannot re-enable exact final page');
assert(calls.slice(before).every(c=>c.command==='connect_state'),'status polling does not schedule Store reads');
connect.setDataFilters('ACTIVITY.STEPS','source-1','2026-11-12');await connect.poll();
assert(JSON.stringify(calls.at(-1)?.args)==='{"action":"HISTORY","query":{"metric":"ACTIVITY.STEPS","source":"source-1","date":"2026-11-12"}}','whole Store filters sent with query');
assert(results.children.includes(detail)&&detail.open,'pending filter does not fabricate offset or end');
snapshot.state!.data={...page,rows:[row('2','RETRACTED',true,false)]};await connect.poll();
assert(results.children[1].children[0].textContent.startsWith('当前已撤回'),'authoritative retraction displayed');
body.dataset.page='analysis';connect.enterPage('analysis');
snapshot.state!.observations={'ACTIVITY.STEPS':{...page,offset:'0',rows:[],total:'0',effective_only:true},'SLEEP.PERIOD_DURATION':{...page,offset:'0',rows:[],total:'0',effective_only:true}};
await connect.poll();assert(results.hidden,'history hidden outside data menu');
assert(descendants(cards).some(e=>e.textContent.includes('不以旧版代替已撤回')),'empty current inputs do not revive history');
assert(calls.at(-1)?.args?.action==='OBSERVATIONS','analysis entry actively requests bounded current input');
const cardNode=cards.children[0];await connect.poll();assert(cards.children[0]===cardNode,'observation polling preserves nodes');
assert(descendants(cards).filter(e=>e.dataset.action).every(e=>e.disabled),'empty observation pages stay disabled after poll');
const observedPage={...page,offset:'0',end:false,total:'401',rows:[row('2')],data_revision:'8'};
snapshot={busy:true,state:{state:'AUTHORIZED_NOT_SAVED',observations:{'ACTIVITY.STEPS':observedPage,'SLEEP.PERIOD_DURATION':observedPage},allowed_actions:['OBSERVATIONS','OBSERVATIONS_NEXT']},review:null,error:null};await connect.poll();
let observationNext=descendants(cards).find(e=>e.dataset.action==='OBSERVATIONS_NEXT')!;
assert(observationNext.disabled,'new observation page button is gated in same busy render');
snapshot={busy:false,state:{state:'CHECKED_NOT_SAVED',observations:{'ACTIVITY.STEPS':{...observedPage,data_revision:'9'},'SLEEP.PERIOD_DURATION':observedPage},allowed_actions:['OBSERVATIONS']},review:null,error:null};await connect.poll();
observationNext=descendants(cards).find(e=>e.dataset.action==='OBSERVATIONS_NEXT')!;assert(observationNext.disabled,'new page button is disabled when action is not allowed');
snapshot={busy:false,state:{state:'CHECKED_NOT_SAVED',observations:{'ACTIVITY.STEPS':{...observedPage,data_revision:'10'},'SLEEP.PERIOD_DURATION':observedPage},allowed_actions:['OBSERVATIONS','OBSERVATIONS_NEXT']},review:null,error:null};await connect.poll();
observationNext=descendants(cards).find(e=>e.dataset.action==='OBSERVATIONS_NEXT')!;assert(!observationNext.disabled,'allowed in-range page navigation remains available');
snapshot={busy:false,state:{state:'CHECKED_NOT_SAVED',observations:{'ACTIVITY.STEPS':{...observedPage,end:true,data_revision:'11'},'SLEEP.PERIOD_DURATION':observedPage},allowed_actions:['OBSERVATIONS','OBSERVATIONS_NEXT']},review:null,error:null};await connect.poll();
observationNext=descendants(cards).find(e=>e.dataset.action==='OBSERVATIONS_NEXT')!;assert(observationNext.disabled,'last-page boundary overrides allowed action');
snapshot={busy:false,review:{challenge:'page-review',request:'page-request',operation:'GRANT_START',summary:{}},state:{state:'CHECKED_NOT_SAVED',observations:{'ACTIVITY.STEPS':{...observedPage,end:false,data_revision:'12'},'SLEEP.PERIOD_DURATION':observedPage},allowed_actions:['OBSERVATIONS','OBSERVATIONS_NEXT']},error:null};await connect.poll();
observationNext=descendants(cards).find(e=>e.dataset.action==='OBSERVATIONS_NEXT')!;assert(observationNext.disabled,'review immediately disables newly rendered page action');
body.dataset.page='data';connect.enterPage('data');observationNext=descendants(cards).find(e=>e.dataset.action==='OBSERVATIONS_NEXT')!;assert(observationNext.disabled,'changing page during confirmation keeps observation action disabled');
snapshot={busy:false,review:null,state:{state:'CHECKED_NOT_SAVED',observations:{'ACTIVITY.STEPS':{...observedPage,data_revision:'13'},'SLEEP.PERIOD_DURATION':observedPage},allowed_actions:['OBSERVATIONS','OBSERVATIONS_NEXT']},error:null};await connect.poll();await connect.poll();
observationNext=descendants(cards).find(e=>e.dataset.action==='OBSERVATIONS_NEXT')!;assert(!observationNext.disabled,'repeated idle polls preserve valid page action');assert(!buttons[2].disabled,'cancel remains available under active review');
snapshot.state!.observations=null;snapshot.state!.read_errors={observations:'STORAGE_IO'};await connect.poll();
assert(descendants(cards).some(e=>e.textContent.includes('未确认当前输入')),'failed read invalidates current inputs');
snapshot={state:{state:'CHECK_REQUIRED',allowed_actions:['CHECK','CANCEL']},review:null,error:'REVIEW_EXPIRED'};await connect.poll();
await oldApprove();assert((calls.at(-1)?.args as {response:{challenge:string}}).response.challenge==='date1','expired callback remains bound to original challenge');
assert(buttons[0].disabled,'expired review cannot enable SAVE');
console.log('M1_FRONTEND_PASS: global current DTO, retraction, stable details, complete filters, bounded event refresh, pagination gating, fail-closed reads; fake DOM, not native proof');

const receipt={state:'COMMITTED',request_id:'saved-request',observations:[{observation_id:'id-1',revision:'2'}],plan:{window:{start_day:'2026-11-06',end_day:'2026-11-12'}}};
snapshot={state:{state:'COMMITTED',connected:true,result:{kind:'PROVIDER_SYNC',receipt},allowed_actions:['QUERY']},review:null,error:null};await connect.poll();
assert(descendants(operation).some(e=>e.tag==='pre'&&e.textContent.includes('saved-request')&&e.textContent.includes('observation_id')),'complete receipt accessible inside product');
assert(operation.children.some(e=>e.textContent.includes('2026-11-06 至 2026-11-12')),'accurate request window remains visible');
const receiptNode=operation.children.at(-1)!;receiptNode.open=true;await connect.poll();assert(operation.children.at(-1)===receiptNode&&receiptNode.open,'identical receipt polls preserve reading');
snapshot.state!.result={access_token:'SYNTHETIC-NEVER-DISPLAY',kind:'TOKEN',receipt:{token:'SYNTHETIC-NEVER-DISPLAY'}};await connect.poll();assert(!JSON.stringify(operation).includes('SYNTHETIC-NEVER-DISPLAY'),'authorization replies are never generic rendered');
snapshot={state:{state:'BACKED_UP',result:{request_id:'backup-request',target:'/synthetic/backups/one',manifest_digest:'digest'}},review:null,error:null};await connect.poll();
assert(operation.children.some(e=>e.textContent.includes('/synthetic/backups/one')&&e.textContent.includes('恢复口令')),'successful backup location and purpose are visible');
const sleep={...row('2'),row:{metric_id:'SLEEP.PERIOD_DURATION',value_state:'EXACT',canonical_value:'3600',unit:'s',nature:'SYNTHETIC',observed_date:'',observed_at:'',location:{location:{vendor_day:'2026-11-12',bedtime_start:'2026-11-12T00:00:00+00:00',bedtime_end:'2026-11-12T01:00:00+00:00'}}}};
snapshot={state:{state:'COMMITTED',observations:{'SLEEP.PERIOD_DURATION':{...page,rows:[sleep],offset:'0',end:true}},allowed_actions:['QUERY']},review:null,error:null};await connect.poll();
assert(descendants(cards).some(e=>e.textContent.includes('2026-11-12T00:00:00+00:00 至 2026-11-12T01:00:00+00:00')),'actual saved sleep locator period displayed');
assert(descendants(cards).some(e=>e.textContent.includes('3600 s · 2026-11-12')),'vendor day used when admitted observed_date is empty');
console.log('M1_RECEIPT_TIME_PASS: complete receipt, exact window, stable nodes, secret field exclusion, backup target, saved vendor time');

const serviceSnapshot=(globalThis as unknown as {__PTDS_M1_SERVICE_SNAPSHOT?:Snapshot}).__PTDS_M1_SERVICE_SNAPSHOT;
assert(serviceSnapshot?.state?.data && serviceSnapshot.state.observations,'service journey must provide exact persisted DTOs');
snapshot=serviceSnapshot;body.dataset.page='data';
const serviceConnect=new Connect(api,status as unknown as HTMLElement,review as unknown as HTMLElement,results as unknown as HTMLElement,operation as unknown as HTMLElement);
await serviceConnect.poll();
assert(descendants(results).some(e=>e.textContent.includes('ACTIVITY.STEPS')),'shared data consumer renders Store-saved step row');
assert(descendants(results).some(e=>e.tag==='details'),'shared data consumer exposes persisted details');
body.dataset.page='analysis';serviceConnect.enterPage('analysis');await serviceConnect.poll();
assert(descendants(cards).some(e=>e.textContent.includes('每日步数'))&&descendants(cards).some(e=>e.textContent.includes('1234 count · 2026-11-12')&&e.textContent.includes('SYNTHETIC')),'analysis consumes service current step DTO');
assert(descendants(cards).some(e=>e.textContent.includes('逐段睡眠时长'))&&descendants(cards).some(e=>e.textContent.includes('3600 s · 2026-11-12')&&e.textContent.includes('SYNTHETIC')),'analysis consumes service current sleep DTO');
console.log('M1_SERVICE_TO_SHARED_FRONTEND_PASS: same service-saved DTOs render in data and analysis consumers; fake DOM, not native proof');


snapshot={state:{state:"AUTHORIZED_NOT_SAVED",connected:true,health_capability:"NOT_ENABLED",allowed_actions:["QUERY","DISCONNECT"]},review:null,error:null};
await connect.poll();
assert(status.textContent==="已授权，健康数据检查与保存尚未启用","connection-only status names both gates");
assert(buttons.filter(b=>["CHECK","SAVE"].includes(b.dataset.action!)).every(b=>b.disabled),"connection-only actions");
snapshot.state.result={kind:"PROVIDER_TOKEN",request_id:"original-connection-request",state:"PUBLISHED",access_token:"SYNTHETIC-NEVER-DISPLAY"};
snapshot.state.local_assets={observations_present:false,originals_present:false};
await connect.poll();
assert(operation.children.some(e=>e.textContent==="原连接请求 original-connection-request · PUBLISHED"),"audited original connection outcome");
assert(operation.children.some(e=>e.textContent==="本空间没有正式健康记录或响应原件。"),"local Store absence reached the view");
assert(!JSON.stringify(operation).includes("SYNTHETIC-NEVER-DISPLAY"),"connection credential is never displayed");
assert(operation.children.some(e=>e.textContent.includes('连接回执发布时间（本机） · 时间未记录')),'missing time stays unknown');
snapshot.state.result!.outcome_at='2026-11-18T17:05:00Z';
await connect.poll();
const eventLabel=new Intl.DateTimeFormat('zh-CN',{year:'numeric',month:'2-digit',day:'2-digit',hour:'2-digit',minute:'2-digit',hourCycle:'h23',timeZoneName:'shortOffset'}).format(new Date('2026-11-18T17:05:00Z'));
assert(operation.children.some(e=>e.textContent.includes(eventLabel)&&e.textContent.includes('历史保存')),'same token status re-renders when original event time arrives');
snapshot.state.result!.outcome_at='2026-11-18';
await connect.poll();
assert(operation.children.some(e=>e.textContent.includes('时间未记录')),'vendor day cannot substitute for receipt timestamp');
showStanding=true;
const sourceTime='2026-11-18T17:05:00Z';
snapshot.state.standing={enabled:true,save_request:'A',committed_at:sourceTime};
snapshot.state.standing_history={requests:['A'],more:false,committed_at:{A:sourceTime}};
snapshot.state.standing_selected={request:'A',state:'COMMITTED',source:'Oura API',committed_at:sourceTime,offset:0,more:false,rows:[]};
await connect.poll();
assert(standingStatus.textContent.includes(eventLabel)&&standingStatus.textContent.includes('入库原请求 A'),'latest save shows its local commit time');
assert(standingHistory.children.some(e=>e.textContent.includes('原保存 A · COMMITTED')&&e.textContent.includes(eventLabel)),'selected original save shows original commit time');
assert(standingHistory.children.some(e=>e.textContent.startsWith('提交时间（本机）')&&e.textContent.includes(eventLabel)),'history entry shows commit time');
snapshot.state.standing={enabled:true,last_poll:'SLEEP_ON_FOLLOWING_DAY',last_poll_at:sourceTime,last_poll_page:2};await connect.poll();
assert(standingStatus.textContent.includes('尚无入库回执')&&standingStatus.textContent.includes('最近同步结束（本机） '+eventLabel)&&standingStatus.textContent.includes('睡眠段的厂商日期是窗口结束日的次日')&&standingStatus.textContent.includes('第 2 页'),'failed poll time and outcome are visible without a commit');
snapshot.state.standing={enabled:false};await connect.poll();
assert(!standingStatus.textContent.includes(eventLabel)&&standingStatus.textContent.includes('尚无入库回执'),'empty history does not borrow OAuth time');
showStanding=false;
console.log("RECEIPT_TIMESTAMP_COMPONENT_PASS");
console.log("CONNECTION_ONLY_COMPONENT_PASS");

showDual=true;
snapshot={state:{state:'REOPENED_NO_SAVE_PERMISSION',providers:{OURA:{configured:true,connected:true,state:'REOPENED_NO_SAVE_PERMISSION'},WHOOP:{configured:false,connected:false,state:'DISCONNECTED'}},allowed_actions:['QUERY_OURA','DISCONNECT_OURA']},review:null,error:null};
await connect.poll();
assert(legacyPanel.hidden && !dualPanel.hidden && dualPanel.children.length===2,'two direct provider cards');
const [ouraCard,whoopCard]=dualPanel.children;
assert(ouraCard.children[1].textContent.includes('Oura已授权') && whoopCard.children[1].textContent.includes('等待登记'),'Oura readiness independent from WHOOP');
const queryOura=ouraCard.children.find(x=>x.dataset.action==='QUERY_OURA')!;
await queryOura.onclick!();assert(calls.at(-1)?.args?.action==='QUERY_OURA','query scoped to selected provider');
assert(whoopCard.children.find(x=>x.dataset.action==='CONNECT_WHOOP')!.disabled,'unconfigured provider cannot start');
console.log('DUAL_CONNECTION_FRONTEND_COMPONENT_PASS');
snapshot.state!.standing={enabled:true,save_request:'synthetic-request-A',committed_at:'2026-11-19T12:30:00Z',changes_deferred:true};
snapshot.state!.health7={installed:{operation:'HEALTH7_INSTALL',standing:true}};
await connect.poll();
assert(ouraCard.children[1].textContent.includes('持续接入已开启'),'Oura card reports installed standing grant');
assert(ouraCard.querySelector('#source-save-OURA')!.textContent.includes('旧值待处理'),'independent fresh records and correction are distinguished');
assert(!whoopCard.querySelector('#source-save-WHOOP')!.textContent.includes('旧值待处理'),'WHOOP has its own receipt state');
delete snapshot.state!.standing;delete snapshot.state!.health7;await connect.poll();

const choose=picker.querySelector('#device-choices')!;
picker.querySelector('#device-picker-toggle')!.onclick!();assert(!choose.hidden,'normal add-device entry opens');
assert(choose.querySelector('#choose-WHOOP')!.disabled&&choose.querySelector('#choose-SOMA')!.disabled,'unavailable adapters stay unavailable');
const previousCalls=calls.length;choose.querySelector('#choose-OURA')!.onclick!();
assert(choose.hidden&&calls.length===previousCalls,'existing Oura routed to card without issuing a new authorization');
snapshot.state!.providers!.WHOOP={configured:true,connected:false,state:'DISCONNECTED'};
snapshot.state!.allowed_actions=['CONNECT_WHOOP','QUERY_OURA'];
await connect.poll();picker.querySelector('#device-picker-toggle')!.onclick!();
await choose.querySelector('#choose-WHOOP')!.onclick!();
assert(calls.at(-1)?.args?.action==='CONNECT_WHOOP','picker dispatches the selected configured vendor');
assert(!whoopCard.querySelector('#source-save-WHOOP')!.textContent.includes('已保存'),'OAuth never supplies a save');
snapshot.state!.providers!.WHOOP={configured:false,connected:false,state:'DISCONNECTED'};
console.log('DEVICE_PICKER_CURRENT_SPACE_AND_PROVIDER_PASS');
snapshot.state.allowed_actions=['QUERY_OURA','END_OURA','CREDENTIAL_OURA'];
await connect.poll();
for(const action of ['END','CREDENTIAL']) {
 const ours=ouraCard.children.find(x=>x.dataset.action===action+'_OURA')!;
 const other=whoopCard.children.find(x=>x.dataset.action===action+'_WHOOP')!;
 assert(!ours.disabled&&other.disabled,'recovery actions bound to a configured provider');
 await ours.onclick!();assert(calls.at(-1)?.args?.action===action+'_OURA','recovery action addresses original provider');
}

snapshot.state.active_provider='WHOOP';
snapshot.state.providers!.WHOOP={configured:true,connected:true,state:'AUTHORIZED_NOT_SAVED',request_id:'second',receipt_state:'PUBLISHED'};
snapshot.state.result={kind:'PROVIDER_TOKEN',request_id:'first',state:'PUBLISHED'};
await connect.poll();assert(!operation.children.some(e=>e.textContent.includes('原连接请求')),'stale provider receipt withheld');
snapshot.state.result.request_id='second';await connect.poll();
assert(operation.children.some(e=>e.textContent==='WHOOP 原连接请求 second · PUBLISHED'),'scoped WHOOP result rendered');
assert(!operation.children.some(e=>e.textContent.includes('Oura')),'no Oura caption for WHOOP request');
snapshot.busy=true;await connect.poll();assert(operation.children.length===0,'pending action withholds former result');

async function installationPreview(version:number, enabled:string[], access=true, origin='http://127.0.0.1:9321') {
 const providers=(version===4?['OURA','WHOOP']:['OURA']).map(id=>({
  id,status:enabled.includes(id)?'AVAILABLE':'UNCONFIGURED',
  scopes:id==='OURA'?['daily']:['offline','read:sleep']
 }));
 const callbacks=Object.fromEntries(enabled.map(id=>[id,origin+'/oauth/'+id.toLowerCase()+'/callback']));
 snapshot={environment:'PRODUCTION',state:{},error:null,review:{
  challenge:'install-'+version+enabled.join('-')+access+origin,request:'install',operation:'INSTALL_CONFIGURATION',
  summary:{release:{format:'PTDS-CONNECT-RELEASE/'+version,new_access_enabled:access,
   auth_origin:version===4?origin:'https://auth.example.invalid',
   app_policy:{app:{app_id:'example.app',providers},policy:{version:String(version)}}},local_callbacks:callbacks}
 }};
 await connect.poll();
 return review.children[1].textContent;
}
for(const ids of [['OURA'],['WHOOP'],['WHOOP','OURA']]){
 const preview=await installationPreview(4,ids);
 assert(preview.includes('本机直连') && preview.includes('健康读取、保存及资产携带均未开启'),'direct install must describe connection-only capability');
 for(const [id,name,scopes] of [['OURA','Oura','daily'],['WHOOP','WHOOP','offline、read:sleep']]){
  const url='http://127.0.0.1:9321/oauth/'+id.toLowerCase()+'/callback';
  if(ids.includes(id))assert(preview.includes(name+' · '+scopes) && preview.includes(url),'verified provider scope and callback '+id);
  else assert(preview.includes(name+' · 未配置') && !preview.includes(url),'unconfigured provider cannot advertise a callback '+id);
 }
 assert(!preview.includes('每日步数')&&!preview.includes('认证服务'),'no legacy health or relay promise');
}
assert((await installationPreview(4,['OURA'],false)).includes('新访问：关闭'),'global new access gate visible');
const broker=await installationPreview(3,['OURA']);
assert(broker.includes('认证服务') && broker.includes('健康读取、保存及资产携带均未开启')&&!broker.includes('每日步数'),'release/3 connection-only broker');
const asset=await installationPreview(2,['OURA']);
assert(asset.includes('认证服务') && asset.includes('每日步数') && asset.includes('长期保留'),'release/2 asset description preserved');
console.log('VERIFIED_CONFIGURATION_PREVIEW_COMPONENT_PASS');
const ownerPreview=await installationPreview(4,['OURA'],true,'http://localhost:8780');
assert(ownerPreview.includes('Oura · daily')&&ownerPreview.includes('http://localhost:8780/oauth/oura/callback')&&
 ownerPreview.includes('WHOOP · 未配置')&&ownerPreview.includes('健康读取、保存及资产携带均未开启')&&!ownerPreview.includes('8765'),'owner exact callback and scope');

// New seven-day surface: component evidence, not a native/Store substitute.
showDual=true;body.dataset.page='connect';
snapshot={state:{state:'REOPENED_NO_SAVE_PERMISSION',providers:{OURA:{configured:true,connected:true,state:'AUTHORIZED_NOT_SAVED'},WHOOP:{configured:false,connected:false,state:'DISCONNECTED'}},health7:{installed:{operation:'HEALTH7_INSTALL'},phase:'STATUS_AVAILABLE',results:{check:{kind:'PROVIDER_CHECK',request_id:'check-only',state:'COMMITTED',diagnostic:'COMPATIBLE'},save:{kind:'PROVIDER_SYNC',request_id:'save-only',state:'COMMITTED',receipt:{record_count:'3',sources:['p1','p2'],observations:[{revision:'1'},{revision:'2'}]}}}},allowed_actions:['HEALTH7_QUERY','HEALTH7_CHECK']},review:null,error:null};
await connect.poll();await connect.poll();
assert(dualPanel.children.filter(x=>x.id==='health7').length===1,'one stable health card');
assert(descendants(dualPanel).filter(e=>e.textContent.includes('健康操作由独立补充许可')).length===1,'health grant describes only Oura');
const health=dualPanel.children.find(x=>x.id==='health7')!;
assert(descendants(health).some(e=>e.textContent.includes('CHECK · 控制结果 · check-only')),'CHECK typed original');
assert(descendants(health).some(e=>e.textContent.includes('SAVE · 正式数据 · save-only')),'SAVE typed original');
assert(descendants(health).some(e=>e.textContent.includes('新增事实：1；追加修订：1；当前版本相同：1')),'counts remain distinct');
assert(descendants(health).find(e=>e.dataset.action==='HEALTH7_SAVE')!.disabled,'reopen does not restore SAVE');
const valueResults = snapshot.state.health7!.results!;
for (const [schema,contract] of [[8,'0.9.0'],[9,'0.10.0']] as const) {
 valueResults.storage={schema,contract};await connect.poll();
 assert(descendants(health).some(e=>e.textContent.includes('仅可重复安装原文件'))===(schema===9),'only verified v9 describes the pinned base');
}
for(const [code,hint] of [['CONFIGURATION_HEALTH_BASE_PINNED','保留已安装的文件'],['CONFIGURATION_SPACE_UNVERIFIED','重开原空间'],['CONFIGURATION_CHANGED','重新核对安装预览']]){
 snapshot.error=code;await connect.poll();assert(status.textContent.includes(hint),'typed configuration refusal '+code);
}
snapshot.error=null;

for (const [kind, code] of [['check','PROVIDER_VALUE_NOT_EXACT'],['save','PROVIDER_DURATION_CONFLICT']] as const) {
 valueResults[kind]={request_id:kind+'-invalid',state:'FAILED',diagnostic:'INVALID_VALUE'};
 snapshot.error=code;await connect.poll();
 assert(descendants(health).some(e=>e.textContent.includes(kind+'-invalid')&&e.textContent.includes('值或时长不在本轮支持范围，本窗口未保存')),'invalid result explained on original request');
 assert(status.textContent.includes('本窗口未保存')&&!status.textContent.includes(code),'immediate error is readable');
 snapshot.error=null;await connect.poll();
 assert(descendants(health).some(e=>e.textContent.includes(kind+'-invalid')&&e.textContent.includes('回查这次请求')),'classification retained after query');
}
snapshot.busy=true;snapshot.review={challenge:'health-review',request:'health-save',operation:'GRANT_START',provider:'OURA',summary:{scope:{plan:{window:{start_day:'2026-11-06',end_day:'2026-11-12'}}}}};
await connect.poll();assert(review.open&&review.attributes['aria-modal']==='true','visible modal');
assert(review.children[1].textContent.includes('重新抓取')&&review.children[1].textContent.includes('2026-11-06')&&review.children[1].textContent.includes('活动、睡眠两集合'),'Oura approval names daily activity and sleep');
assert((document as unknown as {activeElement:unknown}).activeElement===review.children[3],'initial focus is cancel');
let prevented=false;review.onkeydown!({key:'Escape',shiftKey:false,preventDefault:()=>{prevented=true}});await Promise.resolve();assert(prevented&&(calls.at(-1)?.args as {response:{decision:string}}).response.decision==='decline','Escape declines exact challenge');
console.log('HEALTH7_FRONTEND_PASS: typed receipts, distinct SAVE counts, reopen denial, visible keyboard-cancellable review; component only');
