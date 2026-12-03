import {developerMode} from './interface_mode.js';
import {button,dom,english,t,last} from './catalog_common.js';
import {sourceDictionary} from './source_dictionary_data.js';
import {domainIcon,type Domain} from './observation_domain.js';
import {documentation} from './device_regions.js';

type Brand = 'GARMIN'|'WHOOP'|'OURA';
const brands:Record<Brand,string>={GARMIN:'Garmin',WHOOP:'WHOOP',OURA:'Oura'};
const comparability:Record<string,[string,string]>={
  aligned_vendor_days:['可按各自归属日并列；计算差值前需核对时区和日期边界。','Show by reported day. Check time zones and day boundaries before comparing differences.'],
  interval_reference:['周期可跨午夜。图点需注明起止和进行中状态。','A cycle can cross midnight. Show its start, end and whether it is still open.'],
  paired_episodes:['按段保留。起止已知且相符的睡眠段才可配对。','Keep each episode. Match episodes only when their reported intervals agree.'],
  reference:['先核对时间范围、计算方法和单位，再决定能否比较。','Check the interval, method and units before comparing.'],
  vendor_only:['采用厂商自己的评分尺度。','Uses the vendor’s own scoring scale.']
};
const unitText:Record<string,[string,string]>={steps:['步','steps'],s:['秒','s'],bpm:['次/分','bpm'],percent:['%','%'],vendor_unit_pending:['单位待核','Unit to verify'],oura_score:['Oura 分','Oura score'],whoop_score:['WHOOP 分','WHOOP score'],whoop_strain:['WHOOP 负荷','WHOOP strain']};

let sequence=0;
function disclosure(label:string,onFirstOpen?:()=>void){
  const section=dom('section',undefined,'dictionary-disclosure');
  const trigger=dom('button',label);
  trigger.type='button';trigger.setAttribute('aria-label',label);
  const content=dom('div');
  content.id='dictionary-section-'+(++sequence);content.hidden=true;
  trigger.setAttribute('aria-controls',content.id);
  trigger.setAttribute('aria-expanded','false');
  let initial=true;
  trigger.onclick=()=>{
    content.hidden=!content.hidden;
    trigger.setAttribute('aria-expanded',String(!content.hidden));
    if(!content.hidden && initial){initial=false;onFirstOpen?.();}
  };
  section.append(trigger,content);return {section,content};
}
// Public definitions are immutable for a given brand and language. A connection
// status update must not discard what someone is reading or searching.
let current:{brand:Brand;en:boolean;developer:boolean;scope:string;section:HTMLElement}|undefined;
function readScope(brand:Brand, metric:string, scope:string){
  if(brand==='GARMIN')return scope==='PERSONAL_KEY_FOR_OWN_ACCOUNT';
  if(brand==='OURA')return ['EXPLICIT_EXTAPI_DAILY','EXPLICIT_DAILY','REQUESTED_DAILY_RFC6749_5_1'].includes(scope);
  return scope==='EXPLICIT_WHOOP_CYCLES_SLEEP'||(scope==='EXPLICIT_WHOOP_SLEEP'&&metric==='whoop.episode_asleep');
}
export function supplement(row:HTMLElement, brand:'WHOOP'|'OURA', run:(op:string)=>Promise<void>){
  const state=last.state, account=state.providers?.[brand];
  if(!account?.connected)return;
  const scope=account.scope_evidence??'UNCONFIRMED';
  const missing=sourceDictionary.metrics.filter(m=>m.brand===brands[brand] && m.stage==='implemented' && !readScope(brand,m.id,scope));
  if(!missing.length)return;
  const permitted=state.allowed_actions??[];
  const op=scope==='UNCONFIRMED'?'QUERY_'+brand:brand==='WHOOP'?'REAUTHORIZE_WHOOP':'';
  const panel=dom('details');panel.append(dom('summary',t('补充读取权限','Additional read access')));
  panel.append(dom('p',missing.map(m=>t(m.title,m.english)).join(' · ')));
  if(op && permitted.includes(op)){
    panel.append(dom('p',scope==='UNCONFIRMED'?t('可核对本机已登记的权限。','Check the permissions recorded on this Mac.'):t('在厂商授权页核对所列读取范围后确认。','Review the requested read access on the provider’s consent page.')),
      button(scope==='UNCONFIRMED'?t('核对许可','Check permissions'):t('前往授权','Review permissions'),async()=>{
        if(panel.isConnected && state.view_context===last.state.view_context && last.state.allowed_actions?.includes(op))await run(op);
      }));
  }else panel.append(dom('p',t('当前连接配置尚未提供这些读取权限。','This connection configuration does not offer these permissions yet.')));
  row.append(panel);
}
export function dictionaryPanel(brand:Brand,appendNotes:(el:HTMLElement)=>void,personalConnected?:boolean){
  const account=last.state.providers?.[brand];
  const scope=brand==='GARMIN'?(personalConnected?'PERSONAL_KEY_FOR_OWN_ACCOUNT':''):
    account?.connected?(account.scope_evidence??'UNCONFIRMED'):'';
  if(current?.brand===brand && current.en===english && current.scope===scope && current.developer===developerMode()){
    const focused=document.activeElement;
    if(focused instanceof HTMLElement && current.section.contains(focused)){
      requestAnimationFrame(()=>{if(focused.isConnected && document.activeElement===document.body)focused.focus({preventScroll:true});});
    }
    return current.section;
  }
  const name=brands[brand], outer=disclosure(t('指标定义与字段来源','Metric definitions and source fields'));
  const panel=outer.content;
  const metrics=sourceDictionary.metrics.filter(m=>m.brand===name);
  const routes=sourceDictionary.routes.filter(r=>r.brand===name);
  if(developerMode())panel.append(dom('p',t('字典版本','Dictionary version')+' · '+sourceDictionary.version+' · '+sourceDictionary.checked));
  for(const m of metrics){
    const label=english?m.english:m.title;
    const granted=m.stage==='implemented' && readScope(brand,m.id,scope);
    const state=granted?t('已接入','Connected'):scope==='UNCONFIRMED'&&m.stage==='implemented'?t('授权待核对','Check permission'):t('已映射 · 实收待验','Mapped · receipt pending');
    const row=disclosure(label+' · '+state);
    const heading=dom('div',undefined,'dictionary-metric');heading.append(domainIcon(m.domain as Domain),row.section.firstChild!);row.section.prepend(heading);
    const access=dom('section'),source=dom('section');
    access.append(dom('strong',t('授权','Authorisation')),dom('p',m.stage==='implemented'
      ?t('实际读取范围见本设备连接状态和已生效的许可。','See this device’s connection status and effective permissions for actual access.')
      :t('可在已保存的对应端点原字段中核对。实际读取取决于该端点和当前许可。','Mapped by endpoint and original field. Collection depends on the endpoint and your current permission.')));
    const permissions=m.published_permission.map(value=>value==='PERSONAL_KEY_FOR_OWN_ACCOUNT'
      ?t('本人账号个人密钥','Personal key for your own account'):value);
    if(permissions.length)access.append(dom('p',t('厂商列明的读取权限','Published read permission')+' · '+permissions.join(', ')));
    source.append(dom('strong',t('数据来源','Data source')),dom('p',name+' API · '+m.endpoint),dom('p',m.inputs.join(' + ')),
    );
    if (m.calendar_fields.length) {
      source.append(dom('p',t('日期与时段字段','Date and interval fields')+' · '+m.calendar_fields.join(', ')));
    }
    if (m.record_links.length) {
      source.append(dom('strong',t('关联记录','Linked records')));
      for (const link of m.record_links) {
        const label=link.entity==='cycle'?t('生理周期编号','Cycle ID'):t('睡眠记录编号','Sleep ID');
        source.append(dom('p',label+' · '+link.field+' → '+link.target_endpoint));
        source.append(dom('p',t('关联记录的起止与时区','Interval and offset on the linked record')+' · '+link.interval_fields.join(', ')));
        source.append(dom('p',t('读取关联记录所需权限','Permission to read the linked record')+' · '+link.permission.join(', ')));
      }
      source.append(dom('p',t('恢复记录的归属时段取自已授权的关联记录。缺少对应记录或读取权限时，归属时段待核。','The recovery interval comes from an authorised linked record. It stays unknown until a matching record can be read.')));
    }
    if (m.record_time_fields.length) {
      source.append(dom('p',t('厂商记录创建与更新时间','Vendor record creation and update times')+' · '+m.record_time_fields.join(', ')));
    }
    source.append(dom('p',t('单位','Unit')+' · '+(unitText[m.unit]?t(...unitText[m.unit]):m.unit)),dom('p',t(...comparability[m.comparison])));
    row.content.append(access,source);panel.append(row.section);
  }
  const platform=disclosure(t('查询平台公开字段','Browse published platform fields'),()=>render());
  const input=dom('input');input.type='search';input.setAttribute('aria-label',t('筛选接口或字段','Filter resources or fields'));
  const form=dom('label',t('筛选接口或字段','Filter resources or fields'));form.append(input);
  const results=dom('div');platform.content.append(form,results);
  const render=()=>{
    results.replaceChildren();
    const text=input.value.trim().toLowerCase();
    let matches=0;
    for(const route of routes){
      const fields=route.endpoint.toLowerCase().includes(text)?route.fields:route.fields.filter(f=>f.toLowerCase().includes(text));
      if(!fields.length)continue;
      matches++;
      const group=disclosure(route.endpoint+' · '+fields.length,()=>{
        const list=dom('ul');for(const f of fields)list.append(dom('li',f));
        group.content.append(list);
      });
      results.append(group.section);
    }
    if(!matches)results.append(dom('p',t('没有匹配的公开字段。','No matching published fields.')));
  };
  input.oninput=render;
  if(developerMode())panel.append(platform.section,documentation(brand==='GARMIN'?'garmin_personal_docs':brand==='WHOOP'?'whoop_docs':'oura_docs',t('查看厂商官方文档','Open official vendor documentation')));
  if(developerMode())appendNotes(panel);
  current={brand,en:english,scope,developer:developerMode(),section:outer.section};return outer.section;
}
