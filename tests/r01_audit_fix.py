#!/usr/bin/env python3
"""D-006 isolated author regressions. Never writes original R01 evidence/run roots."""
import datetime,hashlib,importlib.util,json,pathlib,shutil,sys,traceback,time,re,sqlite3
ROOT=pathlib.Path(__file__).resolve().parents[1]
D=ROOT/'delivery/r01-audit-fix-20261111-r01'
RUN=pathlib.Path('/PTDS_LOCAL_HOME/Downloads/PTDS-Rust-R01-Audit-Fix-Run-01')
def module(path,name):
 spec=importlib.util.spec_from_file_location(name,path);m=importlib.util.module_from_spec(spec);spec.loader.exec_module(m);m.ROOT=ROOT;m.D=D;m.RUN=RUN;return m
h=module(ROOT/'tools/r01-run.py','journey_harness')
def dump(path,value):path.write_text(json.dumps(value,ensure_ascii=False,indent=2)+'\n')
def event_any(p,names,timeout=10):
 end=time.monotonic()+timeout
 while time.monotonic()<end:
  for i,e in enumerate(p.events):
   if e.get('event') in names:return p.events.pop(i)
  p.pump(.01)
  if p.process.poll() is not None:
   p.pump(0)
   if p.process.returncode==2 and p.lines and re.fullmatch('[A-Z_]+',p.lines[-1]):return {'event':'ERROR','code':p.lines[-1],'exit_code':2}
   break
 raise AssertionError({'missing':names,'tail':p.lines[-6:]})
def mutations(package,rec,dest,tag,trusted=None):
 results=[]
 names=['delete-confirmation','delete-job','delete-job-and-run','delete-run','replace-confirmation','tamper-audit-binding','delete-result','delete-audit','delete-history','replace-history','delete-receipt-history','duplicate-confirmation','duplicate-result']
 for name in names:
  bad=RUN/'exports'/('fix-'+name+'-'+tag);shutil.copytree(package,bad);m=rec.parse((bad/'manifest.json').read_bytes());data=rec.parse((bad/'data.json').read_bytes())
  if name=='delete-confirmation':data['confirmations']=[c for c in data['confirmations'] if c.get('request',c.get('request_id'))!=data['receipts'][0]['request_id']]
  elif name=='delete-job':data['jobs']=[j for j in data['jobs'] if j['job_id']!=data['runs'][0]['job_id']]
  elif name=='delete-job-and-run':data['jobs']=[j for j in data['jobs'] if j['job_id']!=data['runs'][0]['job_id']];data['runs']=[]
  elif name=='delete-run':data['runs']=[]
  elif name=='replace-confirmation':
   rid=data['confirmations'][0]['request'];data['confirmations'][0]=dict(data['confirmations'][1]);data['confirmations'][0]['request']=rid
  elif name=='tamper-audit-binding':data['access_events'][0]['epoch']='999'
  elif name=='delete-result':data['runs'][0]['results'].pop()
  elif name=='delete-audit':data['access_events'].pop(0)
  elif name=='delete-history':data['observations'].pop(0)
  elif name=='replace-history':data['receipts'][0]['observations']=data['receipts'][1]['observations']
  elif name=='delete-receipt-history':
   refs={(x['observation_id'],x['revision']) for x in data['receipts'].pop(0)['observations']};data['observations']=[o for o in data['observations'] if (o['observation_id'],o['revision']) not in refs];data['runs']=[];data['jobs']=[j for j in data['jobs'] if j['kind']!='COMPUTE']
  elif name=='duplicate-confirmation':data['confirmations'].append(data['confirmations'][0])
  elif name=='duplicate-result':data['runs'][0]['results'].append(data['runs'][0]['results'][0])
  body=rec.canonical(data).encode();(bad/'data.json').write_bytes(body)
  for f in m['files']:
   if f['path']=='data.json':f.update(bytes=str(len(body)),sha256=rec.sha(body))
  (bad/'manifest.json').write_text(rec.canonical(m))
  try:result=rec.reconstruct(bad);accepted=True;reason=result['status']
  except (ValueError,KeyError,FileNotFoundError) as e:accepted=False;reason=str(e)
  results.append({'case':name,'accepted':accepted,'reason':reason,'package':str(bad)})
 dump(dest/'mutations.json',results);return results

def status_checks(j,dest,baseline):
 p=h.Process(['open-existing',j['space']],dest/'status.tty');out=[]
 try:
  p.event('READY')
  for key in ['export-json','export-csv','backup']:
   m=json.loads((pathlib.Path(j[key])/'manifest.json').read_text());p.send('receipt '+m['package_id']);v=event_any(p,['RECEIPT','ERROR']);out.append({'kind':key,'response':v})
   assert v['state']==('ABSENT_CONFIRMED' if baseline else 'PUBLISHED'),v
  out.append({'exit':p.quit()});dump(dest/'status.json',out)
 finally:p.close()
 return out

def restore_checks(j,dest,tag,baseline):
 out=[]
 for field,value in [('space_id','f'*32),('principal_id','e'*32),('data_revision','999'),('contract','0.0.0'),('schema','2')]:
  bad=RUN/'backups'/('fix-'+field+'-'+tag);shutil.copytree(j['backup'],bad);m=json.loads((bad/'manifest.json').read_text());m[field]=value;(bad/'manifest.json').write_text(json.dumps(m))
  target=RUN/'spaces'/('restore-'+field+'-'+tag);p=h.Process(['restore',bad,target],dest/('restore-'+field+'.tty'))
  try:
   p.confirm('RESTORE');v=event_any(p,['RESTORED','ERROR']);accepted=v['event']=='RESTORED';out.append({'field':field,'accepted':accepted,'event':v,'target_created':target.exists()})
   if accepted:p.quit()
   else:
    p.process.wait(timeout=3);assert not target.exists()
   dump(dest/'restore.json',out)
   assert accepted==(baseline and field!='schema'),out[-1]
  finally:p.close()
 dump(dest/'restore.json',out);return out


def fault_status(dest,tag):
 out=[]
 for cmd,op in [('export-json','EXPORT_JSON'),('export-csv','EXPORT_CSV'),('backup','BACKUP')]:
  space=RUN/'spaces'/('fault-'+cmd+'-'+tag);target=RUN/('backups' if cmd=='backup' else 'exports')/('fault-'+cmd+'-'+tag);p=h.Process(['create',space],dest/(cmd+'-fault.tty'))
  try:
   p.event('READY');p.send('receipt TOKEN_SENTINEL_FIX');invalid=event_any(p,['ERROR']);assert 'TOKEN_SENTINEL_FIX' not in json.dumps(invalid) and invalid['code']=='INVALID_ID'
   conn=sqlite3.connect(space/'space.sqlite3');conn.execute("CREATE TRIGGER fail_final BEFORE UPDATE OF state ON job WHEN NEW.state='PUBLISHED' BEGIN SELECT RAISE(FAIL,'INJECTED'); END");conn.commit()
   p.send(cmd+' '+target.name);p.confirm(op);error=event_any(p,['ERROR','EXPORTED']);assert error['code']=='DELIVERY_UNKNOWN' and target.exists(),error;rid=error['request_id'];assert rid
   p.send('receipt '+rid);status=p.event('RECEIPT');assert status['state']=='DELIVERY_UNKNOWN' and status['job_state']=='PENDING',status
   conn.execute("CREATE TRIGGER fail_audit BEFORE INSERT ON access_event BEGIN SELECT RAISE(FAIL,'INJECTED'); END");conn.commit();p.send('receipt '+rid);denied=event_any(p,['ERROR','RECEIPT']);assert denied['state']=='UNKNOWN' and denied['code']=='AUDIT_UNAVAILABLE' and 'target_state' not in denied,denied
   conn.execute('DROP TRIGGER fail_audit');conn.commit();conn.close();exit=p.quit()
  finally:p.close()
  q=h.Process(['open-existing',space],dest/(cmd+'-reopen.tty'))
  try:
   q.event('READY');q.send('receipt '+rid);after=q.event('RECEIPT');assert after['state']=='DELIVERY_UNKNOWN',after;reopen_exit=q.quit()
  finally:q.close()
  out.append({'operation':op,'request_id':rid,'error_after_publish':error,'query':status,'audit_failure_query':denied,'normal_exit':exit,'new_process_query':after,'reopen_exit':reopen_exit,'target_exists':target.exists()})
 dump(dest/'fault-status.json',out);return out

def reconstruct_more(j,rec,dest,tag,trusted):
 out=[]
 pristine=pathlib.Path(j['export-json']);rewrite=RUN/'exports'/('whole-rewrite-'+tag);shutil.copytree(pristine,rewrite);manifest=rec.parse((rewrite/'manifest.json').read_bytes());data=rec.parse((rewrite/'data.json').read_bytes())
 for table in ['sources','observations','runs','confirmations','receipts','jobs','access_events']:data[table]=[]
 for field in ['data_revision','audit_cutoff']:data['space'][field]='0';manifest[field]='0'
 body=rec.canonical(data).encode();(rewrite/'data.json').write_bytes(body);manifest['files']=[{'path':'data.json','bytes':str(len(body)),'sha256':rec.sha(body)}];(rewrite/'manifest.json').write_text(rec.canonical(manifest));shutil.rmtree(rewrite/'originals')
 result=rec.reconstruct(rewrite);assert result['status']=='INTERNAL_CONSISTENCY_ONLY'
 try:rec.reconstruct(rewrite,trusted_manifest_sha256=trusted)
 except ValueError as e:assert str(e)=='TRUSTED_MANIFEST_MISMATCH'
 else:raise AssertionError('coherent wholesale rewrite accepted against trusted digest')
 out.append({'case':'coherent-whole-history-rewrite-same-space','unanchored_status':result['status'],'external_original_digest_rejected':True})
 owned=dest/'closure-journey';owned.mkdir();j=h.journey(owned,'closure-'+tag)
 # Whole valid package replacement: internal consistency cannot know which
 # independently specified source snapshot was intended.
 space=RUN/'spaces'/('empty-'+tag);target=RUN/'exports'/('empty-'+tag);p=h.Process(['create',space],dest/'empty.tty')
 try:
  p.event('READY');p.send('export-json '+target.name);p.confirm('EXPORT_JSON');p.event('EXPORTED')
  p.send('import '+str(ROOT/'tests/fixtures/r01/positions.csv'));p.event('PREVIEW');p.send('save');p.confirm('SAVE');p.event('SAVED');position_package=RUN/'exports'/('positions-'+tag);p.send('export-json '+position_package.name);p.confirm('EXPORT_JSON');p.event('EXPORTED');p.quit()
 finally:p.close()
 positions=rec.reconstruct(position_package,trusted_manifest_sha256=h.sha(position_package/'manifest.json'));assert positions['observation_versions']==2;out.append({'case':'BOM-CRLF-multiline-gaps-final-line-locations','status':positions['status']})
 internal=rec.reconstruct(target);assert internal['status']=='INTERNAL_CONSISTENCY_ONLY' and internal['source_set_integrity']=='UNVERIFIED_TRUSTED_SOURCE_REQUIRED'
 try:rec.reconstruct(target,trusted_manifest_sha256=trusted)
 except ValueError as e:assert str(e)=='TRUSTED_MANIFEST_MISMATCH'
 else:raise AssertionError('whole-package replacement was not bound to trusted source')
 out.append({'case':'whole-valid-package-replacement','unanchored_status':internal['status'],'source_set_integrity':internal['source_set_integrity'],'external_original_digest_rejected':True})
 # Positive closure with history, previous maintenance jobs and isolated restore.
 p=h.Process(['open-existing',j['space']],dest/'history.tty')
 try:
  p.event('READY');oid=j['receipts'][0]['observations'][0]['observation_id'];p.send('correct '+oid+' 1 '+str(ROOT/'tests/fixtures/r01/valid-duration.csv'));p.confirm('CORRECT');p.event('CORRECTED')
  p.send('retract '+oid+' 2');p.confirm('RETRACT');p.event('RETRACTED');p.send('compute');p.event('COMPUTED');label='history-'+tag;p.send('export-json '+label);p.confirm('EXPORT_JSON');p.event('EXPORTED');p.quit()
 finally:p.close()
 history=RUN/'exports'/label;result=rec.reconstruct(history,trusted_manifest_sha256=h.sha(history/'manifest.json'));assert result['observation_versions']==4 and result['run_count']==2
 out.append({'case':'correction-retraction-maintenance-history','status':result['status'],'versions':result['observation_versions']})
 restored=pathlib.Path(j['space']).with_name(pathlib.Path(j['space']).name.replace('journey-','restored-'));p=h.Process(['open-existing',restored],dest/'restored-export.tty')
 try:
  p.event('READY');label='restored-export-'+tag;p.send('export-json '+label);p.confirm('EXPORT_JSON');p.event('EXPORTED');p.quit()
 finally:p.close()
 package=RUN/'exports'/label;result=rec.reconstruct(package,trusted_manifest_sha256=h.sha(package/'manifest.json'));out.append({'case':'isolated-restore-history','status':result['status']})
 dump(dest/'closure-extra.json',out);return out


def scale_checks(dest,tag):
 generator=module(ROOT/'tools/r01-generate-fixtures.py','generator');rec=module(ROOT/'tools/r01-reconstruct.py','scale_reconstruct');out=[]
 for n in [1000,10000]:
  fixture=RUN/'fixtures'/('fix-scale-'+str(n)+'-'+tag+'.csv');generator.generate(n,fixture);space=RUN/'spaces'/('scale-'+str(n)+'-'+tag);package=RUN/'exports'/('scale-'+str(n)+'-'+tag);p=h.Process(['create',space],dest/('scale-'+str(n)+'.tty'),'release',True)
  try:
   p.event('READY');p.send('import '+str(fixture));p.event('PREVIEW');p.send('save');p.confirm('SAVE');p.event('SAVED');p.send('compute');p.event('COMPUTED');p.send('export-json '+package.name);p.confirm('EXPORT_JSON');p.event('EXPORTED',60)
   rid=json.loads((package/'manifest.json').read_text())['package_id'];samples=[]
   for i in range(12):
    start=time.monotonic();p.send('receipt '+rid);status=p.event('RECEIPT');samples.append((time.monotonic()-start)*1000);assert status['state']=='PUBLISHED'
   exit=p.quit();rss=[int(x.split()[0]) for x in p.lines if 'maximum resident set size' in x][-1]
  finally:p.close()
  start=time.monotonic();result=rec.reconstruct(package,trusted_manifest_sha256=h.sha(package/'manifest.json'));elapsed=time.monotonic()-start;assert result['observation_versions']==n
  out.append({'n':n,'status_samples_ms':samples,'status_p95_ms':max(samples[2:]),'reconstruction_single_sample_seconds':elapsed,'cli_peak_rss_bytes':rss,'exit':exit,'package':str(package),'trusted_manifest_sha256':h.sha(package/'manifest.json'),'input_sha256':h.sha(fixture),'verification':result['status']})
 dump(dest/'scale.json',{'binary_release':h.sha(ROOT/'target/release/ptds'),'method':'Per scale new process/store; status 2 warmups +10 retained samples nearest-rank P95; reconstruction one timed sample, not P95; OS load/cache uncontrolled; no claim that original full performance suite reran','samples':out,'reconstruction_10N_N':out[1]['reconstruction_single_sample_seconds']/out[0]['reconstruction_single_sample_seconds']});return out

def main():
 mode=sys.argv[1];tag=datetime.datetime.now(datetime.timezone.utc).strftime('%Y%m%dT%H%M%S%fZ');dest=D/'runs'/tag;dest.mkdir(parents=True,exist_ok=False)
 meta={'verification_sources':{str(p.relative_to(ROOT)):h.sha(p) for p in [ROOT/'tests/r01_audit_fix.py',ROOT/'tools/r01-reconstruct.py',ROOT/'tools/r01-run.py',ROOT/'tools/r01-generate-fixtures.py']},'mode':mode,'classification':'ENGINEERING','human':'NOT_RUN','reaudit':'NOT_RUN','binary_sha256':h.sha(ROOT/'target/debug/ptds')}
 try:
  if mode in ['baseline','journey']:
   j=h.journey(dest,tag);meta['journey']=j
   if mode=='baseline':
    rec=module(D/'before/tools/r01-reconstruct.py','old_reconstruct');meta['mutations']=mutations(pathlib.Path(j['export-json']),rec,dest,tag);meta['status_checks']=status_checks(j,dest,True);meta['restore_checks']=restore_checks(j,dest,tag,True)
  else:
   candidates=[]
   for p in sorted((D/'runs').glob('*/result.json')):
    x=json.loads(p.read_text())
    if x.get('mode')=='journey' and x.get('status')=='PASS':candidates.append(x['journey'])
   assert candidates,'NEW_JOURNEY_REQUIRED';j=candidates[-1]
   if mode=='status':meta['status_checks']=status_checks(j,dest,False)
   elif mode=='restore':meta['restore_checks']=restore_checks(j,dest,tag,False)
   elif mode=='verify':meta['faults']=fault_status(dest,tag)
   elif mode=='scale':meta['scale']=scale_checks(dest,tag)
   elif mode=='counterexamples':
    old=module(D/'before/tools/r01-reconstruct.py','frozen_old');fixed=module(ROOT/'tools/r01-reconstruct.py','candidate_fixed');package=pathlib.Path(j['export-json']);before=dest/'before';after=dest/'after';before.mkdir();after.mkdir();meta['before']=mutations(package,old,before,'before-'+tag);meta['after']=mutations(package,fixed,after,'after-'+tag);assert all(not x['accepted'] for x in meta['after'])
   elif mode=='reconstruct':
    rec=module(ROOT/'tools/r01-reconstruct.py','fixed_reconstruct');package=pathlib.Path(j['export-json']);trusted=h.sha(package/'manifest.json');good=rec.reconstruct(package,trusted_manifest_sha256=trusted);good.pop('logical_model');meta['positive']=good;meta['mutations']=mutations(package,rec,dest,tag);assert all(not x['accepted'] for x in meta['mutations']);meta['extra']=reconstruct_more(j,rec,dest,tag,trusted)
    sys.argv=['r01-reconstruct.py','self-check'];rec.main()
   else:raise ValueError('UNREGISTERED_MODE')
  meta['status']='PASS'
 except BaseException:
  meta['status']='FAIL';(dest/'failure.txt').write_text(traceback.format_exc());raise
 finally:dump(dest/'result.json',meta);print(json.dumps({'evidence':str(dest.relative_to(ROOT)),'status':meta['status']}))
if __name__=='__main__':main()
