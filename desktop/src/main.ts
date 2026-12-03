async function launch(){
  const api=(window as unknown as {__TAURI__:{core:{invoke<T>(name:string,args:Record<string,unknown>):Promise<T>}}}).__TAURI__.core;
  const language=await api.invoke<string|null>('ui_language',{language:null});
  document.documentElement.dataset.uiLanguage=language??(/^en/i.test(navigator.language)?'en':'zh');
  const {start}=await import('./catalog_ui.js');await start();
}
void launch().catch(()=>{
  const en=document.documentElement.dataset.uiLanguage==='en';
  const status=document.querySelector<HTMLElement>('#status');
  if(status)status.textContent=en?'The local space could not be opened. Reopen PTDS to try again.':'暂时无法打开本地空间。请正常退出后重新打开 PTDS。';
});
