import {dom, t} from './catalog_common.js';

export type Domain = 'physiology' | 'environment' | 'bed' | 'unclassified';
export const domainVersion = 'PTDS-OBSERVATION-DOMAINS/1';
const labels:Record<Domain,[string,string]> = {
  physiology:['生理','Physiology'], environment:['环境','Environment'],
  bed:['床体','Bed'], unclassified:['待分类','Unclassified']
};
type Dictionary=typeof import('./observation-domains.json');
const embedded=(globalThis as typeof globalThis & {__PTDS_DOMAINS__?:Dictionary}).__PTDS_DOMAINS__;
export const dictionary=embedded??(await import('./observation-domains.json',{with:{type:'json'}})).default;
export const metricDomain=(metric:string):Domain=>(dictionary.fields.find(f=>f.id===metric)?.domain??'unclassified') as Domain;
export interface SeriesIdentity {
  origin:string; kind:string; metric:string; unit:string; subject?:string; side?:string
}
// A series retains sensor/sleeper attribution even when its unit and time match.
export function deviceSeriesKey(p:SeriesIdentity){
  return JSON.stringify([metricDomain(p.metric),p.kind,p.origin,p.metric,p.unit,p.subject??null,p.side??null]);
}
export const domainLabel=(domain:Domain)=>t(...labels[domain]);
const outlines:Record<Domain,string> = {
  physiology:'M12 3a2.3 2.3 0 1 0 0 4.6A2.3 2.3 0 0 0 12 3z M5 9l5 1h4l5-1 M10 10l-.5 5-2 6 M14 10l.5 5 2 6 M10 15h4',
  environment:'M2.5 11l9.5-8 9.5 8 M5.5 9v12h13V9 M10 21v-7h4v7',
  bed:'M3 5v15 M21 11v9 M3 16h18 M5 8h4v4H5z M11 9h7a3 3 0 0 1 3 3v1H11z',
  unclassified:'M9 8a3 3 0 1 1 5 2.3c-1.5 1-2 1.6-2 3.2 M12 17v.5'
};
export function domainIcon(domain:Domain){
  const wrap=dom('span',undefined,'domain-icon');
  const name=domainLabel(domain),trigger=dom('button');
  trigger.type='button';trigger.setAttribute('aria-label',name);
  const svg=document.createElementNS('http://www.w3.org/2000/svg','svg');
  svg.setAttribute('viewBox','0 0 24 24');svg.setAttribute('aria-hidden','true');
  const path=document.createElementNS(svg.namespaceURI,'path');
  path.setAttribute('d',outlines[domain]);svg.append(path);trigger.append(svg);
  const caption=dom('span',name,'domain-caption');caption.hidden=true;
  const display=(open:boolean)=>{caption.hidden=!open;trigger.setAttribute('aria-expanded',String(open));};
  let pinned=false;
  wrap.onpointerenter=()=>display(true);wrap.onpointerleave=()=>{if(!pinned&&document.activeElement!==trigger)display(false);};
  trigger.onfocus=()=>display(true);trigger.onclick=e=>{e.stopPropagation();pinned=!pinned;display(pinned);};
  trigger.onblur=()=>{pinned=false;display(false);};
  trigger.onkeydown=e=>{if(e.key==='Escape'){pinned=false;display(false);}};
  display(false);wrap.append(trigger,caption);return wrap;
}
export function markMetric(el:HTMLElement,metric:string){el.prepend(domainIcon(metricDomain(metric)));return el;}

