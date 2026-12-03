#!/usr/bin/env python3
"""Independent public-format logical reconstruction. No Rust imports or SQLite writes."""
import csv,datetime,decimal,hashlib,io,json,pathlib,re,shutil,sys
ROOT=pathlib.Path(__file__).resolve().parents[1]
RUN=pathlib.Path('/PTDS_LOCAL_HOME/Downloads/PTDS-Rust-R02-Synthetic-Run-01')
OURA_RUN=pathlib.Path('/PTDS_LOCAL_HOME/Downloads/PTDS-Rust-R02-Oura-Synthetic-Run-01')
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
def reconstruct(package, *, trusted_manifest_sha256=None, trusted_publication_digest=None, owner_package_root=None):
 require(owner_package_root is None or (owner_package_root.is_absolute() and owner_package_root.resolve()==owner_package_root and package.parent==owner_package_root),'OWNER_PACKAGE_ROOT')
 require(package.is_absolute() and ((owner_package_root is not None) or any(package.is_relative_to(RUN/part/'exports') for part in ['A','B1','C']) or package.is_relative_to(OURA_RUN/'exports') or (package.parent.name=='exports' and package.parent.parent.parent==pathlib.Path('/PTDS_LOCAL_HOME/Downloads/PTDS-Rust-R02-Oura-O3-Synthetic-Run-01'))) and package.resolve()==package,'PACKAGE_SCOPE')
 manifest_bytes=read_file(package/'manifest.json')
 if trusted_manifest_sha256 is not None:require(isinstance(trusted_manifest_sha256,str) and re.fullmatch('[0-9a-f]{64}',trusted_manifest_sha256) and sha(manifest_bytes)==trusted_manifest_sha256,'TRUSTED_MANIFEST_MISMATCH')
 m=parse(manifest_bytes);require(trusted_publication_digest is None or digest('export/1',m)==trusted_publication_digest,'TRUSTED_PUBLICATION_MISMATCH');require((m['format'],m['schema'],m['contract']) in [('JSON-PACKAGE/2','2','0.3.0'),('JSON-PACKAGE/3','3','0.4.0'),('JSON-PACKAGE/4','4','0.5.0'),('JSON-PACKAGE/5','5','0.6.0'),('JSON-PACKAGE/6','6','0.7.0'),('JSON-PACKAGE/7','7','0.8.0'),('JSON-PACKAGE/8','8','0.9.0')],'FORMAT');require(m['scope']=='COMPLETE_SPACE','SCOPE');require(set(m)==({'format','contract','schema','canonical','numeric','time','package_id','space_id','principal_id','data_revision','audit_cutoff','scope','integrity','spreadsheet_safe','encoding','omitted','files','complete_json_manifest_digest','history_revision','branch_id','policy_epoch','snapshot_protocol','snapshot_operation_state','entity_sets_digest'}|({'admission','admission_digest'} if m['schema'] in ['5','6','7','8'] else set())),'MANIFEST_FIELDS')
 require(owner_package_root is None or m['schema'] in ['6','7','8'],'OWNER_PACKAGE_VERSION')
 files={}
 for f in m['files']:
  name=f['path'];require(name=='data.json' or re.fullmatch(r'originals/[0-9a-f]{32}\.bin',name),'FILE_PATH');require(name not in files,'DUP_FILE');b=read_file(package/name);require(len(b)==uint(f['bytes']) and sha(b)==f['sha256'],'FILE_INTEGRITY');files[name]=b
 require('data.json' in files,'DATA_MISSING');data=parse(files['data.json']);require(canonical(data).encode()==files['data.json'],'NONCANONICAL');require(set(data)==({'space','sources','observations','definitions','runs','confirmations','receipts','jobs','access_events','explanations'}|({'grant_history','grant_controls','batch_intents','batch_receipts','ingest_events'} if m['schema'] in ['3','4','5','6','7','8'] else set())|({'provider_permissions','provider_pages','provider_versions','provider_receipts'} if m['schema'] in ['4','5','6','7','8'] else set())|({'connect_apps','connect_policies','connect_connections'} if m['schema'] in ['7','8'] else set())),'DATA_FIELDS');require(data['explanations']==[],'EXPLANATION_NOT_FACT');space=data['space'];require(space['space_id']==m['space_id'] and space['principal_id']==m['principal_id'] and space['data_revision']==m['data_revision'] and space['audit_cutoff']==m['audit_cutoff'],'SPACE_BINDING')
 if m['schema']=='8':require(space['schema']=='8' and space['contract']=='0.9.0' and space['policy']=='R02-PROFILE/4','SPACE_VERSION_IDENTITY')
 verify_sets(m,data)
 if m['schema'] in ['5','6','7','8']:verify_admission(m,data)
 candidates={c['source']:c['candidate'] for c in data['confirmations'] if c['operation']=='SAVE'}
 sources={};raw_rows={};total=0
 for s in data['sources']:
  require(set(s)=={'source_id','original_id','locator_ids','source_kind','content_sha256','byte_length','availability','unavailable_reason','locations','bom','replaces_source','recorded_at'},'SOURCE_FIELDS');sid=s['source_id'];require(ID.fullmatch(sid) and sid not in sources,'SOURCE_ID');sources[sid]=s;filename=f'originals/{sid}.bin'
  if s['availability']=='UNAVAILABLE':require(filename not in files,'UNAVAILABLE_NOT_EMPTY');continue
  require(s['availability']=='AVAILABLE' and filename in files,'ORIGINAL_MISSING');b=files[filename];require(sha(b)==s['content_sha256'] and len(b)==uint(s['byte_length']),'ORIGINAL_INTEGRITY');total+=len(b);cursor=3 if s['bom'] else 0;require(not s['bom'] or b[:3]==b'\xef\xbb\xbf','BOM');ordinal=0;physical_line=1
  require(len(s['locations'])==len(s['locator_ids']) and len(s['locator_ids'])==len(set(s['locator_ids'])),'LOCATOR_SET')
  candidate=candidates.get(sid)
  if s['source_kind']=='SYNTHETIC_EVENT':
   require(m['schema'] in ['3','4','5','6','7','8'] and candidate is None and s['original_id']==sid and not s['bom'] and s['replaces_source'] is None,'SYNTHETIC_SOURCE')
   payload=parse(b);require(set(payload)=={'format','metric_id','value','unit'} and payload['format']=='PTDS-SYNTHETIC-EVENT/1' and len(b)<=512,'EVENT_FORMAT')
   units={'EXAMPLE.DURATION':'ms','EXAMPLE.LENGTH':'cm'};require(payload['metric_id'] in units and payload['unit']==units[payload['metric_id']] and isinstance(payload['value'],str) and NUMBER.fullmatch(payload['value']) and decimal.Decimal(payload['value'])>=0,'EVENT_VALUE')
   require(len(s['locations'])==1 and s['locator_ids']==[sid+':locator:0'],'EVENT_LOCATORS');loc=s['locations'][0];check_event_locator(loc,sid,len(b))
   raw_rows[(sid,'1')]={**dict.fromkeys(HEADER,''),'metric_id':payload['metric_id'],'value':payload['value'],'unit':payload['unit'],'value_state':'EXACT','nature':'SYNTHETIC','trust_tier':'UNASSESSED','time_kind':'UNKNOWN','canonical_value':decimal_text(decimal.Decimal(payload['value'])),'location':loc,'ordinal':'1','locator_id':sid+':locator:0','time_key':'UNKNOWN'}
  elif s['source_kind']=='PROVIDER_API':
   require(m['schema'] in ['4','5','6','7','8'] and candidate is None,'PROVIDER_SCHEMA');raw_rows.update(provider_source_rows(s,b,data))
  elif s['source_kind']=='IMAGE_OCR':
   require(candidate is not None and candidate['origin_kind']=='GENERATED_DOCUMENT' and candidate['extraction'] is not None,'IMAGE_EVIDENCE')
   require(b[:8]==b'\x89PNG\r\n\x1a\n' and b[12:16]==b'IHDR','PNG');w=int.from_bytes(b[16:20],'big');h=int.from_bytes(b[20:24],'big');require(0<w and 0<h and w*h<=4_000_000,'IMAGE_LIMIT')
   require(candidate['original']['dimensions']==[str(w),str(h)] and candidate['original']['media_type']=='image/png','DIMENSION_AUTHORITY')
   extraction=candidate['extraction'];require(all(extraction[k] for k in ['extraction_id','engine','engine_version','runtime_identity','model_identity','config_identity','mapping_version']),'EXTRACTION_IDENTITY');tokens={t['id']:t for t in extraction['tokens']};require(len(tokens)==len(extraction['tokens']),'TOKEN_DUPLICATE');require(len(extraction['mappings'])==len(candidate['base_rows']),'MAPPING_SET')
   for token in tokens.values():check_image_locator(token['location'],w,h)
   for row,mapping in zip(candidate['base_rows'],extraction['mappings']):
    check_image_locator(row['location'],w,h);require(mapping['ordinal']==row['ordinal'] and mapping['metric_token'] in tokens and row['value']==tokens[mapping['value_token']]['text'] and row['unit']==tokens[mapping['unit_token']]['text'] and row['location']==tokens[mapping['value_token']]['location'],'MAPPING_RELATION');raw_rows[(sid,row['ordinal'])]=row
   for loc in s['locations']:check_image_locator(loc,w,h)
  else:
   require(s['source_kind'] in ['CSV','MANUAL_CORRECTION'],'SOURCE_KIND')
   for typed in s['locations']:
    require(typed['type']=='CSV_RECORD' and set(typed)=={'type','span'},'LOCATOR_TYPE');loc=typed['span'];start,end=uint(loc['byte_start']),uint(loc['byte_end']);require(start==cursor and start<end<=len(b),'LOCATION_COVERAGE');cursor=end;span=b[start:end];newlines=span.count(b'\n');require(uint(loc['line_start'])==physical_line and uint(loc['line_end'])==physical_line+newlines-(1 if span.endswith(b'\n') else 0),'PHYSICAL_LINES');physical_line+=newlines
    if loc['kind']=='GAP':require(span in [b'\n',b'\r\n'],'GAP');continue
    records=list(csv.reader(io.StringIO(span.decode(),newline=''),strict=True));require(len(records)==1 and len(records[0])==12,'CSV_SPAN')
    if loc['kind']=='HEADER':require(records[0]==HEADER,'HEADER');continue
    require(loc['kind']=='DATA','LOCATION_KIND');ordinal+=1;require(uint(loc['ordinal'])==ordinal,'ORDINAL');row=dict(zip(HEADER,records[0]))|{'location':typed,'ordinal':str(ordinal),'locator_id':s['locator_ids'][s['locations'].index(typed)]};row['time_key']=time_key(row);row['canonical_value']=decimal_text(decimal.Decimal(row['value'])) if row['value_state']=='EXACT' else None;raw_rows[(sid,str(ordinal))]=row
   require(cursor==len(b),'LOCATION_COVERAGE')
  if m['schema'] in ['6','7','8'] and space['admission']['nature']=='REAL':require(s['source_kind'] in ['PROVIDER_API','MANUAL_CORRECTION'],'REAL_SOURCE_KIND')
  if candidate is not None:
   require(candidate['source_kind']==s['source_kind'] and candidate['original']['sha256']==sha(b) and candidate['original']['byte_length']==str(len(b)) and candidate['locations']==s['locations'] and candidate['locator_ids']==s['locator_ids'] and candidate['original']['original_id']==s['original_id'],'CANDIDATE_SOURCE')
   require(ID.fullmatch(candidate['original']['original_id']) and candidate['original']['availability']=='AVAILABLE','ORIGINAL_ID')
   baseline=[raw_rows[(sid,str(i+1))] for i in range(len(candidate['base_rows']))];require(baseline==candidate['base_rows'],'BASE_ROWS')
   replay=json.loads(json.dumps(baseline));previous=0;edit_ids=set()
   for edit in candidate['edits']:
    n=uint(edit['ordinal']);revision=uint(edit['from_revision']);require(1<=n<=len(replay) and revision>previous and edit['edit_id'] not in edit_ids and bool(edit['reason']),'EDIT_SEQUENCE');edit_ids.add(edit['edit_id']);previous=revision
    require(replay[n-1]==edit['before'],'EDIT_BEFORE');after=edit['after'];field=edit['field'];require(field in ['value','unit','metric_id'],'EDIT_FIELD')
    allowed={field,'value_state','canonical_value'};require(all(after[k]==replay[n-1][k] for k in after if k not in allowed),'EDIT_SCOPE');replay[n-1]=after
   require(replay==candidate['rows'],'EDIT_CHAIN');require([r['ordinal'] for r in replay]==[str(i+1) for i in range(len(replay))],'CANDIDATE_ORDER')
   for row in replay:raw_rows[(sid,row['ordinal'])]=row
 require(total<=100*1024*1024,'SPACE_RAW_LIMIT');observations={};chains={}
 for o in data['observations']:
  require(set(o)=={'observation_id','revision','source_id','status','previous_revision','recorded_at','row'},'OBS_FIELDS');oid=o['observation_id'];rev=uint(o['revision']);key=(oid,str(rev));require(ID.fullmatch(oid) and rev>0 and key not in observations,'OBS_ID');require(o['source_id'] in sources,'SOURCE_REF');row=o['row'];require(row['nature']==(space['admission']['nature'] if m['schema'] in ['6','7','8'] else 'SYNTHETIC'),'NATURE');require(set(row)==set(HEADER)-{'value'}|{'value','canonical_value','time_key','location','ordinal','locator_id'},'ROW_FIELDS')
  if sources[o['source_id']]['availability']=='AVAILABLE':
   raw=raw_rows[(o['source_id'],row['ordinal'])];require(all(row[k]==raw[k] for k in HEADER) and row['location']==raw['location'],'RAW_RELATION')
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
 for r in data.get('batch_receipts',[])+data.get('provider_receipts',[]):
  for ref in r['observations']:
   key=(ref['observation_id'],ref['revision']);require(key in observations and key not in commits,'BATCH_OBSERVATION_REF');commits[key]=uint(r['data_revision'])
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
 if m['schema'] in ['7','8']:
  for c in data['confirmations']:
   require(c['dictionary']==defs_digest and c['rules']==defs_digest and c['numeric']=='NUM-DEC18-S6/1' and c['time_profile']=='TIME-FIXED-OFFSET/1' and c['selection_profile']=='EXPLICIT_REF/1','CONFIRMATION_PROFILE')
 relationship_closure(m,data,sources,observations,chains,commits,receipts,jobs,runs,definitions)
 complete=all(s['availability']=='AVAILABLE' for s in sources.values());require(m['integrity']==('COMPLETE_WITH_ORIGINALS' if complete else 'COMPLETE_METADATA_ORIGINALS_UNAVAILABLE'),'COMPLETENESS');require(set(files)=={'data.json'}|{f'originals/{sid}.bin' for sid,s in sources.items() if s['availability']=='AVAILABLE'},'FILE_CLOSURE')
 model={'space':space,'sources':sources,'observation_chains':chains,'definitions':list(definitions.values()),'runs':runs,'receipts':receipts,'jobs':jobs,'confirmations':data['confirmations'],'audit':audit,'explanations':[]}
 return {'status':'PASS_TRUSTED_PACKAGE' if trusted_manifest_sha256 is not None or trusted_publication_digest is not None else 'INTERNAL_CONSISTENCY_ONLY','verification_profile':'RECONSTRUCTION-VERIFY/'+m['schema'],'file_byte_integrity':'MATCHES_MANIFEST','internal_relationships':'VERIFIED','source_set_integrity':'MATCHES_CALLER_TRUSTED_PACKAGE_NOT_INDEPENDENT_DB_SET' if trusted_manifest_sha256 is not None or trusted_publication_digest is not None else 'UNVERIFIED_TRUSTED_SOURCE_REQUIRED','trust_condition':'Caller must obtain expected manifest SHA-256 from an independently trusted source, outside this package. Self-declared hashes cannot prove source completeness or authenticity.','completeness':m['integrity'],'source_count':len(sources),'observation_versions':len(observations),'run_count':len(runs),'data_sha256':sha(files['data.json']),'logical_model':model|{k:data[k] for k in ['grant_history','grant_controls','batch_intents','batch_receipts','ingest_events','provider_permissions','provider_pages','provider_versions','provider_receipts','connect_apps','connect_policies','connect_connections'] if k in data}}
def relationship_closure(m,data,sources,observations,chains,commits,receipts,jobs,runs,definitions):
 """Schema2 closed-world relations, not authenticity of self-declared history."""
 audit=data['access_events'];events={e['seq']:e for e in audit};claimed=set()
 require(len(audit)==uint(m['audit_cutoff']) and all(uint(e['seq'])==i for i,e in enumerate(audit,1)),'AUDIT_SEQUENCE_GAP')
 confirmations={c['request']:c for c in data['confirmations']}
 require(len(confirmations)==len(data['confirmations']),'CONFIRMATION_DUPLICATE')
 require(len(receipts)+len(data.get('batch_receipts',[]))+len(data.get('provider_receipts',[]))==uint(m['data_revision']) and all(n==i for i,n in enumerate(sorted(uint(r['data_revision']) for r in list(receipts.values())+data.get('batch_receipts',[])+data.get('provider_receipts',[])),1)),'COMMIT_REVISION_CLOSURE')
 def context(c):
  return c['context'] if 'context' in c else {'space':c['space'],'principal':c['principal'],'session':c['session'],'epoch':c['policy_epoch'],'branch':c['branch']}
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
   require(c['selected']==[o['row']['ordinal'] for o in rows] and len(c['selected'])==len(set(c['selected'])),'SELECTED_SET_CLOSURE')
   require(sorted(c['selected']+c['excluded'],key=uint)==[str(i+1) for i in range(len(c['candidate']['rows']))] and not set(c['selected'])&set(c['excluded']),'FULL_SELECTION_SET')
   require(all(edit['actor']==ctx['principal'] and edit['session']==ctx['session'] for edit in c['candidate']['edits']),'EDIT_ACTOR')
   expected=digest('command/1',{'request':rid,'source':c['source'],'preview':c['preview_digest'],'operation':'SAVE','space':ctx['space'],'principal':ctx['principal']})
   require(sources[r['source_id']]['source_kind'] in ['CSV','IMAGE_OCR'] and sources[r['source_id']]['replaces_source'] is None,'SOURCE_CREATION');scope=r['source_id']
  else:
   require(len(rows)==1,'AMEND_SET');o=rows[0];p=c['payload'];scope=p['observation_id']
   require(o['observation_id']==scope and o['previous_revision']==p['expected_revision'] and uint(o['revision'])==uint(p['expected_revision'])+1,'AMEND_HISTORY')
   expected=digest('command/1',{'operation':op,'payload':p,'request':rid,'space':ctx['space'],'principal':ctx['principal'],'branch':ctx['branch']});require(expected==c['payload_digest'],'ACTION_DIGEST')
   previous=observations[(scope,p['expected_revision'])]
   if op=='CORRECT':require(o['status']=='ACTIVE' and sources[r['source_id']]['source_kind']=='MANUAL_CORRECTION' and sources[r['source_id']]['replaces_source']==previous['source_id'] and r['source_id']==rid,'CORRECTION_SOURCE')
   else:require(o['status']=='RETRACTED' and o['source_id']==previous['source_id'],'RETRACTION_SOURCE')
  require(expected==r['command_digest'],'COMMAND_DIGEST')
  if op!='RETRACT':require(r['source_id'] not in created_sources,'SOURCE_MULTIPLE_CREATORS');created_sources.add(r['source_id'])
  find_claim(ctx,op,scope,r['data_revision'],'BUSINESS')
  require(r['audit_seq'] in claimed and events[r['audit_seq']]['history_snapshot']==r['history_revision'] and events[r['audit_seq']]['branch_snapshot']==r['branch_id']==ctx['branch'],'RECEIPT_AUDIT_HISTORY')
 if m['schema'] in ['3','4','5','6','7','8']:
  c_sources,c_confirmations,c_audits=continuous_closure(m,data,sources,observations,events)
  require(not created_sources&c_sources and not used_confirmations&c_confirmations and not claimed&c_audits,'CONTINUOUS_MULTIPLE_OWNER');created_sources|=c_sources;used_confirmations|=c_confirmations;claimed|=c_audits
 if m['schema'] in ['4','5','6','7','8']:
  p_sources,p_confirmations,p_audits=provider_closure(m,data,sources,observations,events)
  require(not created_sources&p_sources and not used_confirmations&p_confirmations and not claimed&p_audits,'PROVIDER_MULTIPLE_OWNER');created_sources|=p_sources;used_confirmations|=p_confirmations;claimed|=p_audits
 require(created_sources==set(sources),'SOURCE_CREATOR_CLOSURE')
 for jid,j in jobs.items():
  if j['kind'].startswith('PROVIDER_'):require(m['schema'] in ['4','5','6','7','8'],'PROVIDER_SCHEMA');continue
  if j['kind']=='ADMISSION':
   require(m['schema'] in ['5','6','7','8'],'ADMISSION_SCHEMA');c=confirmations[jid];used_confirmations.add(jid);claim(events[j['audit_seq']],j['context'],'CREATE_SPACE','COMPLETE_SPACE',j['snapshot'],'MAINTENANCE');continue
  require(j['state'] in ['PENDING','PUBLISHED','STALE','CANCELLED','FAILED','INTERRUPTED','DELIVERY_UNKNOWN'],'JOB_STATE');require(jid==j['job_id'] and ID.fullmatch(jid) and j['audit_seq'] in events,'JOB_AUDIT_MISSING');ctx=j['context'];kind=j['kind']
  require(uint(j['snapshot'])<=uint(m['data_revision']),'JOB_SNAPSHOT')
  if kind=='COMPUTE':
   claim(events[j['audit_seq']],ctx,'COMPUTE','ALL_CURRENT',j['snapshot'],'BUSINESS')
   require((jid in runs) if j['state'] in ['PUBLISHED','STALE'] else (jid not in runs) if j['state'] in ['PENDING','FAILED','INTERRUPTED'] else j['state']=='CANCELLED','JOB_RUN_CLOSURE')
  else:
   require(kind=='MAINTENANCE' and jid in confirmations,'MAINTENANCE_CONFIRMATION_MISSING');c=confirmations[jid];used_confirmations.add(jid);op=c['operation']
   require(c['context']==ctx and op==j['payload']['format'] and op in ['EXPORT_JSON','EXPORT_CSV','BACKUP','RESTORE'] and j['payload']['target_id']==jid and (op=='RESTORE' or c['payload']['data_revision']==j['snapshot']),'MAINTENANCE_BINDING')
   require(c['payload_digest']==digest('command/1',{'operation':op,'payload':c['payload'],'request':jid,'space':ctx['space'],'principal':ctx['principal'],'branch':ctx['branch']}),'ACTION_DIGEST')
   claim(events[j['audit_seq']],ctx,op,'COMPLETE_SPACE',j['snapshot'],'MAINTENANCE')
 for rid,c in confirmations.items():
  if rid in used_confirmations:continue
  require(c['operation']=='RESTORE','ORPHAN_CONFIRMATION');ctx=context(c)
  require(c['payload_digest']==digest('command/1',{'operation':'RESTORE','payload':c['payload'],'request':rid,'space':ctx['space'],'principal':ctx['principal'],'branch':ctx['branch']}),'ACTION_DIGEST')
  candidates=[e for e in audit if e['operation']=='RESTORE' and e['session']==ctx['session'] and e['decision']=='RELEASE_INTENT'];require(len(candidates)==1,'RESTORE_AUDIT')
  claim(candidates[0],ctx,'RESTORE','COMPLETE_SPACE',candidates[0]['snapshot'],'MAINTENANCE')
 producers={'SAVE','CORRECT','RETRACT','COMPUTE','EXPORT_JSON','EXPORT_CSV','BACKUP','RESTORE'}|({'GRANT_START','GRANT_PAUSE','GRANT_RESUME','GRANT_REVOKE','GRANT_DISCONNECT','GRANT_EXPIRE','GRANT_CLOSE','GRANT_RESTART','GRANT_RESTORE','INGEST_INTENT','INGEST_COMMIT','INGEST_TERMINAL'} if m['schema'] in ['3','4','5','6','7','8'] else set())
 if m['schema'] in ['4','5','6','7','8']:producers|={'PROVIDER_CONTROL','PROVIDER_PERMISSION','PROVIDER_INTENT','PROVIDER_COMMIT','PROVIDER_TERMINAL','PROVIDER_TOKEN_INTENT'}
 if m['schema'] in ['5','6','7','8']:producers|={'CREATE_SPACE','RETIRE_ASSETS'}
 if m['schema'] in ['6','7','8']:producers.add('PROVIDER_CHECK')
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


def verify_connect(data,p):
 require(set(p)=={'app','policy'},'CONNECT_PROFILE')
 require(data['connect_apps']==[p['app']] and data['connect_policies']==[p['policy']],'CONNECT_VERSION_SET')
 a=p['app'];policy=p['policy']
 require(set(a)=={'app_id','version','providers'} and isinstance(a['app_id'],str) and 0<len(a['app_id'].encode())<=128,'CONNECT_APP_FIELDS')
 require(set(policy)=={'policy_id','version','rights_basis','foreground_only','retention_deadline','export','encrypted_backup','isolated_restore'} and isinstance(policy['policy_id'],str) and len(policy['policy_id'])>0,'CONNECT_POLICY_FIELDS')
 production=a['version']=='2'
 if production:
  require(data['space']['schema']=='8' and data['space']['admission']['environment']=='PRODUCTION' and data['space']['admission']['nature']=='REAL','CONNECT_PRODUCTION_PROFILE')
  require(all(re.fullmatch('[A-Za-z0-9._-]{1,128}',x) for x in [a['app_id'],policy['policy_id']]),'CONNECT_PRODUCTION_ID')
  require(policy['version']=='2' and re.fullmatch('[0-9a-f]{64}',policy['rights_basis']) and policy['rights_basis']==data['space']['admission']['rights_basis'],'CONNECT_RIGHTS')
  require(len(a['providers'])==1,'CONNECT_PROVIDERS')
  provider=a['providers'][0]
  require(set(provider)=={'id','status','scopes','collections','client_id','subject_strategy'},'CONNECT_PROVIDER_FIELDS')
  require(provider['id']=='OURA' and provider['status']=='AVAILABLE' and provider['scopes']==['daily'] and provider['collections']==['daily_activity','sleep'] and provider['subject_strategy']=='NEW_CONNECTION_ON_NEW_LOGIN' and re.fullmatch('[A-Za-z0-9._-]{1,128}',provider['client_id']) and not provider['client_id'].startswith('SYNTHETIC-'),'CONNECT_PROVIDER_CONFIGURATION')
 else:
  expected_providers={
   'OURA':('SYNTHETIC_AVAILABLE',['daily'],['daily_activity','sleep'],'NEW_CONNECTION_ON_NEW_LOGIN'),
   'WHOOP':('SYNTHETIC_AVAILABLE',['offline','read:sleep'],['sleep'],'VERIFIED_SYNTHETIC_SUBJECT'),
   'GARMIN':('NOT_IMPLEMENTED',[],[],'NONE')}
  for provider in a['providers']:
   require(set(provider)=={'id','status','scopes','collections','client_id','subject_strategy'},'CONNECT_PROVIDER_FIELDS')
   require(provider['id'] in expected_providers and isinstance(provider['client_id'],str) and provider['client_id'].startswith('SYNTHETIC-'),'CONNECT_PROVIDER_CONFIGURATION')
   require((provider['status'],provider['scopes'],provider['collections'],provider['subject_strategy'])==expected_providers[provider['id']],'CONNECT_PROVIDER_CONFIGURATION')
  providers={r['id']:r for r in a['providers']}
  require(set(providers)=={'OURA','WHOOP','GARMIN'} and len(a['providers'])==3 and a['version']==policy['version']=='1','CONNECT_PROVIDERS')
  require(policy['rights_basis']=='SELF_AUTHORED_FIXTURES/1' and policy['retention_deadline'] is None and all(policy[k] is True for k in ['foreground_only','export','encrypted_backup','isolated_restore']),'CONNECT_RIGHTS')
 require(policy['retention_deadline'] is None and all(policy[k] is True for k in ['foreground_only','export','encrypted_backup','isolated_restore']),'CONNECT_RIGHTS')
 jobs={j['job_id']:j for j in data['jobs'] if j['kind']=='PROVIDER_TOKEN'}
 rows=data['connect_connections'];require(len(rows)==len(jobs) and {r['token_request'] for r in rows}==set(jobs),'CONNECT_TOKEN_CLOSURE')
 groups={}
 for r in rows:
  require(set(r)=={'connection_id','generation','provider','app_id','app_version','policy_id','policy_version','installation','token_request'},'CONNECT_FIELDS')
  require((r['app_id'],r['app_version'],r['policy_id'],r['policy_version'])==(a['app_id'],a['version'],policy['policy_id'],policy['version']),'CONNECT_VERSION_REFERENCE')
  require(r['provider'] in (['OURA'] if production else ['OURA','WHOOP']) and re.fullmatch('[0-9a-f]{32}',r['installation']),'CONNECT_INSTALLATION')
  j=jobs[r['token_request']];q=j['payload']
  if j['state']=='PUBLISHED':require(q.get('scope_evidence') in (['EXPLICIT_WHOOP_SLEEP'] if r['provider']=='WHOOP' else ['EXPLICIT_DAILY','REQUESTED_DAILY_RFC6749_5_1']),'CONNECT_SCOPE_PROVIDER')
  require((q['connection_id'],q['connection_generation'])==(r['connection_id'],r['generation']),'CONNECT_JOB_REFERENCE')
  g=uint(r['generation']);require(g>0 and (q['operation']=='EXCHANGE' if g==1 else q['operation'] in (['REFRESH','REAUTHORIZE'] if r['provider']=='WHOOP' else ['REFRESH'])),'CONNECT_GENERATION')
  groups.setdefault(r['connection_id'],[]).append(r)
 for group in groups.values():
  require(sorted(uint(r['generation']) for r in group)==list(range(1,len(group)+1)) and len({(r['provider'],r['installation']) for r in group})==1,'CONNECT_GENERATION_SET')
 for j in data['jobs']:
  if j['kind']=='PROVIDER_SYNC':
   plan=j['payload']['plan'];require(any(r['connection_id']==plan['connection_id'] and r['generation']==plan['connection_generation'] for r in rows),'CONNECT_SYNC_REFERENCE')

def verify_admission(m,data):
 p=data['space']['admission']
 expected={'format':'PTDS-ASSET-PROFILE/1','nature':'SYNTHETIC','purpose':'LOCAL_SYNTHETIC_OURA_O3','rights_basis':'SELF_AUTHORED_FIXTURES/1','default_retention_deadline':None,'preserve_projected_response':True,'portable_export':True,'encrypted_backup':True,'isolated_restore':True}
 if m['schema'] in ['6','7','8']:
  expected['format']='PTDS-ASSET-PROFILE/'+('4' if m['schema']=='8' else '3' if m['schema']=='7' else '2');expected['environment']='SYNTHETIC_TEST'
  if p['nature']=='REAL':
   expected['nature']='REAL';expected['purpose']='SIMULATED_REAL_TYPE_COVERAGE'
   if p.get('environment')=='PRODUCTION':
    require(isinstance(p.get('rights_basis'),str) and re.fullmatch('[0-9a-f]{64}',p['rights_basis']),'RIGHTS_REFERENCE')
    expected.update(environment='PRODUCTION',purpose='PERSONAL_LOCAL_PROVIDER_ASSETS',rights_basis=p['rights_basis'])
 if m['schema'] in ['7','8'] and 'connect' in p:
  expected['connect']=p['connect'];verify_connect(data,p['connect'])
 elif m['schema'] in ['7','8']:require(all(data[k]==[] for k in ['connect_apps','connect_policies','connect_connections']),'CONNECT_UNADMITTED_SET')
 require(p==expected and m['admission']==p and m['admission_digest']==data['space']['admission_digest']==digest('definition/1',p),'ADMISSION_AUTHORITY')
 js=[j for j in data['jobs'] if j['kind']=='ADMISSION'];require(len(js)==1,'ADMISSION_SET');j=js[0];cs=[c for c in data['confirmations'] if c['request']==j['job_id']];require(len(cs)==1,'ADMISSION_CONFIRMATION');c=cs[0];ctx=j['context']
 require(j['state']=='COMMITTED' and j['snapshot']=='0' and j['payload']=={'format':'CREATE_SPACE','profile':p,'profile_digest':m['admission_digest']} and c['operation']=='CREATE_SPACE' and c['context']==ctx and ctx['space']==m['space_id'] and ctx['principal']==m['principal_id'] and c['payload']['profile']==p and c['payload']['profile_digest']==m['admission_digest'] and c['policy']==('O3-ASSET/4:' if m['schema']=='8' else 'O3-ASSET/3:' if m['schema']=='7' else 'O3-ASSET/2:' if m['schema'] in ['6','7','8'] else 'O3-ASSET/1:')+m['admission_digest'],'ADMISSION_BINDING')
 require(c['payload_digest']==digest('command/1',{'operation':'CREATE_SPACE','payload':c['payload'],'request':c['request'],'space':ctx['space'],'principal':ctx['principal'],'branch':ctx['branch']}),'ADMISSION_DIGEST')

def verify_sets(m,data):
 space=data['space']
 for key in ['space_id','principal_id','branch_id','data_revision','history_revision','audit_cutoff','policy_epoch','snapshot_protocol','schema','contract']:
  require(space[key]==m[key],'SNAPSHOT_IDENTITY')
 require(m['snapshot_protocol']=='POST_INTENT_SNAPSHOT/1' and space['snapshot_operation']==m['package_id'] and space['snapshot_operation_state']==m['snapshot_operation_state']=='PENDING','SNAPSHOT_OPERATION')
 selectors={'sources':lambda r:r['source_id'],'observations':lambda r:r['observation_id']+'@'+r['revision'],'definitions':lambda r:r['id']+'@'+r['version'],'confirmations':lambda r:r['request'],'receipts':lambda r:r['request_id'],'jobs':lambda r:r['job_id'],'runs':lambda r:r['job_id'],'access_events':lambda r:r['seq']}
 if m['schema'] in ['3','4','5','6','7','8']:selectors.update({'grant_history':lambda r:r['grant_id']+'@'+r['revision'],'grant_controls':lambda r:r['request_id'],'batch_intents':lambda r:r['request_id'],'batch_receipts':lambda r:r['request_id'],'ingest_events':lambda r:r['event_id']})
 if m['schema'] in ['4','5','6','7','8']:selectors.update({'provider_permissions':lambda r:r['permission_id']+'@'+r['revision'],'provider_pages':lambda r:r['source_id'],'provider_versions':lambda r:r['observation_id']+'@'+r['revision'],'provider_receipts':lambda r:r['request_id']})
 if m['schema'] in ['7','8']:selectors.update({'connect_apps':lambda r:r['app_id']+'@'+r['version'],'connect_policies':lambda r:r['policy_id']+'@'+r['version'],'connect_connections':lambda r:r['token_request']})
 embedded={
  'originals':[s['original_id'] for s in data['sources']],
  'locators':[i for s in data['sources'] for i in s['locator_ids']],
  'extractions':[c['candidate']['extraction']['extraction_id'] for c in data['confirmations'] if c['operation']=='SAVE' and c['candidate']['extraction'] is not None],
  'edits':[e['edit_id'] for c in data['confirmations'] if c['operation']=='SAVE' for e in c['candidate']['edits']],
 }
 require(set(space['entity_sets'])==set(selectors)|set(embedded),'ENTITY_TYPES')
 for name,keys in embedded.items():
  expected=space['entity_sets'][name];require(len(keys)==len(set(keys)) and len(expected['keys'])==len(set(expected['keys'])) and set(keys)==set(expected['keys']) and len(keys)==uint(expected['count']),'ENTITY_SET:'+name)
 for name,key in selectors.items():
  actual=[key(r) for r in data[name]];expected=space['entity_sets'][name];require(len(actual)==len(set(actual)) and len(expected['keys'])==len(set(expected['keys'])) and set(actual)==set(expected['keys']) and len(actual)==uint(expected['count']),'ENTITY_SET:'+name)
 require(digest('input/1',space['entity_sets'])==m['entity_sets_digest'],'ENTITY_SET_DIGEST')
 own=[j for j in data['jobs'] if j['job_id']==m['package_id']];require(len(own)==1 and own[0]['state']=='PENDING' and own[0]['kind']=='MAINTENANCE','SELF_INTENT')
 j=own[0];require(j['payload']['history_revision']==m['history_revision'] and j['payload']['cutoff']==m['audit_cutoff'] and j['payload']['branch_id']==m['branch_id'],'SELF_SNAPSHOT')
 audit=[e for e in data['access_events'] if e['seq']==j['audit_seq']];require(len(audit)==1 and audit[0]['history_snapshot']==m['history_revision'] and audit[0]['branch_snapshot']==m['branch_id'],'SELF_AUDIT')

def check_image_locator(loc,w,h):
 require(loc['type']=='IMAGE_REGION' and loc['page']=='0' and loc['width']==str(w) and loc['height']==str(h) and loc['engine_coordinates']=='TOP_LEFT_HALF_OPEN_PIXELS','IMAGE_LOCATOR')
 x,y,a,b=map(uint,loc['engine_rect']);rotation=uint(loc['rotation']);rw,rh=(h,w) if rotation in [90,270] else (w,h);require(0<=x<a<=rw and 0<=y<b<=rh and rotation in [0,90,180,270],'IMAGE_RECT')
 expected={0:[x,y,a,b],90:[y,h-a,b,h-x],180:[w-a,h-b,w-x,h-y],270:[w-b,x,w-y,a]}[rotation];require(list(map(uint,loc['rect']))==expected,'INVERSE_COORDINATES')

def check_event_locator(loc,eid,length):
 require(set(loc)=={'type','event_id','stream_id','receive_index','host_receive_utc','host_monotonic_ms','clock_uncertainty','origin','device_id','device_time','device_sequence','absence_reason','byte_start','byte_end'},'EVENT_LOCATOR_FIELDS')
 require(loc['type']=='SYNTHETIC_EVENT' and loc['event_id']==eid and ID.fullmatch(loc['stream_id']) and uint(loc['receive_index'])>0 and uint(loc['host_monotonic_ms'])>=0,'EVENT_LOCATOR')
 require(loc['origin']=='HOST' and loc['clock_uncertainty']=='UNKNOWN' and all(loc[k] is None for k in ['device_id','device_time','device_sequence']) and loc['absence_reason']=='NOT_APPLICABLE_TO_SYNTHETIC_SOURCE' and loc['byte_start']=='0' and loc['byte_end']==str(length),'NO_FABRICATED_DEVICE')
 utc=datetime.datetime.fromisoformat(loc['host_receive_utc'].replace('Z','+00:00'));require(utc.tzinfo is not None,'HOST_UTC')

def continuous_closure(m,data,sources,observations,audit):
 """All new producers own exactly one record set. Still not a trusted external anchor."""
 def index(rows,key):
  out={key(r):r for r in rows};require(len(out)==len(rows),'CONTINUOUS_DUPLICATE');return out
 histories=index(data['grant_history'],lambda r:(r['grant_id'],r['revision']))
 controls=index(data['grant_controls'],lambda r:r['request_id'])
 intents=index(data['batch_intents'],lambda r:r['request_id'])
 receipts=index(data['batch_receipts'],lambda r:r['request_id'])
 events=index(data['ingest_events'],lambda r:r['event_id'])
 confirmations=index(data['confirmations'],lambda r:r['request'])
 request_sets=[set(controls),set(intents),{r['request_id'] for r in data['receipts']},{j['job_id'] for j in data['jobs']}]
 require(len(set().union(*request_sets))==sum(map(len,request_sets)),'REQUEST_NAMESPACE')
 claimed=set();used=set();created=set();owned_events=set();owned_controls=set();owned_receipts=set();chains={};usage={}
 def claim(seq,op,scope,ctx,kind):
  require(seq in audit and seq not in claimed,'CONTINUOUS_AUDIT_OWNER');e=audit[seq]
  require(ctx['space']==m['space_id'] and ctx['principal']==m['principal_id'] and e['actor']==ctx['principal'] and e['session']==ctx['session'] and e['epoch']==ctx['epoch'] and e['branch_snapshot']==ctx['branch'] and e['operation']==op and e['scope']==scope and e['class']==kind and e['decision']=='RELEASE_INTENT','CONTINUOUS_AUDIT_BINDING');claimed.add(seq);return e
 for h in sorted(histories.values(),key=lambda r:(r['grant_id'],uint(r['revision']))):
  gid=h['grant_id'];require(ID.fullmatch(gid),'GRANT_ID');scope=h['scope'];ctx=h['context'];rev=uint(h['revision']);op=h['operation'];chain=chains.setdefault(gid,[])
  require(set(scope)=={'context','stream_id','adapter','format','metric_ids','purpose','nature','operation','preserve_original','duration_ms','max_events','max_raw_bytes'},'GRANT_SCOPE_FIELDS')
  require(ID.fullmatch(scope['stream_id']) and scope['adapter']=='PTDS_SYNTHETIC_REPLAY' and scope['format']=='PTDS-SYNTHETIC-EVENT/1' and scope['purpose']=='LOCAL_SYNTHETIC_INGEST' and scope['nature']=='SYNTHETIC' and scope['operation']=='INGEST_BATCH' and scope['preserve_original'] is True and scope['metric_ids']==sorted(set(scope['metric_ids'])) and set(scope['metric_ids'])<= {'EXAMPLE.DURATION','EXAMPLE.LENGTH'} and scope['metric_ids'],'GRANT_SCOPE')
  require(0<uint(scope['duration_ms'])<=600000 and 0<uint(scope['max_events'])<=10000 and 0<uint(scope['max_raw_bytes'])<=10485760,'GRANT_LIMITS')
  require(h['clock_basis']=='SESSION_HOST_MONOTONIC' and uint(h['deadline_monotonic_ms'])==uint(h['started_monotonic_ms'])+uint(scope['duration_ms']),'GRANT_MONOTONIC_WINDOW')
  require(rev==len(chain)+1,'GRANT_REVISION_GAP')
  if chain:
   prev=chain[-1];require(prev['scope']==scope and prev['started_monotonic_ms']==h['started_monotonic_ms'] and prev['deadline_monotonic_ms']==h['deadline_monotonic_ms'] and prev['state'] in ['ACTIVE','PAUSED'] and uint(h['audit_seq'])>uint(prev['audit_seq']),'GRANT_HISTORY')
   allowed={'GRANT_PAUSE':(['ACTIVE'],'PAUSED'),'GRANT_DISCONNECT':(['ACTIVE','PAUSED'],'PAUSED'),'GRANT_RESUME':(['PAUSED'],'ACTIVE'),'GRANT_REVOKE':(['ACTIVE','PAUSED'],'REVOKED'),'GRANT_EXPIRE':(['ACTIVE','PAUSED'],'EXPIRED'),'GRANT_CLOSE':(['ACTIVE','PAUSED'],'INTERRUPTED'),'GRANT_RESTART':(['ACTIVE','PAUSED'],'INTERRUPTED'),'GRANT_RESTORE':(['ACTIVE','PAUSED'],'INTERRUPTED')}
   require(op in allowed and prev['state'] in allowed[op][0] and h['state']==allowed[op][1],'GRANT_TRANSITION');require(uint(h['connection_generation'])==uint(prev['connection_generation'])+(1 if op=='GRANT_DISCONNECT' else 0),'CONNECTION_GENERATION')
  else:require(op=='GRANT_START' and h['state']=='ACTIVE' and h['request_id']==gid and h['connection_generation']=='1','GRANT_START')
  e=claim(h['audit_seq'],op,gid,ctx,'BUSINESS' if op=='GRANT_START' else 'MAINTENANCE');require(h['history_revision']==e['history_snapshot'] and h['recorded_at']==e['recorded_at'],'GRANT_AUDIT_SNAPSHOT')
  request=h['request_id']
  if op in ['GRANT_START','GRANT_PAUSE','GRANT_RESUME','GRANT_REVOKE','GRANT_DISCONNECT']:
   require(request in controls and request in confirmations and request not in owned_controls,'GRANT_CONTROL_MISSING');r=controls[request];c=confirmations[request]
   expected=digest('command/1',{'operation':op,'payload':c['payload'],'request':request,'space':ctx['space'],'principal':ctx['principal'],'branch':ctx['branch']})
   require(c['operation']==op and c['context']==ctx==scope['context'] and c['origin'] in ['ENGINEERING','INTERACTIVE_UNVERIFIED'] and c['payload_digest']==expected==r['command_digest'],'GRANT_CONFIRMATION')
   require(c['payload']==(scope if rev==1 else {'grant_id':gid,'expected_revision':str(rev-1)}),'GRANT_CONFIRMATION_SCOPE')
   require(r=={'request_id':request,'kind':'GRANT_CONTROL','state':'COMMITTED','space':ctx['space'],'principal':ctx['principal'],'branch_id':ctx['branch'],'command_digest':expected,'grant_id':gid,'grant_revision':str(rev),'grant_state':h['state'],'audit_seq':h['audit_seq'],'history_revision':h['history_revision']},'GRANT_RECEIPT')
   owned_controls.add(request);used.add(request)
  else:require(request is None,'AUTOMATIC_NO_CONFIRMATION')
  chain.append(h)
 for rid,i in sorted(intents.items(),key=lambda kv:uint(kv[1]['audit_seq'])):
  require(ID.fullmatch(rid) and i['state'] in ['PENDING','COMMITTED','FAILED','INTERRUPTED','CANCELLED'],'BATCH_STATE');c=i['command'];gid=i['grant_id'];key=(gid,c['grant_revision']);require(key in histories and c['request_id']==rid and c['grant_id']==gid and c['format']=='PTDS-SYNTHETIC-EVENT/1' and digest('command/1',c)==i['command_digest'],'BATCH_BINDING')
  h=histories[key];ctx=c['context'];scope=h['scope'];require(h['state']=='ACTIVE' and scope['context']==ctx and c['connection_generation']==h['connection_generation'],'BATCH_GRANT')
  e=claim(i['audit_seq'],'INGEST_INTENT',rid,ctx,'BUSINESS');before=[v for v in chains[gid] if uint(v['audit_seq'])<uint(i['audit_seq'])];require(before and before[-1]==h,'INTENT_ACTIVE_REVISION')
  members=c['members'];require(1<=len(members)<=32 and len({v['event_id'] for v in members})==len(members) and len({v['observation_id'] for v in members})==len(members),'BATCH_MEMBERS');size=sum(uint(v['byte_length']) for v in members);require(size+len(canonical(c).encode())<=65536 and all(0<uint(v['byte_length'])<=512 for v in members),'BATCH_BYTES')
  terminal=i['terminal_audit_seq'];require((i['state']=='PENDING')==(terminal is None),'BATCH_TERMINAL')
  if terminal is not None:
   terminal_context=ctx
   if i['state']=='INTERRUPTED':terminal_context={**ctx,'session':'SYSTEM_LIFECYCLE','generation':'NO_CAPABILITY','epoch':audit[terminal]['epoch'],'branch':audit[terminal]['branch_snapshot']}
   te=claim(terminal,'INGEST_COMMIT' if i['state']=='COMMITTED' else 'INGEST_TERMINAL',rid,terminal_context,'MAINTENANCE' if i['state']=='INTERRUPTED' else 'BUSINESS');require(uint(terminal)>uint(i['audit_seq']),'BATCH_AUDIT_ORDER')
  if i['state']!='COMMITTED':require(rid not in receipts and not any(v['event_id'] in events for v in members),'NO_UNCOMMITTED_EVENTS');continue
  require(rid in receipts,'BATCH_RECEIPT_MISSING');r=receipts[rid];owned_receipts.add(rid);before=[v for v in chains[gid] if uint(v['audit_seq'])<uint(terminal)];require(before[-1]==h,'COMMIT_ACTIVE_REVISION')
  ids=[v['event_id'] for v in members];refs=[{'observation_id':v['observation_id'],'revision':'1'} for v in members]
  require(r=={'request_id':rid,'kind':'INGEST_BATCH','state':'COMMITTED','space':ctx['space'],'principal':ctx['principal'],'branch_id':ctx['branch'],'command_digest':i['command_digest'],'grant_id':gid,'grant_revision':c['grant_revision'],'events':ids,'sources':ids,'observations':refs,'data_revision':te['snapshot'],'history_revision':te['history_snapshot'],'audit_seq':terminal},'BATCH_RECEIPT')
  for member in members:
   eid=member['event_id'];oid=member['observation_id'];require(ID.fullmatch(eid) and ID.fullmatch(oid) and eid in events and events[eid]==member and eid not in owned_events and member['source_id']==eid,'EVENT_OWNERSHIP');owned_events.add(eid);created.add(eid)
   require(eid in sources and (oid,'1') in observations,'EVENT_FACT_MISSING');s=sources[eid];o=observations[(oid,'1')];row=member['row'];loc=row['location'];check_event_locator(loc,eid,uint(member['byte_length']))
   require(s['source_kind']=='SYNTHETIC_EVENT' and s['original_id']==eid and s['byte_length']==member['byte_length'] and s['content_sha256']==member['payload_sha256'] and s['locations']==[loc] and s['locator_ids']==[row['locator_id']] and row['locator_id']==eid+':locator:0' and o['source_id']==eid and o['row']==row and o['status']=='ACTIVE' and o['previous_revision'] is None,'EVENT_SOURCE_FACT')
   require(row['metric_id'] in scope['metric_ids'] and loc['stream_id']==scope['stream_id'] and uint(h['started_monotonic_ms'])<=uint(loc['host_monotonic_ms'])<uint(h['deadline_monotonic_ms']),'EVENT_SCOPE')
   usage.setdefault(gid,[]).append((uint(terminal),uint(member['byte_length']),loc))
 require(set(controls)==owned_controls and set(receipts)==owned_receipts and set(events)==owned_events,'CONTINUOUS_SET_CLOSURE')
 for gid,chain in chains.items():
  samples=usage.get(gid,[]);scope=chain[0]['scope'];require(len(samples)<=uint(scope['max_events']) and sum(b for _,b,_ in samples)<=uint(scope['max_raw_bytes']),'COMMITTED_QUOTA')
  for previous,current in zip(samples,samples[1:]):require(uint(current[2]['receive_index'])>uint(previous[2]['receive_index']) and uint(current[2]['host_monotonic_ms'])>=uint(previous[2]['host_monotonic_ms']),'RECEIVE_ORDER')
  for h in chain:
   prior=[(seq,b) for seq,b,_ in samples if seq<=uint(h['audit_seq'])];require(h['used_events']==str(len(prior)) and h['used_raw_bytes']==str(sum(b for _,b in prior)),'GRANT_CONSUMPTION')
 return created,used,claimed

def provider_source_rows(s,raw,data):
 """Independent projected JSON parser. Numbers only exist in upstream raw bytes."""
 sid=s['source_id'];pages=[p for p in data['provider_pages'] if p['source_id']==sid];require(len(pages)==1,'PROVIDER_PAGE_OWNER');p=pages[0]
 jobs=[j for j in data['jobs'] if j['job_id']==p['request_id']];require(len(jobs)==1 and jobs[0]['kind']=='PROVIDER_SYNC','PROVIDER_JOB_OWNER');plan=jobs[0]['payload']['plan'];window=plan['window'];collection=p['collection']
 require(collection in ['daily_activity','sleep'] and len(raw)<=1048576 and s['original_id']==sid and not s['bom'] and s['replaces_source'] is None,'PROVIDER_SOURCE')
 whoop=p.get('provider')=='WHOOP';data_key='records' if whoop else 'data';require(not whoop or (collection=='sleep' and plan['nature']=='SYNTHETIC'),'PROVIDER_BINDING')
 v=json.loads(raw.decode('utf-8'),object_pairs_hook=keys,parse_float=reject,parse_constant=reject);require(set(v)=={data_key,'next_token'} and isinstance(v[data_key],list) and len(v[data_key])<=2000,'PROVIDER_ENVELOPE')
 cursor=v['next_token'];require(cursor is None or isinstance(cursor,str) and 0<len(cursor.encode())<=1024 and not any(ord(c)<32 for c in cursor),'PROVIDER_CURSOR')
 require(p['sha256']==sha(raw) and p['next_cursor']==cursor and len(p['records'])==len(v[data_key])==len(s['locations']),'PROVIDER_PAGE_DECLARATION')
 out={}
 for i,item in enumerate(v[data_key]):
  activity=collection=='daily_activity';fields={'id','day','steps','timestamp'} if activity else {'id','day','total_sleep_duration','bedtime_start','bedtime_end','type'}
  if whoop:fields={'id','day','start','end','sleep_duration_milli'}
  require(set(item)==fields,'PROVIDER_FIELDS');value=item['sleep_duration_milli' if whoop else 'steps' if activity else 'total_sleep_duration'];require(value is None or type(value) is int and 0<=value<10**12,'PROVIDER_VALUE')
  for k in fields-{'steps','total_sleep_duration','sleep_duration_milli'}:require(isinstance(item[k],str) and 0<len(item[k].encode())<=128 and not any(ord(x)<32 for x in item[k]),'PROVIDER_STRING')
  day=datetime.date.fromisoformat(item['day']);require(window['start_day']<=str(day)<=window['end_day'],'PROVIDER_DATE_WINDOW')
  stamp=item['timestamp'] if activity else None;start=None if activity else item['start' if whoop else 'bedtime_start'];end=None if activity else item['end' if whoop else 'bedtime_end'];kind=None if activity or whoop else item['type']
  for t in [stamp,start,end]:
   if t is not None:require(re.fullmatch(r'\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d(?:\.\d{1,6})?(?:Z|[+-]\d\d:\d\d)',t) is not None and datetime.datetime.fromisoformat(t.replace('Z','+00:00')).tzinfo is not None,'PROVIDER_TIME')
  if whoop and value is not None:value=decimal.Decimal(value)/1000
  if not activity:
   span=(datetime.datetime.fromisoformat(end)-datetime.datetime.fromisoformat(start)).total_seconds();require(span>=0 and (value is None or value<=span),'PROVIDER_DURATION')
  version=sha(json.dumps(item,sort_keys=True,separators=(',',':'),ensure_ascii=False).encode());record={'vendor_id':item['id'],'vendor_day':item['day'],'collection':collection,'content_version':version,'json_pointer':f'/{data_key}/{i}','metric_id':'ACTIVITY.STEPS' if activity else 'SLEEP.PERIOD_DURATION','value':None if value is None else str(value),'unit':'count' if activity else 's','provider_timestamp':stamp,'bedtime_start':start,'bedtime_end':end,'sleep_type':kind}
  require(p['records'][i]==record,'PROVIDER_RECORD_MAPPING')
  loc={'type':'PROVIDER_JSON','location':{'connection_id':plan['connection_id'],'fetch_request_id':plan['request_id'],'collection':collection,'page_index':p['page_index'],'response_sha256':sha(raw),'json_pointer':record['json_pointer'],'vendor_id':item['id'],'content_version':version,'vendor_day':item['day'],'provider_timestamp':stamp,'bedtime_start':start,'bedtime_end':end,'sleep_type':kind,'account_identity':None,'device_identity':None}}
  require(loc==s['locations'][i] and ID.fullmatch(s['locator_ids'][i]),'PROVIDER_LOCATOR')
  row={**dict.fromkeys(HEADER,''),'metric_id':record['metric_id'],'value_state':'MISSING' if value is None else 'EXACT','value':'' if value is None else str(value),'unit':record['unit'],'time_kind':'UNKNOWN' if activity else 'INSTANT','observed_at':'' if activity else start,'nature':plan['nature'],'trust_tier':'UNASSESSED','canonical_value':record['value'],'ordinal':str(i+1),'location':loc,'locator_id':s['locator_ids'][i]};row['time_key']=time_key(row);out[(sid,str(i+1))]=row
 return out

def provider_closure(m,data,sources,observations,events):
 permissions={(p['permission_id'],p['revision']):p for p in data['provider_permissions']};pages={p['source_id']:p for p in data['provider_pages']};versions={(v['observation_id'],v['revision']):v for v in data['provider_versions']};receipts={r['request_id']:r for r in data['provider_receipts']};jobs={j['job_id']:j for j in data['jobs']};confirmations={c['request']:c for c in data['confirmations']}
 require(len(permissions)==len(data['provider_permissions']) and len(pages)==len(data['provider_pages']) and len(versions)==len(data['provider_versions']) and len(receipts)==len(data['provider_receipts']),'PROVIDER_DUPLICATE')
 created=set();used=set();claimed=set();owned_versions=set();owned_receipts=set();usage={}
 def claim(seq,op,scope,ctx,kind,snapshot=None):
  require(seq in events and seq not in claimed,'PROVIDER_AUDIT_OWNER');e=events[seq];require(e['operation']==op and e['scope']==scope and e['actor']==ctx['principal']==m['principal_id'] and ctx['space']==m['space_id'] and e['session']==ctx['session'] and e['epoch']==ctx['epoch'] and e['branch_snapshot']==ctx['branch'] and e['class']==kind and e['decision']=='RELEASE_INTENT' and (snapshot is None or e['snapshot']==snapshot),'PROVIDER_AUDIT_BINDING');claimed.add(seq);return e
 for (pid,revision),p in permissions.items():
  scope=p['scope'];ctx=scope['context'];n=uint(revision);w=scope['window'];require(n>=1 and ID.fullmatch(pid) and ID.fullmatch(scope['connection_id']) and uint(scope['connection_generation'])>0,'PROVIDER_PERMISSION_ID')
  require(((0<=(datetime.date.fromisoformat(w['end_day'])-datetime.date.fromisoformat(w['start_day'])).days<=6 and w['end_day']<=w['last_completed_vendor_day'] and scope.get('admission_digest')==m['admission_digest']) if m['schema'] in ['5','6','7','8'] else ((datetime.date.fromisoformat(w['end_day'])-datetime.date.fromisoformat(w['start_day'])).days==6 and w['end_day']==w['last_completed_vendor_day'])) and 0<uint(scope['duration_ms'])<=600000 and 0<uint(scope['max_records'])<=2000 and 0<uint(scope['max_raw_bytes'])<=10485760 and scope['nature']==(m['admission']['nature'] if m['schema'] in ['6','7','8'] else 'SYNTHETIC') and scope['preserve_projected_response'] is True and scope['purpose']==('LOCAL_PERSONAL_PROVIDER_INGEST' if scope['nature']=='REAL' else 'LOCAL_SYNTHETIC_PROVIDER_INGEST'),'PROVIDER_PERMISSION_SCOPE')
  require(uint(p['deadline_ms'])-uint(p['started_ms'])==uint(scope['duration_ms']),'PROVIDER_PERMISSION_TIME')
  if n==1:require(p['state']=='ACTIVE' and p['control_request']==pid,'PROVIDER_PERMISSION_START')
  else:require((pid,str(n-1)) in permissions and permissions[(pid,str(n-1))]['scope']==scope and permissions[(pid,str(n-1))]['started_ms']==p['started_ms'] and permissions[(pid,str(n-1))]['deadline_ms']==p['deadline_ms'] and permissions[(pid,str(n-1))]['state'] in ['ACTIVE','PAUSED'],'PROVIDER_PERMISSION_CHAIN')
  claim(p['audit_seq'],'PROVIDER_PERMISSION',pid,ctx,'MAINTENANCE');rid=p['control_request']
  if rid is None:require(p['state']=='INTERRUPTED','PROVIDER_AUTOMATIC_END');continue
  require(rid in confirmations and rid in jobs and rid not in used,'PROVIDER_CONFIRMATION_MISSING');used.add(rid);c=confirmations[rid];j=jobs[rid];op=c['operation'];payload=scope if n==1 else {'permission_id':pid,'expected_revision':str(n-1)}
  expected={'GRANT_START':'ACTIVE','GRANT_RESUME':'ACTIVE','GRANT_PAUSE':'PAUSED','GRANT_REVOKE':'REVOKED','GRANT_DISCONNECT':'INTERRUPTED'};require(op in expected and expected[op]==p['state'] and c['context']==ctx and c['payload']==payload and c['origin'] in ['ENGINEERING','INTERACTIVE_UNVERIFIED'],'PROVIDER_CONTROL_BINDING')
  d=digest('command/1',{'operation':op,'payload':payload,'request':rid,'space':ctx['space'],'principal':ctx['principal'],'branch':ctx['branch']});expected_job={'operation':op,'permission_id':pid,'revision':revision,'command_digest':d}
  if m['schema'] in ['6','7','8'] and n==1:
   check_id=j['payload'].get('check_request');expected_job['check_request']=check_id
   if scope['nature']=='REAL' or (m['schema'] in ['7','8'] and m['admission'].get('connect') is not None):
    require(check_id in jobs and jobs[check_id]['kind']=='PROVIDER_CHECK' and jobs[check_id]['state'] in ['COMMITTED','CANCELLED'],'CHECK_REQUIRED');check=jobs[check_id];cp=check['payload']['plan']
    if check['state']=='CANCELLED':require(uint(check['payload']['terminal_audit_seq'])>uint(j['audit_seq']),'CANCELLED_CHECK_USED')
    require(cp['context']==ctx and all(cp[k]==scope[k] for k in ['connection_id','connection_generation','window','nature','admission_digest']) and uint(check['audit_seq'])<uint(j['audit_seq']) and 0<=uint(p['started_ms'])-uint(check['payload']['checked_ms'])<600000,'CHECK_SAVE_BINDING')
  require(c['payload_digest']==d and j['kind']=='PROVIDER_CONTROL' and j['state']=='PUBLISHED' and j['payload']==expected_job,'PROVIDER_CONTROL_JOB')
 for jid,j in jobs.items():
  kind=j['kind']
  if not kind.startswith('PROVIDER_'):continue
  ctx=j['context'];state=j['state'];p=j['payload'];require(kind in (['PROVIDER_CONTROL','PROVIDER_SYNC','PROVIDER_TOKEN']+(['PROVIDER_CHECK'] if m['schema'] in ['6','7','8'] else [])),'PROVIDER_KIND')
  claim(j['audit_seq'],{'PROVIDER_CHECK':'PROVIDER_CHECK','PROVIDER_CONTROL':'PROVIDER_CONTROL','PROVIDER_SYNC':'PROVIDER_INTENT','PROVIDER_TOKEN':'PROVIDER_TOKEN_INTENT'}[kind],jid,ctx,'MAINTENANCE' if kind=='PROVIDER_CONTROL' else 'BUSINESS',j['snapshot'])
  if kind=='PROVIDER_CHECK':
   require(state in ['COMMITTED','CANCELLED'] and jid in confirmations and jid not in used and set(p)==({'plan','command_digest','checked_ms','state'}|({'terminal_audit_seq'} if state=='CANCELLED' else set())) and p['state']=='CHECK_PASSED_NO_SAVE_PERMISSION','CHECK_RECORD');uint(p['checked_ms']);cp=p['plan'];c=confirmations[jid];profile=m['admission'];used.add(jid)
   if state=='CANCELLED':claim(p['terminal_audit_seq'],'PROVIDER_TERMINAL',jid,ctx,'MAINTENANCE')
   check_scope={k:cp[k] for k in ['context','connection_id','connection_generation','window','nature','admission_digest']}
   require(cp['request_id']==jid and cp['context']==ctx and cp['nature']==profile['nature'] and cp['admission_digest']==m['admission_digest'] and c['operation']=='PROVIDER_CHECK' and c['context']==ctx and c['origin'] in ['ENGINEERING','INTERACTIVE_UNVERIFIED'] and c['payload']=={'scope':check_scope,'profile':profile,'profile_digest':m['admission_digest']} and c['policy']==('O3-ASSET/4:' if m['schema']=='8' else 'O3-ASSET/3:' if m['schema']=='7' else 'O3-ASSET/2:')+m['admission_digest'],'CHECK_BINDING')
   require(c['payload_digest']==p['command_digest']==digest('command/1',{'operation':'PROVIDER_CHECK','payload':c['payload'],'request':jid,'space':ctx['space'],'principal':ctx['principal'],'branch':ctx['branch']}),'CHECK_DIGEST');continue
  if kind=='PROVIDER_CONTROL':require(jid in used,'PROVIDER_ORPHAN_CONTROL');continue
  if state=='PENDING':require(p['terminal_audit_seq'] is None,'PROVIDER_PENDING_TERMINAL')
  else:claim(p['terminal_audit_seq'],'PROVIDER_COMMIT' if state=='COMMITTED' else 'PROVIDER_TERMINAL',jid,ctx,'BUSINESS' if state=='COMMITTED' else 'MAINTENANCE')
  if kind=='PROVIDER_TOKEN':require(state in ['PENDING','PUBLISHED','FAILED','DELIVERY_UNKNOWN'] and set(p)==({'connection_id','connection_generation','operation','terminal_audit_seq'}|({'scope_evidence'} if m['schema'] in ['5','6','7','8'] and 'scope_evidence' in p else set())) and ('scope_evidence' not in p or (state=='PUBLISHED' and p['scope_evidence'] in ['EXPLICIT_DAILY','REQUESTED_DAILY_RFC6749_5_1','EXPLICIT_WHOOP_SLEEP'])) and p['operation'] in (['EXCHANGE','REFRESH','REAUTHORIZE'] if m['schema'] in ['7','8'] else ['EXCHANGE','REFRESH']),'TOKEN_HISTORY_NO_SECRETS');continue
  plan=p['plan'];h=permissions[(plan['permission_id'],plan['permission_revision'])];scope=h['scope'];require(h['state']=='ACTIVE' and plan['nature']==scope['nature'] and plan['context']==ctx==scope['context'] and plan['request_id']==jid and all(plan[k]==scope[k] for k in ['connection_id','connection_generation','window']) and p['command_digest']==digest('command/1',plan),'PROVIDER_PLAN')
  if state!='COMMITTED':require(state in ['PENDING','FAILED','CANCELLED','INTERRUPTED'] and jid not in receipts,'PROVIDER_UNCOMMITTED');continue
  require(jid in receipts,'PROVIDER_RECEIPT_MISSING');r=receipts[jid];owned_receipts.add(jid);require(r['plan']==plan and r['state']=='COMMITTED' and r['kind']=='PROVIDER_SYNC' and r['space']==ctx['space'] and r['principal']==ctx['principal'] and r['branch_id']==ctx['branch'] and r['command_digest']==p['command_digest'] and r['audit_seq']==p['terminal_audit_seq'] and events[r['audit_seq']]['snapshot']==r['data_revision'] and events[r['audit_seq']]['history_snapshot']==r['history_revision'],'PROVIDER_RECEIPT_BINDING')
  if m['schema'] in ['5','6','7','8']:require(plan.get('admission_digest')==scope.get('admission_digest')==m['admission_digest'],'PROVIDER_ADMISSION')
  latest=max((v for k,v in permissions.items() if k[0]==plan['permission_id'] and uint(v['audit_seq'])<=uint(r['audit_seq'])),key=lambda v:uint(v['revision']));require(latest['revision']==plan['permission_revision'] and latest['state']=='ACTIVE' and uint(h['started_ms'])<=uint(r['committed_monotonic_ms'])<uint(h['deadline_ms']),'PROVIDER_COMMIT_PERMISSION_TIME')
  owned=[pages[sid] for sid in r['sources']];require(len(owned)==len(set(r['sources'])) and not created&set(r['sources']),'PROVIDER_SOURCE_OWNER');created.update(r['sources']);seen=set();facts=[];count=0;at=0;byte_count=0
  connections=[c for c in data.get('connect_connections',[]) if c['connection_id']==plan['connection_id'] and c['generation']==plan['connection_generation']]
  provider=connections[0]['provider'] if connections else 'OURA'
  require(m['schema'] not in ['7','8'] or all(page.get('provider')==provider for page in owned),'PROVIDER_BINDING')
  for collection in (['sleep'] if provider=='WHOOP' else ['daily_activity','sleep']):
   cursor=None;tokens=set();terminal=False
   for index in range(32):
    require(at<len(owned),'PROVIDER_INCOMPLETE_WINDOW');page=owned[at];at+=1;sid=page['source_id'];byte_count+=uint(sources[sid]['byte_length']);require(page['collection']==collection and page['page_index']==str(index) and page['request_id']==jid and page['requested_cursor']==cursor,'PROVIDER_PAGE_CHAIN');count+=len(page['records']);require(len(page['records'])==len(page['observations']),'PROVIDER_RECORD_SET')
    for ordinal,(record,ref) in enumerate(zip(page['records'],page['observations']),1):
     rid=(collection,record['vendor_id']);require(rid not in seen,'PROVIDER_DUPLICATE_VENDOR_ID');seen.add(rid);key=(ref['observation_id'],ref['revision']);v=versions[key]
     require(v['connection_id']==plan['connection_id'] and v['collection']==collection and v['vendor_id']==record['vendor_id'] and v['content_version']==record['content_version'] and {k:x for k,x in v['record'].items() if k!='json_pointer'}=={k:x for k,x in record.items() if k!='json_pointer'},'PROVIDER_VERSION_LINK')
     require(v['request_id'] in receipts and uint(receipts[v['request_id']]['data_revision'])<=uint(r['data_revision']),'PROVIDER_FUTURE_REFERENCE')
     if v['request_id']==jid:
      require(key not in owned_versions and v['source_id']==sid and v['ordinal']==str(ordinal) and observations[key]['source_id']==sid,'PROVIDER_VERSION_OWNER');owned_versions.add(key);facts.append(ref)
      if uint(ref['revision'])>1:
       prior=[v for k,v in versions.items() if k[0]==ref['observation_id'] and uint(k[1])<uint(ref['revision'])];previous=max(prior,key=lambda v:uint(v['revision'])) if prior else None;require(previous is not None and all(previous[k]==v[k] for k in ['connection_id','collection','vendor_id']) and previous['content_version']!=v['content_version'],'PROVIDER_VERSION_CHAIN')
    cursor=page['next_cursor']
    if cursor is None:terminal=True;break
    require(cursor not in tokens,'PROVIDER_CURSOR_LOOP');tokens.add(cursor)
   require(terminal,'PROVIDER_PAGE_LIMIT')
  require(at==len(owned) and count<=2000 and byte_count<=10485760 and str(count)==r['record_count'] and facts==r['observations'],'PROVIDER_WINDOW_SET')
  expected=digest('command/1',{'plan':plan,'pages':[{**({'provider':p['provider']} if m['schema'] in ['7','8'] else {}),'collection':p['collection'],'index':p['page_index'],'requested':p['requested_cursor'],'next':p['next_cursor'],'sha256':p['sha256']} for p in owned]});require(expected==r['window_digest'],'PROVIDER_WINDOW_DIGEST')
  prior=usage.setdefault(plan['permission_id'],[0,0]);prior[0]+=count;prior[1]+=byte_count;require(prior[0]<=uint(scope['max_records']) and prior[1]<=uint(scope['max_raw_bytes']),'PROVIDER_QUOTA')
 require(created==set(pages) and owned_versions==set(versions) and owned_receipts==set(receipts),'PROVIDER_RECORD_SET_CLOSURE')
 return created,used,claimed

def main():
 import argparse
 parser=argparse.ArgumentParser();parser.add_argument('package',type=pathlib.Path);parser.add_argument('--trusted-manifest-sha256');parser.add_argument('--trusted-publication-digest');parser.add_argument('--owner-package-root',type=pathlib.Path);args=parser.parse_args()
 try:
  result=reconstruct(args.package,trusted_manifest_sha256=args.trusted_manifest_sha256,trusted_publication_digest=args.trusted_publication_digest,owner_package_root=args.owner_package_root);result.pop('logical_model');print(json.dumps(result,ensure_ascii=False))
 except (ValueError,KeyError,IndexError,OSError,decimal.InvalidOperation) as exc:
  print(json.dumps({'status':'REJECTED','reason':str(exc) if isinstance(exc,ValueError) and re.fullmatch('[A-Z_]+',str(exc)) else 'PACKAGE_INVALID'}));return 1
 return 0
if __name__=='__main__':raise SystemExit(main())

