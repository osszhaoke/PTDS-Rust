import {button,dom,field,group,t,type CsvEncoding} from './catalog_common.js';

export interface ColumnMap {sheet?:string;header_row?:number;encoding:CsvEncoding;delimiter:string;date:number;metric:number;value:number;unit:number;offset:string}
interface Dialect {sheet?:string;header_row?:number;encoding:ColumnMap['encoding'];delimiter:string;headers:string[];sample:string[];keys:(string|null)[]}
export interface TableChoice {digest:string;options:Dialect[];templates:Record<string,ColumnMap>}
export function mapColumns(parent:HTMLElement,choice:TableChoice,apply:(map:ColumnMap)=>Promise<void>,cancel:()=>Promise<void>){
  const format=dom('select'),roles=dom('div'),message=dom('p');
  const caption=(label:string,control:HTMLElement)=>{const f=dom('label');f.append(document.createTextNode(label+' '),control);return f};
  const roleNames=[['date',t('检查日期','Examination date')],['metric',t('指标','Measure')],['value',t('原始数值','Reported value')],['unit',t('显式单位','Reported unit')]] as const;
  for(const [i,layout] of choice.options.entries()){
    const opt=dom('option', layout.sheet??((layout.encoding==='Utf8'?'UTF-8':'GB18030')+' · '+(layout.delimiter===','?t('逗号','Comma'):t('制表符','Tab'))));opt.value=String(i);format.append(opt);
  }
  const title=dom('h3',t('对应表格列','Match spreadsheet columns'));
  parent.replaceChildren(title,caption(choice.options[0]?.sheet?t('工作表','Worksheet'):t('字符编码和分隔符','Encoding and delimiter'),format),roles,message);
  const render=()=>{
    roles.replaceChildren();message.textContent='';
    const layout=choice.options[Number(format.value)];
    const remembered=layout.keys.map(k=>k?choice.templates[k]:undefined).find(Boolean);
    const mapFields={} as Record<'date'|'metric'|'value'|'unit',HTMLSelectElement>;
    for(const [role,name] of roleNames){
      const select=dom('select');const placeholder=dom('option',t('选择原列','Choose column'));placeholder.value='';select.append(placeholder);
      layout.headers.forEach((h,i)=>{const opt=dom('option',(i+1)+' · '+h+' · '+layout.sample[i]);opt.value=String(i);select.append(opt)});
      if(remembered)select.value=String(remembered[role]);mapFields[role]=select;
      if(layout.headers.length<=8){
        const box=dom('fieldset'),legend=dom('legend',name);box.append(legend);
        const choices:HTMLButtonElement[]=[];
        layout.headers.forEach((h,i)=>{
          const label=name+' · '+(i+1)+' · '+h+' · '+layout.sample[i];
          const pick=button(label,()=>{select.value=String(i);choices.forEach((b,k)=>b.setAttribute('aria-pressed',String(k===i)))});
          pick.setAttribute('aria-pressed',String(select.value===String(i)));choices.push(pick);box.append(pick);
        });roles.append(box);
      }else roles.append(caption(name,select));
    }
    if(remembered)roles.prepend(dom('p',t('已预填本空间上次确认的列，请核对本文件。','Columns have been suggested from a previous save in this space. Check them against this file.')));
    const offset=field('text',remembered?.offset??'');offset.placeholder='+08:00';roles.append(caption(t('这些日期采用的 UTC 偏移','UTC offset for these dates'),offset));
    roles.append(group(button(t('核对所选列','Review selected columns'),async()=>{
      if(roleNames.some(([r])=>mapFields[r].value==='')||new Set(roleNames.map(([r])=>mapFields[r].value)).size!==4){
        message.textContent=t('请为每种用途选一个不同的原列。','Choose a different column for each field.');return;
      }
      if(!/^(Z|[+-]\d{2}:\d{2})$/.test(offset.value)){message.textContent=t('请填写日期使用的 UTC 偏移，例如 +08:00。','Enter the UTC offset for the dates, for example +08:00.');return}
      await apply({sheet:layout.sheet,header_row:layout.header_row,encoding:layout.encoding,delimiter:layout.delimiter,date:Number(mapFields.date.value),metric:Number(mapFields.metric.value),value:Number(mapFields.value.value),unit:Number(mapFields.unit.value),offset:offset.value});
    },'primary'),button(t('取消列映射','Cancel column mapping'),cancel)));
  };
  format.onchange=render;render();
}
