import {developerMode} from './interface_mode.js';
import {button,card,dom,english,t} from './catalog_common.js';
import {deviceFields} from './device_fields.js';
import {eightCatalogue} from './eight_sleep_catalog.js';
import {dictionaryPanel} from './source_dictionary_view.js';
import {documentation} from './device_regions.js';
import type {Brand} from './device_picker.js';
type InventoryBrand=Brand;

function appendCatalogue(panel:HTMLElement,brand:InventoryBrand){
  if(brand==='EIGHT_SLEEP')return;
  if(brand==='GARMIN'){
    const info=dom('details');info.append(dom('summary',t('Garmin 数据范围','Garmin data access')),
      dom('p',t('大陆个人密钥可读取本人每日步数。合作项目的睡眠、活动及其他指标以项目实际获准的权限为准。','A mainland personal key can read your daily steps. Sleep, activities and other partner data depend on the permissions granted to that project.')));
    info.append(dom('p',t('已有 Garmin 项目？在 Garmin 开发者页面选择账号地区，查看项目是否开放 Health API 以及获准的交付方式。个人 API 仅拉取本人的数据。','Already have a Garmin project? Select your account region on the developer site and check Health API access and the delivery options approved for that project. The Personal API reads only your own data.')),
      documentation('garmin_personal_docs',t('资料来源 · 个人 API 每日步数','Source · Personal API daily steps')),
      documentation('garmin_docs',t('资料来源 · Garmin Connect 开发者计划','Source · Garmin Connect Developer Program')));
    panel.append(info);return;
  }
  if(brand==='SOMA'){
    panel.append(dom('small',t('腕带血氧通过配对的 iPhone 本地桥接入。','Wristband oxygen readings arrive through the paired iPhone bridge.')));return;
  }
  const catalogue=dom('details');catalogue.append(dom('summary',t('开放平台数据清单','Platform data catalogue')));
  const whoop=brand==='WHOOP';
  catalogue.append(dom('p',t('以下为厂商公开字段及本版接入情况。个人资料按需单独授权。','These are the published fields and their support in PTDS. Personal profile data requires separate permission where applicable.')),
    documentation(whoop?'whoop_docs':'oura_docs',whoop?t('资料来源 · WHOOP API v2','Source · WHOOP API v2'):t('资料来源 · Oura API v2','Source · Oura API v2')));
  for(const g of deviceFields[brand]){
    const row=dom('details',undefined,'inventory-group');const optional=['getProfileBasic','getBodyMeasurement','personal_info','ring_configuration','ring_battery_level','tag','enhanced_tag'].includes(g.id);
    const partial=['getSleepById','getCycleById','sleep','daily_activity'].includes(g.id);
    const state=partial?t('已接入部分指标','Some measures supported'):optional?t('按需 · 待接入','Optional · planned'):t('待接入','Planned');
    row.append(dom('summary',t(...g.names)+' · '+state));
    const list=dom('ul');
    for(const [path,zh,used] of g.fields){
      const en=path.replace(/\[\]/g,'').split('.').at(-1)!.replaceAll('_',' ');
      const item=dom('li',english?en:zh);
      item.title=path;
      if(used)item.append(dom('small',' · '+t('本版指标或计算输入','Used for a supported measure')));
      list.append(item);
    }
    row.append(list);catalogue.append(row);
  }
  panel.append(catalogue);
}
export function updateGarminPermission(panel:HTMLElement,connected:boolean){
  if(!developerMode())return;
  const old=panel.querySelector('.dictionary-disclosure');
  const next=dictionaryPanel('GARMIN',contents=>appendCatalogue(contents,'GARMIN'),connected);
  if(old && old!==next)old.replaceWith(next);
}
export function inventoryPanel(brand:Brand, latest?:()=>Promise<void>){
  const panel=card(t('本机数据','Local data'));panel.classList.add('device-section');
  const open=button(brand==='SOMA'?t('最近观测','Latest readings'):t('查看最近数据','View recent data'),async()=>{if(latest)await latest();});
  open.disabled=!latest;open.dataset.returnKey='latest-'+brand;
  panel.append(open);
  if(!developerMode() && brand!=='SOMA')return panel;
  if(brand==='SOMA')appendCatalogue(panel,brand);
  else if(brand==='EIGHT_SLEEP')panel.append(eightCatalogue());
  else panel.append(dictionaryPanel(brand,contents=>appendCatalogue(contents,brand)));
  return panel;
}
