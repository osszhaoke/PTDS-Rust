import {action,button,dom,pageHeader,stamp,t} from './catalog_common.js';

const outcomes:Record<string,[string,string]>={
  INTERRUPTED:['前台保存已中断，原日回执仅记录了开始','Foreground save interrupted. The daily receipt recorded only the start.'],
  STARTED:['已开始，结果待核','Started, result unconfirmed'],SAVED:['已保存','Saved'],
  UNCHANGED:['已保存过，本次没有新增','Previously saved, no new observation'],
  CHECKED_NOT_SAVED:['已取回，尚未采纳保存','Checked, awaiting a save decision'],
  CHECKED_NO_CONTENT_SAVED:['仅核验接口，未记录当日数据或条数','Connection verified; no daily data or count retained'],
  RETURNED_NOT_SAVED:['已取回，尚无对应保存号','Returned without a verified local save'],
  FIELD_MISSING:['已返回记录，指标字段缺测','Rows returned without the metric'],
  VENDOR_EMPTY:['该次完整查询在这一天返回零条记录','Complete query returned no records for this day'],
  REQUEST_FAILED:['请求未完成','Request failed'],PERMISSION_UNAVAILABLE:['许可不可用','Permission unavailable'],
  PAUSED:['许可已暂停','Permission paused'],CANCELLED:['已取消','Cancelled'],
  RATE_LIMITED:['厂商限流','Vendor rate limit'],VENDOR_INCOMPLETE:['厂商结果尚未完整','Vendor result incomplete']
};
export async function showDayReceipts(content:HTMLElement,brand:string,connection:string,metric:string,day:string,plotted:boolean,zero:boolean,
  back:()=>Promise<void>,open:(original:string)=>Promise<void>){
  const panel=dom('section');
  content.replaceChildren(panel);
  panel.append(pageHeader(day+' · '+brand,back));
  const result=dom('div');result.setAttribute('aria-live','polite');panel.append(result);
  async function load(offset:number){
    result.replaceChildren(dom('p',t('正在查本机回执…','Reading local receipts…')));
    try{
      const r=(await action('CATALOG_DAY_RECEIPTS',{brand,connection,metric,day,offset})).day_receipts;
      if(!panel.isConnected || !r)return;
      result.replaceChildren(dom('p',t('空间','Space')+' · '+r.space+' · '+r.metric));
      if(zero)result.append(dom('p',t('图中有一笔实测零值。','The chart includes a recorded zero.')));
      if(!r.rows.length)result.append(dom('p',t('本机没有该日的同步回执，缺日原因尚待核实。','No sync receipt is available for this day. Its cause is unknown.')));
      for(const row of r.rows){
        const item=dom('article',undefined,'card');
        const sleepProjection=brand==='WHOOP'&&metric==='SLEEP.PERIOD_DURATION';
        const status=sleepProjection&&row.outcome==='VENDOR_EMPTY'
          ?t('本批无可用睡眠投影，不能据此判断有无原记录','No sleep projection in this batch. Original records may still exist.')
          :t(...(outcomes[row.outcome]??['结果待核','Result unconfirmed']));
        item.append(dom('h3',status),
          dom('p',row.start+' – '+row.end+' · '+(row.zone??t('时区未记录','Time zone unrecorded'))),
          dom('p',t('尝试时间','Attempted')+' · '+stamp(row.attempted)),
          dom('p',t('同步回执号','Sync receipt')+' · '+row.request));
        if(row.received!==null)item.append(dom('p',(sleepProjection?t('当日睡眠投影数','Projected sleep rows'):t('当日返回记录数','Records returned for this day'))+' · '+row.received));
        if(!plotted && ['SAVED','UNCHANGED'].includes(row.outcome) && row.originals.length)
          item.append(dom('p',t('已有原保存号，当前图表未显示这一日。','A save exists for this day. The current chart has no point.')));
        for(const id of row.originals)item.append(button(t('查看原保存','Open original save')+' · '+id,()=>open(id)));
        result.append(item);
      }
      if(offset)result.append(button(t('上一页','Previous'),()=>load(Math.max(0,offset-20))));
      if(r.more)result.append(button(t('下一页','Next'),()=>load(offset+20)));
    }catch{
      if(panel.isConnected)result.replaceChildren(dom('p',t('本地回执暂不可读。','Local receipts could not be read.')),button(t('重试','Retry'),()=>load(offset)));
    }
  }
  await load(0);
}
