/** Resolve a wall-clock date in its named zone. The local store records a date, optional time and numeric offset. */
const months=['Jan','Feb','Mar','Apr','May','Jun','Jul','Aug','Sep','Oct','Nov','Dec'];
export function isoDay(input:string):string {
  const s=input.trim();
  const words=/^(\d{1,2})\s+([A-Za-z]{3})\s+(\d{4})$/.exec(s);
  const day=words ? [words[3],String(1+months.findIndex(m=>m.toLowerCase()===words[2].toLowerCase())).padStart(2,'0'),words[1].padStart(2,'0')].join('-') : s;
  if(!/^\d{4}-\d\d-\d\d$/.test(day)||day.startsWith('0000'))return '';
  const d=new Date(day+'T12:00:00Z');
  return Number.isFinite(d.getTime()) && d.toISOString().slice(0,10)===day ? day:'';
}
export function formatDay(day:string,en:boolean):string {
  if(!isoDay(day))return day;
  const [y,m,d]=day.split('-');
  return en ? Number(d)+' '+months[Number(m)-1]+' '+y : day;
}
export function localToday(now=new Date()):string {
  return [now.getFullYear(),String(now.getMonth()+1).padStart(2,'0'),String(now.getDate()).padStart(2,'0')].join('-');
}
export function zones():string[] {
  const host=Intl as typeof Intl & {supportedValuesOf?:(key:'timeZone')=>string[]};
  const common=['UTC','Asia/Shanghai','Asia/Tokyo','Asia/Kolkata','Asia/Kathmandu','Australia/Adelaide','Europe/London','Europe/Paris','America/New_York','America/Los_Angeles'];
  return [...new Set([...common,Intl.DateTimeFormat().resolvedOptions().timeZone,...(host.supportedValuesOf?.('timeZone')??[])])].filter(Boolean).sort();
}
function offsetMinutes(text:string):number|null {
  if(text==='GMT'||text==='UTC')return 0;
  const match=/^(?:GMT|UTC)([+-])(\d{2}):(\d{2})$/.exec(text);
  if(!match)return null;
  const n=Number(match[2])*60+Number(match[3]);
  return n<=840&&Number(match[3])<60?(match[1]==='-'?-n:n):null;
}
function printOffset(n:number):string {
  const a=Math.abs(n);
  return (n<0?'-':'+')+String(Math.floor(a/60)).padStart(2,'0')+':'+String(a%60).padStart(2,'0');
}
export function observationOffsets(day:string,time:string,zone:string):string[] {
  if(!isoDay(day)||(time&&!/^([01]\d|2[0-3]):[0-5]\d$/.test(time)))return [];
  const clock=time||'12:00',wall=new Date(day+'T'+clock+':00Z').valueOf();
  const parts=new Intl.DateTimeFormat('en-GB',{timeZone:zone,year:'numeric',month:'2-digit',day:'2-digit',hour:'2-digit',minute:'2-digit',hourCycle:'h23',timeZoneName:'longOffset'});
  const view=(ms:number)=>Object.fromEntries(parts.formatToParts(ms).map(p=>[p.type,p.value]));
  const offsets=new Set<number>();
  for(const hours of [-36,0,36]){
    const n=offsetMinutes(view(wall+hours*3600000).timeZoneName);
    if(n!==null)offsets.add(n);
  }
  const valid=[...offsets].filter(n=>{
    const v=view(wall-n*60000);
    return [v.year.padStart(4,'0'),v.month,v.day].join('-')===day && v.hour+':'+v.minute===clock;
  });
  return valid.sort((a,b)=>b-a).map(printOffset);
}
