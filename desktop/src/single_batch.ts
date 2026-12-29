// Only foreground host actions. No credential, path, subject or endpoint in IPC.
import {action,button,card,describeError,dom,field,group,label,last,notify,t} from './catalog_common.js';
import type {Device} from './source_status.js';

type Span = {start_day:string; end_day:string; zone:string};
type LocalResult = {request?:string|null; state:string; count?:number; outcome?:string};
export type Batch = {
  file:boolean; sleep:boolean; reason:string; original?:string|null; file_cancelled?:boolean;
  checked?:Span|null; lookup?:LocalResult|null; lookup_provider?:Device;
  native_picker?:boolean; host_restricted?:boolean;
};
type OpenAsset=(id:string)=>Promise<void>;
const number=/^[0-9a-f]{32}$/;
let selected:Device|undefined;
let draft={start_day:'',end_day:''};
let sending=false;

// Transient editor only. Receipt content and the View target always come
// from the host. An unrelated repaint must not replace an edit with a hit.
type Lookup={device:Device; context?:string; edit?:string; pending?:{request?:string};
  uncertain?:{request:string;sent:boolean}; latestError?:{sent:boolean}; redraw?:()=>void;
  focus?:'number'|'exact'|'latest'; range?:[number|null,number|null]};
let editor:Lookup|undefined;

function blocked(device:Device,info:Batch|undefined) {
  const file=device==='OURA';
  if(!info || !(file?info.file:info.sleep))return file?
    t('当前配置未开放 Oura 官方文件导入。','This configuration does not allow Oura file import.'):
    t('当前配置未开放 WHOOP 前台单次睡眠读取。','This configuration does not permit a single foreground sleep read.');
  if(info.host_restricted)return t('此工程环境未开放这项操作。','This action is unavailable in this build.');
  if(info.original && info.lookup?.request===info.original && info.lookup.state==='COMMITTED')
    return t('本机已核到该原号的保存记录，不重复保存。','This number matches a local save. Do not save it again.');
  if(info.original)return t('原号可能来自历史记录，不能据此认定本次已保存。请在本机核对，查空或未决都不要重发。','This number may be from an earlier request. It does not prove a new save. Check locally. Do not resend if missing or pending.');
  if(info.reason==='REAUTH_REQUIRED')return t('请先在 WHOOP 设备页确认本人的只读睡眠连接。','First verify your read-only sleep connection on the WHOOP page.');
  if(info.reason==='RECEIPT_UNAVAILABLE')return t('上次结果尚未查明。请按原号核对，不要重发。','The previous result is unknown. Check the original number. Do not resend.');
  if(info.reason==='QUERY_ORIGINAL_AUTH_FIRST')return t('请先在设备页核对原授权结果。','Check the original authorisation on the device page first.');
  if(info.reason==='RUNTIME_ACCESS_DISABLED')return t('当前许可不允许新增读取。','The current permission does not allow new reads.');
  if(!file && (last.state.whoop_sleep?.paused || info.reason==='WHOOP_SLEEP_PAUSED'))
    return t('睡眠读取已暂停。已保存的记录仍可查回。','Sleep reads are paused. Saved records remain available.');
  if(file && !info.native_picker)return t('此平台没有可用的原生 CSV 选择器。','This platform has no supported native CSV picker.');
  if(info.reason!=='READY')return t('暂时无法核定本次读取。','This read could not be verified.');
  return '';
}

function resultLine(receipt:LocalResult) {
  if(receipt.state==='COMMITTED' && receipt.count!==undefined)
    return t('已保存 · '+receipt.count+' 条记录','Saved · '+receipt.count+(receipt.count===1?' record':' records'));
  if(receipt.state==='NOT_FOUND')return t('本机未查到对应保存。请核对原号，不要重发。','No local match. Verify the original number. Do not resend.');
  if(receipt.outcome==='UNCHANGED')return t('没有新内容。','No changes.');
  if(receipt.state==='CANCELLED')return t('这笔保存已取消。','This save was cancelled.');
  if(receipt.state==='FAILED')return t('这笔保存未完成。','This save failed.');
  if(receipt.state==='INTERRUPTED')return t('这笔保存已中断。','This save was interrupted.');
  return t('结果仍待核对，请稍后按原号查回，不要重发。','Outcome pending. Check this number again later. Do not resend.');
}

export function singleBatch(show:()=>void,openAsset?:OpenAsset,fixed?:Device){
  const info=last.state.single_batch;
  const parent=card();
  const heading=dom('div',undefined,'batch-head');
  heading.append(dom('h3',t('单次读取与查回','One-time reads and receipts')));
  parent.append(heading);
  parent.classList.add('single-batch');
  const device=fixed??selected??(info?.sleep?'WHOOP':'OURA');
  const file=device==='OURA';
  const context=last.state.view_context;
  if(!context||context!==editor?.context||editor?.device!==device)editor=undefined;
  const has=(name:string)=>last.state.allowed_actions?.includes(name)===true;
  const original=(file ? info?.file : info?.sleep) ? info?.original : undefined;
  const checked=file?undefined:info?.checked;
  const title=(isFile:boolean)=>isFile?t('Oura 官方文件','Oura official file'):t('WHOOP 单次睡眠','WHOOP sleep check');
  if(!fixed){
    const choices=group();
    for(const id of ['OURA','WHOOP'] as const){
      const choice=button(title(id==='OURA'),()=>{
        selected=id;
        const next=singleBatch(show,openAsset);
        parent.replaceWith(next);
        next.querySelector<HTMLButtonElement>('[aria-pressed=true]')?.focus({preventScroll:true});
      },device===id?'primary':'');
      choice.setAttribute('aria-pressed',String(device===id));
      choices.append(choice);
    }
    choices.classList.add('batch-choices');
    heading.append(choices);
  }else heading.append(dom('strong',title(file)));
  const notice=dom('p');notice.setAttribute('role','status');notice.setAttribute('aria-live','polite');
  const busy=!file && info?.sleep && (info.reason==='BUSY' ||
    ['SYNCING','CHECKING'].includes(last.state.providers?.WHOOP?.state??''));
  async function run(name:string,args?:Record<string,unknown>){
    if(sending||!parent.isConnected)return;
    sending=true;notify('');
    try {await action(name,args);}
    catch(e){notify(describeError(e));}
    finally {sending=false;if(parent.isConnected)show();}
  }

  const stop=()=>button(t('取消本次操作','Cancel this operation'),()=>run('CANCEL'));
  const reason=blocked(device,info);
  const first=file?'OURA_EXPORT_PICK':'WHOOP_SLEEP_CHECK';
  const attempt=last.state.connector_activity?.WHOOP;
  if(!file && info?.sleep && !busy && attempt?.phase==='FINISHED' && attempt.code &&
    !['COMMITTED','CHECKED','UNCHANGED','CANCELLED'].includes(attempt.code)){
    parent.append(dom('p',t('上次睡眠读取 · ','Last sleep read · ')+describeError(attempt.code)));
  }
  if(busy){
    notice.textContent=original?t('正在核对睡眠，保存结果待查。','Checking sleep. The save is not yet confirmed.'):t('正在检查，尚未保存。','Checking. Nothing has been saved.');
    if(has('CANCEL'))parent.append(stop());
  }else if(reason)notice.textContent=reason;
  else if(checked){
    notice.textContent=t('已检查，未保存','Checked, not saved')+' · '+checked.start_day+' – '+checked.end_day+' · '+checked.zone;
    const save=button(t('确认并保存睡眠','Review and save sleep'),()=>run('WHOOP_SLEEP_SAVE',
      {start_day:checked.start_day,end_day:checked.end_day}),'primary');
    save.disabled=!has('WHOOP_SLEEP_SAVE');
    parent.append(dom('p',t('确认后将再次读取同一时段并核验。更换日期请先取消。','Confirmation reads the same period again. Cancel to change dates.')),group(save,stop()));
  }else if(has(first)){
    const start=field('date',draft.start_day),end=field('date',draft.end_day);
    const read=button(file?t('选择官方 CSV','Choose official CSV'):t('检查睡眠','Check sleep'),async()=>{
      if(!start.reportValidity()||!end.reportValidity())return;
      await run(first,{start_day:start.value,end_day:end.value});
    },'primary');
    for(const f of [start,end]){
      f.required=true;
      f.oninput=()=>{draft={start_day:start.value,end_day:end.value};};
    }
    parent.append(dom('p',t('只选本人同一时段，最多 7 个已结束的本地日期。不同配置间不能自动核实本人和时段，请分别确认。','Use your data for the same 1–7 completed local dates. Verify ownership and dates separately. The two configurations cannot cross-check them.')),
      group(label(t('开始日期','From'),start),label(t('结束日期','Through'),end),read));
    notice.textContent=file?t('整份原件会保留。日期不明、超范围或含未支持列，整份不存。','The whole CSV is retained. Unclear dates, out-of-range rows or unsupported columns prevent saving.'):
      t('只读睡眠，起止都须在所选日期内。检查不保存记录，也不会开启自动同步。','Sleep only. Both endpoints must fall within the dates. Checking saves no readings and never starts automatic sync.');
  }else notice.textContent=t('现在不能读取。','Reading is unavailable right now.');
  if(file && info?.file_cancelled && !original){
    parent.append(dom('p',describeError('CANCELLED_NOT_COMMITTED')));
  }
  parent.append(notice);
  const byId=file?'OURA_EXPORT_QUERY':'WHOOP_RECEIPT';
  const latest=file?'OURA_EXPORT_QUERY':'WHOOP_SAVES';
  if(!info?.host_restricted && (has(byId)||has(latest))){
    const answer=info?.lookup_provider===device?info.lookup:null;
    const local=dom('div',undefined,'batch-local');
    local.dataset.source=device;
    const model=editor??={device,context};
    const input=field('text',model.edit??model.pending?.request??model.uncertain?.request??answer?.request??original??'');
    const feedback=dom('p',undefined,'lookup-status');feedback.setAttribute('role','status');
    function explain(){
      const notes:string[]=[];
      if(model.pending)notes.push(model.pending.request?
        t('正在按原请求查回，请稍候。','Looking up the original request. Please wait.'):
        t('正在查最近一笔，请稍候。','Looking up the latest local result.'));
      const failed=model.uncertain;
      if(failed)notes.push(failed.request+' '+(failed.sent?
        t('查询已发，结果未核实。请核对号码后手动查回。','Lookup sent, result unverified. Verify the number and search manually.'):
        t('查询是否送达未核实。请核对号码。','Lookup delivery unverified. Check the number.')));
      if(model.latestError)notes.push(model.latestError.sent?
        t('最近一笔的查询已发，结果未核实。','Latest lookup sent, result unverified.'):
        t('最近一笔的查询是否送达未核实。','Delivery of the latest lookup is unverified.'));
      if(model.edit&&model.edit!==failed?.request&&model.edit!==model.pending?.request)
        notes.push(t('新号码尚未发送。请核对后再按原号查回。','The edited number was not sent. Verify it and search again.'));
      feedback.textContent=notes.join(' ');
    }
    const repaint=()=>{if(parent.isConnected)show()};
    if(model.pending)model.redraw=repaint;
    async function lookup(name:string,request?:string){
      if(model.pending||sending||!parent.isConnected||editor!==model||last.state.view_context!==context)return;
      const trace={context,sent:false};
      // Both Oura queries use the same action. Only an exact lookup submits the editor.
      model.pending={request};sending=true;model.redraw=repaint;
      if(request){model.edit=undefined;model.uncertain=undefined}
      else model.latestError=undefined;
      const unresolved=()=>{
        if(request)model.uncertain={request,sent:trace.sent};
        else model.latestError={sent:trace.sent};
      };
      explain();notify('');
      try{
        const result=(await action(name,request?{request}:undefined,trace)).single_batch;
        if(result?.lookup_provider!==device||!result.lookup||request&&result.lookup.request!==request)
          unresolved();
      }catch{
        unresolved();
      }finally{
        model.pending=undefined;sending=false;
        const redraw=model.redraw;model.redraw=undefined;
        if(editor===model){
          if(last.state.view_context!==context)editor=undefined;
          redraw?.();
        }
      }
    }
    input.autocomplete='off';input.spellcheck=false;
    input.setAttribute('autocapitalize','none');
    const exact=button(t('按原号查回','Find by number'),()=>lookup(byId,input.value));
    exact.disabled=!has(byId)||!number.test(input.value);
    const recent=button(t('查最近一笔','Latest local result'),()=>lookup(latest));
    exact.dataset.lookup='exact';recent.dataset.lookup='latest';
    recent.disabled=!has(latest);
    if(original && answer?.request && answer.request!==original)
      local.append(dom('p',t('本机待核原号（可能为旧号）','Number to verify (possibly historical)')+' · '+original));
    const response=dom('div',undefined,'batch-answer');
    explain();
    // A redraw can happen while the first lookup is still pending. Follow
    // the active control only until the user chooses another destination.
    const controls={number:input,exact,latest:recent};
    for(const key of ['number','exact','latest'] as const){
      const el=controls[key];
      el.addEventListener('focus',()=>{model.focus=key});
      el.addEventListener('blur',e=>{
        if(model.focus!==key)return;
        if(el===input)model.range=[input.selectionStart,input.selectionEnd];
        if(e instanceof FocusEvent&&e.relatedTarget)model.focus=undefined;
        else queueMicrotask(()=>{if(el.isConnected&&document.activeElement!==el&&model.focus===key)model.focus=undefined});
      });
    }
    queueMicrotask(()=>{
      if(!model.focus||editor!==model||!parent.isConnected||last.state.view_context!==context)return;
      const active=controls[model.focus];
      if(document.activeElement===document.body)active.focus({preventScroll:true});
      if(active===input&&document.activeElement===input&&model.range)input.setSelectionRange(...model.range);
    });
    input.oninput=()=>{
      model.edit=input.value;
      explain();
      exact.disabled=!has(byId)||!number.test(input.value);
    };
    input.onkeydown=e=>{
      if(e.key!=='Enter'||e.isComposing)return;
      e.preventDefault();
      if(!e.repeat&&!model.pending&&!exact.disabled)exact.click();
    };
    const tag=t('本机保存原号（32 位）','Local save number (32 characters)');
    input.setAttribute('aria-label',tag);
    local.append(group(label(tag,input),exact,recent),feedback,response);
    if(answer){
      const line=dom('p',(answer.request?t('查询原号 ','Result for ')+answer.request+' · ':'')+resultLine(answer));
      line.setAttribute('role','status');
      line.setAttribute('aria-live','polite');
      response.append(line);
      const id=answer.request;
      if(answer.state==='COMMITTED'&&id&&number.test(id)&&openAsset){
        const open=button(t('查看这笔记录','View this save'),()=>openAsset(id));
        open.dataset.returnKey=id;
        response.append(open);
      }
    }
    parent.append(local);
  }else{
    editor=undefined;
    parent.append(dom('small',t('此配置下无法查回该来源的保存。','Local lookup for this source is unavailable here.')));
  }
  return parent;
}
