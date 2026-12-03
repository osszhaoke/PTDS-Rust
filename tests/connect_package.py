"""Package7: byte integrity, relational closure and external set identity separated."""
from pathlib import Path
import importlib.util,json,hashlib,shutil,tempfile,sys
ROOT=Path(__file__).resolve().parents[1]
s=importlib.util.spec_from_file_location('reconstruct',ROOT/'tools/r02-reconstruct.py');r=importlib.util.module_from_spec(s);s.loader.exec_module(r)
source=Path(sys.argv[1]);out=Path(sys.argv[2]);assert out.is_absolute() and not out.exists();out.mkdir()
raw=(source/'manifest.json').read_bytes();trusted=r.sha(raw)
base=r.reconstruct(source,owner_package_root=source.parent,trusted_manifest_sha256=trusted);base.pop('logical_model')
print(json.dumps({'case':'baseline','result':base}))
def mutate(field,mode):
 p=out/(field+'-'+mode);shutil.copytree(source,p);data=r.parse((p/'data.json').read_bytes());rows=data[field];assert rows,'Counterexample must reach a populated set'
 if mode=='delete':rows.pop()
 elif mode=='duplicate':rows.append(rows[-1])
 elif mode=='replace':
  rows[-1]=json.loads(json.dumps(rows[-1]));row=rows[-1]
  key=next(k for k in row if isinstance(row[k],str));row[key]='REPLACED'
 # Recompute the attacked set's own declaration as well as file hashes, so
 # relation tests cannot pass solely because its self-declared count is stale.
 selectors={'connect_apps':lambda v:v['app_id']+'@'+v['version'],'connect_policies':lambda v:v['policy_id']+'@'+v['version'],'connect_connections':lambda v:v['token_request'],'confirmations':lambda v:v['request'],'jobs':lambda v:v['job_id'],'provider_receipts':lambda v:v['request_id'],'provider_pages':lambda v:v['source_id'],'provider_versions':lambda v:v['observation_id']+'@'+v['revision'],'access_events':lambda v:v['seq']}
 data['space']['entity_sets'][field]={'count':str(len(rows)),'keys':[selectors[field](v) for v in rows]}
 b=r.canonical(data).encode();(p/'data.json').write_bytes(b);m=r.parse((p/'manifest.json').read_bytes());m['entity_sets_digest']=r.digest('input/1',data['space']['entity_sets'])
 f=next(f for f in m['files'] if f['path']=='data.json');f.update(bytes=str(len(b)),sha256=r.sha(b));(p/'manifest.json').write_bytes(r.canonical(m).encode())
 try:r.reconstruct(p,owner_package_root=out)
 except (ValueError,KeyError,IndexError,TypeError) as e:print(json.dumps({'case':field+'-'+mode,'result':'REJECTED','reason':str(e)}))
 else:raise AssertionError('Accepted missing/changed required set: '+field+'-'+mode)
 # The unchanged external trust anchor must also reject any self-declared rewrite.
 try:r.reconstruct(p,owner_package_root=out,trusted_manifest_sha256=trusted)
 except ValueError as e:assert str(e)=='TRUSTED_MANIFEST_MISMATCH'
 else:raise AssertionError('external anchor bypass')
for field in ['connect_apps','connect_policies','connect_connections','confirmations','jobs','provider_receipts','provider_pages','provider_versions','access_events']:
 for mode in ['delete','duplicate','replace']:mutate(field,mode)
print(json.dumps({'byte_integrity':'CHECKED','relation_closure':'CHECKED_IN_CASES','relative_to_trusted_source':'CHECKED_WITH_EXTERNAL_MANIFEST','whole_consistent_rewrite_without_anchor':'NOT_PROVABLE'}))

# Structural validator parity with the Rust AppPolicy consumer. These intentionally
# isolate profile validation; whole-package 27 mutations above remain separate.
import copy
original=r.parse((source/'data.json').read_bytes())
for mode in ['scope','status','subject','client','unknown_field','empty_app']:
 data=copy.deepcopy(original); profile=data['space']['admission']['connect']; app=profile['app']; provider=app['providers'][0]
 if mode=='scope':provider['scopes']=['unapproved']
 elif mode=='status':provider['status']='REAL_AVAILABLE'
 elif mode=='subject':provider['subject_strategy']='ASSUME_SAME'
 elif mode=='client':provider['client_id']='not-a-synthetic-client'
 elif mode=='unknown_field':provider['override_url']='http://127.0.0.1:9999'
 else:app['app_id']=''
 data['connect_apps']=[app]
 try:r.verify_connect(data,profile)
 except ValueError as e:print(json.dumps({'case':'profile-'+mode,'result':'REJECTED','layer':'structural-profile','reason':str(e)}))
 else:raise AssertionError('Profile validator accepted '+mode)
