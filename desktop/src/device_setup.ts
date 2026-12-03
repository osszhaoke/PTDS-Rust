import {readinessMessage} from './source_readiness.js';
import {developerMode} from './interface_mode.js';
import {saveReceipt} from './receipt_labels.js';
import {action,api,button,dom,last,passiveRead,stamp,t,type DeviceSetup} from './catalog_common.js';
import {brandLabel,devicePage,selectedBand,selectBand,resetBand,type Brand} from './device_picker.js';

let lastView:DeviceSetup|undefined;
let reading='';
let failedRead:{key:string;code:string}|undefined;
let verifiedTarget='';
export function invalidateDeviceRead(){verifiedTarget='';failedRead=undefined;}
let scan:'idle'|'found'='idle';
function args(brand:Brand,garminUnit:string){return {brand,unit:brand==='GARMIN'?garminUnit:selectedBand()};}
export function resetDeviceView(){lastView=undefined;scan='idle';resetBand();reading='';invalidateDeviceRead();}
export async function readDevice(brand:Brand,garminUnit='garmin-demo'){
  if(!last.device_exercise || (brand!=='GARMIN' && (brand!=='SOMA'||!last.soma_exercise)) || !last.state.catalog_revision)return;
  const target=args(brand,garminUnit);
  const context=last.state.view_context;
  const current=()=>devicePage()===brand && last.state.view_context===context && args(brand,garminUnit).unit===target.unit;
  const result=await passiveRead('DEVICE_STATE',target,current,()=>true);
  if(!result||!current())return;
  if(devicePage()===brand && args(brand,garminUnit).unit===target.unit && result.device_setup?.unit===target.unit){
    verifiedTarget=brand+'/'+target.unit;
    lastView=result.device_setup;
    return lastView;
  }
}
export function setupPanel(row:HTMLElement,brand:'GARMIN'|'SOMA',refresh:()=>void,openAsset?:(id:string)=>Promise<void>,garminUnit='garmin-demo'){
  const g=brand==='GARMIN',name=brandLabel(brand),band=selectedBand();
  if(!last.device_exercise||(!g && !last.soma_exercise)){
    row.append(dom('p',g ? t('此服务区的正式合作项目尚待核实。PTDS 产品侧将核对 Health API、订阅和投递地址，就绪后可在此授权。','Access for this account service is pending. PTDS must verify Health API access, the subscription and delivery address before you can authorise.') : readinessMessage(name,'DEVICE_CAPABILITY_REQUIRED')),
      button(t('重新检查连接条件','Check availability again'),async()=>{await readDevice(brand,garminUnit);refresh();}));
    return;
  }
  const matches=(v:DeviceSetup|undefined)=>v?.brand===brand&&v.unit===args(brand,garminUnit).unit;
  const delivered=last.state.device_activity?.[args(brand,garminUnit).unit]??undefined;
  const selected=matches(last.state.device_setup)?last.state.device_setup:matches(delivered)?delivered:matches(lastView)?lastView:undefined;
  const v=selected?.view;
  row.append(dom('p',t('隔离演练 · 自造设备和数据','Isolated rehearsal · fictional device and data')));
  const run=async(op:string)=>{
    const target=args(brand,garminUnit);
    const state=await action(op,target);
    if(devicePage()===brand && target.unit===args(brand,garminUnit).unit){
      if(state.device_setup)lastView=state.device_setup;
      refresh();
    }
  };
  if(!v||verifiedTarget!==brand+'/'+args(brand,garminUnit).unit){
    const key=brand+'/'+args(brand,garminUnit).unit;
    const context=last.state.view_context;
    const current=()=>devicePage()===brand && key===brand+'/'+args(brand,garminUnit).unit && last.state.view_context===context;
    const feedback=dom('div');
    row.append(feedback);
    const description=dom('p');
    const retry=button(t('重试','Retry'),()=>read());
    feedback.append(description,retry);
    function displayRead(){
      const failure=failedRead?.key===key?failedRead:undefined;
      retry.hidden=!failure;
      if(!failure){
        description.textContent=t('正在核对所选设备的连接状态…','Checking the selected device…');
        return;
      }
      const service=g?t('Garmin 合作项目','Garmin partner project'):name;
      description.textContent=failure.code.startsWith('DEVICE_CAPABILITY_')||failure.code==='RUNTIME_ACCESS_DISABLED'
        ?readinessMessage(service,failure.code)
        :t('暂时无法读取'+service+'的状态，请重试。','The status of '+service+' could not be read. Try again.');
    }
    async function read(){
      if(reading===key)return;
      reading=key;
      try{
        const state=await readDevice(brand,garminUnit);
        if(!state)return;
        if(current())failedRead=undefined;
      }catch(error){
        if(current())failedRead={key,code:String(error instanceof Error?error.message:error)};
      }finally{if(reading===key)reading='';}
      if(!feedback.isConnected || !current())return;
      if(failedRead?.key===key)displayRead();
      else refresh();
    }
    displayRead();
    if(failedRead?.key!==key && !reading && last.state.catalog_revision){
      queueMicrotask(()=>{if(feedback.isConnected)void read();});
    }
    return;
  }
  const status=v.state;
  const labels:Record<string,[string,string]>={UNCONNECTED:['尚未连接','Not connected'],ACTIVE:['已连接','Connected'],PAUSED:['已暂停','Paused'],INTERRUPTED:['上次接收已结束，可恢复接收。','The previous receiving session has ended. You can resume.'],DISCONNECTED:['已断开','Disconnected'],EXPIRED:['上次许可已结束，可重新连接。','The previous permission has expired. Reconnect to continue.']};
  if(developerMode())row.append(dom('p',t(...(labels[status]??['请核对连接状态。','Check the connection status.']))));
  else{
    const linked=['ACTIVE','PAUSED','INTERRUPTED'].includes(status);
    row.append(dom('p',t('连接状态','Connection')+' · '+(linked?t('已连接','Connected'):t('未连接','Not connected'))),
      dom('p',t('自动同步','Automatic sync')+' · '+(status==='ACTIVE'?t('已开启','On'):linked?t('已停止','Stopped'):t('未开启','Off'))));
    const receipt=v.receipts[0];
    if(receipt&&openAsset)row.append(button(t('最后保存','Last saved')+' · '+stamp(receipt.at),()=>openAsset(receipt.request)));
    else row.append(dom('p',t('最后保存 · 无记录','Last saved · No records')));
  }
  if(g && openAsset) for(const original of v.pending??[]){
    row.append(button(t('核对 Garmin 步数','Review Garmin steps')+' · '+original.slice(-6),()=>openAsset(original)));
  }
  const ready=v.readiness==='READY';
  if(!ready){
    row.append(dom('p',readinessMessage(name,v.readiness??'UNAVAILABLE')),button(t('重新检查','Check again'),async()=>{await readDevice(brand,garminUnit);refresh();}));
  }
  if(status==='ACTIVE'){
    if(!v?.receipts.length)row.append(dom('p',g?t('等待手表同步。推送到达后就能保存。','Waiting for the watch to sync. A delivered summary can then be saved.'):t('等待腕带取得有效测量。','Waiting for a valid wristband measurement.')));
    if(!g && v.outcome==='RECEIVING')row.append(button(t('取消本次测量','Cancel this measurement'),()=>run('SOMA_CANCEL')));
    if(ready && !g && v.outcome!=='RECEIVING')row.append(button(t('接收腕带测量','Receive wristband measurement'),()=>run('SOMA_VALID')));
    if(g && ready)row.append(button(t('接收待处理推送','Receive queued deliveries'),()=>run('DEVICE_SYNC')));
    row.append(button(t('暂停接收','Pause receiving'),()=>run('DEVICE_PAUSE')));
  }else if(ready){
    const resume=status==='PAUSED'||status==='INTERRUPTED';
    const label=resume?t('恢复接收','Resume receiving'):g?t('连接','Connect'):t('配对','Pair');
    if(g||resume){
      if(g&&!resume)row.append(dom('p',t('工程项目已就绪。核对模拟 Garmin 授权后，此 Mac 可接收日摘要。','The rehearsal project is ready. Review the simulated Garmin authorisation to receive daily summaries on this Mac.')));
      row.append(button(label,()=>run(resume?'DEVICE_RESUME':'DEVICE_CONNECT'),'primary'));
    }else if(v.paired){
      row.append(dom('p',t('腕带已在 iPhone 配对。首次发送前，请核对接收设备为这台 Mac。','The band is paired on the iPhone. Check that this Mac is the intended recipient before sending.')),
        button(t('允许发送到这台 Mac','Allow sending to this Mac'),()=>run('DEVICE_CONNECT'),'primary'));
    }else row.append(button(t('在 iPhone 上选带配对','Pair a band on iPhone'),()=>{scan='found';refresh();},'primary'));
  }
  if(!g){
    row.append(dom('p',t('当前选择的腕带','Selected wristband')+' · '+band));
    if(ready)row.append(button(t('扫描附近腕带','Scan for wristbands'),()=>{scan='found';refresh()}));
    if(ready && scan==='found'){
      for(const id of ['band-a','band-b'] as const){
        row.append(button(t('选择腕带 ','Select wristband ')+id,async()=>{
          selectBand(id);lastView=undefined;scan='idle';invalidateDeviceRead();
          const state=await readDevice(brand,garminUnit);
          if(!state||devicePage()!==brand||selectedBand()!==id)return;
          if(!state.view.paired && ['UNCONNECTED','DISCONNECTED','EXPIRED'].includes(state.view.state))await run('DEVICE_PAIR');
          else refresh();
        }));
      }
    }
  }
  if(status==='ACTIVE'||status==='PAUSED')row.append(button(g?t('断开连接','Disconnect'):t('解除配对','Unpair'),()=>run('DEVICE_DISCONNECT')));
  if(v?.outcome&&(developerMode()||v.outcome!=='COMMITTED')){
    const results:Record<string,[string,string]>={PENDING_REVIEW:['Garmin 发来了不同的步数。请打开原记录核对。','Garmin sent a different step count. Open the saved record to review it.'],GRANT_BINDING_MISMATCH:g?['这份投递与当前 Garmin 连接不符，本次未保存。','This delivery did not match the current Garmin connection and was not saved.']:['测量与当前配对不符，本次未保存。请核对已选腕带。','This reading did not match the selected band and was not saved. Check the selected band.'],DEVICE_PREVIOUS_PAIRING:['之前配对的缓存已失效，请重新测量。','The cached reading belongs to an earlier pairing. Take a new measurement.'],LATE_REJECTED:['已拒绝之前连接的迟到推送。','A late delivery from a previous connection was rejected.'],RECEIVING:['正在等待腕带测量，可取消或继续使用其他数源。','Waiting for the wristband. You can cancel or use another source.'],CANCELLED:['测量已取消。','Measurement cancelled.'],DEVICE_BRIDGE_TIMEOUT:['腕带响应超时。请检查连接后重试。','The wristband timed out. Check the connection and try again.'],DEVICE_INPUT_INVALID:['腕带返回了无法读取的测量。请重新测量。','The measurement could not be read. Take another measurement.'],DEVICE_BRIDGE_UNAVAILABLE:['腕带暂时不可用。请检查连接。','The wristband is unavailable. Check the connection.'],INVALID_READING:v.receipts.length?['本次没有有效血氧。上次保存仍可查看。','No valid oxygen reading was received. Your last saved reading is still available.']:['未收到有效血氧。本次没有保存，请等待下一次有效测量。','No valid oxygen reading was received. Nothing was saved. Wait for the next measurement.'],RECEIVED:['推送已送达，等待本机保存。','Delivery received. Waiting for a local save.'],WAITING:['本次没有待处理推送。','There are no queued deliveries.'],COMMITTED:['已保存到本机。','Saved on this Mac.'],MISSING:['厂商未提供步数，本次没有新增测量。','The provider did not supply a step count. No measurement was added.']};
    row.append(dom('p',t(...(results[v.outcome]??['本次测量结果待核实，请查看保存记录。','The measurement result is unconfirmed. Check the saved records.']))+' · '+stamp(v.attempt_at)));
  }
  for(const [i,r] of (developerMode()?v?.receipts??[]:[]).entries()){
    row.append(dom('p',(i===0?t('最后成功保存','Last successful save'):t('历史保存','Earlier save'))+' · '+stamp(r.at)+' · '+r.request+' · '+saveReceipt(r.state)));
    if(openAsset)row.append(button(t('查看记录','View record'),()=>openAsset(r.request)));
  }
}
