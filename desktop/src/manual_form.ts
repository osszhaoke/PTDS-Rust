import {button,card,dom,english,field,group,label,notify,pageHeader,t, type Asset,type Field,type Form} from './catalog_common.js';
import {formatDay,isoDay,localToday,observationOffsets,zones} from './manual_time.js';
import {submitCatalog} from './catalog_delivery.js';

function option(value:string,caption:string){const o=dom('option',caption);o.value=value;return o}
function dateControl(initial:string){
  const input=field('text',formatDay(initial,english)),date=field('date',initial);
  input.id='entry-date';input.required=true;input.placeholder=english?'23 Nov 2026':'YYYY-MM-DD';
  const caption=dom('label',t('日期','Date'));caption.htmlFor=input.id;
  const wrap=dom('div',undefined,'entry-field'),pair=dom('div',undefined,'date-control');
  const picker=dom('span','▦','calendar-control');date.setAttribute('aria-label',t('选择日期','Choose date'));
  picker.append(date);pair.append(input,picker);wrap.append(caption,pair);
  date.onchange=()=>{if(date.value){input.value=formatDay(date.value,english);input.dispatchEvent(new Event('change',{bubbles:true}))}};
  input.onblur=()=>{const day=isoDay(input.value);if(day){input.value=formatDay(day,english);date.value=day}};
  return {wrap,input};
}
const mappings=[
  ['','自定义项目','Custom measure',''],['ACTIVITY.STEPS','步数','Steps','count'],
  ['SLEEP.PERIOD_DURATION','睡眠时长','Sleep duration','s'],['EXAMPLE.LENGTH','长度','Length','cm'],
  ['EXAMPLE.DURATION','经过时间','Elapsed time','ms']
] as const;
export function manualForm(parent:HTMLElement,open:(id:string)=>Promise<void>,back:()=>void,asset?:Asset){
  const old=asset?.form??undefined;const edit=Boolean(old);
  const heading=pageHeader(edit?t('更正手工填报','Correct a manual entry'):t('手工填报','Manual entry'),back);
  const box=card();
  const title=field('text',old?.title??''),date=dateControl(old?.day??localToday()),time=field('text',old?.time??'');
  time.placeholder='HH:mm';time.maxLength=5;
  const zone=dom('select'),overlap=dom('select'),note=dom('textarea');note.value=old?.note??'';
  zone.append(option('',t('自动（本机）','Automatic (local)')));
  if(old)zone.append(option('stored',t('已保存','Saved offset')+' · '+(old.offset==='Z'?'UTC':'UTC'+old.offset)));
  for(const name of zones())zone.append(option(name,name.replaceAll('_',' ')));
  zone.value=old?'stored':'';
  const choice=label(t('选择此次时间的偏移','Choose the offset for this time'),overlap);choice.hidden=true;
  const error=dom('p',undefined,'form-error');error.setAttribute('role','alert');error.hidden=true;
  error.id='entry-validation';
  let invalidControl:HTMLElement|undefined;
  function clearValidation(){
    error.hidden=true;
    invalidControl?.removeAttribute('aria-invalid');
    invalidControl?.removeAttribute('aria-describedby');
    invalidControl=undefined;
  }
  function resetClock(){choice.hidden=true;overlap.replaceChildren();clearValidation()}
  date.input.addEventListener('input',resetClock);date.input.addEventListener('change',resetClock);
  time.oninput=zone.onchange=resetClock;
  function invalid(message:string,control:HTMLElement){
    clearValidation();
    if(control===title||control===note) control.closest('label')?.before(error);
    else choice.after(error);
    error.textContent=message;
    error.hidden=false;
    invalidControl=control;
    control.setAttribute('aria-invalid','true');
    control.setAttribute('aria-describedby',error.id);
    control.focus({preventScroll:true});
    error.scrollIntoView({block:'center',inline:'nearest'});
  }
  function resolveOffset(day:string,clock:string){
    if(zone.value==='stored'&&old)return old.offset;
    let options:string[];
    try{options=observationOffsets(day,clock,zone.value||Intl.DateTimeFormat().resolvedOptions().timeZone)}
    catch{invalid(t('无法读取这个时区，请重新选择。','Choose an available time zone.'),zone);return}
    if(!options.length){invalid(t('所选时区没有这个本地时间，请更改时间或时区。','This local time does not exist in that time zone. Choose another time or zone.'),time);return}
    if(options.length===1)return options[0];
    if(!choice.hidden&&options.includes(overlap.value))return overlap.value;
    overlap.replaceChildren(option('',t('请选择','Choose an offset')),...options.map(x=>option(x,'UTC'+x)));
    choice.hidden=false;invalid(t('这一天有两个相同的本地时间，请选择此次记录的偏移。','This local time occurs twice. Choose the offset for this entry.'),overlap);
  }
  title.required=true;title.maxLength=120;note.maxLength=4096;
  const rows=dom('div');const readers=new Map<string,()=>Field>();
  function add(previous?:Field){
    if(readers.size>=32)return;
    const id=previous?.id??crypto.randomUUID().replaceAll('-','');
    const row=dom('fieldset');row.append(dom('legend',t('数值项目','Measurement')));
    const choices=dom('fieldset',undefined,'metric-choices'),name=field('text',previous?.name),value=field('text',previous?.value),u=field('text',previous?.unit);
    value.inputMode='decimal';value.required=true;name.required=true;u.required=true;
    choices.append(dom('legend',t('指标对应','Metric mapping')));
    let mapped=previous?.metric??'';
    for(const [code,zh,en,unitCode] of mappings){
      const radio=dom('input'),caption=t(zh,en),choice=dom('label');
      radio.type='radio';radio.name='metric-'+id;radio.value=code;radio.checked=code===mapped;
      radio.onchange=()=>{if(!radio.checked)return;mapped=code;if(code){u.value=unitCode;if(!name.value)name.value=caption}};
      choice.append(radio,document.createTextNode(caption));choices.append(choice);
    }
    row.append(choices,label(t('原名称','Original name'),name),label(t('数值','Value'),value),label(t('单位','Unit'),u),
      button(t('移除此项','Remove field'),()=>{readers.delete(id);row.remove()}));
    readers.set(id,()=>({id,name:name.value.trim(),value:value.value.trim(),unit:u.value.trim(),metric:mapped||null}));
    rows.append(row);
    if(!previous){if(invalidControl===note)clearValidation();name.focus()}
  }
  const form=dom('form'),when=dom('div',undefined,'manual-time-grid');
  when.append(date.wrap,label(t('时间（可选）','Time (optional)'),time),label(t('时区（可选）','Time zone (optional)'),zone));
  form.append(label(t('名称','Title'),title),when,choice,error,label(t('文字记录','Note'),note),rows);
  for(const f of old?.fields??[])add(f);
  const submit=dom('button',t('保存','Save'),'primary');submit.type='submit';
  const actions=group(button(t('添加','Add'),()=>add()),submit,button(t('取消','Cancel'),back));
  actions.classList.add('form-actions');form.append(actions);
  let completed=false;
  form.addEventListener('input',event=>{if(event.target===invalidControl)clearValidation()});
  form.onsubmit=async event=>{
    event.preventDefault();if(completed||submit.disabled)return;
    const day=isoDay(date.input.value),clock=time.value.trim();
    if(!day){invalid(t('请填写有效日期，例如 2026-11-23。','Enter a valid date, such as 23 Nov 2026.'),date.input);return}
    if(clock&&!/^([01]\d|2[0-3]):[0-5]\d$/.test(clock)){invalid(t('请使用 24 小时制，例如 18:30。','Use a 24-hour time, such as 18:30.'),time);return}
    const offset=resolveOffset(day,clock);if(!offset)return;
    clearValidation();
    const data:Form={title:title.value.trim(),day,time:clock||null,offset,note:note.value.trim(),fields:[...readers.values()].map(r=>r())};
    if(!data.title){invalid(t('请填写名称。','Enter a title.'),title);return}
    if(!data.note&&!data.fields.length){
      invalid(t('请填写文字记录或添加一项数值。','Enter a note or add a measurement.'),note);
      return;
    }
    submit.disabled=true;
    try{
      completed=(await submitCatalog(edit?'MANUAL_CORRECT':'MANUAL_SAVE',edit?{original:asset!.original,previous:asset!.latest,form:data}:{form:data},open))==='saved';
      if(completed)notify(t('这份填报已保存。','Your entry was saved.'));
    }catch(e){const {showError}=await import('./catalog_common.js');showError(e)}finally{submit.disabled=completed}
  };
  box.append(form);parent.replaceChildren(heading,box);title.focus({preventScroll:true});
}
