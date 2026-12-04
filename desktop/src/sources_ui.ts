import {supplement} from './source_dictionary_view.js';
import {eightSleep} from './eight_sleep.js';
import {historyStart,recentRanges} from './history_start.js';
import {connectLabel,connectionInfo,leaveConnectionInfo} from './connection_info.js';
import {regionPanel,garminUnit,site,leaveRegionEditor,type RegionChoice} from './device_regions.js';
import {inventoryPanel,updateGarminPermission} from './device_inventory.js';
import {personalSteps} from './garmin_personal.js';
import {readinessMessage} from './source_readiness.js';
import {whoopConfiguration} from './whoop_config.js';
import {developerMode} from './interface_mode.js';
import {authorisationReceipt,saveReceipt} from './receipt_labels.js';
import {addingDevice,finishAdding,brandLabel,devicePage,keepDeviceRoute,renderPicker,setDevicePage,selectedBand,type Brand,type DevicePage} from './device_picker.js';
import {invalidateDeviceRead,setupPanel} from './device_setup.js';
import {action,button,card,dom,last,notify,pageHeader,snap,stamp,t,waitForRead} from './catalog_common.js';
import {latestSave} from './device_saves.js';
import {deviceSections,syncControls} from './device_sections.js';
import {sourceStatus,phaseText,standingFor,startAfterConnection,type Device} from './source_status.js';
import {appendSyncFeedback} from './sync_feedback.js';

type DeviceView=(brand:Brand,unit:string)=>Promise<void>;
type AssetView=(id:string)=>Promise<void>;

export function sources(parent:HTMLElement,files:()=>void,manual:()=>void,searchDevice:DeviceView,openAsset?:AssetView,report?:()=>void,rendered?:()=>void,afterSetup?:(form:HTMLElement)=>void){
  const header=pageHeader(t('数源','Sources'));
  const show=()=>{if(header.isConnected)sources(parent,files,manual,searchDevice,openAsset,report,rendered)};
  const go=async(page:DevicePage)=>{
    notify('');invalidateDeviceRead();leaveRegionEditor();leaveConnectionInfo();setDevicePage(page);sources(parent,files,manual,searchDevice,openAsset,report,rendered);
  };
  keepDeviceRoute();
  const page=devicePage();rendered?.();
  if(page==='brands'){renderPicker(parent,go,true);return;}
  if(page!=='overview'){
    const row=card(brandLabel(page));
    header.replaceChildren(...Array.from(pageHeader(t('设备','Devices'),()=>go('brands')).childNodes));
    let chosen:RegionChoice|null=null;
    const latest=()=>searchDevice(page,page==='SOMA'?selectedBand():page==='GARMIN'?garminUnit(chosen):'');
    const inventory=inventoryPanel(page,latest);
    const latestButton=inventory.querySelector<HTMLButtonElement>('button[data-return-key]')!;
    if(page==='GARMIN')latestButton.disabled=true;
    if(page==='SOMA'){parent.replaceChildren(header,row,inventory);setupPanel(row,page,show,openAsset);return;}
    const {status,setup}=deviceSections();
    header.replaceChildren(...Array.from(pageHeader(brandLabel(page),()=>go('brands')).childNodes));
    parent.replaceChildren(header,inventory,status,setup);
    const connected=(page==='OURA'||page==='WHOOP')&&sourceStatus(last.state,page).connected;
    const reveal=()=>{finishAdding(page);inventory.hidden=false;status.hidden=false;};
    if(connected)reveal();
    else if(addingDevice(page)){inventory.hidden=true;status.hidden=true;}
    const readSaves=openAsset?latestSave(inventory,page,openAsset,connected,(saved)=>{if(saved)reveal();}):()=>{};
    const refreshSaves=(active?:boolean)=>{
      if(active)reveal();
      if(page==='GARMIN' && typeof active==='boolean')updateGarminPermission(inventory,active);
      return readSaves(active);
    };
    latestButton.disabled=true;
    if(page==='EIGHT_SLEEP'){eightSleep(status,setup,refreshSaves);return;}
    if(page!=='GARMIN'){
      cloudAccount(status,page,show,openAsset,setup);
      const help=dom('details');help.append(dom('summary',t('官方帮助','Official help')),
        button(t('打开会员帮助','Open member help'),()=>site(page==='OURA'?'oura_help':'whoop_help',document.documentElement.dataset.uiLanguage==='zh'?'CN':'US')));
      setup.append(help);return;
    }
    const active=last.state.garmin_connected===true||['ACTIVE','PAUSED','INTERRUPTED'].includes(last.state.device_connections?.['garmin-demo']??'');
    const controls=dom('div'),entry=dom('div');status.append(controls);setup.append(entry);
    const statusLines=()=>controls.replaceChildren(dom('p',t('连接状态 · ','Connection · ')+(active?t('已连接','Connected'):t('未连接','Not connected'))),
      dom('p',t('自动同步 · ','Automatic sync · ')+(active?t('待核对','Checking'):t('未开启','Off'))));
    statusLines();
    regionPanel(entry,page,active,(choice,editing)=>{
      chosen=choice;
      if(editing){afterSetup=undefined;return;}
      controls.replaceChildren();entry.querySelector('[data-access-form]')?.remove();
      const form=dom('section');form.dataset.accessForm='true';form.dataset.service=choice?.service??'';entry.append(form);
      if(choice?.service==='CN'){
        personalSteps(controls,form,refreshSaves);
        const partner=dom('details');partner.append(dom('summary',t('合作项目接入','Partner project access')));form.append(partner);
        partner.append(button(t('查看合作项目入口','View partner access'),()=>site('partner_cn')));
        setupPanel(partner,page,show,openAsset,garminUnit(choice));
      }else{
        statusLines();
        if(choice)form.append(button(t('查看合作项目入口','View partner access'),()=>site('partner_global')));
        setupPanel(form,page,show,openAsset,garminUnit(choice));
      }
      afterSetup?.(form);
      afterSetup=undefined;
    });
    return;
  }
  const grid=dom('div',undefined,'sources-grid');
  parent.replaceChildren(header,grid);
  const file=card(t('文件','Files'));
  file.append(dom('p',t('导入表格，或在本机识别报告并对照原页核对。','Import a spreadsheet or recognize report text and check it against the source.')));
  const hand=card(t('手工','Manual entry'));
  hand.append(dom('p',t('记录一次观测，可包含多个数值、单位或文字。','Record measurements, units or a note in one entry.')));
  if (last.bundled_csv === true) {
    file.append(button(t("加载内置步数样例", "Load sample steps"), files));
  }
  if(report && last.file_imports!==true)file.append(button(t('识别报告（实验）','Report OCR (experimental)'),report,'primary'));
  if(last.file_imports===true){
    if(report){
      const menu=dom('div');menu.hidden=true;
      const choose=button(t('导入','Import'),()=>{menu.hidden=!menu.hidden;choose.setAttribute('aria-expanded',String(!menu.hidden));},'primary');
      choose.setAttribute('aria-expanded','false');menu.append(button(t('表格','Spreadsheet'),files),button(t('识别报告（实验）','Report OCR (experimental)'),report));file.append(choose,menu);
    }else file.append(button(t('导入','Import'),files,'primary'));

  }else{
    if(!report)file.append(dom('p',t('此版本尚未开放文件导入。','File import is unavailable in this build.')));

  }
  const devices=card(t('设备','Devices'));
  hand.append(button(t('新建填报','New entry'),manual,'primary'));
  devices.append(dom('p',t('连接可穿戴设备和检测设备，按你的授权将生理数据同步到本机。','Connect wearables and testing devices to sync authorised data to this Mac.')),button(t('接入','Connect'),()=>go('brands'),'primary'));
  grid.append(file,devices,hand);
}
function cloudAccount(row:HTMLElement,page:Device,show:()=>void,openAsset:AssetView|undefined,setup:HTMLElement){
    const account=sourceStatus(last.state,page);
    const ongoing=standingFor(last.state,page)?.sync;
    const cycleAccess=!!last.state.whoop_standing || !!last.state.allowed_actions?.includes('WHOOP_SETUP_PREPARE');
    const expired = page === 'WHOOP' && last.state.providers?.WHOOP?.state === 'WHOOP_SUPPLEMENT_EXPIRED';
    row.append(connectionInfo(page,expired?'stopped':account.authorisationUnresolved?'unconfirmed':ongoing?.enabled?'active':ongoing?.control_request?'stopped':'disconnected',
      page==='WHOOP'?(cycleAccess?t('当前接入生理周期步数与逐段睡眠。','This connection covers cycle steps and sleep episodes.'):t('可读取的指标以这笔 WHOOP 授权为准。','Available readings follow the permissions for this WHOOP connection.')):t('当前接入每日步数与逐段睡眠。','This connection covers daily steps and sleep episodes.'),
      page==='WHOOP'?'WHOOP API':'Oura API'));
    if (expired) {
      row.append(dom('p',t('连接状态 · 读取许可已过期','Connection · Read permission expired')),
        dom('p',t('自动同步 · 已停止','Automatic sync · Stopped')));
      setup.append(dom('p',readinessMessage('WHOOP','WHOOP_SUPPLEMENT_EXPIRED')));
      whoopConfiguration(setup,show);
      return;
    }
    if (page === 'WHOOP' && last.state.allowed_actions?.includes('WHOOP_SETUP_PREPARE')) {
      const status = sourceStatus(last.state, 'WHOOP');
      if (!status.connected && !status.authorisationUnresolved) {
        setup.append(dom('p',t('前往 WHOOP 完成授权。','Continue to WHOOP to authorise access.')));row.append(dom('p',t('连接状态 · 未连接','Connection · Not connected')),dom('p',t('自动同步 · 未开启','Automatic sync · Off')));whoopConfiguration(setup, show);
        return;
      }
    }
    const drawAccount=()=>{
      consumerAccount(row,page,show,openAsset,setup);
      if(developerMode() && page==='OURA'){
        const details=dom('details');details.append(dom('summary',t('高级操作与诊断','Advanced controls and diagnostics')));
        const advanced=dom('div');details.append(advanced);row.append(details);
        details.ontoggle=()=>{if(details.open&&!advanced.childNodes.length)renderAccount(advanced,page,show,openAsset);};
      }
    };
    const status=sourceStatus(last.state,page);
    if(page==='OURA' && !status.connected && !status.authorisationUnresolved && last.state.allowed_actions?.includes('OURA_SETUP_CHECK')){
      const msg=dom('p',t('正在核对 Oura 连接设置…','Checking Oura settings…'));setup.append(msg);
      void (async()=>{
        if(!await waitForRead(()=>row.isConnected))return;
        let code='UNAVAILABLE';
        try{code=(await action('OURA_SETUP_CHECK')).oura_setup_check??code;}catch(e){code=e instanceof Error?e.message:code;}
        if(!row.isConnected)return;
        if(code==='READY'){msg.remove();drawAccount();}
        else{msg.textContent=readinessMessage('Oura',code);setup.append(button(t('重新检查','Check again'),show));}
      })();
    }else drawAccount();

}
function consumerAccount(row:HTMLElement,id:Device,show:()=>void,openAsset:AssetView|undefined,setup:HTMLElement){
  const state=last.state, status=sourceStatus(state,id), provider=state.providers?.[id];
  const name=id==='OURA'?'Oura':'WHOOP', actions=state.allowed_actions??[];
  const instruction=standingFor(state,id),sync=instruction?.sync,prefix=instruction?.prefix??'';
  const run=async(op:string)=>{
    notify('');
    try{await action(op)}catch(e){if(devicePage()===id)throw e}
    if(devicePage()===id)show();
  };
  const line=(label:string,value:string)=>row.append(dom('p',label+' · '+value));
  line(t('连接状态','Connection'),status.connected?t('已连接','Connected'):status.authorisationUnresolved?t('待核对','Unconfirmed'):status.phase==='authorizing'?t('等待授权','Awaiting authorisation'):t('未连接','Not connected'));
  line(t('自动同步','Automatic sync'),sync?.resume_pending?t('正在恢复','Resuming'):sync?.enabled?t('已开启','On'):sync?.control_request?t('已停止','Stopped'):t('未开启','Off'));
  if(status.connected&&provider?.outcome_at&&provider.receipt_state==='PUBLISHED'){
    const panel=dom('details');panel.append(dom('summary',t('连接详情','Connection details')),dom('p',t('本机授权确认时间','Authorisation confirmed on this Mac')+' · '+stamp(provider.outcome_at)));
    const hint=dom('span',t('PTDS 在这台 Mac 上登记授权回执的时间。','When PTDS recorded the authorisation receipt on this Mac.'));hint.hidden=true;
    const help=button('?',()=>{hint.hidden=false;});help.setAttribute('aria-label',hint.textContent!);
    help.onpointerenter=help.onfocus=()=>{hint.hidden=false;};help.onblur=()=>{hint.hidden=true;};
    help.onpointerleave=()=>{if(document.activeElement!==help)hint.hidden=true;};panel.append(help,hint);row.append(panel);
  }
  if(!developerMode() && status.connected)supplement(row,id,run);
  const localPermission=(label:string)=>{
    const control=button(label,async()=>{
      try { await run('HEALTH7_PERSONAL_ENABLE'); }
      catch(e){
        if(devicePage()!==id)return;
        if(!(e instanceof Error)||e.message!=='OURA_POLICY_NOT_CONFIGURED')throw e;
        control.replaceWith(dom('p',t('此版本尚未提供适用于本节点和所选范围的 Oura 读取配置。已有保存仍可查看。','This version has no Oura reading configuration for this node and range. Existing saves remain available.')));
      }
    });
    return control;
  };
  if(id==='OURA' && status.connected && actions.includes('HEALTH7_PERSONAL_ENABLE') && !sync?.enabled){
    if(actions.includes('HEALTH7_UPGRADE'))setup.append(button(t('启用本机保存','Enable local saves'),()=>run('HEALTH7_UPGRADE')));
    else if(!actions.includes('STANDING_START'))setup.append(localPermission(t('设置本机读取许可','Set local reading permission')));
  }
  appendSyncFeedback(row,status);
  if(status.authorisationUnresolved){
    row.append(dom('p',t('尚未确认这次授权是否完成。','PTDS has not yet confirmed this authorisation.')));
    const query='QUERY_'+id;
    if(actions.includes(query))row.append(button(t('检查连接状态','Check connection status'),()=>run(query)));
  }else if(!status.configured){
    setupGuide(setup,id,false);
    setup.append(
      button(t('重新检查','Check again'),async()=>{await snap();if(devicePage()===id)show()}));
  }else if(!status.connected && actions.includes(status.connectAction)){
    setupGuide(setup,id,true);
    setup.append(
      button(status.reconnect?t('重新连接','Reconnect'):connectLabel(),async()=>{
        let response:typeof state;
        try{response=await action(status.connectAction);}
        catch(error){
          if(devicePage()!==id)return;
          if(sourceStatus(last.state,id).authorisationUnresolved){notify('');show();return;}
          throw error;
        }
        if(devicePage()!==id)return;
        const start=startAfterConnection(response,id,provider?.request_id);
        if(start)await run(start);
        else show();
      },'primary'));
  }
  if(sync&&status.connected){
    const active=Boolean(sync.enabled||sync.resume_pending);
    const control=(name:string)=>actions.includes(prefix+name)?()=>run(prefix+name):null;
    syncControls(row,active,Boolean(sync.resume_pending||status.phase==='syncing'),
      sync.enabled?async()=>{await action('DEVICE_SYNC_NOW',{brand:id});}:null,
      control('STANDING_STOP'),control('STANDING_START'));
  }
  const access=sync?.history;
  if(status.connected && sync?.enabled && access){
    const selectRange=async(params:{days:number}|{year:number})=>{
      if(('days' in params && access.from==='LAST_'+params.days)||('year' in params && access.from===params.year+'-01-01')){
        await action('DEVICE_SYNC_NOW',{brand:id});return;
      }
      await action('DEVICE_HISTORY_START',{brand:id,...params});if(devicePage()===id)show();
    };
    setup.append(recentRanges(access.available?[7,14,30]:[7,14],days=>selectRange({days})));
    if(access.target)setup.append(dom('p',t('目标时段','Selected range')+' · '+access.target+' – '+access.latest));
    if(access.covered_from)setup.append(dom('p',t('已核对至','Checked back to')+' · '+access.covered_from));
    if(access.next)setup.append(dom('p',t('本次读取区间','Sync window')+' · '+access.next.start_day+' – '+access.next.end_day));
    if(access.available){setup.append(historyStart(name,'',year=>selectRange({year}),()=>{}));}
    else{
      setup.append(dom('p',t('本机许可可读取 ','This Mac has permission to read ')+access.permitted_from+' – '+access.latest));
      if(id==='OURA'&&actions.includes('HEALTH7_INSTALL')){
        const info=dom('details');info.append(dom('summary',t('扩大历史读取范围','Extend history access')),
          dom('p',t('可读取的日期由当前授权和本机许可共同决定。','Available dates depend on your account authorisation and local permission.')),
          localPermission(t('核对本机历史许可','Review local history access')));
        if(developerMode())info.append(button(t('选择已有的兼容许可','Select an existing legacy permission'),()=>run('HEALTH7_INSTALL')));
        setup.append(info);
      }
    }
  }
  const disconnect=provider?'DISCONNECT_'+id:'DISCONNECT';
  if(status.connected&&actions.includes(disconnect))row.append(button(t('断开连接','Disconnect'),()=>run(disconnect)));
}

function setupGuide(row:HTMLElement,id:Device,ready:boolean){
  const name=brandLabel(id);
  if(id==='OURA')row.append(dom('p',t('第一次使用戒指？请打开手机上的 Oura App，按提示配对戒指并同步。已经看到数据可以直接连接。','New ring? Open the Oura app on your phone to pair and sync it. If your data is already there, you can connect here.')));
  if(ready){
    const demo=last.state.synthetic || last.environment==='SYNTHETIC_TEST' || last.environment==='ENGINEERING';
    row.append(dom('p',demo
      ?t('本次为隔离演练。先打开同目录的「模拟来源」，再点「连接」。授权完成后返回这张卡。','Open the source simulator next to PTDS, then select Connect. The simulated authorisation returns you to this card.')
      :t('点「连接并同步」，用你的 '+name+' 账号在官方页面同意读取数据，然后返回此卡。','Select Connect and sync, authorise access in your '+name+' account, then return to this card.')));
  }else{
    row.append(dom('p',t('PTDS 尚未为当前密态数据空间提供可用的 '+name+' 连接配置。配置就绪后，请回到此卡点「重新检查」。','PTDS has not supplied usable '+name+' connection settings for this space yet. Once they are available, check again here.')));
  }
}
function renderAccount(row:HTMLElement, id:Device,show:()=>void,openAsset?:AssetView){
  const state=last.state, actions=state.allowed_actions??[];
  const has=(action:string)=>actions.includes(action);
  const run=async(name:string,q?:Record<string,unknown>)=>{
    notify('');
    try{await action(name,q)}catch(error){if(devicePage()===id)throw error}
    if(devicePage()===id)show();
  };
  const name=id==='OURA'?'Oura':'WHOOP';
    const isWhoop=id==='WHOOP', provider=state.providers?.[id];
    const info=isWhoop?state.whoop_sleep:undefined;
    const status=sourceStatus(state,id);
    const {connected,configured,reconnect,connectAction:connectionAction,receipt:saved}=status;
    const phase=dom('p',t(...phaseText[status.phase]));phase.dataset.sourcePhase=id;
    phase.setAttribute('aria-live','polite');row.append(phase);
    if(provider?.state==='CANCELLED')row.append(dom('p',t('授权已取消，可以在这里重新连接。','Authorisation was cancelled. You can connect again here.')));
    if(!configured){
      if(!isWhoop)setupGuide(row,id,false);
      if(isWhoop && developerMode() && has('WHOOP_LOCAL_BIND')){
        const local=state.whoop_local;
        row.append(dom('h4',t('连接配置','Connection settings')));
        const compatibility=dom('details');compatibility.append(dom('summary',t('查看兼容性诊断','View compatibility details')),dom('p',local?.supplement_installed?t('已核对本机设置。','Local settings have been verified.'):t('当前密态数据空间尚未安装已签设置。','This encrypted data space has no verified connection settings.')));row.append(compatibility);
        row.append(dom('p',local?.supplement_installed
          ?t('本机补充件已核实。WHOOP 授权尚未开启。','Local settings verified. WHOOP authorisation has not started.')
          :t('此空间兼容既有的本机试点配置。管理员可在此准备绑定文件、安装或核对已签补充件。','This space supports existing local pilot settings. An administrator can prepare the binding file and install or check the signed settings here.')),
          button(t('准备本机绑定文件','Prepare local binding file'),()=>run('WHOOP_LOCAL_BIND')),
          button(t('安装 WHOOP 本机补充件','Install local WHOOP settings'),()=>run('WHOOP_LOCAL_INSTALL')),
          button(t('核对已安装的补充件','Check installed settings'),()=>run('WHOOP_LOCAL_STATUS')));
        if(local?.supplement_installed && has('WHOOP_LOCAL_UPGRADE'))
          row.append(button(t('升级当前空间以连接 WHOOP','Upgrade this space to connect WHOOP'),()=>run('WHOOP_LOCAL_UPGRADE')));
        if(local?.binding_file)row.append(dom('small',local.binding_file));
      } else {
        if(isWhoop)setupGuide(row,id,false);
        row.append(button(t('重新检查','Check again'),async()=>{await snap();show()}));
      }
    }
    if(provider?.request_id&&provider.receipt_state){
      row.append(dom('p',t('授权记录','Authorisation record')+' · '+name+' · '+provider.request_id+' · '+authorisationReceipt(provider.receipt_state)+
        (provider.outcome_at?' · '+stamp(provider.outcome_at):'')));
    }
    const diagnostics=dom('details');
    diagnostics.append(dom('summary',t('同步诊断','Sync diagnostics')),dom('p',t('最近一次尝试','Last attempt')+' · '+(status.attemptAt?stamp(status.attemptAt):t('尚无尝试','No attempts yet'))));
    if(status.outcome)diagnostics.append(dom('code',status.outcome));
    row.append(diagnostics);
    const query='QUERY_'+id;
    if(has(query))row.append(button(t('查询授权结果','Look up authorisation'),()=>run(query)));
    appendSyncFeedback(row,status);
    if(isWhoop&&status.at)row.append(dom('p',t('最后成功保存','Last successful save')+' · '+stamp(status.at)));
    if(!connected && configured && has(connectionAction)){
      setupGuide(row,id,true);
      row.append(button(reconnect?t('重新连接','Reconnect'):t('连接','Connect'),()=>run(connectionAction)));
    }
    row.append(dom('small',isWhoop&&(state.whoop_standing||state.standing?.provider==='WHOOP')?t('步数按 WHOOP 生理周期，当前周期仍在累计。睡眠按主睡眠和小睡分别记录。','Steps follow the WHOOP physiological cycle. The current cycle is still accumulating. Main sleep and naps are separate records.'):isWhoop?t('主睡眠与小睡分段保存。当前接入仅含睡眠。','Main sleep and naps are saved as separate episodes. This connection covers sleep only.'):
      t('步数按厂商自然日，睡眠按片段。','Steps use the provider’s calendar day. Sleep is recorded per episode.')));
    if(connected&&!saved&&!(isWhoop&&state.read_errors?.whoop_sleep))row.append(dom('p',t('此连接还没有本地保存回执。','This connection has no local save receipt yet.')));
    if(isWhoop){
      if(state.read_errors?.whoop_sleep)row.append(dom('p',t('暂时无法核实上次睡眠保存，可以回查。','The last sleep save could not be verified. Check the saved receipts.')));
      if(connected&&!info?.paused&&status.phase!=='syncing'&&has('WHOOP_SLEEP_CHECK'))row.append(button(t('选择日期并检查 WHOOP 睡眠','Choose a date and check WHOOP sleep'),()=>run('WHOOP_SLEEP_CHECK')));
      if(connected&&!info?.paused&&status.phase!=='syncing'&&has('WHOOP_SLEEP_SAVE'))row.append(button(t('核对并保存 WHOOP 睡眠','Review and save WHOOP sleep'),()=>run('WHOOP_SLEEP_SAVE')));
      const control=info?.paused?'WHOOP_SLEEP_RESUME':'WHOOP_SLEEP_PAUSE';
      if(connected&&has(control))row.append(button(info?.paused?t('恢复 WHOOP 同步','Resume WHOOP sync'):t('暂停 WHOOP 同步','Pause WHOOP sync'),()=>run(control)));
      if(has('WHOOP_SAVES'))row.append(button(t('回查 WHOOP 历史保存','Look up WHOOP saves'),()=>run('WHOOP_SAVES')));
      if(info?.receipts.length)row.append(dom('small',t('本空间的 WHOOP 历史保存','WHOOP save history in this space')));
      for(const r of info?.receipts??[]){
        const status=saveReceipt(r.state);
        row.append(dom('p',r.source+' · '+status+' · '+r.request+' · '+stamp(r.committed_at)));
        if(has('WHOOP_RECEIPT')&&openAsset)row.append(button(t('查看本笔保存的记录','View records from this save')+' ('+r.count+')',async()=>{
          const checked=await action('WHOOP_RECEIPT',{request:r.request});
          const same=checked.whoop_selected?.receipts.find(receipt=>receipt.request===r.request&&receipt.state==='COMMITTED');
          if(!same)throw Error('HOST_DELIVERY_UNKNOWN');
          await openAsset(same.request);
        }));
      }
    }
    const instruction=standingFor(state,id),sync=instruction?.sync;
    if(sync){
      row.append(dom('p',sync.resume_pending?t('等待 WHOOP 续期，完成后恢复同步。','Waiting for WHOOP to renew the connection before syncing resumes.'):sync.enabled?t('持续同步已开启','Continuous sync is on'):t('持续同步已停止','Continuous sync is stopped')));
      if(sync.save_request&&openAsset){
        const request=sync.save_request;
        row.append(dom('p',t('最后成功保存','Last successful save')+' · '+stamp(sync.committed_at)+' · '+request),
          button(t('查看本笔保存的记录','View records from this save'),()=>openAsset(request)));
      }
      if(!isWhoop&&has('STANDING_HISTORY')){
        row.append(button(t('历史保存','Save history'),()=>run('STANDING_HISTORY')));
        const history=state.standing_history;
        for(const request of history?.requests??[]){
          const at=history?.committed_at[request];
          row.append(dom('p','Oura API · '+saveReceipt('COMMITTED')+' · '+request+(at?' · '+stamp(at):'')));
          if(openAsset)row.append(button(t('查看这笔保存','View this save'),()=>openAsset(request)));
        }
        if(history?.more&&history.requests.length&&has('STANDING_MORE'))row.append(button(t('更早的保存','Earlier saves'),()=>run('STANDING_MORE',{request:history.requests[history.requests.length-1]})));
      }
      const prefix=instruction?.prefix??'';
      const next=prefix+(sync.enabled||sync.resume_pending?'STANDING_STOP':'STANDING_START');
      if(has(next))row.append(button(sync.resume_pending?t('取消恢复','Cancel restart'):sync.enabled?t('停止接入','Stop syncing'):t('开启持续接入','Start syncing'),()=>run(next)));
      if(isWhoop)row.append(dom('small',t('停止同步会保留历史。断开将结束这笔连接。删除已保存历史是另一项操作。','Stopping sync keeps your history. Disconnecting ends this connection. Deleting saved history is a separate action.')));
    }
    const disconnect=provider?'DISCONNECT_'+id:'DISCONNECT';
    if(connected&&has(disconnect))row.append(button(t('断开连接','Disconnect'),()=>run(disconnect)));
}
