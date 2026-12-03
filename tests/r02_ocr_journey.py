"""B1 actual synthetic host/worker/window and maintenance journey. Never HUMAN acceptance."""
import base64,copy,hashlib,importlib.util,json,os,pathlib,signal,sqlite3,struct,subprocess,sys,time,traceback
from r02_ocr_compare import recv,exchange,request,end_worker,verify_inventory,sha
from r02_ingest_journey import Process as TTY
R=pathlib.Path(__file__).resolve().parents[1]; RUN=pathlib.Path('/PTDS_LOCAL_HOME/Downloads/PTDS-Rust-R02-Synthetic-Run-01'); B=RUN/'B1'
SELECTED=json.loads((R/'adapters/ocr/selected-engine.json').read_text())
class Host:
 def __init__(self,binary,mode,space,out):
  self.log=(out/'protocol.jsonl').open('x');self.p=subprocess.Popen([str(binary),'ocr-host',mode,str(space)],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE,start_new_session=True,env={'PATH':'/usr/bin:/bin','LANG':'en_US.UTF-8'});self.ended=False
  self.ready=self.read();assert self.ready['protocol']=='HOST/1';self.call({'op':'hello','protocol':'HOST/1'})
 def read(self):
  a=recv(self.p.stdout.fileno());self.log.write(json.dumps(a,ensure_ascii=False)+'\n');self.log.flush();return a
 def send(self,v):
  b=json.dumps(v,separators=(',',':')).encode();self.p.stdin.write(struct.pack('>I',len(b))+b);self.p.stdin.flush()
 def call(self,v,code=None):
  self.send(v);a=self.read()
  if code:assert a['event']=='ERROR' and a['code']==code,(code,a)
  else:assert a['event']!='ERROR',a
  return a
 def quit(self):
  self.send({'op':'quit'});assert self.read()['event']=='EXIT_READY';t=end_worker(self.p,True);assert t['normal'] and t['group_absent'],t;self.ended=True;return t
 def close(self):
  t=end_worker(self.p,self.ended);self.log.close();return t

def image_dimensions(image):
 b=pathlib.Path(image['path']).read_bytes();return [str(x) for x in struct.unpack('>II',b[16:24])]
def real_worker(out):
 verify_inventory(SELECTED['installed_inventory'])
 cmd=['/usr/bin/sandbox-exec','-f',SELECTED['sandbox'],SELECTED['python'],'-B',SELECTED['worker'],SELECTED['worker_config']]
 err=(out/'worker.stderr').open('xb');p=subprocess.Popen(cmd,stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=err,env=SELECTED['environment'],cwd=SELECTED['cwd'],start_new_session=True)
 try:
  assert recv(p.stdout.fileno())['event']=='READY';result,_=exchange(p,request(SELECTED['images'][0],'actual-b1-worker'));term=end_worker(p,True);assert term['normal'];verify_inventory(SELECTED['installed_inventory']);return result,term
 finally:end_worker(p,False);err.close()
def ingest(h,result):
 image=SELECTED['images'][0];v=h.call({'op':'begin','image_id':image['id'],'decoded_dimensions':image_dimensions(image)});raw=copy.deepcopy(result);raw['request_id']=v['job_id'];return h.call({'op':'result','job_id':v['job_id'],'worker_result':raw})
def edit(h,ordinal,value,field='value'):
 return h.call({'op':'edit','ordinal':str(ordinal),'field':field,'value':value,'reason':'ENGINEERING synthetic explicit review'})
def confirm(h):
 review=h.call({'op':'review'})['dto'];return h.call({'op':'confirm','response':review['response']})['receipt']
def protocol(binary,out):
 result,worker=real_worker(out);space=B/'spaces'/out.name;holders=[];checks=[];report={'worker':worker}
 def start(mode,where,label):
  d=out/label;d.mkdir();h=Host(binary,mode,where,d);holders.append(h);return h
 try:
  h=start('create',space,'first');preview=ingest(h,result);request_id=preview['request_id']
  assert h.call({'op':'request','request_id':request_id})['request']['state']=='PENDING'
  dto=h.call({'op':'review'})['dto'];h.call({'op':'confirm','response':dto['response']},'UNRESOLVED_SELECTION');assert h.call({'op':'page','offset':'0'})['rows']==[];checks.append('unconfirmed_and_unresolved_no_save')
  edit(h,1,'1500');edit(h,2,'101.25');old=h.call({'op':'review'})['dto'];edit(h,1,'1501');h.call({'op':'confirm','response':old['response']},'REVIEW_STALE');checks.append('edit_invalidates_old_confirmation')
  edit(h,1,'1500');receipt=confirm(h);assert receipt['request_id']==request_id
  immediate=h.call({'op':'request','request_id':request_id})['request'];assert immediate['state']=='COMMITTED' and immediate['receipt']==receipt;checks.append('same_session_immediate_original_committed_receipt')
  source=h.call({'op':'source','source_id':receipt['source_id']});assert base64.b64decode(source['original_base64'])==pathlib.Path(SELECTED['images'][0]['path']).read_bytes()
  commit=source['metadata']['commits'][0];assert commit['receipt']==receipt and commit['confirmation']['candidate']['base_rows'][0]['value']=='1025';assert commit['confirmation']['candidate']['rows'][0]['value']=='1500';assert commit['confirmation']['candidate']['edits'];assert commit['confirmation']['release_channel']=='LOCAL_HOST_UI';checks.append('original_raw_edits_receipt_audited')
  after_source=h.call({'op':'request','request_id':request_id})['request'];assert after_source['state']=='COMMITTED' and after_source['receipt']==receipt;checks.append('after_source_original_committed_receipt')
  h.call({'op':'confirm','response':old['response']},'REVIEW_UNKNOWN');checks.append('confirmation_one_use')
  # Same bytes create an independent source; request reuse alone is not an import identity.
  v=ingest(h,result);assert v['request_id']!=request_id;edit(h,1,'1025');edit(h,2,'101.25');receipt2=confirm(h);assert receipt2['source_id']!=receipt['source_id'];checks.append('same_bytes_independent_sources')
  pending=h.call({'op':'begin','image_id':SELECTED['images'][0]['id'],'decoded_dimensions':image_dimensions(SELECTED['images'][0])});h.call({'op':'cancel'});raw=copy.deepcopy(result);raw['request_id']=pending['job_id'];h.call({'op':'result','job_id':pending['job_id'],'worker_result':raw},'STALE_OCR_RESULT');assert len(h.call({'op':'page','offset':'0'})['rows'])==4;checks.append('cancel_late_worker_no_save')
  # Cross-session old decision cannot be recovered.
  ingest(h,result);edit(h,1,'1025');edit(h,2,'101.25');stale=h.call({'op':'review'})['dto'];term1=h.quit();q=start('open-existing',space,'reopen');assert q.p.pid!=h.p.pid;q.call({'op':'confirm','response':stale['response']},'REVIEW_UNKNOWN');assert q.call({'op':'request','request_id':request_id})['request']['state']=='COMMITTED';assert q.call({'op':'source','source_id':receipt['source_id']})['metadata']['commits'][0]['receipt']==receipt;checks.append('real_exit_new_pid_old_receipts_no_old_confirmation')
  # A second physical owner is refused; this is a separate process, not another Store object.
  p=subprocess.run([str(binary),'ocr-host','open-existing',str(space)],input=b'',capture_output=True,timeout=10);assert p.returncode!=0;checks.append('second_owner_rejected')
  q.quit()
  # Fail auditing in a new isolated synthetic database; query must return code only.
  db=space/'space.sqlite3'
  assert db.exists(),list(space.iterdir())
  with sqlite3.connect(db) as c:c.execute("CREATE TRIGGER b1_audit_fail BEFORE INSERT ON access_event BEGIN SELECT RAISE(ABORT,'synthetic'); END")
  f=start('open-existing',space,'audit-fail')
  for op in [{'op':'source','source_id':receipt['source_id']},{'op':'page','offset':'0'},{'op':'request','request_id':request_id}]:
   r=f.call(op,'AUDIT_UNAVAILABLE');assert set(r)=={'event','code','request_action'}
  f.quit();checks.append('audit_failure_zero_sensitive_release')
  with sqlite3.connect(db) as c:c.execute('DROP TRIGGER b1_audit_fail')
  report.update(status='PASS',checks=checks,space=str(space),receipts=[receipt,receipt2],normal_exit=term1)
 finally:report['terminals']=[h.close() for h in holders]
 return report

def gui(native,out):
 space=B/'spaces'/out.name;results=[]
 for mode,label in [('create','window-create'),('open-existing','window-reopen')]:
  dest=out/label
  p=subprocess.Popen([str(native),mode,str(space),'--engineering',str(dest)],stdout=subprocess.PIPE,stderr=subprocess.PIPE,start_new_session=True,env={'PATH':'/usr/bin:/bin','LANG':'en_US.UTF-8'})
  try:stdout,stderr=p.communicate(timeout=180)
  except subprocess.TimeoutExpired:
   os.killpg(p.pid,signal.SIGTERM);stdout,stderr=p.communicate(timeout=8);raise
  (out/(label+'.stdout')).write_bytes(stdout);(out/(label+'.stderr')).write_bytes(stderr)
  assert p.returncode==0,(mode,p.returncode,stderr)
  result=json.loads((dest/'window-result.json').read_text());assert result['error']=='' and all('error' not in x for x in result['events']),result
  assert result['core_terminal']['normal'] and all(t['normal'] for t in result['resources']),result
  results.append({'window_pid':p.pid,'window_returncode':p.returncode,'result':result})
 assert results[0]['window_pid']!=results[1]['window_pid'];assert results[0]['result']['core_terminal']['pid']!=results[1]['result']['core_terminal']['pid']
 receipt=next(x['receipt'] for x in results[0]['result']['events'] if x.get('event')=='COMMITTED')
 for index,window in enumerate(results):
  statuses=[x['request'] for x in window['result']['events'] if x.get('event')=='REQUEST_STATUS']
  assert len(statuses)==(2 if index==0 else 1),statuses
  assert all(x['state']=='COMMITTED' and x['receipt']==receipt and x['request_id']==receipt['request_id'] for x in statuses),statuses
 return {'status':'PASS','space':str(space),'windows':results}

def maintenance(binary,out,source_space):
 spec=importlib.util.spec_from_file_location('r02rebuild',R/'tools/r02-reconstruct.py');mod=importlib.util.module_from_spec(spec);spec.loader.exec_module(mod)
 from r02_reconstruct import mutate_package
 report={'maintenance':[],'terminals':[]};hosts=[]
 def tty(args,label):
  h=TTY(binary,args,out/(label+'.tty'));hosts.append(h);return h
 try:
  h=tty(['open-existing',source_space],'maintenance');h.event('READY');h.send('page');before=h.event('PAGE')['rows'];assert before
  h.send('compute');assert h.event('COMPUTED')['status']=='PUBLISHED';h.send('result');computed=h.event('RESULT')['run']
  assert {x['value'] for x in computed['results']}=={'1.5','1.0125'},computed
  for command,op in [('export-json','EXPORT_JSON'),('export-csv','EXPORT_CSV'),('backup','BACKUP')]:
   label=out.name+'-'+command;h.send(command+' '+label+(' '+out.name+'-export-json' if command=='export-csv' else ''));h.confirm(op);e=h.event('EXPORTED',30);assert e['state']=='PUBLISHED';report['maintenance'].append(e);report[command]=str(B/('backups' if command=='backup' else 'exports')/label);h.send('receipt '+e['package_id']);assert h.event('RECEIPT')['state']=='PUBLISHED'
  report['exit']=h.quit();package=pathlib.Path(report['export-json']);anchor=report['maintenance'][0]['manifest_digest'];rebuild=mod.reconstruct(package,trusted_publication_digest=anchor);assert rebuild['status']=='PASS_TRUSTED_PACKAGE' and rebuild['observation_versions']==len(before)
  report['reconstruction']={k:v for k,v in rebuild.items() if k!='logical_model'};report['mutation_cases']=[]
  edits={
   'confirmation':lambda d:d['confirmations'].pop(next(i for i,c in enumerate(d['confirmations']) if c['operation']=='SAVE')),
   'ocr_extraction':lambda d:next(c for c in d['confirmations'] if c['operation']=='SAVE')['candidate'].update(extraction=None),
   'ocr_edit':lambda d:next(c for c in d['confirmations'] if c['operation']=='SAVE')['candidate']['edits'].pop(),
   'locator':lambda d:d['sources'][0]['locations'].pop(),
   'audit':lambda d:d['access_events'].pop(0),
   'receipt_history':lambda d:d['observations'].pop(),
   'compute_result':lambda d:d['runs'][0]['results'].pop()}
  for name,mutate in edits.items():
   bad=B/'exports'/(out.name+'-'+name);mutate_package(package,bad,mutate)
   try:mod.reconstruct(bad)
   except (ValueError,KeyError,IndexError) as e:report['mutation_cases'].append({'case':name,'rejected':True,'code':str(e)})
   else:raise AssertionError('ACCEPTED_MUTATION '+name)
  restored=B/'spaces'/(out.name+'-restored');t=tty(['restore',report['backup'],restored],'restore');t.confirm('RESTORE');t.event('RESTORED');t.quit();u=tty(['open-existing',restored],'restored');u.event('READY');u.send('page');assert u.event('PAGE')['rows']==before;u.send('result');assert u.event('RESULT')['run']['results']==computed['results'];u.quit()
  qdir=out/'restored-source';qdir.mkdir();q=Host(binary,'open-existing',restored,qdir)
  try:
   src=q.call({'op':'source','source_id':before[0]['source_id']});commit=src['metadata']['commits'][0];assert commit['confirmation']['candidate']['edits'];assert commit['confirmation']['candidate']['base_rows'][0]['value']=='1025';q.quit()
  finally:report['restored_source_terminal']=q.close()
  report.update(status='PASS',space=str(source_space),restored=str(restored))
 finally:report['terminals']=[x.close() for x in hosts]
 return report

def boundaries(binary,out):
 cases=[]
 folder=out/'negotiation';folder.mkdir();p=subprocess.Popen([str(binary),'ocr-host','create',str(B/'spaces'/(out.name+'-negotiation'))],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE,start_new_session=True)
 try:
  assert recv(p.stdout.fileno())['event']=='READY'
  for req,code in [({'op':'page','offset':'0'},'PROTOCOL_REQUIRED'),({'op':'hello','protocol':'HOST/0'},'PROTOCOL_VERSION')]:
   b=json.dumps(req).encode();p.stdin.write(struct.pack('>I',len(b))+b);p.stdin.flush();r=recv(p.stdout.fileno());assert r['event']=='ERROR' and r['code']==code
  b=b'{"op":"quit"}';p.stdin.write(struct.pack('>I',len(b))+b);p.stdin.flush();assert recv(p.stdout.fileno())['event']=='EXIT_READY';assert end_worker(p,True)['normal'];cases.append({'case':'missing_or_wrong_protocol','rejected_before_data':True})
 finally:end_worker(p,False)
 for name,payload in [('oversize',struct.pack('>I',10*1024*1024+1)),('truncated',struct.pack('>I',80)+b'{'),('duplicate',None)]:
  if payload is None:
   b=b'{"op":"hello","op":"page"}';payload=struct.pack('>I',len(b))+b
  p=subprocess.Popen([str(binary),'ocr-host','create',str(B/'spaces'/(out.name+'-'+name))],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE,start_new_session=True)
  try:
   assert recv(p.stdout.fileno())['event']=='READY';p.stdin.write(payload);p.stdin.close();p.wait(timeout=8);assert p.returncode!=0;rest=p.stdout.read();assert b'COMMITTED' not in rest;cases.append({'case':name,'exit_code':p.returncode})
  finally:assert end_worker(p,False)['group_absent']
 # Loss after COMMIT: close the read end before confirm; stdin remains alive until core fails its release.
 raw,worker=real_worker(out);folder=out/'lost-response';folder.mkdir();space=B/'spaces'/(out.name+'-lost');h=Host(binary,'create',space,folder)
 try:
  v=ingest(h,raw);edit(h,1,'1025');edit(h,2,'101.25');dto=h.call({'op':'review'})['dto'];h.p.stdout.close();h.send({'op':'confirm','response':dto['response']});h.p.wait(timeout=8);assert h.p.returncode!=0
 finally:h.close()
 folder=out/'lookup';folder.mkdir();q=Host(binary,'open-existing',space,folder)
 try:
  status=q.call({'op':'request','request_id':v['request_id']})['request'];assert status['state']=='COMMITTED';assert len(q.call({'op':'page','offset':'0'})['rows'])==2;q.call({'op':'confirm','response':dto['response']},'REVIEW_UNKNOWN');q.quit();cases.append({'case':'postcommit_response_loss','state':status['state'],'same_request':v['request_id']})
 finally:q.close()
 # Fail SAVE audit: transaction leaves zero source/observation/confirmation/receipt rows.
 with sqlite3.connect(space/'space.sqlite3') as c:c.execute("CREATE TRIGGER b1_save_fail BEFORE INSERT ON access_event WHEN new.operation='SAVE' BEGIN SELECT RAISE(ABORT,'synthetic'); END")
 folder=out/'precommit';folder.mkdir();q=Host(binary,'open-existing',space,folder)
 try:
  ingest(q,raw);edit(q,1,'1025');edit(q,2,'101.25');dto=q.call({'op':'review'})['dto'];q.call({'op':'confirm','response':dto['response']},'AUDIT_UNAVAILABLE');assert len(q.call({'op':'page','offset':'0'})['rows'])==2;assert q.call({'op':'request','request_id':dto['response']['request_id']})['request']['state']!='COMMITTED';q.quit()
 finally:q.close()
 with sqlite3.connect(space/'space.sqlite3') as c:
  assert c.execute('SELECT count(*) FROM source').fetchone()[0]==1
  assert c.execute('SELECT count(*) FROM receipt').fetchone()[0]==1
 cases.append({'case':'precommit_audit_failure','new_saved_records':0})
 return {'status':'PASS','cases':cases,'worker':worker}

def scale(binary,out):
 # Persistence-only N/10N. Exact frozen real OCR result, no quality denominator inflation or claimed fresh OCR.
 raw,worker=real_worker(out);samples=[]
 for n in [40,400]:
  folder=out/str(n);folder.mkdir();space=B/'spaces'/(out.name+'-'+str(n));h=Host(binary,'create',space,folder);times=[];start=time.monotonic()
  try:
   for i in range(n):
    t=time.monotonic();ingest(h,raw);edit(h,1,'1025');edit(h,2,'101.25');confirm(h);times.append(time.monotonic()-t)
   total=time.monotonic()-start;rows=[]
   for offset in range(0,n*2,200):rows.extend(h.call({'op':'page','offset':str(offset)})['rows'])
   assert len(rows)==n*2 and len({x['source_id'] for x in rows})==n;term=h.quit()
  finally:h.close()
  samples.append({'n':n,'seconds':total,'per_save_seconds':times,'db_bytes':(space/'space.sqlite3').stat().st_size,'rows':len(rows),'normal_exit':term})
 return {'status':'PASS','scope':'same frozen real OCR result, independent source identities; persistence/metadata growth only','samples':samples,'time_growth':samples[1]['seconds']/samples[0]['seconds'],'size_growth':samples[1]['db_bytes']/samples[0]['db_bytes'],'worker':worker}

def main():
 if SELECTED.get('status') != 'B1_TEMPORARY_ENGINE':
  sys.exit('ENGINE_NOT_ADMITTED: this checkout has no executable B1 OCR selection')
 cfg=json.loads(pathlib.Path(sys.argv[1]).read_text());out=pathlib.Path(cfg['output']);assert out.parent==B/'journeys';out.mkdir()
 for kind in ['spaces','exports','backups','fixtures']:(B/kind).mkdir(exist_ok=True)
 report={'evidence':'ENGINEERING','human':'NOT_RUN','independent_review':'NOT_RUN'}
 try:
  binary=R/'target/r02/debug/ptds';assert sha(binary)==cfg['rust_sha256']
  native=R/'target/r02-native/PTDSSyntheticReview';assert sha(native)==cfg['native_sha256']
  mode=cfg['mode']
  if mode=='maintenance':
   assert sha(pathlib.Path(cfg['space'])/'space.sqlite3')==cfg['space_before_sha256'],'MUTABLE_SPACE_START_IDENTITY'
   report['space_before_sha256']=cfg['space_before_sha256']
  report.update(gui(native,out) if mode=='gui' else protocol(binary,out) if mode=='protocol' else maintenance(binary,out,pathlib.Path(cfg['space'])) if mode=='maintenance' else boundaries(binary,out) if mode=='boundaries' else scale(binary,out))
 except Exception as e:report.update(status='FAIL',error=repr(e),traceback=traceback.format_exc())
 (out/'results.json').write_text(json.dumps(report,ensure_ascii=False,indent=2));print(json.dumps({'status':report['status'],'output':str(out),'error':report.get('error')}));return report['status']!='PASS'
if __name__=='__main__':sys.exit(main())
