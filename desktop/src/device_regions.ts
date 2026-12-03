import {action, api, button, dom, english, group, passiveRead, showError, t} from './catalog_common.js';

export type CloudBrand='GARMIN'|'WHOOP'|'OURA';
type Market='CN'|'US'|'EU'|'OTHER';
export interface RegionChoice {place:string;service:string}
interface Place {id:string;market:Market;zh:string;en:string;account:string|null}
export interface RegionView {brand:CloudBrand;choice:RegionChoice|null;places:Place[]}
const markets:Record<Market,[string,string]>={CN:['中国大陆','Chinese mainland'],US:['美国','United States'],EU:['欧洲','Europe'],OTHER:['其他国家或地区','Other countries or regions']};

export const site=(key:string,place?:string)=>api.invoke<void>('provider_website',{key,place:place??null});
const officialDocs={
  garmin_docs:'https://developer.garmin.com/gc-developer-program/overview/',
  garmin_personal_docs:'https://developer.garmin.com/gc-developer-program/personal/swagger-docs/',
  whoop_docs:'https://developer.whoop.com/api/',
  oura_docs:'https://cloud.ouraring.com/v2/docs'
} as const;
export function documentation(key:keyof typeof officialDocs,label:string){
  const link=dom('a',label);
  link.href=officialDocs[key];
  link.onclick=e=>{e.preventDefault();void site(key).catch(showError);};
  return link;
}
export const serviceName=(service:string)=>service==='CN'?t('Garmin Connect 中国大陆服务','Garmin Connect mainland China service'):
  service==='GLOBAL'?t('Garmin Connect 全球服务','Garmin Connect global service'):t('当前连接的官方服务','Official service for this connection');
export const garminUnit=(c:RegionChoice|null)=>c?.service==='CN'?'garmin-cn':c?.service==='GLOBAL'?'garmin-global':'garmin-demo';

interface Draft {brand:CloudBrand;market:string;place:string;service:string;expected:RegionChoice|null}
let draft:Draft|undefined;
export function leaveRegionEditor(){draft=undefined;}
function labelled(caption:string,values:[string,string][],selected:string,change:(v:string)=>void){
  const label=dom('label',caption,'region-field'),select=dom('select');
  select.setAttribute('aria-label',caption);select.append(new Option(t('请选择','Select…'),''));
  for(const [value,text] of values) select.append(new Option(text,value));
  select.value=selected;select.onchange=()=>change(select.value);label.append(select);return label;
}
export function regionPanel(host:HTMLElement,brand:CloudBrand,existing:boolean,ready:(choice:RegionChoice|null,editing?:boolean)=>void){
  const panel=dom('section',undefined,'region-panel'); host.append(panel);
  const current=()=>panel.isConnected;
  let view:RegionView;
  const placeName=(p:Place)=>english?p.en:p.zh;
  const editor=()=>{
    const old=view.choice, place=view.places.find(p=>p.id===old?.place);
    draft={brand,market:place?.market??'',place:place?.id??'',service:old?.service??'',expected:old};
    draw();
  };
  function draw(){
    panel.replaceChildren();
    const choice=view.choice, saved=view.places.find(p=>p.id===choice?.place);
    if(draft?.brand!==brand){
      if(brand!=='GARMIN'){
        const help=dom('details');help.append(dom('summary',t('账号与地区帮助','Account and region help')));
        help.append(dom('p',t('连接使用同一官方授权入口。地区用于选择帮助页面。','This connection uses the official authorisation page. Region selects account help.')),
          button(t('查看官方账号帮助','View official account help'),()=>site(brand==='OURA'?'oura_help':'whoop_help',choice?.place)),
          button(t('选择帮助地区','Choose help region'),editor));
        panel.append(help);ready(choice);return;
      }
      if(choice){
        panel.append(dom('p',t('账号服务','Account service')+' · '+serviceName(choice.service)),
          button(t('更改服务区','Change account service'),editor));
        ready(choice);return;
      }
      if(existing){panel.append(button(t('选择账号服务','Choose account service'),editor));ready(null);return;}
      editor();return;
    }
    ready(null,true);
    const entry=draft;
    const restoreFocus=(label:string)=>{draw();Array.from(panel.querySelectorAll('select')).find(el=>el.getAttribute('aria-label')===label)?.focus();};
    const marketLabel=t('帮助地区','Help region'),countryLabel=t('国家或地区','Country or region'),serverLabel=t('使用哪个 Garmin Connect 账号服务？','Which Garmin Connect service do you use?');
    if(brand==='GARMIN'){
      panel.append(labelled(serverLabel,[['CN',serviceName('CN')],['GLOBAL',serviceName('GLOBAL')]],entry.service,value=>{
        entry.service=value;entry.place=choice?.place||'UNSPECIFIED';restoreFocus(serverLabel);
      }),dom('small',t('选择手表实际同步到的账号服务。获取密钥时的网址可能会跳转。','Choose the service that receives your watch data. The key settings website may redirect.')));
      if(choice&&entry.service&&entry.service!==choice.service)
        panel.append(dom('p',t('更换服务区将结束原连接，历史仍可查看。','Changing services ends the old connection. Saved history remains available.')));
    }else{
      const options=Object.entries(markets).map(([key,n])=>[key,t(...n)] as [string,string]);
      panel.append(labelled(marketLabel,options,entry.market,value=>{
        entry.market=value;entry.place=value==='CN'||value==='US'?value:'';entry.service='OFFICIAL';restoreFocus(marketLabel);
      }));
      if(entry.market==='EU'||entry.market==='OTHER'){
        panel.append(labelled(countryLabel,view.places.filter(p=>p.market===entry.market).map(p=>[p.id,placeName(p)]),entry.place,value=>{
          entry.place=value;entry.service='OFFICIAL';restoreFocus(countryLabel);
        }));
      }
    }
    const controls=group(),msg=dom('p');msg.setAttribute('role','status');
    const save=button(brand==='GARMIN'?t('使用此服务','Use this service'):t('使用此地区','Use this region'),async()=>{
      if(!entry.place||!entry.service)return;
      save.disabled=true;
      try{
        const result=await action('DEVICE_REGION_SET',{brand,expected:entry.expected,choice:{place:entry.place,service:entry.service}});
        if(!current()||draft!==entry)return;
        if(!result.region_view||result.region_view.brand!==brand)throw Error('REGION_CHANGED');
        view=result.region_view;draft=undefined;draw();
        if(brand==='GARMIN'){await site(entry.service==='CN'?'garmin_personal_cn':'garmin_global_account');}
      }catch(e){
        if(current()){
          const code=e instanceof Error?e.message:'';
          msg.textContent=code==='CANCELLED'||code==='CONFIRMATION_DECLINED'?t('已取消更改。','Change cancelled.'):
            t('地区尚待核对。请重新读取此设备的设置。','Check the device settings again to confirm the selected region.');
          msg.append(button(t('重新读取','Reload settings'),()=>{draft=undefined;return load();}));
        }
      }finally{save.disabled=false;}
    },'primary');
    save.disabled=!entry.place||!entry.service;controls.append(save);
    if(choice||existing||brand!=='GARMIN')controls.append(button(t('取消','Cancel'),()=>{draft=undefined;draw();}));
    panel.append(controls,msg);
  }
  async function load(){
    try{
      const result=await passiveRead('DEVICE_REGION_GET',{brand},current,()=>true);
      if(!result||!current())return;
      if(!result.region_view||result.region_view.brand!==brand)throw Error('REGION_INVALID');
      view=result.region_view;draw();
    }catch{
      if(current())panel.replaceChildren(dom('p',t('暂时无法读取此设备的地区设置。','The device region settings could not be read.')),button(t('重试','Retry'),load));
    }
  }
  panel.append(dom('p',t('正在读取地区设置…','Reading region settings…')));
  void load();
}

