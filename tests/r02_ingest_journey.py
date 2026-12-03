#!/usr/bin/env python3
"""R02 exact-artifact PTY journey. Synthetic automation is never HUMAN acceptance."""
import argparse,hashlib,json,os,pathlib,pty,select,subprocess,termios,time,signal,tempfile,traceback
ROOT=pathlib.Path(__file__).resolve().parents[1]
RUN=pathlib.Path('/PTDS_LOCAL_HOME/Downloads/PTDS-Rust-R02-Synthetic-Run-01')
def sha(p):return hashlib.sha256(pathlib.Path(p).read_bytes()).hexdigest()
def verify_artifact(path):
 a=json.loads(path.read_text());binary=pathlib.Path(a['executable'])
 assert binary.is_absolute() and binary.is_relative_to(ROOT/'target/r02') and binary.resolve()==binary,'R02_ARTIFACT_PATH'
 assert sha(binary)==a['sha256'] and a['producer_status']=='PASS','ARTIFACT_IDENTITY'
 for p,h in a['source_bindings'].items():assert sha(ROOT/p)==h,('SOURCE_DRIFT',p)
 assert sha(ROOT/'Cargo.lock')==a['lock_sha256'];return binary
class Process:
 def __init__(self,binary,args,log):
  master,slave=pty.openpty();attrs=termios.tcgetattr(slave);attrs[3]&=~termios.ECHO;termios.tcsetattr(slave,termios.TCSANOW,attrs)
  self.master=master;self.pending=b'';self.lines=[];self.events=[];self.log=log.open('xb');self.cleaned=False;self.probe_errors=[];self.command=[str(binary),*map(str,args)]
  try:self.process=subprocess.Popen(self.command,stdin=slave,stdout=slave,stderr=slave,env={'PATH':'/usr/bin:/bin:/usr/sbin:/sbin','LANG':'en_US.UTF-8'},start_new_session=True)
  finally:os.close(slave)
 def send(self,line):os.write(self.master,(line+'\n').encode())
 def pump(self,timeout=.05):
  if not select.select([self.master],[],[],timeout)[0]:return
  try:chunk=os.read(self.master,65536)
  except OSError:return
  self.log.write(chunk);self.log.flush();self.pending+=chunk
  while b'\n' in self.pending:
   raw,self.pending=self.pending.split(b'\n',1);line=raw.rstrip(b'\r').decode();self.lines.append(line)
   if line.startswith('{'):
    try:self.events.append(json.loads(line))
    except ValueError:pass
 def event(self,name,timeout=15):
  until=time.monotonic()+timeout
  while time.monotonic()<until:
   for i,e in enumerate(self.events):
    if e.get('event')==name:return self.events.pop(i)
    if e.get('event')=='ERROR':raise AssertionError(e)
   self.pump()
   if self.process.poll() is not None:raise AssertionError({'exit':self.process.returncode,'last_lines':self.lines[-8:]})
  raise TimeoutError(name)
 def confirm(self,operation):
  until=time.monotonic()+10
  while time.monotonic()<until:
   for i,l in enumerate(self.lines):
    if l.startswith('CONFIRM '+operation+' '):self.lines.pop(i);self.send(l.removeprefix('CONFIRM '));return
   self.pump()
  raise TimeoutError('confirmation '+operation)
 def group_absent(self):
  self.process.poll() # reap owned parent before probing its group
  try:os.killpg(self.process.pid,0);return False
  except ProcessLookupError:return True
  except OSError as e:self.probe_errors.append(e.errno);return False
 def quit(self):
  start=time.monotonic();self.send('quit')
  while self.process.poll() is None and time.monotonic()-start<5:self.pump(.025)
  code=self.process.wait(timeout=.2);self.pump(0);assert code==0,(code,self.lines[-5:]);assert self.group_absent(),'DESCENDANT_REMAINS'
  return {'pid':self.process.pid,'exit_code':code,'duration_ms':(time.monotonic()-start)*1000,'method':'quit/wait','signal_used':False,'group_absent':True,'exit_ready_seen':any('EXIT_READY' in s for s in self.lines)}
 def close(self):
  actions=[]
  if self.process.poll() is None or not self.group_absent():
   for sig in [signal.SIGTERM,signal.SIGKILL]:
    if self.group_absent():break
    os.killpg(self.process.pid,sig);actions.append(sig.name);deadline=time.monotonic()+2
    while time.monotonic()<deadline:
     self.process.poll()
     if self.group_absent():break
     time.sleep(.02)
   self.process.wait(timeout=.2)
  if actions:self.log.write(('\nABNORMAL_HARNESS_CLEANUP '+','.join(actions)+'\n').encode())
  self.log.close();os.close(self.master);self.cleaned=True
  return {'argv':self.command,'pid':self.process.pid,'raw_returncode':self.process.returncode,'cleanup_actions':actions,'group_absent':self.group_absent(),'normal':not actions and self.process.returncode==0,'group_probe_errors':self.probe_errors}
def journey(binary,run,dest):
 processes=[];report={'classification':'AUTHOR_ENGINEERING','human':'NOT_RUN','independent_review':'NOT_RUN'};tag=dest.name
 try:
  for name in ['spaces','fixtures','exports','backups']: (run/name).mkdir(exist_ok=True)
  space=run/'spaces'/tag;p=Process(binary,['create',space],dest/'journey.tty');processes.append(p);report['ready']=p.event('READY');receipts=[]
  for example,metric,value,unit in [('duration','EXAMPLE.DURATION','1500','ms'),('length','EXAMPLE.LENGTH','123.45','cm')]:
   fixture=run/'fixtures'/f'{tag}-{example}.csv'
   with fixture.open('x') as f:f.write('metric_id,value_state,value,unit,time_kind,observed_at,observed_date,utc_offset,nature,trust_tier,trust_basis,note\n'+f'{metric},EXACT,{value},{unit},UNKNOWN,,,,SYNTHETIC,UNASSESSED,,\n')
   p.send('import '+str(fixture));view=p.event('PREVIEW');assert view['nature']=='SYNTHETIC' and view['entire_original_retained'];p.send('save');p.confirm('SAVE');saved=p.event('SAVED');assert saved['human']=='NOT_RUN';r=saved['receipt'];receipts.append(r);p.send('source '+r['source_id']);source=p.event('SOURCE');assert source['original_utf8'].encode()==fixture.read_bytes()
  p.send('compute');assert p.event('COMPUTED')['status']=='PUBLISHED';p.send('result');result=p.event('RESULT')['run'];assert {r['value'] for r in result['results']}=={'1.5','1.2345'}
  report['maintenance']=[]
  for command,op in [('export-json','EXPORT_JSON'),('export-csv','EXPORT_CSV'),('backup','BACKUP')]:
   label=command+'-'+tag;p.send(command+' '+label+(' export-json-'+tag if command=='export-csv' else ''));p.confirm(op);event=p.event('EXPORTED',30);assert event['state']=='PUBLISHED';report[command]=str(run/('backups' if command=='backup' else 'exports')/label);report['maintenance'].append(event)
   p.send('receipt '+event['package_id']);status=p.event('RECEIPT');assert status['state']=='PUBLISHED',status
  report['normal_exit']=p.quit();q=Process(binary,['open-existing',space],dest/'reopen.tty');processes.append(q);q.event('READY');assert q.process.pid!=p.process.pid
  for r in receipts:q.send('receipt '+r['request_id']);assert q.event('RECEIPT')['receipt']==r
  q.send('page');assert len(q.event('PAGE')['rows'])==2;q.send('result');assert q.event('RESULT')['run']['results']==result['results'];report['reopen_exit']=q.quit()
  restored=run/'spaces'/('restored-'+tag);t=Process(binary,['restore',report['backup'],restored],dest/'restore.tty');processes.append(t);t.confirm('RESTORE');t.event('RESTORED');report['restore_exit']=t.quit()
  u=Process(binary,['open-existing',restored],dest/'restored-open.tty');processes.append(u);u.event('READY');u.send('page');assert len(u.event('PAGE')['rows'])==2;report['restored_exit']=u.quit()
  report['faults']=maintenance_faults(binary,run,dest,space)
  report.update({'status':'PASS','receipts':receipts,'result':result,'space':str(space),'restored':str(restored),'artifact_sha256':sha(binary)})
 except BaseException:
  report['status']='FAIL';(dest/'failure.txt').write_text(traceback.format_exc());raise
 finally:
  report['processes']=[p.close() for p in processes];(dest/'journey.json').write_text(json.dumps(report,indent=2));print(json.dumps({'status':report['status'],'journey':str(dest/'journey.json')}))
 return report
def maintenance_faults(binary,run,dest,space):
 import sqlite3
 result={};h=Process(binary,['open-existing',space],dest/'maintenance-faults.tty');db=None
 try:
  h.event('READY');db=sqlite3.connect(space/'space.sqlite3');db.execute("CREATE TRIGGER injected_final_update BEFORE UPDATE ON job WHEN NEW.kind='MAINTENANCE' AND NEW.state='PUBLISHED' BEGIN SELECT RAISE(ABORT,'INJECT_FINAL_STATE'); END");db.commit()
  name='unknown-'+dest.name;target=run/'exports'/name;h.send('export-json '+name);h.confirm('EXPORT_JSON');error=h.event('ERROR');assert error['code']=='DELIVERY_UNKNOWN',error;request=error['request_id'];assert (target/'manifest.json').is_file();assert db.execute('SELECT count(*) FROM receipt WHERE request_id=?',(request,)).fetchone()[0]==0
  h.send('receipt '+request);status=h.event('RECEIPT');assert status['state']=='DELIVERY_UNKNOWN',status;result['published_final_write_failed']={'error':error,'query':status,'target_exists':True,'ordinary_receipt_count':0}
  db.execute('DROP TRIGGER injected_final_update');db.execute("CREATE TRIGGER injected_query_audit BEFORE INSERT ON access_event BEGIN SELECT RAISE(ABORT,'INJECT_AUDIT'); END");db.commit();h.send('receipt '+request);error=h.event('ERROR');assert error['code']=='AUDIT_UNAVAILABLE',error;result['audit_failure']=error;db.execute('DROP TRIGGER injected_query_audit');db.commit();result['exit']=h.quit()
 finally:
  if db is not None:db.close()
  result['process']=h.close()
 h=Process(binary,['open-existing',space],dest/'eof.tty')
 try:
  h.event('READY');h.send('receipt '+request);assert h.event('RECEIPT')['state']=='DELIVERY_UNKNOWN';os.write(h.master,b'\x04');deadline=time.monotonic()+5
  while h.process.poll() is None and time.monotonic()<deadline:h.pump(.02)
  assert h.process.wait(timeout=.2)==0 and h.group_absent();result['eof']={'pid':h.process.pid,'returncode':0,'group_absent':True,'method':'PTY_EOF/wait','signal_used':False}
 finally:result['eof_process']=h.close()
 return result
def main():
 parser=argparse.ArgumentParser();parser.add_argument('--artifacts',type=pathlib.Path,required=True);parser.add_argument('--run-root',type=pathlib.Path,required=True);args=parser.parse_args();assert args.run_root in [RUN/'A',RUN/'B1'] and args.run_root.resolve()==args.run_root
 binary=verify_artifact(args.artifacts);parent=args.run_root/'journeys';parent.mkdir(exist_ok=True);dest=pathlib.Path(tempfile.mkdtemp(prefix='journey-',dir=parent));journey(binary,args.run_root,dest)
if __name__=='__main__':main()
