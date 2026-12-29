import {dom,t,type Asset,type FieldPage} from './catalog_common.js';
import {retainedMetric} from './retained_field.js';

export interface SourceKey {
  brand:string;origin:string;source:string;source_sha256:string;original:string;
  vendor_id:string|null;version:string|null;id:string;revision:number;day:string;metric:string;unit:string;
}
export interface RawField {path:string;value:string;unit:string}
export interface Trace {
  link:SourceKey;fields:RawField[];value:string|null;revision:string;snapshot:string;
  csv?:boolean;foreground?:boolean;returnKey:string;until:string;span:number;excluded?:boolean;
  current?:()=>boolean;
}
type FieldRow=FieldPage['rows'][number];
export interface Located {page?:number;csv?:{line:number;start:number;end:number;raw:string};asset:Asset;calendar?:string;rows:{row:FieldRow;offset:number;size:number}[]}
export interface Reader {
  csv?:(original:string,bytes:number)=>Promise<Uint8Array|undefined>;
  point:(id:string,revision:string)=>Promise<Asset|undefined>;
  detail:(original:string,offset:number)=>Promise<Asset|undefined>;
  fields:(original:string,offset:number)=>Promise<FieldPage|undefined>;
}

function sameOrigin(location:unknown,k:SourceKey,fields:RawField[]){
  if(!location||typeof location!=='object')return false;
  const raw=location as Record<string,unknown>;
  if(raw.type==='GARMIN_PERSONAL_DAY'){
    return k.brand==='GARMIN'&&k.vendor_id===null&&k.version===null&&raw.connection_id===k.origin&&
      raw.fetch_request_id===k.original&&raw.vendor_day===k.day;
  }
  if(!raw.location||typeof raw.location!=='object')return false;
  const src=raw.location as Record<string,unknown>;
  if(raw.type==='OURA_METRIC'){
    return k.brand==='OURA'&&k.source_sha256===''&&!fields.length&&src.connection_id===k.origin&&
      src.fetch_request_id===k.original&&src.vendor_id===k.vendor_id&&src.vendor_day===k.day;
  }
  if(raw.type!=='PROVIDER_JSON')return false;
  return src.connection_id===k.origin&&src.fetch_request_id===k.original&&src.vendor_day===k.day&&
    src.vendor_id===k.vendor_id&&src.content_version===k.version&&src.response_sha256===k.source_sha256&&
    typeof src.json_pointer==='string'&&fields.every(f=>f.path.startsWith(src.json_pointer+'/'));
}

async function exportRecord(trace:Trace,read:Reader,asset:Asset,location:unknown):Promise<Located|undefined>{
  const k=trace.link;
  if(k.brand!=='OURA'||k.metric!=='SLEEP.PERIOD_DURATION'||k.unit!=='s'||!k.vendor_id||
    k.origin!==k.source||asset.source!==k.source||asset.detail!=='CSV'||!asset.bytes||asset.retracted||
    !location||typeof location!=='object')return;
  const src=location as {type?:string;vendor_day?:string;span?:Record<string,string>};
  if(src.type!=='OURA_EXPORT_ROW'||src.vendor_day!==k.day||src.span?.kind!=='DATA')return;
  const line=Number(src.span.line_start),start=Number(src.span.byte_start),end=Number(src.span.byte_end);
  if(![line,start,end].every(Number.isSafeInteger)||line<2||start<1||end<=start||end>asset.bytes||
    src.span.line_start!==src.span.line_end||trace.fields.length!==1)return;
  const f=trace.fields[0];
  if(f.path!=='csv/'+line+'/total_sleep_duration'||f.unit!=='s'||f.value!==trace.value)return;
  const bytes=await read.csv?.(k.original,asset.bytes);
  if(!bytes||bytes.length!==asset.bytes||bytes[start-1]!==10)return;
  const sha=async(b:Uint8Array)=>Array.from(new Uint8Array(await crypto.subtle.digest('SHA-256',b.slice())),
    n=>n.toString(16).padStart(2,'0')).join('');
  const row=bytes.slice(start,end);
  if(await sha(bytes)!==k.source_sha256||await sha(row)!==k.version)return;
  const raw=new TextDecoder('utf-8',{fatal:true}).decode(row).replace(/\r?\n$/,'');
  const cells=raw.split(',');
  if(/[\n\r"]/.test(raw)||cells.length!==7||cells[0]!==k.day||cells[2]!==k.vendor_id||cells[5]!==f.value)return;
  return {asset,rows:[],csv:{line,start,end,raw}};
}

// Follow both pagers. A batch can span pages of observations and a single set of
// inputs can span pages of fields. The displayed date/value never serves as a key.
export async function locateSource(trace:Trace,read:Reader):Promise<Located|undefined>{
  const k=trace.link;
  if(!Number.isSafeInteger(k.revision)||k.revision<=0||!k.id||!k.original||!k.source)return;
  // Garmin's daily response has no vendor record id. Equal step counts are
  // common: verify the sibling date in the same retained array AND page digest.
  const garmin=k.brand==='GARMIN';
  let calendar:string|undefined;
  const missing=garmin&&trace.value===null&&!trace.fields.length;
  if(garmin){
    const [input]=trace.fields;
    if(!/^[a-f0-9]{64}$/.test(k.source_sha256)||k.unit!=='count'||k.metric!=='ACTIVITY.STEPS')return;
    if(!missing){
      if(trace.fields.length!==1||input.unit!=='count'||input.value!==trace.value
      ||!/^\/(0|[1-9]\d*)\/totalSteps$/.test(input.path))return;
      calendar=input.path.replace(/totalSteps$/,'calendarDate');
    }
  }
  let retainedPage:number|undefined;
  let asset=await read.point(k.id,String(k.revision)),offset=0;
  for(;;){
    if(!asset || asset.original!==k.original || asset.kind!==(trace.csv?'FILE':'DEVICE')||(asset.offset??0)!==offset)return;
    const hits=(asset.records??[]).filter(r=>r.id===k.id && r.revision===k.revision && r.day===k.day &&
      r.metric===k.metric && r.unit===k.unit && r.status==='ACTIVE' && r.value===trace.value);
    if(hits.length===1){
      if(trace.csv)return exportRecord(trace,read,asset,hits[0].location);
      if(!sameOrigin(hits[0].location,k,trace.fields))return;
      if(trace.foreground){
        const src=(hits[0].location as {location?:{page_index?:string}}).location;
        const index=src?.page_index;
        if(k.brand!=='WHOOP'||!index||!/^(0|[1-9]\d*)$/.test(index)||!Number.isSafeInteger(Number(index)+1))return;
        retainedPage=Number(index)+1;
      }
      break;
    }
    if(hits.length>1||!asset.more||offset>=1_000_000)return;
    offset+=50;
    asset=await read.detail(k.original,offset);
  }
  if(!trace.fields.length&&!missing)return {asset,rows:[]};
  const pending=new Map(trace.fields.map(f=>[f.path,f]));
  if(pending.size!==trace.fields.length)return;
  const rows:Located['rows']=[];
  let total:number|undefined;
  offset=0;
  let date:FieldRow|undefined;
  const stepPaths=new Set<string>();
  while(pending.size||garmin){
    const page=await read.fields(k.original,offset);
    if(!page||page.original!==k.original||page.offset!==offset||!Number.isSafeInteger(page.page_size)
      ||page.page_size<=0||!Number.isSafeInteger(page.total)||page.total<1||page.total>10_000_000
      ||(total!==undefined&&total!==page.total)||page.rows.length!==Math.min(page.page_size,page.total-offset))return;
    if(page.more!==(offset+page.rows.length<page.total))return;
    total=page.total;
    for(const row of page.rows){
      if(row.source!==k.source)continue;
      if(garmin){
        if(row.source_sha256!==k.source_sha256||row.brand!=='Garmin')return;
        if(/^\/(0|[1-9]\d*)\/totalSteps$/.test(row.path)){
          if(stepPaths.has(row.path))return;
          stepPaths.add(row.path);
        }
        if(/^\/(0|[1-9]\d*)\/calendarDate$/.test(row.path)&&row.value===k.day){
          if(missing&&!calendar)calendar=row.path;
          if(row.path!==calendar)return;
        }
      }
      const field=pending.get(row.path);
      if(garmin&&(field||row.path===calendar)){
        if(row.array_depths?.length!==1||row.array_depths[0]!==0)return;
        if(row.path===calendar){
          if(date||row.type!=='string'||row.value!==k.day)return;
          date=row;
          continue;
        }
      }
      if(!field)continue;
      if(trace.foreground&&row.source_sha256!==k.source_sha256)return;
      const mapped=retainedMetric(row.brand,row.endpoint,row.path,row.array_depths);
      if(!mapped||row.type!=='number'||row.brand.toUpperCase()!==k.brand||row.value!==field.value||
        (mapped.unit==='steps'?'count':mapped.unit)!==field.unit)return;
      rows.push({row,offset,size:page.page_size});pending.delete(row.path);
    }
    if(!page.more||offset+page.page_size>=total)break;
    offset+=page.page_size;
  }
  if(missing)return date&&calendar&&!stepPaths.has(calendar.replace(/calendarDate$/,'totalSteps'))?{asset,rows,calendar}:undefined;
  if(garmin&&(!date||rows.length!==1||date.endpoint!==rows[0].row.endpoint||date.record!==rows[0].row.record))return;
  return pending.size?undefined:{asset,rows,calendar,page:retainedPage};
}

export function traceDetails(trace:Trace,located:Located,open:(offset:number,path:string)=>void){
  const k=trace.link,box=dom('section',undefined,'compare-source');
  box.tabIndex=-1;
  const title=dom('h3',k.brand+' · '+k.day);
  if(trace.csv||trace.foreground){
    title.append(trace.excluded?t(' · 未入组',' · Excluded'):t(' · 主睡',' · Main sleep'));
    title.id='cmp-source-heading';
    box.setAttribute('aria-labelledby',title.id);
  }
  box.append(title,dom('small',k.metric+' · '+k.unit));
  if(!k.source_sha256)box.append(dom('p',t('仅保存指标，未保留来源页。','Metric only. No retained source page.')));
  if(trace.excluded)box.append(dom('p',t('仅回查保存历史，此记录未计入本次横评。','Saved history only. Excluded from this comparison.')));
  const line=dom('p',t('本地观测','Observation')+' '+k.id+' · '+t('修订','Revision')+' '+k.revision);
  box.append(line,dom('p',t('保存号','Save')+' '+k.original),
    dom('p',k.vendor_id?t('原号','Vendor ID')+' '+k.vendor_id:
      t('来源未提供原号，按连接和原日期定位','No vendor ID. Located by connection and source date')+' · '+k.origin+' / '+k.day));
  if(located.calendar)box.append(dom('p',located.calendar+' · '+k.day+(trace.value===null?t(' · 缺步数',' · Steps not recorded'):'')));
  if(located.page)box.append(dom('p',t('WHOOP 来源第 ','WHOOP source page ')+located.page+t(' 页','')));
  if(k.source_sha256)box.append(dom('p',(located.csv?t('文件 SHA-256 ','File SHA-256 '):t('来源页 SHA-256 ','Page SHA-256 '))+k.source_sha256));
  if(k.version)box.append(dom('p',t('来源内容版本','Source version')+' '+k.version));
  if(located.csv){
    const c=located.csv;
    box.append(dom('h3','OURA_EXPORT · CSV '+t('原行 ','line ')+c.line),
      dom('p','total_sleep_duration · '+trace.value+' s'),
      dom('code',c.raw),dom('p',t('原文件字节范围 ','Original byte range ')+'['+c.start+', '+c.end+')'));
  }
  for(const {row,offset,size} of located.rows){
    const m=retainedMetric(row.brand,row.endpoint,row.path,row.array_depths)!;
    const block=dom('div',undefined,'compare-field');
    const value=dom('strong',t(m.title,m.english)+' · '+Number(row.value).toLocaleString('en-US')+' '+m.unit);
    const stage=k.brand!=='WHOOP'?'':row.path.endsWith('/total_light_sleep_time_milli')?t('浅睡','Light sleep'):
      row.path.endsWith('/total_slow_wave_sleep_time_milli')?t('慢波','Slow-wave sleep'):
      row.path.endsWith('/total_rem_sleep_time_milli')?'REM':'';
    const jump=dom('button',(stage?stage+' · ':'')+t('原字段第 ','Field page ')+(1+offset/size)+t(' 页',''));
    jump.type='button';jump.onclick=()=>open(offset,row.path);
    block.append(value,dom('code',row.path),jump);box.append(block);
  }
  if(k.brand==='WHOOP'&&k.unit==='s'&&located.rows.length===3){
    const sum=located.rows.reduce((n,x)=>n+Number(x.row.value),0);
    const same=trace.value!==null&&Number.isSafeInteger(sum)&&sum/1000===Number(trace.value);
    const label=same?' = ':t(' · 与保存值不符，原保存 ',' · Saved value differs · ');
    box.append(dom('p',t('三项相加','Sum of stages')+' · '+sum.toLocaleString('en-US')+' ms'+label+
      (trace.value===null?'—':Number(trace.value).toLocaleString('en-US',{maximumFractionDigits:3})+' s'),'compare-equation'));
  }
  return box;
}
