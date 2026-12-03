import {mapColumns,type ColumnMap} from './catalog_table.js';
import {sleepValue} from "./measurement_display.js";
import {action,api,button,card,dom,field,group,last,metric,notify,originalBytes,pageHeader,waitForRead,t,unit,untilPreview,type Preview,type FileLocator,type CsvEncoding} from './catalog_common.js';
import {submitCatalog} from './catalog_delivery.js';

function columnName(n:number){let s='';for(let i=n+1;i>0;i=Math.floor((i-1)/26))s=String.fromCharCode(65+(i-1)%26)+s;return s}
interface Selected {id:string;name:string;path:string;length:number}
let originalGeneration=0;
export function clearOriginal(){originalGeneration++}
export async function originalView(parent:HTMLElement,id:string,stored:boolean,kind:string,length:number,encoding?:CsvEncoding|null,location?:FileLocator){
  clearOriginal();parent.replaceChildren(dom('p',t('读取原件…','Loading original…')));
  const generation=originalGeneration;
  const current=()=>generation===originalGeneration&&parent.isConnected;
  if(kind==='XLSX'){
    const loc=location?.location;
    if(!loc){parent.replaceChildren(dom('p',t('选择一项记录查看对应的原单元格。','Choose a record to see its original cell.')));return}
    const grid=(await action(stored?'CATALOG_WORKBOOK':'CATALOG_PREVIEW_WORKBOOK',{[stored?'original':'preview']:id,sheet:loc.sheet,cell:loc.value})).workbook_grid;
    if(!current()||!grid)return;
    const table=dom('table');table.setAttribute('aria-label',t('工作表原件','Original worksheet'));
    for(const line of grid.rows){
      const row=dom('tr');row.append(dom('th',String(line.row)));
      for(const cell of line.cells){const td=dom('td'),label=cell.address+' · '+cell.value+(cell.formula?t('（公式）',' (formula)'):'');
        td.append(cell.address===grid.focus?dom('mark',label):document.createTextNode(label));row.append(td)}table.append(row)
    }
    parent.replaceChildren(dom('strong',grid.sheet+'!'+grid.focus),table);return;
  }
  const bytes=await originalBytes(id,stored,length,current);
  if(!bytes||!current())return;
  if(kind==='IMAGE_OCR'){
    const img=dom('img');img.alt=t('导入时的报告原图','Report image as imported');
    try{
      // Use the existing img-src data: policy for the locally verified PNG.
      const reader=new FileReader();
      const source=await new Promise<string>((resolve,reject)=>{
        reader.onload=()=>typeof reader.result==='string'?resolve(reader.result):reject();
        reader.onerror=()=>reject();
        reader.readAsDataURL(new Blob([bytes],{type:'image/png'}));
      });
      if(!current())return;
      img.src=source;
      await img.decode();
      if(current()){
        const frame=dom('div',undefined,'original-frame');frame.append(img);
        if(location?.type==='IMAGE_REGION'&&location.rect){
          const [l,top,r,b]=location.rect.map(Number),w=Number(location.width),h=Number(location.height);
          const mark=dom('span',undefined,'original-region');mark.setAttribute('aria-label',t('此项在原图的位置','Location in original image'));
          Object.assign(mark.style,{left:(100*l/w)+'%',top:(100*top/h)+'%',width:(100*(r-l)/w)+'%',height:(100*(b-top)/h)+'%'});frame.append(mark);
        }
        parent.replaceChildren(frame)
      }
    }catch{
      if(current())parent.replaceChildren(dom('p',t('无法显示这份原图。请重新选择文件核对。','This image could not be displayed. Choose the file again to check it.')));
    }
  }else{
    const mapped=location?.type==='MAPPED_CSV_RECORD';
    const selected=encoding??location?.mapping?.encoding;
    const standard=location?.type==='CSV_RECORD'||location?.type==='OURA_EXPORT_ROW';
    const legacyUtf8=encoding===undefined&&!mapped&&(!stored||standard);
    const label=selected==='Gb18030'?'gb18030':selected==='Utf8'||legacyUtf8?'utf-8':undefined;
    if(!label||encoding===null||(mapped&&location.mapping?.encoding!==selected)){
      parent.replaceChildren(dom('p',t('无法核对这份 CSV 的原始编码。','The original encoding of this CSV could not be verified.')));return;
    }
    // Only the beginning of the file can have a byte-order mark. Keep interior U+FEFF.
    const decode=(from:number,to:number)=>new TextDecoder(label,{fatal:true,ignoreBOM:from>0}).decode(bytes.subarray(from,to));
    const pre=dom('pre');pre.tabIndex=0;pre.setAttribute('role','region');pre.setAttribute('aria-label',t('CSV 原件','Original CSV'));
    const span=location?.span;
    try{
      if(span){
        const start=Number(span.byte_start),end=Number(span.byte_end);
        if(!Number.isSafeInteger(start)||!Number.isSafeInteger(end)||start<0||end<=start||end>bytes.length)throw Error('INVALID_LOCATOR');
        pre.append(document.createTextNode(decode(0,start)),dom('mark',decode(start,end)),document.createTextNode(decode(end,bytes.length)));
      }else pre.textContent=decode(0,bytes.length);
    }catch{
      parent.replaceChildren(dom('p',t('无法按保存时的编码和位置读取这份 CSV。','This CSV could not be read using its recorded encoding and location.')));return;
    }
    parent.replaceChildren(pre);pre.querySelector('mark')?.scrollIntoView({block:'nearest'});
  }
}
export function filesPage(parent:HTMLElement,open:(id:string)=>Promise<void>,back:()=>void){
  const column=card(),files=dom('div'),output=dom('div');
  const header=pageHeader(t('导入','Import'),async()=>{
    if(!output.hasChildNodes()){back();return}
    if(await waitForRead(()=>column.isConnected))await cancelPreview();
  });
  parent.replaceChildren(header,column);
  async function cancelPreview(){
    generation++;clearOriginal();
    await api.invoke('connect_action',{action:'FILE_SELECTION',query:{selection:crypto.randomUUID().replaceAll('-','')}});
    output.replaceChildren();
    (files.querySelector<HTMLButtonElement>('button')??choose).focus();
  }
  let generation=0;
  const formats=dom('p',t('正在核对当前可用的文件格式…','Checking available file formats…'));
  column.append(formats);
  function showFormats(workbooks:boolean,standardOnly=false){
    if(standardOnly){formats.textContent=t('可导入标准 CSV。请选择含指标、数值、单位、日期和 UTC 偏移的标准表格。每次最多 20 份，每份最多 10 MiB。','You can import standard CSV files with columns for the measure, value, unit, date and UTC offset. Choose up to 20 files, 10 MiB each.');return}
    const table=workbooks?t('支持 CSV 和 Excel 工作簿（.xlsx）。','CSV and Excel workbooks (.xlsx) are supported.'):
      t('可导入标准 CSV。此密态数据空间暂不能保存 Excel 工作簿（.xlsx）或自选列映射。','You can import standard CSV files. Excel workbooks (.xlsx) and custom column mappings cannot yet be saved in this encrypted data space.');
    const image=last.png_imports?t('可识别本包支持版式的 PNG 报告。','Supported PNG report layouts can be recognised.'):
      t('本包未配置 PNG 识别。','PNG recognition is unavailable in this build.');
    formats.textContent=[table,image,t('每次最多 20 份，每份最多 10 MiB。','Choose up to 20 files, 10 MiB each.')].join(' ');
  }
  const upgrade=button(t('启用当前演练空间的表格定位','Enable spreadsheet origins in this rehearsal space'),async()=>{
      const state=await action('CATALOG_FILE_UPGRADE',{});if(state.file_schema==='11'){showFormats(true);upgrade.remove();notify(t('此空间已启用表格定位（版本 11）。','Spreadsheet origins are enabled in this space (version 11).'))}
    });upgrade.dataset.editionOnly='developer';
  const choose=button(t('选择文件','Choose files'),async()=>{
      function discardSelection(){
        generation++;clearOriginal();output.replaceChildren();files.replaceChildren();
      }
      let batch:Selected[];
      try{batch=await api.invoke<Selected[]>('catalog_choose')}
      catch(error){discardSelection();throw error}
      if(!batch.length)return;
      discardSelection();
      for(const item of batch){
        const line=dom('div',undefined,'file-choice');line.append(button(item.name,()=>preview(item)),dom('small',item.path));files.append(line)
      }
      if(batch.length===1)await preview(batch[0]);
    });
  choose.disabled=true;upgrade.disabled=true;column.append(upgrade,choose,files,output);
  void waitForRead(()=>column.isConnected).then(ok=>ok?action('CATALOG_FILE_CAPABILITIES',{}):undefined).then(s=>{
    if(!s||!column.isConnected)return;
    if(s.file_import_available!==true){formats.textContent=t('此密态数据空间暂不能导入文件。','File import is unavailable in this encrypted data space.');return}
    choose.disabled=false;
    if(s.standard_csv_only||s.workbook_storage_ready)upgrade.remove();
    else upgrade.disabled=false;
    showFormats(s.workbook_storage_ready===true,s.standard_csv_only);
  }).catch(()=>{formats.textContent=t('暂时无法核对支持的格式。请重新打开导入。','Available formats could not be checked. Reopen Import to try again.')});
  async function preview(item:Selected,mapping?:ColumnMap,binding?:string,worksheet?:string,edits:Record<string,string>={}){
    const index=++generation,selection=crypto.randomUUID().replaceAll('-','');
    await api.invoke('connect_action',{action:'FILE_SELECTION',query:{selection}});
    output.replaceChildren(dom('p',t('正在读取并校验文件…','Reading and validating the file…')));
    let p:Preview;
    try{
      let query:Record<string,unknown>={};
      if(worksheet)query={worksheet,original_digest:binding};
      else if(mapping){
        const {date,metric,value,unit,offset,sheet,header_row,encoding,delimiter}=mapping;
        query=sheet?{workbook:{sheet,header_row,date,metric,value,unit,offset},original_digest:binding}:
          {date_edits:edits,mapping:{encoding,delimiter,offset,date:String(date),metric:String(metric),value:String(value),unit:String(unit)},original_digest:binding};
      }
      await action('FILE_PREVIEW',{selection,file:item.id,...query});p=await untilPreview(selection);
    }catch(error){
      if(index!==generation)return;
      if(String(error instanceof Error?error.message:error)==='LIMIT_EXCEEDED'){
        output.replaceChildren(dom('p',t('这份文件的行数或解析后的数据量超过上限。请拆成较小的文件后再试。本次未保存。','The file exceeds the row or parsed data limit. Split it into smaller files and try again. Nothing has been saved.')));
        return;
      }
      const reason=error instanceof Error?error.message:String(error);
      const d=(await api.invoke<{state:{file_diagnostic?:{selection:string;row?:number;column?:number}}}>('connect_state')).state.file_diagnostic;
      if(d?.selection===selection&&d.row){
        const address=worksheet||mapping?.sheet;
        const place=address&&d.column!==undefined?address+'!'+columnName(d.column)+d.row:t('原文件第 ','Original line ')+d.row;
        output.replaceChildren(dom('strong',place),dom('p',reason==='WORKBOOK_FORMULA_TARGET'?t('所选单元格含公式。请核对原件，选择存有原始值的列后重试。','The selected cell contains a formula. Check the source and choose a column containing the reported values.'):t('请在此位置核对日期、数值及单位，更正原件后重新选择文件。此窗口尚未保存。','Check the date, value and unit here. Correct the source and select the file again. Nothing has been saved.')));return;
      }
      output.replaceChildren();throw error;
    }
    if(index!==generation)return;
    if(p.unmapped_image){
      const explanation=dom('div'),original=dom('div',undefined,'original'),grid=dom('div',undefined,'comparison');
      explanation.append(dom('p',t('这份报告有无法可靠配对的指标、数值或单位。请核对原图。','A measure, value or unit could not be matched reliably. Check the original image.')));
      if(p.hint)explanation.append(dom('p',t('原图标出了需要核对的指标位置。','The highlight marks the measure that needs review.')));
      explanation.append(button(t('取消预览','Cancel preview'),async()=>{
        generation++;clearOriginal();await api.invoke('connect_action',{action:'FILE_SELECTION',query:{selection:crypto.randomUUID().replaceAll('-','')}});
        output.replaceChildren(dom('p',t('预览已取消。','Preview cancelled.')));
      }));grid.append(explanation,original);output.replaceChildren(grid);
      await originalView(original,selection,false,'IMAGE_OCR',p.length,undefined,p.hint);return;
    }
    if(p.invalid_date&&p.digest&&mapping){
      const {line,reported,headers,cells}=p.invalid_date;
      const corrected=field('text','');corrected.placeholder='YYYY-MM-DD';corrected.setAttribute('aria-label',t('核对后的日期','Reviewed date'));
      const info=dom('p',t('第 '+line+' 行的原日期无效：','Invalid reported date on line '+line+': ')+reported);
      output.replaceChildren(info,dom('pre',headers.map((h,i)=>h+' · '+cells[i]).join('\n')),corrected,
        button(t('采用核对后的日期','Use reviewed date'),()=>preview(item,mapping,p.digest,undefined,{...edits,[String(line)]:corrected.value})),
        button(t('取消预览','Cancel preview'),cancelPreview));return;
    }
    if(p.sheets&&p.digest){
      output.replaceChildren(dom('h3',t('选择工作表','Choose a worksheet')), ...p.sheets.map(sheet=>button(sheet,()=>preview(item,undefined,p.digest,sheet))));return;
    }
    if(p.options&&p.digest){
      const digest=p.digest;
      mapColumns(output,{options:p.options,digest,templates:p.templates??{}},async map=>{if(index===generation)await preview(item,map,digest)},cancelPreview);
      return;
    }
    await display(item,p,index,mapping);
  }
  async function display(item:Selected,p:Preview,index:number,mapping?:ColumnMap){
    const grid=dom('div',undefined,'comparison');
    const left=dom('div'),right=dom('div');left.append(dom('h4',t('读取结果','Extracted data')));
    right.append(dom('h4',t('所选原件','Original file')));const original=dom('div',undefined,'original');right.append(original);grid.append(left,right);
    const buttons=group();output.replaceChildren(dom('h3',item.name),grid,buttons);
    const resultRows=dom('div'),pager=dom('div');left.append(resultRows,pager);
    const showPage=(page:Preview)=>{
      resultRows.replaceChildren();pager.replaceChildren();
      for(const [i,r] of page.rows.entries()){
        const row=dom('div',undefined,'row-review');
        row.append(dom('strong',metric(r.metric_id)),dom('span',r.observed_date+' '+(r.utc_offset??'')));
        if(page.editable){
          const value=field('text',r.value);value.setAttribute('aria-label',metric(r.metric_id)+' '+t('数值','value'));value.inputMode='decimal';
          row.append(group(value,dom('span',unit(r.unit)),button(t('应用更正','Apply correction'),async()=>{
            const state=await action('FILE_EDIT',{preview:page.id,selection:page.selection,ordinal:page.offset+i+1,value:value.value});
            if(state.file_preview&&generation===index)showPage(state.file_preview);
          })));
        }else row.append(dom('p',sleepValue(r.metric_id,r.value,r.unit)??(r.value+' '+unit(r.unit))));
        if(r.location?.reviewed_date)row.append(dom('p',t('日期已经人工核对。原件保留原日期。','The date was reviewed. The original retains the reported date.')));
        if(r.value_state!=='EXACT')row.append(dom('p',t('请对照原件核实此项。','Check this value against the original.')));
        if(r.location)row.append(button(t('定位数据','Show in source'),()=>originalView(original,p.id,false,p.kind,p.length,mapping?.encoding,r.location)));
        resultRows.append(row);
      }
      if(page.total_rows<=page.rows.length)return;
      pager.append(dom('p',t('当前记录','Records')+' '+(page.offset+1)+'–'+(page.offset+page.rows.length)+' / '+page.total_rows));
      const move=async(offset:number)=>{
        const state=await action('FILE_PREVIEW_PAGE',{preview:page.id,selection:page.selection,offset});
        if(generation===index&&state.file_preview?.id===page.id&&state.file_preview.offset===offset)showPage(state.file_preview);
      };
      if(page.offset>0)pager.append(button(t('上一页结果','Previous results'),()=>move(page.offset-page.page_size)));
      if(page.offset+page.rows.length<page.total_rows)pager.append(button(t('下一页结果','Next results'),()=>move(page.offset+page.page_size)));
    };
    showPage(p);
    buttons.append(button(t('核对并保存这份文件','Review and save file'),async()=>{
      if(await submitCatalog('FILE_SAVE',{preview:p.id,selection:p.selection},open)==='saved'){
        notify(t('文件已保存。','File saved.'));
      }
    },'primary'),button(t('取消预览','Cancel preview'),async()=>{
      await action('FILE_CANCEL',{preview:p.id,selection:p.selection});generation++;clearOriginal();output.replaceChildren();
      notify(t('预览已取消。','Preview cancelled.'));
    }));
    await originalView(original,p.id,false,p.kind,p.length,mapping?.encoding,p.kind==='XLSX'?p.rows[0]?.location:undefined);
  }
}
