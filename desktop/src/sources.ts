import {msg, english, text} from './i18n.js';
import type {Snapshot} from './contract.js';
import {errors, errorMessage, invalidHealthValue} from './contract.js';
import {localEventTime} from './receipt_view.js';
export class SourceCards {
 constructor(private snapshot: () => Snapshot | null,
             private action: (action:string, query?:Record<string,unknown>)=>Promise<void>,
             private actionDisabled: (action:string)=>boolean,
             private openAssets: (type:'observation'|'request',id:string,revision?:string)=>void) {}
 private get latest(){return this.snapshot()}
 renderDevicePicker(){
  const panel=document.querySelector<HTMLElement>('#device-picker');
  if(!panel)return;
  const brandChoices=[['OURA','Oura'],['WHOOP','WHOOP'],['GARMIN',msg("connect.garmin")],['SOMA','Soma Loop']] as const;
  let toggle=panel.querySelector<HTMLButtonElement>('#device-picker-toggle');
  let choices=panel.querySelector<HTMLElement>('#device-choices');
  if(!toggle||!choices){
   const button=document.createElement('button');button.id='device-picker-toggle';button.textContent=msg("ui.add.device");
   const group=document.createElement('section');group.id='device-choices';group.hidden=true;
   group.setAttribute('aria-label',msg("ui.select.a.device"));button.setAttribute('aria-controls',group.id);
   button.setAttribute('aria-expanded','false');
   button.onclick=()=>{group.hidden=!group.hidden;button.setAttribute('aria-expanded',String(!group.hidden))};
   for(const [id,name] of brandChoices){
    const choice=document.createElement('button');choice.id='choose-'+id;choice.textContent=name;group.append(choice);
   }
   panel.append(button,group);toggle=button;choices=group;
  }
  const state=this.latest?.state;
  for(const [id,name] of brandChoices){
   const choice=choices.querySelector<HTMLButtonElement>('#choose-'+id)!;
   const provider=id==='OURA'||id==='WHOOP'?state?.providers?.[id]:undefined;
   const sleep=id==='WHOOP' && !provider && state?.allowed_actions?.includes('WHOOP_SAVES');
   const connected=sleep?!!state?.whoop_sleep?.connected:provider?.connected===true;
   const destination=document.querySelector<HTMLElement>('#direct-providers')?.querySelector<HTMLElement>('[data-provider="'+id+'"]');
   const action=sleep?'AUTHORIZE_WHOOP':'CONNECT_'+id;
   const canConnect=(sleep||provider?.configured===true)&&!this.actionDisabled(action);
   choice.disabled=!(connected&&(destination||sleep))&&!canConnect;
   const suffix=connected?msg("ui.view.connection"):canConnect?msg("ui.connect"):provider?.configured?msg("ui.unavailable"):id==='GARMIN'?msg("ui.push.setup.pending"):id==='SOMA'?msg("ui.pairing.pending"):msg("ui.setup.required");
   choice.textContent=name+' · '+suffix;
   choice.onclick=()=>{
    if(choice.disabled)return;
    choices.hidden=true;toggle.setAttribute('aria-expanded','false');
    if(destination){destination.tabIndex=-1;destination.focus()}
    if(!connected&&!this.actionDisabled(action))return this.action(action);
   };
  }
  this.renderWhoopSleep(panel);
 }
 private whoopViewKey='';
 private renderWhoopSleep(panel:HTMLElement){
  const state=this.latest?.state, actions=state?.allowed_actions??[];
  if(!actions.includes('WHOOP_SAVES'))return;
  let card=panel.querySelector<HTMLElement>('#whoop-sleep-card');
  if(!card){card=document.createElement('section');card.id='whoop-sleep-card';card.className='card';panel.append(card);this.whoopViewKey='';}
  const info=state?.whoop_sleep;
  const key=JSON.stringify([info,actions,this.latest?.busy,this.latest?.error,!!this.latest?.review]);
  if(key===this.whoopViewKey)return;
  this.whoopViewKey=key;card.replaceChildren();
  const title=document.createElement('h3');title.textContent='WHOOP';card.append(title);
  const line=(v:string)=>{const p=document.createElement('p');p.textContent=v;card!.append(p)};
  const btn=(label:string,action:string,q?:Record<string,unknown>)=>{
   const b=document.createElement('button');b.textContent=label;b.disabled=this.actionDisabled(action);
   b.onclick=()=>this.action(action,q);card!.append(b);
  };
  line(info?.connected?msg("ui.connected"):msg("ui.not.connected"));
  if(info?.connected){
   btn(msg("review.whoop_check"),'WHOOP_SLEEP_CHECK');
   btn(msg("review.whoop_save"),'WHOOP_SLEEP_SAVE');
  }
  btn(msg("ui.look.up.whoop.saves"),'WHOOP_SAVES');
  if(!info?.receipts.length){
   line(msg("ui.no.whoop.sleep.has.been.saved.locally"));
  }
  for(const r of info?.receipts??[]){
   line(r.source+' · '+r.state+' · '+r.request+' · '+localEventTime(r.committed_at));
   const b=document.createElement('button');b.textContent=msg("ui.view.records.from.this.save")+' · '+String(r.count);
   b.onclick=()=>this.openAssets('request',r.request);card.append(b);
   btn(msg("ui.look.up.this.receipt"),'WHOOP_RECEIPT',{request:r.request});
  }
 }
 renderProviders(){
  const panel=document.querySelector<HTMLElement>('#direct-providers');
  const legacy=document.querySelector<HTMLElement>('#single-provider');
  if(!panel||!legacy)return;
  const providers=this.latest?.state?.providers;
  panel.hidden=!providers;legacy.hidden=!!providers;
  if(!providers)return;
  for(const id of ['OURA','WHOOP'] as const){
   const info=providers[id];
   const name=id==='OURA'?'Oura':'WHOOP';
   let card=panel.querySelector<HTMLElement>('[data-provider="'+id+'"]');
   if(!card){
    card=document.createElement('section');card.className='card';card.dataset.provider=id;
    const title=document.createElement('h3');title.textContent=name;card.append(title,document.createElement('p'));
    for(const [action,label] of [['CONNECT',text(msg("connect.connect")+name,'Connect '+name)],['QUERY',text(msg("connect.look.up")+name+msg("connect.authorization"),'Look up '+name+' authorization')],['REFRESH',text(msg("connect.refresh")+name+msg("connect.authorization.2"),'Refresh '+name+' authorization')],['DISCONNECT',text(msg("connect.disconnect")+name+msg("connect.connection"),'Disconnect '+name)],['END',text(msg("connect.end")+name+msg("connect.unresolved.attempt"),'End the unresolved '+name+' attempt')],['CREDENTIAL',text(msg("connect.update")+name+msg("connect.app.credential"),'Update '+name+' app credentials')]]){
     const button=document.createElement('button');button.textContent=label;button.dataset.action=action+'_'+id;
     button.onclick=()=>this.action(action+'_'+id);card.append(button);
    }
    panel.append(card);
   }
   const pending=info && ['PENDING','DELIVERY_UNKNOWN','ACK_PENDING','REQUEST_STATUS_UNKNOWN'].includes(info.state);
   card.querySelector('p')!.textContent=pending?msg("ui.look.up.this.authorization.request"):info?.connected?name+(id==='OURA'&&this.latest?.state?.health7?.installed?.operation==='HEALTH7_INSTALL'?msg("ui.connected.health.access.follows.your.installed.permissions"):msg("ui.connected.health.checks.and.saves.are.off")):(info?.state==='FAILED'?msg("ui.authorization.did.not.finish.you.can.reconnect"):info?.configured===false?msg("ui.waiting.for.provider.app.registration"):msg("ui.not.authorized"));
   if(id==='OURA'&&info?.connected&&this.latest?.state?.health7?.installed?.standing&&this.latest.state.health7.installed.operation==='HEALTH7_INSTALL'){
    card.querySelector('p')!.textContent=this.latest.state.standing?.enabled?msg("ui.oura.connected.sync.is.on"):msg("ui.oura.connected.sync.is.stopped.choose.start");
   }
   let saved=card.querySelector<HTMLElement>('#source-save-'+id);
   if(!saved){saved=document.createElement('div');saved.id='source-save-'+id;card.append(saved)}
   const sync=this.latest?.state?.standing;
   const standing=id===(sync?.provider??'OURA')?sync:undefined;
   saved.textContent=standing?.save_request?msg("ui.last.successful.save")+localEventTime(standing.committed_at):
    standing?msg("ui.no.sync.save.receipt.yet"):info?.connected?msg("ui.no.local.save.receipt.yet"):'';
   if(standing?.changes_deferred)saved.textContent+=msg("ui.new.records.saved.provider.corrections.are.pending");
   if(standing?.last_poll)saved.textContent+=msg("ui.last.sync")+localEventTime(standing.last_poll_at)+msg("ui.space")+
    (standing.last_poll==='COMMITTED'?msg("ui.saved"):standing.last_poll==='UNCHANGED'?msg("ui.no.changes"):errorMessage(standing.last_poll));
   card.querySelectorAll<HTMLButtonElement>('button').forEach(control=>{
    control.hidden=!(this.latest?.state?.allowed_actions??[]).includes(control.dataset.action??'');
   });
  }
 }
 renderHealth7(){
  const panel=document.querySelector<HTMLElement>('#direct-providers');if(!panel)return;
  const h=this.latest?.state?.health7;if(!h)return;
  let card=panel.querySelector<HTMLElement>('#health7');
  if(!card){card=document.createElement('section');card.id='health7';card.className='card';const title=document.createElement('h3');title.textContent=msg("connect.oura.health.access");card.append(title,document.createElement('p'));
   for(const [action,label] of [['HEALTH7_STANDING_BINDINGS',msg("connect.prepare.device.binding.for.sync")],['HEALTH7_BINDINGS',msg("connect.preview.and.deliver.the.device.binding")],['HEALTH7_INSTALL',msg("connect.install.a.signed.health.supplement")],['HEALTH7_UPGRADE',msg("review.upgrade_space")],['HEALTH7_CHECK',msg("connect.confirm.seven.day.window.and.check")],['HEALTH7_SAVE',msg("connect.fetch.again.and.save")],['HEALTH7_QUERY',msg("connect.look.up.health.request")],['HEALTH7_WITHDRAW',msg("review.withdraw_permission")],['CANCEL',msg("connect.cancel.this.action")]]){const b=document.createElement('button');b.dataset.action=action;b.textContent=label;b.onclick=()=>this.action(action);card.append(b)}
   const eraseGroup=document.createElement('div');eraseGroup.id='health9-connections';card.append(eraseGroup);
   const detail=document.createElement('div');detail.id='health7-results';card.append(detail);panel.append(card);
  }
  card.querySelector('p')!.textContent=(h.installed?.operation==='HEALTH7_INSTALL'?msg("connect.supplement.installed.each.read.and.save.requires"):h.installed?.operation==='HEALTH7_WITHDRAW'?msg("connect.health.permission.withdrawn"):msg("connect.no.health.supplement.installed"))+msg("connect.the.binding.preview.records.only.device.control")+(h.production_save_blocker?errorMessage(h.production_save_blocker):'');
  if(h.installed?.standing){card.querySelector('h3')!.textContent=msg("connect.oura.health.access");card.querySelector('p')!.textContent=h.installed.operation==='HEALTH7_INSTALL'?msg("connect.sync.supplement.installed.after.you.start.it"):msg("connect.ongoing.read.permission.withdrawn");}
  const group=card.querySelector<HTMLElement>('#health9-connections')!;
  const connections=h.results?.erasable_connections??[];
  const erasure=h.results?.erasure;
  const key=JSON.stringify([connections,erasure?.request_id,erasure?.state]);
  if(group.dataset.binding!==key){group.replaceChildren();group.dataset.binding=key;
   for(const connection of connections){const b=document.createElement('button');b.dataset.action='HEALTH7_ERASE';b.textContent=msg("connect.delete.all.steps.and.sleep.history.for")+connection;b.onclick=()=>this.action('HEALTH7_ERASE',{connection});group.append(b)}
   if(erasure && ['INTENT','CLEANUP_PENDING'].includes(erasure.state)){const b=document.createElement('button');b.dataset.action='HEALTH7_RESUME_ERASURE';b.textContent=msg("connect.continue.the.original.erasure.request");b.onclick=()=>this.action('HEALTH7_RESUME_ERASURE',{request:erasure.request_id});group.append(b)}
  }
  const result=card.querySelector('#health7-results')!;result.replaceChildren();
  for(const [label,id,state] of [[msg("connect.supplement.control"),h.installed?.request_id,h.installed?.operation],[msg("connect.original.space.upgrade"),h.results?.migration?.request_id,h.results?.migration?.state],[msg("connect.original.request.for.this.confirmation"),h.original?.request_id,h.original?.state]]){
   if(id){const line=document.createElement('p');line.textContent=label+' · '+id+' · '+state;result.append(line)}
  }
  if(h.device_delivery){
   const heading=document.createElement('h4');heading.textContent=msg("connect.device.binding.delivered");result.append(heading);
   const location=document.createElement('p');location.textContent=h.device_delivery.path;result.append(location);
   const fields=document.createElement('dl');
   for(const [name,value] of Object.entries(h.device_delivery.fields)){
    const key=document.createElement('dt');key.textContent=name;
    const item=document.createElement('dd');item.textContent=value===null?msg("connect.no.predecessor"):String(value);fields.append(key,item);
   }
   result.append(fields);
  }
  if(h.installed?.spent && h.installed?.check_only){
   const message=document.createElement('p');message.textContent=msg("connect.the.one.check.allowed.by.this.supplement");result.append(message);
  }
  if(h.results?.storage){const p=document.createElement('p');p.textContent=msg("connect.local.space.schema")+h.results.storage.schema+msg("connect.contract")+h.results.storage.contract;if(h.results.storage.schema===9)p.textContent+=msg("connect.this.space.requires.its.installed.base.configuration");result.append(p)}
  if(erasure){const p=document.createElement('p');p.textContent=msg("connect.erasure.request")+erasure.request_id+' · '+erasure.state+
   (erasure.state==='CLEANUP_PENDING'?msg("connect.logical.erasure.committed.quit.normally.and.reopen"):erasure.state==='ERASED'?msg("connect.device.cleanup.complete"):msg("connect.continue.using.the.original.request"));result.append(p);
   if(erasure.last_erased_save){const prior=document.createElement('p');prior.textContent=msg("connect.original.save")+erasure.last_erased_save.request_id+msg("connect.erased.by.this.request");result.append(prior)}
  }
  const phases:Record<string,string>={INVALID_VALUE:invalidHealthValue,COMPATIBLE:msg("connect.structure.and.dates.are.supported.no.records"),STRUCTURE_UNSUPPORTED:msg("connect.unsupported.response.structure"),DATE_UNSUPPORTED:msg("connect.dates.outside.the.supported.range"),NULL_VALUE:msg("connect.missing.measurement"),NULL_SLEEP_TYPE:msg("connect.missing.sleep.type"),REST_NOT_ACCEPTED:msg("connect.unsupported.rest.episode"),VENDOR_DELETION:msg("connect.provider.deletion.marker"),UNKNOWN_SLEEP_TYPE:msg("connect.unknown.sleep.type"),INCOMPLETE_OR_LIMIT:msg("connect.incomplete.window.or.limit.reached"),REAUTH_REQUIRED:msg("connect.resource.credential.was.not.accepted"),SCOPE_REJECTED:msg("connect.resource.access.denied"),RATE_LIMITED:msg("connect.rate.limited"),TRANSPORT_FAILURE:msg("connect.transport.failed"),CANCELLED:msg("connect.cancelled"),EXPIRED:msg("connect.permission.expired"),LOCAL_FAILURE:msg("connect.local.processing.failed")};
  for(const [kind,label] of [['check',msg("connect.check.control.result")],['save',msg("connect.save.stored.records")]] as const){const v=h.results?.[kind];if(!v)continue;const p=document.createElement('p');p.textContent=`${label} · ${String(v.request_id)} · ${String(v.state)}`+(typeof v.diagnostic==='string'?` · ${phases[v.diagnostic]??msg("connect.result.not.yet.verified")}`:'');result.append(p);
   if(kind==='save'&&v.state==='COMMITTED'){const receipt=v.receipt as Record<string,unknown>|undefined;if(receipt){const counts=document.createElement('p');const refs=Array.isArray(receipt.observations)?receipt.observations as Array<{revision:string}>:null;const fresh=refs?.filter(x=>x.revision==='1').length;const changed=refs?.filter(x=>x.revision!=='1').length;const total=Number(receipt.record_count);counts.textContent=msg("health.save.counts", {read: Number.isSafeInteger(total)?total:msg("connect.unknown"), added: fresh??msg("connect.unknown"), revised: changed??msg("connect.unknown"), unchanged: refs&&Number.isSafeInteger(total)?total-refs.length:msg("connect.unknown"), pages: Array.isArray(receipt.sources)?receipt.sources.length:msg("connect.unknown")});result.append(counts)}}
  }
  if(h.phase==='REQUEST_STATUS_UNKNOWN'){const p=document.createElement('p');p.textContent=msg("connect.the.health.request.outcome.is.unknown.look");result.append(p)}
 }
}
