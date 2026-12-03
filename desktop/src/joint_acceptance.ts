import {api, button, dom, t} from './catalog_common.js';
import {dictionary} from './observation_domain.js';
import {sourceDictionary} from './source_dictionary_data.js';

interface Entry { brand:string; endpoint:string; field:string; status:string }
export function fieldRows():Entry[] {
  const rows:Entry[]=[];
  for(const route of sourceDictionary.routes) {
    const metrics=sourceDictionary.metrics.filter(m=>m.brand===route.brand && m.endpoint===route.endpoint);
    for(const field of route.fields) {
      const metric=metrics.find(m=>m.inputs.some(input=>input===field));
      rows.push({brand:route.brand,endpoint:route.endpoint,field,status:metric?.stage==='implemented'
        ?t('已映射 · ','Mapped · ')+t(metric.title,metric.english)
        :metric?t('原字段映射 · 实收待验 · ','Source mapping · receipt pending · ')+t(metric.title,metric.english):t('公开字段','Published field')});
    }
  }
  // Some adapter-specific inputs (including vendor extensions) are absent from the published schema.
  const present=new Set(rows.map(r=>JSON.stringify([r.brand,r.endpoint,r.field])));
  for(const metric of sourceDictionary.metrics) {
    for(const input of metric.inputs){
      const key=JSON.stringify([metric.brand,metric.endpoint,input]);
      if(present.has(key))continue;
      present.add(key);
      rows.push({brand:metric.brand,endpoint:metric.endpoint,field:input,status:(metric.stage==='implemented'
        ?t('适配器已映射 · ','Adapter mapping · '):t('原字段映射 · 实收待验 · ','Source mapping · receipt pending · '))+t(metric.title,metric.english)});
    }
  }
  for(const f of dictionary.fields) {
    for(const [method,keys] of [[t('官方授权','Official authorisation'), f.keys],
      [t('个人账号兼容','Personal account compatibility'), f.compat_keys??[]]] as const) {
      for(const field of keys)rows.push({brand:'Eight Sleep',endpoint:method,field,
        status:t('已映射 · ','Mapped · ')+t(f.zh,f.en)+(f.unit?' · '+f.unit:'')});
    }
  }
  rows.push({brand:'SomaLoop',endpoint:'SOMA_LOCAL_SDK',field:'OXYGEN.SATURATION',
    status:t('血氧饱和度 · % · 配对设备样例已覆盖','Oxygen saturation · % · paired-device sample covered')});
  return rows;
}

export function saveLookup(lookup:(original:string)=>Promise<void>){
  const original=dom('input') as HTMLInputElement;
  const label=dom('label',t('原保存号','Original save ID'));
  original.maxLength=32;original.autocomplete='off';original.spellcheck=false;label.append(original);
  const message=dom('p');message.setAttribute('role','status');
  const open=button(t('按号查看本机保存','Open local save by ID'),async()=>{
    const id=original.value.trim().toLowerCase();
    if(!/^[a-f0-9]{32}$/.test(id)){
      message.textContent=t('请输入详情中的 32 位原保存号。','Enter the 32-character original save ID from the details.');original.focus();return;
    }
    open.disabled=true;
    try{await lookup(id);}
    catch{message.textContent=t('当前空间未查到这笔保存。请核对原号和空间。','This save could not be found in this space. Check the original ID and space.');}
    finally{open.disabled=false;}
  });
  const fields=dom('div',undefined,'directory-tools');
  fields.append(label,open,message);
  return fields;
}

export async function installJointAcceptance(lookup:(original:string)=>Promise<void>, mayRead:()=>boolean) {
  const mode=await api.invoke<string>('joint_mode',{});
  if (mode === "OWNER") {
    const header = document.querySelector<HTMLElement>(".header-buttons");
    if (!header || header.querySelector("[data-offline-sample]")) return;
    const status = dom("span", "");
    status.setAttribute("role", "status");
    const label = () => t("打开离线样例", "Open offline sample");
    const entry = button(label(), async () => {
      entry.disabled = true;
      try {
        await api.invoke("joint_sample");
        status.textContent = "";
      } catch {
        status.textContent = t("打开失败。请在应用包内打开 PTDS Sample.app。", "Open PTDS Sample.app inside the application bundle.");
      } finally {
        entry.disabled = false;
      }
    });
    entry.dataset.offlineSample = "true";
    header.prepend(entry, status);
    new MutationObserver(() => { entry.textContent = label(); }).observe(document.documentElement, {
      attributes: true, attributeFilter: ["lang", "data-ui-language"]
    });
    return;
  }
  if(mode!=='SAMPLE')return;
  const dialog=document.createElement('dialog');
  dialog.className='joint-review';dialog.setAttribute('aria-labelledby','joint-title');
  document.body.append(dialog);
  const entry=button('',()=>{
    render();dialog.showModal();
  });
  const header=document.querySelector('.header-buttons')!;
  header.prepend(entry);
  const title=()=>{entry.textContent=t('合成样例','Sample');};
  title();
  new MutationObserver(title).observe(document.documentElement,{attributes:true,attributeFilter:['data-ui-language','lang']});
  function render(){
    dialog.replaceChildren();
    const heading=dom('h2',t('合成样例验收','Synthetic sample checks'));
    heading.id='joint-title';
    dialog.append(heading,dom('p',t('此窗口使用合成账号和独立样例空间。','This window uses a synthetic account in a separate sample space.')));
    if(mayRead())dialog.append(saveLookup(async id=>{await lookup(id);dialog.close();}));
    const search=dom('input') as HTMLInputElement;search.type='search';
    search.setAttribute('aria-label',t('搜索来源、接口或字段','Search sources, endpoints or fields'));
    search.placeholder=t('搜索来源、接口或字段','Search sources, endpoints or fields');
    const mapped=dom('input') as HTMLInputElement;mapped.type='checkbox';
    const showMappings=dom('label');showMappings.append(mapped,document.createTextNode(t('仅列指标与适配器映射','Show metric and adapter mappings only')));
    const rows=fieldRows();let page=0;const pageSize=24;
    const list=dom('div'), pager=dom('div');pager.className='joint-pager';
    const count=dom('p');count.setAttribute('role','status');
    function draw(){
      const q=search.value.toLocaleLowerCase().trim();
      const selected=rows.filter(r=>(!mapped.checked||r.status!==t('公开字段','Published field')) && [r.brand,r.endpoint,r.field,r.status].some(v=>v.toLocaleLowerCase().includes(q)));
      const pages=Math.max(1,Math.ceil(selected.length/pageSize));
      page=Math.min(page,pages-1);
      count.textContent=t('字段条目','Field entries')+' · '+selected.length+' · '+(page+1)+' / '+pages;
      list.replaceChildren();
      for(const item of selected.slice(page*pageSize,(page+1)*pageSize)){
        const row=dom('div');row.className='joint-field';
        row.append(dom('strong',item.brand+' · '+item.field),dom('small',item.endpoint),dom('span',item.status));list.append(row);
      }
      const prev=button(t('上一页','Previous'),()=>{page--;draw();});
      const next=button(t('下一页','Next'),()=>{page++;draw();});prev.disabled=page===0;next.disabled=page+1>=pages;
      pager.replaceChildren(prev,next);
    }
    search.oninput=mapped.onchange=()=>{page=0;draw();};
    dialog.append(dom('h3',t('字段接入核对','Field coverage')),dom('p',t('目录覆盖公开接口和现有映射。本人实收字段请在保存详情按原保存号核对。','This inventory lists published fields and adapter mappings. Verify fields actually received under their original save ID.')),search,showMappings,count,pager,list,
      button(t('关闭','Close'),()=>dialog.close()));
    draw();
  }
}

