"""Actual new PTY processes. Only synthetic data; automatic confirmations are ENGINEERING."""
from pathlib import Path
import os,sys,json,time,subprocess,select,re,resource,hashlib
ROOT=Path(__file__).resolve().parents[1];RUN=Path('/PTDS_LOCAL_HOME/Downloads/PTDS-Rust-R02-Oura-Synthetic-Run-01')
OUT=Path(sys.argv[1]);OUT.mkdir(exist_ok=False)
BIN=ROOT/'target/r02-oura/debug/ptds';SPACE=RUN/'spaces'/OUT.name
FIXTURE=RUN/'fixtures'/(OUT.name+'.json');FIXTURE.write_bytes((ROOT/'tests/fixtures/r02/oura-provider.json').read_bytes())
ENV={'PATH':'/usr/bin:/bin:/usr/sbin:/sbin','HOME':'/PTDS_HOME_ROOT/osszhaoke','TMPDIR':str(RUN/'tmp')}
class Host:
 def __init__(self,mode,path,label):
  master,slave=os.openpty();self.master=master;self.process=subprocess.Popen([str(BIN),mode,*map(str,path)],stdin=slave,stdout=slave,stderr=slave,cwd=ROOT,env=ENV,close_fds=True);os.close(slave);self.log=(OUT/(label+'.log')).open('xb');self.text='';self.cursor=0
 def until(self,pattern,timeout=20):
  end=time.monotonic()+timeout
  while time.monotonic()<end:
   match=re.search(pattern,self.text[self.cursor:])
   if match:self.cursor+=match.end();return match
   ready,_,_=select.select([self.master],[],[],.05)
   if ready:
    try:raw=os.read(self.master,65536)
    except OSError:raw=b''
    if raw:self.log.write(raw);self.log.flush();self.text+=raw.decode('utf-8',errors='strict')
   if self.process.poll() is not None:raise AssertionError('PROCESS_EXIT_BEFORE:'+pattern)
  raise AssertionError('DEADLINE:'+pattern)
 def send(self,line):os.write(self.master,(line+'\n').encode())
 def command(self,line,pattern):self.send(line);return self.until(pattern)
 def confirm(self,line,pattern):self.send(line);m=self.until(r'CONFIRM ([^\r\n]+)\r?\n');self.send(m.group(1));return self.until(pattern)
 def json_last(self):
  vals=[]
  for line in self.text[:self.cursor].splitlines():
   try:v=json.loads(line)
   except ValueError:continue
   if isinstance(v,dict):vals.append(v)
  return vals[-1]
 def quit(self):
  self.send('quit');self.until('EXIT_READY CLOSED_UNLOCKED');rc=self.process.wait(timeout=5);assert rc==0;self.log.flush();self.log.close();os.close(self.master);return {'pid':self.process.pid,'returncode':rc,'normal_exit':True,'forced_cleanup':False}
 def emergency(self):
  if self.process.poll() is None:self.process.terminate();self.process.wait(timeout=5)
  if not self.log.closed:self.log.close()
processes=[];exits=[]
try:
 h=Host('create',[SPACE],'create');processes.append(h);h.until(r'"event":"READY"[^\r\n]*\r?\n');ready=h.json_last();assert ready['schema']=='4' and ready['human']=='NOT_RUN'
 h.confirm('oura-start 2026-11-05 2026-11-11 2026-11-11',r'"state":"COMMITTED"[^\r\n]*\r?\n')
 h.command('oura-sync '+str(FIXTURE),r'"state":"COMMITTED"[^\r\n]*\r?\n');first=h.json_last();assert first['kind']=='PROVIDER_SYNC' and first['receipt']['record_count']=='4'
 h.command('oura-query',r'"state":"COMMITTED"[^\r\n]*\r?\n');assert h.json_last()==first
 h.command('page',r'"event":"PAGE"[^\r\n]*\r?\n');assert len(h.json_last()['rows'])==4
 h.command('source '+first['receipt']['sources'][0],r'"event":"SOURCE"[^\r\n]*\r?\n')
 h.confirm('export-json '+OUT.name,r'"event":"EXPORTED"[^\r\n]*\r?\n');export=h.json_last()
 h.confirm('backup '+OUT.name,r'"event":"EXPORTED"[^\r\n]*\r?\n');backup=h.json_last()
 h.confirm('oura-pause',r'"state":"COMMITTED"[^\r\n]*\r?\n')
 h.command('oura-sync '+str(FIXTURE),r'"event":"ERROR"[^\r\n]*\r?\n');assert h.json_last()['code']=='PROVIDER_PERMISSION_INACTIVE'
 h.confirm('oura-revoke',r'"state":"COMMITTED"[^\r\n]*\r?\n');exits.append(h.quit())
 h=Host('open-existing',[SPACE],'reopen');processes.append(h);h.until(r'"event":"READY"[^\r\n]*\r?\n');assert h.process.pid!=exits[0]['pid']
 h.command('oura-query',r'"state":"COMMITTED"[^\r\n]*\r?\n');assert h.json_last()==first
 h.command('page',r'"event":"PAGE"[^\r\n]*\r?\n');assert len(h.json_last()['rows'])==4
 h.command('oura-sync '+str(FIXTURE),r'"event":"ERROR"[^\r\n]*\r?\n');assert h.json_last()['code']=='PROVIDER_PERMISSION_INACTIVE';exits.append(h.quit())
 h=Host('restore',[RUN/'backups'/OUT.name,RUN/'spaces'/('r-'+OUT.name)],'restore');processes.append(h);m=h.until(r'CONFIRM ([^\r\n]+)\r?\n');h.send(m.group(1));h.until(r'"event":"RESTORED"[^\r\n]*\r?\n');h.until('READY_TO_QUIT');h.send('quit');h.until('QUIT_ACK');rc=h.process.wait(timeout=5);assert rc==0;h.log.close();os.close(h.master);exits.append({'pid':h.process.pid,'returncode':rc,'normal_exit':True,'forced_cleanup':False})
 h=Host('open-existing',[RUN/'spaces'/('r-'+OUT.name)],'restored-open');processes.append(h);h.until(r'"event":"READY"[^\r\n]*\r?\n');h.command('page',r'"event":"PAGE"[^\r\n]*\r?\n');assert len(h.json_last()['rows'])==4;h.command('oura-query',r'"state":"COMMITTED"[^\r\n]*\r?\n');assert h.json_last()==first;h.command('oura-sync '+str(FIXTURE),r'"event":"ERROR"[^\r\n]*\r?\n');assert h.json_last()['code']=='PROVIDER_PERMISSION_INACTIVE';exits.append(h.quit())
 result={'status':'ENGINEERING_PASS','human':'NOT_RUN','real_oura':'NOT_CONNECTED','binary_sha256':hashlib.sha256(BIN.read_bytes()).hexdigest(),'space':str(SPACE),'receipt':first,'export':export,'backup':backup,'processes':exits,'peak_child_rss_bytes_conservative':resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss,'memory_scope':'peak of subprocesses, not total machine or simultaneous sum'}
 (OUT/'result.json').write_text(json.dumps(result,ensure_ascii=False,indent=2)+'\n');print(json.dumps({'status':'PASS','processes':len(exits),'evidence':str(OUT/'result.json')}))
finally:
 for p in processes:
  if p.process.poll() is None:p.emergency()
