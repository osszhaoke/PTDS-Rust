import {button,dom,t} from './catalog_common.js';
export type Box=[string,string,string,string];
export interface UserMark {page:string;box:Box}

export function markOnPaper(sheet:HTMLElement,finish:(box:Box)=>void,cancel:()=>void){
  sheet.classList.add('report-mark-target');
  sheet.tabIndex=0;
  const guide=dom('p',t('依次点选印记的两个对角。也可用方向键移动，按回车选点。','Select two opposite corners of the mark. You can also move with the arrow keys and press Enter to select.'));
  const position=dom('p');position.setAttribute('role','status');
  const cursor=dom('span',undefined,'report-mark-cursor');cursor.setAttribute('aria-hidden','true');sheet.append(cursor);
  let x=5000,y=5000,first:[number,number]|undefined;
  const bound=(n:number)=>Math.max(0,Math.min(10000,Math.round(n)));
  function move(a:number,b:number){
    x=bound(a);y=bound(b);cursor.style.left=(x/100)+'%';cursor.style.top=(y/100)+'%';
    position.textContent=(first?t('第二个角','Second corner'):t('第一个角','First corner'))+' · '+(x/100)+'%, '+(y/100)+'%';
  }
  function select(){
    if(!first){first=[x,y];move(x,y);return}
    if(x===first[0]||y===first[1]){position.textContent=t('请选择有宽度和高度的区域。','Select an area with width and height.');return}
    const a=first;
    finish([String(Math.min(x,a[0])),String(Math.min(y,a[1])),String(Math.max(x,a[0])),String(Math.max(y,a[1]))]);
  }
  sheet.onclick=e=>{const rect=sheet.getBoundingClientRect();if(!rect.width||!rect.height)return;move((e.clientX-rect.left)*10000/rect.width,(e.clientY-rect.top)*10000/rect.height);select()};
  sheet.onkeydown=e=>{
    const step=e.shiftKey?10:100;
    const offsets:Record<string,[number,number]>={ArrowLeft:[-step,0],ArrowRight:[step,0],ArrowUp:[0,-step],ArrowDown:[0,step]};
    if(e.key in offsets){e.preventDefault();const [dx,dy]=offsets[e.key];move(x+dx,y+dy)}
    else if(e.key==='Enter'||e.key===' '){e.preventDefault();select()}
    else if(e.key==='Escape'){e.preventDefault();cancel()}
  };
  move(x,y);queueMicrotask(()=>sheet.focus());
  return [guide,position,button(t('取消标记','Cancel marking'),cancel)];
}
