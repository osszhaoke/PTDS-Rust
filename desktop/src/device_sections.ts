import {button,card,dom,t} from './catalog_common.js';

export function deviceSections(){
  const status=card(t('连接状态','Connection status')),setup=card(t('设备接入','Device setup'));
  setup.dataset.deviceSetup='true';status.classList.add('device-section');setup.classList.add('device-section');return {status,setup};
}
export function syncControls(host:HTMLElement,continuous:boolean,running:boolean,
  sync:(()=>Promise<void>)|null,stop:(()=>Promise<void>)|null,resume:(()=>Promise<void>)|null){
  const bar=dom('div',undefined,'actions');
  function add(zh:string,en:string,enabled:boolean,execute:(()=>Promise<void>)|null){
    const control=button(t(zh,en),async()=>{if(execute)await execute();});
    control.disabled=!enabled||!execute;bar.append(control);
  }
  add('立即同步','Sync now',continuous&&!running,sync);
  add('停止同步','Stop syncing',continuous,stop);
  add('恢复同步','Resume syncing',!continuous,resume);
  host.append(bar);
}

