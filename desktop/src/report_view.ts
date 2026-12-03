import {medicalResults} from './medical_results.js';
import {medicalPreview,medicalEvidence,type EvidenceSelection} from './medical_preview.js';
import {last} from './catalog_common.js';
import {readReport} from './report_progress.js';
import {action,api,button,card,dom,field,group,label,pageHeader,shortReceipt,showError,stamp,t,type Asset} from './catalog_common.js';
import {submitCatalog} from './catalog_delivery.js';
import {markOnPaper,type UserMark,type Box} from './report_mark.js';

const keys=['test','result','unit','range','flag'] as const;
type Column=typeof keys[number];
type Fields=Record<Column,string>;
type DateText={role:'exam'|'collection'|'report';raw:string;value:string;box:Box};
type Note={text:string;box:Box;kind?:'INK_MARK'|'SIGNATURE'|'STAMP'};
interface Page {number:string;width:string;height:string;dates:DateText[];notes:Note[];blocks:Note[]}
interface SourceRow {key:string;page:string;fields:Fields;box:Box;cells:Partial<Record<Column,Box>>;review:'READ'|'CHECK'}
interface Adopted {id:string;revision:string;confirmation:string;item:{kind:string;status:string;item_key:string;unit:string|null;clinical_time:{value:string|null};typed:{metric_id:string;value:{state?:boolean|null;amount?:{numerator:string;denominator:string};operator?:string}}};transcription:string|null}
interface Report {pages:Page[];rows:SourceRow[];media:string;format:string}
interface ReviewRow {key:string;included:boolean;exam_date:string;fields:Fields}
interface Review {rows:ReviewRow[];texts:Record<string,string>;marks?:UserMark[]}
export interface Draft {id:string;label:string;document:Report;existing_original?:string|null}
export interface SavedReport {document:Report;observations?:Adopted[];history:{at:string;request:string;review:Review}[];more:boolean}
export interface Comparisons {more:boolean;series:{test:string;unit:string;rows:{original:string;revision:string;day:string;value:string;key:string}[]}[]}
type ReadPage={draft:string}|{original:string};
type Open=(id:string)=>Promise<void>;
const columnNames:Record<Column,[string,string]>={test:['项目','Test'],result:['结果','Result'],unit:['单位','Unit'],range:['参考范围','Reference range'],flag:['标记','Flag']};
const dateNames:Record<DateText['role'],[string,string]>={exam:['检查日期','Exam date'],collection:['采样日期','Collection date'],report:['报告日期','Report date']};
function noteName(note:Note){
  if(note.kind==='INK_MARK')return t('图形印记','Visible mark');
  if(note.kind==='SIGNATURE')return t('签名位置','Signature location');
  if(note.kind==='STAMP')return t('印章位置','Stamp location');
  return t('报告批注','Report annotation');
}
function pageLabel(p:string){return t('第 '+p+' 页','Page '+p)}
function examDay(text:string):string{
  const match=text.normalize('NFKC').match(/(\d{4})[-/.年]\s*(\d{1,2})[-/.月]\s*(\d{1,2})/);
  if(!match)return '';
  const iso=match[1]+'-'+match[2].padStart(2,'0')+'-'+match[3].padStart(2,'0');
  const millis=Date.parse(iso+'T00:00:00Z');
  return Number.isFinite(millis)&&new Date(millis).toISOString().slice(0,10)===iso?iso:'';
}
function baseReview(doc:Report):Review{
  const texts:Record<string,string>={};
  for(const p of doc.pages){
    p.dates.forEach((d,i)=>{texts[p.number+'.dates.'+i]=d.raw});
    p.notes.forEach((n,i)=>{texts[p.number+'.notes.'+i]=n.text});
  }
  const exams=doc.pages.flatMap(p=>p.dates.filter(d=>d.role==='exam'&&d.value).map(d=>examDay(d.value)));
  return {texts,rows:doc.rows.map(row=>{
    const local=doc.pages[Number(row.page)-1].dates.filter(d=>d.role==='exam'&&d.value).map(d=>examDay(d.value));
    const choices=new Set(local.length?local:exams);
    const day=choices.size===1?Array.from(choices)[0]:'';
    return {key:row.key,included:true,fields:{...row.fields},exam_date:day};
  })};
}
function dateGroups(container:HTMLElement){
  const entries=new Map<string,{node:HTMLDetailsElement;count:number}>();
  return (role:DateText['role'],value:string)=>{
    const key=role+'|'+value;
    let entry=entries.get(key);
    if(!entry){
      const node=dom('details',undefined,'report-date-group');
      node.append(dom('summary'));container.append(node);entry={node,count:0};entries.set(key,entry);
    }
    entry.count++;
    entry.node.firstElementChild!.textContent=t(...dateNames[role])+' · '+value+' ('+entry.count+')';
    return entry.node;
  };
}
function pageViewer(dest:HTMLElement,ref:ReadPage){
  let sequence=0,cached=0,image='',zoomed=false;
  return async function show(n:number,box?:Box,mark?:(box:Box)=>void){
    const token=++sequence;
    dest.replaceChildren(dom('p',t('正在打开原页…','Opening the original page…')));
    if(n!==cached){
      const r=await action('REPORT_PAGE',{...ref,page:n});
      if(!dest.isConnected||token!==sequence)return;
      if(!r.report_page||r.report_page.page!==n)throw Error('REPORT_READER_FAILED');
      image=r.report_page.image;cached=n;
    }
    if(!dest.isConnected||token!==sequence)return;
    const scroll=dom('div',undefined,'report-original'),sheet=dom('div',undefined,'report-sheet');
    const picture=dom('img');picture.alt=pageLabel(String(n));sheet.append(picture);
    let region:HTMLElement|undefined;
    if(box){
      const [left,top,right,bottom]=box.map(Number);
      region=dom('span',undefined,'report-region');
      region.setAttribute('aria-hidden','true');
      Object.assign(region.style,{left:left/100+'%',top:top/100+'%',width:(right-left)/100+'%',height:(bottom-top)/100+'%'});
      sheet.append(region);
    }
    scroll.append(sheet);
    function reveal(){
      requestAnimationFrame(()=>{
        if(!sheet.isConnected||token!==sequence||!picture.naturalWidth)return;
        if(region)region.scrollIntoView({block:'center',inline:'center'});
        else dest.scrollIntoView({block:'nearest'});
      });
    }
    const size=button('',()=>{zoomed=!zoomed;applySize();reveal()});
    function applySize(){sheet.classList.toggle('report-zoom',zoomed);size.textContent=zoomed?t('适合窗口','Fit to window'):t('放大原页','Enlarge page')}
    applySize();dest.replaceChildren(group(dom('strong',pageLabel(String(n))),size),scroll);
    if(mark)dest.prepend(...markOnPaper(sheet,mark,()=>{void show(n)}));
    picture.addEventListener('load',reveal,{once:true});
    picture.src='data:image/jpeg;base64,'+image;
    if(picture.complete)reveal();
  };
}
export interface ReportEditor {render:()=>void;dispose:()=>void}
// New selections wait for the signed preview's save and reopen verification.
const PREVIEW_REPORT_IMPORT_ENABLED = false;

export function createReportEditor(parent:HTMLElement,back:()=>void,open:Open,asset?:Asset):ReportEditor{
  let reader:ReturnType<typeof readReport>|undefined;
  let alive=true,busy=false,draft:Draft|undefined,doc=asset?.report?.document;
  let reviewed:Review|undefined=asset?.report?.history[0]?structuredClone(asset.report.history[0].review):undefined;
  const checked=new Set<string>();
  const evidenceByRow=new Map<string,EvidenceSelection>();
  async function choose(){
    if(busy)return;
    busy=true;
    try{
      const files=await api.invoke<{id:string}[]>('report_choose');
      if(!alive||files.length!==1)return;
      reader=readReport(files[0].id);
      const result=await reader.done;
      if(!alive||!result)return;
      draft=result;doc=result.document;reviewed=baseReview(doc);checked.clear();evidenceByRow.clear();
    }catch(error){if(alive)showError(error)}
    finally{
      reader=undefined;busy=false;
      if(alive){render();parent.querySelector<HTMLElement>(doc?'[data-report-caption]':'[data-choose-report]')?.focus({preventScroll:true});}
    }
  }
  async function leave(){
    if(busy)return;
    if(draft&&!busy)await action('REPORT_DISMISS',{draft:draft.id});
    if(alive)back();
  }
  function render(){
    if(!alive)return;
    const editing=Boolean(asset);
    const title=editing?t('更正报告','Correct report'):t('导入报告','Import report');
    const header=pageHeader(title,leave);parent.replaceChildren(header);
    if (!doc && !PREVIEW_REPORT_IMPORT_ENABLED) {
      const notice = card();
      notice.append(dom('p', t(
        '此预览版暂不支持导入或保存新报告。已保存的报告可在数据目录查看。要试用导入与保存，请在离线样例中选择 CSV。',
        'This preview cannot import or save new reports. Open saved reports in the catalog. To try import and save, choose CSV in the offline sample.'
      )));
      parent.append(notice);
      return;
    }
    if(!doc||!reviewed){
      const c=card();c.append(dom('p',busy?t('正在本机读取报告。','Reading the report on this Mac.'):t('选择 PDF、PNG、JPEG 或 HEIC 报告，对照原页核对要保存的项目。','Choose a PDF, PNG, JPEG or HEIC report and check its entries against the original.')));
      const select=button(t('选择报告','Choose report'),choose,'primary');select.disabled=busy;select.dataset.chooseReport='';c.append(select);
      parent.append(c);return;
    }
    const source=doc,review=reviewed,ref:ReadPage=asset?{original:asset.original}:{draft:draft!.id};
    const preview=dom('section');preview.setAttribute('aria-live','polite');
    const show=pageViewer(preview,ref);
    const caption=card(draft?.label??asset?.title);caption.tabIndex=-1;caption.dataset.reportCaption='';
    if(draft?.existing_original){
      const id=draft.existing_original;caption.append(dom('p',t('本机已有这份原件。','This original is already saved.')),
        shortReceipt(id),button(t('打开已有保存','Open existing save'),async()=>{if(draft)await action('REPORT_DISMISS',{draft:draft.id});await open(id)}));
    }
    for(const p of source.pages)caption.append(button(pageLabel(p.number),()=>show(Number(p.number))));
    const rows=dom('div'),dayInputs=new Map<string,HTMLInputElement>(),checks=new Map<string,HTMLElement>();
    const confirmations=new Map<string,HTMLInputElement>();
    const uncheck=(key:string)=>{checked.delete(key);const input=confirmations.get(key);if(input)input.checked=false;};
    for(const [i,row] of source.rows.entries()){
      const saved=review.rows[i],box=card(saved.fields.test);
      const select=field('checkbox');select.checked=saved.included;select.onchange=()=>{saved.included=select.checked;validate()};
      box.append(group(label(t('纳入本次保存','Include in save'),select),button(t('核对原行','View source row')+' · '+pageLabel(row.page),()=>show(Number(row.page),row.box))));
      const grid=dom('div',undefined,'report-fields');
      for(const k of keys){
        const cell=dom('div'),input=field('text',saved.fields[k]);input.maxLength=512;
        input.oninput=()=>{saved.fields[k]=input.value;validate()};
        cell.append(label(t(...columnNames[k]),input));
        const src=row.cells[k];if(src)cell.append(button(t('原文','Original')+' · '+(row.fields[k]||'—'),()=>show(Number(row.page),src),'report-origin'));
        grid.append(cell);
      }
      const day=field('date',saved.exam_date);day.oninput=()=>{saved.exam_date=day.value;validate()};grid.append(label(t('检查日期','Exam date'),day));box.append(grid);
      grid.addEventListener('input',()=>{uncheck(row.key);validate();});
      dayInputs.set(row.key,day);
      {
        const ok=field('checkbox');ok.checked=checked.has(row.key);ok.onchange=()=>{if(ok.checked)checked.add(row.key);else checked.delete(row.key);validate()};
        confirmations.set(row.key,ok);
        const instruction=label(t('已对照原页核实此行','I checked this row against the original')+(source.rows.length>1?' · '+row.key:''),ok);
        checks.set(row.key,instruction);box.append(instruction);
      }
      if(last.state.synthetic){
        const page=source.pages[Number(row.page)-1], selection=evidenceByRow.get(row.key)??{};
        evidenceByRow.set(row.key,selection);
        box.append(medicalEvidence(page.blocks,selection,i=>{void show(Number(row.page),page.blocks[i].box);},()=>{
          uncheck(row.key);medical?.invalidate();validate();
        },source.rows.length>1?row.key:undefined));
      }
      rows.append(box);
    }
    const metadata=card(t('日期和报告批注','Dates and report annotations'));
    const dateGroup=dateGroups(metadata);
    for(const p of source.pages){
      const add=(k:string,name:string,original:string,b:Box,exam=false,destination:HTMLElement=metadata)=>{
        const input=field('text',review.texts[k]??original);input.maxLength=4096;
        let prior=examDay(input.value);
        input.oninput=()=>{review.texts[k]=input.value;for(const r of source.rows)if(r.page===p.number)uncheck(r.key);validate();};
        if(exam)input.onchange=()=>{
          const date=examDay(input.value);
          if(prior && date!==prior)for(const r of review.rows){
            if(r.key.startsWith(p.number+'.')&&r.exam_date===prior){r.exam_date=date;dayInputs.get(r.key)!.value=date}
          }
          prior=date;validate();
        };
        destination.append(label(name,input),button(pageLabel(p.number)+' · '+t('查看原文','Show original')+' · '+name,()=>show(Number(p.number),b)));
      };
      p.dates.forEach((d,i)=>add(p.number+'.dates.'+i,t(...dateNames[d.role]),d.raw,d.box,d.role==='exam',dateGroup(d.role,(review.texts[p.number+'.dates.'+i]??d.raw)===d.raw?d.value||d.raw:review.texts[p.number+'.dates.'+i])));
      p.notes.forEach((n,i)=>add(p.number+'.notes.'+i,noteName(n),n.text,n.box));
      const marks=review.marks??[];
      if(marks.length<32)metadata.append(button(pageLabel(p.number)+' · '+t('标记签名或印章','Mark a signature or stamp'),()=>{
        void show(Number(p.number),undefined,b=>{(review.marks??=[]).push({page:p.number,box:b});render()});
      }));
      marks.forEach((mark,i)=>{if(mark.page===p.number)metadata.append(group(
        button(pageLabel(p.number)+' · '+t('查看手动标记','View marked area'),()=>show(Number(p.number),mark.box)),
        button(t('移除此标记','Remove this mark'),()=>{marks.splice(i,1);render()})))});
    }
    const medical=last.state.synthetic?medicalPreview(
      ()=>{const pending=review.rows.some((r,i)=>r.included&&(source.rows[i].review==='CHECK'||!r.exam_date)&&!checked.has(r.key));
        if(pending)throw Error('REPORT_REVIEW_REQUIRED');
        const verified=Array.from(checked);
        const evidence=Object.fromEntries(review.rows.filter(r=>r.included&&Object.keys(evidenceByRow.get(r.key)??{}).length)
          .map(r=>[r.key,evidenceByRow.get(r.key)]));
        const expected:Record<string,string>={};
        for(const f of asset?.report?.observations??[]){
          if(Number(f.revision)>Number(expected[f.id]??'0'))expected[f.id]=f.revision;
        }
        return asset?{original:asset.original,previous:asset.latest,review,verified,evidence,expected}:{draft:draft!.id,review,verified,evidence};
      },
      key=>{const row=source.rows.find(r=>r.key===key);if(row)void show(Number(row.page),row.box);}
    ,Array.from(new Set(source.pages.flatMap(p=>p.dates.filter(d=>d.role==="collection" && d.value).map(d=>d.value.slice(0,10)))))):undefined;
    // Changes to transcription or its review basis invalidate pending and already rendered previews.
    if(medical)for(const region of [rows,metadata]){
      region.addEventListener('input',medical.invalidate);
      region.addEventListener('change',medical.invalidate);
    }
    const save=button(t('核对并保存','Review and save'),async()=>{
      if(busy||save.disabled)return;
      busy=true;save.disabled=true;
      try{const selection=medical?.selection();
        if(selection)await submitCatalog(editing?'P0_ADOPT_REPORT':'P0_IMPORT_AND_ADOPT',selection,open);
        else await submitCatalog(editing?'AMEND_REPORT':'IMPORT_REPORT',asset?{original:asset.original,previous:asset.latest,review}:{draft:draft!.id,review},open);
      }catch(err){showError(err)}
      finally{busy=false;if(alive)validate()}
    },'primary');
    function validate(){
      for(const [i,r] of review.rows.entries()){
        const instruction=checks.get(r.key);
        if(instruction)instruction.hidden=!last.state.synthetic&&source.rows[i].review!=='CHECK'&&Boolean(r.exam_date);
      }
      const chosen=review.rows.filter(r=>r.included);
      save.disabled=busy||!chosen.length||chosen.some(r=>!r.fields.test.trim()||(source.rows.find(s=>s.key===r.key)?.review==='CHECK'||!r.exam_date)&&!checked.has(r.key));
    }
    validate();parent.append(caption,preview,rows);
    if(!source.rows.length)parent.append(dom('p',t('尚未识别出可核对的表格行。请查看原页。','No reviewable table rows were found. Open the original page.')));
    if(metadata.childElementCount>1)parent.append(metadata);
    if(medical)parent.append(medical.pane);
    parent.append(group(save,button(t('取消','Cancel'),leave)));
  }
  return {render,dispose:()=>{alive=false;reader?.cancel()}};
}
export function showSavedReport(parent:HTMLElement,a:Asset,edit:()=>void,turn:(offset:number)=>Promise<void>,jump:(original:string,key:string)=>Promise<void>,key?:string){
  const report=a.report!,entry=report.history[0];if(!entry)return;
  const preview=dom('section'),show=pageViewer(preview,{original:a.original});
  const top=card(t('已核对的报告','Reviewed report'));parent.append(top,preview);
  if(!a.offset)top.append(button(t('更正报告','Correct report'),edit));
  if(!a.offset&&last.state.synthetic)top.append(button(t('追加或更正已采纳的观测','Adopt or correct observations'),edit));
  if(report.observations?.length){
    const facts=card(t('已采纳的观测','Adopted observations'));
    const heads=new Map<string,number>();
    for(const fact of report.observations)heads.set(fact.id,Math.max(heads.get(fact.id)??0,+fact.revision));
    for(const fact of report.observations){
      const row=report.document.rows.find(r=>r.key===fact.item.item_key),v=fact.item.typed.value;
      const val=v.amount?(v.operator??'')+' '+v.amount.numerator+'/'+v.amount.denominator:String(v.state??t('未知','Unknown'));
      facts.append(dom('p',[fact.item.typed.metric_id,val,fact.item.unit,fact.item.clinical_time.value].filter(Boolean).join(' · ')),
        shortReceipt(fact.id));
      const current=heads.get(fact.id)===+fact.revision;
      if(!current||fact.item.status==='RETRACTED')facts.append(dom('small',fact.item.status==='RETRACTED'?t('已撤回','Withdrawn'):t('历史修订','Earlier revision')));
      else facts.append(button(t('撤回采纳','Withdraw adoption')+' · '+fact.item.typed.metric_id,async()=>{
        await submitCatalog('P0_ADOPT_REPORT',{original:a.original,previous:a.latest,withdraw:{id:fact.id,revision:fact.revision}},async()=>turn(0));
      }));
      if(row)facts.append(button(t('查看观测原行','Show observation source row')+' '+row.key,()=>show(+row.page,row.box)));
      else facts.append(dom('p',t('手工确认','Manual confirmation')),shortReceipt(fact.confirmation));
    }
    parent.append(facts);
    const day=report.observations.map(o=>o.item.clinical_time.value?.slice(0,10)).find(Boolean)??'';
    medicalResults(parent,day,async ref=>{
      if(ref.original===a.original){
        const source=report.document.rows.find(r=>r.key===ref.key);
        if(source){await show(+source.page,source.box);preview.scrollIntoView({block:'nearest'});}
      }else if(ref.original){await jump(ref.original,ref.key)}
    });
  }
  for(const p of report.document.pages)top.append(button(pageLabel(p.number),()=>show(+p.number)));
  for(const r of entry.review.rows.filter(item=>item.included)){
    const raw=report.document.rows.find(row=>row.key===r.key)!;
    const box=card(r.fields.test);box.dataset.reportRow=r.key;
    box.append(dom('p',[r.fields.result||t('空白','Blank'),r.fields.unit,r.fields.range,r.fields.flag,r.exam_date].filter(Boolean).join(' · ')),
      button(pageLabel(raw.page)+' · '+t('定位原行','Show source row'),()=>show(+raw.page,raw.box)));parent.append(box);
    if(r.key===key){box.classList.add('analysis-source');box.tabIndex=-1;queueMicrotask(()=>box.focus())}
  }
  const meta=card(t('日期和报告批注','Dates and report annotations'));
  const dateGroup=dateGroups(meta);
  for(const [k,v] of Object.entries(entry.review.texts)){
    const [page,group,index]=k.split('.'),p=report.document.pages[+page-1];
    const raw=group==='dates'?p.dates[+index]:p.notes[+index];
    if(raw){const name=group==='dates'?t(...dateNames[p.dates[+index].role]):noteName(p.notes[+index]);
      const date=group==='dates'?p.dates[+index]:undefined;
      const section=date?dateGroup(date.role,v===date.raw?date.value||v:v):meta;
      section.append(dom('p',v?name+' · '+v:name),button(pageLabel(page)+' · '+name,()=>show(+page,raw.box)));}
  }
  for(const mark of entry.review.marks??[])meta.append(button(pageLabel(mark.page)+' · '+t('查看手动标记','View marked area'),()=>show(Number(mark.page),mark.box)));
  if(meta.childElementCount>1)parent.append(meta);
  const history=card(t('核对与更正历史','Review and correction history'));
  for(const e of report.history){
    const d=dom('details');d.append(dom('summary',stamp(e.at)),shortReceipt(e.request));
    for(const row of e.review.rows)d.append(dom('p',row.fields.test+' · '+[row.fields.result||t('空白','Blank'),row.fields.unit,row.fields.range,row.fields.flag,row.exam_date,row.included?'':t('已排除','Excluded')].filter(Boolean).join(' · ')));
    for(const v of Object.values(e.review.texts))d.append(dom('p',v));
    for(const mark of e.review.marks??[])d.append(button(pageLabel(mark.page)+' · '+t('查看手动标记','View marked area'),()=>show(Number(mark.page),mark.box)));
    history.append(d);
  }
  if(a.offset)history.append(button(t('较新记录','Newer history'),()=>turn(Math.max(0,a.offset-8))));
  if(report.more)history.append(button(t('更早记录','Older history'),()=>turn((a.offset||0)+8)));
  parent.append(history);
}
export function comparisonCards(parent:HTMLElement,data:Comparisons|undefined,open:(id:string,key:string,revision:string)=>Promise<void>){
  if(!data?.series.length)return;
  const c=card(t('报告结果对照','Report comparisons'));
  for(const item of data.series){
    c.append(dom('h4',item.test));
    for(const r of item.rows){
      const b=button(r.day+' · '+r.value+' '+item.unit,()=>open(r.original,r.key,r.revision));b.dataset.returnKey=r.original+'/'+r.key;c.append(b);
    }
  }
  if(data.more)c.append(dom('p',t('仅显示本次读取范围内的报告。','Showing the reports in this reading window.')));
  parent.append(c);
}
