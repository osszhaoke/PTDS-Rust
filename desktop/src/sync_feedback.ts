import {dom,stamp,t} from './catalog_common.js';
import type {sourceStatus} from './source_status.js';

export function syncMessage(code:string):[string,string]{
  switch(code){
    case 'COMMITTED':return ['已保存到本机。','Saved on this Mac.'];
    case 'CHECKED':return ['检查已完成。','Check completed.'];
    case 'UNCHANGED':return ['记录无变化，可查看上次保存。','The readings are unchanged. You can open the last save.'];
    case 'CANCELLED':return ['已取消本次检查。','This check was cancelled.'];
    case 'WHOOP_WAITING_FOR_DATA':case 'NO_DATA':return ['厂商尚未返回可保存的数据。请在设备 App 同步后再查看。','No usable data has arrived. Sync your device in its app and check again.'];
    case 'WHOOP_WAITING_FOR_SCORED_SLEEP':return ['已收到睡眠记录，等待 WHOOP 评分。','A sleep record has arrived. Waiting for WHOOP to score it.'];
    case 'WHOOP_SLEEP_UNSCORABLE':return ['WHOOP 无法为这段睡眠评分。请等待另一条有效记录。','WHOOP could not score this sleep. Wait for another usable record.'];
    case 'RATE_LIMITED':case 'PROVIDER_RATE_LIMIT':case 'PROVIDER_RATE_LIMITED':return ['厂商暂时限制请求频率。请稍后再查看。','The provider is limiting requests. Check again later.'];
    case 'REAUTH_REQUIRED':return ['厂商要求重新授权。请在此卡重新连接。','The provider requires authorisation again. Reconnect on this card.'];
    case 'PROVIDER_ACCESS_DENIED':case 'PROVIDER_SCOPE_DENIED':case 'SCOPE_REJECTED':return ['厂商拒绝了本次数据访问。请核对该账号已授予的数据范围。','The provider denied access to these data. Check the permissions granted by this account.'];
    case 'PROVIDER_SCOPE_OR_AUTH':return ['厂商未接受当前凭据或数据权限。请核对连接状态。','The provider did not accept the credentials or permissions. Check the connection status.'];
    case 'HTTP_TRANSPORT':case 'TRANSPORT_FAILED':return ['未能完成与厂商的通信。请检查网络后再试。','Communication with the provider failed. Check your network and try again.'];
    case 'HTTP_FAILED':case 'PROVIDER_HTTP_FAILED':case 'TRANSPORT_FAILURE':return ['本次厂商请求未成功。请稍后再查看。','The provider request did not complete successfully. Check again later.'];
    case 'TOKEN_DELIVERY_UNKNOWN':case 'DELIVERY_UNKNOWN':case 'HOST_DELIVERY_UNKNOWN':case 'ACK_PENDING':return ['本次结果待核对。请先查回原请求的回执。','The outcome is unconfirmed. Look up the original request receipt first.'];
    default:return ['本次检查未能确定原因。请查看连接状态和最后保存。','The cause of this check result is unknown. Review the connection status and last save.'];
  }
}
export function appendSyncFeedback(row:HTMLElement,status:ReturnType<typeof sourceStatus>){
  if(!status.outcome)return;
  row.append(dom('p',[t('最近检查','Last check'),status.attemptAt?stamp(status.attemptAt):'',t(...syncMessage(status.outcome))].filter(Boolean).join(' · ')));
}
