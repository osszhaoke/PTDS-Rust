import {manualConditions} from './medical_adoption.js';
import {action, button, card, dom, field, label, t} from './catalog_common.js';

type Status='ELIGIBLE'|'NEEDS_CONTEXT'|'AMBIGUOUS'|'UNSUPPORTED'|'OUT_OF_SCOPE';
interface Item {row_key:string;status:Status;reasons:{code:string;fields:string[]}[];candidates:{
  candidate_key:string;choice:{metric_id:string;candidate_codes?:{system:string;code:string;version:string}[];approved_coding?:{coding:{system:string;code:string;version:string}}[];conversion:{display:string;canonical_unit:string;original_operator:string}|null}
}[]}
interface Packet {resource_set_digest:string;schema:string;rows:Item[]}
const names:Record<Status,[string,string]>={
  ELIGIBLE:['可采纳','Eligible'],NEEDS_CONTEXT:['缺少依据','More context needed'],
  AMBIGUOUS:['有多个解释','Ambiguous'],UNSUPPORTED:['暂不支持','Unsupported'],
  OUT_OF_SCOPE:['超出本期范围','Outside this release'],
};

const evidenceNames={
  catalog:['项目目录版本','Test catalogue version'],local_code:['本地项目代码','Local test code'],
  specimen:['标本','Specimen'],method:['检测方法','Method'],calibration:['校准依据','Calibration'],
  measure_property:['测量性质','Measurement property'],unit_basis:['单位基准','Unit basis'],
} satisfies Record<string,[string,string]>;
type EvidenceField=keyof typeof evidenceNames;
export type EvidenceSelection=Partial<Record<EvidenceField,{block:string;text:string}>>;

/** Bind a reviewed phrase to a real source block on this page. Build options only when opened. */
export function medicalEvidence(blocks:{text:string}[], selection:EvidenceSelection, show:(i:number)=>void, changed:()=>void,rowKey?:string) {
  const container=dom('div'),section=dom('details');let updated:(()=>void)|undefined;
    const labels:Record<string,EvidenceField>={catalog:'catalog',specimen:'specimen',method:'method',calibration:'calibration',
      property:'measure_property',basis:'unit_basis','local code':'local_code'};
    const byLabel=new Map<EvidenceField,{block:string;text:string}[]>();
    blocks.forEach((b,i)=>{
      const match=/^(Catalog|Specimen|Method|Calibration|Property|Basis|Local code)\s*:\s*(.{1,512})$/i.exec(b.text.trim());
      if(!match)return;
      const kind=labels[match[1].toLowerCase()],values=byLabel.get(kind)??[];
      values.push({block:String(i),text:match[2].trim()});byLabel.set(kind,values);
    });
    const available=Array.from(byLabel.entries()).filter(([,v])=>v.length===1);
    if(available.length)container.append(button(t('引用本页标注','Use labelled source text')+(rowKey?' · '+rowKey:''),()=>{
      for(const [key,values] of available)selection[key]=values[0];
      updated?.();changed();
    }));

  container.append(section);
  section.append(dom('summary',t('指标与单位的原文依据','Source text for metric and unit')));
  let initialized=false;
  section.ontoggle=()=>{
    if(!section.open||initialized)return;
    initialized=true;
    if(!blocks.length){section.append(dom('p',t('本页没有可引用的文字块。','No source text blocks are available on this page.')));return;}
    const kind=dom('select'), block=dom('select'), phrase=field('text'), feedback=dom('p');
    feedback.setAttribute('role','status');phrase.maxLength=512;
    for(const k of Object.keys(evidenceNames) as EvidenceField[]){
      const option=dom('option',t(...evidenceNames[k]));option.value=k;kind.append(option);
    }
    const empty=dom('option',t('选择本页原文','Choose source text'));empty.value='';block.append(empty);
    blocks.forEach((b,i)=>{const option=dom('option',String(i+1)+' · '+b.text.slice(0,100));option.value=String(i);block.append(option)});
    const key=()=>kind.value as EvidenceField;
    const display=()=>{
      const value=selection[key()];block.value=value?.block??'';phrase.value=value?.text??'';feedback.textContent='';
    };
    kind.onchange=display;
    block.onchange=()=>{phrase.value=block.value===''?'':blocks[Number(block.value)].text.slice(0,512);feedback.textContent='';};
    const listed=dom('ul');
    const refresh=()=>{
      listed.replaceChildren();
      for(const k of Object.keys(evidenceNames) as EvidenceField[]){
        const value=selection[k];if(!value)continue;
        const li=dom('li',t(...evidenceNames[k])+' · '+value.text+' ');
        li.append(button(t('定位原文','Show source'),()=>show(Number(value.block))),
          button(t('移除','Remove'),()=>{delete selection[k];display();refresh();changed();}));
        listed.append(li);
      }
    };
    const add=button(t('引用这段原文','Use this source text'),()=>{
      const text=phrase.value.trim();
      if(block.value===''||!text||!blocks[Number(block.value)].text.includes(text)||new TextEncoder().encode(text).length>512){
        feedback.textContent=t('请选择包含该文字的原文，并核对引用内容。','Select a block containing the exact text and check the phrase.');return;
      }
      selection[key()]={block:block.value,text};refresh();changed();feedback.textContent=t('已引用。请核实本行后预览。','Source linked. Check this row before previewing.');
    });
    updated=()=>{display();refresh();};
    section.append(label(t('依据项目','Evidence field'),kind),label(t('本页原文','Text on this page'),block),
      label(t('引用文字','Exact phrase'),phrase),add,feedback,listed);
    display();refresh();
  };
  return container;
}

export function medicalPreview(query:()=>Record<string,unknown>, showSource:(key:string)=>void,dates:string[]) {
  const pane=card(t('观测候选','Observation candidates'));
  const live=dom('div');live.setAttribute('aria-live','polite');
  let generation=0, resource="";
  const chosen=new Map<string,string>(),manual=manualConditions(dates);
  const trigger=button(t('预览候选','Preview candidates'),async()=>{
    chosen.clear();resource="";
    const own=++generation;const current=()=>own===generation&&pane.isConnected;
    trigger.disabled=true;live.textContent=t('正在核对指标与单位…','Checking metrics and units…');
    try{
      const state=await action('REPORT_MEDICAL_PREVIEW',query());
      if(!current())return;
      const response=(state as {medical_preview?:Packet}).medical_preview;
      if(response?.schema!=='P0-NORM/1'||!Array.isArray(response.rows))throw Error('PREVIEW_EXPIRED');
      resource=response.resource_set_digest;live.replaceChildren();
      for(const row of response.rows){
        const box=dom('div');box.append(dom('strong',t(...names[row.status])),
          button(t('原行','Source row')+' '+row.row_key,()=>showSource(row.row_key)));
        for(const {choice,candidate_key} of row.candidates) {
          const c=choice.conversion;
          if(row.status==='ELIGIBLE'){
            const pick=field('checkbox');pick.onchange=()=>{if(pick.checked)chosen.set(row.row_key,candidate_key);else chosen.delete(row.row_key);};
            box.append(label(t('采纳','Adopt')+' '+choice.metric_id,pick));
          }
          box.append(dom('p',c?[choice.metric_id,c.original_operator,c.display,c.canonical_unit].filter(Boolean).join(' '):choice.metric_id));
          for (const code of choice.candidate_codes??[]) {
            box.append(dom('p',t('待核编码','Candidate code awaiting review')+' · '+[code.system,code.code,code.version].join(' · ')));
          }
          for (const {coding} of choice.approved_coding??[]) {
            box.append(dom('p',t('已核准编码','Approved code')+' · '+[coding.system,coding.code,coding.version].join(' · ')));
          }
        }
        for(const reason of row.reasons){
          const detail=reason.code==='REPORT_AST_SOURCE_UNBOUND'?t('报告 AST 暂停归一化。可保存原读数并按保存号查看原页。','AST normalization is paused for reports. You can save the original reading and reopen the page by save ID.')
            :reason.code==='REVIEW_REQUIRED'?t('请先核实原行','Check the source row first')
            :reason.code==='EVIDENCE_REQUIRED'?t('缺少原文依据','Source evidence needed'):reason.code;
          const fields=reason.fields.map(f=>{const k=f.replace(/^conditions\./,'');return Object.hasOwn(evidenceNames,k)?t(...evidenceNames[k as EvidenceField]):f});
          box.append(dom('p',[detail,...fields].join(' · ')));
        }
        live.append(box);
      }
    }catch(err){
      if(!current())return;
      const code=err instanceof Error?err.message:'';
      live.textContent=code==='REPORT_REVIEW_REQUIRED'
        ?t('请先对照原页，核实已纳入的待核行。','Check each included row that needs review against the original.')
        :t('此次预览未完成。可重新打开原行核对。','Preview did not complete. Reopen the source row to check it.');
    }finally{if(current())trigger.disabled=false;}
  });
  pane.append(trigger,live,manual.pane);
  return {pane,selection(){
    const flags=manual.values();if(!chosen.size&&!flags.length)return undefined;
    if(!resource)throw Error('PREVIEW_EXPIRED');
    return {...query(),resource_digest:resource,choices:Object.fromEntries(chosen),manual:flags};
  },invalidate(){generation++;chosen.clear();resource="";live.replaceChildren();trigger.disabled=false;}};
}
