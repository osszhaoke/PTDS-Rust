import {passiveRead,button,card,dom,last,pageHeader,t,type State} from './catalog_common.js';
import {sourceStatus} from './source_status.js';

export const brands=['GARMIN','WHOOP','OURA','EIGHT_SLEEP','SOMA'] as const;
export type Brand=typeof brands[number];
export type DevicePage='overview'|'brands'|Brand;
export function brandLabel(brand:Brand){
  return {GARMIN:'Garmin',WHOOP:'WHOOP',OURA:'Oura',EIGHT_SLEEP:'Eight Sleep',SOMA:'Soma Loop'}[brand];
}
function initial():DevicePage{
  const route=location.hash.split('/');
  if(route[0]!=='#sources'||route[1]!=='devices')return 'overview';
  return brands.find(b=>b===route[2])??'brands';
}
let current=initial();
let adding:Brand|undefined;
let confirmed:State|undefined;
export function addingDevice(brand:Brand){return adding===brand;}
export function finishAdding(brand:Brand){if(adding===brand)adding=undefined;}

export type Band='band-a'|'band-b';
let band:Band = current==='SOMA' && location.hash.split('/')[3]==='band-b'?'band-b':'band-a';
export function selectedBand(){return band;}
export function selectBand(next:Band){band=next;if(current==='SOMA')keepDeviceRoute();}
export function resetBand(){band='band-a';}
export function devicePage(){return current;}
export function setDevicePage(page:DevicePage){if(page!==adding)adding=undefined;current=page;keepDeviceRoute();}
export function keepDeviceRoute(){
  const fragment=current==='overview'?'#sources':current==='brands'?'#sources/devices':'#sources/devices/'+current+(current==='SOMA'?'/'+band:'');
  if(location.hash!==fragment)history.replaceState(null,'',fragment);
}
export function renderPicker(parent:HTMLElement,go:(page:DevicePage)=>void|Promise<void>,spaceReady:boolean){
  const list=dom('div',undefined,'sources-grid');
  parent.replaceChildren(pageHeader(t('设备','Devices'),()=>go('overview')),list);
  const readLocal=spaceReady && last.device_exercise;
  const context=last.state.view_context;
  if(!spaceReady||!context||confirmed?.view_context!==context)confirmed=undefined;
  const isHere=()=>list.isConnected && devicePage()==='brands' && last.state.view_context===context;
  const rows=new Map<Brand,HTMLElement>();
  for(const brand of brands){const row=card();row.classList.add('brand-row');rows.set(brand,row);list.append(row)}
  function draw(state?:State){
    for(const [brand,row] of rows){
      const name=brandLabel(brand);
      if(spaceReady&&!state){row.replaceChildren(dom('strong',name),dom('small',t('读取中','Loading')));continue;}
      const units=state?.device_connections;
      const account=spaceReady && (brand==='OURA'||brand==='WHOOP')?sourceStatus(state!,brand):undefined;
      const samples=brand==='SOMA'?['band-a','band-b']:['garmin-cn','garmin-global','garmin-demo'];

      const paired=(brand==='GARMIN'||brand==='SOMA'?samples:[]).filter(unit=>['ACTIVE','PAUSED','INTERRUPTED'].includes(units?.[unit]??''));
      const pending=account?.phase==='authorizing'||account?.authorisationUnresolved;
      const connected=account?.connected||paired.length>0||(brand==='GARMIN' && state?.garmin_connected)||(brand==='EIGHT_SLEEP' && state?.eight_connected);
      const titles=brand==='GARMIN'?['Garmin','Garmin Personal API']:[name+' API',name];
      const hasSaved=state?.saved_device_sources?.some(title=>titles.includes(title))??false;
      const label=account?.reconnect ? t('重新授权','Reauthorise') :
        connected ? t('同步','Sync') : hasSaved ? t('查看历史','View history') : t('接入','Connect');
      const open=button(label,()=>{
        if(!connected && !pending && !hasSaved)adding=brand;
        if(brand==='SOMA' && paired.length && !paired.includes(band))selectBand(paired[0] as Band);
        return go(brand);
      },'primary');
      open.setAttribute('aria-label',name+' · '+label);
      row.replaceChildren(dom('strong',name),open);
      if(account?.authorisationUnresolved)row.append(dom('small',t('连接状态待核对','Connection unconfirmed')));
      else if(pending)row.append(dom('small',t('正在等待授权','Awaiting authorisation')));

    }
  }
  draw(confirmed);
  async function read(){
    try{
      const state=await passiveRead(readLocal?'CATALOG_DEVICE_CONNECTIONS':'CATALOG_GARMIN_PERSONAL_CONNECTION',{},isHere,()=>true);
      if(!state||!isHere()||state.view_context!==context)return;
      if(!state.saved_device_sources||typeof state.eight_connected!=='boolean')throw Error('DEVICE_STATE_UNAVAILABLE');
      confirmed=state;draw(state);
    }catch{
      if(isHere()&&!confirmed)for(const [brand,row] of rows){
        row.replaceChildren(dom('strong',brandLabel(brand)),dom('span',t('暂时无法读取连接状态。','Connection status unavailable.')),button(t('重试','Retry'),read));
      }
    }
  }
  if(spaceReady)void read();
}
