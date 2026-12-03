import {button,dom,field,label,t} from './catalog_common.js';

const flags:Record<string,[string,string]>={
  FEVER:['发热','Fever'], SJIA_KNOWN_OR_SUSPECTED:['已知或疑似 sJIA','Known or suspected sJIA'],
  LAB_NOT_OTHERWISE_EXPLAINED:['检验异常尚无其他解释','Laboratory findings otherwise unexplained'],
  ARTHRITIS:['活动性关节炎','Active arthritis'], CNS_INVOLVEMENT:['中枢神经系统受累','CNS involvement'],
  HEMORRHAGE:['出血','Hemorrhage'], SPLENOMEGALY:['脾大','Splenomegaly'],
  NK_LOW:['NK 活性降低','Low NK activity'], HEMOPHAGOCYTOSIS:['噬血现象','Hemophagocytosis']
};
export function manualConditions(dates:string[]){
  const pane=dom('section'),controls=dom('div'),day=field('date');
  controls.hidden=true;
  const toggle=button(t('同日手工条件','Manual conditions for a clinical day'),()=>{
    controls.hidden=!controls.hidden;toggle.setAttribute('aria-expanded',String(!controls.hidden));
  });toggle.setAttribute('aria-expanded','false');pane.append(toggle,controls);
  controls.append(label(t('条件所属日期','Clinical day for conditions'),day));
  for(const date of dates) controls.append(button(t('使用采样日','Use collection day')+' '+date,()=>{day.value=date;}));
  const inputs=new Map<string,()=>string>();
  for(const [metric,name] of Object.entries(flags)){
    const group=dom('fieldset');group.append(dom('legend',t(...name)));
    const choices:HTMLInputElement[]=[];
    for(const [value,title] of [['',t('不记录','Skip')],['true',t('是','Yes')],['false',t('否','No')],['unknown',t('未知','Unknown')]]){
      const choice=field('radio');choice.name='medical-'+metric;choice.value=value;choice.checked=value==='';
      choice.setAttribute('aria-label',title+' · '+t(...name));
      choices.push(choice);group.append(label(title,choice));
    }
    inputs.set(metric,()=>choices.find(r=>r.checked)?.value??'');controls.append(group);
  }
  return {pane,values(){const selected=Array.from(inputs,([metric,read])=>({metric,value:read()})).filter(item=>item.value!=='');
    if(selected.length&&!day.value)throw Error('CLINICAL_DAY_REQUIRED');
    return selected.map(({metric,value})=>({metric,day:day.value,state:value==='unknown'?null:value==='true',
                                         reason:value==='unknown'?'UNKNOWN_TO_REPORTER':null}));
  }};
}
