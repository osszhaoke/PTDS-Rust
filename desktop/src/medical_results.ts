import {action,button,card,dom,field,label,passiveRead,shortReceipt,showError,t} from './catalog_common.js';

interface EvidenceRef {observation:string;revision:string;confirmation:string;original:string|null;transcription:string|null;key:string}
interface Criterion {metric:string; reason:string; refs:EvidenceRef[]}
interface Rule {status:string; expert_review:string; source:string; score?:{numerator:string;denominator:string}; evidence:Criterion[]}
export interface MedicalResult {id:string;state:string;view:{clinical_day:string;timezone:string;results:Record<string,Rule>}}
type OpenRow=(ref:EvidenceRef)=>Promise<void>;
const names:Record<string,[string,string]>={MET:['满足','Met'],NOT_MET:['未满足','Not met'],INDETERMINATE:['资料不足','Indeterminate'],NOT_APPLICABLE:['不适用','Not applicable']};

export function medicalResults(parent:HTMLElement,initialDay:string,open:OpenRow){
  const panel=card(t('合成规则计算','Synthetic rule calculations')),date=field('date',initialDay);
  const report=dom('section');report.setAttribute('aria-live','polite');
  let revision=0;
  const display=(run?:MedicalResult|null)=>{
    report.replaceChildren();if(!run)return;
    report.append(dom('p',[run.view.clinical_day,run.view.timezone,run.state==='HISTORICAL'?t('恢复的历史结果','Restored historical result'):run.state==='STALE'?t('历史结果，输入已变更','Historical result, inputs changed'):t('已保存结果','Saved result')].join(' · ')),shortReceipt(run.id));
    for(const [id,rule] of Object.entries(run.view.results)){
      const area=card(id);area.append(dom('p',t(...names[rule.status])),dom('small',rule.source+' · '+t('规则待专业审核','Rule awaits expert review')));
      if(rule.score)area.append(dom('p',t('分数','Score')+' '+rule.score.numerator+'/'+rule.score.denominator));
      const evidence=dom('div');for(const item of rule.evidence){
        if(!item.refs.length){evidence.append(dom('small',item.metric+' · '+item.reason+' '));continue}
        for(const ref of item.refs){
          if(ref.original)evidence.append(button(t('原行','Source row')+' '+id+' · '+item.metric,()=>open(ref)));
          else evidence.append(button(t('手工确认','Manual confirmation')+' '+id+' · '+item.metric,()=>{
            const detail=dom('p',item.metric+' · '+ref.key);detail.append(shortReceipt(ref.confirmation),shortReceipt(ref.observation));evidence.append(detail);detail.tabIndex=-1;detail.focus();
          }));
        }
      }
      area.append(evidence);report.append(area);
    }
  };
  const request=async(calculate:boolean)=>{
    const epoch=++revision,day=date.value;if(!day){display();return;}
    const current=()=>epoch===revision && panel.isConnected && date.value===day;
    try{
      const state=calculate
        ? await action('REPORT_MEDICAL_RUN',{day})
        : await passiveRead('REPORT_MEDICAL_RESULTS',{day},current,()=>true);
      if(state && current())display(state.medical_result);
    }catch(e){if(current())showError(e)}
  };
  date.onchange=()=>{display();void request(false)};
  panel.append(label(t('临床日期','Clinical day'),date),button(t('计算三套规则','Calculate three rules'),()=>request(true)),report);
  parent.append(panel);
  queueMicrotask(()=>{if(panel.isConnected)void request(false)});
}
