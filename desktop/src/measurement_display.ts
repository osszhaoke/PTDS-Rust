import {english, text} from './i18n.js';

export function sourceName(kind:string):string {
  const names:Record<string,string>={
    EIGHT_SLEEP_API:'Eight Sleep API',WHOOP_API:'WHOOP API', OURA_API:'Oura API', GARMIN_PERSONAL_API:'Garmin Personal API', GARMIN_PUSH:'Garmin', SOMA_SDK:'Soma Loop',
    OURA_EXPORT:text('Oura 官方导出','Oura official export'), CSV:'CSV', XLSX:'XLSX',
    IMAGE_OCR:text('报告识别','Report OCR'), PROVIDER_API:text('设备 API','Device API'),
    SYNTHETIC_EVENT:text('设备事件','Device event'), MANUAL_CORRECTION:text('手工更正','Manual correction')
  };
  return names[kind]??kind;
}

export function sleepValue(metric:string, seconds:string, unit:string):string|null {
  if(!['SLEEP.PERIOD_DURATION','SLEEP.NIGHT_DURATION'].includes(metric)||unit!=='s'||!/^\d+(?:\.\d+)?$/.test(seconds))return null;
  // Only the integral seconds can cross the 30-second rounding boundary.
  const whole=BigInt(seconds.split('.')[0]);
  if(whole<60n){
    if(/^0+(?:\.0+)?$/.test(seconds))return text('0 分','0 min');
    return text('不足 1 分','Less than 1 min');
  }
  const minutes=(whole+30n)/60n, h=minutes/60n, m=minutes%60n;
  return h ? text(h+' 时 '+m+' 分',h+' h '+m+' min') : text(m+' 分',m+' min');
}

export function cyclePeriod(start:string,end:string|null,zone=Intl.DateTimeFormat().resolvedOptions().timeZone):string{
  const format=new Intl.DateTimeFormat(english?'en-GB':'zh-CN',{
    timeZone:zone,year:'numeric',month:'2-digit',day:'2-digit',hour:'2-digit',minute:'2-digit',
    second:'2-digit',hourCycle:'h23',timeZoneName:'shortOffset'
  });
  const instant=(value:string)=>format.format(new Date(value));
  return text('生理周期','Physiological cycle')+' · '+instant(start)+' – '+
    (end?instant(end):text('进行中','Ongoing'))+' · '+zone;
}

