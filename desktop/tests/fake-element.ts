export class Element {
 textContent='';className='';value='';type='';id='';tag='';hidden=false;open=false;
 attributes:Record<string,string>={};setAttribute(k:string,v:string){this.attributes[k]=v};focus(){(document as unknown as {activeElement:unknown}).activeElement=this};onkeydown:((e:{key:string,shiftKey:boolean,preventDefault:()=>void})=>void)|null=null;children:Element[]=[];disabled=false;dataset:Record<string,string>={};onclick:(()=>unknown)|null=null;
 showModal(){this.open=true}
 close(){this.open=false}
 reportValidity(){return this.type!=='date'||/^\d{4}-\d{2}-\d{2}$/.test(this.value)}
 replaceChildren(...v:Element[]){this.children=v}append(...v:Element[]){this.children.push(...v)}
 querySelector(selector:string):Element|null{return this.children.find(x=>x.tag===selector||selector==='#'+x.id||selector==='[data-provider="'+x.dataset.provider+'"]')??null}
 querySelectorAll(selector:string):Element[]{return this.children.flatMap(c=>[(selector==='details[open]'?c.tag==='details'&&c.open:selector==='details'?c.tag==='details':selector==='button'?c.tag==='button':selector==='input,button'?['input','button'].includes(c.tag):false)?c:null,...c.querySelectorAll(selector)]).filter((x):x is Element=>x!==null)}
}
