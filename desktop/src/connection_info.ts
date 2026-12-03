import {dom,t} from './catalog_common.js';
import type {CloudBrand} from './device_regions.js';

export const connectLabel=()=>t('连接并同步','Connect and sync');
type InfoBrand=CloudBrand|'EIGHT_SLEEP';
type Permission='active'|'stopped'|'disconnected'|'unconfirmed'|'saved';
const status:Record<Permission,[string,string]>={
  active:['已同意自动同步。','Automatic sync is authorised.'],
  stopped:['同步已停止。已保存的记录可在本机查看。','Sync is stopped. Saved records remain available on this Mac.'],
  disconnected:['尚未启用自动同步。','Automatic sync has not been enabled.'],
  saved:['此观测已保存在当前空间。当前连接权限可在设备卡核对。','This observation was saved in this space. Check the device card for current connection permissions.'],
  unconfirmed:['当前授权状态待核对。','The current authorisation is unconfirmed.']
};
const measures:Record<InfoBrand,[string,string]>={
  EIGHT_SLEEP:['睡眠按账号归属日记录，床体数据保留本人床侧。','Sleep uses the account date. Pod readings retain your bed side.'],
  GARMIN:['每日步数按 Garmin Connect 账号的记录日期保存。','Daily steps use the date reported by your Garmin Connect account.'],
  WHOOP:['步数按生理周期记录，周期可跨午夜。睡眠按段保存。','Steps cover a physiological cycle, which can cross midnight. Sleep is saved per episode.'],
  OURA:['每日步数使用 Oura 的归属日，睡眠按段保存。','Daily steps use Oura’s assigned day. Sleep is saved per episode.']
};
let sequence=0;
interface Disclosure {brand:InfoBrand; pinned:boolean; focused:boolean; dismissed:boolean}
let deviceDisclosure:Disclosure|undefined;
export function leaveConnectionInfo(){deviceDisclosure=undefined;}
export function connectionInfo(brand:InfoBrand,permission:Permission,scope:string,origin:string){
  const wrap=dom('div',undefined,'connection-info'),trigger=dom('button',t('授权与数据来源','Authorisation and data source'));
  trigger.type='button';
  const panel=dom('div',undefined,'connection-explanation');
  panel.id='connection-info-'+(++sequence);
  trigger.setAttribute('aria-controls',panel.id);
  const render=(open:boolean)=>{panel.hidden=!open;trigger.setAttribute('aria-expanded',String(open));};
  // A status refresh may replace this card while the person is reading it.
  // Each chart has its own explanation; device navigation clears the selection.
  const device=permission!=='saved';
  const state:Disclosure=device && deviceDisclosure?.brand===brand?deviceDisclosure:
    {brand,pinned:false,focused:false,dismissed:false};
  if(device)deviceDisclosure=state;
  const show=()=>{if(!state.dismissed)render(true);};
  const leave=()=>{if(!state.pinned&&!wrap.matches(':hover')&&!wrap.contains(document.activeElement))render(false);};
  trigger.onfocus=()=>{state.focused=true;show();};wrap.onpointerenter=e=>{if(e.pointerType==='mouse')show();};
  wrap.onpointerleave=()=>{state.dismissed=false;leave();};
  wrap.addEventListener('focusout',e=>{
    if(wrap.contains(e.relatedTarget as Node|null))return;
    // WebKit can send focusout with no next target during replacement.
    queueMicrotask(()=>{
      if(!wrap.isConnected || wrap.contains(document.activeElement))return;
      state.focused=false;state.pinned=false;state.dismissed=false;render(false);
    });
  });
  trigger.onclick=()=>{state.pinned=!state.pinned;state.dismissed=!state.pinned;render(state.pinned);};
  wrap.onkeydown=e=>{if(e.key==='Escape'){state.pinned=false;state.dismissed=true;render(false);trigger.focus();e.stopPropagation();}};
  const permissions=dom('section'),provenance=dom('section');
  permissions.append(dom('strong',t('授权','Authorisation')),dom('p',t(...status[permission])+' '+scope));
  provenance.append(dom('strong',t('数据来源','Data source')),dom('p',origin+' · '+t(...measures[brand])));
  panel.append(permissions,provenance);wrap.append(trigger,panel);
  render((state.pinned||state.focused)&&!state.dismissed);
  if(state.focused)requestAnimationFrame(()=>{if(wrap.isConnected&&document.activeElement===document.body)trigger.focus({preventScroll:true});});
  return wrap;
}
