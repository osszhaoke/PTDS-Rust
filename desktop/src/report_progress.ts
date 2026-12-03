import {action,button,dom,t,type State} from './catalog_common.js';
import type {Draft} from './report_view.js';

export interface ReportProgress {id:string;stage:'READING'|'PAGE'|'ORGANIZING';page:number;total:number}
const delay=(ms:number)=>new Promise<void>(resolve=>window.setTimeout(resolve,ms));

export function readReport(id:string){
  const modal=dom('dialog',undefined,'report-progress');
  modal.setAttribute('aria-labelledby','report-progress-title');
  const title=dom('h3',t('导入进度','Import progress'));title.id='report-progress-title';
  const status=dom('p',t('正在读取文件','Reading file'));status.setAttribute('role','status');
  const meter=dom('progress');meter.setAttribute('aria-labelledby',title.id);
  let cancelled=false;
  const cancel=()=>{
    cancelled=true;stop.disabled=true;status.textContent=t('正在取消','Cancelling');
  };
  const stop=button(t('取消读取','Cancel reading'),cancel);
  modal.addEventListener('cancel',e=>{e.preventDefault();cancel()});
  modal.append(title,status,meter,stop);document.body.append(modal);modal.showModal();stop.focus();
  async function send(name:string):Promise<State>{
    const until=Date.now()+15000;
    for(;;){
      try{return await action(name,{id})}
      catch(error){
        if(!String(error).includes('HOST_BUSY')||Date.now()>=until)throw error;
        await delay(100);
      }
    }
  }
  function update(p:ReportProgress){
    if(p.stage==='READING')return;
    meter.max=p.total;
    meter.value=p.stage==='ORGANIZING'?p.total:Math.max(0,p.page-1);
    const stage=p.stage==='ORGANIZING'?t('正在整理结果','Organizing results'):t('正在识别','Reading page');
    const text=p.stage==='ORGANIZING'?stage:stage+' · '+p.page+' / '+p.total;
    if(status.textContent!==text)status.textContent=text;
  }
  async function run():Promise<Draft|undefined>{
    try{
      let state=await send('REPORT_READ');
      let lastReply=Date.now();
      for(;;){
        if(cancelled){await send('REPORT_CANCEL');return}
        if(state.report_draft?.id===id)return state.report_draft;
        if(state.report_progress?.id===id){update(state.report_progress);lastReply=Date.now();}
        // A background save may publish a new view between the query and its display.
        // The host still owns this draft; query the same selection again.
        else if(Date.now()-lastReply>15000)throw Error('REPORT_READER_FAILED');
        await delay(160);
        if(!cancelled)state=await send('REPORT_PROGRESS');
      }
    }catch(error){
      // Discard the selected draft if its reply was lost before review.
      await send('REPORT_CANCEL').catch(()=>{});
      throw error;
    }finally{modal.close();modal.remove()}
  }
  return {done:run(),cancel};
}
