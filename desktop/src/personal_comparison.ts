import {action,button,dom,t} from './catalog_common.js';

export interface PersonalComparison {
  target_name:string;other_name:string;target:string;other:string;same:number;conflicts:number;
  target_only:number;other_only:number;more:boolean;rows:{original:string;status:string}[];
  target_access:Access[];other_access:Access[];
}
interface Access {kind:string;id:string;last_recorded:string;request:string}
const statuses:Record<string,[string,string]>={
  SAME:['两处一致','Identical'],CONFLICT:['同号内容有差异','Conflicting receipt'],
  TARGET_ONLY:['仅在正式库','Only in the selected space'],OTHER_ONLY:['仅在另一库','Only in the other space']
};

export function comparisonControl(){
  const panel=dom('details'),summary=dom('summary',t('两个已有空间的差异','Compare two existing spaces'));
  const body=dom('section'),load=async(offset:number)=>{
    body.replaceChildren(dom('p',t('正在核对两个空间的身份和原保存号…','Checking identities and original save IDs…')));
    try{
      const data=(await action('CATALOG_COMPARE_PERSONAL_NODES',{offset})).personal_comparison;
      if(!data || !body.isConnected)return;
      body.replaceChildren(dom('p',t('正式库','Selected space')+' · '+data.target_name+' · '+data.target),
        dom('p',t('另一库','Other space')+' · '+data.other_name+' · '+data.other));
      for(const [key,count] of Object.entries({SAME:data.same,CONFLICT:data.conflicts,TARGET_ONLY:data.target_only,OTHER_ONLY:data.other_only})){
        body.append(dom('p',t(...statuses[key])+' · '+count));
      }
      for(const r of data.rows)body.append(dom('p',t(...statuses[r.status])+' · '+r.original));
      for(const [name,rows] of [[data.target_name,data.target_access],[data.other_name,data.other_access]] as const){
        body.append(dom('h3',name+' · '+t('设备与许可的最近登记','Recorded device and permission states')));
        if(!rows.length)body.append(dom('p',t('没有对应登记。','No matching records.')));
        for(const r of rows)body.append(dom('p',[r.kind,r.id,r.last_recorded,r.request].join(' · ')));
      }
      if(offset)body.append(button(t('上一页','Previous'),()=>load(Math.max(0,offset-40))));
      if(data.more)body.append(button(t('下一页','Next'),()=>load(offset+40)));
    }catch(e){
      const code=String(e);
      const message=code.includes('PERSONAL_SUBJECT_UNCONFIRMED')
        ?t('两个空间的主体标识不同，需分别核实本人归属。','The two owner identities differ and require separate verification.')
        :code.includes('PERSONAL_SPACE_CHECKPOINT_REQUIRED')?t('另一空间有待处理的数据库日志。用原入口正常打开并退出后再比对。','The other space has a pending database journal. Open it with its original entry, quit normally, then compare again.')
        :code.includes('BUSY')?t('另一空间仍在使用，退出其窗口后可重试。','The other space is open. Close its window and retry.')
        :t('未能核对另一已有空间。请核对它是否存在，以及本机能否解锁。','The other space could not be checked. Verify its location and local unlock access.');
      body.replaceChildren(dom('p',message));
    }
  };
  panel.append(summary,dom('p',t('只读比对原保存号、设备与许可。两处数据都保留在原位置。','Compare original saves, devices and permissions. Both spaces keep their data in place.')),
    button(t('读取差异','Read differences'),()=>load(0)),body);
  return panel;
}
