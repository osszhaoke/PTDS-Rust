import {developerMode} from './interface_mode.js';
import {action,button,dom,free,passiveRead,stamp,t} from './catalog_common.js';
import {syncControls} from './device_sections.js';
import {historyStart,recentRanges} from './history_start.js';
import {connectionInfo} from './connection_info.js';
import {site} from './device_regions.js';

interface AuthFields {
  user_id_present:boolean; user_id_valid:boolean; access_token_present:boolean; access_token_valid:boolean;
  alternate_token_present:boolean; refresh_token_present:boolean;
}
export interface EightState {
  can_install_profile?:boolean; compat_source?:string|null;
  manual_acceptance?:boolean;
  verified_login?:string|null;
  auth_receipt?:{id:string;at:string;outcome:string;fields?:AuthFields|null;http_status?:number|null;oauth?:string|null;provider?:string|null}|null;
  connected:boolean; enabled:boolean; running:boolean; login_ready:boolean; identity_status?:string;compat_fixture?:boolean;compat_ready?:boolean;compat_profile_state?:'MISSING'|'INVALID'|'UNAVAILABLE'|'READY'|'EXERCISE';personal_pending?:{id:string;sides:string[];zone:string;discovery_reasons?:string[]}|null;diagnostic?:{stage:string;status?:number;oauth?:string;provider?:string;retry_at?:number}|null;route?:string;batches?:Record<string,{next:number;total:number}>; side:'left'|'right'|null;
  login_stage?:number;days?:number|null;zone:string|null;pending:{id:string;zone:string;side:'left'|'right'}|null; year:number|null; error:string|null;
  progress:{pending?:{start:string;end:string}|null;at:string;outcome:string;covered_from:string|null}|null;
}
const labels:Record<string,[string,string]>={
  CALLBACK_UNAVAILABLE:['本机无法准备授权回调，请关闭正在接入的窗口后重试。','Could not prepare the local callback. Close other connection attempts and retry.'],
  EIGHT_REGISTRATION:['应用登记未通过，尚未进入账号登录。已有本机保存仍可查看。','App registration failed before account sign-in. Existing local saves remain available.'],
  DCR_REDIRECT_REJECTED:['Eight Sleep 拒绝了 PTDS 提交的本机回传地址。此版本暂不能开启自动同步。已有本机保存仍可查看。','Eight Sleep rejected the loopback addresses submitted by PTDS. Automatic sync is unavailable in this version. Existing local saves remain available.'],
  INVALID_CONFIGURATION:['此版本的 Eight Sleep 应用配置不完整。已有本机保存仍可查看。','This version has incomplete Eight Sleep app settings. Existing local saves remain available.'],

  EIGHT_APP_SETUP_REQUIRED:['此版本尚未配置可用的 Eight Sleep 应用登记。配置就绪后即可使用本人账号登录。','Eight Sleep sign-in is awaiting app registration. Once configured, you can sign in with your own account.'],
  EIGHT_APP_ID_CHANGED:['应用登记已更换。请断开旧连接，再用本人账号登录。','The app registration has changed. Disconnect the previous connection and sign in again.'],
  BROWSER_UNAVAILABLE:['无法打开默认浏览器。请核对 Mac 的默认浏览器设置后重试。','Could not open the browser. Check your default browser and retry.'],
  EIGHT_SERVICE:['厂商服务暂时无法处理请求，请稍后重试。','The vendor service could not process this request. Retry later.'],
  REAUTH_REQUIRED:['需授权。请断开后重新连接。','Authorisation required. Disconnect, then reconnect.'],
  PROVIDER_ACCESS_DENIED:['厂商已拒绝访问。请核对账号的数据共享设置。','Access denied. Check Data Sharing in your account.'],
  PROVIDER_RATE_LIMITED:['厂商限流，请稍后同步。','Rate limited. Sync again later.'],
  EIGHT_NETWORK:['网络未连接。恢复网络后可立即同步。','Network unavailable. Reconnect and sync again.'],
  EIGHT_ZONE_REQUIRED:['缺少有效的账号时区。请在 Eight Sleep 核对时区后重新连接。','Account time zone unavailable. Check it in Eight Sleep and reconnect.'],
  EIGHT_ZONE_CHANGED:['账号时区已变化。请重新连接并核对床侧与时区。','Your account time zone changed. Reconnect to confirm your side and time zone.'],
  EIGHT_SIDE_REQUIRED:['厂商未确认本人床侧。请先在 Eight Sleep 中核对床侧。','Your bed side is unconfirmed. Check it in Eight Sleep.'],
  EIGHT_SIDE_CHANGED:['床侧已变化。请重新连接并核对床侧。','Your side has changed. Reconnect to confirm it.'],
  EIGHT_SCHEMA:['厂商返回了尚未识别的字段格式。请查看最近保存。','The vendor returned an unrecognised format. Check your most recent save.'],
  CALLBACK_DECLINED:['已取消授权','Authorisation cancelled'],CALLBACK_TIMEOUT:['授权超时，请重试。','Authorisation timed out. Try again.'],
  UNCONFIGURED:['此版本尚未配置 Eight Sleep 官方登录。已有本机保存可查看。','Official Eight Sleep sign-in is not configured. Local saves remain available.'],
  EIGHT_INVALID_GRANT:['Eight Sleep 拒绝了本次账号授权。请核对账号状态后再手动连接。','Eight Sleep declined this grant. Check the account before starting a new connection.'],
  EIGHT_PROFILE_INVALID:['所选配置的格式或本机应用密钥无效。请核对配置来源和版本。','The selected profile or local application key is invalid. Check the profile source and revision.'],
  EIGHT_AUTH_RESPONSE_SCHEMA:['已收到认证响应，账号主体或访问令牌的结构未通过校验。本次登录已停止。','A sign-in response arrived. Its account identifier or access token did not pass validation. This attempt has stopped.'],
  EIGHT_INVALID_CLIENT:['Eight Sleep 拒绝了此版本的应用身份。需更新兼容配置。','Eight Sleep rejected the application identity. Updated compatibility settings are needed.'],
  EIGHT_INVALID_REQUEST:['本次账号请求格式被拒。需更新适配器。','The account request format was rejected. The adapter needs an update.'],
  EIGHT_UNSUPPORTED_GRANT:['当前接入口未接受此登录方式。','The account endpoint declined this grant type.'],
  EIGHT_UNAUTHORIZED_CLIENT:['当前应用未获准使用此登录方式。','This application is not authorised for this grant.'],
  EIGHT_ATTEMPT_RECORDED:['本次单次认证已有记录，可核对原回执。','This single sign-in attempt already has a receipt. Review the original result.'],
  EIGHT_AUTH_RESULT_UNKNOWN:['登录应答未确认，本轮已停止。','The sign-in result is unknown. This attempt has stopped.'],
  EIGHT_LOGIN_REVIEW_REQUIRED:['上一次认证需要核对。核对后可断开并重新连接。','The last authentication needs review. After checking, disconnect and reconnect.'],
  EIGHT_TOKEN_EXPIRED:['账号会话已失效。请重新连接。','The account session has expired. Reconnect to continue.'],
  EIGHT_USER_DENIED:['账号授权已取消。','Account authorisation was declined.'],
  EIGHT_SCOPE_DENIED:['此项读取权限不足。其他获准项目仍可读取。','Permission was denied for this reading. Other permitted readings remain available.'],
  EIGHT_SUBSCRIPTION_REQUIRED:['服务明确要求此项数据的订阅资格。','The service requires a subscription for this reading.'],
  EIGHT_FORBIDDEN_UNKNOWN:['服务拒绝了此项读取，原因未明确。','The service declined this reading without a confirmed reason.'],
  EIGHT_COOLDOWN:['服务已限流，请等到允许重试的时间。','The service is rate limiting requests. Wait until the retry time.'],
  EIGHT_REVOKED:['本机许可已撤销。','Local permission was revoked.'],
  EIGHT_PROTOCOL_REJECTED:['此项协议请求被拒，本轮已停止。','The protocol request was declined. This attempt has stopped.'],
  EIGHT_WINDOW_LIMIT:['本次返回超过完整处理窗口的上限。此窗口尚未完成。','This response exceeds the complete-window limit. The window is incomplete.'],
  EIGHT_CONFLICTING_RECORD:['来源对同一采样返回了冲突的记录。此窗口待核。','The source returned conflicting records for a sample. The window needs review.'],
  EIGHT_PERSONAL_UNCONFIGURED:['此版本缺少适用于 PTDS 的兼容登录配置，尚未向 Eight Sleep 提交账号。已有保存可在「数据」查看。','The PTDS compatibility profile is missing. Your account has not been submitted to Eight Sleep. Previous saves are available under Data.'],
  EIGHT_INSTALLATION_CREDENTIAL_REQUIRED:['此 Mac 尚未配备 PTDS 的应用凭据。账号登录尚未开始。','The PTDS application credential has not been provisioned on this Mac. Account sign-in has not started.'],
  PROCESSING:['厂商仍在处理部分记录。','Some records are still processing.'],
  CONFIRMED_EMPTY:['此时段已确认无记录。','No records were returned for this period.'],
  IDENTITY_INSUFFICIENT:['部分记录缺少可靠归属或来源标识。','Some records lack an owner or source identifier.'],
  PARTIAL_DEVICE_SCOPE:['已读取获准的设备。另一台设备缺少读取权限。','Read the permitted devices. Another device requires additional read permission.'],
  PARTIAL_DEVICE_SUBSCRIPTION:['已读取可用设备。另一台设备返回了订阅限制。','Read the available devices. Another device reported a subscription restriction.'],
  PARTIAL_DEVICE_FORBIDDEN:['已读取可用设备。另一台设备拒绝读取，原因待核。','Read the available devices. The reason another device denied access is unknown.'],
  PARTIAL_FIELDS:['已保存可识别的字段，部分来源结构待核。','Recognised fields were saved. Part of the response needs review.'],
  UNSUPPORTED_FIELDS:['回包中没有可识别的支持字段。','The response contained no recognised supported fields.'],
  READING_BATCH:['正在分批保存。','Saving a batch.'],READ:['本次读取已完成。','Read completed.'],

  SAVED:['已保存','Saved'],EMPTY:['未回传','Not received'],UNCHANGED:['无变化','No change'],FETCHING:['同步中','Syncing']
};
const discoveryLabels:Record<string,[string,string]>={
  EIGHT_SCOPE_DENIED:['部分设备未授予床侧读取权限。','Some devices did not grant permission to read their bed sides.'],
  EIGHT_SUBSCRIPTION_REQUIRED:['部分设备的床侧信息受账号订阅限制。','An account subscription limits access to bed-side information for some devices.'],
  EIGHT_FORBIDDEN_UNKNOWN:['部分设备拒绝提供床侧信息，原因未明确。','Some devices declined access to bed-side information without giving a reason.'],
};
export function eightSleep(status:HTMLElement,setup:HTMLElement,onSaveChanged:(connected?:boolean)=>void){
  const stateBox=dom('section'),actions=dom('section');status.append(stateBox);setup.append(actions);
  const docs=dom('details');docs.append(dom('summary',t('官方帮助','Official help')),
    button(t('厂商接入说明','Vendor connection guide'),()=>site('eight_help')));setup.append(docs);
  let choice:'official'|'personal'='personal';
  let previous='',checked='',year='',pending=false,state:EightState|undefined,timer:number|undefined;
  const side=(s:string)=>s==='left'?t('左侧','Left'):t('右侧','Right');
  async function run(op:string,args:Record<string,unknown>={}){
    if(pending)return;pending=true;
    try{const view=await action('EIGHT_'+op,args);if(view.eight_sleep&&stateBox.isConnected)draw(view.eight_sleep);}
    catch(e){if(stateBox.isConnected)error(String(e instanceof Error?e.message:e));}
    finally{pending=false;schedule();}
  }
  const message=dom('p');message.setAttribute('role','status');setup.prepend(message);
  function error(code:string){
    if(code.startsWith('CALLBACK_')&&!labels[code]){message.textContent=t('授权回传未完成，请重新连接并完成厂商确认。','The authorisation callback did not complete. Reconnect and finish vendor approval.');return;}
    message.textContent=t(...(labels[code]??['连接未完成，请重试。','Connection did not finish. Try again.']));}
  function draw(n:EightState){
    const newlyConnected=state?.connected!==n.connected;state=n;
    const signature=JSON.stringify(n);if(signature===previous)return;previous=signature;
    if(newlyConnected||(n.progress?.at&&checked!==n.progress.at)){checked=n.progress?.at??'';onSaveChanged(n.connected);}
    const key=(document.activeElement as HTMLElement|null)?.dataset.eightKey;
    stateBox.replaceChildren(dom('p',t('连接状态 · ','Connection · ')+(n.connected?t('已连接','Connected'):t('未连接','Not connected'))),
      dom('p',n.manual_acceptance || (n.connected&&n.route==='PERSONAL_COMPAT_V1')?t('同步方式 · 手动','Sync mode · Manual'):t('自动同步 · ','Automatic sync · ')+(n.enabled?t('已开启','On'):n.connected?t('已停止','Stopped'):t('未开启','Off'))));
    stateBox.append(connectionInfo('EIGHT_SLEEP',n.enabled?'active':n.connected?'stopped':'disconnected',
      t('睡眠和本人床侧的只读数据。','Read-only sleep and Pod data for your side.'),'Eight Sleep'));
    if(n.progress?.at)stateBox.append(dom('p',t('最近检查','Last check')+' · '+stamp(n.progress.at)));
    actions.replaceChildren();message.textContent='';
    if(n.identity_status==='ENGINEERING_FIXTURE')actions.append(dom('small',t('工程模拟接入','Simulated engineering connection')));
    if(n.error)error(n.error);
    else if(n.progress?.outcome)error(n.progress.outcome);
    const selectMethod=async(next:'official'|'personal')=>{
      choice=next;previous='';draw(n);
      if(next==='official' && n.login_ready && !n.connected && !n.running && !n.pending)await run('CONNECT');
    };
    if(n.diagnostic && !(n.personal_pending && n.diagnostic.stage==='DEVICE_DISCOVERY')){
      const d=n.diagnostic;let detail=[d.status&&String(d.status),d.oauth,d.provider].filter(Boolean).join(' · ');
      if(d.retry_at)detail+=' · '+t('可重试时间','Retry at')+' '+new Date(d.retry_at*1000).toLocaleString();
      if(detail)message.append(document.createTextNode(' '+detail));
    }
    if(n.auth_receipt){
      const a=n.auth_receipt;
      const outcome=a.outcome==='AUTHENTICATED'?t('已登录','Signed in'):t(...(labels[a.outcome]??[a.outcome,a.outcome]));
      actions.append(dom('p',[n.compat_fixture?t('模拟认证回执','Simulated sign-in receipt'):t('账号认证回执','Account sign-in receipt'),
        outcome,a.http_status?'HTTP '+a.http_status:'',a.oauth,a.provider,stamp(a.at),a.id].filter(Boolean).join(' · ')));
    }
    if(n.auth_receipt?.fields){
      const f=n.auth_receipt.fields;
      const field=(present:boolean,valid:boolean)=>valid?t('已通过','valid'):present?t('已返回，格式未通过','present, invalid'):t('未返回','absent');
      actions.append(dom('p',[
        t('账号主体','Account identifier')+' (userId) '+field(f.user_id_present,f.user_id_valid),
        'access_token '+field(f.access_token_present,f.access_token_valid),
        f.alternate_token_present?t('另有其他令牌字段','Alternate token field present'):'',
        f.refresh_token_present?t('返回了刷新令牌，本次未续期','Refresh token present (renewal untested)'):''
      ].filter(Boolean).join(' · ')));
    }
    if(n.verified_login){
      const id=n.verified_login;
      actions.append(dom('p',t('尚未读取设备或睡眠。继续后将核对账号时区和本人床侧。','No device or sleep data read. Continue to check your account time zone and bed side.')),
        button(t('查看本人设备与床侧','Check my devices and side'),()=>run('PERSONAL_DISCOVER',{id}),'primary'),
        button(t('取消','Cancel'),()=>run('CANCEL')));
      return;
    }
    if(n.personal_pending){
      const p=n.personal_pending;
      actions.append(dom('p',t('账号时区','Account time zone')+' · '+p.zone),
        dom('p',t('本人床侧','Your bed side')+' · '+(p.sides.map(side).join(' / ')||t('未确认，仅同步已核实归属的账号睡眠','Unconfirmed; only verified account sleep is available'))),
        ...[...new Set(p.discovery_reasons??[])].filter(key=>key in discoveryLabels).map(key=>dom('p',t(...discoveryLabels[key]))),
        dom('p',p.sides.length?t('允许手动读取本人近七天睡眠和已确认床侧的设备状态，保存到当前空间。可随时暂停或断开。','Allow manual reads of seven days of your sleep and device status for confirmed bed sides into this space. You can pause or disconnect at any time.'):
          t('允许将本人账号中归属明确的近七天睡眠保存到当前空间。可随时暂停或断开。','Allow manual reads of the last seven days of sleep attributed to your account into this space. You can pause or disconnect at any time.')),
        button(t('允许保存到本机','Allow local saving'),()=>run('PERSONAL_CONFIRM',{id:p.id}),'primary'),button(t('取消','Cancel'),()=>run('CANCEL')));
      return;
    }
    if(!n.connected&&!n.pending&&!n.running){
      const methods=dom('section');
      for(const [value,label] of [['personal',t('已有账号','Existing account')],['official',t('官方授权','Official authorisation')]] as const){
        const option=button(label,()=>selectMethod(value));option.setAttribute('aria-pressed',String(choice===value));methods.append(option);
      }
      actions.append(methods);
      function localProfileMessage(status: EightState['compat_profile_state']){
        switch(status){
          case 'MISSING': return t('当前空间尚未配置可用于已有账号登录的客户端。接入方完成本机配置后即可登录。','This space has no client configured for account sign-in. Your integrator can set it up on this Mac.');
          case 'INVALID': return t('当前空间的登录配置无法解析，请由接入方检查配置。','The sign-in profile for this space is invalid. Ask the integrator to check it.');
          default: return t('当前空间的登录配置暂时无法读取。请解锁后重新打开此页。','The sign-in settings for this space could not be read. Unlock it and reopen this page.');
        }
      }
      if(choice==='personal'){
        actions.append(dom('p',n.compat_fixture?t('隔离演练使用虚构账号和虚构设备，仅保存到本机演练空间。','This rehearsal uses a fictional account and device in the local exercise space.'):
          n.compat_ready?t('在本机输入邮箱和密码，只提交一次认证。随后丢弃密码；确认床侧和同步七天各由你启动。','Enter your email and password on this Mac for one sign-in attempt. The password is discarded. Bed-side discovery and seven-day sync each require your action.'):localProfileMessage(n.compat_profile_state)));
        if(n.compat_source)actions.append(dom('p',t('本机配置来源','Local profile source')+' · '+n.compat_source));
        if(n.can_install_profile && developerMode())actions.append(button(n.compat_source?t('更换本机兼容配置','Replace local client profile'):t('导入本机兼容配置','Import local client profile'),()=>run('PERSONAL_PROFILE')));
        if(!(n.manual_acceptance && n.auth_receipt)){
          const login=button(n.compat_fixture?t('打开虚构账号','Open test account'):t('登录已有账号','Sign in to existing account'),()=>run('PERSONAL_CONNECT'),'primary');
          login.disabled=!n.compat_ready;actions.append(login);
        }
        return;
      }
    }
    if(n.connected && n.route==='PERSONAL_COMPAT_V1'){
      actions.append(dom('p',t('按账号睡眠日和来源采样时间保存。设备状态单独读取。','Saves use the account sleep day and source sample time. Read device state separately.')));
      const task=(label:string,op:string,disabled:boolean)=>{const b=button(label,()=>run(op));b.disabled=disabled;actions.append(b);};
      task(t('手动同步近七天睡眠','Sync seven days of sleep'),'PERSONAL_SLEEP',!n.enabled||n.running);
      task(t('读取本人设备状态','Read my device state'),'PERSONAL_DEVICE',!n.enabled||n.running);
      for(const [name,p] of Object.entries(n.batches??{})){
        actions.append(dom('p',(name==='sleep'?t('睡眠','Sleep'):t('设备状态','Device state'))+' · '+p.next+' / '+p.total));
      }
      task(n.enabled?t('暂停','Pause'):t('恢复','Resume'),n.enabled?'STOP':'RESUME',false);
      task(t('断开连接','Disconnect'),'DISCONNECT',false);return;
    }
    if(n.connected){
      if(n.manual_acceptance){actions.append(button(t('手动同步','Sync now'),()=>run('SYNC')),button(t('断开连接','Disconnect'),()=>run('DISCONNECT')));return;}
      const busy=n.running;syncControls(stateBox,n.enabled,busy,()=>run('SYNC'),()=>run('STOP'),()=>run('RESUME'));
      stateBox.append(button(t('断开连接','Disconnect'),()=>run('DISCONNECT')));
      if(n.side)actions.append(dom('p',t('本人床侧','Your bed side')+' · '+side(n.side)+(n.zone?' · '+n.zone:'')));
      if(n.year)actions.append(dom('p',t('历史起始年份','History from')+' · '+n.year));
      if(n.enabled&&!busy){
        actions.append(recentRanges([7,14,30],days=>run('HISTORY',{days})));
        if(n.days)actions.append(dom('p',t('目标范围 · 最近 '+n.days+' 天','Selected range · Last '+n.days+' days')));
        if(n.progress?.covered_from)actions.append(dom('p',t('已核对至','Checked back to')+' · '+n.progress.covered_from));
        const form=historyStart('Eight Sleep',year,y=>run('HISTORY',{year:y}),s=>{year=s;});
        const input=form.querySelector('input')!;
        if(n.zone){
          try{input.max=new Intl.DateTimeFormat('en-US',{year:'numeric',timeZone:n.zone}).format(new Date());}
          catch{input.removeAttribute('max');} // The host validates the account's current year.
        }
        input.dataset.eightKey='year';actions.append(form);}
      const period=n.progress?.pending;if(period)actions.append(dom('p',t('本次读取区间','Sync window')+' · '+period.start+' – '+period.end));
    }else if(n.pending){
      actions.append(dom('p',t('厂商账号分配的床侧','Side assigned to this account')+' · '+side(n.pending.side)+' · '+n.pending.zone),
        button(n.manual_acceptance?t('确认本人床侧','Confirm my side'):t('确认本人床侧并同步','Confirm my side and sync'),()=>run('CONFIRM',{id:n.pending!.id}),'primary'),
        button(t('取消','Cancel'),()=>run('CANCEL')));
    }else if(n.running){const stages=[t('准备连接','Preparing connection'),t('准备本机回调','Preparing local callback'),t('核对应用设置','Checking app settings'),t('打开浏览器','Opening browser'),t('等待授权','Awaiting authorisation'),t('核对授权回传','Checking authorisation'),t('核对本人床侧','Checking your bed side')];actions.append(dom('p',n.route==='PERSONAL_COMPAT_V1'?t('正在核对个人账号与设备归属','Checking your account and device ownership'):stages[n.login_stage??0]),button(t('取消','Cancel'),()=>run('CANCEL')));}
    else if(!n.login_ready){actions.append(dom('p',t(...labels[n.identity_status&&['UNCONFIGURED','DCR_REDIRECT_REJECTED','INVALID_CONFIGURATION'].includes(n.identity_status)?n.identity_status:'EIGHT_APP_SETUP_REQUIRED'])));}
    else{actions.append(dom('p',n.manual_acceptance?t('在 Eight Sleep 授权只读访问，确认床侧后可手动同步。','Authorise read access in Eight Sleep. After confirming your side, you can start a manual sync.'):t('在 Eight Sleep 登录并同意只读访问。确认本人床侧后，最近七天的数据将保存到这台 Mac。','Sign in with Eight Sleep for read-only access. Confirm your side to save the last seven days on this Mac.')),
      button(t('前往 Eight Sleep 登录','Sign in with Eight Sleep'),()=>run('CONNECT'),'primary'));}
    if(key==='year')actions.querySelector<HTMLElement>('[data-eight-key="year"]')?.focus({preventScroll:true});
  }
  function schedule(){window.clearTimeout(timer);if(stateBox.isConnected)timer=window.setTimeout(()=>void read(),state?.running?300:2500);}
  async function read(){
    const present=()=>stateBox.isConnected;
    try{const v=await passiveRead('EIGHT_STATE',{},present,()=>free()&&!pending);if(present()&&v?.eight_sleep)draw(v.eight_sleep);}
    catch(e){if(present())error(String(e instanceof Error?e.message:e));}schedule();
  }
  void read();
}

