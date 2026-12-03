import {connectLabel} from './connection_info.js';
import {action, api, button, dom, last, t, waitForRead} from './catalog_common.js';

import {readinessMessage} from './source_readiness.js';
type Field = 'heading'|'address'|'id'|'secret'|'submit';
type Note = {field:Field; zh:string; en:string; focus:boolean};
let ticket = '';
let pending = false;
let readingInput = false;
let unresolvedInput = '';
let focusConnect = false;
let note:Note|undefined;
let update:(()=>void)|undefined;
let revisit:(()=>void)|undefined;

function tell(field:Field,zh:string,en:string,focus=true) {
  note={field,zh,en,focus};update?.();
}
function failure(reason:string) {
  if(reason!=='WHOOP_CLIENT_ID')ticket='';
  switch(reason){
    case 'WHOOP_CLIENT_ID':return tell('id','请核对 当前应用的 Client ID。','Check the configured application ID.');
    case 'WHOOP_SUPPLEMENT_REQUIRED':case 'WHOOP_LOCAL_SCHEMA_REQUIRED':case 'CREDENTIAL_MISSING':
      return tell('submit','此版本缺少可用的 WHOOP 应用配置。','This version has no usable WHOOP application settings.');
    case 'CANCELLED':case 'CALLBACK_DECLINED':case 'CONFIRMATION_DECLINED':
      return tell('submit','已取消授权。准备好后可以重新连接。','Authorisation cancelled. You can connect when you’re ready.');
    case 'WHOOP_SETUP_EXPIRED':
      return tell('secret','本次安全输入已失效，请重新填写。','This secure entry has expired. Enter your Client Secret again.');
    case 'OAUTH_CLIENT_REJECTED':
      return tell('secret','WHOOP 未接受应用凭据。请核对 Client ID，并重新填写 Client Secret。','WHOOP rejected the app credentials. Check the Client ID and enter the Client Secret again.');
    default:return tell('submit','连接未完成。请检查连接状态后再试。','The connection did not complete. Check the connection status before trying again.');
  }
}
type InputReply = {whoop_secret_request?:string; whoop_secret_ticket?:string};
function applyInput(reply:InputReply, request:string) {
  if(reply.whoop_secret_request!==request || !reply.whoop_secret_ticket)return false;
  ticket=reply.whoop_secret_ticket;
  unresolvedInput='';
  focusConnect=true;
  tell('secret','Client Secret 已填写。','Client Secret entered.',false);
  return true;
}
function inputFailure(code:string):boolean {
  switch(code){
    case 'CANCELLED':
      note=undefined;break;
    case 'WHOOP_SUPPLEMENT_REQUIRED': case 'WHOOP_SUPPLEMENT_BINDING': case 'WHOOP_SUPPLEMENT_EXPIRED':
    case 'WHOOP_SUPPLEMENT_SIGNATURE': case 'CONFIGURATION_CHANGED': case 'RUNTIME_ACCESS_DISABLED':
      ticket='';unresolvedInput='';revisit?.();return true;
    case 'NATIVE_INPUT_EMPTY':
      tell('secret','请填写 Client Secret。','Enter your Client Secret.');break;
    case 'NATIVE_INPUT_TIMEOUT':
      tell('secret','安全输入已超时，请重新打开。','Secure entry timed out. Open it again.');break;
    case 'CREDENTIAL_FORMAT':
      tell('secret','输入格式有误。请核对粘贴内容中是否有换行等多余字符。','Check the pasted Client Secret for line breaks or other extra characters.');break;
    case 'NATIVE_INPUT_UNAVAILABLE':case 'NATIVE_INPUT_PLATFORM_NOT_VALIDATED':
      tell('secret','无法使用系统安全输入框，请重新打开。','The secure entry dialog is unavailable. Try opening it again.');break;
    case 'WHOOP_SETUP_EXPIRED':
      tell('secret','本次安全输入已失效，请重新填写。','This secure entry has expired. Enter your Client Secret again.');break;
    default:return false;
  }
  unresolvedInput='';
  return true;
}
function codeOf(err:unknown){return err instanceof Error?err.message:String(err)}

async function enterSecret() {
  if(readingInput || pending)return;
  readingInput=true;
  note=undefined;
  ticket='';
  update?.();
  const checkOnly=Boolean(unresolvedInput);
  const request=unresolvedInput || Array.from(crypto.getRandomValues(new Uint8Array(16)),b=>b.toString(16).padStart(2,'0')).join('');
  try{
    if(!checkOnly){
      try{
        const reply=await action('WHOOP_SETUP_SECRET',{request}) as InputReply;
        if(applyInput(reply,request))return;
      }catch(err){
        const code=codeOf(err);
        if(inputFailure(code))return;
        if(code==='HOST_BUSY'){
          tell('secret','上一项操作尚未结束，请稍后打开安全输入框。','Wait for the current action to finish, then open secure entry.');return;
        }
      }
    }
    unresolvedInput=request;
    tell('secret','正在核对本次安全输入…','Checking this secure entry…',false);
    try{
      const reply=await action('WHOOP_SETUP_SECRET_STATUS',{request}) as InputReply;
      if(applyInput(reply,request))return;
    }catch(err){if(inputFailure(codeOf(err)))return}
    tell('secret','暂时无法确认本次输入。请点「核对输入」。','This entry could not be confirmed. Choose Check entry.');
  }finally{
    readingInput=false;
    update?.();
  }
}

export function whoopConfiguration(row:HTMLElement,refresh:()=>void) {
  const notice=dom('p',t('正在核对这台 Mac 的 WHOOP 设置…','Checking WHOOP settings for this Mac…'));
  notice.setAttribute('role','status');row.append(notice);
  void (async()=>{
    if(!await waitForRead(()=>row.isConnected))return;
    let code='UNAVAILABLE', redirect='', clientId='';
    try{
      const reply=(await action('WHOOP_SETUP_PREPARE')).whoop_setup_check;
      if(reply){code=reply.code;redirect=reply.redirect??'';clientId=reply.client_id??'';}
    }catch(e){code=codeOf(e);}
    if(!row.isConnected)return;
    if(code==='READY' && redirect && clientId){
      notice.remove();showConfig(row,refresh,redirect,clientId);
    }else{
      ticket='';unresolvedInput='';note=undefined;
      notice.textContent=readinessMessage('WHOOP',code);
      row.append(button(t('重新检查','Check again'),refresh));
    }
  })();
}

function showConfig(row:HTMLElement,refresh:()=>void,redirect:string,clientId:string) {
  const form=dom('form',undefined,'whoop-config');
  const heading=dom('strong');
  form.append(heading,dom('p',t('本机直连使用下方已配置的 WHOOP 应用。应用持有人可在系统安全输入框填写该应用的密钥，然后本人在 WHOOP 页面授权。','This local connection uses the configured WHOOP application below. Its owner can enter the application secret in the system dialog, then authorise their account on WHOOP.')));
  function addField(name:string,field:HTMLElement) {
    const label=dom('label',name);
    field.setAttribute('aria-label',name);
    label.append(field);form.append(label);return label;
  }
  const address=dom('input');address.value=redirect;address.readOnly=true;
  const addressLabel=addField(t('回传地址','Redirect URL'),address);
  form.append(button(t('复制','Copy'),async()=>{
    try{await navigator.clipboard.writeText(redirect);tell('address','已复制回传地址。','Redirect URL copied.',false);}
    catch{address.select();tell('address','地址已选中，按 ⌘C 复制。','Press ⌘C to copy the selected address.',false);}
  }));
  const id=dom('input');id.value=clientId;id.autocomplete='off';id.spellcheck=false;
  id.readOnly=true;
  const idLabel=addField('Client ID',id);
  const secret=button('',enterSecret);
  const secretLabel=addField('Client Secret',secret);
  form.append(dom('p',t('在 WHOOP 同意授权后，PTDS 会自动将睡眠和生理周期数据同步到这台 Mac 的密态数据空间。你可以随时停止同步。',
    'After you authorise PTDS in WHOOP, your sleep and cycle data will sync automatically to the encrypted data space on this Mac. You can stop syncing at any time.')));
  const connect=dom('button',connectLabel(),'primary');connect.type='submit';
  const cancel=button(t('取消','Cancel'),async()=>{if(pending)await api.invoke('connect_action',{action:'CANCEL',query:null});});
  const msg=dom('p');msg.setAttribute('role','status');msg.tabIndex=-1;
  form.append(connect,cancel,msg);row.append(form);
  const anchors:Record<Field,HTMLElement>={heading,address:addressLabel,id:idLabel,secret:secretLabel,submit:cancel};
  update=()=>{
    if(!form.isConnected)return;
    heading.textContent=pending?t('第 2 步，共 3 步 · 在 WHOOP 授权','Step 2 of 3 · Authorise in WHOOP'):t('第 1 步，共 3 步 · 填写配置','Step 1 of 3 · Enter your settings');
    secret.textContent=unresolvedInput?t('核对输入','Check entry'):ticket?'••••••••':t('安全输入…','Enter securely…');
    id.disabled=pending;
    secret.disabled=readingInput || pending;
    connect.disabled=secret.disabled || Boolean(unresolvedInput);
    cancel.hidden=!pending;
    if(note){
      anchors[note.field].after(msg);msg.textContent=t(note.zh,note.en);
      if(note.focus){msg.focus();msg.scrollIntoView({block:'nearest'});note.focus=false;}
    }else msg.textContent='';
    if(focusConnect && !connect.disabled){focusConnect=false;connect.focus();}
  };
  revisit=()=>{if(form.isConnected)refresh();};
  update();
  form.onsubmit=async event=>{
    event.preventDefault();if(connect.disabled)return;
    if(!clientId.trim())return tell('id','请填写 当前应用的 Client ID。','Enter the configured application ID.');
    if(!ticket)return tell('secret','请填写 Client Secret。','Enter your Client Secret.');
    pending=true;tell('submit','请在浏览器中完成 WHOOP 授权。','Complete authorisation in your browser.',false);
    const timer=setInterval(()=>{
      if((last.state as {whoop_setup_phase?:string}).whoop_setup_phase==='CALLBACK'){
        tell('submit','正在确认授权…','Confirming authorisation…',false);clearInterval(timer);
      }
    },120);
    try{
      await action('WHOOP_SETUP_CONNECT',{client_id:clientId.trim(),ticket});
      ticket='';note=undefined;revisit?.();
    }catch(e){
      const reason=e instanceof Error?e.message:String(e);
      if(reason==='QUERY_ORIGINAL_AUTH_FIRST'||last.state.providers?.WHOOP?.receipt_state==='DELIVERY_UNKNOWN'){
        ticket='';note=undefined;revisit?.();
      }else failure(reason);
    }finally{clearInterval(timer);pending=false;update?.();}
  };
}
