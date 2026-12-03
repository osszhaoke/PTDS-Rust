import {button,card,dom,group,metric,pageHeader,passiveRead,stamp,t} from './catalog_common.js';
import {observationLabel,type ObservationLink} from './analysis_cards.js';
import {savedDirectory} from './device_saves.js';
import {brandLabel,type Brand} from './device_picker.js';

export interface ReadingScope {brand:Brand;unit:string}
export async function deviceReadings(parent:HTMLElement,scope:ReadingScope,offset:number,current:()=>boolean,
    back:()=>Promise<void>,open:(p:ObservationLink)=>Promise<void>,turn:(offset:number)=>Promise<void>,revision:(r:string)=>void,openSave:(id:string)=>Promise<void>){
  if(scope.brand!=='SOMA')return savedDirectory(parent,scope.brand,offset,current,back,openSave,turn,revision);
  const title=pageHeader(t('数据','Data'),back);
  const list=dom('div',undefined,'asset-list');
  parent.replaceChildren(title,dom('h3',brandLabel(scope.brand)+' · '+t('最近观测','Latest readings')),list);
  list.append(dom('p',t('正在读取观测…','Loading readings…')));
  try{
    const state=await passiveRead('CATALOG_DEVICE_TIMELINE',{brand:scope.brand,unit:scope.unit,offset},current,()=>true);
    if(!current())return;
    const data=state?.device_readings;
    if(!data)throw Error('READ_UNAVAILABLE');
    revision(data.revision);
    list.replaceChildren();
    if(!data.rows.length)list.append(dom('p',t('此设备暂无已保存的观测。','No saved readings for this device.')));
    for(const point of data.rows){
      const label=metric(point.metric);
      const row=card(label);
      const value=button(observationLabel(point.metric,point.state,point.value,point.unit),()=>open(point),'data-point');
      value.dataset.returnKey=point.id+'/'+point.revision;
      const instant=point.ended??point.started??point.observed_at;
      const time=dom('time',instant?stamp(instant):point.day);time.dateTime=instant??point.day;
      row.append(group(value,time));list.append(row);
    }
    const pages=group();
    if(offset>0)pages.append(button(t('上一页','Previous'),()=>turn(Math.max(0,offset-data.page_size))));
    if(data.more)pages.append(button(t('下一页','Next'),()=>turn(offset+data.page_size)));
    list.append(pages);
  }catch{
    if(current())list.replaceChildren(dom('p',t('暂时无法读取此设备的观测。','Readings for this device could not be loaded.')),button(t('重试','Retry'),()=>turn(offset)));
  }
}
