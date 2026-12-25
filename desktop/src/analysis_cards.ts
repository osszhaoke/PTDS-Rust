import {deviceComparison,type ComparisonState} from './device_comparison.js';
import {sleepValue,sourceName} from './measurement_display.js';
import {formatDay,localToday} from './manual_time.js';
import {developerMode} from './interface_mode.js';
import {markMetric,metricDomain,deviceSeriesKey,domainLabel,type Domain} from './observation_domain.js';
import {button,card,dom,english,metric,t,unit,type Cards} from './catalog_common.js';

interface Mark {exact?:string;id?:string;slot:number; value:number; open:()=>Promise<void>; caption:string}
export type ObservationLink = Pick<Cards['trend']['points'][number], 'id'|'revision'|'day'|'metric'|'unit'> & {original_request?:string;trace?:import('./comparison_source.js').Trace};
export type ManualLink = Cards['manual'][number];

export function observationLabel(metricId:string,state:string,value:string|null,unitCode:string){
  if(state==='EXACT' && value!==null)return sleepValue(metricId,value,unitCode)??(value+' '+unit(unitCode));
  if(state==='MISSING')return t('缺测','Missing');
  if(state==='CONFLICT')return developerMode()?t('数值冲突','Conflicting values'):t('此项暂不可用','Unavailable');
  return t('未知','Unknown');
}

// Choose the actual source observation before rounding the minute label.
export function longestIndex(items:{value:string;id:string}[]):number{
  function compare(a:string,b:string){
    const [aw,af='']=a.split('.'),[bw,bf='']=b.split('.');
    const first=BigInt(aw),second=BigInt(bw);
    if(first!==second)return first>second?1:-1;
    const digits=Math.max(af.length,bf.length),left=af.padEnd(digits,'0'),right=bf.padEnd(digits,'0');
    return left===right?0:left>right?1:-1;
  }
  let chosen=-1;
  for(const [i,r] of items.entries()){
    if(!/^\d+(?:\.\d+)?$/.test(r.value))continue;
    const order=chosen<0?1:compare(r.value,items[chosen].value);
    if(order>0||(order===0&&r.id<items[chosen].id))chosen=i;
  }
  return chosen;
}
export type DeviceRange = 7|14|30;
export interface ChartControls {
  comparisonState?:ComparisonState;
  fixture?:{selected:boolean;change:(day?:string)=>Promise<void>};
  span:DeviceRange;offset:number;choose:(n:DeviceRange)=>void;turn:(offset:number)=>void;retry:()=>void;receipts?:(brand:string,origin:string,metric:string,day:string,plotted:boolean,zero:boolean)=>void;
}
function rangeControl(c:ChartControls){
  const label=dom('span',undefined,'range-control');
  const select=dom('select');select.id='device-chart-range';
  select.setAttribute('aria-label',t('设备图表范围','Device chart range'));
  for(const days of [7,14,30]){
    const option=dom('option',t('最近 '+days+' 天','Last '+days+' days'));option.value=String(days);select.append(option);
  }
  select.value=String(c.span);select.onchange=()=>c.choose(Number(select.value) as DeviceRange);
  label.append(select);return label;
}

/** Plot and labels have one scroll extent. Each dot belongs to the same date column as its value. */
function timeline(marks:Mark[],cells:HTMLElement[],caption:string,continuous:boolean|'longest'){
  const count=cells.length,viewport=dom('div',undefined,'analysis-scroll');
  if(!count)return viewport;
  const frame=dom('div',undefined,'analysis-timeline'),plot=dom('div',undefined,'analysis-plot');
  const lines=dom('canvas');lines.width=Math.max(960,count*90);lines.height=94;lines.setAttribute('aria-hidden','true');
  const grid=dom('div',undefined,'plot-columns'),labels=dom('div',undefined,'plot-labels');
  const slots=Array.from({length:count},()=>[] as Mark[]);
  for(const m of marks)if(Number.isFinite(m.value)&&m.slot>=0&&m.slot<count)slots[m.slot].push(m);
  const values=slots.flat().map(m=>m.value),low=Math.min(...values),high=Math.max(...values);
  const y=(v:number)=>high===low?47:76-(v-low)*56/(high-low);
  const centre=(slot:number)=>(slot+.5)*lines.width/count;
  frame.style.setProperty('--slots',String(count));
  const minCell=Math.max(84,...slots.map(slot=>slot.length*24));
  frame.style.setProperty('--readable-width',count*minCell+'px');
  frame.style.setProperty('--wide-width',count*Math.max(40,...slots.map(slot=>slot.length*16))+'px');
  const ctx=lines.getContext('2d');
  function paint(){
    if(!ctx)return;
    ctx.clearRect(0,0,lines.width,lines.height);ctx.lineWidth=1;
    ctx.strokeStyle=getComputedStyle(document.documentElement).getPropertyValue('--plot-grid').trim() || '#d0deda';
    for(let i=0;i<count;i++){ctx.beginPath();ctx.moveTo(centre(i),13);ctx.lineTo(centre(i),81);ctx.stroke()}
    if(continuous){
      ctx.strokeStyle=getComputedStyle(document.documentElement).getPropertyValue('--plot-line').trim() || '#18756c';ctx.lineWidth=2;
      const selected=slots.map(items=>continuous==='longest'
        ?longestIndex(items.map(m=>({value:m.exact??'',id:m.id??''})))
        :items.length===1?0:-1);
      const x=(i:number,n:number)=>(i+(n+0.5)/slots[i].length)*lines.width/count;
      for(let i=1;i<count;i++){
        const a=selected[i-1],b=selected[i];
        if(a<0||b<0)continue;
        ctx.beginPath();ctx.moveTo(x(i-1,a),y(slots[i-1][a].value));ctx.lineTo(x(i,b),y(slots[i][b].value));ctx.stroke();
      }
    }
  }
  paint();
  // The chart is redrawn in place on appearance changes, keeping point buttons and focus.
  lines.addEventListener('ptds-theme',paint);
  slots.forEach((slot,i)=>{
    const col=dom('div',undefined,'plot-column');
    slot.forEach((m,n)=>{
      const dot=button('',m.open,'plot-mark');
      dot.style.left=(n+.5)*100/slot.length+'%';dot.style.top=y(m.value)+'px';
      dot.setAttribute('aria-label',m.caption);dot.title=m.caption;col.append(dot);
    });
    grid.append(col);labels.append(cells[i]);
  });
  plot.setAttribute('role','group');plot.setAttribute('aria-label',caption);
  plot.append(lines,grid);frame.append(plot,labels);viewport.append(frame);return viewport;
}

function period(days:string[]){
  if(!days.length)return '';
  const today=localToday();
  const age=(Date.parse(today+'T12:00:00Z')-Date.parse(days.at(-1)+'T12:00:00Z'))/86400000;
  const n=days.length;
  const caption=age===0||age===1?t('最近 '+n+' 天','Last '+n+' days'):t(n+' 天趋势',n+'-day trend');
  return caption+' · '+formatDay(days[0],english)+' – '+formatDay(days[days.length-1],english);
}
function dateCell(day:string,full=false){
  const cell=dom('div',undefined,'week-day');
  const date=dom('time',full?day:day.slice(5));date.dateTime=day;date.title=day;cell.append(date);return cell;
}

export function pairEvidenceNotice(){
  const notice=dom('p',t('本人、用途、日期或原记录证据不足，无法横评。',
    'No comparison. Check subject, purpose, dates and source evidence.'),'cmp-none');
  notice.tabIndex=-1;notice.setAttribute('role','status');
  return notice;
}

export function analysisCards(parent:HTMLElement,data:Cards,manual:(record:ManualLink)=>Promise<void>,point:(record:ObservationLink)=>Promise<void>,controls?:ChartControls){
  const heading=dom('h2',t('分析','Analysis')),list=dom('div',undefined,'cards');parent.replaceChildren(heading,list);
  const view=data.device_comparison;
  const fixture=controls?.fixture,day=data.device_comparison_fixture_day;
  if(fixture&&day&&/^\d{4}-\d{2}-\d{2}$/.test(day)){
    const jump=button(fixture.selected?(data.sleep_sample?t('回到今天 · 原号卡','Back to receipts'):t('回到今天','Back to today')):
      t('查看合成样本 · 截至 ','Synthetic fixture · through ')+day,()=>fixture.change(fixture.selected?undefined:day),'cmp-jump');
    heading.append(jump);
  }
  if(data.device_comparison_unavailable==='PAIR_EVIDENCE'){
    heading.after(pairEvidenceNotice());return;
  }
  if(view?.mode==='ENGINEERING_SYNTHETIC'&&view.panels.length&&view.panels.every(p=>p.rows.length)){
    const comparison=deviceComparison(view,point,controls?.comparisonState);
    const choices=comparison.querySelector('.cmp-choices');
    if(controls&&choices?.childElementCount&&!data.device_comparison_fixture_span){
      const group=dom('div',undefined,'cmp-header-controls');
      choices.replaceWith(group);
      group.append(rangeControl(controls),choices);
    }
    heading.after(comparison);
    if(data.device_series?.length){
      comparison.after(dom('h3',t('单源记录 · 按各自来源独立展示','Source records · separate from the paired comparison'),'cmp-ordinary'));
    }
    if(view.left_source==='OURA_EXPORT')return;
  }else if(data.device_comparison_unavailable){
    heading.after(dom('p',t('未取齐横评输入。可缩短日期范围后再试。','Incomplete comparison. Try a shorter range.')));
  }
  if(data.sleep_sample)return;
  const standardPoints=data.trend?.points??[],days=data.trend?.days??[];
  const points=standardPoints;
  const groups=new Map<string,typeof points>();
  const keyOf=deviceSeriesKey;
  const windows=new Map((data.device_series??[]).map(s=>[keyOf(s),s]));
  for(const p of points){const k=keyOf(p);if(!windows.has(k))groups.set(k,[...(groups.get(k)??[]),p])}
  for(const [key,w] of windows)groups.set(key,w.points);
  if(days.length&&!windows.size)list.append(dom('p',period(days)));
  const gotReading=points.length>0||Array.from(windows.values()).some(w=>w.points.length>0);
  const classified=new Set<Domain>();
  const deviceBoxes:{domain:Domain;el:HTMLElement}[]=[];
  for(const [key,rows] of groups){
    const w=windows.get(key),p=rows[0]??w;if(!p)continue;
    const days=w?.days??data.trend.days;
    const cycle=p.kind==='WHOOP_API'&&p.metric==='ACTIVITY.STEPS';
    const title=metric(p.metric,p.kind);
    if(metricDomain(p.metric)==='unclassified')continue;
    const domain=metricDomain(p.metric);classified.add(domain);
    const box=card();deviceBoxes.push({domain,el:box});box.append(markMetric(dom('h3',title),p.metric));
    if(p.kind==='EIGHT_SLEEP_API'){
      const side=p.origin.split(':').at(-1);
      box.append(dom('small',domainLabel(domain)+' · '+(domain==='environment'?t('卧室','Bedroom'):side==='left'?t('左侧','Left side'):side==='right'?t('右侧','Right side'):t('床侧待核对','Bed side unconfirmed'))));
    }
    if(w && controls && !parent.querySelector('#device-chart-range')){
      const range=dom('div',undefined,'chart-period');range.append(rangeControl(controls),dom('span',formatDay(days[0],english)+' – '+formatDay(days[days.length-1],english)));box.append(range);
    }else if(windows.size)box.append(dom('p',period(days)));
    if(w?.overflow){
      box.append(dom('p',t('这组图表的记录过多。可缩短日期范围，或在设备页逐项查看历史。','This chart has too many readings. Choose a shorter range or open the history on the device page.')));
      if(controls)box.append(button(t('重试此组','Retry chart'),controls.retry));list.append(box);continue;
    }
    const displayUnit=['SLEEP.PERIOD_DURATION','SLEEP.NIGHT_DURATION'].includes(p.metric)&&p.unit==='s'?t('时、分','h, min'):unit(p.unit);
    box.append(dom('small',sourceName(p.kind)+' · '+displayUnit+(p.metric==='SLEEP.PERIOD_DURATION'?' · '+t('每日最长睡眠段','Longest sleep episode per day'):'')));
    const marks:Mark[]=[],cells:HTMLElement[]=[];
    for(const [i,day] of days.entries()){
      const cell=dateCell(day);
      const garmin=p.kind==='GARMIN_PERSONAL_API'&&p.metric==='ACTIVITY.STEPS'
        ?view?.panels.find(panel=>panel.right==='GARMIN')?.rows.find(row=>row.day===day)?.b:undefined;
      const withheld=garmin?.receipts.some(r=>r.origin===p.origin&&r.outcome!=='SAVED'&&r.outcome!=='UNCHANGED');
      const values=withheld?[]:rows.filter(r=>r.day===day);
      const unavailable=withheld?t('本批步数不可用','Steps unavailable in this batch'):
        p.kind==='WHOOP_API'&&p.metric==='SLEEP.PERIOD_DURATION'?t('暂无可用睡眠投影','No usable sleep projection'):t('本机暂无该日记录','No local record');
      const brands:Record<string,string>={OURA_API:'OURA',WHOOP_API:'WHOOP',GARMIN_PERSONAL_API:'GARMIN'};
      const receipt=controls?.receipts,brand=brands[p.kind];
      if(receipt && brand && ['ACTIVITY.STEPS','SLEEP.PERIOD_DURATION'].includes(p.metric)){
        const label=values.length?t('同步回执','Sync receipts'):unavailable;
        const zero=values.some(v=>v.state==='EXACT' && v.value!==null && Number(v.value)===0);
        const link=button(label,()=>receipt(brand,p.origin,p.metric,day,values.length>0,zero),'data-point');
        link.setAttribute('aria-label',[brand,day,title,label].join(' · '));cell.append(link);
      }else if(!values.length)cell.append(dom('span',unavailable,'muted'));
      if(!cycle&&p.metric==='ACTIVITY.STEPS'&&new Set(values.filter(v=>v.state==='EXACT').map(v=>v.value)).size>1)cell.append(dom('span',developerMode()?t('数值冲突','Conflicting values'):t('此项暂不可用','Unavailable')));
      for(const v of values){
        const text=observationLabel(v.metric,v.state,v.value,v.unit);
        const caption=[day,title,text].filter(Boolean).join(' · '),open=()=>point(v);
        const link=button(text,open,'data-point');link.title=caption;link.dataset.returnKey=v.id+'/'+v.revision;cell.append(link);
        if(v.state==='EXACT'&&v.value!==null)marks.push({slot:i,value:Number(v.value),exact:v.value,id:v.id,caption,open});
      }
      cells.push(cell);
    }
    box.append(timeline(marks,cells,title,p.metric==='SLEEP.PERIOD_DURATION'?'longest':p.metric==='ACTIVITY.STEPS'));list.append(box);
  }
  if(classified.size>1){
    const label=dom('label',t('设备数据类别','Device data category'),'domain-filter'),select=dom('select');
    const all=dom('option',t('所有类别','All categories'));all.value='all';select.append(all);
    for(const domain of classified){const option=dom('option',domainLabel(domain));option.value=domain;select.append(option);}
    select.onchange=()=>{for(const row of deviceBoxes)row.el.hidden=select.value!=='all'&&select.value!==row.domain;};
    label.append(select);list.prepend(label);
  }
  if(controls && (controls.offset>0||data.device_more)){
    const nav=dom('div',undefined,'buttons'),size=data.device_page_size??12;
    if(controls.offset>0)nav.append(button(t('上一组设备图','Previous device charts'),()=>controls.turn(Math.max(0,controls.offset-size))));
    if(data.device_more)nav.append(button(t('下一组设备图','More device charts'),()=>controls.turn(controls.offset+size)));list.append(nav);
  }
  for(const exam of data.exams??[]){
    const first=exam.records[0];if(!first)continue;const box=card(metric(first.metric));
    box.append(dom('small',exam.records.length>1?t('最近两次可比较检查','Latest two comparable exams'):t('单次检查','One examination')));
    const ordered=[...exam.records].reverse(),marks:Mark[]=[];
    const cells=ordered.map((r,slot)=>{
      const cell=dateCell(r.day,true),text=r.value+' '+unit(r.unit),open=()=>point(r);
      marks.push({slot,value:Number(r.value),caption:r.day+' · '+metric(r.metric)+' · '+text,open});
      const link=button(text,open,'report-point');link.dataset.returnKey=r.id+'/'+r.revision;cell.append(link);return cell;
    });
    box.append(timeline(marks,cells,metric(first.metric),ordered.length>1&&ordered[0].day!==ordered[1].day));
    if(exam.change!==null)box.append(dom('p',t('较上次变化','Change since previous')+' '+exam.change+' '+unit(first.unit)));
    list.append(box);
  }
  const manualGroups=new Map<string,Cards['manual']>();
  for(const m of data.manual??[]){
    const key=JSON.stringify([m.metric,m.unit,m.offset]);manualGroups.set(key,[...(manualGroups.get(key)??[]),m]);
  }
  for(const items of manualGroups.values()){
    const title=t('手工观测','Manual observations')+' · '+metric(items[0].metric),box=card(title),marks:Mark[]=[];
    if (items.length === 2) box.append(dom('small', t('最近两项可比观测', 'Latest two comparable observations')));
    const ordered=[...items].reverse();
    const cells=ordered.map((m,slot)=>{
      const cell=dateCell(m.day,true),text=m.name+' '+(sleepValue(m.metric,m.value,m.unit)??(m.value+' '+unit(m.unit)))+' · '+m.title,open=()=>manual(m);
      marks.push({slot,value:Number(m.value),caption:m.day+' · '+text,open});
      const link=button(text,open,'report-point');link.dataset.returnKey=JSON.stringify([m.original,m.name,m.metric,m.unit]);cell.append(link);return cell;
    });
    box.append(timeline(marks,cells,title,ordered.length>1&&ordered[0].day!==ordered[1].day));list.append(box);
  }
  if(!data.exams?.length&&!data.manual?.length&&!gotReading){
    if(data.availability?.has_assets===false){
      list.replaceChildren(dom('h3',t('暂无数据','No data yet')),
        dom('p',t('从「数源」接入数据。','Add data in Sources.')),
        dom('p',t('在「数据」管理数据。','Manage your records in Data.')),
        dom('p',t('来「分析」查看趋势。','View trends in Analysis.')));
    }else if(data.availability){
      list.prepend(dom('p',data.availability.has_trend_measure?
        t('这段时间暂无数据。','No data for this period.'):
        t('已保存记录，暂无可分析指标。','Your records are saved. There are no measurements to analyse yet.')));
    }else list.prepend(dom('p',t('这段时间暂无数据。','No data for this period.')));
  }
}
