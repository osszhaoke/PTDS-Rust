import {syncControls} from './device_sections.js';
import {historyStart,recentRanges} from './history_start.js';
import {action,button,dom,free,passiveRead,showError,stamp,t} from './catalog_common.js';
import {connectLabel,connectionInfo} from './connection_info.js';
import {site} from './device_regions.js';

interface Interval {start:string;end:string}
export interface PersonalState {
  connected:boolean; enabled:boolean; running:boolean; span:string; error?:string|null;
  start_year?:string|null;
  last?:{id:string;at:string}|null;
  progress?:{outcome:string;checked_unix?:string|null;remaining:Interval[];covered_from?:string;history_page?:boolean}|null;
}
function reason(code:string,connected:boolean){
  switch(code){
    case 'REAUTH_REQUIRED':case 'CREDENTIAL_MISSING':return connected?t('个人密钥已失效或不可用。请在佳明中国检查密钥，再断开并使用有效密钥连接。','Check your personal key in Garmin Connect China, then disconnect and connect with a valid key.'):t('个人密钥已失效或不可用。请在佳明中国核对后重新输入。','This personal key is invalid or unavailable. Check the key in Garmin Connect China and enter it again.');
    case 'PROVIDER_ACCESS_DENIED':return t('佳明中国拒绝读取每日步数。请检查此密钥的数据权限。','Garmin Connect China denied access to daily steps. Check the permissions for this key.');
    case 'PROVIDER_RATE_LIMITED':return t('佳明暂时限制请求频率，请稍后补取。','Garmin is limiting requests. Retry the remaining dates later.');
    case 'GARMIN_NETWORK':return t('未能连上佳明中国，请检查网络后重试。','Could not reach Garmin Connect China. Check the network and try again.');
    case 'GARMIN_KEY_FORMAT':case 'CREDENTIAL_FORMAT':case 'NATIVE_INPUT_EMPTY':return t('请在安全输入框填写完整的个人密钥。','Enter the complete personal key in the secure field.');
    case 'NATIVE_INPUT_TIMEOUT':return t('安全输入已超时，可重新打开。','Secure entry timed out. Open it again to continue.');
    case 'PROVIDER_SCHEMA':case 'GARMIN_PERSONAL_CONFLICT':return t('佳明返回的日期或步数需要核对，可稍后重试。','Garmin returned dates or counts that could not be verified. Try again later.');
    case 'GARMIN_ROUTE_UNAVAILABLE':return t('此空间的大陆个人接入尚未就绪。','Mainland personal access is not ready in this space.');
    default:return t('这次同步未完成，可稍后重试。','Sync did not finish. You can try again later.');
  }
}
export function personalSteps(host:HTMLElement,setup:HTMLElement,onSaveChanged:(connected?:boolean)=>void){
  const entry=dom('section');setup.append(entry);
  const box=dom('section');host.append(box);
  let current:PersonalState|undefined,yearInput='',pending=false,attempted=false,signature='',timer:number|undefined;
  const attached=()=>box.isConnected;
  const poll=()=>{window.clearTimeout(timer);if(attached())timer=window.setTimeout(()=>void read(),current?.running?450:3000);};
  async function read(){
    if(!attached())return;
    try{
      const state=await passiveRead('GARMIN_PERSONAL_STATE',{},attached,free);
      if(attached()&&state?.garmin_personal)update(state.garmin_personal);
    }catch(e){if(attached())showError(e);}
    poll();
  }
  function update(next:PersonalState){
    if(current?.connected!==next.connected||current?.last?.id!==next.last?.id)onSaveChanged(next.connected);
    current=next;const hash=JSON.stringify([next,pending]);
    if(hash!==signature){signature=hash;draw();}
  }
  async function run(op:string,query:Record<string,unknown>={}){
    if(pending)return;
    pending=true;attempted=true;if(current)update(current);
    try{
      const result=await action('GARMIN_PERSONAL_'+op,query);
      if(attached()&&result.garmin_personal)update(result.garmin_personal);
    }catch(e){
      const code=String(e instanceof Error?e.message:e);
      if(attached()&&current){current={...current,error:code==='CANCELLED'?null:code};}
    }finally{pending=false;if(current&&attached()){update(current);poll();}}
  }
  function draw(){
    const p=current;if(!p)return;
    box.replaceChildren();
    const consent=t('先将最近七天的每日步数保存到这台 Mac，再按你选择的最早使用年份补齐历史。','Save the last seven days of daily steps to this Mac first. Choose your first year of use to include earlier history.');
    entry.replaceChildren();
    box.append(dom('p',t('连接状态 · ','Connection · ')+(p.connected?t('已连接','Connected'):t('未连接','Not connected'))));
    box.append(dom('p',t('自动同步 · ','Automatic sync · ')+(p.enabled?t('已开启','On'):p.connected?t('已停止','Stopped'):t('未开启','Off'))));
    const authorised=p.start_year?t('步数，回溯至 ','Daily steps back to ')+p.start_year:t('每日步数 · 最近 ','Daily steps · last ')+p.span+t(' 天',' days');
    const info=connectionInfo('GARMIN',p.enabled?'active':p.connected?'stopped':'disconnected',authorised,t('佳明中国个人 API','Garmin Connect China Personal API'));
    box.append(info);
    const checked=p.progress?.checked_unix;
    if(checked&&Number.isFinite(Number(checked)))box.append(dom('p',t('最近检查','Last check')+' · '+stamp(new Date(Number(checked)*1000).toISOString())));
    if(!p.connected)entry.append(dom('p',consent));
    const controls=dom('div',undefined,'actions');entry.append(controls);
    const cmd=(zh:string,en:string,op:string,query:Record<string,unknown>={},primary=false)=>{
      const b=button(t(zh,en),()=>run(op,query),primary?'primary':undefined);
      b.disabled=pending; controls.append(b);
    };
    if(p.running){
      box.append(dom('p',p.connected?t('正在读取每日步数…','Reading daily steps…'):t('正在核对个人密钥…','Checking the personal key…')));
      if(!p.connected)cmd('取消','Cancel','CANCEL');
    }else if(!p.connected){
      const connect=button(connectLabel(),()=>run('CONNECT',{span:7}),'primary');connect.disabled=pending;controls.append(connect);
      controls.append(button(t('获取个人密钥','Get a personal key'),()=>site('garmin_personal_cn')));
    }
    if(p.connected&&p.enabled){
      const progress=p.progress;
      if(!p.running)entry.append(recentRanges([7,14,30],span=>run('SYNC',{span,recent:true})));
      entry.append(dom('p',t('目标范围','Selected range')+' · '+(p.start_year?t('从 ','From ')+p.start_year:t('最近 '+p.span+' 天','Last '+p.span+' days'))));
      const period=progress?.remaining?.[0];if(period)entry.append(dom('p',t('本次读取区间','Sync window')+' · '+period.start+' – '+period.end));
      if(p.start_year){
        const text=progress?.covered_from && progress.covered_from <= p.start_year+'-01-01'
          ?t('历史已核对至 ','History checked through ')+p.start_year+'-01-01'
          :progress?.covered_from?t('历史已核对至 ','History checked back to ')+progress.covered_from:t('先读取最近七天，再补齐历史。','Reading the last seven days before earlier history.');
        entry.append(dom('p',text));
      }
      if(!p.running){
        entry.append(historyStart('Garmin',yearInput,year=>run('HISTORY',{year}),value=>{yearInput=value;}));
      }
    }
    if(p.connected){
      syncControls(box,p.enabled,p.running||pending,
        ()=>run('SYNC',{span:Number(p.span)}),()=>run('STOP'),()=>run('RESUME'));
      box.append(button(t('断开连接','Disconnect'),()=>run('DISCONNECT')));
    }
    const outcome=p.progress?.outcome;
    if(p.error || (outcome && !['SAVED','PARTIAL','EMPTY','UP_TO_DATE','FETCHING','MISSING_STEPS'].includes(outcome))){
      const message=dom('p',reason(p.error||outcome!,p.connected));message.setAttribute('role','status');(p.connected?box:entry).append(message);
    }else if(!p.running&&outcome==='MISSING_STEPS')box.append(dom('p',t('佳明已回传日期，尚未给出步数。','Garmin returned dates without step counts.')));
    else if(!p.running&&outcome==='EMPTY')box.append(dom('p',t('所选时段暂无回传记录。','No records were returned for the selected dates.')));
    else if(!p.running&&outcome==='UP_TO_DATE')box.append(dom('p',t('无变化','No change')));
  }
  box.append(dom('p',t('正在检查个人接入条件…','Checking personal access…')));void read();
}
