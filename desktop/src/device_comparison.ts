import {button,card,dom,english,t} from './catalog_common.js';
import type {ObservationLink} from './analysis_cards.js';
import type {SourceKey,RawField,Trace} from './comparison_source.js';

type Total={dates:string[];sum:number;n:number};
type Reading={link:SourceKey;value:string|null;quantity:number|null;started:string|null;ended:string|null;fields:RawField[];reason:string|null};
type Side={points:Reading[];selected:number|null;reason:string|null;receipts:{
  origin:string;request:string;outcome:string;received:number|null;skipped:{path:string;state:string;vendor_id:string|null}[]
}[]};
type Daily={day:string;a:Side;b:Side;overlap_ms:number|null;delta:number|null;reason:string|null};
type Panel={metric:string;unit:'ms'|'count';left:'OURA';right:'WHOOP'|'GARMIN';rows:Daily[];
  own_a:Total;own_b:Total;common_a:Total;common_b:Total;difference:Total;absolute_difference:Total};
export interface Comparison {
  mode:'ENGINEERING_SYNTHETIC';revision:string;history:string;from:string;until:string;snapshot:string;
  binding:string|null;expires_at:string|null;left_source?:'OURA_EXPORT';right_source?:'WHOOP_FOREGROUND';zone?:string;
  night_summary?:{selected_nights:number;oura_nights:number;whoop_nights:number;common_nights:number};
  min_overlap_ms:number;min_each_denominator:number;panels:Panel[];
}
type Summary=Pick<Panel,'absolute_difference'|'metric'|'common_a'|'common_b'|'difference'|'own_a'|'own_b'>;
export interface ComparisonState {
  metric?:string;day?:string;scope?:string;person?:string;revision?:string;
  last?:Summary[];prior?:Summary[];signature?:string;
}

// A host binding may group fixture records only within one view context.
// Discard former values on loss of evidence even if the catalog did not change.
export function boundComparison(view?:Comparison){
  return !!view?.binding&&/^[a-f0-9]{64}$/.test(view.binding)&&!!view.expires_at
    &&Number.isFinite(Date.parse(view.expires_at))&&view.mode==='ENGINEERING_SYNTHETIC';
}
export function rememberComparison(state:ComparisonState,view:Comparison|undefined,scope:string){
  const person=view&&scope&&boundComparison(view)?JSON.stringify([scope,view.binding]):undefined;
  const key=person&&view?JSON.stringify([person,view.from,view.until]):undefined;
  if(!person||state.person!==person){
    state.day=state.metric=undefined;
  }
  if(!key||key!==state.scope){
    state.last=state.prior=undefined;
    state.revision=state.signature=undefined;
  }
  state.scope=key;
  state.person=person;
  if(!view||!key)return;
  const next=view.panels.map(({metric,common_a,common_b,own_a,own_b,difference,absolute_difference})=>
    ({metric,common_a,common_b,own_a,own_b,difference,absolute_difference}));
  const signature=JSON.stringify(next);
  if(state.revision!==view.revision||state.signature!==signature){
    state.signature=signature;
    const lost=view.panels.some(p=>p.rows.some(r=>r.a.reason==='UNMAPPED'||r.b.reason==='UNMAPPED'));
    state.prior=lost?undefined:state.last;
    state.last=next;
    state.revision=view.revision;
  }
}

const reasons:Record<string,[string,string]>={
  ZERO_SLEEP_DURATION:['WHOOP 三期合计 0 毫秒，排除该晚','WHOOP stages total 0 ms. Night excluded.'],
  NO_FILE_SLEEP_ROW:['Oura 文件缺该晚睡眠','No sleep row for this night in the Oura file'],
  FIELD_MISSING:['缺测','Missing field'],NO_RECEIPT:['取齐未证','No complete receipt'],
  NO_PROJECTED_VALUE:['本批没有可用值','No usable value'],NO_SCORED_EVIDENCE:['无可核实评分','Score not established'],
  PENDING_SCORE:['待评分','Pending score'],UNSCORABLE:['无法评分','Unscorable'],SCORE_UNKNOWN:['评分未知','Score unknown'],
  REVIEW_OVERLAP:['重叠过短，待确认','Brief overlap · check pairing'],DISJOINT:['时段不重叠','No overlap'],
  MAIN_UNKNOWN:['主睡未证','Main sleep unverified'],NAP:['小睡','Nap'],NO_SEGMENT:['缺完整时段','Missing interval'],
  UNMAPPED:['本人归属未确认','No subject match'],DIFFERENT_PERSON:['主体不同','Different subjects'],
  DIFFERENT_BOUNDARY:['日界不同','Different day boundaries'],NO_DAY_BOUNDARY:['日界未证','Unverified midnight bounds'],
  VERSION_OR_COVERAGE:['版本或取齐未证','Version or coverage unverified'],INCOMPLETE:['本批未取齐','Incomplete batch'],
  UNRESOLVED_EPISODES:['尚有未决睡眠段','Unresolved episodes'],AMBIGUOUS_SOURCE:['连接不唯一','Ambiguous connection'],
  CONFLICT:['多条冲突','Multiple candidates'],WAKE_MISMATCH:['醒来日不符','Wake date mismatch'],
  NO_SOURCE:['缺保留原字段','Source unavailable'],SOURCE_MISMATCH:['原值不符','Source mismatch'],
  METRIC_OR_UNIT:['指标或单位不同','Incompatible unit or measure'],CYCLE_NOT_CIVIL:['周期不是自然日','Cycle is not a civil day'],
  OFFSET_UNKNOWN:['时差未知','Unknown offset'],INVALID_TIME:['时段无效','Invalid interval'],
  SUB_MS:['时刻精度不符','Unsupported time precision'],SEPARATE:['分列','Shown separately'],
};
const reason=(k:string|null)=>k?t(...(reasons[k]??['证据不足','Insufficient evidence'])):'';
const compact=(d:string)=>d.slice(5).replace('-','/');
const selected=(s:Side)=>s.selected===null?null:s.points[s.selected]?.quantity??null;
const number=(v:number)=>v.toLocaleString(english?'en-US':'zh-CN',{maximumFractionDigits:3});
const sign=(n:number)=>n>0?'+':n<0?'−':'';
const mean=(a:Total)=>a.n?a.sum/a.n:null;
const brand=(name:string)=>name==='OURA'?'Oura':name==='GARMIN'?'Garmin':name;
function duration(ms:number){
  const a=Math.round(Math.abs(ms)),h=Math.floor(a/3_600_000),m=Math.floor(a/60_000)%60,s=(a%60_000)/1000;
  return [h?h+t(' 时',' h'):'',m?m+t(' 分',' min'):'',s||(!h&&!m)?number(s)+t(' 秒',' s'):''].filter(Boolean).join(' ');
}
const steps=(v:number)=>v.toLocaleString(english?'en-US':'zh-CN',{maximumFractionDigits:2});
function display(v:number|null,p:Panel,signed=false){
  if(v===null)return '—';
  const prefix=signed?sign(v):'';
  return prefix+(p.unit==='ms'?duration(v):steps(Math.abs(v))+t(' 步',' steps'));
}
const unit=(p:Panel)=>p.unit==='ms'?'ms':t('步','steps');
function sentence(r:Daily){
  if(r.delta!==null)return t('共同样本','Paired');
  if(r.reason!=='SEPARATE')return reason(r.reason);
  return [...new Set([reason(r.a.reason),reason(r.b.reason)].filter(Boolean))].join(' · ')||reason(r.reason);
}

function direction(value:number,p:Panel){
  if(value===0)return t('两边平均相同','Equal means');
  const who=brand(value>0?p.left:p.right);
  return who+t(' 平均多 ',' higher by ')+display(Math.abs(value),p);
}
function signedMean(v:number,p:Panel){
  return sign(v)+(p.unit==='ms'?number(Math.abs(v)/1000)+' s':steps(Math.abs(v))+t(' 步',' steps'));
}
// Preserve fractional milliseconds for the offline paired means. The totals
// and counts are exact even when the displayed quotient is recurring.
function nightTime(total:Total){
  if(!total.n)return '—';
  if(total.sum%total.n===0)return duration(total.sum/total.n);
  const us=Math.round(Math.abs(total.sum)*1000/total.n);
  const h=Math.floor(us/3_600_000_000),m=Math.floor(us/60_000_000)%60,s=(us%60_000_000)/1_000_000;
  return (total.sum*1000%total.n?'≈ ':'')+[h?h+t(' 时',' h'):'',m?m+t(' 分',' min'):'',
    s.toLocaleString(english?'en-US':'zh-CN',{maximumFractionDigits:6})+t(' 秒',' s')].filter(Boolean).join(' ');
}
function summary(p:Panel,old?:Summary,nights?:Comparison['night_summary']){
  const group=dom('div',undefined,'cmp-summary');
  const sleep=p.unit==='ms',n=p.difference.n;
  const delta=mean(p.difference),absolute=mean(p.absolute_difference);
  const leader=dom('div',undefined,'cmp-leader');
  const title=brand(p.left)+' − '+brand(p.right);
  const label=sleep?t('每晚平均相差','Mean gap per night'):t('每天平均相差','Mean gap per day');
  const count=(nights?t('所选 ','Selected ')+nights.selected_nights+t(' 晚 · ',' nights · '):'')+t('共同 ','Paired ')+n+(sleep?t(' 晚',' nights'):t(' 天',' days'));
  if(delta!==null&&absolute!==null){
    const top=dom('div',undefined,'cmp-average-title');
    const magnitude=dom('strong',nights?nightTime(p.absolute_difference):display(absolute,p),'cmp-absolute');
    const higher=nights&&delta!==0?brand(delta>0?p.left:p.right)+t(' 平均多 ',' higher by ')+nightTime(p.difference):direction(delta,p);
    const signed=dom('span',higher,'cmp-direction');
    const explanation=title+'   '+(nights?sign(p.difference.sum)+number(Math.abs(p.difference.sum))+' ms ÷ '+n:signedMean(delta,p));
    top.append(dom('span',label),dom('span',count,'cmp-count'));
    magnitude.setAttribute('role','group');
    magnitude.setAttribute('aria-label',label+' · '+t('平均绝对差','Mean absolute difference')+' '+magnitude.textContent+' · '+count);
    signed.setAttribute('role','group');
    signed.setAttribute('aria-label',t('有向均差','Signed mean difference')+' · '+explanation+' · '+higher+' · '+count);
    leader.append(top,magnitude);
    if(nights)leader.append(dom('small',t('绝对差 ','Absolute ')+number(p.absolute_difference.sum)+' ms ÷ '+n,'cmp-difference'));
    leader.append(signed,dom('small',explanation,'cmp-difference'));
  }else{
    const unconfirmed=p.rows.some(r=>r.reason==='UNMAPPED');
    if(nights)leader.append(dom('span',count,'cmp-count'));
    const empty=dom('strong',unconfirmed?t('本人归属未确认','Subject unverified'):t('暂无共同记录','No paired records'),'cmp-none');
    empty.tabIndex=-1;
    empty.setAttribute('role','status');
    leader.append(dom('span',title),empty,
      dom('small',t('暂不计算差值','No differences calculated')));
  }
  if(nights){
    leader.append(dom('small',t('两项差值只计共同晚','Both differences use paired nights only'),'cmp-cohort'));
    if(n)leader.append(dom('small',t('共同日期 ','Paired dates ')+p.difference.dates.map(compact).join(' · '),'cmp-dates'));
  }
  group.append(leader);
  for(const [source,common,own,cls] of [[p.left,p.common_a,p.own_a,'a'],[p.right,p.common_b,p.own_b,'b']] as const){
    const col=dom('div',undefined,'cmp-stat');
    col.append(dom('span',brand(source)+' · '+(sleep?t('共同晚均值','Paired mean'):t('共同日均值','Paired mean')),'cmp-key cmp-'+cls),
      dom('strong',nights?nightTime(common):display(mean(common),p)));
    if(nights){
      col.append(dom('small',t('自身有效晚均值 · 覆盖 ','Own mean · Coverage ')+own.n+t(' 晚',' nights'),'cmp-cohort'),
        dom('strong',nightTime(own),'cmp-own'));
      if(own.n)col.append(dom('small',t('有效日期 ','Eligible dates ')+own.dates.map(compact).join(' · '),'cmp-dates'));
    }else{
      col.append(dom('small',own.n?t('自身 ','Own ')+own.n+(sleep?t(' 晚均值  ',' nights  '):t(' 天均值  ',' days  '))+display(mean(own),p):t('暂无本人可用记录','No eligible readings')));
    }
    group.append(col);
  }
  if(old){
    const changes:string[]=[];
    const members=(before:Total,after:Total)=>{
      const add=after.dates.filter(x=>!before.dates.includes(x)).map(compact);
      const drop=before.dates.filter(x=>!after.dates.includes(x)).map(compact);
      return [add.length?t('新增 ','Added ')+add.join(', '):'',drop.length?t('移出 ','Removed ')+drop.join(', '):''].filter(Boolean).join(' · ');
    };
    for(const [name,a,b] of [[t('平均相差','Mean gap'),old.absolute_difference,p.absolute_difference],
      [title,old.difference,p.difference],[brand(p.left),old.common_a,p.common_a],[brand(p.right),old.common_b,p.common_b]] as const){
      if(a.n&&b.n&&a.sum*b.n!==b.sum*a.n)changes.push(name+'   '+display(mean(a),p,name===title)+' → '+display(mean(b),p,name===title));
    }
    const membership=members(old.difference,p.difference);
    if(membership||changes.length){
      const update=dom('div',undefined,'cmp-change');
      update.append(dom('strong',t('重算','Recalculated')),dom('span',membership||t('共同日期不变','Same paired dates')),
        dom('span',changes.join('   ·   ')||(n&&old.difference.n?t('均值未变','Means unchanged'):t('共同样本已更新','Paired sample updated'))));
      group.append(update);
    }
  }
  return group;
}

function breakdown(p:Panel,view:Comparison){
  const box=dom('details',undefined,'cmp-basis');
  box.append(dom('summary',t('复算依据与入组日期','Calculation and dates')));
  if(p.unit==='ms'){
    box.append(dom('p',t('按醒来日匹配同一人的唯一主睡。临时筛选要求实际重叠至少 ','Match a single main sleep by person and wake date. Provisional screen requires at least ')+
      (view.min_overlap_ms/60000)+t(' 分钟，且分别覆盖两段各自时长的 ',' minutes of overlap and at least ')+
      (100/view.min_each_denominator)+t('%。短重叠待确认。相减用整段实睡，非交集时长。','% of each interval. Review shorter overlaps. Subtract whole sleep durations.')));
  }else{
    box.append(dom('p',t('同一人、日期与两端午夜时刻均相同才配对。缺步数不补零，周期步数不作自然日。','Pair the same person, date and both local midnight instants. Exclude missing counts and cycle steps.')));
  }
  for(const [name,x] of [[brand(p.left)+t(' 自身',' own'),p.own_a],[brand(p.right)+t(' 自身',' own'),p.own_b],
    [brand(p.left)+t(' 共同',' paired'),p.common_a],[brand(p.right)+t(' 共同',' paired'),p.common_b],
    [t('平均绝对差','Mean absolute difference'),p.absolute_difference],
    [brand(p.left)+' − '+brand(p.right),p.difference]] as const){
    if(view.night_summary&&(x===p.own_a||x===p.own_b)){
      const line=dom('p');
      const value=x.n?number(x.sum)+' ms · '+x.n+t(' 晚均值 ',' nights, mean ')+nightTime(x):'—';
      line.append(dom('strong',name),dom('span',value),dom('small',x.dates.map(compact).join(' · ')));
      box.append(line);
      continue;
    }
    const line=dom('p'),value=x.n?number(x.sum)+' '+unit(p)+' ÷ '+x.n+(view.night_summary&&x.sum*1000%x.n?' ≈ ':' = ')+(p.unit==='ms'?number(x.sum/x.n):steps(x.sum/x.n))+' '+unit(p):'—';
    line.append(dom('strong',name),dom('span',value),dom('small',x.dates.map(compact).join('  ·  ')));
    box.append(line);
  }
  box.append(dom('small',t('仅显示时舍入。平均绝对差先按日取绝对值，再除以共同记录数。','Rounding is for display only. Average the daily absolute differences over paired dates.')));
  box.append(dom('small',t('库修订 ','Store revision ')+view.revision+'   ·   '+t('快照摘要 ','Snapshot digest ')+view.snapshot));
  return box;
}

function inspect(view:Comparison,p:Panel,r:Daily,open:(p:ObservationLink)=>Promise<void>,current:()=>boolean){
  const band=dom('section',undefined,'cmp-inspect'),head=dom('div',undefined,'cmp-selected');
  band.setAttribute('aria-label',r.day+' · '+t('当日详情','Daily details'));band.id='comparison-day';
  head.append(dom('strong',r.day),dom('span',r.delta===null?sentence(r):brand(p.left)+' − '+brand(p.right)+'  '+display(r.delta,p,true)));
  if(view.left_source&&r.delta!==null){
    const exact=sign(r.delta)+number(Math.abs(r.delta))+' ms';
    head.append(dom('span',exact));
    head.setAttribute('role','group');
    head.setAttribute('aria-label',r.day+' · '+t('Oura 减 WHOOP ','Oura minus WHOOP ')+exact);
  }
  if(r.overlap_ms!==null)head.append(dom('span',t('重叠 ','Overlap ')+duration(r.overlap_ms)+' · '+number(r.overlap_ms)+' ms'));
  band.append(head);
  for(const [s,name,cls] of [[r.a,p.left,'a'],[r.b,p.right,'b']] as const){
    const col=dom('div',undefined,'cmp-reading');
    const heading=dom('div',undefined,'cmp-reading-title');
    heading.append(dom('span',brand(name)+(view.left_source&&cls==='a'?' CSV':''),'cmp-key cmp-'+cls),dom('strong',display(selected(s),p)));
    col.append(heading);
    if(s.reason)col.append(dom('span',reason(s.reason),'cmp-excluded'));
    for(const [i,row] of s.points.entries()){
      const k=row.link;
      if(row.started&&row.ended)col.append(dom('small',row.started.replace('T',' ')+' → '+row.ended.replace('T',' '),'cmp-interval'));
      const included=i===s.selected;
      if(!included&&row.value!==null&&['MAIN_UNKNOWN','NO_SEGMENT','NO_SOURCE','NO_DAY_BOUNDARY','ZERO_SLEEP_DURATION'].includes(row.reason??'')){
        col.append(dom('small',t('仅列保存值 ','Saved value only ')+row.value+' '+k.unit));
      }
      if(included&&p.unit==='ms')col.append(dom('small',row.value+' s  ·  '+number(row.quantity!)+' ms'));
      if(!included&&row.reason&&row.reason!==s.reason)col.append(dom('small',reason(row.reason)));
      const returnKey='compare/'+k.id+'/'+k.revision;
      const trace:Trace={current,csv:view.left_source==='OURA_EXPORT'&&cls==='a',
        foreground:view.right_source==='WHOOP_FOREGROUND'&&cls==='b',link:k,fields:row.fields,value:row.value,excluded:!included,snapshot:view.snapshot,revision:view.revision,returnKey,until:view.until,span:p.rows.length};
      const go=button((included?t('查看原记录','Source'):s.reason==='FIELD_MISSING'&&row.value!==null?t('仅查看历史保存值','Saved history only'):t('回查未入组记录','Excluded source'))+'  ·  '+t('修订 ','Rev ')+k.revision+'  ↗',
        ()=>open({id:k.id,revision:String(k.revision),day:k.day,metric:k.metric,unit:k.unit,original_request:k.original,trace}),'cmp-origin');
      go.setAttribute('aria-label',[r.day,brand(name),go.textContent,k.vendor_id??k.id].join(' '));
      go.dataset.returnKey=returnKey;
      col.append(go);
    }
    for(const batch of s.receipts)for(const skip of batch.skipped){
      col.append(dom('small',reason(skip.state)+' · '+skip.path));
      if(skip.vendor_id)col.append(dom('small',t('未生成本地观测 · 原号 ','No local observation · vendor ID ')+skip.vendor_id));
    }
    band.append(col);
  }
  return band;
}

function axis(p:Panel,active:Daily,onDay:(r:Daily)=>void,sample:boolean){
  const scroll=dom('div',undefined,'analysis-scroll cmp-scroll'),plot=dom('div',undefined,'cmp-plot');
  const sleep=p.unit==='ms',factor=sleep?3600000:1;
  const max=Math.max(factor,...p.rows.flatMap(r=>[selected(r.a)??0,selected(r.b)??0]));
  const tick=sleep?factor:max>1000?1000:max>100?100:1;
  const ceiling=Math.ceil(max/tick)*tick;
  const labels=dom('div',undefined,'cmp-axis');
  for(const v of [ceiling,ceiling/2,0])labels.append(dom('span',number(v/factor)+(sleep?'h':'')));
  plot.append(labels);plot.style.setProperty('--days',String(p.rows.length));
  const buttons:HTMLButtonElement[]=[];
  for(const [index,r] of p.rows.entries()){
    const x=selected(r.a),y=selected(r.b);
    const deltaLabel=r.delta===null?t('无可用差值','No comparable difference'):r.delta===0?t('两边相同，差值为零','Equal, zero difference'):
      t('Oura 减 ','Oura minus ')+brand(p.right)+(r.delta<0?t('，负差 ',' negative '):t('，正差 ',' positive '))+display(Math.abs(r.delta),p);
    const caption=[r.day,sleep?t('主睡时长','Main sleep'):t('日步数','Steps'),'Oura '+display(x,p),brand(p.right)+' '+display(y,p),sentence(r),deltaLabel].join(' · ');
    const b=button('',()=>pick(index),'cmp-day');
    b.title=caption;b.dataset.day=r.day;b.setAttribute('aria-label',caption);b.setAttribute('aria-controls','comparison-day');
    b.setAttribute('aria-pressed',String(r===active));
    const pair=dom('span',undefined,'cmp-pair');pair.setAttribute('aria-hidden','true');
    for(const [n,cls] of [[x,'a'],[y,'b']] as const){
      const bar=dom('span',n===null?'–':n===0?'0':'','cmp-bar cmp-'+cls);
      if(n===null)bar.classList.add('cmp-gap');
      else if(n===0)bar.classList.add('cmp-zero');
      else bar.style.height=(100*n/ceiling)+'%';
      pair.append(bar);
    }
    const delta=r.delta===null?'—':sign(r.delta)+number(Math.abs(r.delta)/(sleep?1000:1))+(sleep?'s':'');
    b.append(pair,dom('span',compact(r.day)),dom('span',delta,'cmp-daily-delta'));
    // Tab moves focus without selecting. Once the browser has scrolled,
    // keep the focused bars clear of the sticky scale as well.
    if(sample)b.onfocus=()=>requestAnimationFrame(()=>{
      if(document.activeElement===b&&b.matches(':focus-visible'))reveal(index);
    });
    b.onkeydown=e=>{
      const next=e.key==='ArrowRight'?index+1:e.key==='ArrowLeft'?index-1:e.key==='Home'?0:e.key==='End'?buttons.length-1:null;
      if(next!==null&&buttons[next]){e.preventDefault();buttons[next].focus();pick(next)}
    };
    buttons.push(b);plot.append(b);
  }
  function reveal(index:number){
    if(!scroll.isConnected)return;
    const frame=scroll.getBoundingClientRect(),day=buttons[index].getBoundingClientRect();
    // In a narrow comparison the scale scrolls with the plot. Keep the
    // selected date and delta centred if a full column no longer fits.
    const pinned=getComputedStyle(labels).position==='sticky';
    const first=frame.left+(pinned?labels.offsetWidth:0)+5,last=frame.right-5;
    if(day.width>last-first)scroll.scrollLeft+=(day.left+day.right-first-last)/2;
    else if(day.left<first)scroll.scrollLeft-=first-day.left;
    else if(day.right>last)scroll.scrollLeft+=day.right-last;
  }
  function pick(index:number){
    reveal(index);
    buttons.forEach((b,i)=>b.setAttribute('aria-pressed',String(i===index)));
    onDay(p.rows[index]);
  }
  scroll.append(plot);
  queueMicrotask(()=>reveal(p.rows.indexOf(active)));
  return scroll;
}

export function deviceComparison(view:Comparison,open:(p:ObservationLink)=>Promise<void>,state:ComparisonState={}){
  const root=card();
  root.classList.add('device-comparison');root.dataset.revision=view.revision;
  const head=dom('div',undefined,'cmp-head'),title=dom('div');
  title.append(dom('h3',t('设备横评','Device comparison')),
    dom('small',view.from+' — '+view.until+'   ·   '+t('工程合成','Synthetic fixture')+
      (view.left_source?' · '+view.zone+t(' · 本人主睡 · 官方 CSV 与前台睡眠',' · Personal main sleep · official CSV and foreground sleep'):'')));
  const choices=dom('div',undefined,'cmp-choices');
  choices.setAttribute('role','group');choices.setAttribute('aria-label',t('比较指标','Measure'));
  head.append(title,choices);
  const main=dom('div',undefined,'cmp-body');
  root.append(head,main);
  if(!boundComparison(view)||!view.panels.some(p=>p.rows.some(r=>[r.a,r.b].some(s=>s.points.length||s.receipts.length)))){
    const notice=dom('p',t('本人归属未确认，暂不显示设备横评。','Subject unverified. Comparison unavailable.'),'cmp-none');
    notice.tabIndex=-1;
    main.append(notice);
    return root;
  }
  let choice=0;
  const tabs:HTMLButtonElement[]=[];
  function switchPanel(p:Panel){
    state.metric=p.metric;
    const day=p.rows.find(r=>r.day===state.day)??p.rows.find(r=>r.delta!==null)??p.rows[0];
    tabs.forEach((b,i)=>b.setAttribute('aria-pressed',String(view.panels[i]===p)));
    const detail=dom('div');
    function pick(r:Daily){
      const ticket=++choice;
      state.day=r.day;
      detail.replaceChildren(inspect(view,p,r,open,()=>root.isConnected&&ticket===choice));
    }
    pick(day);
    const legend=dom('div',undefined,'cmp-legend');
    legend.append(dom('span',p.unit==='ms'?t('按醒来日 · 小时','Wake date · hours'):t('自然日 · 步','Calendar day · steps')),
      dom('span',t('— 未入组或缺测','— Unpaired or missing')));
    if(p.unit==='ms'){
      legend.insertBefore(dom('span',t('临时筛选 · 重叠 ≥ ','Provisional · overlap ≥ ')+(view.min_overlap_ms/60000)+
        t(' 分钟且各 ≥ ',' min and ≥ ')+(100/view.min_each_denominator)+t('%','% each')),legend.lastChild);
    }
    main.replaceChildren(summary(p,state.prior?.find(x=>x.metric===p.metric),view.night_summary),legend,axis(p,day,pick,
      view.mode==='ENGINEERING_SYNTHETIC'&&view.left_source==='OURA_EXPORT'&&view.right_source==='WHOOP_FOREGROUND'),detail,breakdown(p,view));
  }
  for(const p of view.panels){
    const tab=button(p.unit==='ms'?t('主睡时长','Main sleep'):t('日步数','Daily steps'),()=>switchPanel(p));
    tab.dataset.metric=p.metric;
    tabs.push(tab);choices.append(tab);
  }
  switchPanel(view.panels.find(p=>p.metric===state.metric)??view.panels[0]);
  return root;
}
