import {showDayReceipts} from './day_receipts.js';
import {comparisonControl} from './personal_comparison.js';
import {installJointAcceptance,saveLookup} from './joint_acceptance.js';
import {medicalResults} from './medical_results.js';
import {installTheme} from './theme.js';
import {selectedDetail} from './catalog_common.js';
import {localToday} from './manual_time.js';
import {sleepValue,cyclePeriod} from './measurement_display.js';
import {sourceStatus,phaseText,type Device} from './source_status.js';
import {retainedMetric} from './retained_field.js';
import {action,api,button,card,dom,english,episodeLabel,field,free,group,kind,label,last,metric,notify,pageHeader,shortReceipt,showError,snap,stamp,subscribe,t,unit,waitForRead,type Asset,type Form,type FileLocator,type Gate,type View} from './catalog_common.js';
import {analysisCards,type ObservationLink,type ManualLink,type DeviceRange} from './analysis_cards.js';
import {clearOriginal,filesPage,originalView} from './catalog_files.js';
import {manualForm} from './manual_form.js';
import {brandLabel,devicePage,renderPicker,setDevicePage,type DevicePage} from './device_picker.js';
import {navigationBusy} from './catalog_common.js';
import {markMetric} from './observation_domain.js';
import {resetDeviceView} from './device_setup.js';
import {inventoryPanel} from './device_inventory.js';
import {deviceReadings,type ReadingScope} from './device_readings.js';
import {leaveRegionEditor} from './device_regions.js';
import {createReportEditor,showSavedReport,comparisonCards,type ReportEditor} from './report_view.js';
import {sources} from './sources_ui.js';
import {leaveConnectionInfo} from './connection_info.js';
import {developerMode,installModeSwitch} from './interface_mode.js';
import {changeLanguage} from './i18n.js';
import {checkAtOpen,displayDelivery,mountDelivery,retryPending,submitCatalog} from './catalog_delivery.js';
import {renderConfirmation,openConfirmation,closeConfirmation} from './confirmations.js';

type Focus = {type:'observation'; point:ObservationLink} | {type:'manual'; point:ManualLink};
function matchesRecord(r:NonNullable<Asset['records']>[number],p:ObservationLink){
  return r.id===p.id && String(r.revision)===String(p.revision) && r.day===p.day && r.metric===p.metric && r.unit===p.unit;
}
function matchesField(f:Form['fields'][number],p:ManualLink){
  return f.name===p.name && f.metric===p.metric && f.unit===p.unit && f.value===p.value;
}
function matchesSource(a:Asset,focus:Focus){
  if(focus.type==='manual'){
    const p=focus.point;
    return a.kind==='MANUAL' && !a.retracted && a.original===p.original && a.form?.day===p.day && a.form.offset===p.offset && a.form.fields.some(f=>matchesField(f,p));
  }
  const p=focus.point;
  return (!p.original_request||a.original===p.original_request) && a.records?.some(r=>matchesRecord(r,p));
}
function missingSource(){notify(t('这条分析记录已变化或暂时无法定位。请返回分析，重新选择该日期的记录。','This source record has changed or could not be found. Return to Analysis and select the record for that date again.'))}

export async function start(){
  const content=document.querySelector<HTMLElement>('#content')!, review=document.querySelector<HTMLElement>('#review')!;
  const lang=document.querySelector<HTMLButtonElement>('#ui-language')!,quit=document.querySelector<HTMLButtonElement>('#quit')!,keep=document.querySelector<HTMLButtonElement>('#keep-sync')!;
  let page='',screen='',renderToken=0,reviewId='',seenRevision='',initial=false,loading=false,space=false;
  let paging=0,kindFilter='',term='';let selectedAsset='',detailPage=0,seenSources='';
  let displayedDay='', deviceSpan:DeviceRange=7, deviceOffset=0, analysisSequence=0;
  let reportEditor:ReportEditor|undefined,reportRow:string|undefined;
  let readings:ReadingScope|undefined;let cardScroll=0;
  let selection=0,selectedFocus:Focus|undefined,querySequence=0;
  let origin:{screen:string;brand:DevicePage;top:number;left:number;key:string}|undefined;
  const scrollBody=()=>document.querySelector<HTMLElement>('#workspace-body');
  let opening=false,checkedAtOpen=false,requestedRoute=location.hash.slice(1).split('/')[0],emptyKey='';
  const lookupOriginal=async(id:string)=>{
    if(!space || navigationBusy(last))throw Error('HOST_BUSY');
    await detail(id);
    if(screen!=='detail'||selectedAsset!==id)throw Error('LOCAL_SAVE_NOT_FOUND');
  };
  await installJointAcceptance(lookupOriginal,()=>space && !navigationBusy(last));
  const titles:Record<string,string>={analysis:t('分析','Analysis'),data:t('数据','Data'),sources:t('数源','Sources')};
  const mode=document.querySelector<HTMLButtonElement>('#ui-mode')!;
  const renderTheme=await installTheme(document.querySelector<HTMLElement>('#ui-theme')!);
  const renderEdition=await installModeSwitch(mode, async()=>{
    notify('');displayDelivery();
    if(!space){emptySpace();return}
    if(screen==='report')reportEditor?.render();
    else if(screen==='sources')showSources();
    else if(screen==='analysis')await analysis();
    else if(screen==='data')await directory();
    else if(screen==='detail')await detail(selectedAsset,detailPage,selectedFocus);
  });
  document.documentElement.lang=english?'en':'zh-CN';document.title='PTDS';
  let switchingLanguage=false;
  lang.disabled=false;lang.textContent=english?'中文':'English';
  lang.onclick=async()=>{
    if(switchingLanguage||lang.disabled)return;
    switchingLanguage=true;
    lang.disabled=true;
    const next=english?'zh':'en';
    try{
      await api.invoke('ui_language',{language:next});
      // Read views keep their navigation state in this window, including the caller
      // of a record and the selected chart revision. A language change is read-only.
      if(space && !['analysis','data','detail','sources','report'].includes(screen)){
        location.reload();
        return;
      }
      changeLanguage(next);
      titles.analysis=t('分析','Analysis');
      titles.data=t('数据','Data');
      titles.sources=t('数源','Sources');
      for(const item of Array.from(document.querySelectorAll<HTMLElement>('nav button'))){
        const name=item.dataset.page;
        if(name && Object.hasOwn(titles,name))item.textContent=titles[name];
      }
      renderEdition();renderTheme();
      lang.textContent=english?'中文':'English';
      quit.textContent=t('退出','Quit');
      keep.textContent=t('后台','Run in background');
      background(last);
      notify('');
      displayDelivery();
      if(!space){emptySpace();return}
      if(screen==='detail'){
        const expanded=content.querySelector('[aria-controls="asset-receipt"]')?.getAttribute('aria-expanded')==='true';
        const original=selectedAsset;
        await detail(original,detailPage,selectedFocus);
        if(expanded && screen==='detail' && selectedAsset===original){
          const receipt=content.querySelector<HTMLElement>('#asset-receipt');
          if(receipt){
            receipt.hidden=false;
            content.querySelector('[aria-controls="asset-receipt"]')?.setAttribute('aria-expanded','true');
          }
        }
      }else if(screen==='report'){
        reportEditor?.render();
      }else if(screen==='data'){
        await directory();
      }else if(screen==='analysis'){
        await analysis();
      }else{
        showSources();
      }
    }catch(e){showError(e)}
    finally{
      switchingLanguage=false;
      lang.disabled=navigationBusy(last);
    }
  };
  quit.textContent=t('退出','Quit');keep.textContent=t('后台','Run in background');
  const why=document.querySelector<HTMLElement>('#background-reason')!;
  function background(v?:View){
    const active=Boolean(v?.state.standing?.enabled||v?.state.whoop_standing?.enabled||v?.state.garmin_background);
    const allowed=Boolean(v?.background_capable&&active);
    keep.disabled=!allowed;
    const reason=allowed?'':!v||v.state.state==='OPENING_SPACE'?t('正在读取同步状态。','Checking sync status…'):
      v.state.state==='HOST_UNAVAILABLE'?t('本地数据服务未连接，后台同步暂不可用。','Background sync is unavailable while the local data service is disconnected.'):
      !active?t('暂无后台持续接入的数据。','No sources are set to sync in the background.'):
      t('此版本暂不支持后台同步。','Background sync is unavailable in this version.');
    if(why.textContent!==reason)why.textContent=reason;
    why.hidden=allowed;
    keep.title=reason||t('关闭窗口，继续已开启的同步。','Close the window and keep syncing.');
  }
  background();
  const quitApp=()=>api.invoke<void>('catalog_quit',{keepSync:false});
  quit.onclick=()=>void quitApp().catch(showError);
  keep.onclick=()=>void api.invoke('catalog_quit',{keepSync:true}).catch(showError);
  for(const b of Array.from(document.querySelectorAll<HTMLButtonElement>('nav button'))){
    const target=b.dataset.page!;b.textContent=titles[target];b.onclick=()=>{
      requestedRoute=target;
      leaveRegionEditor();setDevicePage('overview');origin=undefined;readings=undefined;
      if(target==='data'){kindFilter='';term='';paging=0}
      if(initial&&!opening)void navigate(target).catch(showError);
    };
  }
  function setRoute(s:string){
    if(screen!==s)document.querySelector<HTMLElement>('#workspace-body')?.scrollTo({top:0});
    if(screen==='report'&&s!=='report'){reportEditor?.dispose();reportEditor=undefined}
    if(s!=='detail')reportRow=undefined;
    screen=s;renderToken++;clearOriginal();displayDelivery();
  }
  async function navigate(next:string){
    ++selection;
    if(!Object.hasOwn(titles,next))next='analysis';
    if(page==='sources'&&next!=='sources')leaveConnectionInfo();
    page=next;setRoute(next);location.hash=next;document.body.dataset.page=next;
    for(const b of Array.from(document.querySelectorAll<HTMLElement>('nav button')))b.classList.toggle('active',b.dataset.page===next);
    if(!space){emptySpace();return}
    notify('');
    if(next==='data'||next==='analysis')content.replaceChildren(pageHeader(titles[next]),dom('p',t('正在读取数据…','Loading data…')));
    if(next==='analysis')await analysis();else if(next==='data')await directory();else showSources();
  }
  let openingTarget='';
  async function enterSpace(name:string,target:string){
    if(openingTarget)return;
    openingTarget=target;
    const progress=t('正在打开','Opening ')+target+'…';
    const buttons=content.querySelectorAll<HTMLButtonElement>('[data-open-space]');
    buttons.forEach(b=>b.disabled=true);
    notify(progress);
    try{
      const state=await action(name);
      if(state.catalog_revision||state.allowed_actions?.includes('HISTORY')){
        space=true;notify('');await openReadySpace();
      }
    }finally{
      openingTarget='';
      if(!space){notify('');emptySpace();}
    }
  }
  function enterButton(label:string,name:string,target:string){
    const b=button(label,()=>enterSpace(name,target),'primary');
    b.disabled=Boolean(openingTarget);b.dataset.openSpace=target;return b;
  }
  function emptySpace(){
    if(last.state.state==='SPACE_NOT_CREATED')resetDeviceView();
    emptyKey=JSON.stringify([last.state.state,last.state.allowed_actions,last.error]);
    const c=card(t('密态数据空间','Encrypted data space'));
    if(last.state.allowed_actions?.includes('CREATE'))c.append(dom('p',t('创建空间后，你可以在这里保存文件、设备记录和手工填报。','Create a space to keep your files, device records and manual entries on this Mac.')),button(t('创建密态数据空间','Create encrypted data space'),async()=>{
      const outcome=await action('CREATE');
      if(outcome.catalog_revision||outcome.allowed_actions?.includes('HISTORY')){space=true;await openReadySpace()}else emptySpace();
    },'primary'));
    else if(last.state.state==='PERSONAL_NODE_CHOICE'){
      c.append(dom('p',t('这台 Mac 有两个已有空间。选择日常使用和本人验收共用的正式空间。另一处历史资料可在归集前核对。','Choose the existing space to use for everyday work and acceptance. The other space remains available for reconciliation.')),
        enterButton(t('使用原产品空间','Use existing product space'),'OPEN_STANDARD_NODE',t('原产品空间','the existing product space')),
        enterButton(t('使用原验收空间','Use former acceptance space'),'OPEN_070_NODE',t('原验收空间','the former acceptance space')));
    }else if(last.state.allowed_actions?.includes('RETRY_SPACE')){
      const message=last.error==='SPACE_BUSY'?t('旧窗口正在使用这个空间。可以返回旧窗口，或退出旧窗口后重试。','This space is open in another PTDS window. Return to it, or quit it and retry here.'):
        last.error==='PERSONAL_NODE_CREDENTIAL_MISSING'?t('原空间的凭据暂不可用。请解锁或恢复原钥匙串后重试。','The existing space credentials are unavailable. Unlock or restore the original keychain and retry.'):
        last.error==='CONFIGURATION_SPACE_UNVERIFIED'?t('已有空间的格式暂时无法核实。请检查原空间和配置，再在此重试。','The existing space format could not be verified. Check the original space and its settings, then retry here.'):
        last.error==='CONFIGURATION_HEALTH_BASE_PINNED'?t('这个空间需要原来的接入配置。恢复原配置后可在此重试。','This space requires its original connection settings. Restore them and retry here.'):
        t('已有空间暂时无法打开。请确认原目录可用后重试。','The existing space could not be opened. Check its original location and retry.');
      c.append(dom('p',message),enterButton(t('重新打开原空间','Retry existing space'),'RETRY_SPACE',t('已有正式空间','the existing space')));
    }else if(last.state.state==='CONFIGURATION_REQUIRED'){
      c.append(dom('p',t('接入前请核对发行方提供的连接配置。','Review the connection settings supplied by the publisher before connecting.')));
      if(last.state.allowed_actions?.includes('CONFIGURE'))c.append(button(t('核对并安装接入配置','Review and install connection settings'),()=>action('CONFIGURE').then(()=>{}),'primary'));
    }
    else if(last.state.state==='HOST_UNAVAILABLE'){
      c.append(dom('p',t('暂时无法打开密态数据空间。请退出 PTDS，再从 Finder 重新打开。','Your encrypted data space could not be opened. Quit PTDS, then reopen it from Finder.')),
        button(t('退出 PTDS','Quit PTDS'),quitApp,'primary'));
    }
    else if(last.error)c.append(dom('p',t('当前无法打开本地空间。','The local space could not be opened.')),button(t('重试','Retry'),async()=>{await snap();await navigate(page||'sources')}));
    else c.append(dom('p',t('正在打开当前空间。','Opening the current space.')));
    if(page==='sources' && last.state.state==='SPACE_NOT_CREATED'){
      const area=dom('section');
      const go=(next:DevicePage)=>{setDevicePage(next);emptySpace()};
      const route=devicePage();
      if(route==='brands'){renderPicker(area,go,false)}
      else if(route==='overview'){
        const devices=card(t('设备','Devices'));devices.append(button(t('接入','Connect'),()=>go('brands'),'primary'));area.append(devices);
      }else{
        area.append(pageHeader(brandLabel(route),()=>go('brands')));
        if(route==='OURA')area.append(dom('p',t('第一次使用戒指？先在手机上的 Oura App 配对并同步戒指。','New ring? Pair and sync it in the Oura app on your phone.')));
        area.append(dom('p',route==='SOMA'?
          t('在此 Mac 上准备本地空间后即可查看腕带配对条件。','Prepare a local space on this Mac to see wristband pairing options.'):
          t('请先在此 Mac 配置或创建本地空间，再查看此品牌的连接条件。','Set up your local space on this Mac to see the connection options for this brand.')));
      }
      if(route!=='brands'&&route!=='overview')area.append(inventoryPanel(route));
      content.replaceChildren(area,c);
    }else{content.replaceChildren(c)}
  }
  function sourceKey(v:View){
    const s=v.state;
    if(devicePage()==='EIGHT_SLEEP')return 'EIGHT_SLEEP';
    if(devicePage()==='GARMIN'){
      // The personal card reads its own state. An Oura/WHOOP poll must not replace
      // its controls while someone is entering a year or reading a disclosure.
      const devices=['garmin-cn','garmin-global','garmin-demo'];
      return JSON.stringify(['GARMIN',...devices.map(id=>[s.device_connections?.[id]??null,s.device_activity?.[id]??null])]);
    }
    return JSON.stringify([s.state,s.catalog_revision,s.allowed_actions,s.connected,s.device_activity,s.providers,s.connector_activity,s.whoop_sleep,s.standing,s.whoop_standing,s.whoop_local,s.read_errors?.whoop_sleep,v.file_imports, v.bundled_csv])}
  function showSources(){drawSources();}
  function drawSources(afterSetup?:(form:HTMLElement)=>void){setRoute('sources');sources(content,()=>{setRoute('files');filesPage(content,detail,showSources)},()=>{setRoute('manual');manualForm(content,detail,showSources)},async (brand,unit)=>{
    cardScroll=scrollBody()?.scrollTop??0;readings={brand,unit};paging=0;await navigate('data');
  },detail,()=>reportForm(),()=>{seenSources=sourceKey(last);},afterSetup)}
  function reportForm(a?:Asset){
    setRoute('report');
    reportEditor=createReportEditor(content,a?()=>showDetail(a):showSources,detail,a);reportEditor.render();
  }
  async function openReading(focus:Focus){
    const token=renderToken, brand=devicePage();
    const request=++selection, current=()=>token===renderToken && request===selection && (screen!=='sources'||brand===devicePage());
    const state=focus.type==='manual'
      ?await action('CATALOG_DETAIL',{original:focus.point.original,offset:0})
      :await action('CATALOG_POINT',{observation:focus.point.id,revision:String(focus.point.revision)});
    if(!current())return;
    let asset=state.asset;
    while(asset && focus.type==='observation' && !matchesSource(asset,focus) && asset.more){
      const original=asset.original,offset=(asset.offset??0)+50;
      const next=await action('CATALOG_DETAIL',{original,offset});
      if(!current())return;
      asset=next.asset?.original===original && next.asset?.offset===offset?next.asset:undefined;
    }
    if(!asset || !matchesSource(asset,focus)){missingSource();return}
    rememberOrigin(analysisKey(focus));showDetail(asset,focus);
  }
  async function analysis(){
    const token=renderToken,seq=++analysisSequence;
    const current=()=>token===renderToken && seq===analysisSequence;
    try{
      if(!await waitForRead(current))return;
      const today=localToday();
      const s=await action('CATALOG_ANALYSIS',{display_day:today,span:deviceSpan,offset:deviceOffset});
      if(!current()||!s.analysis_cards)return;
      displayedDay=today;seenRevision=s.catalog_revision??'';
      const controls={
        span:deviceSpan,offset:deviceOffset,
        choose:async(n:DeviceRange)=>{deviceSpan=n;deviceOffset=0;await analysis();if(screen==='analysis')document.getElementById('device-chart-range')?.focus({preventScroll:true});},
        turn:async(n:number)=>{deviceOffset=n;await analysis();if(screen==='analysis')document.getElementById('device-chart-range')?.scrollIntoView({block:'nearest'});},
        receipts:(brand:string,origin:string,metric:string,day:string,plotted:boolean,zero:boolean)=>showDayReceipts(content,brand,origin,metric,day,plotted,zero,analysis,lookupOriginal),
        retry:analysis
      };
      analysisCards(content,s.analysis_cards,p=>openReading({type:'manual',point:p}),p=>openReading({type:'observation',point:p}),controls);
      if(s.medical_days?.length){
        medicalResults(content,s.medical_days[0],async ref=>{
          if(!ref.original)return;
          const item=(await action('CATALOG_DETAIL',{original:ref.original,offset:0})).asset;
          if(!current()||!item?.report)return;
          rememberOrigin(ref.original+'/'+ref.key);reportRow=ref.key;showDetail(item);
        });
      }
      comparisonCards(content,s.analysis_cards.reports,async(id,key,revision)=>{
        const item=(await action('CATALOG_DETAIL',{original:id,offset:0})).asset;
        if(!current())return;
        if(item?.original!==id||item.latest!==revision||!item.report?.history[0]?.review.rows.some(r=>r.key===key&&r.included)){missingSource();return}
        rememberOrigin(id+'/'+key);reportRow=key;showDetail(item);
      });
    }catch(e){if(current()){content.replaceChildren(dom('h2',titles.analysis),dom('p',t('暂时无法读取分析。已保存的记录仍可回查。','Analysis could not be loaded. Your saved items remain available.')),button(t('重试','Retry'),analysis));showError(e)}}
  }
  async function directory(){
    const token=renderToken,seq=++querySequence;
    const current=()=>token===renderToken && seq===querySequence;
    if(readings){
      const scope=readings;
      await deviceReadings(content,scope,paging,current,async()=>{
        readings=undefined;setDevicePage(scope.brand);await navigate('sources');
        scrollBody()?.scrollTo({top:cardScroll});
        content.querySelector<HTMLElement>('[data-return-key="latest-'+scope.brand+'"]')?.focus({preventScroll:true});
      },p=>openReading({type:'observation',point:p}),async next=>{paging=next;await directory();},r=>{seenRevision=r},detail);
      return;
    }
    if(!await waitForRead(current))return;
    const s=await action('CATALOG_LIST',{kind:kindFilter,term,offset:paging});if(!current()||!s.catalog)return;
    seenRevision=s.catalog_revision??'';const filter=dom('select');
    for(const [v,caption]of [['',t('所有','All')],['FILE',kind('FILE')],['DEVICE',kind('DEVICE')],['MANUAL',kind('MANUAL')]]){
      const o=dom('option',caption);o.value=v;filter.append(o)
    }
    filter.setAttribute('aria-label',t('筛选','Filter'));filter.value=kindFilter;filter.onchange=()=>{kindFilter=filter.value;paging=0;void directory().catch(showError)};
    const query=field('search',term);query.placeholder=t('名称、设备、指标或文字','Name, device, measure or note');query.setAttribute('aria-label',t('搜索','Search'));
    const search=async()=>{term=query.value.trim();paging=0;await directory()};query.onkeydown=e=>{if(e.key==='Enter')void search().catch(showError)};
    const toolbar=dom('div',undefined,'directory-tools'),searchBox=dom('div',undefined,'search-tools');
    searchBox.append(query,button(t('搜索','Search'),search));
    const filterLabel=dom('label',t('筛选','Filter'));filter.id='catalog-filter';filterLabel.htmlFor=filter.id;
    const selectBox=dom('span',undefined,'select-with-arrow');
    for(const option of Array.from(filter.options)){
      const width=dom('span',option.text,'option-width');width.setAttribute('aria-hidden','true');selectBox.append(width);
    }
    selectBox.append(filter);toolbar.append(filterLabel,selectBox,searchBox);

    const rows=dom('div',undefined,'asset-list');content.replaceChildren(pageHeader(titles.data),saveLookup(lookupOriginal),toolbar,rows);
    if(last.environment==='PRODUCTION')content.append(comparisonControl());
    if(!s.catalog.rows.length)rows.append(dom('p',term||kindFilter?t('没有找到匹配的资料。','No matching items.'):t('还没有已保存的资料。可从「数源」开始。','No saved items yet. Start under Sources.')));
    for(const a of s.catalog.rows){
      const item=card(),link=button(title(a),()=>detail(a.original),'asset-link');link.dataset.returnKey=a.original;item.append(link,dom('small',kind(a.kind)+' · '+t('保存时间','Saved at')+' '+stamp(a.at)));
      if(a.retracted)item.append(dom('span',t('已撤回','Withdrawn')));
      for(const id of a.metrics??[])item.append(markMetric(dom('span',metric(id,a.title)),id));
      if(a.matched)item.append(dom('p',t('命中项目','Matched measure')+' · '+metric(a.matched,a.title)));rows.append(item);
    }
    const nav=group();if(paging>0)nav.append(button(t('上一页','Previous'),async()=>{paging-=20;await directory()}));
    if(s.catalog.more)nav.append(button(t('下一页','Next'),async()=>{paging+=20;await directory()}));rows.append(nav);
  }
  function title(a:Asset){return a.kind==='FILE'&&a.title==='IMAGE_OCR'?t('识别报告','Scanned report'):a.kind==='FILE'&&a.title==='CSV'?t('导入表格','Imported spreadsheet'):a.title}
  function analysisKey(focus:Focus){
    return focus.type==='observation'?focus.point.id+'/'+focus.point.revision:
      JSON.stringify([focus.point.original,focus.point.name,focus.point.metric,focus.point.unit]);
  }
  function rememberOrigin(key:string){
    if(screen==='detail'||screen==='edit')return;
    const target=Array.from(content.querySelectorAll<HTMLElement>('[data-return-key]')).find(el=>el.dataset.returnKey===key);
    origin={screen,brand:devicePage(),top:scrollBody()?.scrollTop??0,left:target?.closest('.analysis-scroll')?.scrollLeft??0,key};
  }
  async function returnFromDetail(){
    const previous=origin;origin=undefined;
    if(previous?.screen==='sources'){
      setDevicePage(previous.brand);await navigate('sources');
    }else if(previous?.screen==='files'){
      await navigate('sources');setRoute('files');filesPage(content,detail,showSources);
    }else if(previous?.screen==='manual'){
      setDevicePage('overview');await navigate('sources');
    }else await navigate(previous?.screen==='analysis'?'analysis':'data');
    if(previous){
      scrollBody()?.scrollTo({top:previous.top});
      const target=Array.from(content.querySelectorAll<HTMLElement>('[data-return-key]')).find(e=>e.dataset.returnKey===previous.key);
      target?.closest('.analysis-scroll')?.scrollTo({left:previous.left});target?.focus({preventScroll:true});
    }
  }
  async function detail(id:string,offset=0,focus?:Focus){
    const token=renderToken,request=++selection,from=screen,brand=devicePage(),context=last.state.view_context;
    const current=()=>request===selection && last.state.view_context===context &&
      (from==='sources'?screen===from&&devicePage()===brand:token===renderToken);
    const s=await selectedDetail(id,offset,current);
    if(!s||!current())return;
    if(!s.asset||s.asset.original!==id||(focus&&!matchesSource(s.asset,focus))){missingSource();return}
    rememberOrigin(id);seenRevision=s.catalog_revision??seenRevision;showDetail(s.asset,focus);
  }
  function showDetail(a:Asset,focus?:Focus){
    page='data';setRoute('detail');selectedAsset=a.original;detailPage=a.offset??0;selectedFocus=focus;
    document.body.dataset.page='data';
    const mark=(row:HTMLElement)=>{
      row.classList.add('analysis-source');row.tabIndex=-1;
      row.prepend(dom('strong',t('此分析结果的来源','Source of this result')));
      queueMicrotask(()=>{if(row.isConnected){row.focus({preventScroll:true});row.scrollIntoView({block:'nearest'})}});
    };
    history.replaceState(null,'','#asset-'+a.original);for(const b of Array.from(document.querySelectorAll<HTMLElement>('nav button')))b.classList.toggle('active',b.dataset.page==='data');
    const head=card(title(a));head.append(dom('p',kind(a.kind)+' · '+t('保存时间','Saved at')+' '+stamp(a.at)));
    if (last?.bundled_csv === true && a.title === "preview-steps.csv") {
      head.append(button(t("导出已保存的 CSV", "Export saved CSV"), async () => {
        try {
          await action("EXPORT_SAVED_SAMPLE_CSV", {original: a.original});
        } catch (error) {
          showError(error);
        }
      }));
    }
    const receiptBody=dom('p');receiptBody.hidden=!developerMode();
    receiptBody.id='asset-receipt';receiptBody.append(t('原保存号','Original save receipt')+' ',shortReceipt(a.original));
    const receiptButton=button(t('保存详情','Save details'),()=>{
      receiptBody.hidden=!receiptBody.hidden;receiptButton.setAttribute('aria-expanded',String(!receiptBody.hidden));
    });
    receiptButton.setAttribute('aria-controls',receiptBody.id);receiptButton.setAttribute('aria-expanded',String(!receiptBody.hidden));head.append(receiptButton,receiptBody);
    if(a.kind==='DEVICE'){
      const panel=dom('section');panel.hidden=true;
      let generation=0;
      const toggle=button(t('查看保存的原字段','View saved source fields'),async()=>{
        if(!panel.hidden){generation++;panel.hidden=true;toggle.setAttribute('aria-expanded','false');return}
        panel.hidden=false;toggle.setAttribute('aria-expanded','true');await loadFields(0);
      });
      async function loadFields(offset:number){
        const read=++generation;
        const page=(await action('CATALOG_SOURCE_FIELDS',{original:a.original,offset})).source_fields;
        if(read!==generation||!panel.isConnected||page?.original!==a.original)return;
        panel.replaceChildren();
        if(!page.total){panel.append(dom('p',t('这笔保存没有可查的原字段。','No source fields were retained with this save.')));return}
        panel.append(dom('p',t('已保存的原字段','Saved source fields')+' · '+(offset+1)+'–'+(offset+page.rows.length)+' / '+page.total));
        for(const row of page.rows){
          const line=dom('p');line.append(dom('small',row.record||row.source),dom('br'),dom('code',row.path||'/'),document.createTextNode(' · '+row.type+' · '),dom('span',row.value));
          const mapped=retainedMetric(row.brand,row.endpoint,row.path,row.array_depths);
          if(mapped)line.append(dom('small',' · '+t(mapped.title,mapped.english)+' · '+mapped.unit));
          panel.append(line);
        }
        if(offset)panel.append(button(t('上一页','Previous page'),()=>loadFields(Math.max(0,offset-page.page_size))));
        if(page.more)panel.append(button(t('下一页','Next page'),()=>loadFields(offset+page.page_size)));
      }
      toggle.setAttribute('aria-expanded','false');head.append(toggle,panel);
    }
    if(a.device_origin){
      head.append(dom('p',t('来源设备','Source device')+' · '+a.device_origin.device));
      if(a.device_origin.host_received)head.append(dom('p',t('设备采样时间 · 腕带未提供','Device sample time · not provided by the wristband')));
      if(a.device_origin.host_received)head.append(dom('p',t('本机收到时间','Received on this Mac')+' · '+stamp(a.device_origin.host_received)));
    }
    content.replaceChildren(pageHeader(t('单条数据','Record'),returnFromDetail),head);
    if(a.report){showSavedReport(content,a,()=>reportForm(a),n=>detail(a.original,n),async(id,key)=>{reportRow=key;await detail(id)},reportRow);return}
    for(const p of a.garmin_reviews??[]){
      const panel=card(t('核对 Garmin 日步数','Review Garmin daily steps'));
      panel.append(dom('p',t('当前记录','Saved reading')+' · '+p.saved.day+' · UTC'+p.saved.offset+' · '+p.saved.steps+' '+unit('count')),
        dom('p',t('Garmin 新送达','New delivery from Garmin')+' · '+p.incoming.day+' · UTC'+p.incoming.offset+' · '+p.incoming.steps+' '+unit('count')));
      if(p.eligible){
        const decide=async(operation:string)=>{await submitCatalog(operation,{original:a.original,proposal:p.proposal,revision:p.revision},detail)};
        panel.append(group(button(t('采用新值','Use new value'),()=>decide('GARMIN_ACCEPT')),
          button(t('保留当前值','Keep saved value'),()=>decide('GARMIN_KEEP'))));
      }else panel.append(dom('p',t('本次接收许可已结束。已保存的记录仍可查看。','Permission for this delivery has ended. The saved record is still available.')));
      content.append(panel);
    }
    if(a.kind==='MANUAL'&&a.form){
      const form=a.form;
      head.append(dom('p',[form.day,form.time,form.offset].filter(Boolean).join(' ')),dom('p',form.note, 'note'));
      for(const f of form.fields){
        const row=dom('div');row.append(dom('p',f.name+' · '+(sleepValue(f.metric??'',f.value,f.unit)??(f.value+' '+unit(f.unit)))));head.append(row);
        if(sleepValue(f.metric??'',f.value,f.unit)!==null)row.append(dom('small',t('精确时长','Exact duration')+' · '+f.value+' '+unit(f.unit)));
        if(focus?.type==='manual'&&matchesField(f,focus.point))mark(row);
      }
      if(!a.retracted)head.append(group(button(t('更正这份填报','Correct entry'),()=>{setRoute('edit');manualForm(content,detail,()=>showDetail(a),a)}),
        button(t('撤回这份填报','Withdraw entry'),async()=>{await submitCatalog('MANUAL_RETRACT',{original:a.original,previous:a.latest},detail)})));
      else head.append(dom('p',t('已撤回，分析已排除此项。','Withdrawn. This item is excluded from analysis.')));
      const h=card(t('填报历史','Entry history'));
      for(const r of a.history??[]){const e=dom('details'),summary=dom('summary',stamp(r.at)+' · '+(r.operation==='MANUAL_SAVE'?t('首次保存','Saved'):r.operation==='MANUAL_CORRECT'?t('更正','Corrected'):t('撤回','Withdrawn')));e.append(summary,shortReceipt(r.request));
        if(r.form){e.append(dom('p',r.form.note));for(const f of r.form.fields)e.append(dom('p',f.name+' '+(sleepValue(f.metric??'',f.value,f.unit)??(f.value+' '+unit(f.unit)))))}h.append(e)}content.append(h)
    }else{
      const original=dom('div',undefined,'original');
      const showOriginal=(location?:FileLocator)=>originalView(original,a.original,true,a.detail,a.bytes??0,a.csv_encoding,location);
      if(a.kind==='FILE'){
        if(a.path){
          receiptBody.append(dom('span',a.path,'file-path'));
          head.append(button(t('定位原件','Show in Finder'),async()=>{await action('CATALOG_REVEAL',{original:a.original})}));
        }
        if(!a.records?.some(r=>r.location)){
          const archived=dom('details');archived.append(dom('summary',t('已保存的原件','Saved original')),original);
          archived.ontoggle=()=>{if(archived.open&&!original.hasChildNodes())void showOriginal().catch(showError)};
          head.append(archived);
        }
      }
      const history=card(a.kind==='DEVICE'&&!developerMode()?t('本次保存的记录','Records from this save'):t('记录与修订','Records and revisions'));
      const editsAvailable=a.detail==='CSV'?a.csv_edits_available:a.detail==='IMAGE_OCR'&&a.fixture_edits_available;
      if(a.kind==='FILE' && !editsAvailable && a.records?.some(r=>r.editable_exam)){
        history.append(dom('p',t('此空间可查看这份文件的记录和历史，尚未启用更正。','You can view this file and its history. Editing is unavailable in this space.')));
      }
      for(const r of a.records??[]){
        const row=dom('div',undefined,'row-review');
        row.append(markMetric(dom('strong',metric(r.metric,a.title)),r.metric),dom('p',[r.day,episodeLabel(r.episode),r.value===null?t('缺测','Missing'):(sleepValue(r.metric,r.value,r.unit)??(r.value+' '+unit(r.unit))),t('修订','Revision')+' '+r.revision,r.status==='RETRACTED'?t('已撤回','Withdrawn'):''].filter(Boolean).join(' · ')));
        const selected=focus?.type==='observation'&&matchesRecord(r,focus.point);
        if(selected)mark(row);
        if(r.cycle)row.append(dom('p',cyclePeriod(r.cycle.start,r.cycle.end)));
        if(r.value!==null && sleepValue(r.metric,r.value,r.unit)!==null)
          row.append(dom('p',t('精确时长','Exact duration')+' · '+r.value+' '+unit(r.unit)));
        if(a.kind==='DEVICE'){
          const single=dom('details');single.open=!!selected;
          single.append(dom('summary',t('单条数据','Single record')),dom('p',t('观测日期','Observation date')+' · '+(r.day??'—')),dom('p',t('保存时间','Saved at')+' · '+stamp(a.at)));
          row.append(single);
        }
        if(r.vendor_field)row.append(dom('small',[r.source_tool,r.vendor_field,r.side==='left'?t('左侧','Left side'):r.side==='right'?t('右侧','Right side'):'',r.account_zone,r.dictionary_version].filter(Boolean).join(' · ')));
        if(a.kind==='FILE' && r.location){
          const locate=()=>{row.append(original);return showOriginal(r.location)};
          row.append(button(t('定位数据','Show in source'),locate));
          if(selected)queueMicrotask(()=>{if(row.isConnected)void locate().catch(showError)});
        }
        if(editsAvailable && r.editable_exam){
          const input=field('text',r.value??'');input.inputMode='decimal';input.setAttribute('aria-label',t('更正数值','Correct value'));
          row.append(group(input,dom('span',unit(r.unit)),button(t('更正数值','Correct value'),async()=>{await submitCatalog('REPORT_CORRECT',{original:a.original,id:r.id,revision:String(r.revision),value:input.value},detail)}),
            button(t('撤回此项','Withdraw measure'),async()=>{await submitCatalog('REPORT_RETRACT',{original:a.original,id:r.id,revision:String(r.revision)},detail)})));
        }
        history.append(row)
      }
      content.append(history);
    }
    const size=a.kind==='MANUAL'?20:50;
    if(detailPage>0)content.append(button(t('上页记录','Previous records'),()=>detail(a.original,detailPage-size)));
    if(a.more)content.append(button(t('更多记录','More records'),()=>detail(a.original,detailPage+size)));
  }
  function confirmView(g?:Gate){
    if(!g){if(reviewId){closeConfirmation(review);reviewId=''}return}
    if(reviewId===g.challenge)return;reviewId=g.challenge;
    const deviceControl=(g.provider==='GARMIN'||g.provider==='SOMA')&&['GRANT_START','GRANT_RESUME','GRANT_PAUSE','GRANT_REVOKE'].includes(g.operation);
    if(!deviceControl&&!["EXPORT_SAVED_SAMPLE_CSV",'P0_IMPORT_AND_ADOPT','P0_ADOPT_REPORT','IMPORT_REPORT','AMEND_REPORT','GARMIN_ACCEPT','GARMIN_KEEP','CREATE_SPACE','FILE_SAVE','FILE_SCHEMA_UPGRADE','MANUAL_SAVE','MANUAL_CORRECT','MANUAL_RETRACT','CORRECT','RETRACT'].includes(g.operation)){
      renderConfirmation(review,g,last.environment==='ENGINEERING',async(decision,value,original)=>{
        try{await api.invoke('connect_review',{response:{challenge:original.challenge,request:original.request,operation:original.operation,decision,value}})}
        catch(e){showError(e)}
      });
      return;
    }
    const names:Record<string,string>={
      EXPORT_SAVED_SAMPLE_CSV: t("将这份已保存的步数样例导出到当前空间的 exports 文件夹", "Export this saved steps sample to the exports folder in this space"),
      P0_IMPORT_AND_ADOPT:t('保存报告和所选观测','Save report and selected observations'), P0_ADOPT_REPORT:t('采纳所选观测','Adopt selected observations'),
      IMPORT_REPORT:t('保存这份报告','Save this report'),AMEND_REPORT:t('保存报告更正','Save report correction'),
      FILE_SCHEMA_UPGRADE:t('升级此演练空间以保存表格定位','Upgrade this rehearsal space to save spreadsheet origins'),
      CREATE_SPACE:t('创建密态数据空间','Create encrypted data space'),FILE_SAVE:t('保存这份文件','Save this file'),
      MANUAL_SAVE:t('保存本次手工填报','Save this manual entry'),MANUAL_CORRECT:t('保存填报更正','Save corrected entry'),
      MANUAL_RETRACT:t('撤回本次手工填报','Withdraw this entry'),CORRECT:t('更正已保存记录','Correct saved record'),RETRACT:t('撤回已保存记录','Withdraw saved record'),
      GARMIN_ACCEPT:t('采用 Garmin 新值','Use the new Garmin value'),GARMIN_KEEP:t('保留已保存的 Garmin 步数','Keep the saved Garmin steps'),
      STANDING_START:t('开启持续同步','Start continuous sync'),STANDING_STOP:t('停止持续同步','Stop continuous sync')
    };
    const explanation=g.operation.includes('RETRACT')?t('撤回后不再计入分析，仍可在历史查看这次操作。','The item will be excluded from analysis. Its history remains available.'):
      g.operation==='GARMIN_ACCEPT'?t('当前步数将保留在历史中。新的步数将显示在分析里。','Analysis will use the new count. The earlier count will stay in the record history.'):
      g.operation==='GARMIN_KEEP'?t('继续在分析中使用已保存的步数。','Analysis will continue to use the saved count.'):
      g.operation==='FILE_SCHEMA_UPGRADE'?t('在当前演练空间启用版本 11。原有保存号和数据保留。较旧版本将无法打开此空间。','Enable version 11 in this rehearsal space. Existing records and receipts are retained. Older versions will no longer open this space.'):
      g.operation==='AMEND_REPORT'?t('保存更正后可查看本次和此前核对的内容。','Both this correction and earlier reviewed values will remain in the record history.'):
      g.operation==='FILE_SAVE'||g.operation==='IMPORT_REPORT'?t('核对后的结果和原件将一起保存在当前空间。','The reviewed results and original will be saved in this space.'):
      t('请核对操作后再确认。','Review the operation before confirming.');
    const source=g.provider==='GARMIN'?t('Garmin（佳明）','Garmin'):'Soma Loop';
    const controls:Record<string,[string,string]>={
      GRANT_START:['连接并接收 '+source+' 的演练记录','Connect and receive rehearsal records from '+source],
      GRANT_RESUME:['恢复接收 '+source+' 的演练记录','Resume receiving rehearsal records from '+source],
      GRANT_PAUSE:['暂停接收 '+source+' 的新记录','Pause new records from '+source],
      GRANT_REVOKE:['断开 '+source,'Disconnect '+source]
    };
    const c=card(deviceControl?t(...controls[g.operation]):names[g.operation]??t('确认这项操作','Confirm this action'));
    c.append(dom('p',deviceControl?(g.operation==='GRANT_REVOKE'||g.operation==='GRANT_PAUSE'?
      t('停止此来源的新接收，已保存记录仍可查看。','New deliveries from this source will stop. Saved records remain available.'):
      t('有效记录将保存到当前隔离空间，可按保存号回查。','Valid records will be saved in this isolated space. You can look them up by receipt.')):explanation));
    if(g.operation==='P0_IMPORT_AND_ADOPT'||g.operation==='P0_ADOPT_REPORT'){
      const details=g.summary as unknown as {label:string;transcribed:string;selection:{key:string;intent?:string;metric:string;unit:string|null;day:string|null;value:{state?:boolean|null;amount?:{numerator:string;denominator:string};operator?:string}}[]};
      c.append(dom('p',t('已核对的报告','Reviewed report')+' · '+details.label+' · '+details.transcribed+t(' 行',' rows')),
        dom('h4',t('本次采纳','Selected for adoption')));
      for(const item of details.selection){
        if(item.intent==="RETRACT")c.append(dom("strong",t("撤回采纳","Withdraw adoption")));
        const v=item.value, value=v.amount?[v.operator,v.amount.numerator+'/'+v.amount.denominator].filter(Boolean).join(' '):String(v.state??t('未知','Unknown'));
        c.append(dom('p',[item.metric,value,item.unit,item.day,item.key].filter(Boolean).join(' · ')));
      }
    }
    if(g.summary?.saved && g.summary.incoming){
      const a=g.summary.saved,b=g.summary.incoming;
      c.append(dom('p','Garmin · '+g.summary.device),
        dom('p',t('当前记录','Saved reading')+' · '+a.day+' · UTC'+a.offset+' · '+a.steps+' '+unit('count')),
        dom('p',t('Garmin 新送达','New delivery from Garmin')+' · '+b.day+' · UTC'+b.offset+' · '+b.steps+' '+unit('count')));
    }
    const form=g.summary?.form;if(form){c.append(dom('strong',form.title),dom('p',form.day+' '+(form.time??'')+' '+form.offset),dom('p',form.note));for(const f of form.fields)c.append(dom('p',f.name+' · '+(sleepValue(f.metric??'',f.value,f.unit)??(f.value+' '+unit(f.unit)))))}
    if(g.summary?.rows!==undefined)c.append(dom('p',String(g.summary.rows)+' '+t('项','items')));
    const reply=async(decision:string)=>{await api.invoke('connect_review',{response:{challenge:g.challenge,request:g.request,operation:g.operation,decision}})};
    const yes=button(t('确认','Confirm'),()=>reply('approve'),'primary');c.append(group(yes,button(t('取消','Cancel'),()=>reply('decline'))));review.replaceChildren(c);openConfirmation(review, () => { void reply('decline').catch(showError); });
  }
  async function openReadySpace(){
    if(opening||checkedAtOpen)return;
    opening=true;checkedAtOpen=true;
    try{
      const intended=requestedRoute;
      if(await checkAtOpen()==='saved'&&intended===requestedRoute)return;
      const route=requestedRoute;
      if(/^asset-[0-9a-f]{32}$/.test(route))await detail(route.slice(6));
      else await navigate(Object.hasOwn(titles,route)?route:'analysis');
      if(route!==requestedRoute)await navigate(requestedRoute);
    }finally{opening=false}
  }
  subscribe((v:View)=>{
    confirmView(v.review);
    const exported = v.state?.sample_csv_export;
    if (exported?.state === "PUBLISHED" && typeof exported.target === "string" && !content.querySelector("[data-sample-csv-export]")) {
      const notice = dom("p", t("CSV 已导出到 ", "CSV exported to ") + exported.target);
      notice.dataset.sampleCsvExport = "true";
      notice.setAttribute("role", "status");
      content.prepend(notice);
    }

    const saved=v.review?.device_save;
    if(saved&&!review.querySelector('[data-soma-receipt]')){
      const notice=dom('p',t('Soma Loop 已保存到本机','Soma Loop saved locally')+' · '+saved.unit+' · '+saved.request);
      notice.dataset.somaReceipt=saved.request;notice.setAttribute('role','status');review.append(notice);
    }
    mode.disabled=navigationBusy(v)||mode.dataset.switching==='true';lang.disabled=switchingLanguage||navigationBusy(v);background(v);
    const ready=!!v.state.catalog_revision||Boolean(v.state.allowed_actions?.includes('HISTORY'));space=ready||space;
    // Keep the active source status visible while a confirmation or fetch owns focus.
    if(screen==='sources'&&!free()){
      for(const label of Array.from(content.querySelectorAll<HTMLElement>('[data-source-phase]'))){
        const device=label.dataset.sourcePhase as Device;
        const value=t(...phaseText[sourceStatus(v.state,device).phase]);
        if(label.textContent!==value)label.textContent=value;
      }
    }
    if(!initial||opening||loading||!free())return;
    if(ready&&!checkedAtOpen){void openReadySpace().catch(showError);return}
    if(!space&&emptyKey!==JSON.stringify([v.state.state,v.state.allowed_actions,v.error])){emptySpace();return}
    if(space&&screen==='sources'&&seenSources!==sourceKey(v)){
      const before=scrollBody()?.scrollTop;
      const key=(el:HTMLElement)=>[el.tagName,el.getAttribute('aria-label')??el.textContent?.trim()].join('|');
      const active=document.activeElement;
      const focused=active instanceof HTMLElement&&content.contains(active)?key(active):'';
      const opened=new Set(Array.from(content.querySelectorAll('details[open] > summary'),el=>el.textContent));
      const year=content.querySelector<HTMLInputElement>('.history-start input')?.value;
      const context=v.state.view_context;
      const service=content.querySelector<HTMLElement>('[data-access-form]')?.dataset.service;
      drawSources(form=>{
        if(!service || form.dataset.service!==service || last.state.view_context!==context || !form.isConnected)return;
        restoreControls(form);
      });
      function restoreControls(root:HTMLElement){
        for(const summary of Array.from(root.querySelectorAll('details > summary'))){
          if(opened.has(summary.textContent))(summary.parentElement as HTMLDetailsElement).open=true;
        }
        if(focused && document.activeElement===document.body)
          Array.from(root.querySelectorAll<HTMLElement>('button,summary,select,input')).find(el=>key(el)===focused)?.focus({preventScroll:true});
      }
      restoreControls(content);
      const input=content.querySelector<HTMLInputElement>('.history-start input');
      if(year&&input){input.value=year;input.dispatchEvent(new Event('input'));}
      const scroller=scrollBody();if(before!==undefined&&scroller)scroller.scrollTop=before;
      return;
    }
    const rev=v.state.catalog_revision;
    const midnight=screen==='analysis' && displayedDay!=='' && displayedDay!==localToday();
    if(space&&((rev&&seenRevision&&rev!==seenRevision&&['analysis','data','detail'].includes(screen))||midnight)){
      seenRevision=rev??seenRevision;loading=true;void (screen==='analysis'?analysis():screen==='detail'?detail(selectedAsset,detailPage,selectedFocus):directory()).catch(showError).finally(()=>{loading=false})
    }
  });
  const v=await snap();space=Boolean(v.state.catalog_revision||v.state.allowed_actions?.includes('HISTORY'));
  mountDelivery(document.querySelector<HTMLElement>('#pending-action')!,async id=>{
    await detail(id);
    if(screen!=='detail'||selectedAsset!==id)throw Error('HOST_DELIVERY_UNKNOWN');
  },()=>screen==='detail'?'asset-'+selectedAsset:screen==='sources'?screen+'/'+devicePage():screen+'/'+renderToken);
  initial=true;
  if(space)await openReadySpace();else await navigate(Object.hasOwn(titles,requestedRoute)?requestedRoute:'analysis');
  let polling=false;setInterval(()=>{if(!polling){polling=true;void snap().then(()=>{if(!opening&&!loading)retryPending()}).catch(showError).finally(()=>{polling=false})}},450);
}
