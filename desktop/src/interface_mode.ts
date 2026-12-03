import {api, t} from './catalog_common.js';

export type InterfaceMode = 'consumer' | 'developer';
let current:InterfaceMode = 'consumer';
export function developerMode(){return current==='developer'}

export async function installModeSwitch(control:HTMLButtonElement, changed:()=>Promise<void>){
  current=await api.invoke<InterfaceMode|null>('ui_mode',{mode:null})??'consumer';
  const label=document.querySelector<HTMLElement>('#current-edition')!;
  function render(){
    document.documentElement.dataset.edition=current;
    const consumerLabel=t('消费者版','Consumer Mode');
    const developerLabel=t('开发者版','Developer Mode');
    label.textContent=developerMode()?developerLabel:consumerLabel;
    control.textContent=developerMode()?consumerLabel:developerLabel;
  }
  render();control.disabled=false;
  control.onclick=async()=>{
    if(control.disabled||control.dataset.switching==='true')return;
    control.dataset.switching='true';control.disabled=true;
    try{
      const next=developerMode()?'consumer':'developer';
      await api.invoke('ui_mode',{mode:next});
      current=next;render();await changed();
    }catch{document.querySelector<HTMLElement>('#status')!.textContent=t('暂时无法切换界面。请重试。','The view could not be switched. Please try again.')}
    finally{delete control.dataset.switching;control.disabled=!!document.querySelector('dialog[open]')}
  };
  return render;
}
