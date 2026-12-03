import {button,card,dom,group,metric,passiveRead,stamp,t} from './catalog_common.js';
import {brandLabel,type Brand} from './device_picker.js';
import {markMetric} from './observation_domain.js';

interface SavedBatch {original:string;at:string;title:string;metrics:string[];first:string|null;last:string|null}
export interface SavePage {rows:SavedBatch[];more:boolean;page_size:number;offset:number;revision:string}
async function read(brand:Brand,offset:number,current:()=>boolean){
  const state=await passiveRead('CATALOG_DEVICE_SAVES',{brand,offset},current,()=>true);
  if(!current())return;
  if(!state?.device_saves)throw Error('READ_UNAVAILABLE');
  return state.device_saves;
}
function summary(item:SavedBatch,open:(id:string)=>Promise<void>){
  const section=dom('div',undefined,'save-summary');
  section.append(button(t('最近保存','Saved')+' · '+stamp(item.at),()=>open(item.original)));
  const fields=dom('div',undefined,'buttons');
  for(const id of item.metrics){
    const label=metric(id,item.title);
    fields.append(markMetric(dom('span',label),id));
  }
  section.append(fields);
  if(item.first&&item.last)section.append(dom('small',t('观测日期','Observation dates')+' · '+(item.first===item.last?item.first:item.first+' – '+item.last)));
  return section;
}
export function latestSave(host:HTMLElement,brand:Brand,open:(id:string)=>Promise<void>,connected=false,availability?:(saved:boolean)=>void){
  const slot=dom('div',t('读取中','Loading'));host.insertBefore(slot,host.children[1]??null);
  const recent=host.querySelector<HTMLButtonElement>('button[data-return-key]')!;
  recent.disabled=true;
  const current=()=>slot.isConnected;
  let generation=0,shown='';
  const refresh=async(next?:boolean)=>{
    if(typeof next==='boolean')connected=next;const run=++generation;
    try{const page=await read(brand,0,current);if(!page||run!==generation)return;
      recent.disabled=!page.rows.length;availability?.(!recent.disabled);
      const key=page.rows[0]?.original??(connected?'waiting':'empty');
      if(key!==shown){shown=key;slot.replaceChildren(page.rows[0]?summary(page.rows[0],open):dom('p',connected?t('等待数据','Waiting for data'):t('暂无本机数据','No saved data')));}}
    catch{if(current()&&run===generation){shown='';recent.disabled=true;slot.replaceChildren(dom('p',t('读取失败','Read failed')),button(t('重试','Retry'),()=>refresh()));}}
  };
  void refresh();return refresh;
}
export async function savedDirectory(host:HTMLElement,brand:Brand,offset:number,current:()=>boolean,
  back:()=>Promise<void>,open:(id:string)=>Promise<void>,pageTo:(n:number)=>Promise<void>,revision:(s:string)=>void){
  const header=dom('header',undefined,'page-header');
  header.append(dom('h2',brandLabel(brand)+' · '+t('最近数据','Recent data')),button(t('返回','Back'),back));
  const list=dom('div',undefined,'asset-list');host.replaceChildren(header,list);
  try{
    const page=await read(brand,offset,current);if(!page)return;revision(page.revision);
    if(!page.rows.length)list.append(dom('p',t('暂无本机数据','No saved data')));
    for(const item of page.rows){const row=card(item.title);row.append(summary(item,open));list.append(row);}
    const nav=group();if(offset)nav.append(button(t('上一页','Previous'),()=>pageTo(Math.max(0,offset-page.page_size))));
    if(page.more)nav.append(button(t('下一页','Next'),()=>pageTo(offset+page.page_size)));list.append(nav);
  }catch{if(current())list.append(dom('p',t('读取失败','Read failed')),button(t('重试','Retry'),()=>pageTo(offset)));}
}

