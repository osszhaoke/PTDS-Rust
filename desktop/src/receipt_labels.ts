import {text} from './i18n.js';

export function authorisationReceipt(state:string):string {
  const labels:Record<string,[string,string]> = {
    PUBLISHED:['已授权','Authorised'],
    PREPARED:['等待授权','Awaiting authorisation'],
    PENDING:['授权处理中','Authorisation in progress'],
    FAILED:['授权未完成','Authorisation unsuccessful'],
    CANCELLED:['授权已取消','Authorisation cancelled'],
    INTERRUPTED:['授权已中断','Authorisation interrupted'],
    REVOKED:['授权已撤回','Authorisation revoked'],
    DISCONNECTED:['连接已断开','Disconnected'],
    DELIVERY_UNKNOWN:['授权结果待核实','Authorisation result unconfirmed'],
  };
  return text(...(labels[state] ?? ['授权结果待核实','Authorisation result unconfirmed']));
}
export function saveReceipt(state:string):string {
  return state==='COMMITTED'?text('已保存到本机','Saved on this Mac'):text('保存结果待核实','Save result unconfirmed');
}
