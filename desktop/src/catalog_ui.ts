import {bothSaved,newInput,pairKey,sleepSample,type SleepSample} from './sleep_sample.js';
import {showDayReceipts} from './day_receipts.js';
import {comparisonControl} from './personal_comparison.js';
import {installJointAcceptance,saveLookup} from './joint_acceptance.js';
import {medicalResults} from './medical_results.js';
import {installTheme} from './theme.js';
import {selectedDetail,originalBytes,describeError,sampleFailure} from './catalog_common.js';
import {localToday} from './manual_time.js';
import {sleepValue,cyclePeriod} from './measurement_display.js';
import {sourceStatus,phaseText,type Device} from './source_status.js';
import {locateSource,traceDetails,type Located} from './comparison_source.js';
import {boundComparison,rememberComparison,type Comparison,type ComparisonState} from './device_comparison.js';
import {retainedMetric} from './retained_field.js';
import {action,api,button,card,passiveRead,dom,english,episodeLabel,field,free,group,kind,label,last,metric,notify,pageHeader,shortReceipt,showError,snap,stamp,subscribe,t,unit,waitForRead,type Asset,type Form,type FileLocator,type Gate,type View} from './catalog_common.js';
import {analysisCards,pairEvidenceNotice,type ObservationLink,type ManualLink,type DeviceRange} from './analysis_cards.js';
import {clearOriginal,filesPage,originalView} from './catalog_files.js';
import {manualForm} from './manual_form.js';
import {brandLabel,devicePage,renderPicker,setDevicePage,type DevicePage} from './device_picker.js';
import {navigationBusy} from './catalog_common.js';
import {markMetric} from './observation_domain.js';
import {resetDeviceView} from './device_setup.js';
import {inventoryPanel} from './device_inventory.js';
import {deviceReadings,type ReadingScope} from './device_readings.js';
import {leaveRegionEditor} from './device_regions.js';
import {createReportEditor,showSavedReport,comparisonCards,type ReportEditor} from './report_view.js';
import {sources} from './sources_ui.js';
import {leaveConnectionInfo} from './connection_info.js';
import {developerMode,installModeSwitch} from './interface_mode.js';
import {changeLanguage} from './i18n.js';
import {checkAtOpen,displayDelivery,mountDelivery,retryPending,submitCatalog} from './catalog_delivery.js';
import {renderConfirmation,openConfirmation,closeConfirmation} from './confirmations.js';

type Focus = {type:'observation'; point:ObservationLink} | {type:'manual'; point:ManualLink};
function matchesRecord(r:NonNullable<Asset['records']>[number],p:ObservationLink){
  return r.id===p.id && String(r.revision)===String(p.revision) && r.day===p.day && r.metric===p.metric && r.unit===p.unit;
}
function matchesField(f:Form['fields'][number],p:ManualLink){
  return f.name===p.name && f.metric===p.metric && f.unit===p.unit && f.value===p.value;
}
function matchesSource(a:Asset,focus:Focus){
  if(focus.type==='manual'){
    const p=focus.point;
    return a.kind==='MANUAL' && !a.retracted && a.original===p.original && a.form?.day===p.day && a.form.offset===p.offset && a.form.fields.some(f=>matchesField(f,p));
  }
  const p=focus.point;
  return (!p.original_request||a.original===p.original_request) && a.records?.some(r=>matchesRecord(r,p));
}
function missingSource(){notify(t('这条分析记录已变化或暂时无法定位。请返回分析，重新选择该日期的记录。','This source record has changed or could not be found. Return to Analysis and select the record for that date again.'))}

export async function start(){
  const content=document.querySelector<HTMLElement>('#content')!, review=document.querySelector<HTMLElement>('#review')!;
  const lang=document.querySelector<HTMLButtonElement>('#ui-language')!,quit=document.querySelector<HTMLButtonElement>('#quit')!,keep=document.querySelector<HTMLButtonElement>('#keep-sync')!;
  let page='',screen='',renderToken=0,reviewId='',seenRevision='',initial=false,loading=false,space=false;
  let paging=0,kindFilter='',term='';let selectedAsset='',detailPage=0,seenSources='';
  const comparisonState:ComparisonState={};
  let fixtureWindow:{context:string;day:string;span?:number}|undefined;
  let comparisonContext:string|undefined;
  let receiptPair:string|undefined, jumpUntil:number|undefined;
  let displayedDay='', deviceSpan:DeviceRange=7, deviceOffset=0, analysisSequence=0;
  let reportEditor:ReportEditor|undefined,reportRow:string|undefined;
  let readings:ReadingScope|undefined;let cardScroll=0;
  let selection=0,selectedFocus:Focus|undefined,querySequence=0;
  let origin:{screen:string;brand:DevicePage;top:number;left:number;key:string}|undefined;
  const scrollBody=()=>document.querySelector<HTMLElement>('#workspace-body');
  let comparisonProof:{binding:string;expires:number;snapshot:string;revision:string}|undefined;
  // This key can invalidate a display. It cannot establish a source date or permission.
  const localWindow=()=>[localToday(),Intl.DateTimeFormat().resolvedOptions().timeZone,new Date().getTimezoneOffset()].join('|');
  let comparedWindow='',sampleContext:string|undefined;
  let inputLimit:number|undefined,pauseInputs:(()=>void)|undefined,pausedSequence=-1;
  // Exists only between a synthetic input click and its own result. No
  // permission is inferred from a dialog or from seeing the same ID again.
  type Attempt={context:string;operation:string;valid:()=>boolean;gate?:Gate;closed:boolean;sending:boolean;sent:boolean;ack?:boolean;poll?:View;declineRead?:'consistent'|'lost';declining?:boolean;until:number;interrupted?:boolean;fileRequest?:string;replyError?:string};
  let attempt:Attempt|undefined,receiptStatus:((lost?:boolean)=>void)|undefined;
  // A pause survives an unmounted card. It can only deny input, never answer a prompt.
  type Pause={context:string;op:string;reason:string;request?:string;grant?:string;foreground?:string;unseen:boolean;watch:boolean;key?:string;expired?:boolean;declined?:boolean};
  type ReceiptRefresh={held:Pause;original?:string;lookup?:boolean;revision?:string};
  let pause:Pause|undefined,shown:SleepSample|undefined;
  // Deny replay even if an old checked card returns after a clean refresh.
  const spentChecks=new Set<NonNullable<SleepSample['checked']>>();
  type Recheck={context:string;origin:HTMLElement;marker?:SleepSample['checked'];latest?:string;retryCheck?:(card:SleepSample,revision?:string)=>void;renew?:(card:SleepSample,revision?:string)=>void};
  let checking:Recheck|undefined;
  const older=(a?:string,b?:string)=>typeof a==='string'&&typeof b==='string'&&
    /^(0|[1-9]\d*)$/.test(a)&&/^(0|[1-9]\d*)$/.test(b)&&BigInt(a)<BigInt(b);
  const gateKey=(g:Gate)=>JSON.stringify([g.challenge,g.operation,g.request]);
  const declinedText=()=>t('本次确认已取消。','This confirmation was declined.');
  function pauseAttempt(a:Attempt){
    return pause??={context:a.context,op:a.operation,request:a.fileRequest,
      grant:a.sent&&!a.declining&&a.gate?.operation==='GRANT_START'&&a.gate.challenge?a.gate.request:undefined,
      unseen:!a.gate&&!!a.interrupted,
      key:a.gate&&gateKey(a.gate),watch:true,reason:performance.now()>=a.until?t('等待超时。','Wait timed out. '):
        a.sent?t('结果待核。','Outcome unknown. '):t('确认已关闭。','Confirmation closed. ')};
  }
  function observePause(v:View,key?:string){
    const p=pause,g=v.review;
    if(!p?.watch)return;
    // The local host serializes actions. Only the first idle result of this
    // uninterrupted challenge can settle the prompt. A reply alone cannot.
    if(v.environment!=='SYNTHETIC_TEST'||v.state.view_context!==p.context)p.watch=false;
    else if(g){
      if(!v.busy||!g.challenge||!g.request||g.operation!==p.op||g.summary?.offline_sleep_sample!==true||
          p.key&&p.key!==gateKey(g))p.watch=false;
      else p.key??=gateKey(g);
    }else if(!v.busy){
      // An error needs a read started for this challenge, not just a late delivery.
      if(v.error&&p.key&&key!==p.key)return;
      p.watch=false;
      p.expired=!!p.key&&v.error==='CONFIRMATION_EXPIRED';
    }
  }
  function receiptNotice(p:Pause,info?:SleepSample,focus=true){
    const {op,reason,request,unseen}=p;
    const card=content.querySelector<HTMLElement>('.sleep-sample');
    if(!card)return;
    const ids=Array.from(card.querySelectorAll<HTMLButtonElement>('[data-sample]:not(.primary)'));
    const note=dom('span',undefined,'form-error');
    note.id='receipt-status';note.dataset.sampleError='review';note.tabIndex=-1;note.setAttribute('role','status');
    const file=op==='SYNTHETIC_SLEEP_FILE'||!op;
    const row=card.querySelectorAll<HTMLElement>('.sleep-source')[file?0:1];
    if(!row)return;
    // Mounted IDs predate this attempt. Only a fresh file receipt can match
    // its save challenge. GRANT_START identifies a grant, never a sleep save.
    const target=file&&request&&info?.file===request&&info.foreground!==request?
      row.querySelector<HTMLButtonElement>('[data-sample=SAMPLE_FILE]:not(.primary)'):null;
    if(target){target.before(note);target.setAttribute('aria-describedby',note.id)}
    else row.append(note);
    const initial=last;
    receiptStatus=(lost=false)=>{
      if(!note.isConnected)return;
      const blocked=lost||loading||!free()||unseen&&!info&&last===initial||last.environment!=='SYNTHETIC_TEST'||last.state.view_context!==sampleContext;
      const active=ids.some(b=>b===document.activeElement);
      for(const b of ids)b.disabled=blocked;
      const message=p.expired?t('确认已过期。可重新进入分析。','Confirmation expired. Reopen Analysis.'):
        p.declined?declinedText():
        unseen&&!p.watch?t('确认结果不明。勿重发，可退出。','Confirmation unknown. Do not resend. You can quit.'):
        unseen?t('确认未完成。勿重发，请等待到期或退出。','Confirmation incomplete. Do not resend. Wait for expiry or quit.'):
        reason+(!op||op==='PROVIDER_CHECK'?
        t('检查不产生保存号。请勿重发，可退出。','Checks issue no save ID. Do not resend. You can quit.'):!file&&info?.foreground?
        blocked?t('暂不能核对所列原号，未证实与本次确认关联。勿重发，可退出。','ID check unavailable. Do not resend. You can quit.'):
        t('所列原号可查，未证实与本次确认关联。勿重发，可退出。','ID link unknown. Check ID or quit. Do not resend.'):
        !target?t('未核实本次保存号，勿重发，可退出。','Save ID unverified. Do not resend. You can quit.'):
        blocked?t('暂不能核号，勿重发。','Cannot verify yet. Do not resend.'):
          t('仅核对此保存号。','Verify only this save ID.'));
      const text=(file?'Oura':'WHOOP')+' · '+message;
      if(note.textContent!==text){note.textContent=text;note.setAttribute('aria-label',text)}
      if(blocked&&active)focusInView(note);
    };
    receiptStatus();
    if(focus)focusInView(note);
    row.querySelector('button')?.addEventListener('focus',()=>queueMicrotask(()=>showBesideFocus(note)));
  }
  // Suppress keyboard auto-repeat only for this exercise. A new explicit
  // Enter/Space remains available after a refusal and for receipt lookups.
  for(const node of [content,review])node.addEventListener('keydown',e=>{
    if(e.repeat&&(e.key==='Enter'||e.key===' ')&&e.target instanceof HTMLElement&&
        (e.target.closest('[data-sample]')||node===review&&attempt))e.preventDefault();
  },true);
  const sameGate=(a:Gate,b?:Gate)=>a.challenge===b?.challenge&&a.operation===b.operation&&a.request===b.request;
  function liveInput(a:Attempt,v:View){
    const card=v.state.analysis_cards?.sleep_sample;
    return attempt===a&&!a.closed&&performance.now()<a.until&&!v.error&&a.valid()&&v.environment==='SYNTHETIC_TEST'&&
      a.context===v.state.view_context&&inputLimit!==undefined&&Date.now()<inputLimit&&
      (!v.state.catalog_revision||v.state.catalog_revision===seenRevision)&&
      (!v.state.analysis_cards||!!card&&newInput(card)&&Number(card.input_until)*1000===inputLimit);
  }
  function retireInput(a:Attempt,withdraw=true){
    if(a.closed)return;
    a.closed=true;
    const g=a.gate;
    if(g&&reviewId===g.challenge){closeConfirmation(review);reviewId=''}
    // Only decline an outstanding challenge in its own context. Never
    // forward a response to a different view or retry an uncertain reply.
    if(withdraw&&performance.now()<a.until&&!last.error&&!a.sent&&g&&last.state.view_context===a.context&&sameGate(g,last.review)&&
        last.review?.summary?.offline_sleep_sample===true){
      a.sent=true;a.declining=true;
      void api.invoke('connect_review',{response:{challenge:g.challenge,operation:g.operation,
        request:g.request,decision:'decline'}}).catch(()=>{});
    }
    if(g||!withdraw)pauseAttempt(a);
    if(sampleContext===a.context&&last.state.view_context===a.context){
      pauseInputs?.();
      if(pause)receiptNotice(pause);
      // A late check must not focus the temporary heading of a replacement view.
      else if(!checking||checking.origin.isConnected)focusReceipt();
    }
  }
  function replyUnavailable(a:Attempt,g:Gate){
    if(attempt!==a||a.closed||reviewId!==g.challenge)return;
    if(!liveInput(a,last)||!sameGate(g,last.review)){retireInput(a);return}
    pauseAttempt(a);
    // A modal hides the page status from assistive technology. Keep the
    // uncertainty inside it. Closing this notice is not another reply.
    const checked=g.operation==='PROVIDER_CHECK';
    const message=dom('p',checked?
      t('未能核实检查回复。请勿重发，等待本次确认结束。','Check reply unverified. Do not resend. Wait for this confirmation to end.'):
      t('未能核实确认回复，保存结果待核。请勿重发。仅核对本次同来源保存号。',
        'Reply unverified. Save outcome unknown. Do not resend. Only verify this save ID from the same source.'));
    message.id='sample-reply-error';message.setAttribute('role','alert');message.setAttribute('aria-live','assertive');
    const dismiss=()=>{if(attempt===a&&!a.closed)retireInput(a)};
    const close=button(t('关闭提示','Close notice'),dismiss);
    close.setAttribute('aria-describedby',message.id);
    review.replaceChildren(dom('h3',t('确认回复待核','Verify reply')),message,close);
    openConfirmation(review,dismiss);
    close.scrollIntoView({block:'nearest'});
  }
  let expiryCheck:number|undefined;
  const spoken=dom('div',undefined,'sr-only cmp-announcement');
  spoken.setAttribute('role','status');
  spoken.setAttribute('aria-live','polite');
  spoken.setAttribute('aria-atomic','true');
  const comparingDetail=()=>screen==='detail'&&selectedFocus?.type==='observation'&&!!selectedFocus.point.trace;
  const stillBound=()=>!!comparisonProof&&Date.now()<comparisonProof.expires&&comparedWindow===localWindow();
  function stopWatching(){
    if(attempt&&!attempt.sent)retireInput(attempt);
    window.clearTimeout(expiryCheck);
    comparisonProof=undefined;receiptPair=undefined;jumpUntil=undefined;
    comparedWindow='';sampleContext=undefined;inputLimit=undefined;pauseInputs=undefined;receiptStatus=undefined;shown=undefined;
    spoken.textContent='';
  }
  function focusInView(target:HTMLElement|null){
    if(!target?.isConnected)return;
    target.focus({preventScroll:true});
    target.scrollIntoView({block:'nearest',inline:'nearest'});
  }
  function forgetComparison(){
    stopWatching();
    comparisonContext=undefined;
    fixtureWindow=undefined;
    rememberComparison(comparisonState,undefined,'');
  }
  async function returnToReceipts(neutral=false){
    // Leave synchronously, even when another read is holding the host.
    forgetComparison();
    // Watch this read even before dispatch. These keys only invalidate the
    // request. A late snapshot can otherwise restore last to its old context.
    sampleContext=last.state.view_context;
    comparedWindow=localWindow();
    if(!sampleContext){clearComparison('context');return}
    displayedDay='';seenRevision='';deviceOffset=0;
    const waiting=dom('p',t('正在读取原号卡…','Loading receipts…'));
    waiting.tabIndex=-1;waiting.setAttribute('role','status');
    content.replaceChildren(pageHeader(titles.analysis),waiting);
    focusInView(waiting);
    const expected=analysisSequence+1;
    await analysis(neutral?'neutral':true);
    if(screen!=='analysis'||analysisSequence!==expected||!content.querySelector('.sleep-sample'))return;
    if(neutral)focusSampleTitle();else focusReceipt();
  }
  const checkUnknown=()=>t('未能核实本次检查。检查不产生保存号。','This check could not be verified. Checks issue no save ID.');
  function focusSampleTitle(){
    // Returning from a failed check must not arm either source's action on Enter.
    const heading=content.querySelector<HTMLElement>('.sleep-sample h3');
    if(heading&&document.activeElement===document.body){heading.tabIndex=-1;focusInView(heading)}
  }
  // Preserve a deliberate focus move. When a source's previous control has
  // gone away, the neutral heading and its explanation must fit together.
  function showBesideFocus(note:HTMLElement){
    const button=document.activeElement,body=document.querySelector<HTMLElement>('#workspace-body');
    if(!note.isConnected||!body||!window.matchMedia('(max-width: 520px)').matches||
        !(button instanceof HTMLButtonElement)||!button.matches('[data-sample]')||button.matches(':active')||
        button.closest('.sleep-sample')!==note.closest('.sleep-sample'))return;
    const b=button.getBoundingClientRect(),r=note.getBoundingClientRect(),a=body.getBoundingClientRect();
    const top=Math.min(b.top,r.top)-6,end=Math.max(b.bottom,r.bottom)+6;
    if(end-top>a.height)return;
    if(end>a.bottom)body.scrollTop+=Math.ceil(end-a.bottom);
    else if(top<a.top)body.scrollTop+=Math.floor(top-a.top);
  }
  function revealCheckIssue(note:HTMLElement,source:string){
    if(!note.isConnected||!window.matchMedia('(max-width: 520px)').matches)return;
    const body=document.querySelector<HTMLElement>('#workspace-body');
    const heading=content.querySelector<HTMLElement>('.sleep-sample h3');
    if(!body||!heading)return;
    if(document.activeElement===heading&&note.parentElement!==heading.parentElement){
      const line=dom('p');
      note.textContent=source+' · '+note.textContent;
      line.append(note);
      heading.after(line);
    }else if(body.contains(document.activeElement)&&document.activeElement!==heading){
      const chosen=document.activeElement?.closest('.sleep-source');
      if(!chosen||!chosen.closest('.sleep-sample')?.contains(note))return;
      if(!chosen.contains(note)){
        if(!note.textContent?.includes(source))note.textContent=source+' · '+note.textContent;
        chosen.after(note);
      }
      queueMicrotask(()=>showBesideFocus(note));
      return;
    }
    // Scroll only the content pane, never the actively selected navigation.
    const area=body.getBoundingClientRect(),issue=note.getBoundingClientRect();
    if(issue.top<area.top||issue.height>area.height)body.scrollTop+=Math.floor(issue.top-area.top);
    else if(issue.bottom>area.bottom)body.scrollTop+=Math.ceil(issue.bottom-area.bottom);
  }
  function clearComparison(reason?:'pair'|'read'|'context'|'check',error?:unknown){
    const visible=screen==='analysis'||comparingDetail(),sample=!!sampleContext||reason==='context';
    forgetComparison();
    if(!visible)return;
    // Do not let the midnight/revision poll immediately replace the safe focus
    // target, or a response started before invalidation republish the old view.
    ++analysisSequence;++selection;
    displayedDay='';seenRevision='';
    origin=undefined;selectedFocus=undefined;selectedAsset='';
    setRoute('analysis');page='analysis';
    history.replaceState(null,'','#analysis');
    document.body.dataset.page='analysis';
    const retry=button(reason==='check'?t('返回样本卡','Return to samples'):
      sample?t('回到今天 · 原号卡','Return to receipts'):t('重新读取分析','Reload analysis'),async()=>{
      if(!retry.isConnected)return;
      if(sample)return returnToReceipts(reason==='check');
      await navigate('analysis');
      if(screen==='analysis')focusReceipt();
    },'cmp-safe');
    const notice=reason==='check'?dom('p',checkUnknown()+t('可返回样本卡查看当前状态。',' Return to samples to check the current state.')):
      reason==='context'?dom('p',t('当前视图已变化或暂时无法核实。请重新读取原号卡。','The view has changed or cannot be verified. Reload receipts.')):
      reason==='pair'?pairEvidenceNotice():dom('p',sample?
      reason==='read'?t('未能读取或核对原记录。请回到原号卡，再打开横评重试。','Could not read or verify the source. Return to receipts and reopen the comparison to retry.'):
        t('暂时无法核实横评依据。请回到原号卡重新核对。','Comparison evidence unavailable. Return to receipts to check again.'):
      t('本人依据或当前空间已变化。请重新读取。','The binding or space changed. Reload to check again.'));
    if(sample&&(reason==='read'||reason==='check')){
      notice.setAttribute('role','status');
      if(error&&reason!=='check')notice.append(dom('small',' '+describeError(error)));
    }
    content.replaceChildren(pageHeader(titles.analysis),notice,retry);
    if(reason!=='check'||document.activeElement===document.body)focusInView(reason==='pair'?notice:retry);
  }
  function focusReceipt(){
    const target=content.querySelector<HTMLElement>('#receipt-status')??content.querySelector<HTMLElement>('[data-sample]:not(.primary)')??
      content.querySelector<HTMLElement>('[data-sample],.cmp-safe,.cmp-none,.cmp-jump,button,h2');
    if(target){
      if(target.tagName==='H2')target.tabIndex=-1;
      focusInView(target);
    }
  }
  function withdrawJump(){
    receiptPair=undefined;jumpUntil=undefined;
    const jump=content.querySelector<HTMLElement>('.cmp-jump');
    if(!jump)return;
    const focused=jump===document.activeElement;
    const note=pairEvidenceNotice();
    jump.replaceWith(note);
    if(focused)focusInView(note);
  }
  function checkExpiry(){
    window.clearTimeout(expiryCheck);
    if(!comparedWindow)return;
    if(comparedWindow!==localWindow()||comparisonProof&&!stillBound()){
      clearComparison();return;
    }
    if(jumpUntil!==undefined&&Date.now()>=jumpUntil){
      if(fixtureWindow){clearComparison('pair');return}
      withdrawJump();
    }
    // Expiry of new input cannot invalidate a separately eligible historical
    // comparison. Only refresh the input controls on the receipt screen.
    if(inputLimit!==undefined&&Date.now()>=inputLimit){
      if(attempt&&!attempt.sent)retireInput(attempt);
      inputLimit=undefined;
      if(screen==='analysis'&&content.querySelector('[data-sample].primary')){
        for(const b of Array.from(content.querySelectorAll<HTMLButtonElement>('[data-sample].primary')))b.disabled=true;
        const n=++analysisSequence;
        void analysis().then(()=>{if(screen==='analysis'&&analysisSequence===n+1)focusReceipt()}).catch(showError);
      }
    }
    const due=comparisonProof?.expires??(jumpUntil===undefined?inputLimit:Math.min(jumpUntil,inputLimit??Infinity));
    if(due!==undefined)expiryCheck=window.setTimeout(checkExpiry,Math.min(2_000_000_000,due-Date.now()));
  }
  function watchComparison(view:Comparison|undefined,info:SleepSample|undefined,context:string|undefined){
    window.clearTimeout(expiryCheck);
    comparisonProof=view&&boundComparison(view)?{binding:view.binding!,expires:Date.parse(view.expires_at!),
      snapshot:view.snapshot,revision:view.revision}:undefined;
    if(!comparisonProof)spoken.textContent='';
    comparedWindow=comparisonProof||info?localWindow():'';
    sampleContext=info?context:undefined;
    receiptPair=pairKey(info);
    jumpUntil=receiptPair&&info?.pair_until?Date.parse(info.pair_until):undefined;
    pauseInputs=undefined;receiptStatus=undefined;shown=info;
    inputLimit=info&&!pause&&!fixtureWindow&&newInput(info)?Number(info.input_until)*1000:undefined;
    checkExpiry();
  }
  // Do not let a browser history snapshot redisplay a cached personal view.
  window.addEventListener('pagehide',()=>{if(comparisonContext||sampleContext||fixtureWindow)clearComparison()});
  window.addEventListener('pageshow',checkExpiry);
  window.addEventListener('focus',checkExpiry);
  document.addEventListener('visibilitychange',checkExpiry);
  function comparisonPosition(){
    const root=content.querySelector<HTMLElement>('.device-comparison');
    if(!root)return;
    const focused=document.activeElement;
    const key=focused instanceof HTMLElement&&root.contains(focused)?focused:undefined;
    return {day:key?.dataset.day,metric:key?.dataset.metric,link:key?.dataset.returnKey,
      basis:!!key?.closest('.cmp-basis'),range:key?.id==='device-chart-range',
      left:root.querySelector('.cmp-scroll')?.scrollLeft,top:scrollBody()?.scrollTop};
  }
  function restoreComparison(position:ReturnType<typeof comparisonPosition>){
    const root=content.querySelector<HTMLElement>('.device-comparison');
    if(!root||!position)return;
    const {day,metric,link,basis,range,left,top}=position;
    const selected=root.querySelector<HTMLElement>('.cmp-day[aria-pressed=true]');
    let target=Array.from(root.querySelectorAll<HTMLElement>('button,select,summary')).find(b=>
      (day&&b.dataset.day===day)||(metric&&b.dataset.metric===metric)||(link&&b.dataset.returnKey===link)
      ||(range&&b.id==='device-chart-range')||(basis&&b.tagName==='SUMMARY'));
    if(link&&!target)target=selected??undefined;
    if(top!==undefined)scrollBody()?.scrollTo({top});
    if(left!==undefined)root.querySelector('.cmp-scroll')?.scrollTo({left});
    target?.focus({preventScroll:true});
  }
  function announceComparison(){
    const change=content.querySelector<HTMLElement>('.cmp-change');
    const leader=content.querySelector<HTMLElement>('.cmp-leader');
    if(!change||!leader||!stillBound()){spoken.textContent='';return}
    const msg=[...Array.from(change.children),...Array.from(leader.children)]
      .map(el=>el.textContent).join('，');
    if(spoken.textContent!==msg)spoken.textContent=msg;
  }
  let opening=false,checkedAtOpen=false,requestedRoute=location.hash.slice(1).split('/')[0],emptyKey='';
  const lookupOriginal=async(id:string)=>{
    if(!space || navigationBusy(last))throw Error('HOST_BUSY');
    await detail(id);
    if(screen!=='detail'||selectedAsset!==id)throw Error('LOCAL_SAVE_NOT_FOUND');
  };
  await installJointAcceptance(lookupOriginal,()=>space && !navigationBusy(last));
  const titles:Record<string,string>={analysis:t('分析','Analysis'),data:t('数据','Data'),sources:t('数源','Sources')};
  const mode=document.querySelector<HTMLButtonElement>('#ui-mode')!;
  const renderTheme=await installTheme(document.querySelector<HTMLElement>('#ui-theme')!);
  const renderEdition=await installModeSwitch(mode, async()=>{
    notify('');displayDelivery();
    if(!space){emptySpace();return}
    if(screen==='report')reportEditor?.render();
    else if(screen==='sources')showSources();
    else if(screen==='analysis')await analysis();
    else if(screen==='data')await directory();
    else if(screen==='detail')await detail(selectedAsset,detailPage,selectedFocus);
  });
  document.documentElement.lang=english?'en':'zh-CN';document.title='PTDS';
  let switchingLanguage=false;
  lang.disabled=false;lang.textContent=english?'中文':'English';
  lang.onclick=async()=>{
    if(switchingLanguage||lang.disabled)return;
    switchingLanguage=true;
    lang.disabled=true;
    const next=english?'zh':'en';
    try{
      await api.invoke('ui_language',{language:next});
      // Read views keep their navigation state in this window, including the caller
      // of a record and the selected chart revision. A language change is read-only.
      if(space && !['analysis','data','detail','sources','report'].includes(screen)){
        location.reload();
        return;
      }
      changeLanguage(next);
      titles.analysis=t('分析','Analysis');
      titles.data=t('数据','Data');
      titles.sources=t('数源','Sources');
      for(const item of Array.from(document.querySelectorAll<HTMLElement>('nav button'))){
        const name=item.dataset.page;
        if(name && Object.hasOwn(titles,name))item.textContent=titles[name];
      }
      renderEdition();renderTheme();
      lang.textContent=english?'中文':'English';
      quit.textContent=t('退出','Quit');
      keep.textContent=t('后台','Run in background');
      background(last);
      notify('');
      displayDelivery();
      if(!space){emptySpace();return}
      if(screen==='detail'){
        const expanded=content.querySelector('[aria-controls="asset-receipt"]')?.getAttribute('aria-expanded')==='true';
        const original=selectedAsset;
        await detail(original,detailPage,selectedFocus);
        if(expanded && screen==='detail' && selectedAsset===original){
          const receipt=content.querySelector<HTMLElement>('#asset-receipt');
          if(receipt){
            receipt.hidden=false;
            content.querySelector('[aria-controls="asset-receipt"]')?.setAttribute('aria-expanded','true');
          }
        }
      }else if(screen==='report'){
        reportEditor?.render();
      }else if(screen==='data'){
        await directory();
      }else if(screen==='analysis'){
        await analysis();
      }else{
        showSources();
      }
    }catch(e){showError(e)}
    finally{
      switchingLanguage=false;
      lang.disabled=navigationBusy(last);
    }
  };
  quit.textContent=t('退出','Quit');keep.textContent=t('后台','Run in background');
  const why=document.querySelector<HTMLElement>('#background-reason')!;
  function background(v?:View){
    const active=Boolean(v?.state.standing?.enabled||v?.state.whoop_standing?.enabled||v?.state.garmin_background);
    const allowed=Boolean(v?.background_capable&&active);
    keep.disabled=!allowed;
    const reason=allowed?'':!v||v.state.state==='OPENING_SPACE'?t('正在读取同步状态。','Checking sync status…'):
      v.state.state==='HOST_UNAVAILABLE'?t('本地数据服务未连接，后台同步暂不可用。','Background sync is unavailable while the local data service is disconnected.'):
      !active?t('暂无后台持续接入的数据。','No sources are set to sync in the background.'):
      t('此版本暂不支持后台同步。','Background sync is unavailable in this version.');
    if(why.textContent!==reason)why.textContent=reason;
    why.hidden=allowed;
    keep.title=reason||t('关闭窗口，继续已开启的同步。','Close the window and keep syncing.');
  }
  background();
  const quitApp=()=>api.invoke<void>('catalog_quit',{keepSync:false});
  quit.onclick=()=>void quitApp().catch(showError);
  keep.onclick=()=>void api.invoke('catalog_quit',{keepSync:true}).catch(showError);
  for(const b of Array.from(document.querySelectorAll<HTMLButtonElement>('nav button'))){
    const target=b.dataset.page!;b.textContent=titles[target];b.onclick=()=>{
      requestedRoute=target;
      leaveRegionEditor();setDevicePage('overview');origin=undefined;readings=undefined;
      if(target==='data'){kindFilter='';term='';paging=0}
      if(initial&&!opening)void navigate(target).catch(showError);
    };
  }
  function setRoute(s:string){
    if(screen!==s)document.querySelector<HTMLElement>('#workspace-body')?.scrollTo({top:0});
    if(screen==='report'&&s!=='report'){reportEditor?.dispose();reportEditor=undefined}
    if(s!=='detail'){
      reportRow=undefined;
      if(comparingDetail()){selectedFocus=undefined;selectedAsset=''}
    }
    if(s!=='analysis')spoken.textContent='';
    screen=s;renderToken++;clearOriginal();displayDelivery();
  }
  async function navigate(next:string){
    ++selection;
    if(last.offline_rehearsal||!Object.hasOwn(titles,next))next='analysis';
    if(page==='sources'&&next!=='sources')leaveConnectionInfo();
    page=next;setRoute(next);location.hash=next;document.body.dataset.page=next;
    for(const b of Array.from(document.querySelectorAll<HTMLElement>('nav button')))b.classList.toggle('active',b.dataset.page===next);
    if(!space){emptySpace();return}
    notify('');
    if(next==='data'||next==='analysis')content.replaceChildren(pageHeader(titles[next]),dom('p',t('正在读取数据…','Loading data…')));
    if(next==='analysis')await analysis();else if(next==='data')await directory();else showSources();
  }
  let openingTarget='';
  async function enterSpace(name:string,target:string){
    if(openingTarget)return;
    openingTarget=target;
    const progress=t('正在打开','Opening ')+target+'…';
    const buttons=content.querySelectorAll<HTMLButtonElement>('[data-open-space]');
    buttons.forEach(b=>b.disabled=true);
    notify(progress);
    try{
      const state=await action(name);
      if(state.catalog_revision||state.allowed_actions?.includes('HISTORY')){
        space=true;notify('');await openReadySpace();
      }
    }finally{
      openingTarget='';
      if(!space){notify('');emptySpace();}
    }
  }
  function enterButton(label:string,name:string,target:string){
    const b=button(label,()=>enterSpace(name,target),'primary');
    b.disabled=Boolean(openingTarget);b.dataset.openSpace=target;return b;
  }
  function emptySpace(){
    stopWatching();
    fixtureWindow=undefined;
    comparisonContext=undefined;
    rememberComparison(comparisonState,undefined,'');
    if(last.state.state==='SPACE_NOT_CREATED')resetDeviceView();
    emptyKey=JSON.stringify([last.state.state,last.state.allowed_actions,last.error]);
    const c=card(t('密态数据空间','Encrypted data space'));
    if(last.state.allowed_actions?.includes('CREATE'))c.append(dom('p',t('创建空间后，你可以在这里保存文件、设备记录和手工填报。','Create a space to keep your files, device records and manual entries on this Mac.')),button(t('创建密态数据空间','Create encrypted data space'),async()=>{
      const outcome=await action('CREATE');
      if(outcome.catalog_revision||outcome.allowed_actions?.includes('HISTORY')){space=true;await openReadySpace()}else emptySpace();
    },'primary'));
    else if(last.state.state==='PERSONAL_NODE_CHOICE'){
      c.append(dom('p',t('这台 Mac 有两个已有空间。选择日常使用和本人验收共用的正式空间。另一处历史资料可在归集前核对。','Choose the existing space to use for everyday work and acceptance. The other space remains available for reconciliation.')),
        enterButton(t('使用原产品空间','Use existing product space'),'OPEN_STANDARD_NODE',t('原产品空间','the existing product space')),
        enterButton(t('使用原验收空间','Use former acceptance space'),'OPEN_070_NODE',t('原验收空间','the former acceptance space')));
    }else if(last.state.allowed_actions?.includes('RETRY_SPACE')){
      const message=last.error==='SPACE_BUSY'?t('旧窗口正在使用这个空间。可以返回旧窗口，或退出旧窗口后重试。','This space is open in another PTDS window. Return to it, or quit it and retry here.'):
        last.error==='PERSONAL_NODE_CREDENTIAL_MISSING'?t('原空间的凭据暂不可用。请解锁或恢复原钥匙串后重试。','The existing space credentials are unavailable. Unlock or restore the original keychain and retry.'):
        last.error==='CONFIGURATION_SPACE_UNVERIFIED'?t('已有空间的格式暂时无法核实。请检查原空间和配置，再在此重试。','The existing space format could not be verified. Check the original space and its settings, then retry here.'):
        last.error==='CONFIGURATION_HEALTH_BASE_PINNED'?t('这个空间需要原来的接入配置。恢复原配置后可在此重试。','This space requires its original connection settings. Restore them and retry here.'):
        t('已有空间暂时无法打开。请确认原目录可用后重试。','The existing space could not be opened. Check its original location and retry.');
      c.append(dom('p',message),enterButton(t('重新打开原空间','Retry existing space'),'RETRY_SPACE',t('已有正式空间','the existing space')));
    }else if(last.state.state==='CONFIGURATION_REQUIRED'){
      c.append(dom('p',t('接入前请核对发行方提供的连接配置。','Review the connection settings supplied by the publisher before connecting.')));
      if(last.state.allowed_actions?.includes('CONFIGURE'))c.append(button(t('核对并安装接入配置','Review and install connection settings'),()=>action('CONFIGURE').then(()=>{}),'primary'));
    }
    else if(last.state.state==='HOST_UNAVAILABLE'){
      c.append(dom('p',t('暂时无法打开密态数据空间。请退出 PTDS，再从 Finder 重新打开。','Your encrypted data space could not be opened. Quit PTDS, then reopen it from Finder.')),
        button(t('退出 PTDS','Quit PTDS'),quitApp,'primary'));
    }
    else if(last.error)c.append(dom('p',t('当前无法打开本地空间。','The local space could not be opened.')),button(t('重试','Retry'),async()=>{await snap();await navigate(page||'sources')}));
    else c.append(dom('p',t('正在打开当前空间。','Opening the current space.')));
    if(page==='sources' && last.state.state==='SPACE_NOT_CREATED'){
      const area=dom('section');
      const go=(next:DevicePage)=>{setDevicePage(next);emptySpace()};
      const route=devicePage();
      if(route==='brands'){renderPicker(area,go,false)}
      else if(route==='overview'){
        const devices=card(t('设备','Devices'));devices.append(button(t('接入','Connect'),()=>go('brands'),'primary'));area.append(devices);
      }else{
        area.append(pageHeader(brandLabel(route),()=>go('brands')));
        if(route==='OURA')area.append(dom('p',t('第一次使用戒指？先在手机上的 Oura App 配对并同步戒指。','New ring? Pair and sync it in the Oura app on your phone.')));
        area.append(dom('p',route==='SOMA'?
          t('在此 Mac 上准备本地空间后即可查看腕带配对条件。','Prepare a local space on this Mac to see wristband pairing options.'):
          t('请先在此 Mac 配置或创建本地空间，再查看此品牌的连接条件。','Set up your local space on this Mac to see the connection options for this brand.')));
      }
      if(route!=='brands'&&route!=='overview')area.append(inventoryPanel(route));
      content.replaceChildren(area,c);
    }else{content.replaceChildren(c)}
  }
  function sourceKey(v:View){
    const s=v.state;
    if(devicePage()==='EIGHT_SLEEP')return 'EIGHT_SLEEP';
    if(devicePage()==='GARMIN'){
      // The personal card reads its own state. An Oura/WHOOP poll must not replace
      // its controls while someone is entering a year or reading a disclosure.
      const devices=['garmin-cn','garmin-global','garmin-demo'];
      return JSON.stringify(['GARMIN',...devices.map(id=>[s.device_connections?.[id]??null,s.device_activity?.[id]??null])]);
    }
    return JSON.stringify([s.view_context,s.state,s.catalog_revision,s.allowed_actions,s.connected,s.device_activity,s.providers,s.connector_activity,s.single_batch,s.whoop_sleep,s.standing,s.whoop_standing,s.whoop_local,s.read_errors?.whoop_sleep,v.file_imports, v.bundled_csv])}
  function showSources(){drawSources();}
  function drawSources(afterSetup?:(form:HTMLElement)=>void){setRoute('sources');sources(content,()=>{setRoute('files');filesPage(content,detail,showSources)},()=>{setRoute('manual');manualForm(content,detail,showSources)},async (brand,unit)=>{
    cardScroll=scrollBody()?.scrollTop??0;readings={brand,unit};paging=0;await navigate('data');
  },detail,()=>reportForm(),()=>{seenSources=sourceKey(last);},afterSetup)}
  function reportForm(a?:Asset){
    setRoute('report');
    reportEditor=createReportEditor(content,a?()=>showDetail(a):showSources,detail,a);reportEditor.render();
  }
  async function openReading(focus:Focus,field?:{offset:number;path:string}){
    const token=renderToken, brand=devicePage();
    const context=last.state.view_context;
    const request=++selection, current=()=>token===renderToken && request===selection && (screen!=='sources'||brand===devicePage());
    if(focus.type==='observation'&&focus.point.trace){
      const trace=focus.point.trace,seq=analysisSequence,fromDetail=comparingDetail();
      const valid=()=>current()&&!!context&&last.state.view_context===context&&seq===analysisSequence&&
        (fromDetail||trace.current?.()===true)&&stillBound();
      const read=async(name:string,query:Record<string,unknown>)=>{
        const response=await passiveRead(name,query,valid,()=>true);
        if(valid()&&response?.catalog_revision===trace.revision)return response;
      };
      const confirmed=async()=>{
        const response=await read('CATALOG_ANALYSIS',{display_day:trace.until,span:trace.span,offset:deviceOffset});
        const found=response?.analysis_cards?.device_comparison;
        return found?.snapshot===trace.snapshot&&found.binding===comparisonProof?.binding;
      };
      const changed=async()=>{
        if(!valid())return;
        if(trace.csv||trace.foreground){clearComparison('read');return}
        if(comparingDetail())await returnFromDetail();else await analysis();
        missingSource();
      };
      try{
        if(!await confirmed())return changed();
        const located=await locateSource(trace,{
          csv:async(original,bytes)=>originalBytes(original,true,bytes,valid),
          point:async(observation,revision)=>(await read('CATALOG_POINT',{observation,revision}))?.asset,
          detail:async(original,offset)=>(await read('CATALOG_DETAIL',{original,offset}))?.asset,
          fields:async(original,offset)=>(await read('CATALOG_SOURCE_FIELDS',{original,offset}))?.source_fields
        });
        if(!valid())return;
        if(!located||!matchesSource(located.asset,focus)||!await confirmed())return changed();
        if(!valid())return;
        rememberOrigin(trace.returnKey);
        showComparisonDetail(focus,located,field);
      }catch(e){
        if(valid()){
          if(trace.csv||trace.foreground)clearComparison('read',e);
          else {clearComparison();showError(e)}
        }
      }
      return;
    }
    const state=focus.type==='manual'
      ?await action('CATALOG_DETAIL',{original:focus.point.original,offset:0})
      :await action('CATALOG_POINT',{observation:focus.point.id,revision:String(focus.point.revision)});
    if(!current())return;
    let asset=state.asset;
    while(asset && focus.type==='observation' && !matchesSource(asset,focus) && asset.more){
      const original=asset.original,offset=(asset.offset??0)+50;
      const next=await action('CATALOG_DETAIL',{original,offset});
      if(!current())return;
      asset=next.asset?.original===original && next.asset?.offset===offset?next.asset:undefined;
    }
    if(!asset || !matchesSource(asset,focus)){missingSource();return}
    rememberOrigin(analysisKey(focus));showDetail(asset,focus);
  }
  async function analysis(returning:boolean|'neutral'=false,declinedSource?:string,refresh?:ReceiptRefresh,recheck?:Recheck){
    ++selection;
    const token=renderToken,seq=++analysisSequence,context=last.state.view_context,windowKey=localWindow();
    const waiting=pause?.watch?pause:undefined;
    const leftCheck=!recheck&&checking&&checking.context===context&&!checking.origin.isConnected;
    if(recheck)checking=recheck;
    const current=()=>token===renderToken && seq===analysisSequence && last.state.view_context===context;
    try{
      if(!await waitForRead(current))return;
      if(fixtureWindow?.context!==context)fixtureWindow=undefined;
      const today=localToday(),day=fixtureWindow?.day??today;
      const span=fixtureWindow?.span??deviceSpan;
      const s=await action('CATALOG_ANALYSIS',{display_day:day,span,offset:deviceOffset});
      if(!current())return;
      if(recheck&&(!s.analysis_cards?.sleep_sample||older(s.catalog_revision,recheck.latest))){
        clearComparison('check');return;
      }
      if(!s.analysis_cards||returning==='neutral'&&!s.analysis_cards.sleep_sample)throw Error('STALE');
      let cards=s.analysis_cards;
      const info=cards.sleep_sample&&pausedSequence===seq?{...cards.sleep_sample,new_input:false}:cards.sleep_sample;
      if((info||cards.device_comparison||fixtureWindow)&&windowKey!==localWindow()){
        clearComparison();return;
      }
      if(info&&bothSaved(info)&&(!pairKey(info)||cards.device_comparison_unavailable||
          cards.device_comparison_fixture_day!==info.until||cards.device_comparison_fixture_span!==7||
          fixtureWindow&&(!cards.device_comparison||receiptPair!==pairKey(info)||
            cards.device_comparison.binding!==info.pair_binding||cards.device_comparison.expires_at!==info.pair_until))){
        fixtureWindow=undefined;
        cards={...cards,device_comparison:undefined,
          device_comparison_unavailable:cards.device_comparison_unavailable??'PAIR_EVIDENCE',
          device_comparison_fixture_day:undefined,device_comparison_fixture_span:undefined};
      }
      if(info&&!bothSaved(info)){
        // Do not offer a pairing even if an older host also sent a stale jump.
        fixtureWindow=undefined;
        cards={...cards,device_comparison:undefined,device_comparison_unavailable:undefined,
          device_comparison_fixture_day:undefined,device_comparison_fixture_span:undefined};
      }
      displayedDay=today;seenRevision=s.catalog_revision??'';
      const view=cards.device_comparison_unavailable?undefined:cards.device_comparison;
      if(view&&(!context||view.revision!==seenRevision||view.until!==day||view.panels.some(p=>p.rows.length!==span))){
        throw Error('STALE');
      }
      if(view&&(info&&!boundComparison(view)||boundComparison(view)&&Date.now()>=Date.parse(view.expires_at!))){
        clearComparison();return;
      }
      const sameWindow=comparisonState.scope&&comparisonContext===context&&
        view?.binding===comparisonProof?.binding&&view?.until===day&&
        content.querySelectorAll('.cmp-day').length===span;
      const position=sameWindow?comparisonPosition():undefined;
      comparisonContext=view?context:undefined;
      rememberComparison(comparisonState,view,context??'');
      if(info&&!fixtureWindow&&last.state===s&&!('sample_request' in s))recheck?.retryCheck?.(info,s.catalog_revision);
      const held=pause?.context===context?pause:undefined;
      const id=held?.request;
      // Only the matching action or explicit lookup may supply the receipt.
      // A later card with an unrelated historical save cannot resolve this wait.
      const committed=held&&held===refresh?.held&&info&&!info.checked&&info.file!==info.foreground&&
        (id?info.file===id&&info.file_state==='COMMITTED':
          last.offline_rehearsal&&held.op==='GRANT_START'&&refresh.original&&refresh.original===info.foreground&&
          info.foreground_state==='COMMITTED'&&refresh.revision===s.catalog_revision&&
          (!refresh.lookup||info.queried===refresh.original&&info.verified===refresh.original));
      // Expiry and a confirmed decline both consume the check.
      const reset=info&&(held?.expired||held?.declined&&newInput(info))&&!(held.op==='SYNTHETIC_SLEEP_FILE'&&info.checked==='OURA_EXPORT'||
        held.op==='GRANT_START'&&info.checked==='WHOOP');
      if(committed||reset||id&&info?.file===id&&info.foreground!==id&&info.queried===id&&
          ['COMMITTED','FAILED','CANCELLED','UNCHANGED'].includes(info.file_state??''))pause=undefined;
      const refocus=!!held&&!!content.querySelector('#receipt-status:focus');
      // The user may have moved to the other source while either read was pending.
      const choice=recheck?.origin.querySelector<HTMLButtonElement>('[data-sample]:focus');
      const fileChoice=choice?.dataset.sample==='SAMPLE_FILE';
      const chosenSource=fileChoice?'OURA_EXPORT':'WHOOP';
      const focusedId=fileChoice?shown?.file:shown?.foreground;
      watchComparison(view,info,context);
      if(!current())return;
      const controls={
        comparisonState,
        fixture:context?{selected:!!fixtureWindow,change:async(next?:string)=>{
          if(!current()||next&&next!==cards?.device_comparison_fixture_day)return;
          if(!next&&info)return returnToReceipts();
          if(next&&info&&(!receiptPair||pairKey(info)!==receiptPair||windowKey!==localWindow())){
            withdrawJump();return;
          }
          fixtureWindow=next?{context,day:next,span:cards?.device_comparison_fixture_span}:undefined;deviceOffset=0;
          const expected=analysisSequence+1;
          await analysis();
          if(screen!=='analysis'||analysisSequence!==expected)return;
          focusInView(content.querySelector<HTMLElement>('.cmp-none')??
            content.querySelector<HTMLElement>('.cmp-jump'));
        }}:undefined,
        span:deviceSpan,offset:deviceOffset,
        choose:async(n:DeviceRange)=>{
          deviceSpan=n;deviceOffset=0;
          const next=analysisSequence+1;
          await analysis();
          if(screen==='analysis'&&next===analysisSequence)document.getElementById('device-chart-range')?.focus({preventScroll:true});
        },
        turn:async(n:number)=>{deviceOffset=n;await analysis();if(screen==='analysis')document.getElementById('device-chart-range')?.scrollIntoView({block:'nearest'});},
        receipts:(brand:string,origin:string,metric:string,day:string,plotted:boolean,zero:boolean)=>showDayReceipts(content,brand,origin,metric,day,plotted,zero,analysis,lookupOriginal),
        retry:analysis
      };
      analysisCards(content,cards,p=>openReading({type:'manual',point:p}),p=>openReading({type:'observation',point:p}),controls);
      if(info&&!fixtureWindow){
        recheck?.renew?.(info,s.catalog_revision);
        const run=async(op:string,request?:string)=>{
          if(!current())return;
          if(loading||!free()){
            if(request)notify(describeError('HOST_BUSY'));
            return;
          }
          if(windowKey!==localWindow()){clearComparison();return}
          if(!request&&(pause||inputLimit===undefined||!newInput(info))){pauseInputs?.();return}
          if(request&&pause)pause.watch=false;
          if(!context)return;
          const source=op.startsWith('SAMPLE_FILE_')?'OURA_EXPORT':'WHOOP';
          const selector='[data-sample="'+op.slice(0,op.lastIndexOf('_'))+'"]';
          const check:Recheck|undefined=op.endsWith('_CHECK')?{context,origin:widget,marker:sample.checked,latest:s.catalog_revision}:undefined;
          if(check){
            checking=check;
            const button=widget.querySelector<HTMLElement>(selector);
            const prior=button?.parentElement?.querySelector('#sample-error');
            if(prior){prior.remove();button?.removeAttribute('aria-describedby')}
            if(button){
              const wait=dom('span',source==='OURA_EXPORT'?t('正在检查 Oura，请稍候。','Checking Oura. Please wait.'):
                t('正在等待 WHOOP 检查确认，请稍候。','Waiting for WHOOP check confirmation.'));
              wait.id='sample-progress';wait.tabIndex=-1;wait.setAttribute('role','status');button.before(wait);
              if(document.activeElement===document.body)focusInView(wait);
            }
            // The host takes its single prior check even when switching sources.
            if(sample.checked)spentChecks.add(sample.checked);
          }
          if(!request){
            if(!check&&spentChecks.has(source)){pauseInputs?.();return}
            spentChecks.add(source);
          }
          const input:Attempt|undefined=request?undefined:{
            context,operation:op==='SAMPLE_FILE_SAVE'?'SYNTHETIC_SLEEP_FILE':
              op==='SAMPLE_WHOOP_SAVE'?'GRANT_START':op==='SAMPLE_WHOOP_CHECK'?'PROVIDER_CHECK':'',
            valid:()=>current()&&screen==='analysis'&&windowKey===localWindow()&&newInput(info),
            closed:false,sending:false,sent:false,until:performance.now()+135000
          };
          const before=last;
          attempt=input;
          loading=true;
          if(request&&pause)receiptStatus?.();
          let failure:unknown,declined=false;
          // Cap this view's wait, independently of the host's challenge deadline.
          const timer=input&&window.setTimeout(()=>{
            if(attempt===input&&(!input.sent||!free()))retireInput(input,false);
          },135000);
          let refresh:ReceiptRefresh|undefined,conflict=false,explanation='';
          try{
            const result=await action(op,request?{request}:{});
            // Only this check's immediate, matching analysis may retire the veto.
            const rev=result.catalog_revision;
            if(op==='SAMPLE_WHOOP_CHECK'&&input?.sent&&!input.closed&&!input.declining&&!input.ack)
              pauseAttempt(input);
            // retain_local can echo the card that was visible before the user switched.
            // Absence is normal. A newly contradictory check cannot be cured by a later card.
            const echo=result.analysis_cards?.sleep_sample;
            if(check&&echo?.checked&&echo.checked!==source){
              conflict=echo.checked!==sample.checked||Object.keys(echo).length!==Object.keys(sample).length||
                (Object.keys(echo) as (keyof SleepSample)[]).some(k=>echo[k]!==sample[k]);
            }
            if(check&&!conflict&&input&&!input.closed&&!input.declining&&input.valid()&&
                last.environment==='SYNTHETIC_TEST'&&last.state===result&&result.view_context===context&&
                !('sample_request' in result)&&typeof rev==='string'&&/^(0|[1-9]\d*)$/.test(rev)&&rev===s.catalog_revision){
              const held=pause,g=input.gate;
              if(held&&held.op==='PROVIDER_CHECK'&&held.context===context&&input.sent&&!input.ack&&
                  last.offline_rehearsal&&!('analysis_cards' in result)&&g?.operation==='PROVIDER_CHECK'&&g.challenge&&held.key===gateKey(g)&&
                  /^[0-9a-f]{32}$/.test(g.request)&&last.busy===false&&!last.review){
                // Only the immediate readback of this check can retire its wait.
                // Keep spentChecks intact: another check and decision are required.
                check.retryCheck=(card,revision)=>{
                  if(pause!==held||!last.offline_rehearsal||last.environment!=='SYNTHETIC_TEST'||
                      revision!==rev||card.checked!=='WHOOP'||card.checked_request!==g.request||
                      card.foreground!==null||card.foreground_state!==null||card.file===g.request||
                      !newInput(card)||card.input_until!==info.input_until||card.zone!==info.zone||
                      card.from!==info.from||card.until!==info.until)return;
                  pause=undefined;
                  explanation=t('WHOOP 检查已完成，未保存。要继续，请重新检查。','WHOOP check completed without saving. Check again to continue.');
                };
              }else if(!pause&&(source==='OURA_EXPORT'||input.ack&&g?.operation==='PROVIDER_CHECK')){
                check.renew=(card,revision)=>{
                  if(!pause&&last.state.view_context===context&&revision===rev&&card.checked===source&&
                      newInput(card)&&card.input_until===info.input_until&&card.zone===info.zone&&
                      card.from===info.from&&card.until===info.until&&
                      (source==='OURA_EXPORT'?card.file:card.foreground)===null)spentChecks.delete(source);
                  else if(!pause&&(source==='OURA_EXPORT'?card.file:card.foreground)===null){
                    explanation=!revision?t('缺少修订号，无法核实本次检查。','Cannot verify the check without a revision.'):
                      revision!==rev?t('修订号与检查时不符。','The revision differs from the one checked.'):
                      card.zone!==info.zone||card.from!==info.from||card.until!==info.until?
                        t('日期范围或时区与检查时不符。','The dates or time zone differ from this check.'):
                      !card.checked?t('未收到本次检查的完成标记。','No check marker was returned.'):
                      card.checked!==source?t('检查标记来自另一来源，无法核实本次检查。','The check marker is for the other source.'):checkUnknown();
                  }
                };
              }
            }
            if(input?.sent&&!input.closed&&!pause&&op.endsWith('_SAVE')){
              const held=pauseAttempt(input);
              held.watch=false;
              if(held.request&&input.ack&&!input.declining&&current()&&result.view_context===context)
                refresh={held};
            }
            // GRANT_START acknowledges the scope, not the save. Its reply can
            // arrive on either side of the durable result. Bind the two IDs.
            const held=pause, receipt=result.sample_request;
            const lookup=op==='SAMPLE_WHOOP_LOOKUP';
            if(last.offline_rehearsal&&held?.grant&&held.context===context&&current()&&result.view_context===context&&
                last.environment==='SYNTHETIC_TEST'&&receipt?.state==='COMMITTED'&&
                typeof held.grant==='string'&&typeof receipt.request==='string'&&
                receipt.permission_id===held.grant&&receipt.request!==held.grant&&
                /^[0-9a-f]{32}$/.test(held.grant)&&/^[0-9a-f]{32}$/.test(receipt.request)&&
                (!held.foreground||held.foreground===receipt.request)&&
                typeof rev==='string'&&/^(0|[1-9]\d*)$/.test(rev)&&
                (lookup?request===receipt.request:
                  op==='SAMPLE_WHOOP_SAVE'&&input?.sent&&!input.closed&&input.gate&&gateKey(input.gate)===held.key)){
              held.foreground=receipt.request;
              refresh={held,original:receipt.request,revision:rev,lookup};
            }
          }catch(e){
            failure=e;
            const direct=sampleFailure(e,last);
            if(direct&&check&&op==='SAMPLE_FILE_CHECK'&&input?.closed&&last.error==='HOST_UNAVAILABLE'&&
                current()&&screen==='analysis'&&!last.state.analysis_cards&&!('sample_request' in last.state)){
              const note=dom('p',t('宿主暂不可用。Oura 检查不产生保存号。请手动重进“分析”核对，勿重发。',
                'Host unavailable. No save ID for Oura checks. Select Analysis again.'),'form-error');
              note.id='sample-error';note.setAttribute('role','alert');
              content.querySelector('.sleep-sample h3')?.after(note);
              focusSampleTitle();revealCheckIssue(note,'Oura');
            }
            // Only the original action can attribute an unnumbered decline.
            // An acknowledgement, poll or recovery read cannot do so.
            if(direct&&last.error==='CONFIRMATION_DECLINED'&&input?.sent&&input.declining&&
                input.gate?.challenge&&input.gate.request&&input.valid()&&input.declineRead==='consistent'&&
                input.poll!==last&&(!pause||pause.watch&&pause.key===gateKey(input.gate))){
              declined=true;
              const held=pauseAttempt(input);
              held.watch=false;held.declined=true;
            }else if(direct&&input?.sent&&input.gate&&pause)observePause(last,gateKey(input.gate));
            // No observed challenge to bind. Leave late prompts unanswered.
            if(input?.operation&&!input.gate&&(last===before||!last.error)&&
                String(e instanceof Error?e.message:e)!=='HOST_BUSY'){
              input.interrupted=true;
              retireInput(input,false);return;
            }
            // An interrupted status read ends action(), not the host challenge.
            // Keep this one callback until the existing poll observes completion.
            // waitForRead only observes local state. Never dispatch the action again.
            if(input?.gate&&liveInput(input,last)&&(sameGate(input.gate,last.review)||
                input.sent&&!last.review)){
              input.interrupted=true;
              const note=dom('p',t('状态读取中断，正在核对本次确认。请勿重新发起。',
                'Status interrupted. Checking this confirmation. Do not resubmit.'));
              note.setAttribute('role','status');review.append(note);
              const done=await waitForRead(()=>attempt===input&&!input.closed&&current());
              if(!done){
                if(attempt===input&&!input.closed)retireInput(input,false);
                return;
              }
              const error=input.replyError??last.error;
              failure=error?Error(error):input.sent?undefined:e;
            }
            if(input?.sent&&!declined&&input.operation==='PROVIDER_CHECK'&&last.error==='CONFIRMATION_DECLINED')
              pauseAttempt(input).watch=false;
            // A poll can change the revision before the action read fails.
            // Losing eligibility to answer must not bypass the pending save.
            if(input?.sent&&!input.closed&&!pause&&op.endsWith('_SAVE')){
              const code=input.replyError??(direct?last.error:undefined);
              const settled=current()&&last.environment==='SYNTHETIC_TEST'&&last.busy===false&&!last.review&&
                !('sample_request' in last.state)&&(code==='CONFIRMATION_EXPIRED'||code==='REVIEW_EXPIRED'||
                  input.fileRequest&&code==='CANCELLED_NOT_COMMITTED');
              if(settled){
                failure=Error(code);
                if(code==='CONFIRMATION_EXPIRED'){
                  const held=pauseAttempt(input);
                  held.watch=false;held.expired=true;
                }
              }else{
                const held=pauseAttempt(input);
                if(input.poll===last)observePause(last,held.key);
                else held.watch=false;
                if(held.expired)failure=Error('CONFIRMATION_EXPIRED');
              }
            }
          }
          finally{
            if(checking===check)checking=undefined;
            window.clearTimeout(timer);loading=false;if(attempt===input)attempt=undefined;receiptStatus?.();
          }
          if(!current()||input?.closed)return;
          const next=analysisSequence+1;
          await analysis(false,declined?(op.startsWith('SAMPLE_FILE_')?'Oura':'WHOOP'):undefined,refresh,check);
          if(screen!=='analysis'||next!==analysisSequence||last.state.view_context!==context)return;
          const target=content.querySelector<HTMLElement>(selector);
          if(request&&request!==(op==='SAMPLE_FILE_LOOKUP'?shown?.file:shown?.foreground)){
            const note=dom('p',t('原号卡已变化，请重新核对。','Receipt changed. Check the current ID.'));
            note.tabIndex=-1;note.setAttribute('role','status');
            content.querySelector('h2')?.after(note);focusInView(note);return;
          }
          const keepFocus=check&&document.activeElement!==document.body;
          if(!target||input&&pause){
            if(!keepFocus){if(check&&!pause)focusSampleTitle();else focusReceipt()}
            return;
          }
          if(check&&!failure&&!conflict&&shown?.checked&&shown.checked!==source&&
              (source==='OURA_EXPORT'?shown.file_state:shown.foreground_state)==='COMMITTED'&&!target.classList.contains('primary'))
            explanation=t('检查标记来自另一来源，无法核实本次检查。本路已提交的历史记录仍可按原号核对。',
              'The marker is for the other source. Check unverified. The earlier receipt is still available by ID.');
          if(check&&!check.renew&&!failure&&!conflict&&!explanation&&target.classList.contains('primary'))explanation=checkUnknown();
          if(failure||conflict||explanation){
            // Scope the alert to this request. It leaves with the original row;
            // a late failure cannot overwrite a different view's status.
            const note=dom('span',conflict?t('检查回件与所选来源不符，请核对后再检查。','Check response conflicts with your selection. Verify the source before checking again.'):
              declined?declinedText():explanation||(check&&['HOST_UNAVAILABLE','HOST_DELIVERY_UNKNOWN'].includes(
                String(failure instanceof Error?failure.message:failure))?checkUnknown():describeError(failure)),'form-error');
            note.id='sample-error';note.dataset.sampleError=op;note.setAttribute('role','alert');
            target.setAttribute('aria-describedby',note.id);
            target.before(note);
            if(check&&keepFocus)revealCheckIssue(note,source==='OURA_EXPORT'?'Oura':'WHOOP');
          }
          if(!keepFocus){
            if(check&&shown?.checked===source&&!spentChecks.has(source)&&target.classList.contains('primary')){
              focusSampleTitle();return;
            }
            focusInView(target);
            if(failure||conflict||explanation)target.scrollIntoView({block:'end',inline:'nearest'});
          }
        };
        const sample=info.checked&&spentChecks.has(info.checked)?{...info,checked:undefined}:info;
        const widget=sleepSample(pause?{...sample,new_input:false}:sample,run);
        content.querySelector('h2')?.after(widget);
        pauseInputs=()=>{
          if(!widget.isConnected||inputLimit===undefined)return;
          inputLimit=undefined;
          const focused=widget.contains(document.activeElement);
          const selected=checking?.origin===widget&&widget.querySelector<HTMLElement>('[data-sample]:focus');
          const paused=sleepSample({...info,new_input:false},run);
          widget.replaceWith(paused);
          if(selected){
            if(!selected.classList.contains('primary'))focusInView(paused.querySelector('[data-sample="'+selected.dataset.sample+'"]'));
            focusSampleTitle();
          }else if(focused)focusReceipt();
        };
        if(held&&pause===held)receiptNotice(held,info,refocus);
        if(choice&&document.activeElement===document.body){
          // Keep a check as a check, or the same lookup. Never substitute a save.
          const id=fileChoice?info.file:info.foreground;
          const keep=focusedId?focusedId===id:
            !id&&choice.classList.contains('primary')&&recheck?.marker!==chosenSource&&sample.checked!==chosenSource;
          if(keep)focusInView(widget.querySelector('[data-sample="'+choice.dataset.sample+'"]:enabled'));
        }
        if(choice||leftCheck)focusSampleTitle();
        if(held?.expired&&held===waiting){
          const source=held.op==='SYNTHETIC_SLEEP_FILE'?'Oura':'WHOOP';
          const note=dom('p',source+' · '+t('上次确认已过期。','Previous confirmation expired.'));
          note.setAttribute('role','status');widget.append(note);
        }
      }
      if(view){
        if(!spoken.isConnected)content.after(spoken);
        restoreComparison(position);
        announceComparison();
      }
      if(s.medical_days?.length){
        medicalResults(content,s.medical_days[0],async ref=>{
          if(!ref.original)return;
          const item=(await action('CATALOG_DETAIL',{original:ref.original,offset:0})).asset;
          if(!current()||!item?.report)return;
          rememberOrigin(ref.original+'/'+ref.key);reportRow=ref.key;showDetail(item);
        });
      }
      comparisonCards(content,s.analysis_cards.reports,async(id,key,revision)=>{
        const item=(await action('CATALOG_DETAIL',{original:id,offset:0})).asset;
        if(!current())return;
        if(item?.original!==id||item.latest!==revision||!item.report?.history[0]?.review.rows.some(r=>r.key===key&&r.included)){missingSource();return}
        rememberOrigin(id+'/'+key);reportRow=key;showDetail(item);
      });
    }catch(e){if(current()){
      if(sampleContext&&!returning){
        clearComparison(recheck?'check':'read',e);
        const notice=content.querySelector('p[role=status]');
        if(declinedSource&&notice)notice.textContent=declinedSource+' · '+declinedText()+
          (recheck?t('未能刷新样本卡。检查不产生保存号。',' Could not reload samples. Checks issue no save ID.'):
            t('未能刷新原号卡，请返回原号卡核对。',' Receipt refresh failed. Return to receipts to check.'));
        return;
      }
      if(fixtureWindow&&comparisonProof){clearComparison();showError(e);return}
      stopWatching();comparisonContext=undefined;
      // A failed refresh has no active day or revision to poll. Retry is explicit.
      displayedDay='';seenRevision='';
      rememberComparison(comparisonState,undefined,'');
      const retry=button(t('重试','Retry'),returning?()=>returnToReceipts(returning==='neutral'):analysis,'cmp-safe');
      const notice=dom('p',t('暂时无法读取分析。已保存的记录仍可回查。','Analysis could not be loaded. Your saved items remain available.'));
      // The receipt retry owns only this message, never the global status.
      if(returning){
        notice.setAttribute('role','status');
        if(returning==='neutral')notice.textContent=t('暂时无法读取样本卡。检查不产生保存号，可重试读取。','Could not load samples. Checks issue no save ID. You can retry the read.');
        else notice.append(dom('small',' '+describeError(e)));
      }
      else showError(e);
      content.replaceChildren(dom('h2',titles.analysis),notice,retry);
      if(returning!=='neutral'||document.activeElement===document.body)focusInView(retry)}}
    finally{if(checking===recheck)checking=undefined}
  }
  async function directory(){
    const token=renderToken,seq=++querySequence;
    const current=()=>token===renderToken && seq===querySequence;
    if(readings){
      const scope=readings;
      await deviceReadings(content,scope,paging,current,async()=>{
        readings=undefined;setDevicePage(scope.brand);await navigate('sources');
        scrollBody()?.scrollTo({top:cardScroll});
        content.querySelector<HTMLElement>('[data-return-key="latest-'+scope.brand+'"]')?.focus({preventScroll:true});
      },p=>openReading({type:'observation',point:p}),async next=>{paging=next;await directory();},r=>{seenRevision=r},detail);
      return;
    }
    if(!await waitForRead(current))return;
    const s=await action('CATALOG_LIST',{kind:kindFilter,term,offset:paging});if(!current()||!s.catalog)return;
    seenRevision=s.catalog_revision??'';const filter=dom('select');
    for(const [v,caption]of [['',t('所有','All')],['FILE',kind('FILE')],['DEVICE',kind('DEVICE')],['MANUAL',kind('MANUAL')]]){
      const o=dom('option',caption);o.value=v;filter.append(o)
    }
    filter.setAttribute('aria-label',t('筛选','Filter'));filter.value=kindFilter;filter.onchange=()=>{kindFilter=filter.value;paging=0;void directory().catch(showError)};
    const query=field('search',term);query.placeholder=t('名称、设备、指标或文字','Name, device, measure or note');query.setAttribute('aria-label',t('搜索','Search'));
    const search=async()=>{term=query.value.trim();paging=0;await directory()};query.onkeydown=e=>{if(e.key==='Enter')void search().catch(showError)};
    const toolbar=dom('div',undefined,'directory-tools'),searchBox=dom('div',undefined,'search-tools');
    searchBox.append(query,button(t('搜索','Search'),search));
    const filterLabel=dom('label',t('筛选','Filter'));filter.id='catalog-filter';filterLabel.htmlFor=filter.id;
    const selectBox=dom('span',undefined,'select-with-arrow');
    for(const option of Array.from(filter.options)){
      const width=dom('span',option.text,'option-width');width.setAttribute('aria-hidden','true');selectBox.append(width);
    }
    selectBox.append(filter);toolbar.append(filterLabel,selectBox,searchBox);

    const rows=dom('div',undefined,'asset-list');content.replaceChildren(pageHeader(titles.data),saveLookup(lookupOriginal),toolbar,rows);
    if(last.environment==='PRODUCTION')content.append(comparisonControl());
    if(!s.catalog.rows.length)rows.append(dom('p',term||kindFilter?t('没有找到匹配的资料。','No matching items.'):t('还没有已保存的资料。可从「数源」开始。','No saved items yet. Start under Sources.')));
    for(const a of s.catalog.rows){
      const item=card(),link=button(title(a),()=>detail(a.original),'asset-link');link.dataset.returnKey=a.original;item.append(link,dom('small',kind(a.kind)+' · '+t('保存时间','Saved at')+' '+stamp(a.at)));
      if(a.retracted)item.append(dom('span',t('已撤回','Withdrawn')));
      for(const id of a.metrics??[])item.append(markMetric(dom('span',metric(id,a.title)),id));
      if(a.matched)item.append(dom('p',t('命中项目','Matched measure')+' · '+metric(a.matched,a.title)));rows.append(item);
    }
    const nav=group();if(paging>0)nav.append(button(t('上一页','Previous'),async()=>{paging-=20;await directory()}));
    if(s.catalog.more)nav.append(button(t('下一页','Next'),async()=>{paging+=20;await directory()}));rows.append(nav);
  }
  function title(a:Asset){return a.kind==='FILE'&&a.title==='IMAGE_OCR'?t('识别报告','Scanned report'):a.kind==='FILE'&&a.title==='CSV'?t('导入表格','Imported spreadsheet'):a.title}
  function analysisKey(focus:Focus){
    return focus.type==='observation'?focus.point.id+'/'+focus.point.revision:
      JSON.stringify([focus.point.original,focus.point.name,focus.point.metric,focus.point.unit]);
  }
  function rememberOrigin(key:string){
    if(screen==='detail'||screen==='edit')return;
    const target=Array.from(content.querySelectorAll<HTMLElement>('[data-return-key]')).find(el=>el.dataset.returnKey===key);
    origin={screen,brand:devicePage(),top:scrollBody()?.scrollTop??0,left:(key.startsWith('compare/')?content.querySelector('.cmp-scroll'):target?.closest('.analysis-scroll'))?.scrollLeft??0,key};
  }
  async function returnFromDetail(){
    const previous=origin;origin=undefined;
    if(previous?.screen==='sources'){
      setDevicePage(previous.brand);await navigate('sources');
    }else if(previous?.screen==='files'){
      await navigate('sources');setRoute('files');filesPage(content,detail,showSources);
    }else if(previous?.screen==='manual'){
      setDevicePage('overview');await navigate('sources');
    }else await navigate(previous?.screen==='analysis'?'analysis':'data');
    if(previous){
      scrollBody()?.scrollTo({top:previous.top});
      const target=Array.from(content.querySelectorAll<HTMLElement>('[data-return-key]')).find(e=>e.dataset.returnKey===previous.key);
      target?.closest('.analysis-scroll')?.scrollTo({left:previous.left});target?.focus({preventScroll:true});
      if(previous.key.startsWith('compare/')){
        const scroller=content.querySelector<HTMLElement>('.cmp-scroll');
        if(scroller)scroller.scrollLeft=previous.left;
        const fallback=content.querySelector<HTMLElement>('.device-comparison .cmp-day[aria-pressed=true],.cmp-none,.cmp-safe');
        (target??fallback)?.focus({preventScroll:true});
        (target??fallback)?.scrollIntoView({block:'nearest',inline:'nearest'});
      }
    }
  }
  async function detail(id:string,offset=0,focus?:Focus){
    // A read-only language or edition refresh must resolve both pagers again.
    if(focus?.type==='observation'&&focus.point.trace)return openReading(focus);
    const token=renderToken,request=++selection,from=screen,brand=devicePage(),context=last.state.view_context;
    const current=()=>request===selection && last.state.view_context===context &&
      (from==='sources'?screen===from&&devicePage()===brand:token===renderToken);
    const s=await selectedDetail(id,offset,current);
    if(!s||!current())return;
    if(!s.asset||s.asset.original!==id||(focus&&!matchesSource(s.asset,focus))){missingSource();return}
    rememberOrigin(id);seenRevision=s.catalog_revision??seenRevision;showDetail(s.asset,focus);
  }
  // A comparison never opens an entire device batch. Other rows in a retained
  // page can have unrelated dates or subjects, even in a one-user space.
  function showComparisonDetail(focus:Focus,located:Located,field?:{offset:number;path:string}){
    if(focus.type!=='observation'||!focus.point.trace||!stillBound())return;
    const trace=focus.point.trace;
    const head=card();
    const evidence=traceDetails(trace,located,(offset,path)=>{
      if(evidence.isConnected)void openReading(focus,{offset,path}).catch(showError);
    });
    evidence.classList.add('analysis-source');
    const back=pageHeader(t('横评原记录','Comparison source'),returnFromDetail);
    head.append(evidence);
    let target=evidence;
    if(field){
      const row=located.rows.find(x=>x.offset===field.offset&&x.row.path===field.path)?.row;
      if(!row){clearComparison();return}
      const mapped=retainedMetric(row.brand,row.endpoint,row.path,row.array_depths);
      if(!mapped){clearComparison();return}
      target=dom('section',undefined,'cmp-exact analysis-source');
      target.tabIndex=-1;
      const title=dom('h3',t('保存的原字段','Saved field')+' · '+trace.link.day);
      if(trace.foreground){
        title.append(' · '+t(mapped.title,mapped.english));
        title.id='cmp-field-heading';
        target.setAttribute('aria-labelledby',title.id);
      }
      target.append(title,dom('code',row.path),dom('p',t(mapped.title,mapped.english)+' · '+row.value+' '+mapped.unit));
      head.append(target);
    }
    page='analysis';setRoute('detail');
    selectedAsset=trace.link.original;detailPage=located.asset.offset??0;selectedFocus=focus;
    history.replaceState(null,'','#analysis');
    document.body.dataset.page='analysis';
    content.replaceChildren(back,head);
    const escape=(e:KeyboardEvent)=>{
      if(e.key==='Escape'){e.preventDefault();void returnFromDetail().catch(showError)}
    };
    back.onkeydown=head.onkeydown=escape;
    target.focus({preventScroll:true});target.scrollIntoView({block:'nearest'});
  }
  function showDetail(a:Asset,focus?:Focus){
    page='data';setRoute('detail');selectedAsset=a.original;detailPage=a.offset??0;selectedFocus=focus;
    document.body.dataset.page='data';
    const mark=(row:HTMLElement)=>{
      row.classList.add('analysis-source');row.tabIndex=-1;
      row.prepend(dom('strong',t('此分析结果的来源','Source of this result')));
      queueMicrotask(()=>{if(row.isConnected){row.focus({preventScroll:true});row.scrollIntoView({block:'nearest'})}});
    };
    history.replaceState(null,'','#asset-'+a.original);for(const b of Array.from(document.querySelectorAll<HTMLElement>('nav button')))b.classList.toggle('active',b.dataset.page==='data');
    const head=card(title(a));head.append(dom('p',kind(a.kind)+' · '+t('保存时间','Saved at')+' '+stamp(a.at)));
    if (last?.bundled_csv === true && a.title === "preview-steps.csv") {
      head.append(button(t("导出已保存的 CSV", "Export saved CSV"), async () => {
        try {
          await action("EXPORT_SAVED_SAMPLE_CSV", {original: a.original});
        } catch (error) {
          showError(error);
        }
      }));
    }
    const receiptBody=dom('p');receiptBody.hidden=!developerMode();
    receiptBody.id='asset-receipt';receiptBody.append(t('原保存号','Original save receipt')+' ',shortReceipt(a.original));
    const receiptButton=button(t('保存详情','Save details'),()=>{
      receiptBody.hidden=!receiptBody.hidden;receiptButton.setAttribute('aria-expanded',String(!receiptBody.hidden));
    });
    receiptButton.setAttribute('aria-controls',receiptBody.id);receiptButton.setAttribute('aria-expanded',String(!receiptBody.hidden));head.append(receiptButton,receiptBody);
    if(a.kind==='DEVICE'){
      const panel=dom('section');panel.hidden=true;
      let generation=0;
      const toggle=button(t('查看保存的原字段','View saved source fields'),async()=>{
        if(!panel.hidden){generation++;panel.hidden=true;toggle.setAttribute('aria-expanded','false');return}
        panel.hidden=false;toggle.setAttribute('aria-expanded','true');await loadFields(0);
      });
      async function loadFields(offset:number){
        const read=++generation;
        const response=await action('CATALOG_SOURCE_FIELDS',{original:a.original,offset});
        const page=response.source_fields;
        if(read!==generation||!panel.isConnected||page?.original!==a.original||page.offset!==offset)return;
        panel.replaceChildren();
        if(!page.total){panel.append(dom('p',t('这笔保存没有可查的原字段。','No source fields were retained with this save.')));return}
        panel.append(dom('p',t('已保存的原字段','Saved source fields')+' · '+(offset+1)+'–'+(offset+page.rows.length)+' / '+page.total));
        for(const row of page.rows){
          const line=dom('p');line.append(dom('small',row.record||row.source),dom('br'),dom('code',row.path||'/'),document.createTextNode(' · '+row.type+' · '),dom('span',row.value));
          const mapped=retainedMetric(row.brand,row.endpoint,row.path,row.array_depths);
          if(mapped)line.append(dom('small',' · '+t(mapped.title,mapped.english)+' · '+mapped.unit));
          panel.append(line);
        }
        if(offset)panel.append(button(t('上一页','Previous page'),()=>loadFields(Math.max(0,offset-page.page_size))));
        if(page.more)panel.append(button(t('下一页','Next page'),()=>loadFields(offset+page.page_size)));
      }
      toggle.setAttribute('aria-expanded','false');head.append(toggle,panel);
    }
    if(a.device_origin){
      head.append(dom('p',t('来源设备','Source device')+' · '+a.device_origin.device));
      if(a.device_origin.host_received)head.append(dom('p',t('设备采样时间 · 腕带未提供','Device sample time · not provided by the wristband')));
      if(a.device_origin.host_received)head.append(dom('p',t('本机收到时间','Received on this Mac')+' · '+stamp(a.device_origin.host_received)));
    }
    content.replaceChildren(pageHeader(t('单条数据','Record'),returnFromDetail),head);
    if(a.report){showSavedReport(content,a,()=>reportForm(a),n=>detail(a.original,n),async(id,key)=>{reportRow=key;await detail(id)},reportRow);return}
    for(const p of a.garmin_reviews??[]){
      const panel=card(t('核对 Garmin 日步数','Review Garmin daily steps'));
      panel.append(dom('p',t('当前记录','Saved reading')+' · '+p.saved.day+' · UTC'+p.saved.offset+' · '+p.saved.steps+' '+unit('count')),
        dom('p',t('Garmin 新送达','New delivery from Garmin')+' · '+p.incoming.day+' · UTC'+p.incoming.offset+' · '+p.incoming.steps+' '+unit('count')));
      if(p.eligible){
        const decide=async(operation:string)=>{await submitCatalog(operation,{original:a.original,proposal:p.proposal,revision:p.revision},detail)};
        panel.append(group(button(t('采用新值','Use new value'),()=>decide('GARMIN_ACCEPT')),
          button(t('保留当前值','Keep saved value'),()=>decide('GARMIN_KEEP'))));
      }else panel.append(dom('p',t('本次接收许可已结束。已保存的记录仍可查看。','Permission for this delivery has ended. The saved record is still available.')));
      content.append(panel);
    }
    if(a.kind==='MANUAL'&&a.form){
      const form=a.form;
      head.append(dom('p',[form.day,form.time,form.offset].filter(Boolean).join(' ')),dom('p',form.note, 'note'));
      for(const f of form.fields){
        const row=dom('div');row.append(dom('p',f.name+' · '+(sleepValue(f.metric??'',f.value,f.unit)??(f.value+' '+unit(f.unit)))));head.append(row);
        if(sleepValue(f.metric??'',f.value,f.unit)!==null)row.append(dom('small',t('精确时长','Exact duration')+' · '+f.value+' '+unit(f.unit)));
        if(focus?.type==='manual'&&matchesField(f,focus.point))mark(row);
      }
      if(!a.retracted)head.append(group(button(t('更正这份填报','Correct entry'),()=>{setRoute('edit');manualForm(content,detail,()=>showDetail(a),a)}),
        button(t('撤回这份填报','Withdraw entry'),async()=>{await submitCatalog('MANUAL_RETRACT',{original:a.original,previous:a.latest},detail)})));
      else head.append(dom('p',t('已撤回，分析已排除此项。','Withdrawn. This item is excluded from analysis.')));
      const h=card(t('填报历史','Entry history'));
      for(const r of a.history??[]){const e=dom('details'),summary=dom('summary',stamp(r.at)+' · '+(r.operation==='MANUAL_SAVE'?t('首次保存','Saved'):r.operation==='MANUAL_CORRECT'?t('更正','Corrected'):t('撤回','Withdrawn')));e.append(summary,shortReceipt(r.request));
        if(r.form){e.append(dom('p',r.form.note));for(const f of r.form.fields)e.append(dom('p',f.name+' '+(sleepValue(f.metric??'',f.value,f.unit)??(f.value+' '+unit(f.unit)))))}h.append(e)}content.append(h)
    }else{
      const original=dom('div',undefined,'original');
      const showOriginal=(location?:FileLocator)=>originalView(original,a.original,true,a.detail,a.bytes??0,a.csv_encoding,location);
      if(a.kind==='FILE'){
        if(a.path){
          receiptBody.append(dom('span',a.path,'file-path'));
          head.append(button(t('定位原件','Show in Finder'),async()=>{await action('CATALOG_REVEAL',{original:a.original})}));
        }
        if(!a.records?.some(r=>r.location)){
          const archived=dom('details');archived.append(dom('summary',t('已保存的原件','Saved original')),original);
          archived.ontoggle=()=>{if(archived.open&&!original.hasChildNodes())void showOriginal().catch(showError)};
          head.append(archived);
        }
      }
      const history=card(a.kind==='DEVICE'&&!developerMode()?t('本次保存的记录','Records from this save'):t('记录与修订','Records and revisions'));
      const editsAvailable=a.detail==='CSV'?a.csv_edits_available:a.detail==='IMAGE_OCR'&&a.fixture_edits_available;
      if(a.kind==='FILE' && !editsAvailable && a.records?.some(r=>r.editable_exam)){
        history.append(dom('p',t('此空间可查看这份文件的记录和历史，尚未启用更正。','You can view this file and its history. Editing is unavailable in this space.')));
      }
      for(const r of a.records??[]){
        const row=dom('div',undefined,'row-review');
        row.append(markMetric(dom('strong',metric(r.metric,a.title)),r.metric),dom('p',[r.day,episodeLabel(r.episode),r.value===null?t('缺测','Missing'):(sleepValue(r.metric,r.value,r.unit)??(r.value+' '+unit(r.unit))),t('修订','Revision')+' '+r.revision,r.status==='RETRACTED'?t('已撤回','Withdrawn'):''].filter(Boolean).join(' · ')));
        const selected=focus?.type==='observation'&&matchesRecord(r,focus.point);
        if(selected)mark(row);
        if(r.cycle)row.append(dom('p',cyclePeriod(r.cycle.start,r.cycle.end)));
        if(r.value!==null && sleepValue(r.metric,r.value,r.unit)!==null)
          row.append(dom('p',t('精确时长','Exact duration')+' · '+r.value+' '+unit(r.unit)));
        if(a.kind==='DEVICE'){
          const single=dom('details');single.open=!!selected;
          single.append(dom('summary',t('单条数据','Single record')),dom('p',t('观测日期','Observation date')+' · '+(r.day??'—')),dom('p',t('保存时间','Saved at')+' · '+stamp(a.at)));
          row.append(single);
        }
        if(r.vendor_field)row.append(dom('small',[r.source_tool,r.vendor_field,r.side==='left'?t('左侧','Left side'):r.side==='right'?t('右侧','Right side'):'',r.account_zone,r.dictionary_version].filter(Boolean).join(' · ')));
        if(a.kind==='FILE' && r.location){
          const locate=()=>{row.append(original);return showOriginal(r.location)};
          row.append(button(t('定位数据','Show in source'),locate));
          if(selected)queueMicrotask(()=>{if(row.isConnected)void locate().catch(showError)});
        }
        if(editsAvailable && r.editable_exam){
          const input=field('text',r.value??'');input.inputMode='decimal';input.setAttribute('aria-label',t('更正数值','Correct value'));
          row.append(group(input,dom('span',unit(r.unit)),button(t('更正数值','Correct value'),async()=>{await submitCatalog('REPORT_CORRECT',{original:a.original,id:r.id,revision:String(r.revision),value:input.value},detail)}),
            button(t('撤回此项','Withdraw measure'),async()=>{await submitCatalog('REPORT_RETRACT',{original:a.original,id:r.id,revision:String(r.revision)},detail)})));
        }
        history.append(row)
      }
      content.append(history);
    }
    const size=a.kind==='MANUAL'?20:50;
    if(detailPage>0)content.append(button(t('上页记录','Previous records'),()=>detail(a.original,detailPage-size)));
    if(a.more)content.append(button(t('更多记录','More records'),()=>detail(a.original,detailPage+size)));
  }
  function confirmView(g?:Gate){
    if(!g){
      if(reviewId){
        const waiting=review.querySelector<HTMLElement>('#sample-wait'),a=attempt;
        const focused=waiting===document.activeElement||
          !!review.querySelector('[aria-describedby="sample-reply-error"]:focus');
        closeConfirmation(review);reviewId='';
        // The host can consume a challenge before publishing the action result.
        if(waiting&&a?.sent&&!a.closed&&a.valid()&&last.environment==='SYNTHETIC_TEST'){
          content.querySelectorAll('.sleep-source')[a.operation==='SYNTHETIC_SLEEP_FILE'?0:1]?.append(waiting);
          if(focused&&document.activeElement===document.body)focusInView(waiting);
        }else if(focused&&a?.sent&&screen==='analysis'&&a.context!==last.state.view_context&&
            document.activeElement===document.body){
          focusInView(content.querySelector<HTMLElement>('.cmp-safe'));
        }
      }
      return;
    }
    // A missing sample marker must never route a pending sample response
    // through the general confirmation handler.
    if(attempt||last.offline_rehearsal||g.summary?.offline_sleep_sample===true){
      const a=attempt;
      if(!a||a.closed)return;
      if(g.summary?.offline_sleep_sample!==true||g.operation!==a.operation||
          a.gate&&!sameGate(a.gate,g)||!liveInput(a,last)){
        retireInput(a);return;
      }
      if(a.gate)return;
      a.gate=g;reviewId=g.challenge;
      renderConfirmation(review,g,true,async decision=>{
        if(a.sending||a.sent||a.closed||attempt!==a)return;
        if(performance.now()>=a.until){retireInput(a,false);return}
        a.sending=true;
        const waiting=dom('p',t('正在核对本次操作结果，请勿重发。','Checking the outcome. Do not resend.'));
        waiting.id='sample-wait';waiting.tabIndex=-1;waiting.setAttribute('role','status');
        review.append(waiting);
        if(review.contains(document.activeElement))focusInView(waiting);
        for(const b of Array.from(review.querySelectorAll('button')))b.disabled=true;
        try{
          // A poll may have changed the active space or stopped new writes
          // between focus and Enter. Re-read before accepting consent.
          await snap();
          if(!liveInput(a,last)||!sameGate(g,last.review)||!last.review?.summary?.offline_sleep_sample){
            retireInput(a);return;
          }
          a.sent=true;a.declining=decision==='decline';
          if(decision==='approve'&&g.operation==='SYNTHETIC_SLEEP_FILE')a.fileRequest=g.request;
          await api.invoke('connect_review',{response:{challenge:g.challenge,request:g.request,operation:g.operation,decision}});
          a.ack=true;
          if(a.interrupted&&attempt===a&&!a.closed){
            const v=await snap();
            // A later empty poll cannot clear this decision's explicit reply.
            if(attempt===a&&!a.closed&&a.valid()&&sameGate(g,a.gate)&&v.environment==='SYNTHETIC_TEST'&&
                v.state.view_context===a.context&&!v.busy&&!v.review&&
                (v.error==='CONFIRMATION_EXPIRED'||v.error==='REVIEW_EXPIRED')){
              a.replyError=v.error;
            }
          }
        }catch{
          if(a.sent)replyUnavailable(a,g);
          else if(attempt===a&&!a.closed)retireInput(a,false);
        }
      });
      return;
    }
    if(reviewId===g.challenge)return;reviewId=g.challenge;
    const deviceControl=(g.provider==='GARMIN'||g.provider==='SOMA')&&['GRANT_START','GRANT_RESUME','GRANT_PAUSE','GRANT_REVOKE'].includes(g.operation);
    if(!deviceControl&&!["EXPORT_SAVED_SAMPLE_CSV",'P0_IMPORT_AND_ADOPT','P0_ADOPT_REPORT','IMPORT_REPORT','AMEND_REPORT','GARMIN_ACCEPT','GARMIN_KEEP','CREATE_SPACE','FILE_SAVE','FILE_SCHEMA_UPGRADE','MANUAL_SAVE','MANUAL_CORRECT','MANUAL_RETRACT','CORRECT','RETRACT'].includes(g.operation)){
      renderConfirmation(review,g,last.environment==='ENGINEERING',async(decision,value,original)=>{
        try{await api.invoke('connect_review',{response:{challenge:original.challenge,request:original.request,operation:original.operation,decision,value}})}
        catch(e){showError(e)}
      });
      return;
    }
    const names:Record<string,string>={
      EXPORT_SAVED_SAMPLE_CSV: t("将这份已保存的步数样例导出到当前空间的 exports 文件夹", "Export this saved steps sample to the exports folder in this space"),
      P0_IMPORT_AND_ADOPT:t('保存报告和所选观测','Save report and selected observations'), P0_ADOPT_REPORT:t('采纳所选观测','Adopt selected observations'),
      IMPORT_REPORT:t('保存这份报告','Save this report'),AMEND_REPORT:t('保存报告更正','Save report correction'),
      FILE_SCHEMA_UPGRADE:t('升级此演练空间以保存表格定位','Upgrade this rehearsal space to save spreadsheet origins'),
      CREATE_SPACE:t('创建密态数据空间','Create encrypted data space'),FILE_SAVE:t('保存这份文件','Save this file'),
      MANUAL_SAVE:t('保存本次手工填报','Save this manual entry'),MANUAL_CORRECT:t('保存填报更正','Save corrected entry'),
      MANUAL_RETRACT:t('撤回本次手工填报','Withdraw this entry'),CORRECT:t('更正已保存记录','Correct saved record'),RETRACT:t('撤回已保存记录','Withdraw saved record'),
      GARMIN_ACCEPT:t('采用 Garmin 新值','Use the new Garmin value'),GARMIN_KEEP:t('保留已保存的 Garmin 步数','Keep the saved Garmin steps'),
      STANDING_START:t('开启持续同步','Start continuous sync'),STANDING_STOP:t('停止持续同步','Stop continuous sync')
    };
    const explanation=g.operation.includes('RETRACT')?t('撤回后不再计入分析，仍可在历史查看这次操作。','The item will be excluded from analysis. Its history remains available.'):
      g.operation==='GARMIN_ACCEPT'?t('当前步数将保留在历史中。新的步数将显示在分析里。','Analysis will use the new count. The earlier count will stay in the record history.'):
      g.operation==='GARMIN_KEEP'?t('继续在分析中使用已保存的步数。','Analysis will continue to use the saved count.'):
      g.operation==='FILE_SCHEMA_UPGRADE'?t('在当前演练空间启用版本 11。原有保存号和数据保留。较旧版本将无法打开此空间。','Enable version 11 in this rehearsal space. Existing records and receipts are retained. Older versions will no longer open this space.'):
      g.operation==='AMEND_REPORT'?t('保存更正后可查看本次和此前核对的内容。','Both this correction and earlier reviewed values will remain in the record history.'):
      g.operation==='FILE_SAVE'||g.operation==='IMPORT_REPORT'?t('核对后的结果和原件将一起保存在当前空间。','The reviewed results and original will be saved in this space.'):
      t('请核对操作后再确认。','Review the operation before confirming.');
    const source=g.provider==='GARMIN'?t('Garmin（佳明）','Garmin'):'Soma Loop';
    const controls:Record<string,[string,string]>={
      GRANT_START:['连接并接收 '+source+' 的演练记录','Connect and receive rehearsal records from '+source],
      GRANT_RESUME:['恢复接收 '+source+' 的演练记录','Resume receiving rehearsal records from '+source],
      GRANT_PAUSE:['暂停接收 '+source+' 的新记录','Pause new records from '+source],
      GRANT_REVOKE:['断开 '+source,'Disconnect '+source]
    };
    const c=card(deviceControl?t(...controls[g.operation]):names[g.operation]??t('确认这项操作','Confirm this action'));
    c.append(dom('p',deviceControl?(g.operation==='GRANT_REVOKE'||g.operation==='GRANT_PAUSE'?
      t('停止此来源的新接收，已保存记录仍可查看。','New deliveries from this source will stop. Saved records remain available.'):
      t('有效记录将保存到当前隔离空间，可按保存号回查。','Valid records will be saved in this isolated space. You can look them up by receipt.')):explanation));
    if(g.operation==='P0_IMPORT_AND_ADOPT'||g.operation==='P0_ADOPT_REPORT'){
      const details=g.summary as unknown as {label:string;transcribed:string;selection:{key:string;intent?:string;metric:string;unit:string|null;day:string|null;value:{state?:boolean|null;amount?:{numerator:string;denominator:string};operator?:string}}[]};
      c.append(dom('p',t('已核对的报告','Reviewed report')+' · '+details.label+' · '+details.transcribed+t(' 行',' rows')),
        dom('h4',t('本次采纳','Selected for adoption')));
      for(const item of details.selection){
        if(item.intent==="RETRACT")c.append(dom("strong",t("撤回采纳","Withdraw adoption")));
        const v=item.value, value=v.amount?[v.operator,v.amount.numerator+'/'+v.amount.denominator].filter(Boolean).join(' '):String(v.state??t('未知','Unknown'));
        c.append(dom('p',[item.metric,value,item.unit,item.day,item.key].filter(Boolean).join(' · ')));
      }
    }
    if(g.summary?.saved && g.summary.incoming){
      const a=g.summary.saved,b=g.summary.incoming;
      c.append(dom('p','Garmin · '+g.summary.device),
        dom('p',t('当前记录','Saved reading')+' · '+a.day+' · UTC'+a.offset+' · '+a.steps+' '+unit('count')),
        dom('p',t('Garmin 新送达','New delivery from Garmin')+' · '+b.day+' · UTC'+b.offset+' · '+b.steps+' '+unit('count')));
    }
    const form=g.summary?.form;if(form){c.append(dom('strong',form.title),dom('p',form.day+' '+(form.time??'')+' '+form.offset),dom('p',form.note));for(const f of form.fields)c.append(dom('p',f.name+' · '+(sleepValue(f.metric??'',f.value,f.unit)??(f.value+' '+unit(f.unit)))))}
    if(g.summary?.rows!==undefined)c.append(dom('p',String(g.summary.rows)+' '+t('项','items')));
    const reply=async(decision:string)=>{await api.invoke('connect_review',{response:{challenge:g.challenge,request:g.request,operation:g.operation,decision}})};
    const yes=button(t('确认','Confirm'),()=>reply('approve'),'primary');c.append(group(yes,button(t('取消','Cancel'),()=>reply('decline'))));review.replaceChildren(c);openConfirmation(review, () => { void reply('decline').catch(showError); });
  }
  async function openReadySpace(){
    if(opening||checkedAtOpen)return;
    opening=true;checkedAtOpen=true;
    try{
      const intended=requestedRoute;
      if(last.offline_rehearsal){requestedRoute='analysis';await navigate('analysis');return}
      if(await checkAtOpen()==='saved'&&intended===requestedRoute)return;
      const route=requestedRoute;
      if(/^asset-[0-9a-f]{32}$/.test(route))await detail(route.slice(6));
      else await navigate(Object.hasOwn(titles,route)?route:'analysis');
      if(route!==requestedRoute)await navigate(requestedRoute);
    }finally{opening=false}
  }
  subscribe((v:View)=>{
    // Record even while action() is busy. A late read cannot undo a newer observation.
    if(checking&&v.environment==='SYNTHETIC_TEST'&&v.state.view_context===checking.context&&
        older(checking.latest,v.state.catalog_revision))checking.latest=v.state.catalog_revision;
    // A matching poll is not proof. An inconclusive idle or a new action
    // breaks continuity even if a refusal arrives later.
    if(attempt?.declining&&attempt.declineRead!=='lost'&&(!v.busy||attempt.declineRead||'sample_request' in v.state)){
      attempt.declineRead=v.environment==='SYNTHETIC_TEST'&&v.state.view_context===attempt.context&&
        v.busy===false&&!v.review&&!('sample_request' in v.state)&&v.error==='CONFIRMATION_DECLINED'?'consistent':'lost';
    }
    if(attempt?.gate&&!attempt.closed&&!attempt.sent&&(!v.review||v.error))retireInput(attempt,false);
    if(attempt&&!attempt.closed&&(!attempt.sent||!!v.review)&&(
        !liveInput(attempt,v)||attempt.gate&&v.review&&
        (!sameGate(attempt.gate,v.review)||v.review.summary?.offline_sleep_sample!==true))){
      retireInput(attempt);
    }
    if(comparedWindow&&comparedWindow!==localWindow())clearComparison();
    const cards=v.state.analysis_cards,fresh=cards?.device_comparison;
    const missing=cards?.device_comparison_unavailable==='PAIR_EVIDENCE';
    const proof=comparisonProof;
    const withdrawn=!!sampleContext&&!!fixtureWindow&&!!cards&&(!fresh||!!cards.sleep_sample&&!bothSaved(cards.sleep_sample));
    // The first selected card may still be in flight. A newer denial must
    // invalidate its sequence even before there is a chart/proof on screen.
    // While busy the host can still echo the previous receipt-only card.
    // A poll without cards contributes no evidence for or against the pair.
    const lostPair=!!receiptPair&&(!!cards&&(
      !!cards.device_comparison_unavailable||pairKey(cards.sleep_sample)!==receiptPair||
      !!fresh&&(fresh.binding!==cards.sleep_sample?.pair_binding||fresh.expires_at!==cards.sleep_sample?.pair_until))
      ||cards===null||!!v.state.catalog_revision&&v.state.catalog_revision!==seenRevision);
    if(lostPair&&!fixtureWindow)withdrawJump();
    const priorReceipt=v.busy&&!!cards?.sleep_sample&&bothSaved(cards.sleep_sample)&&
      !Object.hasOwn(cards,'device_comparison')&&cards.device_comparison_fixture_day===fixtureWindow?.day;
    const lostWhileOpening=!!sampleContext&&!!fixtureWindow&&!proof&&(
      !!v.error||!!cards?.device_comparison_unavailable||
      !!v.state.catalog_revision&&v.state.catalog_revision!==seenRevision||
      cards===null||!!cards&&!priorReceipt&&(!cards.sleep_sample||!bothSaved(cards.sleep_sample)||
        !fresh||!boundComparison(fresh)||Date.now()>=Date.parse(fresh.expires_at!)||
        fresh.revision!==seenRevision||fresh.until!==fixtureWindow.day));
    if(sampleContext&&sampleContext!==v.state.view_context){
      clearComparison('context');
    }else if(lostPair&&fixtureWindow){
      clearComparison('pair');
    }else if(lostWhileOpening||comparisonContext&&(
        comparisonContext!==v.state.view_context||proof&&(
          !!cards?.device_comparison_unavailable||withdrawn||!stillBound()||!!v.error||
          !!fresh&&(!boundComparison(fresh)||fresh.binding!==proof.binding||
            Date.parse(fresh.expires_at!)!==proof.expires||!!sampleContext&&
              (fresh.snapshot!==proof.snapshot||fresh.revision!==proof.revision))||
          !!sampleContext&&!!v.state.catalog_revision&&v.state.catalog_revision!==proof.revision))){
      clearComparison(missing?'pair':v.error?'read':undefined,v.error);
    }else if(sampleContext&&cards?.sleep_sample?.new_input===false){
      // A refusal also covers an already pending read, not an independent lookup.
      pausedSequence=analysisSequence;
      pauseInputs?.();
    }
    observePause(v);
    receiptStatus?.();
    confirmView(v.review);
    const exported = v.state?.sample_csv_export;
    if (exported?.state === "PUBLISHED" && typeof exported.target === "string" && !content.querySelector("[data-sample-csv-export]")) {
      const notice = dom("p", t("CSV 已导出到 ", "CSV exported to ") + exported.target);
      notice.dataset.sampleCsvExport = "true";
      notice.setAttribute("role", "status");
      content.prepend(notice);
    }

    const saved=v.review?.device_save;
    if(saved&&!review.querySelector('[data-soma-receipt]')){
      const notice=dom('p',t('Soma Loop 已保存到本机','Soma Loop saved locally')+' · '+saved.unit+' · '+saved.request);
      notice.dataset.somaReceipt=saved.request;notice.setAttribute('role','status');review.append(notice);
    }
    mode.disabled=navigationBusy(v)||mode.dataset.switching==='true';lang.disabled=switchingLanguage||navigationBusy(v);background(v);
    const ready=!!v.state.catalog_revision||Boolean(v.state.allowed_actions?.includes('HISTORY'));space=ready||space;
    // Keep the active source status visible while a confirmation or fetch owns focus.
    if(screen==='sources'&&!free()){
      for(const label of Array.from(content.querySelectorAll<HTMLElement>('[data-source-phase]'))){
        const device=label.dataset.sourcePhase as Device;
        const value=t(...phaseText[sourceStatus(v.state,device).phase]);
        if(label.textContent!==value)label.textContent=value;
      }
    }
    if(!initial||opening||loading||!free())return;
    if(ready&&!checkedAtOpen){void openReadySpace().catch(showError);return}
    if(!space&&emptyKey!==JSON.stringify([v.state.state,v.state.allowed_actions,v.error])){emptySpace();return}
    if(space&&screen==='sources'&&seenSources!==sourceKey(v)){
      const before=scrollBody()?.scrollTop;
      const key=(el:HTMLElement)=>[el.tagName,el.getAttribute('aria-label')??el.textContent?.trim()].join('|');
      const active=document.activeElement;
      const focused=active instanceof HTMLElement&&content.contains(active)?key(active):'';
      const opened=new Set(Array.from(content.querySelectorAll('details[open] > summary'),el=>el.textContent));
      const year=content.querySelector<HTMLInputElement>('.history-start input')?.value;
      const context=v.state.view_context;
      const service=content.querySelector<HTMLElement>('[data-access-form]')?.dataset.service;
      drawSources(form=>{
        if(!service || form.dataset.service!==service || last.state.view_context!==context || !form.isConnected)return;
        restoreControls(form);
      });
      function restoreControls(root:HTMLElement){
        for(const summary of Array.from(root.querySelectorAll('details > summary'))){
          if(opened.has(summary.textContent))(summary.parentElement as HTMLDetailsElement).open=true;
        }
        if(focused && document.activeElement===document.body)
          Array.from(root.querySelectorAll<HTMLElement>('button,summary,select,input')).find(el=>key(el)===focused)?.focus({preventScroll:true});
      }
      restoreControls(content);
      const input=content.querySelector<HTMLInputElement>('.history-start input');
      if(year&&input){input.value=year;input.dispatchEvent(new Event('input'));}
      const scroller=scrollBody();if(before!==undefined&&scroller)scroller.scrollTop=before;
      return;
    }
    const rev=v.state.catalog_revision;
    const midnight=screen==='analysis' && displayedDay!=='' && displayedDay!==localToday();
    if(!midnight&&screen==='analysis'&&sampleContext&&sampleContext===v.state.view_context&&
        !fixtureWindow&&!comparisonProof&&!cards&&!v.error&&v.environment==='SYNTHETIC_TEST'&&older(rev,seenRevision))return;
    if(space&&((rev&&seenRevision&&rev!==seenRevision&&['analysis','data','detail'].includes(screen))||midnight)){
      if(screen==='detail'&&selectedFocus?.type==='observation'&&selectedFocus.point.trace){
        loading=true;void returnFromDetail().catch(showError).finally(()=>{loading=false});return;
      }
      seenRevision=rev??seenRevision;loading=true;void (screen==='analysis'?analysis():screen==='detail'?detail(selectedAsset,detailPage,selectedFocus):directory()).catch(showError).finally(()=>{loading=false;receiptStatus?.()})
    }
  });
  const v=await snap();space=Boolean(v.state.catalog_revision||v.state.allowed_actions?.includes('HISTORY'));
  if(v.offline_rehearsal){
    for(const button of Array.from(document.querySelectorAll('nav button:not([data-page=analysis])')))button.remove();
    mode.remove();keep.remove();why.remove();
    const title=document.querySelector('aside h1');
    if(title)title.textContent=t('PTDS · 离线演练','PTDS · Offline');
  }
  mountDelivery(document.querySelector<HTMLElement>('#pending-action')!,async id=>{
    await detail(id);
    if(screen!=='detail'||selectedAsset!==id)throw Error('HOST_DELIVERY_UNKNOWN');
  },()=>comparingDetail()?'analysis':screen==='detail'?'asset-'+selectedAsset:screen==='sources'?screen+'/'+devicePage():screen+'/'+renderToken);
  initial=true;
  if(space)await openReadySpace();else await navigate(Object.hasOwn(titles,requestedRoute)?requestedRoute:'analysis');
  let polling=false;setInterval(()=>{if(!polling){polling=true;
    const owner=attempt?.sent?attempt:undefined,key=owner?.gate?gateKey(owner.gate):pause?.key;
    void snap().then(v=>{
      if(key&&v.error){
        if(owner&&owner===attempt)owner.poll=v;
        observePause(v,key);receiptStatus?.();
      }
      if(!last.offline_rehearsal&&!opening&&!loading)retryPending()}).catch(e=>{
    if(attempt?.gate&&!attempt.closed){
      // A single poll failure is not the outcome. Re-read before either decision.
      if(attempt.interrupted)retireInput(attempt,false);
      return;
    }
    if(receiptStatus){receiptStatus(true);return}
    if(comparisonProof||sampleContext&&fixtureWindow)clearComparison();
    showError(e);
  }).finally(()=>{polling=false})}},450);
}
