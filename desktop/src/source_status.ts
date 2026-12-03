import type {State} from './catalog_common.js';

export type Device = 'OURA' | 'WHOOP';
export type SourcePhase = 'unconfigured' | 'disconnected' | 'available' | 'authorizing' | 'waiting' |
  'syncing' | 'checked' | 'saved' | 'failed' | 'paused';
export type SourceAttempt = {phase: 'AUTHORIZING' | 'SYNCING' | 'FINISHED'; code?: string; at?: string};
type Caption = readonly [string, string];

export const phaseText: Record<SourcePhase, Caption> = {
  unconfigured:['尚未配置','Not configured'], available:['尚未连接','Not connected'],
  authorizing:['等待用户授权','Waiting for authorization'], waiting:['等待数据','Waiting for data'],
  syncing:['正在同步','Syncing'], checked:['最近一次同步成功','Last sync succeeded'],
  saved:['已保存到本机','Saved on this device'], failed:['同步未完成，需要恢复','Sync did not complete'],
  paused:['已暂停','Paused'], disconnected:['已断开','Disconnected']
};

/** Only the selected provider may supply a standing instruction for this card. */
export function standingFor(state:State,device:Device){
  if(device==='WHOOP'&&state.whoop_standing){
    return state.whoop_standing.provider==='OURA'?undefined:{sync:state.whoop_standing,prefix:'WHOOP_'};
  }
  const sync=state.standing;
  return sync&&(sync.provider??'OURA')===device?{sync,prefix:''}:undefined;
}
export function startAfterConnection(state:State,device:Device,previousRequest?:string|null):string|undefined{
  const result=state.providers?.[device];
  if(!result?.connected || result.receipt_state!=='PUBLISHED' || !result.request_id || result.request_id===previousRequest)return;
  const instruction=standingFor(state,device);
  if(!instruction||instruction.sync.enabled||instruction.sync.resume_pending||instruction.sync.control_request)return;
  const action=instruction.prefix+'STANDING_START';
  if(state.allowed_actions?.includes(action))return action;
}
export function sourceStatus(state:State, device:Device) {
  const actions=state.allowed_actions??[], whoop=device==='WHOOP';
  const provider=state.providers?.[device];
  const whoopMode=!!state.whoop_sleep||actions.includes('WHOOP_SAVES');
  const single=!state.providers&&(whoop?whoopMode:!whoopMode);
  const connectAction=provider?'CONNECT_'+device:whoop?'AUTHORIZE_WHOOP':'AUTHORIZE';
  const connected=provider?.connected??(single&&!!(whoop?state.whoop_sleep?.connected:state.connected));
  const configured=provider?.configured??(single&&(whoop?whoopMode:!!state.standing||actions.includes(connectAction)));
  const raw=provider?.state??(single?state.state:undefined);
  const authorisationUnresolved=Boolean(provider?.request_id && [provider.state,provider.receipt_state].some(
    value=>value==='DELIVERY_UNKNOWN'||value==='ACK_PENDING'));
  const sleep=whoop?state.whoop_sleep:undefined, standing=standingFor(state,device)?.sync;
  const current = sleep?.current_save === undefined ? sleep?.receipts : [sleep.current_save];
  const saved = current?.find(row=>row?.state==='COMMITTED'&&row.source==='WHOOP API'&&row.count>0);
  const latestStanding=!!standing?.save_request && (!saved || Date.parse(standing.committed_at??'')>Date.parse(saved.committed_at));
  const receipt=latestStanding?standing?.save_request:saved?.request;
  const at=latestStanding?standing?.committed_at:saved?.committed_at;
  const attempt=state.connector_activity?.[device]??sleep?.last_attempt;
  const foreground=attempt?.phase==='FINISHED' && !!attempt.code &&
    (!standing?.last_poll || (Date.parse(attempt.at??'')>Date.parse(standing.last_poll_at??'')));
  const outcome=foreground?attempt.code:standing?.last_poll;
  const attemptAt=foreground?attempt.at:standing?.last_poll_at;
  const waiting=outcome==='WHOOP_WAITING_FOR_SCORED_SLEEP'||outcome==='WHOOP_WAITING_FOR_DATA'||outcome==='WHOOP_SLEEP_UNSCORABLE';
  const reconnect=raw==='REAUTH_REQUIRED'||raw==='TOKEN_EXPIRED'||outcome==='REAUTH_REQUIRED';
  const failed=!waiting&&!!outcome&&!['COMMITTED','UNCHANGED','CHECKED','CANCELLED','WHOOP_WAITING_FOR_SCORED_SLEEP'].includes(outcome);
  let phase:SourcePhase;
  if(!configured)phase='unconfigured';
  else if(raw==='DISCONNECTED')phase='disconnected';
  else if(connected&&sleep?.paused)phase='paused';
  else if(attempt?.phase==='AUTHORIZING'||['AUTHORIZING','PENDING','PREPARED'].includes(raw??''))phase='authorizing';
  else if(reconnect||(raw==='FAILED'&&!waiting)||raw==='DELIVERY_UNKNOWN'||raw==='ACK_PENDING'||(whoop&&state.read_errors?.whoop_sleep))phase='failed';
  else if(!connected)phase='available';
  else if(raw==='PAUSED'||(standing?.enabled===false&&!!standing.control_request))phase='paused';
  else if(attempt?.phase==='SYNCING'||['SYNCING','CHECKING'].includes(raw??''))phase='syncing';
  else if(failed)phase='failed';
  else if(outcome==='CHECKED'||outcome==='UNCHANGED')phase='checked';
  else if(receipt)phase='saved';
  else phase='waiting';
  return {phase,connected,configured,reconnect,connectAction,authorisationUnresolved,receipt,at,waiting,outcome,
    attemptAt};
}
