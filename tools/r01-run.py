#!/usr/bin/env python3
"""Owned PTY processes, SYNTHETIC ONLY. Automation always ENGINEERING, never HUMAN."""
import datetime,hashlib,json,os,pathlib,pty,select,subprocess,sys,termios,time,traceback,importlib.util,re,math,signal,shutil
ROOT=pathlib.Path(__file__).resolve().parents[1]
RUN=pathlib.Path('/PTDS_LOCAL_HOME/Downloads/PTDS-Rust-R01-Synthetic-Run-01')
D=ROOT/'delivery/r01-implementation-20261111-r01'
class Process:
 def __init__(self,args,log,binary='debug',measure=False):
  master,slave=pty.openpty();attrs=termios.tcgetattr(slave);attrs[3]&=~termios.ECHO;termios.tcsetattr(slave,termios.TCSANOW,attrs)
  self.master=master;self.pending=b'';self.lines=[];self.events=[];self.log=log.open('wb');self.start=time.monotonic()
  self.measure=measure;command=(['/usr/bin/time','-l'] if measure else [])+[str(ROOT/f'target/{binary}/ptds'),*map(str,args)]
  self.process=subprocess.Popen(command,stdin=slave,stdout=slave,stderr=slave,env={'PATH':'/usr/bin:/bin:/usr/sbin:/sbin','LANG':'en_US.UTF-8'},start_new_session=True);os.close(slave)
 def send(self,line):os.write(self.master,(line+'\n').encode())
 def pump(self,timeout=.1):
  if not select.select([self.master],[],[],timeout)[0]:return
  try:chunk=os.read(self.master,65536)
  except OSError:return
  self.log.write(chunk);self.log.flush();self.pending+=chunk
  while b'\n' in self.pending:
   raw,self.pending=self.pending.split(b'\n',1);line=raw.rstrip(b'\r').decode();self.lines.append(line)
   if line.startswith('{'):
    try:self.events.append(json.loads(line))
    except ValueError:pass
 def event(self,name,timeout=12):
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
    if l.startswith('CONFIRM '+operation+' '):self.lines.pop(i);start=time.monotonic();self.send(l.removeprefix('CONFIRM '));return start
   self.pump()
  raise TimeoutError('confirmation '+operation)
 def quit(self,eof=False):
  start=time.monotonic()
  if eof:os.write(self.master,b'\x04')
  else:self.send('quit')
  until=start+5
  while self.process.poll() is None and time.monotonic()<until:self.pump(.025)
  code=self.process.wait(timeout=.1);self.pump(0);assert code==0,(code,self.lines[-5:]);return {'pid':self.process.pid,'exit_code':code,'duration_ms':(time.monotonic()-start)*1000,'method':'EOF' if eof else 'quit','signal_used':False}
 def close(self):
  if self.process.poll() is None:
   os.killpg(self.process.pid,signal.SIGKILL);self.process.wait();self.log.write(b'\nHARNESS_CLEANUP_SIGKILL_NOT_NORMAL_EXIT\n')
  self.log.close();os.close(self.master)
def sha(path):return hashlib.sha256(path.read_bytes()).hexdigest()
def journey(dest,tag):
 reports={};processes=[]
 try:
  space=RUN/'spaces'/('journey-'+tag);p=Process(['create',space],dest/'journey.tty');processes.append(p);reports['ready']=p.event('READY');receipts=[]
  competitor=Process(['open-existing',space],dest/'competitor.tty');processes.append(competitor)
  until=time.monotonic()+3
  while competitor.process.poll() is None and time.monotonic()<until:competitor.pump()
  assert competitor.process.wait(timeout=.1)==2;assert 'SPACE_BUSY' in competitor.lines;reports['second_host']={'pid':competitor.process.pid,'exit':2,'code':'SPACE_BUSY'}
  pipe=subprocess.run([str(ROOT/'target/debug/ptds'),'open-existing',str(space)],capture_output=True);assert pipe.returncode==2 and b'TTY_REQUIRED' in pipe.stderr;reports['pipe_rejected']=True
  for example in ['duration','length']:
   fixture=ROOT/f'tests/fixtures/r01/valid-{example}.csv';p.send('import '+str(fixture));view=p.event('PREVIEW');assert view['nature']=='SYNTHETIC' and view['entire_original_retained'];p.send('save');p.confirm('SAVE');saved=p.event('SAVED');assert saved['human']=='NOT_RUN';r=saved['receipt'];receipts.append(r);p.send('source '+r['source_id']);source=p.event('SOURCE');assert source['original_utf8'].encode()==fixture.read_bytes()
  p.send('compute');assert p.event('COMPUTED')['status']=='PUBLISHED';p.send('result');run=p.event('RESULT')['run'];assert {r['value'] for r in run['results']}=={'1.5','1.2345'}
  for command,op in [('export-json','EXPORT_JSON'),('export-csv','EXPORT_CSV'),('backup','BACKUP')]:
   label=command+'-'+tag;p.send(command+' '+label+(' export-json-'+tag if command=='export-csv' else ''));p.confirm(op);assert p.event('EXPORTED',30)['state']=='PUBLISHED';reports[command]=str(RUN/('backups' if command=='backup' else 'exports')/label)
  reports['normal_quit']=p.quit();q=Process(['open-existing',space],dest/'reopen.tty');processes.append(q);q.event('READY');assert q.process.pid!=p.process.pid
  for r in receipts:q.send('receipt '+r['request_id']);assert q.event('RECEIPT')['receipt']==r
  q.send('page');assert len(q.event('PAGE')['rows'])==2;reports['normal_eof']=q.quit(eof=True)
  restored=RUN/'spaces'/('restored-'+tag);r=Process(['restore',reports['backup'],restored],dest/'restore.tty');processes.append(r);r.confirm('RESTORE');r.event('RESTORED');reports['restore_exit']=r.quit()
  t=Process(['open-existing',restored],dest/'restored-open.tty');processes.append(t);t.event('READY');t.send('page');assert len(t.event('PAGE')['rows'])==2;reports['restored_exit']=t.quit()
  reports['receipts']=receipts;reports['run']=run;reports['space']=str(space);reports['status']='PASS'
  (dest/'journey.json').write_text(json.dumps(reports,indent=2));return reports
 finally:
  for p in processes:p.close()
def faults(dest,tag):
 report={};processes=[]
 try:
  histories=sorted((RUN/'spaces').glob('history-100k-*'));assert histories;space=histories[0];p=Process(['open-existing',space],dest/'interrupt.tty');processes.append(p);p.event('READY')
  target=RUN/'exports'/('interrupted-'+tag);p.send('export-json '+target.name);p.confirm('EXPORT_JSON');until=time.monotonic()+5;partial=None
  while time.monotonic()<until:
   p.pump(.001)
   partials=[x for x in (RUN/'exports').glob('.partial-*') if (x/'data.json').exists() and (x/'data.json').stat().st_mtime>time.time()-5]
   if partials:partial=sorted(partials,key=lambda x:x.stat().st_mtime)[-1];break
  assert partial is not None,'NO_ACTIVE_STAGING';start=time.monotonic();p.send('cancel');ack=None;terminal=None
  until=start+2
  while time.monotonic()<until:
   p.pump(.001)
   if 'CANCEL_ACK' in p.lines and ack is None:ack=(time.monotonic()-start)*1000
   errors=[e for e in p.events if e.get('event')=='ERROR']
   if errors:assert errors[-1]['code']=='CANCELLED',errors;terminal=(time.monotonic()-start)*1000;p.events=[e for e in p.events if e.get('event')!='ERROR'];break
  assert ack is not None and terminal is not None and not target.exists();assert partial.exists();report['cancel']={'ack_ms':ack,'terminal_ms':terminal,'target_absent':True,'partial_retained':str(partial),'ack_target_met':ack<=200,'terminal_target_met':terminal<=1000};report['exit']=p.quit()
  q=Process(['open-existing',space],dest/'recovery.tty');processes.append(q);q.event('READY');assert not target.exists();q.send('status');q.event('STATUS');retry=RUN/'exports'/('retry-'+tag);q.send('export-json '+retry.name);q.confirm('EXPORT_JSON');q.event('EXPORTED',60);report['retry']={'fresh_confirmation':True,'package':str(retry),'old_target_absent':not target.exists()};report['recovery_exit']=q.quit()
  report['status']='PASS';(dest/'faults.json').write_text(json.dumps(report,indent=2));return report
 finally:
  for p in processes:p.close()
def performance(dest,tag):
 spec=importlib.util.spec_from_file_location('fixture_generator',ROOT/'tools/r01-generate-fixtures.py');generator=importlib.util.module_from_spec(spec);spec.loader.exec_module(generator)
 assert shutil.disk_usage(RUN).free>=2*1024**3
 fixtures={n:generator.generate(n,RUN/'fixtures'/f'scale-{n}.csv') for n in [1000,10000]}
 result={'fixtures':fixtures,'binary_release':sha(ROOT/'target/release/ptds'),'method':'same machine release; 2 warmups + 10 measured samples; nearest-rank P95; /usr/bin/time -l max RSS bytes on macOS; no excluded samples; background load uncontrolled; all processes owned','samples':[]}
 def rss(p):
  values=[int(l.split()[0]) for l in p.lines if 'maximum resident set size' in l];assert values,p.lines[-30:];return values[-1]
 for n in [1000,10000]:
  for sample in range(12):
   path=RUN/'spaces'/f'perf-{n}-{sample}-{tag}';p=Process(['create',path],dest/f'perf-{n}-{sample}.tty','release',True)
   try:
    ready=p.event('READY');start=time.monotonic();p.send('import '+fixtures[n]['path']);view=p.event('PREVIEW');preview_ms=(time.monotonic()-start)*1000;assert int(view['total'])==n;p.send('save');start=p.confirm('SAVE');p.event('SAVED');save_ms=(time.monotonic()-start)*1000
    start=time.monotonic();p.send('compute');computed=p.event('COMPUTED');compute_ms=(time.monotonic()-start)*1000;assert computed['status']=='PUBLISHED' and int(computed['groups'])==n
    exit=p.quit();entry={'n':n,'sample':sample,'warmup':sample<2,'host_pid':ready['pid'],'preview_ms':preview_ms,'save_ms':save_ms,'compute_ms':compute_ms,'peak_rss_bytes':rss(p),'exit':exit};result['samples'].append(entry)
    (dest/'performance-progress.json').write_text(json.dumps(result,indent=2))
   finally:p.close()
 history=RUN/'spaces'/('history-100k-'+tag);p=Process(['create',history],dest/'history-100k.tty','release',True)
 try:
  ready=p.event('READY')
  for batch in range(10):p.send('import '+fixtures[10000]['path']);p.event('PREVIEW');p.send('save');p.confirm('SAVE');p.event('SAVED')
  page_ms=[]
  for sample in range(12):
   start=time.monotonic();p.send('page 99800');rows=p.event('PAGE')['rows'];elapsed=(time.monotonic()-start)*1000;assert len(rows)==200;page_ms.append({'sample':sample,'warmup':sample<2,'duration_ms':elapsed})
  label='history-100k-'+tag;p.send('export-json '+label);start=p.confirm('EXPORT_JSON');event=p.event('EXPORTED',120);export_ms=(time.monotonic()-start)*1000;assert event['state']=='PUBLISHED';exit=p.quit();result['history']={'space':str(history),'host_pid':ready['pid'],'pages':page_ms,'export_ms':export_ms,'package':str(RUN/'exports'/label),'peak_rss_bytes':rss(p),'exit':exit}
 finally:p.close()
 summary={}
 for n in [1000,10000]:
  measured=[x for x in result['samples'] if x['n']==n and not x['warmup']];summary[str(n)]={k:max(x[k] for x in measured) for k in ['preview_ms','save_ms','compute_ms','peak_rss_bytes']}
 summary['ratios_10N_N']={k:summary['10000'][k]/summary['1000'][k] for k in summary['1000']};summary['page_100k_p95_ms']=max(x['duration_ms'] for x in result['history']['pages'] if not x['warmup'])
 result['summary']=summary;result['targets']={'preview_ms':3000,'save_ms':2000,'compute_ms':2000,'page_100k_ms':200,'journey_rss_bytes':256*1024**2,'export_rss_bytes':384*1024**2,'exit_ms':5000}
 result['met']={'preview':summary['10000']['preview_ms']<=3000,'save':summary['10000']['save_ms']<=2000,'compute':summary['10000']['compute_ms']<=2000,'page':summary['page_100k_p95_ms']<=200,'journey_rss':summary['10000']['peak_rss_bytes']<=256*1024**2,'export_rss':result['history']['peak_rss_bytes']<=384*1024**2,'exit':all(x['exit']['duration_ms']<=5000 for x in result['samples'])}
 size=sum(p.stat().st_size for p in RUN.rglob('*') if p.is_file());result['run_root_bytes']=size;assert size<=1024**3,'RUN_BUDGET';(dest/'performance.json').write_text(json.dumps(result,indent=2));return result
def main():
 mode=sys.argv[1];tag=datetime.datetime.now(datetime.timezone.utc).strftime('%Y%m%dT%H%M%S%fZ');dest=D/'runs'/tag;dest.mkdir(parents=True)
 metadata={'mode':mode,'classification':'ENGINEERING','human':'NOT_RUN','independent_audit':'NOT_RUN','binary_debug':sha(ROOT/'target/debug/ptds')}
 try:
  if mode=='journey':metadata['result']=journey(dest,tag)
  elif mode=='performance':metadata['result']=performance(dest,tag)
  elif mode=='faults':metadata['result']=faults(dest,tag)
  else:raise ValueError('mode')
  metadata['status']='PASS'
 except BaseException:
  metadata['status']='FAIL';(dest/'failure.txt').write_text(traceback.format_exc());raise
 finally:(dest/'result.json').write_text(json.dumps(metadata,indent=2));print(json.dumps({'evidence':str(dest.relative_to(ROOT)),'status':metadata['status']}))
if __name__=='__main__':main()
