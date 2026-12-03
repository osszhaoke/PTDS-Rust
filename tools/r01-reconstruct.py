#!/usr/bin/env python3
"""Independent public-format logical reconstruction. No Rust imports or SQLite writes."""
import csv,datetime,decimal,hashlib,io,json,pathlib,re,shutil,sys
ROOT=pathlib.Path(__file__).resolve().parents[1]
RUN=pathlib.Path('/PTDS_LOCAL_HOME/Downloads/PTDS-Rust-R01-Audit-Fix-Run-01')
D=ROOT/'delivery/r01-audit-fix-20261111-r01'
ID=re.compile(r'[0-9a-f]{32}\Z');UINT=re.compile(r'0|[1-9][0-9]*\Z');NUMBER=re.compile(r'-?(0|[1-9][0-9]{0,11})(\.[0-9]{1,6})?\Z')
HEADER=['metric_id','value_state','value','unit','time_kind','observed_at','observed_date','utc_offset','nature','trust_tier','trust_basis','note']
def require(ok,code):
 if not ok:raise ValueError(code)
def keys(pairs):
 out={}
 for k,v in pairs:require(k.isascii() and k not in out,'JSON_KEY');out[k]=v
 return out
def reject(_):raise ValueError('JSON_NUMBER')
def parse(data):return json.loads(data.decode('utf-8'),object_pairs_hook=keys,parse_int=reject,parse_float=reject,parse_constant=reject)
def string(s):
 return '"'+''.join(('\\u%04x'%ord(c)) if ord(c)<32 else '\\"' if c=='"' else '\\\\' if c=='\\' else c for c in s)+'"'
def canonical(v,depth=0):
 require(depth<=16,'DEPTH')
 if v is None:return 'null'
 if isinstance(v,bool):return 'true' if v else 'false'
 if isinstance(v,str):return string(v)
 if isinstance(v,list):return '['+','.join(canonical(x,depth+1) for x in v)+']'
 require(isinstance(v,dict) and all(k.isascii() for k in v),'JSON_TYPE');return '{'+','.join(string(k)+':'+canonical(v[k],depth+1) for k in sorted(v))+'}'
def digest(purpose,v):return hashlib.sha256(purpose.encode()+b'\0'+canonical(v).encode()).hexdigest()
def sha(b):return hashlib.sha256(b).hexdigest()
def uint(s):require(isinstance(s,str) and bool(re.fullmatch(r'0|[1-9][0-9]*',s)),'UINT');return int(s)
def decimal_text(v):
 out=format(v,'f');return '0' if v==0 else out.rstrip('0').rstrip('.') if '.' in out else out
def time_key(row):
 kind=row['time_kind']
 if kind=='UNKNOWN':require(not any(row[k] for k in ['observed_at','observed_date','utc_offset']),'TIME');return 'UNKNOWN'
 if kind=='DATE':
  datetime.date.fromisoformat(row['observed_date']);o=row['utc_offset'];minutes=0 if o=='Z' else (1 if o[0]=='+' else -1)*(int(o[1:3])*60+int(o[4:6]));return f"D:{row['observed_date']}:{minutes}"
 dt=datetime.datetime.fromisoformat(row['observed_at'].replace('Z','+00:00'));delta=dt-datetime.datetime(1970,1,1,tzinfo=datetime.timezone.utc);return 'I:'+str(delta.days*86400000000+delta.seconds*1000000+delta.microseconds)
def read_file(path,limit=512*1024*1024):
 require(path.is_file() and not path.is_symlink() and path.stat().st_nlink==1,'UNSAFE_FILE');require(path.stat().st_size<=limit,'FILE_LIMIT');return path.read_bytes()
def reconstruct(package, *, trusted_manifest_sha256=None):
 require(package.is_absolute() and package.is_relative_to(RUN/'exports') and package.resolve()==package,'PACKAGE_SCOPE')
 manifest_bytes=read_file(package/'manifest.json',1<<20)
 if trusted_manifest_sha256 is not None:require(isinstance(trusted_manifest_sha256,str) and re.fullmatch('[0-9a-f]{64}',trusted_manifest_sha256) and sha(manifest_bytes)==trusted_manifest_sha256,'TRUSTED_MANIFEST_MISMATCH')
 m=parse(manifest_bytes);require(m['format']=='JSON-PACKAGE/1' and m['schema']=='1' and m['contract']=='0.2.1','FORMAT');require(m['scope']=='COMPLETE_SPACE','SCOPE');require(set(m)=={'format','contract','schema','canonical','numeric','time','package_id','space_id','principal_id','data_revision','audit_cutoff','scope','integrity','spreadsheet_safe','encoding','omitted','files','complete_json_manifest_digest'},'MANIFEST_FIELDS')
 files={}
 for f in m['files']:
  name=f['path'];require(name=='data.json' or re.fullmatch(r'originals/[0-9a-f]{32}\.bin',name),'FILE_PATH');require(name not in files,'DUP_FILE');b=read_file(package/name);require(len(b)==uint(f['bytes']) and sha(b)==f['sha256'],'FILE_INTEGRITY');files[name]=b
 require('data.json' in files,'DATA_MISSING');data=parse(files['data.json']);require(canonical(data).encode()==files['data.json'],'NONCANONICAL');require(set(data)=={'space','sources','observations','definitions','runs','confirmations','receipts','jobs','access_events','explanations'},'DATA_FIELDS');require(data['explanations']==[],'EXPLANATION_NOT_FACT');space=data['space'];require(space['space_id']==m['space_id'] and space['principal_id']==m['principal_id'] and space['data_revision']==m['data_revision'] and space['audit_cutoff']==m['audit_cutoff'],'SPACE_BINDING')
 sources={};raw_rows={};total=0
 for s in data['sources']:
  require(set(s)=={'source_id','source_kind','content_sha256','byte_length','availability','unavailable_reason','locations','bom','replaces_source','recorded_at'},'SOURCE_FIELDS');sid=s['source_id'];require(ID.fullmatch(sid) and sid not in sources,'SOURCE_ID');sources[sid]=s;filename=f'originals/{sid}.bin'
  if s['availability']=='UNAVAILABLE':require(filename not in files,'UNAVAILABLE_NOT_EMPTY');continue
  require(s['availability']=='AVAILABLE' and filename in files,'ORIGINAL_MISSING');b=files[filename];require(sha(b)==s['content_sha256'] and len(b)==uint(s['byte_length']),'ORIGINAL_INTEGRITY');total+=len(b);cursor=3 if s['bom'] else 0;require(not s['bom'] or b[:3]==b'\xef\xbb\xbf','BOM');ordinal=0;physical_line=1
  for loc in s['locations']:
   start,end=uint(loc['byte_start']),uint(loc['byte_end']);require(start==cursor and start<end<=len(b),'LOCATION_COVERAGE');cursor=end;span=b[start:end];newlines=span.count(b'\n');require(uint(loc['line_start'])==physical_line and uint(loc['line_end'])==physical_line+newlines-(1 if span.endswith(b'\n') else 0),'PHYSICAL_LINES');physical_line+=newlines
   if loc['kind']=='GAP':require(span in [b'\n',b'\r\n'],'GAP');continue
   records=list(csv.reader(io.StringIO(span.decode(),newline=''),strict=True));require(len(records)==1 and len(records[0])==12,'CSV_SPAN')
   if loc['kind']=='HEADER':require(records[0]==HEADER,'HEADER');continue
   require(loc['kind']=='DATA','LOCATION_KIND');ordinal+=1;require(uint(loc['ordinal'])==ordinal,'ORDINAL');raw_rows[(sid,str(ordinal))]=dict(zip(HEADER,records[0]))|{'location':loc}
  require(cursor==len(b),'LOCATION_COVERAGE')
 require(total<=100*1024*1024,'SPACE_RAW_LIMIT');observations={};chains={}
 for o in data['observations']:
  require(set(o)=={'observation_id','revision','source_id','status','previous_revision','recorded_at','row'},'OBS_FIELDS');oid=o['observation_id'];rev=uint(o['revision']);key=(oid,str(rev));require(ID.fullmatch(oid) and rev>0 and key not in observations,'OBS_ID');require(o['source_id'] in sources,'SOURCE_REF');row=o['row'];require(row['nature']=='SYNTHETIC','NATURE');require(set(row)==set(HEADER)-{'value'}|{'value','canonical_value','time_key','location'},'ROW_FIELDS')
  if sources[o['source_id']]['availability']=='AVAILABLE':
   raw=raw_rows[(o['source_id'],row['location']['ordinal'])];require(all(row[k]==raw[k] for k in HEADER) and row['location']==raw['location'],'RAW_RELATION')
  require(row['time_key']==time_key(row),'TIME_KEY')
  if row['value_state']=='EXACT':require(NUMBER.fullmatch(row['value']),'DECIMAL_GRAMMAR');require(row['canonical_value']==decimal_text(decimal.Decimal(row['value'])),'DECIMAL_CANONICAL')
  else:require(row['value_state'] in ['MISSING','UNKNOWN'] and row['value']=='' and row['canonical_value'] is None,'STATE')
  observations[key]=o;chains.setdefault(oid,[]).append(o)
 for chain in chains.values():
  chain.sort(key=lambda o:uint(o['revision']));require([uint(o['revision']) for o in chain]==list(range(1,len(chain)+1)),'VERSION_CHAIN')
  for index,o in enumerate(chain):require(o['previous_revision']==(str(index) if index else None),'PREDECESSOR');require(o['status'] in ['ACTIVE','RETRACTED'],'STATUS')
  for old,new in zip(chain,chain[1:]):require(old['status']=='ACTIVE','TERMINAL_RETRACTION');require(new['row']['nature']==old['row']['nature'],'NATURE_CHANGE');require(new['status']!='RETRACTED' or new['row']==old['row'],'RETRACTION_VALUE')
 definitions={(d['id'],d['version']):d for d in data['definitions']};require(len(definitions)==len(data['definitions']),'DEF_DUPLICATE');defs_digest=digest('definition/1',data['definitions']);commits={};receipts={}
 for r in data['receipts']:
  require(r['space']==m['space_id'] and r['principal']==m['principal_id'],'CROSS_SPACE');require(r['request_id'] not in receipts and r['status']=='COMMITTED','RECEIPT');receipts[r['request_id']]=r
  for ref in r['observations']:key=(ref['observation_id'],ref['revision']);require(key in observations and key not in commits,'RECEIPT_REF');commits[key]=uint(r['data_revision'])
 require(set(commits)==set(observations),'UNCOMMITTED_FACT')
 jobs={j['job_id']:j for j in data['jobs']};require(len(jobs)==len(data['jobs']),'JOB_DUPLICATE');runs={}
 with decimal.localcontext() as ctx:
  ctx.prec=60
  for run in data['runs']:
   require(run['job_id'] in jobs and run['job_id'] not in runs,'RUN_JOB');runs[run['job_id']]=run;job=jobs[run['job_id']];require(job['state']==run['status'],'RUN_STATE');snap=[]
   for chain in chains.values():
    valid=[o for o in chain if commits[(o['observation_id'],o['revision'])]<=uint(run['data_revision'])]
    if valid:snap.append(valid[-1])
   snap.sort(key=lambda o:o['observation_id']);snapshot={'job_id':run['job_id'],'context':job['context'],'data_revision':run['data_revision'],'definitions_digest':run['definitions_digest'],'observations':snap,'explicit_ref':run['explicit_ref']};require(digest('input/1',snapshot)==run['input_digest']==job['payload']['input_digest'],'INPUT_DIGEST');require(run['definitions_digest']==defs_digest,'DEFINITION_DIGEST')
   for result in run['results']:
    d=definitions[(result['definition_id'],result['definition_version'])];inputs=[observations[(r['observation_id'],r['revision'])] for r in result['inputs']];excluded=[observations[(r['observation_id'],r['revision'])] for r in result['excluded']];require(all(o['status']=='ACTIVE' and o['row']['metric_id']==result['metric_id'] and o['row']['time_key']==result['time_key'] and o['row']['nature']==result['nature'] for o in inputs+excluded),'RUN_SCOPE');require(d['operation']=='SCALE_RATIO' and result['unit']==d['to_unit'],'OPERATION')
    expected='CONFLICT' if len(inputs)>1 else 'MISSING' if not inputs else inputs[0]['row']['value_state'];require(result['status']==expected,'RESULT_STATE')
    if expected=='EXACT':v=decimal.Decimal(inputs[0]['row']['value'])*decimal.Decimal(d['numerator'])/decimal.Decimal(d['denominator']);rounded=v.quantize(decimal.Decimal('0.000001'),rounding=decimal.ROUND_HALF_EVEN);require(result['value']==decimal_text(rounded) and result['rounded']==(v!=rounded),'RESULT_VALUE')
    else:require(result['value'] is None and result['rounded'] is False,'NONVALUE')
 audit=data['access_events'];seq=[uint(e['seq']) for e in audit];require(seq==sorted(set(seq)) and (max(seq,default=0)==uint(m['audit_cutoff'])),'AUDIT_CUTOFF');require(all(e['actor']==m['principal_id'] for e in audit),'AUDIT_ACTOR');require(len({c['request'] if 'request' in c else c['request_id'] for c in data['confirmations']})==len(data['confirmations']),'CONFIRMATION_DUPLICATE')
 relationship_closure(m,data,sources,observations,chains,commits,receipts,jobs,runs,definitions)
 complete=all(s['availability']=='AVAILABLE' for s in sources.values());require(m['integrity']==('COMPLETE_WITH_ORIGINALS' if complete else 'COMPLETE_METADATA_ORIGINALS_UNAVAILABLE'),'COMPLETENESS');require(set(files)=={'data.json'}|{f'originals/{sid}.bin' for sid,s in sources.items() if s['availability']=='AVAILABLE'},'FILE_CLOSURE')
 model={'space':space,'sources':sources,'observation_chains':chains,'definitions':list(definitions.values()),'runs':runs,'receipts':receipts,'jobs':jobs,'confirmations':data['confirmations'],'audit':audit,'explanations':[]}
 return {'status':'PASS_TRUSTED_MANIFEST' if trusted_manifest_sha256 is not None else 'INTERNAL_CONSISTENCY_ONLY','verification_profile':'RECONSTRUCTION-VERIFY/2','file_byte_integrity':'MATCHES_MANIFEST','internal_relationships':'VERIFIED','source_set_integrity':'MATCHES_CALLER_TRUSTED_MANIFEST' if trusted_manifest_sha256 is not None else 'UNVERIFIED_TRUSTED_SOURCE_REQUIRED','trust_condition':'Caller must obtain expected manifest SHA-256 from an independently trusted source, outside this package. Self-declared hashes cannot prove source completeness or authenticity.','completeness':m['integrity'],'source_count':len(sources),'observation_versions':len(observations),'run_count':len(runs),'data_sha256':sha(files['data.json']),'logical_model':model}
def relationship_closure(m,data,sources,observations,chains,commits,receipts,jobs,runs,definitions):
 """Closed-world checks for schema 1, not authenticity of self-declared history."""
 audit=data['access_events'];events={e['seq']:e for e in audit};claimed=set()
 require(len(audit)==uint(m['audit_cutoff']) and all(uint(e['seq'])==i for i,e in enumerate(audit,1)),'AUDIT_SEQUENCE_GAP')
 confirmations={c['request']:c for c in data['confirmations']}
 require(len(confirmations)==len(data['confirmations']),'CONFIRMATION_DUPLICATE')
 require(len(receipts)==uint(m['data_revision']) and all(n==i for i,n in enumerate(sorted(uint(r['data_revision']) for r in receipts.values()),1)),'COMMIT_REVISION_CLOSURE')
 def context(c):
  return c['context'] if 'context' in c else {'space':c['space'],'principal':c['principal'],'session':c['session'],'epoch':c['policy_epoch']}
 def claim(e,ctx,op,scope,snapshot,kind):
  require(e['seq'] not in claimed,'AUDIT_MULTIPLE_OWNERS')
  require(ctx['space']==m['space_id'] and ctx['principal']==m['principal_id'],'CONTEXT_IDENTITY')
  require(e['actor']==ctx['principal'] and e['session']==ctx['session'] and e['epoch']==ctx['epoch'] and e['operation']==op and e['scope']==scope and e['snapshot']==snapshot and e['class']==kind and e['decision']=='RELEASE_INTENT','AUDIT_BINDING')
  claimed.add(e['seq'])
 def find_claim(ctx,op,scope,snapshot,kind):
  candidates=[e for e in audit if e['operation']==op and e['scope']==scope and e['snapshot']==snapshot and e['session']==ctx['session'] and e['decision']=='RELEASE_INTENT']
  require(len(candidates)==1,'AUDIT_OWNER_MISSING_OR_AMBIGUOUS');claim(candidates[0],ctx,op,scope,snapshot,kind)
 created_sources=set();used_confirmations=set()
 for rid,r in receipts.items():
  require(rid in confirmations,'COMMITTED_CONFIRMATION_MISSING');c=confirmations[rid];used_confirmations.add(rid);op=c['operation'];ctx=context(c)
  require(op in ['SAVE','CORRECT','RETRACT'] and c['origin'] in ['ENGINEERING','INTERACTIVE_UNVERIFIED'],'CONFIRMATION_OPERATION')
  refs=[(x['observation_id'],x['revision']) for x in r['observations']];require(refs and len(refs)==len(set(refs)),'RECEIPT_SET')
  rows=[observations[x] for x in refs];require(all(o['source_id']==r['source_id'] for o in rows),'RECEIPT_SOURCE')
  if op=='SAVE':
   require(c['source']==r['source_id'] and all(o['revision']=='1' and o['status']=='ACTIVE' for o in rows),'SAVE_HISTORY')
   require(c['selected']==[o['row']['location']['ordinal'] for o in rows] and len(c['selected'])==len(set(c['selected'])),'SELECTED_SET_CLOSURE')
   expected=digest('command/1',{'request':rid,'source':c['source'],'preview':c['preview_digest'],'operation':'SAVE','space':ctx['space'],'principal':ctx['principal']})
   require(sources[r['source_id']]['source_kind']=='CSV' and sources[r['source_id']]['replaces_source'] is None,'SOURCE_CREATION');scope=r['source_id']
  else:
   require(len(rows)==1,'AMEND_SET');o=rows[0];p=c['payload'];scope=p['observation_id']
   require(o['observation_id']==scope and o['previous_revision']==p['expected_revision'] and uint(o['revision'])==uint(p['expected_revision'])+1,'AMEND_HISTORY')
   expected=digest('command/1',{'operation':op,'payload':p,'request':rid,'space':ctx['space'],'principal':ctx['principal']});require(expected==c['payload_digest'],'ACTION_DIGEST')
   previous=observations[(scope,p['expected_revision'])]
   if op=='CORRECT':require(o['status']=='ACTIVE' and sources[r['source_id']]['source_kind']=='MANUAL_CORRECTION' and sources[r['source_id']]['replaces_source']==previous['source_id'] and r['source_id']==rid,'CORRECTION_SOURCE')
   else:require(o['status']=='RETRACTED' and o['source_id']==previous['source_id'],'RETRACTION_SOURCE')
  require(expected==r['command_digest'],'COMMAND_DIGEST')
  if op!='RETRACT':require(r['source_id'] not in created_sources,'SOURCE_MULTIPLE_CREATORS');created_sources.add(r['source_id'])
  find_claim(ctx,op,scope,r['data_revision'],'BUSINESS')
 require(created_sources==set(sources),'SOURCE_CREATOR_CLOSURE')
 for jid,j in jobs.items():
  require(j['state'] in ['PENDING','PUBLISHED','STALE','CANCELLED','FAILED','INTERRUPTED','DELIVERY_UNKNOWN'],'JOB_STATE');require(jid==j['job_id'] and ID.fullmatch(jid) and j['audit_seq'] in events,'JOB_AUDIT_MISSING');ctx=j['context'];kind=j['kind']
  require(uint(j['snapshot'])<=uint(m['data_revision']),'JOB_SNAPSHOT')
  if kind=='COMPUTE':
   claim(events[j['audit_seq']],ctx,'COMPUTE','ALL_CURRENT',j['snapshot'],'BUSINESS')
   require((jid in runs) if j['state'] in ['PUBLISHED','STALE'] else (jid not in runs) if j['state'] in ['PENDING','FAILED','INTERRUPTED'] else j['state']=='CANCELLED','JOB_RUN_CLOSURE')
  else:
   require(kind=='MAINTENANCE' and jid in confirmations,'MAINTENANCE_CONFIRMATION_MISSING');c=confirmations[jid];used_confirmations.add(jid);op=c['operation']
   require(c['context']==ctx and op==j['payload']['format'] and op in ['EXPORT_JSON','EXPORT_CSV','BACKUP'] and j['payload']['target_id']==jid and c['payload']['data_revision']==j['snapshot'],'MAINTENANCE_BINDING')
   require(c['payload_digest']==digest('command/1',{'operation':op,'payload':c['payload'],'request':jid,'space':ctx['space'],'principal':ctx['principal']}),'ACTION_DIGEST')
   claim(events[j['audit_seq']],ctx,op,'COMPLETE_SPACE',j['snapshot'],'MAINTENANCE')
 for rid,c in confirmations.items():
  if rid in used_confirmations:continue
  require(c['operation']=='RESTORE','ORPHAN_CONFIRMATION');ctx=context(c)
  require(c['payload_digest']==digest('command/1',{'operation':'RESTORE','payload':c['payload'],'request':rid,'space':ctx['space'],'principal':ctx['principal']}),'ACTION_DIGEST')
  candidates=[e for e in audit if e['operation']=='RESTORE' and e['session']==ctx['session'] and e['decision']=='RELEASE_INTENT'];require(len(candidates)==1,'RESTORE_AUDIT')
  claim(candidates[0],ctx,'RESTORE','COMPLETE_SPACE',candidates[0]['snapshot'],'MAINTENANCE')
 producers={'SAVE','CORRECT','RETRACT','COMPUTE','EXPORT_JSON','EXPORT_CSV','BACKUP','RESTORE'}
 require({e['seq'] for e in audit if e['operation'] in producers and e['decision']=='RELEASE_INTENT'}==claimed,'AUDIT_RECORD_SET_CLOSURE')
 for jid,run in runs.items():
  j=jobs[jid];require(j['kind']=='COMPUTE' and run['data_revision']==j['snapshot'],'RUN_SNAPSHOT')
  snap=[]
  for chain in chains.values():
   valid=[o for o in chain if commits[(o['observation_id'],o['revision'])]<=uint(run['data_revision'])]
   if valid and valid[-1]['status']=='ACTIVE':snap.append(valid[-1])
  groups={}
  for o in sorted(snap,key=lambda o:o['observation_id']):
   row=o['row'];groups.setdefault((row['metric_id'],row['nature'],row['time_key']),[]).append(o)
  explicit=run['explicit_ref']
  if explicit is not None:
   groups={k:v for k,v in groups.items() if any(o['observation_id']==explicit for o in v)};require(len(groups)==1,'EXPLICIT_REFERENCE')
  keys=[(v['metric_id'],v['nature'],v['time_key']) for v in run['results']]
  require(len(keys)==len(set(keys)) and set(keys)==set(groups),'RESULT_SET_CLOSURE')
  for result in run['results']:
   key=(result['metric_id'],result['nature'],result['time_key']);rows=groups[key]
   ref=lambda o:{'observation_id':o['observation_id'],'revision':o['revision']}
   expected=[ref(o) for o in rows if explicit is None or o['observation_id']==explicit];excluded=[ref(o) for o in rows if explicit is not None and o['observation_id']!=explicit]
   require(result['inputs']==expected and result['excluded']==excluded,'RESULT_INPUT_SET_CLOSURE')
   defs=[d for d in definitions.values() if d['metric_id']==key[0]];require(len(defs)==1,'DEFINITION_SET')
   require((result['definition_id'],result['definition_version'])==(defs[0]['id'],defs[0]['version']) and all(o['row']['unit']==defs[0]['from_unit'] for o in rows),'RESULT_DEFINITION')

def main():
 if sys.argv[1]!='self-check':raise SystemExit('Only registered self-check command supported')
 journeys=[p for p in sorted((D/'runs').glob('*/journey.json'))];require(bool(journeys),'NO_JOURNEY');journey=json.loads(journeys[-1].read_text());package=pathlib.Path(journey['export-json']);result=reconstruct(package)
 require(result['source_count']==2 and result['observation_versions']==2,'JOURNEY_EXPECTATION');tag=datetime.datetime.now(datetime.timezone.utc).strftime('%Y%m%dT%H%M%S%fZ');dest=RUN/'attempts'/('reconstruction-'+tag);dest.mkdir();(dest/'logical-model.json').write_text(canonical(result.pop('logical_model')))
 mutations=[]
 for name,mutate in [('missing-file',lambda p:(p/'data.json').unlink()),('corrupt-byte',lambda p:(p/'data.json').write_bytes((p/'data.json').read_bytes()+b' '))]:
  bad=RUN/'exports'/('bad-'+name+'-'+tag);shutil.copytree(package,bad);mutate(bad)
  try:reconstruct(bad)
  except (ValueError,FileNotFoundError) as e:mutations.append({'case':name,'rejected':True,'reason':str(e)})
  else:raise AssertionError(name)
 for name in ['duplicate-id','cross-space','missing-relation','explanation-as-fact','path-traversal','unknown-field']:
  bad=RUN/'exports'/('bad-'+name+'-'+tag);shutil.copytree(package,bad);m=parse((bad/'manifest.json').read_bytes());d=parse((bad/'data.json').read_bytes())
  if name=='duplicate-id':d['observations'].append(d['observations'][0])
  elif name=='cross-space':d['receipts'][0]['space']='0'*32
  elif name=='missing-relation':d['observations'][0]['source_id']='0'*32
  elif name=='explanation-as-fact':d['observations'][0]['layer']='EXPLANATION'
  elif name=='path-traversal':m['files'][0]['path']='../outside.bin'
  elif name=='unknown-field':d['unexpected']='not admitted'
  body=canonical(d).encode();(bad/'data.json').write_bytes(body)
  for f in m['files']:
   if f['path']=='data.json':f['bytes']=str(len(body));f['sha256']=sha(body)
  (bad/'manifest.json').write_text(canonical(m))
  try:reconstruct(bad)
  except (ValueError,KeyError,FileNotFoundError) as e:mutations.append({'case':name,'rejected':True,'reason':str(e)})
  else:raise AssertionError(name)
 out=D/'reconstruction'/tag;out.mkdir(parents=True);(out/'result.json').write_text(json.dumps(result|{'classification':'ENGINEERING','human':'NOT_RUN','package':str(package),'logical_model':str(dest/'logical-model.json'),'mutations':mutations},indent=2));print(json.dumps({'status':result['status'],'evidence':str(out.relative_to(ROOT))}))
if __name__=='__main__':main()
