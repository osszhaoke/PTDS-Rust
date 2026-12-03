#!/usr/bin/env python3
"""C/schema3 exact-artifact serial synthetic journeys. Never HUMAN acceptance."""
import argparse,hashlib,importlib.util,json,os,pathlib,resource,signal,sqlite3,time,traceback
from r02_ingest_journey import Process,ROOT,RUN,maintenance_faults
C=RUN/'C'
def sha(p):return hashlib.sha256(pathlib.Path(p).read_bytes()).hexdigest()
def verify_artifact(p):
 a=json.loads(p.read_text());binary=pathlib.Path(a['executable']);assert binary.is_absolute() and binary.is_relative_to(ROOT/'target/r02-c') and binary.resolve()==binary
 assert a['producer_status']=='PASS' and sha(binary)==a['sha256']
 for name,h in a['source_bindings'].items():assert sha(ROOT/name)==h,('SOURCE_DRIFT',name)
 assert sha(ROOT/'Cargo.lock')==a['lock_sha256'];return binary
spec=importlib.util.spec_from_file_location('c_reconstruct',ROOT/'tools/r02-reconstruct.py');reconstruct=importlib.util.module_from_spec(spec);spec.loader.exec_module(reconstruct)
def grant(p,count=10000):
 p.send(f'grant-start 600000 {count} 10485760');p.confirm('GRANT_START');r=p.event('GRANT_STARTED')['receipt'];assert r['state']=='COMMITTED' and r['grant_state']=='ACTIVE';return r
def replay(p,fixture):
 p.send('replay '+str(fixture));end=p.event('REPLAY_END',180);assert end['state']=='COMPLETED',end
 batches=[e['status'] for e in p.events if e.get('event')=='BATCH_COMMITTED'];p.events=[e for e in p.events if e.get('event') not in ['BATCH_COMMITTED','BATCH_INTENT']]
 assert all(b['state']=='COMMITTED' and b['durability']=='PERSISTED' for b in batches);assert sum(len(b['receipt']['events']) for b in batches)==int(end['committed_events']);assert int(end['max_queued_batches'])<=2
 return end,batches
def control(p,op):
 p.send('grant-'+op)
 if op=='resume':p.confirm('GRANT_RESUME')
 r=p.event('GRANT_CONTROL')['receipt'];assert r['state']=='COMMITTED';return r
def maintenance(p,tag,kind):
 name=kind+'-'+tag;p.send(kind+' '+name+(' export-json-'+tag if kind=='export-csv' else ''));p.confirm({'export-json':'EXPORT_JSON','export-csv':'EXPORT_CSV','backup':'BACKUP'}[kind]);r=p.event('EXPORTED',120);assert r['state']=='PUBLISHED'
 p.send('receipt '+r['package_id']);status=p.event('RECEIPT');assert status['state']=='PUBLISHED',status
 return {'path':str(C/('backups' if kind=='backup' else 'exports')/name),'publication':r,'status':status}
def run_journey(binary,dest,fixture):
 tag=dest.name;out={'classification':'AUTHOR_ENGINEERING','human':'NOT_RUN','independent_review':'NOT_RUN'};processes=[]
 try:
  space=C/'spaces'/tag;p=Process(binary,['create',space],dest/'journey.tty');processes.append(p);out['ready']=p.event('READY');g=grant(p);out['grant']=g
  out['first_replay'],batches=replay(p,fixture);assert out['first_replay']['committed_events']=='6';original=batches[0]['receipt'];out['original_receipt']=original
  for _ in range(2):p.send('receipt '+original['request_id']);assert p.event('RECEIPT')['receipt']==original
  p.send('source '+original['sources'][0]);source=p.event('SOURCE');assert source['original_utf8'].encode()==fixture.read_bytes().splitlines(keepends=True)[0];assert source['metadata']['continuous_ingest']['receipt']==original
  p.send('grant-status');assert p.event('GRANT_STATUS')['history']['current_consumption']['events']=='6'
  assert control(p,'pause')['grant_state']=='PAUSED';p.send('replay '+str(fixture));assert p.event('ERROR')['code']=='GRANT_NOT_ACTIVE'
  assert control(p,'resume')['grant_state']=='ACTIVE';assert control(p,'disconnect')['grant_state']=='PAUSED';assert control(p,'resume')['grant_state']=='ACTIVE'
  out['second_replay'],more=replay(p,fixture);out['all_batches']=batches+more;assert not set(original['events'])&set(more[0]['receipt']['events']);assert control(p,'revoke')['grant_state']=='REVOKED'
  p.send('replay '+str(fixture));assert p.event('ERROR')['code']=='GRANT_NOT_ACTIVE';p.send('receipt '+original['request_id']);assert p.event('RECEIPT')['receipt']==original
  p.send('compute '+original['observations'][0]['observation_id']);assert p.event('COMPUTED')['status']=='PUBLISHED';p.send('result');out['calculation']=p.event('RESULT')['run'];assert out['calculation']['results'][0]['value']=='1.025'
  out['maintenance']={kind:maintenance(p,tag,kind) for kind in ['export-json','export-csv','backup']}
  package=pathlib.Path(out['maintenance']['export-json']['path']);anchor=out['maintenance']['export-json']['publication']['manifest_digest'];rebuilt=reconstruct.reconstruct(package,trusted_publication_digest=anchor);assert rebuilt['source_count']==12 and rebuilt['observation_versions']==12;out['reconstruction']={k:v for k,v in rebuilt.items() if k!='logical_model'}
  out['normal_exit']=p.quit();assert out['normal_exit']['exit_ready_seen']
  q=Process(binary,['open-existing',space],dest/'reopen.tty');processes.append(q);q.event('READY');assert q.process.pid!=p.process.pid;q.send('receipt '+original['request_id']);assert q.event('RECEIPT')['receipt']==original;q.send('grant-status '+g['grant_id']);assert q.event('GRANT_STATUS')['history']['state']=='REVOKED';q.send('page');assert len(q.event('PAGE')['rows'])==12;q.send('result');assert q.event('RESULT')['run']==out['calculation'];out['reopen_exit']=q.quit()
  restored=C/'spaces'/('restored-'+tag);r=Process(binary,['restore',out['maintenance']['backup']['path'],restored],dest/'restore.tty');processes.append(r);r.confirm('RESTORE');r.event('RESTORED');out['restore_exit']=r.quit()
  u=Process(binary,['open-existing',restored],dest/'restored.tty');processes.append(u);u.event('READY');u.send('receipt '+original['request_id']);assert u.event('RECEIPT')['receipt']==original;u.send('grant-resume');assert u.event('ERROR')['code']=='GRANT_NOT_ACTIVE';u.send('page');assert len(u.event('PAGE')['rows'])==12;out['restored_export']=maintenance(u,tag+'-restored','export-json');rr=reconstruct.reconstruct(pathlib.Path(out['restored_export']['path']),trusted_publication_digest=out['restored_export']['publication']['manifest_digest']);assert rr['observation_versions']==12;out['restored_exit']=u.quit()
  out['maintenance_faults']=maintenance_faults(binary,C,dest,space)
  out.update(status='PASS',space=str(space),restored=str(restored))
 except BaseException:out['status']='FAIL';(dest/'failure.txt').write_text(traceback.format_exc());raise
 finally:out['processes']=[p.close() for p in processes];(dest/'journey.json').write_text(json.dumps(out,indent=2));print(json.dumps({'status':out['status'],'evidence':str(dest)}))
 return out

def run_scale(binary,dest,fixture):
 tag=dest.name;out={'classification':'AUTHOR_ENGINEERING','human':'NOT_RUN','binary_sha256':sha(binary),'input_sha256':sha(fixture)};p=None
 try:
  count=len(fixture.read_bytes().splitlines());assert count in [1000,10000];out['events']=count;space=C/'spaces'/tag;p=Process(binary,['create',space],dest/'scale.tty');p.event('READY');g=grant(p,count)
  started=time.monotonic();out['replay'],batches=replay(p,fixture);out['replay_seconds']=time.monotonic()-started;assert int(out['replay']['committed_events'])==count
  p.send('grant-status');h=p.event('GRANT_STATUS')['history'];assert h['state']=='EXPIRED' and h['current_consumption']['events']==str(count)
  started=time.monotonic();out['export']=maintenance(p,tag,'export-json');out['export_seconds']=time.monotonic()-started;out['exit']=p.quit();out['db_bytes']=(space/'space.sqlite3').stat().st_size
  package=pathlib.Path(out['export']['path']);out['package_bytes']=sum(f.stat().st_size for f in package.rglob('*') if f.is_file());started=time.monotonic();r=reconstruct.reconstruct(package,trusted_publication_digest=out['export']['publication']['manifest_digest']);assert r['observation_versions']==count;out['reconstruction_seconds']=time.monotonic()-started
  db=sqlite3.connect('file:'+str(space/'space.sqlite3')+'?mode=ro',uri=True);out['counters']=dict(zip(['raw_bytes','metadata_bound','version_count','business_events','maintenance_events','data_revision','history_revision'],db.execute("SELECT raw_bytes,metadata_bound,version_count,business_events,(SELECT count(*) FROM access_event WHERE class='MAINTENANCE'),data_revision,history_revision FROM space").fetchone()));db.close();out['status']='PASS'
 except BaseException:out['status']='FAIL';(dest/'failure.txt').write_text(traceback.format_exc());raise
 finally:
  if p:out['process']=p.close()
  out['child_peak_rss_bytes_upper_bound']=resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss;out['harness_peak_rss_bytes']=resource.getrusage(resource.RUSAGE_SELF).ru_maxrss;out['memory_basis']='macOS ru_maxrss bytes; child high-water maximum includes local lease subprocesses, conservative upper bound, not summed RSS';(dest/'scale.json').write_text(json.dumps(out,indent=2));print(json.dumps({'status':out['status'],'evidence':str(dest)}))
 return out

def run_controls(binary,dest,fixture):
 assert len(fixture.read_bytes().splitlines())==1000,'CONTROL_FIXTURE_REQUIRES_1000_EVENTS'
 out={'classification':'AUTHOR_ENGINEERING','human':'NOT_RUN','cases':[]};processes=[]
 try:
  for op in ['pause','revoke','disconnect','cancel']:
   space=C/'spaces'/(dest.name+'-'+op);p=Process(binary,['create',space],dest/(op+'.tty'));processes.append(p);p.event('READY');g=grant(p);p.send('replay '+str(fixture));first=p.event('BATCH_INTENT');baseline=p.event('BATCH_COMMITTED')['status'];assert baseline['state']=='COMMITTED';p.send('cancel' if op=='cancel' else 'grant-'+op)
   end=p.event('REPLAY_END');assert end['state']=='STOPPED_QUERY_ORIGINAL_REQUESTS',end
   error=p.event('ERROR');assert error['code'] in ['CANCELLED','CANCELLED_NOT_COMMITTED'],error
   if op!='cancel':
    ctl=p.event('GRANT_CONTROL')['receipt'];assert ctl['grant_state']==('REVOKED' if op=='revoke' else 'PAUSED')
   else:ctl=None
   p.send('receipt '+first['status']['request_id']);status=p.event('RECEIPT');assert status['state'] in ['COMMITTED','CANCELLED','INTERRUPTED'],status
   p.send('grant-status');history=p.event('GRANT_STATUS')['history'];assert history['state']==('ACTIVE' if op=='cancel' else 'REVOKED' if op=='revoke' else 'PAUSED')
   db=sqlite3.connect('file:'+str(space/'space.sqlite3')+'?mode=ro',uri=True)
   counts=db.execute("SELECT (SELECT count(*) FROM ingest_event),(SELECT count(*) FROM batch_intent WHERE state='PENDING')").fetchone();assert counts[0]==int(end['committed_events']) and counts[1]==0 and counts[0]<1000,counts
   audit_counts={'operation':'INGEST_COMMIT','baseline_request':baseline['request_id'],'baseline_audit_seq':baseline['receipt']['audit_seq']}
   total_commits=db.execute("SELECT count(*) FROM access_event WHERE operation='INGEST_COMMIT'").fetchone()[0]
   assert total_commits==int(end['committed_batches']) and total_commits>0
   audit_counts['total_commits']=total_commits
   if ctl:
    cutoff=int(ctl['audit_seq'])
    before=db.execute("SELECT count(*) FROM access_event WHERE operation='INGEST_COMMIT' AND seq<?",(cutoff,)).fetchone()[0]
    after=db.execute("SELECT count(*) FROM access_event WHERE operation='INGEST_COMMIT' AND seq>?",(cutoff,)).fetchone()[0]
    assert int(baseline['receipt']['audit_seq'])<cutoff and before==total_commits and before>0
    assert after==0
    audit_counts.update(before_control=before,after_control=after,control_audit_seq=cutoff)
   # Request another observable turn, then wait beyond the producer's next-batch interval.
   deadline=time.monotonic()+.3
   while time.monotonic()<deadline:p.pump(.025)
   assert db.execute('SELECT count(*) FROM ingest_event').fetchone()[0]==counts[0];db.close()
   out['cases'].append({'operation':op,'end':end,'status':status,'control':ctl,'exit':p.quit(),'post_control_events':0,'observation_window_ms':300,'audit_counts':audit_counts})
  # Actual PTY response channel loss after durable intent. This is an abnormal fault,
  # never counted as normal quit; receipt may already have committed at the cut.
  space=C/'spaces'/(dest.name+'-response-loss');p=Process(binary,['create',space],dest/'response-loss.tty');p.event('READY');grant(p);p.send('replay '+str(fixture));first=p.event('BATCH_INTENT')['status'];os.close(p.master);actions=[]
  try:
   deadline=time.monotonic()+5
   while p.process.poll() is None and time.monotonic()<deadline:time.sleep(.02)
   if p.process.poll() is None:
    os.killpg(p.process.pid,signal.SIGTERM);actions.append('SIGTERM');p.process.wait(timeout=2)
   assert p.group_absent();p.log.close();loss={'pid':p.process.pid,'returncode':p.process.returncode,'method':'PTY_RESPONSE_CHANNEL_CLOSED','normal':False,'cleanup_actions':actions,'group_absent':True,'known_request':first['request_id']}
  finally:
   if p.process.poll() is None:os.killpg(p.process.pid,signal.SIGKILL);p.process.wait(timeout=2)
  q=Process(binary,['open-existing',space],dest/'response-recovery.tty');processes.append(q);q.event('READY');q.send('receipt '+first['request_id']);status=q.event('RECEIPT');assert status['state'] in ['COMMITTED','INTERRUPTED','CANCELLED'],status
  q.send('grant-resume');assert q.event('ERROR')['code']=='GRANT_NOT_ACTIVE';out['response_loss']={'fault':loss,'status':status,'exit':q.quit()};out['status']='PASS'
 except BaseException:out['status']='FAIL';(dest/'failure.txt').write_text(traceback.format_exc());raise
 finally:out['processes']=[p.close() for p in processes];(dest/'controls.json').write_text(json.dumps(out,indent=2));print(json.dumps({'status':out['status'],'evidence':str(dest)}))
 return out

def main():
 a=argparse.ArgumentParser();a.add_argument('--artifacts',type=pathlib.Path,required=True);a.add_argument('--fixture',type=pathlib.Path,required=True);a.add_argument('--case-id',required=True);a.add_argument('--mode',choices=['journey','scale','empty','controls'],default='journey');args=a.parse_args();assert args.fixture.parent==C/'fixtures' and args.fixture.resolve()==args.fixture;assert args.case_id.isascii() and args.case_id.replace('-','').isalnum();dest=C/'journeys'/args.case_id;dest.mkdir();binary=verify_artifact(args.artifacts)
 if args.mode=='empty':
  p=Process(binary,['create',C/'spaces'/args.case_id],dest/'empty.tty')
  try:
   p.event('READY');out=maintenance(p,args.case_id,'export-json');out['exit']=p.quit();(dest/'empty.json').write_text(json.dumps(out,indent=2))
  finally:p.close()
 else:{'journey':run_journey,'scale':run_scale,'controls':run_controls}[args.mode](binary,dest,args.fixture)
if __name__=='__main__':main()
