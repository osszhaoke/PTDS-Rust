import {action,button,card,dom,free,notify,shortReceipt,t} from './catalog_common.js';
import {developerMode} from './interface_mode.js';

export interface Delivery {ticket:string;request:string;operation:string;original:string;state:string}
type OpenAsset=(id:string)=>Promise<void>;
type Outcome='saved'|'not-saved'|'unresolved';
let marker:Delivery|null=null, uncertain=false, working=false;
let banner:HTMLElement, openAsset:OpenAsset, route:()=>string;
let noticeRoute='', attempts=0, nextLookup=0;
let expected:{ticket:string;operation:string}|null=null;

export function displayDelivery(){
  if(!banner)return;
  banner.replaceChildren();
  const relevant=noticeRoute!==''&&route()===noticeRoute || !!marker&&route()==='asset-'+marker.original;
  banner.hidden=(!marker&&!uncertain)||(!developerMode()&&!relevant);
  if(banner.hidden)return;
  if(!developerMode()){
    banner.append(dom('p',t('暂时无法显示保存结果。','Save status is temporarily unavailable.')));
    return;
  }
  const panel=card(t('保存诊断','Save diagnostics'));
  if(marker)panel.append(shortReceipt(marker.request));
  panel.append(button(t('查询上次保存结果','Look up the last save'),async()=>{await recoverDelivery(openAsset)}));
  banner.append(panel);
}
export function mountDelivery(element:HTMLElement,open:OpenAsset,currentRoute:()=>string){
  banner=element;openAsset=open;route=currentRoute;displayDelivery();
}
function pending(){
  uncertain=true;
  const delay=[1000,3000,10000,30000,60000][Math.min(attempts++,4)];
  nextLookup=Date.now()+delay;displayDelivery();
}
function clear(){
  marker=null;uncertain=false;expected=null;noticeRoute='';attempts=0;nextLookup=0;displayDelivery();
}
async function lookup():Promise<Delivery|null>{
  const state=await action('CATALOG_DELIVERY',{});
  if(!Object.hasOwn(state,'catalog_delivery'))throw Error('HOST_DELIVERY_UNKNOWN');
  marker=state.catalog_delivery??null;
  if(marker&&expected&&(marker.ticket!==expected.ticket||marker.operation!==expected.operation))throw Error('CATALOG_RECOVERY_REQUIRED');
  return marker;
}
async function deliver(d:Delivery,open:OpenAsset):Promise<Outcome>{
  if(d.state!=='COMMITTED'&&d.state!=='ABSENT_CONFIRMED'){pending();return 'unresolved'}
  if(d.state==='COMMITTED'){
    const target='asset-'+d.original;
    if(!noticeRoute||route()===noticeRoute||route()===target){
      await open(d.original);
      if(route()!==target)throw Error('HOST_DELIVERY_UNKNOWN');
    }else{
      const verified=await action('CATALOG_DETAIL',{original:d.original,offset:0});
      if(verified.asset?.original!==d.original)throw Error('HOST_DELIVERY_UNKNOWN');
    }
  }
  await action('CATALOG_ACK',{request:d.request,ticket:d.ticket});
  clear();
  if(d.state==='ABSENT_CONFIRMED')notify(t('这次操作没有保存。','This action was not saved.'));
  return d.state==='COMMITTED'?'saved':'not-saved';
}
async function recoverDelivery(open:OpenAsset):Promise<Outcome|'empty'>{
  if(working)return 'unresolved';
  working=true;
  try{
    const d=await lookup();
    if(d)return await deliver(d,open);
    if(expected){pending();return 'unresolved'}
    clear();return 'empty';
  }catch{pending();return 'unresolved'}
  finally{working=false}
}
export function checkAtOpen(){return recoverDelivery(openAsset)}
export function retryPending(){
  if(uncertain&&!working&&free()&&attempts<6&&Date.now()>=nextLookup)void recoverDelivery(openAsset);
}
export async function submitCatalog(operation:string,query:Record<string,unknown>,open:OpenAsset):Promise<Outcome>{
  if(working)return 'unresolved';
  if(marker||uncertain){const result=await recoverDelivery(open);return result==='empty'?'not-saved':result}
  working=true;noticeRoute=route();
  try{
    const outstanding=await lookup();
    if(outstanding)return await deliver(outstanding,open);
    const ticket=crypto.randomUUID().replaceAll('-','');
    expected={ticket,operation};
    let failed:unknown;
    try{await action(operation,{...query,catalog_ticket:ticket})}catch(error){failed=error}
    const d=await lookup();
    if(d)return await deliver(d,open);
    if(failed){
      const code=String(failed instanceof Error?failed.message:failed);
      if(['CANCELLED','CONFIRMATION_DECLINED','CONFIRMATION_EXPIRED','INVALID_QUERY','INVALID_VALUE','VERSION_CONFLICT','ACTION_NOT_AVAILABLE','CATALOG_ORIGIN_CHANGED','GRANT_BINDING_MISMATCH','GRANT_NOT_ACTIVE','SOURCE_NOT_ADMITTED','MANUAL_INPUT_INVALID','REPORT_INVALID','REPORT_REVIEW_REQUIRED','CANCELLED_NOT_COMMITTED','PREVIEW_EXPIRED'].includes(code)){
        clear();throw failed;
      }
    }
    pending();return 'unresolved';
  }catch(error){
    if(!noticeRoute)throw error;
    pending();return 'unresolved';
  }finally{working=false}
}
