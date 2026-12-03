"""Bounded package mutations of the newly generated synthetic Oura package only."""
from pathlib import Path
import sys,json,hashlib,copy,importlib.util,shutil
ROOT=Path(__file__).resolve().parents[1]
spec=importlib.util.spec_from_file_location('public_reconstruction',ROOT/'tools/r02-reconstruct.py');m=importlib.util.module_from_spec(spec);spec.loader.exec_module(m)
source=Path(sys.argv[1]);trusted=sys.argv[2];out=Path(sys.argv[3]);out.mkdir(exist_ok=False)
original=m.reconstruct(source,trusted_publication_digest=trusted)
assert original['status']=='PASS_TRUSTED_PACKAGE'
assert original['observation_versions']==4
results=[{'case':'unmodified_trusted','result':'PASS','verification':{k:v for k,v in original.items() if k!='logical_model'}}]
base=m.parse((source/'data.json').read_bytes())
selectors={'provider_permissions':lambda r:r['permission_id']+'@'+r['revision'],'provider_pages':lambda r:r['source_id'],'provider_versions':lambda r:r['observation_id']+'@'+r['revision'],'provider_receipts':lambda r:r['request_id'],'confirmations':lambda r:r['request'],'jobs':lambda r:r['job_id'],'access_events':lambda r:r['seq'],'observations':lambda r:r['observation_id']+'@'+r['revision'],'sources':lambda r:r['source_id']}
def rewrite(package,data,adjust_sets=False):
 manifest=m.parse((package/'manifest.json').read_bytes())
 if adjust_sets:
  for name,key in selectors.items():data['space']['entity_sets'][name]={'count':str(len(data[name])),'keys':[key(r) for r in data[name]]}
  for name,keys in [('originals',[s['original_id'] for s in data['sources']]),('locators',[v for s in data['sources'] for v in s['locator_ids']])]:data['space']['entity_sets'][name]={'count':str(len(keys)),'keys':keys}
  manifest['entity_sets_digest']=m.digest('input/1',data['space']['entity_sets'])
 raw=m.canonical(data).encode();(package/'data.json').write_bytes(raw)
 for f in manifest['files']:
  raw=(package/f['path']).read_bytes();f['bytes']=str(len(raw));f['sha256']=m.sha(raw)
 (package/'manifest.json').write_text(m.canonical(manifest))
def case(name,mutate,adjust=True):
 p=out/name;shutil.copytree(source,p);data=copy.deepcopy(base);mutate(data);rewrite(p,data,adjust)
 try:m.reconstruct(p)
 except (ValueError,KeyError,IndexError,TypeError) as e:results.append({'case':name,'result':'CORRECT_REJECTION','reason':str(e)});return
 raise AssertionError('ACCEPTED_TAMPER:'+name)
for field in ['provider_permissions','provider_pages','provider_versions','provider_receipts','confirmations','jobs','access_events','observations','sources']:
 case('delete-'+field,lambda d,f=field:d[f].pop(0))
for field in ['provider_permissions','provider_pages','provider_versions','provider_receipts']:
 case('duplicate-'+field,lambda d,f=field:d[f].append(copy.deepcopy(d[f][0])))
case('replace-version-reference',lambda d:d['provider_versions'][0].update(observation_id='f'*32))
case('replace-receipt-plan',lambda d:d['provider_receipts'][0]['plan'].update(connection_generation='2'))
case('replace-original-locator',lambda d:d['sources'][0]['locations'][0]['location'].update(vendor_id='CHANGED'))
case('remove-terminal-page',lambda d:d['provider_receipts'][0]['sources'].pop())
case('receipt-observation-set',lambda d:d['provider_receipts'][0]['observations'].pop())
case('invent-device-identity',lambda d:d['sources'][0]['locations'][0]['location'].update(device_identity='invented'))
case('record-value-vs-original',lambda d:d['provider_pages'][0]['records'][0].update(value='999'))
case('commit-after-permission-expiry',lambda d:d['provider_receipts'][0].update(committed_monotonic_ms='999999999'))
case('permission-duration-claim',lambda d:d['provider_permissions'][0].update(deadline_ms='999999999'))
# Hash-only changes are never an independent source authority.
p=out/'coherent-marker-change';shutil.copytree(source,p);data=copy.deepcopy(base);data['sources'][0]['recorded_at']='SYNTHETIC_DIFFERENT_MARKER';rewrite(p,data)
try:m.reconstruct(p,trusted_publication_digest=trusted)
except ValueError as e:assert str(e)=='TRUSTED_PUBLICATION_MISMATCH';results.append({'case':'self-rehash-vs-external-anchor','result':'CORRECT_REJECTION','reason':str(e)})
else:raise AssertionError('TRUSTED_ANCHOR_BYPASS')
internal=m.reconstruct(source);assert internal['status']=='INTERNAL_CONSISTENCY_ONLY' and internal['source_set_integrity']=='UNVERIFIED_TRUSTED_SOURCE_REQUIRED'
results.append({'case':'no-independent-anchor','result':'INTERNAL_ONLY_NOT_SOURCE_AUTHENTICITY'})
(out/'results.json').write_text(json.dumps({'status':'PASS','cases':results,'source':str(source),'trusted_publication_digest':trusted},ensure_ascii=False,indent=2)+'\n')
print(json.dumps({'status':'PASS','cases':len(results),'result':str(out/'results.json')}))
