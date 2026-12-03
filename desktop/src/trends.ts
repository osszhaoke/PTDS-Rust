import {sourceName,sleepValue} from './measurement_display.js';
import {msg} from './i18n.js';
export interface TrendPoint {
 id:string; revision:string; kind:string; origin:string; day:string; metric:string;
 state:string; value:string|null; unit:string; episode?:string|null; started?:string|null; ended?:string|null;
}
export interface TrendWindow {days:string[];points:TrendPoint[];data_revision:string}

import {english, text} from './i18n.js';
export {english, text};

export function renderTrend(host:HTMLElement, trend:TrendWindow|null, openRecord:(id:string,revision:string)=>void){
 host.replaceChildren();
 if(!trend?.days.length){
  const message=document.createElement('p');
  message.textContent=trend?msg("ui.no.dated.records.are.available"):
   msg("ui.waiting.for.the.seven.day.trend");
  host.append(message);return;
 }
 const heading=document.createElement('h3');
 heading.textContent=trend.days[0]+msg("ui.to")+trend.days[6];
 host.append(heading);
 const groups=new Map<string,TrendPoint[]>();
 for(const point of trend.points){
  const key=JSON.stringify([point.metric,point.kind,point.origin]);
  const group=groups.get(key);
  if(group)group.push(point);else groups.set(key,[point]);
 }
 if(!groups.size){
  host.append(msg("ui.no.steps.or.sleep.records.were.saved"));
  for(const day of trend.days){
   const row=document.createElement('div');row.className='trend-day';
   const label=document.createElement('time');label.dateTime=day;label.textContent=day;
   row.append(label,msg("ui.no.record"));host.append(row);
  }
  return;
 }
 for(const points of groups.values()){
  const first=points[0],steps=first.metric==='ACTIVITY.STEPS';
  const section=document.createElement('section'), title=document.createElement('h4');
  const cycle=steps&&first.kind==="WHOOP_API";
  title.textContent=(cycle?msg("whoop.cycle.steps"):steps?msg("connect.daily.steps"):first.metric==="SLEEP.PERIOD_DURATION"?msg("connect.sleep.duration.per.episode"):first.metric)+
   ' · '+sourceName(first.kind)+' · '+first.origin;
  section.append(title);
  const scale=Math.max(1,...points.filter(p=>p.state==='EXACT').map(p=>Number(p.value)).filter(Number.isFinite));
  for(const day of trend.days){
   const row=document.createElement('div'); row.className='trend-day';
   const label=document.createElement('time'); label.dateTime=day;label.textContent=day;row.append(label);
   const samples=points.filter(p=>p.day===day);
   if(!samples.length)row.append(['OURA_API','WHOOP_API','PROVIDER_API','GARMIN_PUSH','SOMA_SDK','SYNTHETIC_EVENT'].includes(first.kind)?text('未回传','Not received'):msg("ui.no.record"));
   for(const p of samples){
    const button=document.createElement('button');button.type='button';
    const exact=p.state==='EXACT' && p.value!==null;
    button.textContent=exact?(sleepValue(p.metric,p.value!,p.unit)??(p.value+(steps?msg("connect.steps"):" "+p.unit))):
     p.state==='MISSING'?msg("connect.missing"):p.state==='CONFLICT'?msg("ui.conflict"):msg("connect.unknown");
    if(!steps && p.episode){
     const name=p.episode==='nap'?msg("ui.nap"):['main','long_sleep'].includes(p.episode)?msg("ui.main.sleep"):p.episode;
     button.textContent=name+' · '+button.textContent;
    }
    button.title=msg("ui.view.record.source.and.version");
    button.onclick=()=>openRecord(p.id,p.revision);row.append(button);

    if(exact){const bar=document.createElement('meter');bar.min=0;bar.max=scale;bar.value=Number(p.value);bar.setAttribute('aria-hidden','true');row.append(bar)}
   }
   section.append(row);
  }
  host.append(section);
 }
}
