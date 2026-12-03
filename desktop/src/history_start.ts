import {dom,t} from './catalog_common.js';

export function historyStart(brand:string,year:string,save:(year:number)=>Promise<void>,remember:(value:string)=>void){
  const form=dom('form',undefined,'history-start');
  const label=dom('label',t('从哪一年开始使用 '+brand+'？','In which year did you start using '+brand+'?'));
  const input=dom('input');input.type='number';input.min='1900';input.max=String(new Date().getFullYear());input.required=true;input.value=year;
  input.oninput=()=>remember(input.value);label.append(input);
  const go=dom('button',t('补齐历史','Sync earlier history'));go.type='submit';
  const error=dom('span');error.setAttribute('role','status');
  form.onsubmit=async e=>{
    e.preventDefault();if(go.disabled||!form.reportValidity())return;
    go.disabled=true;
    try{await save(input.valueAsNumber);}
    catch{error.textContent=t('历史同步尚未开始，请核对连接后重试。','History sync has not started. Check your connection and try again.');}
    finally{go.disabled=false;}
  };
  form.append(label,go,error);return form;
}

export function recentRanges(days:readonly number[],sync:(span:number)=>Promise<void>){
  const label=dom('label',t('同步范围','Sync range'));
  const select=dom('select');select.setAttribute('aria-label',label.textContent!);
  for(const n of days){const option=dom('option',t('最近 '+n+' 天','Last '+n+' days'));option.value=String(n);select.append(option);}
  label.append(select);
  const form=dom('form',undefined,'history-start');const go=dom('button',t('同步所选时段','Sync selected range'));go.type='submit';
  const error=dom('span');error.setAttribute('role','status');
  form.onsubmit=async e=>{e.preventDefault();if(go.disabled)return;go.disabled=true;error.textContent='';
    try{await sync(Number(select.value));}catch{error.textContent=t('同步尚未开始，请检查连接和读取许可。','Sync has not started. Check the connection and read permission.');}
    finally{go.disabled=false;}
  };form.append(label,go,error);return form;
}
