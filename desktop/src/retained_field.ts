import {sourceDictionary} from './source_dictionary_data.js';

// Dictionary expressions are rooted property names and array wildcards. A JSON
// Pointer segment is always one key, even when its text includes "." or "[]".
function matchesPath(expression:string, keys:string[], arrayDepths?:readonly number[]){
  if(!/^\$(?:\.[A-Za-z_][A-Za-z0-9_]*|\[\])*$/.test(expression))return false;
  const tokens=expression.slice(1).match(/\.[A-Za-z_][A-Za-z0-9_]*|\[\]/g)??[];
  return tokens.length===keys.length && tokens.every((token,index)=>{
    if(token==='[]'){
      return /^(?:0|[1-9]\d*)$/.test(keys[index]) && (arrayDepths===undefined || arrayDepths.includes(index));
    }
    return !arrayDepths?.includes(index) && keys[index]===token.slice(1);
  });
}
export function retainedMetric(brand:string, endpoint:string, pointer:string, arrayDepths?:readonly number[]){
  if(!endpoint || !pointer.startsWith('/') || /~(?![01])/.test(pointer))return undefined;
  const keys=pointer.slice(1).split('/').map(part=>part.replace(/~1/g,'/').replace(/~0/g,'~'));
  return sourceDictionary.metrics.find(m=>m.brand===brand && m.endpoint===endpoint &&
    m.inputs.some(expression=>matchesPath(expression,keys,arrayDepths)));
}
