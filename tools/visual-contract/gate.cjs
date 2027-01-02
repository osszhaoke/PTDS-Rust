'use strict';
// Trusted base copy only. Read tree and blob objects. Never execute submitted application code.
const crypto = require('node:crypto');
const run = require('node:child_process').execFileSync;
const pin = '961762a4873448ced91625bd31977807eee14c17d2191d512292286b2f1d33d9';
const version = '0.8.0', cert = '.ptds/visual-review.json';
const trusted = /^(?:tools\/visual-contract\/|\.github\/workflows\/visual-contract\.yml$)/;
const surface = p => /^(?:desktop|hosts|crates\/ptds-desktop|ios|android|mobile|web|ui|frontend|components|design-system|app|apps)\//i.test(p) ||
 /\.(?:[cm]?[jt]sx?|css|less|scss|sass|html?|vue|svelte|svg|swift|kt|dart|qml|ttf|woff2?|otf|xib|storyboard|tsx|png|jpe?g|webp|avif|ttc)$/i.test(p);
const derived = {
 'desktop/src/ptds-visual/ptds.js':'f41b754b4ee5fe084da5c2f283f532a23b6345e6f67df7120aded6aed4027dbb',
 'desktop/src/ptds-visual/tokens.css':'15fc22830bf43eeb5143c4b57e08fd5c0260e4eb3fb20a84aa111d3fba2da223',
 'desktop/src/ptds-visual/input.schema.json':'cd8fefc148f8bbb9392080b7a2dda822ab106f331be2b1d96d7f063868a913fe'
};
const sha = v=>crypto.createHash('sha256').update(v).digest('hex');
function git(...args) {
 return run('git',['--no-replace-objects',...args],{maxBuffer:32*1024*1024,timeout:30000,stdio:['ignore','pipe','pipe']});
}
function tree(ref) {
 if(!/^[0-9a-f]{40}$/.test(ref)) throw Error('Use a full Git commit or tree id');
 const id=git('rev-parse','--verify',ref+'^{tree}').toString().trim();
 const paths=new Map();
 for(const entry of git('ls-tree','-rz','--full-tree',id).toString().split('\0').filter(Boolean)){
  const i=entry.indexOf('\t'), [mode,kind,oid]=entry.slice(0,i).split(' '), path=entry.slice(i+1);
  if (i<0 || /[\u0000-\u001f\u007f\ufffd\\]/u.test(path) || paths.has(path)) throw Error('Invalid path');
  paths.set(path,{mode,kind,oid});
 }
 return {id,paths};
}
function blob(e,limit=4000000) {
 if(!e || e.kind!=='blob' || !/^100(644|755)$/.test(e.mode) || Number(git('cat-file','-s',e.oid))>limit)
  throw Error('Unreviewable file type or size');
 return git('cat-file','blob',e.oid);
}
function layoutLiterals(before,after) {
 // A pre-filter only. Cross-line constructs, dynamic styles and contextual roles need independent review.
 const re=/(?:#(?:[a-f0-9]{3,4}|[a-f0-9]{6}|[a-f0-9]{8})\b|(?:rgba?|hsla?|oklch)\s*\([^)]*\)|--ptds-[\w-]+\s*:|(?:border(?:-[\w-]+)?-radius|font-size|font-family|font-weight|gap|(?:padding|margin)(?:-[\w-]+)?|backdrop-filter)\s*:(?!\s*var\s*\(\s*--ptds-)[^;{}]+|style\s*=\s*["'][^"']*["']|\.style\.(?:borderRadius|fontSize|color|background(?:Color)?|padding|gap)\s*=\s*["'][^"']*["'])/gi;
 const hits=s=>s.replace(/\/\*[\s\S]*?\*\//g,'').match(re)?.map(v=>v.replace(/\s+/g,'').toLowerCase()) || [];
 const counts=new Map();
 for (const k of hits(before)) counts.set(k,(counts.get(k)||0)+1);
 let extra=0;
 for (const k of hits(after)){if((counts.get(k)||0)>0)counts.set(k,counts.get(k)-1);else extra++}
 return extra;
}
function canonical(b64,n){
 const buf=Buffer.from(b64,'base64');
 if (buf.toString('base64')!==b64 || buf.length!==n) throw Error('Invalid key or signature encoding');
 return buf;
}
function verifyCert(raw,subject,key){
 const doc=JSON.parse(raw);
 if (!/^[a-f0-9]{64}$/.test(doc.receipt)||typeof doc.receipt!=='string') throw Error('Missing receipt hash');
 const body={version,pin,subject,receipt:doc.receipt};
 if (raw!==JSON.stringify({...body,signature:doc.signature})+'\n') throw Error('Stale or noncanonical certificate');
 const pk=crypto.createPublicKey({key:canonical(key,44),format:'der',type:'spki'});
 if(pk.asymmetricKeyType!=='ed25519'||!crypto.verify(null,Buffer.from(JSON.stringify(body)),pk,canonical(doc.signature,64))) throw Error('Independent signature rejected');
}
function evaluate(baseRef,headRef,key) {
 const a=tree(baseRef),b=tree(headRef);
 const changed=[...new Set([...a.paths.keys(),...b.paths.keys()])].filter(p=>{
  const x=a.paths.get(p),y=b.paths.get(p);return !x||!y||x.mode!==y.mode||x.oid!==y.oid;
 });
 const subject=sha(JSON.stringify([pin,a.id,[...b.paths].filter(([p])=>p!==cert).map(([p,v])=>[p,v.mode,v.oid])]));
 const files=changed.filter(p=>!trusted.test(p)&&surface(p)),policy=changed.filter(p=>trusted.test(p));
 const answer=(status,reason)=>({version,subject,scope:files.length,status,reason,release:false});
 const fail=s=>answer('FAIL',s);
 if(policy.length&&files.length)return fail('V16: separate gate changes from UI changes');
 if(policy.length&&[...a.paths.keys()].some(p=>trusted.test(p)))return fail('V16: protected policy update requires separate governance');
 if(!files.length){
  if(changed.includes(cert))return fail('V16: orphan receipt');
  return answer(policy.length?'BOOTSTRAP_ONLY':'NO_UI_DELTA','No product acceptance. Existing surfaces remain unassessed.');
 }
 for(const p of files){
  const after=b.paths.get(p),before=a.paths.get(p);
  if(Object.hasOwn(derived,p)){
   if(!after||sha(blob(after))!==derived[p])return fail('V01: generated asset mismatch');
   continue;
  }
  if(!after)continue;
  if(after.kind!=='blob'||!/^100(644|755)$/.test(after.mode))return fail('V16: reviewable files required');
  if(/\.(?:css|less|scss|sass|html?|[cm]?[jt]sx?|svelte|vue)$/i.test(p)){
   const s=blob(after).toString('utf8'),t=before?blob(before).toString('utf8'):'';
   if(/[\0\ufffd]/.test(s)||layoutLiterals(t,s)>0)return fail('V01: unregistered style literal or inline override');
  }
 }
 const evidence=b.paths.get(cert);
 if(!key||!evidence||!changed.includes(cert))return answer('UNVERIFIED','V16: fresh independent review and pinned reviewer key required');
 verifyCert(blob(evidence,2048).toString('utf8'),subject,key);
 return answer('PASS','Independent receipt verified for this exact base and proposed tree. No release grant.');
}
if(require.main===module){
 try {
  const a=process.argv.slice(2);
  if (a.length!==2)throw Error('Usage: gate.cjs BASE_SHA HEAD_SHA');
  const out=evaluate(...a,process.env.PTDS_REVIEW_PUBLIC_KEY);
  console.log(JSON.stringify(out));process.exitCode=out.status==='FAIL'?1:out.status==='UNVERIFIED'?2:0;
 }catch(err){console.error(JSON.stringify({status:'FAIL',release:false,reason:err.message.split('\n')[0].slice(0,170)}));process.exitCode=1}
}
module.exports={pin,version,cert,tree,evaluate,verifyCert,layoutLiterals};
