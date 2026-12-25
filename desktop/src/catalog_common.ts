import {sourceDictionary} from './source_dictionary_data.js';
type SleepSaveReceipt = {request:string;committed_at:string;count:number;source:string;state:string};
import {english, text} from './i18n.js';
import {errorMessage} from './contract.js';
import type {Delivery} from './catalog_delivery.js';

export {english, text as t};
export interface Field {id:string;name:string;value:string;unit:string;metric:string|null}
export interface Form {title:string;day:string;time:string|null;offset:string;note:string;fields:Field[]}
export type CsvEncoding = 'Utf8'|'Gb18030';
export interface FileLocator {type:string;mapping?:{encoding:CsvEncoding};location?:{sheet:string;value:string};reviewed_date?:string;span?:{byte_start:string;byte_end:string;line_start:string;line_end:string};width?:string;height?:string;rect?:string[]}
export interface GarminReading {day:string;offset:string;steps:string}
export interface Asset {
  metrics?:string[]|null;
  report?:import('./report_view.js').SavedReport;
  garmin_reviews?:{proposal:string;revision:string;eligible:boolean;saved:GarminReading;incoming:GarminReading}[];
  device_origin?:{device:string;host_received:string|null};
  original:string;latest:string;title:string;at:string;kind:string;retracted:boolean;matched?:string;
  detail:string;source:string;form?:Form;history?:{at:string;operation:string;request:string;form:Form|null}[];
  records?:{account_zone?:string|null;vendor_field?:string|null;side?:string|null;source_tool?:string|null;dictionary_version?:string|null;editable_exam?:boolean;location?:FileLocator;id:string;revision:number;status:string;metric:string;value:string|null;raw:string;unit:string;day:string|null;note:string;episode?:string|null;cycle?:{start:string;end:string|null;offset_minutes:string}|null}[];
  csv_edits_available?:boolean;fixture_edits_available?:boolean;
  more?:boolean;path?:string;bytes?:number;csv_encoding?:CsvEncoding|null;offset:number;
}
export interface ReportPoint {id:string;original_request:string;revision:string;value:string;unit:string;metric:string;day:string}
export interface TrendPoint {id:string;revision:string;day:string;metric:string;kind:string;origin:string;value:string|null;state:string;unit:string;episode?:string;started?:string|null;ended?:string|null;observed_at?:string|null;device_name?:string|null}
export function episodeLabel(episode?:string|null){
  return episode==='main'?text('主睡眠','Main sleep'):episode==='nap'?text('小睡','Nap'):'';
}
export interface DeviceSeries {overflow?:boolean;origin:string;metric:string;unit:string;kind:string;days:string[];points:TrendPoint[]}
export interface Cards {sleep_sample?:import('./sleep_sample.js').SleepSample;device_comparison?:import('./device_comparison.js').Comparison;device_comparison_unavailable?:string;device_comparison_fixture_day?:string;device_comparison_fixture_span?:number;reports?:import('./report_view.js').Comparisons;device_more?:boolean;device_page_size?:number;availability?:{has_assets:boolean;has_trend_measure:boolean};device_series?:DeviceSeries[];trend:{days:string[];points:TrendPoint[]};exams:{records:ReportPoint[];change:string|null}[];manual:{original:string;title:string;day:string;name:string;value:string;unit:string;metric:string;offset:string}[]}
export interface Preview {unmapped_image?:boolean;hint?:FileLocator;invalid_date?:{line:number;reported:string;cells:string[];headers:string[]};sheets?:string[];options?:import("./catalog_table.js").TableChoice["options"];digest?:string;templates?:import("./catalog_table.js").TableChoice["templates"];id:string;request:string;selection:string;length:number;kind:string;rows:{location?:FileLocator;metric_id:string;value:string;unit:string;observed_date:string;utc_offset:string;value_state:string}[];editable:boolean;offset:number;total_rows:number;page_size:number}
export interface DeviceSetup {brand:string;unit:string;view:{state:string;readiness?:string;paired?:boolean;receipts:{request:string;at:string;state:string}[];pending?:string[];queued?:number;outcome?:string;attempt_at?:string}}
export interface FieldPage {original:string;offset:number;total:number;more:boolean;page_size:number;rows:{source:string;source_sha256?:string;record:string;path:string;type:string;value:string;brand:string;endpoint:string;array_depths?:number[]}[]}
export interface DayReceipt {request:string;start:string;end:string;zone:string|null;attempted:string;checked:string;outcome:string;received:number|null;originals:string[]}
export interface DayReceiptPage {space:string;brand:string;metric:string;connection:string;day:string;rows:DayReceipt[];more:boolean;offset:number}
export interface State {
  sample_request?:{request:string;state:string;permission_id?:string};
  single_batch?:import('./single_batch.js').Batch;
  sample_csv_export?: {state:string; request:string; target:string; original:string; bytes:number};personal_comparison?:import('./personal_comparison.js').PersonalComparison;garmin_background?:boolean;day_receipts?:DayReceiptPage;source_fields?:FieldPage;medical_days?:string[];medical_result?:import("./medical_results.js").MedicalResult|null;report_progress?:import('./report_progress.js').ReportProgress;report_draft?:import('./report_view.js').Draft;report_page?:{page:number;image:string};region_view?:import('./device_regions.js').RegionView;oura_setup_check?:string;whoop_setup_check?:{code:string;redirect:string|null;client_id:string|null};device_connections?:Record<string,string>;whoop_local?:{binding_file?:string;supplement_installed?:boolean};device_activity?:Record<string,DeviceSetup|null>;device_setup?:DeviceSetup;state?:string;allowed_actions?:string[];synthetic?:boolean;connected?:boolean;catalog_revision?:string;
  eight_sleep?:import('./eight_sleep.js').EightState;
  garmin_personal?:import('./garmin_personal.js').PersonalState;
  view_context?:string; saved_device_sources?:string[]; eight_connected?:boolean; garmin_connected?:boolean;
  providers?:Record<string,{connected?:boolean;configured?:boolean;state?:string;receipt_state?:string;scope_evidence?:string;request_id?:string;outcome_at?:string}>;
  connector_activity?:Partial<Record<import('./source_status.js').Device,import('./source_status.js').SourceAttempt>>;
  whoop_sleep?:{connected:boolean;paused?:boolean;last_attempt?:import('./source_status.js').SourceAttempt|null;current_save?:SleepSaveReceipt|null;receipts:SleepSaveReceipt[]};
  whoop_standing?:State["standing"];
  standing_history?:{requests:string[];committed_at:Record<string,string|null>;more:boolean};
  whoop_selected?:{receipts:{request:string;state:string}[]};
  read_errors?:Record<string,string|null>;
  standing?:{history?:{next?:{start_day:string;end_day:string};target?:string;available:boolean;from:string|null;covered_from:string|null;latest:string;permitted_from:string}|null;provider?:"WHOOP"|"OURA";control_request?:string|null;enabled?:boolean;resume_pending?:boolean;last_poll?:string;save_request?:string;last_poll_at?:string;committed_at?:string};
  device_saves?:import("./device_saves.js").SavePage;
  device_readings?:{rows:TrendPoint[];present_metrics?:string[];more:boolean;page_size:number;offset:number;revision:string};
  catalog?:{rows:Asset[];offset:number;more:boolean};asset?:Asset;analysis_cards?:Cards;catalog_delivery?:Delivery|null;
  manual_result?:{original:string;request:string};file_result?:{request:string;state:string};file_preview?:Preview;file_preparing?:string;
  file_schema?:string;workbook_storage_ready?:boolean;file_import_available?:boolean;standard_csv_only?:boolean;file_diagnostic?:{selection:string;row?:number;column?:number};workbook_grid?:{sheet:string;focus:string;rows:{row:number;cells:{address:string;value:string;formula:boolean}[]}[]};
  original_chunk?:{length:number;offset:number;kind:string;bytes?:number[];base64?:string};}
export interface Gate {device_save?:{unit:string;request:string;at:string};challenge:string;request:string;operation:string;summary:{offline_sleep_sample?:boolean;form?:Form;rows?:number;timezone?:string;device?:string;saved?:GarminReading;incoming?:GarminReading};provider?:string}
export interface View {offline_rehearsal?:boolean;device_exercise?:boolean;soma_exercise?:boolean;busy:boolean;error?:string;review?:Gate;state:State;environment?:string;file_imports?:boolean; bundled_csv?: boolean;png_imports?:boolean;background_capable?:boolean}
type Api={invoke<T>(op:string,args?:Record<string,unknown>|Uint8Array):Promise<T>};
export const api=(window as unknown as {__TAURI__:{core:Api}}).__TAURI__.core;
export const dom=<K extends keyof HTMLElementTagNameMap>(tag:K,txt?:string,cls?:string)=>{const e=document.createElement(tag);if(txt!==undefined)e.textContent=txt;if(cls)e.className=cls;return e};
export function button(label:string,f:()=>void|Promise<void>,cls?:string){const b=dom('button',label,cls);b.type='button';b.onclick=()=>void Promise.resolve().then(f).catch(showError);return b}
export function pageHeader(title:string,back?:()=>void|Promise<void>){
  const header=dom('header',undefined,'page-header');
  header.append(dom('h2',title));
  if(back)header.append(button(text('返回','Back'),back));
  return header;
}
export async function waitForRead(current:()=>boolean){
  while(current()&&!free())await new Promise<void>(resolve=>setTimeout(resolve,65));
  return current();
}
export function label(name:string,control:HTMLElement){const l=dom('label',name);l.append(control);return l}
export const field=(type:string,value='')=>{const i=dom('input');i.type=type;i.value=value;return i};
export const group=(...children:Node[])=>{const d=dom('div',undefined,'buttons');d.append(...children);return d};
export const card=(name?:string)=>{const c=dom('article',undefined,'asset-card');if(name)c.append(dom('h3',name));return c};
export function stamp(s?:string){if(!s)return '—';const d=new Date(s);return Number.isNaN(d.valueOf())?s:new Intl.DateTimeFormat(english?'en-GB':'zh-CN',{dateStyle:'medium',timeStyle:'medium'}).format(d)}
export function metric(k:string,source=''){const d:Record<string,[string,string]>={'SLEEP.NIGHT_DURATION':['当晚睡眠时长','Nightly sleep duration'],'SLEEP.HEART_RATE':['睡眠平均心率','Mean sleeping heart rate'],'ROOM.AIR_TEMPERATURE':['室内空气温度','Room air temperature'],'BED.SURFACE_TEMPERATURE':['床面实测温度','Measured bed surface temperature'],'BED.TARGET_TEMPERATURE':['床温设定值','Target bed temperature'],'BED.THERMAL_LEVEL':['温控档位','Temperature level'],'BODY.SKIN_TEMPERATURE':['皮肤温度','Skin temperature'],'BODY.SKIN_TEMPERATURE_DELTA':['皮温变化量','Skin temperature change'],'UNCLASSIFIED':['待分类','Unclassified'],'OXYGEN.SATURATION':['腕带血氧','Wristband oxygen saturation'],'ACTIVITY.STEPS':['步数','Steps'],'SLEEP.PERIOD_DURATION':['逐段睡眠时长','Sleep duration per episode'],'EXAMPLE.LENGTH':['长度','Length'],'EXAMPLE.DURATION':['时长','Elapsed time']};const brand=({'WHOOP API':'WHOOP','WHOOP_API':'WHOOP','Oura API':'Oura','OURA_API':'Oura','Garmin Personal API':'Garmin','GARMIN_PERSONAL_API':'Garmin','GARMIN_PUSH':'Garmin','Garmin':'Garmin'} as Record<string,string>)[source];
  const family=k==='ACTIVITY.STEPS'?'steps':k==='SLEEP.PERIOD_DURATION'?'sleep':'';
  const entry=brand&&family?sourceDictionary.metrics.find(m=>m.brand===brand&&m.stage==='implemented'&&m.family===family):undefined;
  return entry?text(entry.title,entry.english):d[k]?text(...d[k]):k}
export function unit(k:string){const d:Record<string,[string,string]>={count:['步','steps'],s:['秒','s'],ms:['毫秒','ms'],level:['档','level'],bpm:['次/分','bpm']};return d[k]?text(...d[k]):k}
export function kind(k:string){return k==='MANUAL'?text('手工','Manual entry'):k==='FILE'?text('文件','Files'):text('设备','Devices')}
export function notify(s:string){const e=document.querySelector<HTMLElement>('#status')!;e.textContent=s}
const errors:Record<string,[string,string]>={
  LOCAL_DAY_NOT_FINISHED:['请只选择已结束的本地日期。','Choose completed local dates only.'],
  LOCAL_WINDOW_CHANGED:['时区或日期已变化，请重新选择并检查。','The time zone or date range changed. Select the dates and check again.'],
  LOCAL_CURSOR_MISMATCH:['上次同步进度与所选日期不一致，已停止读取。','The previous sync does not match these dates. Reading stopped.'],
  LOCAL_WAKE_DAY_CONFLICT:['睡眠结束日与本地日期不一致，已停止。','The wake date does not match the local date. Reading stopped.'],
  WINDOW_NOT_ADMITTED:['请按顺序选择连续 1 至 7 天。','Choose 1 to 7 consecutive days in order.'],
  OUTSIDE_WINDOW:['发现所选日期范围外的记录，整批未保存。','A record is outside the selected dates. The batch was not saved.'],
  INVALID_INSTANT:['无法核定记录的时间或时区。','A timestamp or its time zone could not be verified.'],
  OURA_EXPORT_STEP_CONFLICT:['两列步数不一致，整份文件未保存。','The step columns disagree. No file was saved.'],
  OURA_EXPORT_DAY_CONFLICT:['同一行的日期不一致，整份文件未保存。','Dates in the same row disagree. No file was saved.'],
  OURA_EXPORT_SUBJECT:['无法确认整份文件只属于同一人，未保存。','The file could not be verified as belonging to one person. Nothing was saved.'],
  OURA_EXPORT_UNVERIFIED_COLUMN:['原件含无法核对的列，整份文件未保存。','The CSV has unsupported columns. No file was saved.'],
  OURA_EXPORT_NO_SUPPORTED_METRIC:['未找到可用步数或完整睡眠片段。日汇总不能用作主睡。','No usable steps or sleep episodes. A daily total cannot stand in for main sleep.'],
  OURA_EXPORT_SLEEP_DURATION:['睡眠时长无效或超过片段长度，整份文件未保存。','The sleep duration is invalid or longer than the episode. No file was saved.'],
  WHOOP_ACCOUNT_MISMATCH:['本次读取的账号不一致，未保存。','The account changed during this read. Nothing was saved.'],
  CANCELLED_NOT_COMMITTED:['保存已取消，确认未提交。','Save cancelled. No changes were committed.'],
  QUERY_ORIGINAL_REQUEST:['请先用最初的保存原号核对本机结果，勿重发。','Check the original save number locally. Do not resend.'],
  CONFIRMATION_EXPIRED:['确认已过期，请重新打开资料核对。','The confirmation expired. Reopen the item to review it.'],
  CATALOG_ORIGIN_CHANGED:['所选原件与记录不符，请返回资料列表重新选择。','This record belongs to a different file. Select it again from Data.'],
  VERSION_CONFLICT:['记录已有更新，请重新打开资料，核对最新修订。','This record has changed. Reopen it and review the latest revision.'],
  ACTION_NOT_AVAILABLE:['当前空间未启用这项操作。','This action is unavailable in this space.'],
  INVALID_VALUE:['请输入本项单位下的有效数值。','Enter a valid number in the displayed unit.'],
  INVALID_QUERY:['无法核对所选操作，请重新打开资料后再试。','The selection could not be verified. Reopen the item and try again.'],
  CATALOG_RECOVERY_REQUIRED:['请先回查上次操作的原保存号。','Check the previous save receipt before continuing.'],
  MANUAL_INPUT_INVALID:['请检查日期、数值和单位。可只写文字。','Check the date, numbers and units. A note by itself is also valid.'],
  FILE_SIZE_LIMIT:['文件须大于零且不超过 10 MiB，请重新选择。','Choose a non-empty file of up to 10 MiB.'],
  OCR_NATIVE_PAGE_UNAVAILABLE:['此系统支持 PNG 和 JPEG。PDF 与 HEIC 原页渲染需要 Mac。','Choose PNG or JPEG on this system. PDF and HEIC page rendering requires a Mac.'],
  REPORT_IMPORT_PAUSED: ['实验识别结果仅供逐行核对，保存未启用。','Experimental OCR results are for review. Saving is unavailable.'],
  REPORT_READER_FAILED:['读取中断，请重新选择报告。','Reading stopped. Select the report again.'],
  REPORT_INVALID:['请核对报告字段以及日期格式。','Check the report fields and the date format.'],
  REPORT_FORMAT_UNSUPPORTED:['请选择 PDF、PNG、JPEG 或 HEIC 报告。','Choose a PDF, PNG, JPEG or HEIC report.'],
  REPORT_MODEL_UNAVAILABLE:['本机报告识别组件暂不可用。','The local report reader is unavailable.'],
  REPORT_MIXED_PAGE:['同页含文字和扫描图像，此版本尚未支持。','This version does not support pages mixing embedded text and scans.'],
  REPORT_ENCRYPTED:['请先选择一份已解锁的自有报告。','Choose an unlocked copy of the report.'],
  REPORT_UNREADABLE:['文件无法读取。请核对原件，再重新选择。','This file could not be read. Check the original and select it again.'],
  REPORT_PAGE_LIMIT:['每份报告支持 1 至 32 页。','Select a report with 1 to 32 pages.'],
  REPORT_IMAGE_LIMIT:['照片像素超过本机读取上限。','This image exceeds the local pixel limit.'],
  REPORT_TEXT_LIMIT:['这份报告的文字或行数超过本机读取上限。','This report exceeds the local text or row limit.'],
  REPORT_NO_TEXT:['未找到可读取文字。请核对所选原件。','No readable text was found. Check the selected original.'],
  REPORT_TIMEOUT:['读取超时。可以取消后重新选择较小的报告。','Reading timed out. Select a smaller report and try again.'],
  FILE_BATCH_LIMIT:['每次最多选择 20 份文件。','Choose up to 20 files at a time.'],
  ORIGINAL_LOCATION_UNAVAILABLE:['找不到导入时的文件。在记录上点「定位数据」可查看已保存的内容。','The imported file is unavailable. Use Show in source on a record to view the saved copy.'],
  ORIGINAL_REPLACED:['原位置的文件已变更。在记录上点「定位数据」可查看导入时的内容。','The file at this location has changed. Use Show in source on a record to view the imported copy.'],
  STANDARD_CSV_REQUIRED:['请选择具有标准列标题的 CSV 文件。','Choose a CSV file with the standard column headings.'],
  FILE_FORMAT_UNSUPPORTED:['请选择 CSV、XLSX 或受支持的 PNG。','Choose CSV, XLSX or a supported PNG.'],
  FILE_SCHEMA_REQUIRED:['请先在此演练空间启用表格定位，再核对并保存。','Enable spreadsheet origins in this rehearsal space, then review and save the file.'],
  WORKBOOK_PACKAGE_LIMIT:['工作簿展开后超过读取上限。请另存较小的工作簿。','This workbook exceeds the unpacked size limit. Save a smaller workbook and select it again.'],
  WORKBOOK_XML_LIMIT:['工作表的结构超过读取上限。请拆分工作表后再试。','This worksheet exceeds the structural limit. Split it into smaller sheets and try again.'],
  WORKBOOK_CELL_LIMIT:['所选工作表的单元格超过上限。请缩小工作表。','This sheet contains too many cells. Select a smaller sheet.'],
  WORKBOOK_CELL_TYPE:['所选单元格的类型尚不支持。请核对原表。','This cell type is unsupported. Check the original worksheet.'],
  WORKBOOK_SHEET_REQUIRED:['请选择工作簿中一张可见的工作表。','Choose a visible sheet from this workbook.'],
  WORKBOOK_CELL_ADDRESS:['无法核对原单元格的位置。请重新选择工作表。','The cell address could not be verified. Select the worksheet again.'],
  WORKBOOK_HEADER_CHANGED:['列标题已变化，请重新核对本工作表的列。','The column headers have changed. Review the column mapping again.'],
  WORKBOOK_PART_MISSING:['工作簿缺少所需的工作表或共享内容。请核对原文件。','A required worksheet or shared component is missing. Check the original workbook.'],
  WORKBOOK_XML:['工作簿内容无法解析。请核对原文件。','The workbook contents could not be read. Check the original file.'],
  WORKBOOK_STRUCTURE:['工作簿结构不受支持或文件已损坏，请核对原件。','The workbook is damaged or uses an unsupported structure. Check the original.'],
  WORKBOOK_FORMULA_TARGET:['所选单元格含公式，请选取含原始报告值的列。','A selected cell contains a formula. Choose a column containing the reported values.'],
  WORKBOOK_CELL_MISSING:['所选行缺少单元格，请核对原表。','A selected row has a missing cell. Check the original sheet.'],
  INVALID_EXCEL_DATE:['所选格不是此工作簿日期体系中的有效日期。','The selected cell is not a valid date in this workbook’s date system.'],
  CONFIRMATION_DECLINED:['已取消，本次更改未保存。','Cancelled. Your changes were not saved.'],
  HOST_BUSY:['正在处理上一项操作，请稍候。','PTDS is still processing the previous action.'],
  SCREEN_MAPPING_REQUIRED:['无法可靠对应这份报告的指标、日期或单位，尚未保存。','The measure, date or unit could not be matched reliably. Nothing has been saved.'],
  TABLE_COLUMNS:['请核对分隔符和每行的列数。','Check the delimiter and the number of fields on each line.'],
  TABLE_NO_LAYOUT:['无法按支持的编码和分隔符读取此表。','This table could not be read with the supported encodings and delimiters.'],
  TABLE_METRIC_UNIT:['请核对指标原词和原表的显式单位。','Check the measure label and explicit unit in the source.'],
  TABLE_AMBIGUOUS_COLUMNS:['有多列的内容完全相同，无法唯一定位。请核对原表。','Two columns contain the same values. Check the source before saving.'],
  INVALID_DATE:['原行日期无效。请核对原件后更正并重新选择。','The source row has an invalid date. Correct the file and select it again.'],
  REPORT_REVIEW_REQUIRED:['请先对照原件更正待核数值。','Check uncertain values against the original before saving.']
};
export function describeError(e:unknown){const k=String(e instanceof Error?e.message:e);return errors[k]?text(...errors[k]):errorMessage(k)}
export function showError(e:unknown){notify(describeError(e))}
export let last:View={busy:false,state:{}};
export let onSnapshot:(v:View)=>void=()=>{};
export function subscribe(f:typeof onSnapshot){onSnapshot=f}
export async function snap(){
  const raw=await api.invoke<Omit<View,'state'> & {state:State|null}>('connect_state');
  const v:View={...raw,state:raw.state??{state:'OPENING_SPACE'}};
  last=v;onSnapshot(v);return v;
}
const wait=(n:number)=>new Promise<void>(r=>setTimeout(r,n));
let active=false;
let inFlightRead:Promise<State>|undefined;
let waitingActions=0;
// A local lookup can distinguish dispatch from its later status read.
// This trace is never passed to IPC and carries no permission.
type LookupTrace={context?:string;sent:boolean};
export async function action(name:string,query?:Record<string,unknown>,lookup?:LookupTrace):Promise<State>{
  if(inFlightRead){
    waitingActions++;
    try{await inFlightRead.catch(()=>{});}finally{waitingActions--;}
  }
  if(lookup&&lookup.context!==last.state.view_context)throw Error('STALE');
  return performAction(name,query,lookup);
}
// Only a terminal read in this action can associate the error with its frame.
const sampleFrames=new WeakMap<Error,View>();
export function sampleFailure(e:unknown,v:View){return e instanceof Error&&sampleFrames.get(e)===v}
async function performAction(name:string,query?:Record<string,unknown>,lookup?:LookupTrace):Promise<State>{
  if(active)throw Error('HOST_BUSY');active=true;
  try{await api.invoke('connect_action',{action:name,query:query??null});
    if(lookup)lookup.sent=true;
    const until=Date.now()+(name==='REPORT_READ'?155000:135000);
    do{
      const v=await snap();
      if(!v.busy&&!v.review){
        if(!v.error)return v.state;
        const error=Error(v.error);
        if(name.startsWith('SAMPLE_')&&v.environment==='SYNTHETIC_TEST')sampleFrames.set(error,v);
        throw error;
      }
      await wait(85);
    }while(Date.now()<until);
    throw Error('HOST_DELIVERY_UNKNOWN');
  }finally{active=false}
}
// A click carries the original save number through background refreshes. Only
// this local, read-only request is retried when the native worker is occupied.
export async function selectedDetail(id:string,offset:number,current:()=>boolean){
  waitingActions++;
  const until=Date.now()+135000;
  try{
    while(current() && Date.now()<until){
      if(!free()||inFlightRead){await wait(35);continue;}
      try{return await performAction('CATALOG_DETAIL',{original:id,offset});}
      catch(error){
        if(String(error instanceof Error?error.message:error)!=='HOST_BUSY')throw error;
        await wait(35);
      }
    }
    if(current())throw Error('HOST_BUSY');
  }finally{waitingActions--;}
}
// A user action can follow an automatic reading without competing for the host.
export async function passiveRead(name:string,query:Record<string,unknown>,current:()=>boolean,ready:()=>boolean){
  while(current() && (!free() || inFlightRead || waitingActions || !ready()))await wait(35);
  if(!current())return;
  const read=performAction(name,query);
  inFlightRead=read;
  try{return await read;}
  finally{if(inFlightRead===read)inFlightRead=undefined;}
}
export async function untilPreview(selection:string){const until=Date.now()+120000;
  do{const v=await snap();if(v.error)throw Error(v.error);
    if(v.state.file_preview?.selection===selection)return v.state.file_preview;
    if(!v.state.file_preparing&&!v.busy)throw Error('PREVIEW_EXPIRED');await wait(120)
  }while(Date.now()<until);throw Error('HOST_DELIVERY_UNKNOWN');
}
export const navigationBusy=(v:View)=>Boolean(v.review || (v.busy && !inFlightRead));
export const free=()=>!active&&!last.busy&&!last.review;
export function shortReceipt(id:string){const c=dom('code',id);c.className='receipt';return c}
export async function originalBytes(original:string,stored:boolean,bytes:number,current:()=>boolean){
  if(bytes<=0||bytes>10*1024*1024)throw Error('FILE_SIZE_LIMIT');
  const result=new Uint8Array(bytes);
  for(let offset=0;offset<bytes;){
    const state=await passiveRead(stored?'CATALOG_CHUNK':'CATALOG_PREVIEW_CHUNK',
      stored?{original,offset}:{preview:original,offset},current,()=>true);
    if(!current() || !state)return;
    const c=state.original_chunk;
    if(!c || c.offset!==offset || c.length!==bytes)throw Error('SOURCE_INTEGRITY_ERROR');
    if(!stored && typeof c.base64==='string'){
      const blockLimit = c.kind === 'IMAGE_OCR' ? 768 * 1024 : 192 * 1024;
      if(c.base64.length > 4 * Math.ceil(blockLimit / 3))throw Error('SOURCE_INTEGRITY_ERROR');
      const block=atob(c.base64);
      if(!block.length || block.length>blockLimit || offset+block.length>bytes)throw Error('SOURCE_INTEGRITY_ERROR');
      for(let i=0;i<block.length;i++)result[offset+i]=block.charCodeAt(i);
      offset+=block.length;
    }else{
      if(!Array.isArray(c.bytes)||!c.bytes.length||offset+c.bytes.length>bytes)throw Error('SOURCE_INTEGRITY_ERROR');
      result.set(c.bytes,offset);offset+=c.bytes.length;
    }
    await wait(0);
  }
  return result;
}
