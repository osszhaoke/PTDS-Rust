#!/usr/bin/env python3
"""Deletion, replacement, closure, trusted-anchor and whole-package substitution counterexamples."""
import argparse,pathlib,json,importlib.util,tempfile,shutil,traceback
from r02_ingest_journey import Process,verify_artifact,ROOT,RUN
spec=importlib.util.spec_from_file_location('reconstructor',ROOT/'tools/r02-reconstruct.py');mod=importlib.util.module_from_spec(spec);spec.loader.exec_module(mod)
def mutate_package(package,bad,mutate):
 shutil.copytree(package,bad)
 m=mod.parse((bad/'manifest.json').read_bytes());d=mod.parse((bad/'data.json').read_bytes());mutate(d)
 # Deliberately repair self-declared key sets as well, so relationships must catch removals.
 select={'sources':lambda r:r['source_id'],'observations':lambda r:r['observation_id']+'@'+r['revision'],'definitions':lambda r:r['id']+'@'+r['version'],'confirmations':lambda r:r['request'],'receipts':lambda r:r['request_id'],'jobs':lambda r:r['job_id'],'runs':lambda r:r['job_id'],'access_events':lambda r:r['seq']}
 if 'grant_history' in d:select.update({'grant_history':lambda r:r['grant_id']+'@'+r['revision'],'grant_controls':lambda r:r['request_id'],'batch_intents':lambda r:r['request_id'],'batch_receipts':lambda r:r['request_id'],'ingest_events':lambda r:r['event_id']})
 for table,key in select.items():d['space']['entity_sets'][table]={'keys':[key(r) for r in d[table]],'count':str(len(d[table]))}
 embedded={'originals':[s['original_id'] for s in d['sources']],'locators':[v for s in d['sources'] for v in s['locator_ids']],'extractions':[c['candidate']['extraction']['extraction_id'] for c in d['confirmations'] if c['operation']=='SAVE' and c['candidate']['extraction'] is not None],'edits':[e['edit_id'] for c in d['confirmations'] if c['operation']=='SAVE' for e in c['candidate']['edits']]}
 for k,v in embedded.items():d['space']['entity_sets'][k]={'keys':v,'count':str(len(v))}
 m['entity_sets_digest']=mod.digest('input/1',d['space']['entity_sets']);body=mod.canonical(d).encode();(bad/'data.json').write_bytes(body)
 for f in m['files']:
  if f['path']=='data.json':f.update(bytes=str(len(body)),sha256=mod.sha(body))
 (bad/'manifest.json').write_text(mod.canonical(m))
def main():
 p=argparse.ArgumentParser();p.add_argument('--artifacts',type=pathlib.Path,required=True);p.add_argument('--run-root',type=pathlib.Path,required=True);p.add_argument('--journey',type=pathlib.Path,required=True);p.add_argument('--case-id',required=True);args=p.parse_args();assert args.run_root==RUN/'A';binary=verify_artifact(args.artifacts)
 journey=json.loads(args.journey.read_text());assert journey['status']=='PASS';package=pathlib.Path(journey['export-json']);anchor=next(x['manifest_digest'] for x in journey['maintenance'] if x['format']=='EXPORT_JSON');assert args.case_id.isascii() and args.case_id.replace('-','').isalnum();dest=args.run_root/'journeys'/args.case_id;dest.mkdir();result={'classification':'AUTHOR_ENGINEERING','human':'NOT_RUN','cases':[]}
 try:
  good=mod.reconstruct(package,trusted_publication_digest=anchor);assert good['source_count']==2 and good['observation_versions']==2 and good['status']=='PASS_TRUSTED_PACKAGE';assert mod.reconstruct(package)['status']=='INTERNAL_CONSISTENCY_ONLY';result['positive']={k:v for k,v in good.items() if k!='logical_model'}
  mutators={
   'committed_confirmation_deleted':lambda d:d['confirmations'].pop(next(i for i,c in enumerate(d['confirmations']) if c['operation']=='SAVE')),
   'compute_job_deleted':lambda d:d['jobs'].pop(next(i for i,j in enumerate(d['jobs']) if j['kind']=='COMPUTE')),
   'compute_run_deleted':lambda d:d['runs'].pop(),
   'compute_result_deleted':lambda d:d['runs'][0]['results'].pop(),
   'audit_deleted':lambda d:d['access_events'].pop(0),
   'receipt_history_deleted':lambda d:d['observations'].pop(),
   'receipt_history_replaced':lambda d:d['observations'][0]['row'].update(value='1700',canonical_value='1700'),
   'own_intent_deleted':lambda d:d['jobs'].pop(next(i for i,j in enumerate(d['jobs']) if j['job_id']==d['space']['snapshot_operation'])),
   'locator_deleted':lambda d:d['sources'][0]['locations'].pop(),
   'candidate_base_deleted':lambda d:next(c for c in d['confirmations'] if c['operation']=='SAVE')['candidate']['base_rows'].pop(),
   'duplicate_receipt':lambda d:d['receipts'].append(d['receipts'][0]),
  }
  for n,mutate in mutators.items():
   bad=args.run_root/'exports'/(dest.name+'-'+n);mutate_package(package,bad,mutate)
   try:mod.reconstruct(bad)
   except (ValueError,KeyError,IndexError) as e:result['cases'].append({'case':n,'rejected':True,'reason':str(e),'rehashed_files_and_sets':True})
   else:raise AssertionError('ACCEPTED_MUTATION:'+n)
  # Replace the entire package with a separately valid empty-space export. Internal
  # checks alone must not claim the original source set is intact.
  space=args.run_root/'spaces'/(dest.name+'-empty');host=Process(binary,['create',space],dest/'empty.tty')
  try:
   host.event('READY');name=dest.name+'-empty';host.send('export-json '+name);host.confirm('EXPORT_JSON');host.event('EXPORTED');result['empty_exit']=host.quit()
  finally:result['empty_process']=host.close()
  empty=args.run_root/'exports'/name;untrusted=mod.reconstruct(empty);assert untrusted['status']=='INTERNAL_CONSISTENCY_ONLY' and untrusted['observation_versions']==0
  try:mod.reconstruct(empty,trusted_publication_digest=anchor)
  except ValueError as e:assert str(e)=='TRUSTED_PUBLICATION_MISMATCH';result['cases'].append({'case':'whole_valid_package_replacement','without_anchor':'INTERNAL_CONSISTENCY_ONLY','with_original_anchor':'REJECTED','source_set_without_anchor':'UNVERIFIED'})
  else:raise AssertionError('WHOLE_PACKAGE_SUBSTITUTION')
  result['status']='PASS'
 except BaseException:result['status']='FAIL';(dest/'failure.txt').write_text(traceback.format_exc());raise
 finally:(dest/'reconstruction.json').write_text(json.dumps(result,indent=2));print(json.dumps({'status':result['status'],'evidence':str(dest)}))
def main_c():
 import sys
 from r02_replay_journey import verify_artifact as verify_c,maintenance
 p=argparse.ArgumentParser();p.add_argument('--c',action='store_true');p.add_argument('--empty-journey',type=pathlib.Path,required=True);p.add_argument('--artifacts',type=pathlib.Path,required=True);p.add_argument('--journey',type=pathlib.Path,required=True);p.add_argument('--case-id',required=True);args=p.parse_args();binary=verify_c(args.artifacts);run=RUN/'C';assert args.journey.is_relative_to(run/'journeys');j=json.loads(args.journey.read_text());assert j['status']=='PASS';package=pathlib.Path(j['maintenance']['export-json']['path']);anchor=j['maintenance']['export-json']['publication']['manifest_digest'];dest=run/'journeys'/args.case_id;dest.mkdir();out={'classification':'AUTHOR_ENGINEERING','human':'NOT_RUN','cases':[]};host=None
 try:
  good=mod.reconstruct(package,trusted_publication_digest=anchor);assert good['status']=='PASS_TRUSTED_PACKAGE';assert mod.reconstruct(package)['source_set_integrity']=='UNVERIFIED_TRUSTED_SOURCE_REQUIRED'
  mutators={
   'grant_confirmation_deleted':lambda d:d['confirmations'].pop(next(i for i,c in enumerate(d['confirmations']) if c['operation']=='GRANT_START')),
   'grant_history_deleted':lambda d:d['grant_history'].pop(0),
   'grant_control_deleted':lambda d:d['grant_controls'].pop(0),
   'batch_intent_deleted':lambda d:d['batch_intents'].pop(0),
   'batch_receipt_deleted':lambda d:d['batch_receipts'].pop(0),
   'ingest_event_deleted':lambda d:d['ingest_events'].pop(0),
   'observation_deleted':lambda d:d['observations'].pop(0),
   'source_deleted':lambda d:d['sources'].pop(0),
   'grant_audit_deleted':lambda d:d['access_events'].pop(next(i for i,e in enumerate(d['access_events']) if e['operation']=='GRANT_START')),
   'batch_commit_audit_deleted':lambda d:d['access_events'].pop(next(i for i,e in enumerate(d['access_events']) if e['operation']=='INGEST_COMMIT')),
   'event_duplicate':lambda d:d['ingest_events'].append(d['ingest_events'][0]),
   'batch_receipt_duplicate':lambda d:d['batch_receipts'].append(d['batch_receipts'][0]),
   'event_identity_replaced':lambda d:d['ingest_events'][0].update(event_id='f'*32),
   'grant_scope_replaced':lambda d:d['grant_history'][0]['scope'].update(max_events='1'),
   'grant_consumption_replaced':lambda d:d['grant_history'][-1].update(used_events='0'),
   'observation_replaced':lambda d:d['observations'][0]['row'].update(value='1700',canonical_value='1700'),
   'device_time_fabricated':lambda d:d['ingest_events'][0]['row']['location'].update(device_time='2026-11-11T00:00:00Z'),
   'compute_job_deleted':lambda d:d['jobs'].pop(next(i for i,j in enumerate(d['jobs']) if j['kind']=='COMPUTE')),
   'compute_run_deleted':lambda d:d['runs'].pop(),
   'compute_result_deleted':lambda d:d['runs'][0]['results'].pop(),
   'own_intent_deleted':lambda d:d['jobs'].pop(next(i for i,j in enumerate(d['jobs']) if j['job_id']==d['space']['snapshot_operation'])),
  }
  for name,mutation in mutators.items():
   bad=run/'exports'/(args.case_id+'-'+name);mutate_package(package,bad,mutation)
   try:mod.reconstruct(bad)
   except (ValueError,KeyError,IndexError) as e:out['cases'].append({'case':name,'outcome':'REJECTED','reason':str(e),'rehashed_files_and_sets':True})
   else:raise AssertionError('ACCEPTED:'+name)
  # Independently valid empty replacement remains internally consistent only.
  empty=json.loads(args.empty_journey.read_text());untrusted=mod.reconstruct(pathlib.Path(empty['path']));assert untrusted['status']=='INTERNAL_CONSISTENCY_ONLY' and untrusted['observation_versions']==0
  try:mod.reconstruct(pathlib.Path(empty['path']),trusted_publication_digest=anchor)
  except ValueError as e:assert str(e)=='TRUSTED_PUBLICATION_MISMATCH';out['cases'].append({'case':'whole_self_rewritten_package','untrusted':'INTERNAL_CONSISTENCY_ONLY','trusted_original':'REJECTED'})
  else:raise AssertionError('WHOLE_PACKAGE_REWRITE')
  out['status']='PASS'
 except BaseException:out['status']='FAIL';(dest/'failure.txt').write_text(traceback.format_exc());raise
 finally:
  if host:out['process']=host.close()
  (dest/'reconstruction.json').write_text(json.dumps(out,indent=2));print(json.dumps({'status':out['status'],'evidence':str(dest)}))
if __name__=='__main__':
 import sys
 (main_c if '--c' in sys.argv else main)()

