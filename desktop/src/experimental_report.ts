// New selections live only in this view. The OCR IPC accepts grayscale pixels and cannot open a Store.
import {api,button,card,dom,group,label,pageHeader,describeError,t} from './catalog_common.js';
import type {ReportEditor} from './report_view.js';

type Line={text:string;bounds:[number,number,number,number]};
type Reading={engine:string;lines:Line[]};
type Source={file:File;bytes:Uint8Array;native:boolean};
const MAX_FILE=10*1024*1024,MAX_EDGE=2048;

function dimensions(bytes:Uint8Array):[number,number]|undefined{
  const view=new DataView(bytes.buffer,bytes.byteOffset,bytes.byteLength);
  if(bytes.length>=24&&view.getUint32(0)===0x89504e47&&view.getUint32(4)===0x0d0a1a0a
      &&view.getUint32(8)===13&&view.getUint32(12)===0x49484452){
    for(let i=8;i+12<=bytes.length;){
      const length=view.getUint32(i),kind=view.getUint32(i+4);
      if(length>bytes.length-i-12)throw Error('REPORT_UNREADABLE');
      if(kind===0x6163544c)throw Error('REPORT_FORMAT_UNSUPPORTED');
      if(kind===0x49444154)return [view.getUint32(16),view.getUint32(20)];
      i+=12+length;
    }
    throw Error('REPORT_UNREADABLE');
  }
  if(bytes.length<4||view.getUint16(0)!==0xffd8)return;
  for(let i=2;i+4<=bytes.length;){
    if(bytes[i++]!==0xff)break;
    while(i<bytes.length&&bytes[i]===0xff)i++;
    const marker=bytes[i++];
    if(marker===0xd9||marker===0xda||i+2>bytes.length)break;
    if(marker===0x01||(marker>=0xd0&&marker<=0xd7))continue;
    const length=view.getUint16(i);
    if(length<2||i+length>bytes.length)break;
    if([0xc0,0xc1,0xc2,0xc3,0xc5,0xc6,0xc7,0xc9,0xca,0xcb,0xcd,0xce,0xcf].includes(marker)){
      if(length<8)break;
      return [view.getUint16(i+5),view.getUint16(i+3)];
    }
    i+=length;
  }
  throw Error('REPORT_UNREADABLE');
}
function readURL(blob:Blob):Promise<string>{
  return new Promise((resolve,reject)=>{
    const reader=new FileReader();
    reader.onload=()=>resolve(String(reader.result));reader.onerror=()=>reject(Error('REPORT_UNREADABLE'));
    reader.readAsDataURL(blob);
  });
}
async function decode(url:string){
  const picture=new Image();
  picture.src=url;
  try{await picture.decode()}catch{throw Error('REPORT_UNREADABLE')}
  const {naturalWidth:w,naturalHeight:h}=picture;
  if(!w||!h||w*h>48_000_000)throw Error('REPORT_IMAGE_LIMIT');
  const scale=Math.min(1,MAX_EDGE/Math.max(w,h));
  const canvas=dom('canvas');
  canvas.width=Math.max(1,Math.round(w*scale));canvas.height=Math.max(1,Math.round(h*scale));
  const ctx=canvas.getContext('2d',{willReadFrequently:true});
  if(!ctx)throw Error('REPORT_READER_FAILED');
  ctx.fillStyle='white';ctx.fillRect(0,0,canvas.width,canvas.height);ctx.drawImage(picture,0,0,canvas.width,canvas.height);
  const rgba=ctx.getImageData(0,0,canvas.width,canvas.height).data;
  const packed=new Uint8Array(20+canvas.width*canvas.height),header=new DataView(packed.buffer);
  header.setUint16(16,canvas.width);header.setUint16(18,canvas.height);
  for(let i=0,j=20;i<rgba.length;i+=4,j++)packed[j]=(77*rgba[i]+150*rgba[i+1]+29*rgba[i+2]+128)>>>8;
  return {canvas,packed};
}

export function experimentalReport(parent:HTMLElement,back:()=>void):ReportEditor{
  let sequence=0,alive=true,working=false,page=1,pages=1;
  let job:number[]|undefined;
  let selected:Source|undefined,original:HTMLCanvasElement|undefined,reading:Reading|undefined;
  let selectedLine=-1,problem='',renderedLocale='',checked=new Set<number>();
  const root=dom('section');
  function cancel(){
    sequence++;
    if(job)void api.invoke('report_ocr_cancel',{job}).catch(()=>{});
    job=undefined;working=false;
  }
  function discard(){
    cancel();selected=undefined;original=undefined;reading=undefined;checked.clear();selectedLine=-1;page=pages=1;problem='';
  }
  async function recognize(source:Source,n:number){
    cancel();const ticket=sequence;const current=()=>alive&&ticket===sequence;
    working=true;original=undefined;reading=undefined;checked.clear();selectedLine=-1;page=n;problem='';paint();
    try{
      let url:string;
      if(source.native){
        const packet=new Uint8Array(source.bytes.length+1);packet[0]=n;packet.set(source.bytes,1);
        const raster=await api.invoke<{pages:number;jpeg:string}>('report_ocr_page',packet);
        if(!current())return;
        if(!Number.isInteger(raster.pages)||raster.pages<n||raster.pages>32||!raster.jpeg)throw Error('OCR_SCHEMA');
        pages=raster.pages;url='data:image/jpeg;base64,'+raster.jpeg;
      }else{
        url=await readURL(new Blob([new Uint8Array(source.bytes)],{type:source.bytes[0]===0x89?'image/png':'image/jpeg'}));
      }
      if(!current())return;
      const {canvas,packed}=await decode(url);
      if(!current())return;
      original=canvas;paint();
      job=Array.from(crypto.getRandomValues(new Uint8Array(16)));
      packed.set(job,0);
      const result=await api.invoke<Reading>('report_ocr_pixels',packed);
      if(current())reading=result;
    }catch(error){if(current()){problem=describeError(error)}}
    finally{if(current()){job=undefined;working=false;paint()}}
  }
  async function choose(file:File){
    discard();const ticket=sequence;working=true;paint();
    try{
      if(!file.size||file.size>MAX_FILE)throw Error('FILE_SIZE_LIMIT');
      const bytes=new Uint8Array(await file.arrayBuffer());
      if(!alive||ticket!==sequence)return;
      const size=dimensions(bytes);
      if(size&&(!size[0]||!size[1]||size[0]*size[1]>48_000_000))throw Error('REPORT_IMAGE_LIMIT');
      const pdf=bytes.length>=5&&String.fromCharCode(...bytes.subarray(0,5))==='%PDF-';
      const heic=bytes.length>=16&&String.fromCharCode(...bytes.subarray(4,8))==='ftyp';
      if(!size&&!pdf&&!heic)throw Error('REPORT_FORMAT_UNSUPPORTED');
      selected={file,bytes,native:!size};await recognize(selected,1);
    }catch(error){if(alive&&ticket===sequence){working=false;problem=describeError(error);paint()}}
  }
  function paint(){
    if(!alive)return;
    root.replaceChildren(pageHeader(t('实验报告识别','Experimental report OCR'),()=>{discard();back()}));
    const panel=card();
    panel.append(dom('p',t('在本机识别并对照原页逐行核对。结果可能有误，仅在此窗口预览，离开后丢弃。',
      'Recognize text on this device and check each line against the source. Results may be inaccurate. Closing this preview discards them.')));
    const picker=dom('input');picker.type='file';picker.accept='.png,.jpg,.jpeg,.pdf,.heic,.heif';
    picker.onchange=()=>{const file=picker.files?.[0];if(file)void choose(file)};
    panel.append(label(t('选择报告 · PNG、JPEG，Mac 另支持 PDF 和 HEIC','Choose a report · PNG or JPEG, plus PDF and HEIC on Mac'),picker));
    if(selected)panel.append(dom('p',selected.file.name+' · '+page+' / '+pages));
    if(working)panel.append(dom('p',t('正在识别此页…','Recognizing this page…')));
    if(problem){
      const error=dom('p',problem);error.setAttribute('role','alert');
      panel.append(dom('p',t('此页未生成识别结果。','No recognition result was generated for this page.')),error);
    }
    const nav=group();
    if(selected&&!working){
      const source=selected;
      if(page>1)nav.append(button(t('上一页','Previous page'),()=>recognize(source,page-1)));
      if(page<pages)nav.append(button(t('下一页','Next page'),()=>recognize(source,page+1)));
      if(problem)nav.append(button(t('重试此页','Retry this page'),()=>recognize(source,page)));
    }
    if(selected||working)nav.append(button(working?t('取消识别','Cancel recognition'):t('清除预览','Clear preview'),()=>{discard();paint()}));
    if(nav.childElementCount)panel.append(nav);
    root.append(panel);
    const comparison=dom('div',undefined,'ocr-comparison');
    if(original||reading)root.append(comparison);
    if(original){
      const paper=card(t('所选原页','Selected source page')), display=dom('canvas');
      display.width=original.width;display.height=original.height;display.className='ocr-source';display.setAttribute('role','img');
      display.setAttribute('aria-label',t('当前页及所选文字位置','Source page and selected text location'));
      const ctx=display.getContext('2d')!;ctx.drawImage(original,0,0);
      const active=reading?.lines[selectedLine];
      if(active){
        const [l,y,r,b]=active.bounds;const sx=display.width/10000,sy=display.height/10000;
        ctx.strokeStyle='#b33812';ctx.lineWidth=Math.max(2,display.width/480);
        ctx.strokeRect(l*sx,y*sy,(r-l)*sx,(b-y)*sy);
      }
      paper.append(display);comparison.append(paper);
    }
    if(reading){
      const result=card(t('识别文字','Recognized text'));result.dataset.ocrResult='';
      result.append(dom('small',reading.engine));
      if(!reading.lines.length)result.append(dom('p',t('本页未识别到文字，可尝试更清晰的图片。','No text was recognized. Try a clearer image.')));
      for(const [i,line] of reading.lines.entries()){
        const mark=dom('input');mark.type='checkbox';mark.checked=checked.has(i);
        mark.onchange=()=>{if(mark.checked)checked.add(i);else checked.delete(i)};
        const locate=button(line.text,()=>{selectedLine=i;paint();root.querySelector('canvas')?.scrollIntoView({block:'nearest'})});
        result.append(group(locate,label(t('已对照原图','Checked against source'),mark)));
      }
      comparison.append(result);
    }
  }
  return {render(){
    const locale=t('中文','English');
    if(!parent.contains(root)){parent.replaceChildren(root);paint()}
    else if(renderedLocale!==locale)paint();
    renderedLocale=locale;
  },dispose(){alive=false;discard();root.replaceChildren()}};
}
