"""Serial fixed-corpus OCR harness. Truth stays here; workers receive bytes, never labels."""
import base64,errno,hashlib,json,os,pathlib,select,signal,struct,subprocess,sys,time
R=pathlib.Path(__file__).resolve().parents[1]

def sha(p):return hashlib.sha256(pathlib.Path(p).read_bytes()).hexdigest()
def verify_inventory(path):
    entries=json.loads(pathlib.Path(path).read_text())
    for x in entries:
        if sha(x['path'])!=x['sha256']:raise ValueError('DEPENDENCY_IDENTITY_CHANGED '+x['path'])
    return hashlib.sha256(json.dumps(entries,sort_keys=True).encode()).hexdigest()

def recv(fd,timeout=45):
    end=time.monotonic()+timeout
    def exact(n):
        b=b''
        while len(b)<n:
            left=end-time.monotonic()
            if left<=0 or not select.select([fd],[],[],max(0,left))[0]:raise TimeoutError('WORKER_TIMEOUT')
            part=os.read(fd,n-len(b))
            if not part:raise EOFError('WORKER_EOF')
            b+=part
        return b
    n=struct.unpack('>I',exact(4))[0]
    if not 0<n<=15*1024*1024:raise ValueError('FRAME_LIMIT')
    return json.loads(exact(n))

def absent(pid):
    try:os.killpg(pid,0);return False
    except ProcessLookupError:return True

def end_worker(p,normal):
    actions=[]
    if normal and p.stdin and not p.stdin.closed:p.stdin.close()
    try:p.wait(timeout=10 if normal else .1)
    except subprocess.TimeoutExpired:pass
    p.poll()
    if not absent(p.pid):
        os.killpg(p.pid,signal.SIGTERM);actions.append('TERM')
        until=time.monotonic()+2
        while time.monotonic()<until:
            p.poll()
            if absent(p.pid):break
            time.sleep(.02)
        if not absent(p.pid):os.killpg(p.pid,signal.SIGKILL);actions.append('KILL')
    try:p.wait(timeout=3)
    except subprocess.TimeoutExpired:pass
    until=time.monotonic()+3
    while time.monotonic()<until and not absent(p.pid):time.sleep(.02)
    return {'pid':p.pid,'returncode':p.returncode,'actions':actions,'group_absent':absent(p.pid),'normal':normal and p.returncode==0 and not actions}

def exchange(p,req):
    b=json.dumps(req,separators=(',',':')).encode();start=time.monotonic()
    p.stdin.write(struct.pack('>I',len(b))+b);p.stdin.flush();r=recv(p.stdout.fileno())
    if r.get('request_id')!=req['request_id']:raise ValueError('REQUEST_BINDING')
    return r,time.monotonic()-start

def request(image,key):
    b=pathlib.Path(image['path']).read_bytes()
    assert hashlib.sha256(b).hexdigest()==image['sha256']
    return {'request_id':key,'png_base64':base64.b64encode(b).decode(),'sha256':image['sha256'],'rotation':image['rotation'],'page_count':image['page_count']}

def main():
    config=json.loads(pathlib.Path(sys.argv[1]).read_text());out=pathlib.Path(config['output']);out.mkdir(exist_ok=False,parents=True)
    bound=verify_inventory(config['installed_inventory']);render=json.loads(pathlib.Path(config['render_identity']).read_text());images=[x for x in render['images'] if x['set']==('development' if config['mode']=='dev' else 'corpus')]
    rows=[];resources=[];errors=[]
    for engine in ['tesseract','paddle']:
        runs=[('development',1)] if config['mode']=='dev' else [('cold',i) for i in range(1,4)]+[('warm',1)]
        for kind,run in runs:
            start=time.monotonic();p=None;okay=False
            try:
                cmd=config['workers'][engine]
                with (out/f'{engine}-{kind}-{run}.stderr').open('xb') as err:
                    p=subprocess.Popen(cmd,stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=err,cwd=config['cwd'],env=config['environment'],start_new_session=True)
                    ready=recv(p.stdout.fileno());assert ready['event']=='READY'
                    startup=time.monotonic()-start
                    chosen=images[:1] if kind=='cold' else images*(3 if kind=='warm' else 1)
                    for i,img in enumerate(chosen):
                        key=f'{engine}-{kind}-{run}-{i}';result,elapsed=exchange(p,request(img,key))
                        row={'engine':engine,'kind':kind,'run':run,'pass':i//len(images)+1,'id':img['id'],'startup_seconds':startup,'e2e_seconds':elapsed,'cold_total_seconds':startup+elapsed if kind=='cold' else None,'result':result};rows.append(row)
                        with (out/(key+'.json')).open('x') as f:json.dump(row,f,ensure_ascii=False,indent=2)
                    okay=True
            except Exception as ex:errors.append({'engine':engine,'kind':kind,'run':run,'error':repr(ex)})
            finally:
                if p:
                    final=end_worker(p,okay);resources.append(final)
                    if not final['normal'] or not final['group_absent']:errors.append({'lifecycle':final})
    after=verify_inventory(config['installed_inventory']);assert bound==after
    result={'mode':config['mode'],'rows':rows,'resources':resources,'errors':errors,'installed_before_after':bound,'status':'PASS' if not errors else 'FAIL','evidence':'ENGINEERING','human':'NOT_RUN'}
    with (out/'results.json').open('x') as f:json.dump(result,f,ensure_ascii=False,indent=2)
    print(json.dumps({'status':result['status'],'observations':len(rows),'errors':errors,'output':str(out)}))
    return bool(errors)
if __name__=='__main__':sys.exit(main())
