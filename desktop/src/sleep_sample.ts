import {button,dom,t} from './catalog_common.js';

type Outcome='COMMITTED'|'FAILED'|'CANCELLED'|'UNCHANGED'|'PENDING'|'INTERRUPTED'|'UNKNOWN';
export interface SleepSample {
  from:string; until:string; zone:string; file:string|null; foreground:string|null;
  file_state:Outcome|null; foreground_state:Outcome|null; both_committed:boolean;
  checked?:'OURA_EXPORT'|'WHOOP'; checked_request?:string; verified?:string; queried?:string;
  pair_binding?:string; pair_until?:string;
  new_input:boolean; input_until:string; fields_unavailable?:boolean;
}

// Never infer success from a number, a checked preview, or another source.
export function bothSaved(info:SleepSample){
  return info.both_committed===true&&!!info.file&&!!info.foreground&&info.file!==info.foreground&&
    info.file_state==='COMMITTED'&&info.foreground_state==='COMMITTED';
}
// Receipt state alone cannot attest the common purpose. Match the exact
// two originals as well as the host's digest, lifetime and selected dates.
export function pairKey(info?:SleepSample){
  if(!info||!bothSaved(info)||!info.pair_binding||!/^[a-f0-9]{64}$/.test(info.pair_binding)
      ||!info.pair_until||!(Date.parse(info.pair_until)>Date.now()))return;
  return JSON.stringify([info.file,info.foreground,info.pair_binding,info.pair_until,info.from,info.until,info.zone]);
}
export function newInput(info:SleepSample){
  const limit=Number(info.input_until);
  return info.new_input===true&&Number.isSafeInteger(limit)&&Date.now()<limit*1000;
}
function outcome(state:Outcome|null,verified:boolean){
  switch(state){
    case 'COMMITTED':return verified?t('按号查回，已保存','Verified by ID, saved'):t('已提交，已保存','Committed and saved');
    case 'FAILED':return t('保存失败，未提交','Save failed, not committed');
    case 'CANCELLED':return t('已取消，未提交','Cancelled, not committed');
    case 'UNCHANGED':return t('内容未变，未新增','Unchanged, no new save');
    case 'INTERRUPTED':return t('已中断，按原号待核','Interrupted, verify by ID');
    default:return t('已领号，待核提交结果','Request issued, outcome pending');
  }
}

// After native focus scrolling, reveal as much of the ID as fits above the
// focused control. On shorter screens leave the scroll position user-controlled.
function showRequest(control:HTMLButtonElement,number:HTMLElement){
  if(document.activeElement!==control||!matchMedia('(max-width:520px)').matches)return;
  if(control.matches(':active')&&control.closest('.sleep-sample')?.querySelector('#receipt-status'))return;
  const body=control.closest<HTMLElement>('#workspace-body');
  if(!body)return;
  const top=body.getBoundingClientRect().top+body.clientTop;
  const clipped=top+8-number.getBoundingClientRect().top;
  const spare=top+body.clientHeight-control.getBoundingClientRect().bottom-8;
  if(clipped>0&&spare>0)body.scrollTop-=Math.min(clipped,spare);
}

export function sleepSample(info:SleepSample,run:(op:string,request?:string)=>Promise<void>){
  const region=dom('section',undefined,'sleep-sample');
  const title=t('主睡横评 · 离线合成样本','Main sleep · offline samples');
  region.setAttribute('aria-label',title);
  region.append(dom('h3',title),
    dom('p',info.from+' — '+info.until+' · '+info.zone+t(' · 仅工程环境，不连接设备',' · Engineering only, no device access')));
  const allow=newInput(info);
  // A number alone cannot attribute a lookup to one of two matching rows.
  const sameId=!!info.file&&info.file===info.foreground;
  for(const file of [true,false]){
    const row=dom('div',undefined,'sleep-source');
    const id=file?info.file:info.foreground;
    const status=file?info.file_state:info.foreground_state;
    const source=file?'Oura':'WHOOP';
    const kind=file?'SAMPLE_FILE':'SAMPLE_WHOOP';
    const checked=info.checked===(file?'OURA_EXPORT':'WHOOP');
    const label=dom('div');
    label.append(dom('strong',file?t('Oura 官方格式 CSV','Oura export CSV'):t('WHOOP 前台睡眠','WHOOP foreground sleep')));
    const details=file?t('整份文件 · 6 段主睡，1 段小睡','Whole file · 6 main sleeps, 1 nap'):
      t('固定响应 · 2 页，仅读取睡眠','Fixed response · 2 pages, sleep only');
    const number=dom('small',id?t('保存请求号 ','Save request ')+id:details);
    label.append(number);
    const stage=dom('span',sameId&&status==='COMMITTED'?t('请按来源核对原号','Verify the ID by source'):
      id?outcome(status,!sameId&&info.verified===id):!allow?t('暂停新增','New input paused'):
      checked?t('已检查，未保存','Checked, unsaved'):t('未保存','Unsaved'));
    if(id&&!sameId&&info.queried===id&&status!=='COMMITTED')stage.prepend(t('按号查回 · ','Checked by ID · '));
    stage.setAttribute('role','status');
    stage.setAttribute('aria-label',source+' · '+stage.textContent);
    row.append(label,stage);
    if(id||allow){
      const caption=id?t('核对原号','Verify request'):checked?t('保存','Save'):
        file?t('选用并检查','Select and check'):t('检查','Check');
      const next=button(caption+' '+source,async()=>{
        if(next.disabled||!next.isConnected)return;
        next.disabled=true;
        try{await run(kind+(id?'_LOOKUP':checked?'_SAVE':'_CHECK'),id??undefined)}finally{next.disabled=false}
      },id?undefined:'primary');
      next.dataset.sample=kind;
      if(id)next.addEventListener('focus',()=>queueMicrotask(()=>showRequest(next,number)));
      row.append(next);
    }
    region.append(row);
  }
  if(sameId)region.append(dom('p',t('两路显示同一请求号。横评需要两个不同的原号，请分别按来源核对，不重发。',
    'Both sources show the same request ID. Comparison needs distinct IDs. Check each source separately without resending.')));
  else if(info.file||info.foreground)region.append(dom('p',bothSaved(info)?
    t('两路已提交。两份原号可分别核对，横评另核本人、用途和主睡依据。','Both saved. Check each ID separately. Comparison also requires subject, purpose and sleep evidence.'):
    t('已领号的来源只按原号查询，不重发。两路均已提交后才能核对横评依据。',
      'Issued requests are lookup only. Both sources must commit before pairing can be checked.')));
  else if(allow)region.append(dom('p',t('逐路检查并确认保存。','Check and confirm each source separately.')));
  if(!allow)region.append(dom('p',t('当前暂停新增。已有记录按原号和原有用途另核。','New input is paused. Check existing receipts and permitted uses separately.')));
  return region;
}
