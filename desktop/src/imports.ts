import {sleepValue} from './measurement_display.js';
import {msg} from './i18n.js';
import {fileReceiptState,fileReceiptText} from './receipt_view.js';
import {text as tr} from './trends.js';
// The file chooser supplies a digest. The Rust host reads the admitted synthetic
// fixture, owns the preview and binds SAVE to its request and selected rows.
export type FilePreview={id:string;request:string;digest:string;selection:string;revision?:string;editable?:boolean;raw_values?:string[];rows:Array<{metric_id:string;value:string;value_state?:string;unit:string;observed_date:string;utc_offset:string}>;regions?:Array<{rect:string[]}>|null};
type FileResult={request:string;state:string};
type Action=(operation:string,query:Record<string,unknown>)=>Promise<void>;
export class FileImports {
 private files=new Map<string,File>();
 private preview:FilePreview|null=null;
 private request='';
 private selection='';
 private last='';
 private selectionError='';
 constructor(private act:Action,private open:(request:string)=>void){}
 mount(host:HTMLElement){
  this.last='';
  const title=document.createElement('h3');title.textContent=msg("ui.import.a.table.or.report");
  const formats=document.createElement('p');formats.textContent=msg("ui.choose.a.csv.table.or.a.png");
  const chooser=document.createElement('input');chooser.type='file';chooser.multiple=true;chooser.accept='.csv,image/png';chooser.setAttribute('aria-label',msg("ui.choose.a.csv.file.or.png.screenshot"));
  const list=document.createElement('ul');const info=document.createElement('div');info.id='file-review-info';info.setAttribute('aria-live','polite');
  const drawList=()=>{list.replaceChildren();for(const [digest,file] of this.files){
   const item=document.createElement('li'),button=document.createElement('button');button.textContent=msg("ui.preview")+file.name;
   button.onclick=()=>this.act('FILE_PREVIEW',{digest,selection:this.selection});item.append(button);list.append(item)
  }};
  chooser.onchange=async()=>{
   const selected=Array.from(chooser.files??[]);
   const selection=crypto.randomUUID().replaceAll('-','');
   this.selection=selection;this.preview=null;this.request='';this.last='';this.selectionError='';
   this.files.clear();drawList();info.replaceChildren();
   await this.act('FILE_SELECTION',{selection});
   if(this.selection!==selection)return;
   if(selected.length>20){info.textContent=this.selectionError=msg("ui.choose.up.to.20.files.at.a");return}
   for(const file of selected){
    if(file.size>10*1024*1024||file.size===0){info.textContent=this.selectionError=msg("ui.choose.a.nonempty.file.of.10.mb");continue}
    if(this.selection!==selection)return;
    const sha=await crypto.subtle.digest('SHA-256',await file.arrayBuffer());
    const digest=Array.from(new Uint8Array(sha),n=>n.toString(16).padStart(2,'0')).join('');
    if(this.selection!==selection)return;
    this.files.set(digest,file);
   }
   drawList()
  };
  host.replaceChildren(title,formats,chooser,list,info);drawList();
 }
 update(enabled:boolean,busy:boolean,preview:FilePreview|undefined,result:FileResult|undefined){
  const host=document.querySelector<HTMLElement>('#file-imports');if(!host)return;
  host.hidden=!enabled;if(!enabled)return;
  const info=host.querySelector<HTMLElement>('#file-review-info');if(!info)return;
  if(preview && preview.selection===this.selection && this.files.has(preview.digest)){this.preview=preview;this.request=preview.request}
  const sameResult=result?.request===this.request ? result : undefined;
  if(sameResult?.state==='COMMITTED'||sameResult?.state==='ABSENT_CONFIRMED')this.preview=null;
  const key=JSON.stringify([this.preview?.id,this.preview?.revision,sameResult,busy,this.request,this.selectionError]);if(key===this.last)return;this.last=key;
  info.replaceChildren();
  if(this.selectionError)info.append(this.selectionError);
  const button=(label:string,click:()=>void)=>{const b=document.createElement('button');b.type='button';b.textContent=label;b.disabled=busy;b.onclick=click;info.append(b)};
  const p=this.preview;
  if(p){
   const note=document.createElement('p');note.textContent=(this.files.get(p.digest)?.name??msg("ui.selected.file"))+msg("ui.check.each.metric.date.and.unit.saving");info.append(note);
   const file=this.files.get(p.digest);
   const comparison=document.createElement('div');comparison.className='import-comparison';
   const column=(label:string)=>{
    const pane=document.createElement('div'), heading=document.createElement('h4');
    heading.textContent=label;pane.append(heading);comparison.append(pane);return pane;
   };
   const parsed=column(msg("ui.extracted.results")), original=column(msg("ui.original.file"));
   info.append(comparison);
   const needsReview=p.editable===true&&p.rows.some(row=>row.value_state!=='EXACT');
   for(const [index,row] of p.rows.entries()){
    const el=document.createElement('p');el.textContent=[row.observed_date,row.utc_offset,row.metric_id,sleepValue(row.metric_id,row.value,row.unit)??(row.value+' '+row.unit)].join(' · ');parsed.append(el);
    if(p.editable){
     const raw=document.createElement('p');raw.textContent=msg('file.ocr.raw')+(p.raw_values?.[index]??row.value);
     const input=document.createElement('input');input.type='text';input.inputMode='decimal';
     const name=msg('file.ocr.edit')+' · '+row.metric_id+' ('+row.unit+')';
     input.setAttribute('aria-label',name);input.placeholder=row.unit;
     const edit=document.createElement('button');edit.type='button';edit.textContent=msg('file.ocr.apply')+' · '+row.metric_id;edit.disabled=busy;
     edit.onclick=()=>{if(this.preview?.id===p.id&&this.selection===p.selection)void this.act('FILE_EDIT',{preview:p.id,selection:p.selection,ordinal:index+1,value:input.value})};
     parsed.append(raw,input,edit);
    }
   }
   if(needsReview){const hint=document.createElement('p');hint.setAttribute('role','status');hint.textContent=msg('file.ocr.review');parsed.append(hint)}
   const save=document.createElement('button');save.textContent=msg("ui.review.and.save.file");save.disabled=true;
   save.onclick=()=>{if(this.preview?.id===p.id && this.selection===p.selection)void this.act('FILE_SAVE',{preview:p.id,selection:p.selection})};
   info.append(save);
   const displayOriginal=async()=>{
    if(!file)throw new Error();
    if(/\.csv$/i.test(file.name)){
     const pre=document.createElement('pre');pre.textContent=await file.text();original.append(pre);
    }else{
     const bitmap=await createImageBitmap(file);
     try{
      const canvas=document.createElement('canvas');canvas.setAttribute('aria-label',file.name+msg("ui.original.image"));
      canvas.width=bitmap.width;canvas.height=bitmap.height;
      const context=canvas.getContext('2d');if(!context)throw new Error();
      context.drawImage(bitmap,0,0);original.append(canvas);
     }finally{bitmap.close()}
    }
    if(original.isConnected && this.preview?.id===p.id && this.selection===p.selection)save.disabled=busy||needsReview;
   };
   void displayOriginal().catch(()=>{original.append(msg("ui.the.original.could.not.be.displayed.select"))});
   button(msg("ui.cancel.this.preview"),()=>{this.preview=null;this.last='';void this.act('FILE_CANCEL',{preview:p.id,selection:p.selection})})
  }
  if(this.request){const id=this.request;
   const text=document.createElement('p');
   text.textContent=sameResult && sameResult.state!=='COMMITTED'
    ? fileReceiptText(id,fileReceiptState(sameResult.state))
    : msg("ui.original.save.request")+id+(sameResult?' · '+sameResult.state:'');
   info.append(text);
   button(msg("ui.look.up.this.save"),()=>void this.act('FILE_QUERY',{request:id}));
   if(sameResult?.state==='COMMITTED')button(msg("ui.view.saved.records"),()=>this.open(id))
  }
 }
}
