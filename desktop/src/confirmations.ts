import {msg, english, text} from './i18n.js';
import type {Snapshot} from './contract.js';
import {connectionProviderName, fileReceiptSettled, fileReceiptState, fileReceiptText, ouraProfileLabel} from './receipt_view.js';
import type {FileReceiptState} from './receipt_view.js';

type ActiveReview = NonNullable<Snapshot['review']>;
type ReviewNotice = {
  review: Pick<ActiveReview, 'challenge' | 'request' | 'operation'>;
  outcome: 'expired' | 'rejected' | 'unknown';
  querying: boolean;
  acceptedQuery?: number;
  receipt?: FileReceiptState;
};

/** A failed reply belongs to its challenge. A later snapshot may describe a different save. */
export class ReviewDelivery {
 private readonly notices = new Map<string, ReviewNotice>();
 private rendered = '';
 private queryClock = 0;

 get readEpoch() { return this.queryClock; }

 remembers(challenge: string) { return this.notices.has(challenge); }

 failed(review: ActiveReview, error: unknown) {
  const code = error instanceof Error ? error.message : error;
  const outcome = code === 'REVIEW_EXPIRED' ? 'expired' :
   ['INVALID_DECISION', 'BINDING_MISMATCH', 'INVALID_DATE'].includes(String(code)) ? 'rejected' : 'unknown';
  const {challenge, request, operation} = review;
  this.notices.set(challenge, {review: {challenge, request, operation}, outcome, querying: false});
 }

 newChallenge(challenge: string) {
  for (const [key, n] of this.notices) {
   if (key !== challenge && (n.outcome !== 'unknown' || fileReceiptSettled(n.receipt))) this.notices.delete(key);
  }
 }

 observe(snapshot: Snapshot, readEpoch: number) {
  if (snapshot.busy || snapshot.review) return;
  const found = snapshot.state?.report_receipt;
  for (const n of this.notices.values()) {
   // A poll already in flight when the read was accepted cannot settle that read.
   if (n.acceptedQuery === undefined || n.acceptedQuery > readEpoch) continue;
   if (snapshot.error) n.receipt = 'UNKNOWN';
   else if (found?.request === n.review.request) n.receipt = fileReceiptState(found.state);
   else continue;
   n.acceptedQuery = undefined;
  }
 }

 private knownId(n: ReviewNotice) { return /^[0-9a-f]{32}$/.test(n.review.request); }

 text() {
  return Array.from(this.notices.values(), n => {
   if (n.outcome === 'expired') return msg('review.reply.expired');
   if (n.outcome === 'rejected') return msg('review.reply.rejected');
   if (!this.knownId(n)) return msg('review.reply.unknown_no_id');
   if (n.receipt) return fileReceiptText(n.review.request, n.receipt);
   return msg(n.review.operation === 'FILE_SAVE' ? 'review.reply.unknown_save' : 'review.reply.unknown',
              {request:n.review.request});
  }).join(' ');
 }

 controls(snapshot: Snapshot|null, lookup: (id:string)=>Promise<void>) {
  const host = document.querySelector<HTMLElement>('#review-followup');
  if (!host) return;
  const entries = [...this.notices.values()].filter(n => n.outcome === 'unknown' && !fileReceiptSettled(n.receipt) &&
    n.review.operation === 'FILE_SAVE' && this.knownId(n));
  const unavailable = !!snapshot?.busy || !!snapshot?.review || !snapshot?.file_imports;
  const key = JSON.stringify([entries.map(n => [n.review.challenge, n.querying]), unavailable]);
  if (this.rendered === key) return;
  this.rendered = key;
  host.replaceChildren();
  for (const n of entries) {
   const button = document.createElement('button');
   button.type = 'button';
   button.textContent = msg('review.reply.lookup', {request:n.review.request});
   button.disabled = unavailable || n.querying;
   button.onclick = async () => {
    if (n.querying || fileReceiptSettled(n.receipt)) return;
    n.querying = true;
    n.acceptedQuery = undefined;
    button.disabled = true;
    try {
     await lookup(n.review.request);
     n.acceptedQuery = ++this.queryClock;
    } catch {
     n.receipt = 'UNKNOWN';
    } finally {
     n.querying = false;
     this.rendered = '';
    }
   };
   host.append(button);
  }
 }
}
// Native Prepared.summary supplies this payload only after signature and policy validation.
interface InstallationSummary {
 release: {format:string;auth_origin:string;new_access_enabled:boolean;app_policy:{app:{
  app_id:string;providers:{id:string;status:string;scopes:string[]}[]
 }}};
 oura_api_profile?:{issuer:string;authorize:string;token:string;scope:string}|null;
 local_callbacks:Record<string,string>;
}

function installationPreviewText({release,local_callbacks,oura_api_profile}:InstallationSummary):string {
 const app=release.app_policy.app;
 const lines=[msg("installation.app", {app: app.app_id})];
 const profile=ouraProfileLabel(release.format);
 if(release.format==='PTDS-CONNECT-RELEASE/4'||profile){
  if(profile){
   if(!oura_api_profile)throw new Error('MISSING_VERIFIED_PROFILE');
   lines.push(msg("installation.endpoints", {profile: profile, issuer: oura_api_profile.issuer, authorization: oura_api_profile.authorize, token: oura_api_profile.token}));
  }
  lines.push(msg("connect.direct.connection.on.this.device.account.connection"));
  for(const provider of app.providers){
   const name=connectionProviderName(provider.id);
   if(provider.status==='UNCONFIGURED'){
    lines.push(msg("installation.provider.unconfigured", {provider: name}));
   }else{
    const callback=local_callbacks[provider.id];
    if(!callback)throw new Error('MISSING_VERIFIED_CALLBACK');
    lines.push(msg("installation.provider.scope", {provider: name, scope: (provider.id==='OURA' && oura_api_profile ? oura_api_profile.scope : provider.scopes.join(english?', ':'、')), callback: callback}));
   }
  }
 }else if(['PTDS-CONNECT-RELEASE/7-WHOOP-BROKER-SLEEP-1','PTDS-CONNECT-RELEASE/8-WHOOP-STANDING-1'].includes(release.format)){
  const callback=local_callbacks.WHOOP;
  if(!callback)throw new Error('MISSING_VERIFIED_CALLBACK');
  lines.push(msg("installation.service",{origin:release.auth_origin}),
   msg("installation.provider.scope",{provider:'WHOOP',scope:app.providers[0].scopes.join(', '),callback}),
   release.format==='PTDS-CONNECT-RELEASE/8-WHOOP-STANDING-1'?msg('whoop.install.standing'):english?'Review scored sleep and save it to this device. Includes main sleep and naps. Export and backup are off.':'在本机核对并保存已评分的主睡眠和小睡。导出和备份关闭。');
 }else if(release.format==='PTDS-CONNECT-RELEASE/3'||release.format==='PTDS-CONNECT-RELEASE/2'){
  lines.push(msg("installation.service", {origin: release.auth_origin}));
  if(release.format==='PTDS-CONNECT-RELEASE/3'){
   lines.push(msg("installation.account.scope", {scope: app.providers[0].scopes.join(english?', ':'、')}));
  }else{
   lines.push(msg("connect.oura.daily.steps.and.sleep.duration.per"));
  }
 }else{
  throw new Error('UNSUPPORTED_RELEASE_PREVIEW');
 }
 if(!['PTDS-CONNECT-RELEASE/2','PTDS-CONNECT-RELEASE/7-WHOOP-BROKER-SLEEP-1','PTDS-CONNECT-RELEASE/8-WHOOP-STANDING-1'].includes(release.format))lines.push(msg("connect.health.reads.saving.and.data.portability.are"));
 lines.push(msg("installation.new.access", {permission: release.new_access_enabled?msg("connect.available.with.your.authorization"):msg("connect.off")}),
  msg("connect.check.the.app.and.provider.terms.installing"));
 return lines.join(' ');
}

export function renderConfirmation(review: HTMLElement, r: Snapshot['review'], engineering: boolean,
  respond: (decision: string, value: string | undefined, original: NonNullable<Snapshot['review']>) => Promise<void>) {
 review.replaceChildren();
 review.onkeydown=null;
 if(r?.operation==='INPUT_COMPLETED_DAY'){const title=document.createElement('h3');title.textContent=msg("ui.choose.the.most.recently.completed.vendor.date");const hint=document.createElement('p');hint.textContent=msg("ui.choose.a.completed.day.on.the.vendor");const input=document.createElement('input');input.type='date';input.required=true;input.id='completed-day';input.setAttribute('aria-label',msg("ui.completed.vendor.date"));const ok=document.createElement('button');ok.textContent=msg("ui.confirm.date.and.continue");ok.onclick=()=>{if(!input.value||!input.reportValidity()){hint.textContent=msg("connect.enter.the.full.year.month.and.day");input.focus();return}void respond('approve',input.value,r)};const no=document.createElement('button');no.textContent=msg("ui.cancel.this.check");no.onclick=()=>respond('decline',undefined,r);review.append(title,hint,input,ok,no);}
 else if(r){const title=document.createElement('h3');title.textContent=r.operation==='INSTALL_CONFIGURATION'?msg("review.signed_base"):r.operation==='GRANT_START'?msg("ui.confirm.save"):r.operation==='PROVIDER_CHECK'?msg("ui.confirm.check"):r.operation==='CREATE_SPACE'?msg("ui.create.encrypted.local.space"):msg("ui.confirm.this.action");const detail=document.createElement('p');detail.textContent=r.operation==='GRANT_START'?msg("ui.check.the.source.and.the.scope.of"):r.operation==='PROVIDER_CHECK'?(engineering?msg("connect.check.the.fictional.response.against.this.scope"):msg("connect.check.the.authorized.source.response.against.this")):(engineering?msg("ui.this.action.uses.fictional.data.in.the"):msg("connect.this.action.applies.to.the.selected.local"));
 const summary=(r.summary??{}) as Record<string,unknown>;const scope=(summary.scope??summary) as Record<string,unknown>;const w=(scope.window??(scope.plan as Record<string,unknown>|undefined)?.window) as Record<string,string>|undefined;
 const whoop=scope.format==='PTDS-WHOOP-STANDING-CONTROL/1';
 const standing=(whoop||scope.format==='PTDS-OURA-STANDING/1'||scope.format==='PTDS-OURA-STANDING-CONTROL/2'||scope.format==='PTDS-OURA-STANDING-CONTROL/3');
 if(whoop){title.textContent=scope.enabled?msg("whoop.start.title"):msg("whoop.stop.title");detail.textContent=scope.enabled?msg("whoop.start.detail",{zone:String(scope.vendor_zone)}):msg("whoop.stop.detail");}
 else if(standing){title.textContent=scope.enabled?msg("review.sync_start"):msg("review.sync_stop");detail.textContent=scope.enabled?(scope.vendor_zone?msg("connect.confirm.that")+String(scope.vendor_zone)+msg("connect.is.the.time.zone.for.dates.on"):scope.format==='PTDS-OURA-STANDING-CONTROL/2'?msg("connect.every.five.minutes.read.daily.steps.and"):msg("connect.every.five.minutes.check.steps.and.sleep")):msg("connect.stop.new.requests.and.block.in.flight");}
 if(scope.purpose==='FOREGROUND_SLEEP'&&scope.provider==='WHOOP'&&['GRANT_PAUSE','GRANT_RESUME'].includes(r.operation)){
  const pause=r.operation==='GRANT_PAUSE';
  title.textContent=pause?(english?'Pause WHOOP sync':'暂停 WHOOP 同步'):(english?'Resume WHOOP sync':'恢复 WHOOP 同步');
  detail.textContent=pause?(english?'Stop new sleep reads and discard pending results. Your connection and saved history are kept.':'停止新的睡眠读取并拒绝在途结果。保留连接及已存历史。'):(english?'You can check sleep again. Review the next save separately.':'恢复后可以再次检查睡眠，每次保存仍须单独确认。');
 }
 if(r.operation==='RESTORE'){
  title.textContent=msg('review.restore.title');
  detail.textContent=msg('review.restore.scope');
  const target=summary.target??scope.target;
  if(typeof target==='string')detail.append(' ',msg('review.restore.target'),' · ',target);
 }
 if(r.operation==='CORRECT'||r.operation==='RETRACT'){
  title.textContent=r.operation==='CORRECT'?msg("ui.confirm.examination.correction"):msg("ui.confirm.examination.retraction");
  detail.textContent=r.operation==='CORRECT'?msg("ui.save.a.new.revision.and.update.the"):msg("ui.remove.this.result.from.the.analysis.its");
 }
 if(r.operation==='OFFICIAL_FILE_SAVE'){title.textContent=msg("review.official_export");detail.textContent=msg("connect.save.the.entire.selected.csv.on.this")+String(summary.steps)+msg("connect.sleep.episodes")+String(summary.segments)+msg("connect.other.columns.are.kept.in.the.original");}
 if(r.operation==='FILE_SAVE'){title.textContent=msg("ui.save.this.file.locally");detail.textContent=msg(Number(summary.rows)===1?'file.confirm.one':'file.confirm.many',{count:Number(summary.rows)})}
 if(r.operation==='END_CONNECTION_ATTEMPT'){title.textContent=msg("review.end_unknown");detail.textContent=connectionProviderName(summary.provider)+msg("connect.the.provider.outcome.is.still.unknown.the");}
 if(r.operation==='REPLACE_APPLICATION_CREDENTIAL'){title.textContent=msg("review.replace_credentials");detail.textContent=connectionProviderName(summary.provider)+ (english?' · Client ID: ':' · Client ID：') +String(summary.client_id)+msg("connect.only.this.app.credential.on.this.device");}
 if(w){
  if(r.operation==='GRANT_START'||r.operation==='PROVIDER_CHECK'){
   if(r.provider==='OURA')title.textContent=msg(r.operation==='GRANT_START'?'review.save_scope':'review.check_scope');
   if(r.provider==='WHOOP')title.textContent=msg(r.operation==='GRANT_START'?'review.whoop_save':'review.whoop_check');
  }
  const fields=r.provider==='WHOOP'
   ?msg("ui.sleep.duration.per.episode.sleep.collection")
   :r.provider==='OURA'?msg("ui.daily.steps.and.sleep.duration.per.episode")
   :msg("ui.check.the.source.for.this.request");
  const window=w.start_day+msg("ui.to")+w.end_day;
  const operation=r.operation==='GRANT_START'
   ?msg("ui.the.app.will.fetch.and.validate.this")
   :msg("ui.this.check.does.not.save.records.or");
  detail.textContent=[connectionProviderName(r.provider),window,fields,operation].join(' · ');
 }
 if(r.operation==='INSTALL_CONFIGURATION')detail.textContent=installationPreviewText(summary as unknown as InstallationSummary);
 if(r.operation==='WHOOP_LOCAL_BIND'){
  title.textContent=english?'Prepare a binding for wtest':'准备 wtest 本机绑定文件';
  detail.textContent=english?'Create or reuse a proof key for WHOOP on this Mac. Only its public key and space identifiers go into the administrator file.':'为这台 Mac 创建或沿用 WHOOP 专用证明密钥。交给管理员的文件只含公钥及空间绑定标识。';
 }
 if(r.operation==='WHOOP_LOCAL_UPGRADE'){
  title.textContent=english?'Add WHOOP to this encrypted data space':'在此密态数据空间添加 WHOOP';
  detail.textContent=english?'PTDS will update this space to save WHOOP data. Existing connections and records are retained. Use a compatible version of PTDS to reopen it.':'PTDS 将更新此空间以保存 WHOOP 数据。现有连接和记录会保留。更新后请用兼容的 PTDS 版本打开。';
 }
 if(r.operation==='WHOOP_LOCAL_INSTALL'){
  title.textContent=english?'Install local WHOOP settings':'安装 WHOOP 本机补充件';
  detail.textContent=(english?'wtest · Sleep and cycles, with renewal. Return to this Mac at ':'wtest · 睡眠、生理周期及续期。授权返回本机 ')+String(summary.redirect_uri)+(english?'. Installing these settings keeps your Oura connection and does not start syncing.':'。安装保留原 Oura 连接；同步需另行开启。');
 }
 if(r.operation==='HEALTH7_BINDINGS'){
  title.textContent=msg("review.collect_bindings");
  detail.textContent=msg("connect.check.this.installation.original.space.subject.branch");
 }
 if(r.operation==='HEALTH7_UPGRADE'){
  title.textContent=msg("review.upgrade_space");detail.textContent=msg("connect.upgrade.the.original.database.from.schema.8");
 }
 if(r.operation==='HEALTH7_ERASE'){
  title.textContent=msg("review.delete_history");detail.textContent=msg("connect.oura.connection")+String(scope.connection)+msg("connect.includes.all.its.windows.versions.and.source");
 }
 if(r.operation==='HEALTH7_INSTALL'||r.operation==='HEALTH7_WITHDRAW'){
  title.textContent=r.operation==='HEALTH7_INSTALL'?msg("connect.review.seven.day.health.permission"):msg("review.withdraw_permission");
  const g=JSON.parse(String(scope.grant_file)).grant as Record<string,unknown>;
  const until=new Date(Number(g.expires_unix)*1000);
  const term=Number.isNaN(until.valueOf())?'':(msg("connect.access.ends.at")+until.toLocaleString(english?'en-US':'zh-CN',{timeZoneName:'shortOffset'})+msg("connect.new.access.stops.then"));
  detail.textContent=msg("supplement.scope", {revision: String(scope.control_revision), origin: String(g.resource_origin)})+(r.operation==='HEALTH7_INSTALL'?msg("connect.installation.does.not.access.health.data.checking"):msg("connect.stop.new.health.processing.now.saved.history"))+(String((g.rights as Record<string,unknown>)?.check_basis).startsWith('E-OS/HEALTH7-CHECK/1:')?msg("connect.this.permission.allows.one.check.saving.and"):'')+term+msg("connect.export.backup.restore.ai.and.background.sync");
  if(g.format==='PTDS-OURA-STANDING-MINIMAL/1'){
   title.textContent=r.operation==='HEALTH7_INSTALL'?msg("review.install_supplement"):msg("review.withdraw_permission");
   if(r.operation==='HEALTH7_INSTALL'){
    detail.textContent=msg("connect.e.os.local.node.original.moi.connection")+term;
   }else{
    const connection=(g.standing as {connection_id?:unknown}|undefined)?.connection_id;
    const identity=typeof connection==='string' && /^[0-9a-f]{32}$/.test(connection)
     ? msg('review.withdraw.connection',{connection}) : msg('review.withdraw.current');
    detail.textContent=[identity,msg('review.withdraw.effects'),msg('review.withdraw.receipt',{request:r.request})].join(' ');
   }
  }
 }

 if(standing && !whoop && scope.enabled && !english){
  const parts=(detail.textContent??'').split(/(「后台」|「退出」)/u);
  detail.replaceChildren(...parts.map((part,index)=>{
   if(index%2===0)return document.createTextNode(part);
   const label=document.createElement('span');
   label.className='confirmation-action-name';label.textContent=part;
   return label;
  }));
 }
 if(r.operation==='SOMA_PAIR'){
   title.textContent=english?'Pair this band on iPhone':'在 iPhone 上配对这只腕带';
   detail.textContent=(english?'Selected band':'所选腕带')+' · '+String(summary.unit);
 }
 if(r.operation==='GRANT_START' && (r.provider==='SOMA'||r.provider==='GARMIN')){
   title.textContent=r.provider==='SOMA'?(english?'Allow sending to this Mac':'允许发送到这台 Mac'):(english?'Authorise Garmin delivery':'授权 Garmin 投递');
   detail.textContent=r.provider==='SOMA'?(english?'Allow the paired band to send readings to this Mac.':'允许已配对的腕带将测量发送到这台 Mac。'):(english?'Allow this rehearsal project to send daily summaries to this Mac.':'允许此演练项目把日摘要发送到这台 Mac。');
 }
 const single=summary.single as {start_day:string;end_day:string;zone:string}|undefined;
 let personalAction='';
 if(single){
   const dates=single.start_day+' – '+single.end_day+' · '+single.zone;
   const rehearsal=engineering?text('合成演练。','Synthetic rehearsal. '):'';
   if(r.operation==='OFFICIAL_FILE_SAVE'){
     title.textContent=text('确认保存我的 Oura 官方文件','Save my Oura official file');
     detail.textContent=rehearsal+dates+text(
       '。整份原件共 '+summary.rows+' 行，将一并保留。步数 '+summary.steps+' 条，非小睡片段 '+summary.segments+' 段，小睡 '+summary.naps+' 段。日汇总 '+summary.summaries+' 条只保留在原件中，不算主睡。请确认整份文件只含本人资料。保存原号 ',
       '. All '+summary.rows+' rows will be kept. Steps: '+summary.steps+'. Non-nap episodes: '+summary.segments+'. Naps: '+summary.naps+'. Daily totals kept only in the original: '+summary.summaries+'. Daily totals do not count as main sleep. Confirm that the entire file is yours. Save number ')+r.request;
     personalAction=text('确认是本人并保存','Confirm mine and save');
   }else if(r.provider==='WHOOP' && (r.operation==='PROVIDER_CHECK'||r.operation==='GRANT_START')){
     const save=r.operation==='GRANT_START';
     title.textContent=save?text('保存我的 WHOOP 睡眠','Save my WHOOP sleep'):text('检查我的 WHOOP 睡眠','Check my WHOOP sleep');
     detail.textContent=rehearsal+dates+text('。请确认连接的账号属于本人。','. Confirm that this is your account. ')+
       (save?text('确认后将再次只读相同时段的睡眠，核验后一次保存在本机。','Read sleep for the same period again and verify it before saving one batch locally.'):
         text('本次只读睡眠，检查不保存健康记录，也不授予保存许可。','This read checks sleep only. It saves no health records and grants no save permission.'))+
       text('不会开启自动同步。',' No automatic sync will start.');
     personalAction=save?text('确认是本人并保存','Confirm mine and save'):text('确认是本人并检查','Confirm mine and check');
   }
 }
 if(engineering && summary.offline_sleep_sample===true){
   const file=r.operation==='SYNTHETIC_SLEEP_FILE',check=r.operation==='PROVIDER_CHECK';
   title.textContent=file?text('保存 Oura 合成文件','Save Oura sample'):
     check?text('检查 WHOOP 合成睡眠','Check WHOOP sample'):text('保存 WHOOP 合成睡眠','Save WHOOP sample');
   const range=summary.selection as {from:string;until:string;zone:string}|undefined;
   const scope=(single?single.start_day+' — '+single.end_day+' · '+single.zone:
     range?range.from+' — '+range.until+' · '+range.zone:'')+' · ';
   detail.textContent=scope+(file?
     text('整份保存 '+summary.rows+' 行，含主睡 '+summary.segments+' 段、小睡 '+summary.naps+' 段。','Keep all '+summary.rows+' rows with '+summary.segments+' main sleeps and '+summary.naps+' nap. '):
     text('仅使用两页离线响应。','Two offline response pages only. '))+
     (file?text('本次文件请求号 ','File request ')+r.request+
        text('。保存成功后可按此号查回。',' · Use this number after a successful save.'):
      check?text('只检查，不保存。检查请求号 ','Check only. No data saved. Check request ')+r.request:
        text('确认后才会生成保存请求号。请用保存回执中的号码查回。',
          'The save request ID is generated after confirmation. Look it up using the number on the save receipt.'));
   personalAction=check?text('确认检查','Confirm check'):text('确认保存','Confirm save');
 }
 const ok=document.createElement('button');ok.className='primary';ok.textContent=(r.operation==='GRANT_START' && (r.provider==='SOMA'||r.provider==='GARMIN'))?msg("ui.confirm"):standing?(scope.enabled?msg("connect.start.sync"):msg("connect.stop.sync")):r.operation==='GRANT_START'?msg("ui.confirm.and.save"):msg("ui.confirm");if(personalAction)ok.textContent=personalAction;ok.onclick=()=>respond('approve',undefined,r);const no=document.createElement('button');no.textContent=msg("ui.cancel");no.onclick=()=>respond('decline',undefined,r);review.append(title,detail,ok,no);}
 if (r) openConfirmation(review, () => { void respond('decline', undefined, r); });
 else closeConfirmation(review);
}

// Both renderers use the WebKit modal top layer. Outside clicks are inert.
// A native cancellation request must pass through the same bound challenge.
export function openConfirmation(host: HTMLElement, decline: () => void) {
 const dialog = host as HTMLDialogElement;
 const heading = dialog.querySelector('h3');
 if (heading) heading.id = 'review-title';
 dialog.setAttribute('aria-labelledby', 'review-title');
 dialog.setAttribute('aria-modal', 'true');
 dialog.oncancel = event => { event.preventDefault(); decline(); };
 if (!dialog.open) dialog.showModal();
 const controls = Array.from(dialog.querySelectorAll<HTMLElement>('input,button'));
 (dialog.querySelector<HTMLInputElement>('input') ?? controls.at(-1))?.focus({preventScroll: true});
 dialog.scrollTop = 0;
 dialog.onkeydown = event => {
   if (event.key === 'Escape') { event.preventDefault(); decline(); return; }
   if (event.key !== 'Tab') return;
   const first = controls[0], last = controls.at(-1);
   if (event.shiftKey && document.activeElement === first) {
     event.preventDefault(); last?.focus();
   } else if (!event.shiftKey && document.activeElement === last) {
     event.preventDefault(); first?.focus();
   }
 };
}

export function closeConfirmation(host: HTMLElement) {
 const dialog = host as HTMLDialogElement;
 if (dialog.open) dialog.close();
 dialog.oncancel = null;
 dialog.onkeydown = null;
 dialog.replaceChildren();
}
