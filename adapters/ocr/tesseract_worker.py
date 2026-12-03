"""Bounded candidate-only worker and common fixed-template transport. No Store access."""
import base64,contextlib,csv,hashlib,io,json,os,pathlib,resource,struct,subprocess,sys,time
MAX_FRAME=15*1024*1024

def read_frame(stream):
    header=stream.read(4)
    if not header:return None
    if len(header)!=4:raise ValueError('TRUNCATED_FRAME')
    n=struct.unpack('>I',header)[0]
    if not 0<n<=MAX_FRAME:raise ValueError('FRAME_LIMIT')
    payload=stream.read(n)
    if len(payload)!=n:raise ValueError('TRUNCATED_FRAME')
    return json.loads(payload)

def write_frame(stream,obj):
    b=json.dumps(obj,ensure_ascii=False,separators=(',',':'),allow_nan=False).encode()
    if len(b)>MAX_FRAME:raise ValueError('FRAME_LIMIT')
    stream.write(struct.pack('>I',len(b))+b);stream.flush()

@contextlib.contextmanager
def diagnostics_only():
    sys.stdout.flush();saved=os.dup(1);os.dup2(2,1)
    try:yield
    finally:sys.stdout.flush();os.dup2(saved,1);os.close(saved)

def decode(request,config):
    from PIL import Image
    if set(request)!={'request_id','png_base64','sha256','rotation','page_count'}:raise ValueError('REQUEST_SCHEMA')
    if not isinstance(request['request_id'],str) or len(request['request_id'])>128:raise ValueError('REQUEST_ID')
    if request['page_count']!='1':raise ValueError('MULTIPAGE_NOT_SUPPORTED')
    raw=base64.b64decode(request['png_base64'],validate=True)
    if not 0<len(raw)<=10*1024*1024 or not raw.startswith(b'\x89PNG\r\n\x1a\n'):raise ValueError('IMAGE_LIMIT_FORMAT')
    if len(raw)<33 or raw[12:16]!=b'IHDR':raise ValueError('IMAGE_LIMIT_FORMAT')
    w,h=struct.unpack('>II',raw[16:24])
    if not w or not h or w*h>4_000_000:raise ValueError('IMAGE_PIXEL_LIMIT')
    digest=hashlib.sha256(raw).hexdigest()
    if digest!=request['sha256'] or [digest,request['rotation']] not in config['allowed_images']:raise ValueError('SYNTHETIC_INPUT_NOT_ADMITTED')
    Image.MAX_IMAGE_PIXELS=4_000_000
    with Image.open(io.BytesIO(raw)) as check:check.verify()
    with Image.open(io.BytesIO(raw)) as source:
        if source.format!='PNG' or source.width*source.height>4_000_000 or getattr(source,'n_frames',1)!=1:raise ValueError('IMAGE_LIMIT_FORMAT')
        dims=list(source.size);source.load();im=source.convert('RGB')
    angle=int(request['rotation'])
    if angle not in (0,90,180,270):raise ValueError('ROTATION_NOT_SUPPORTED')
    im=im.rotate(angle,expand=True)
    if im.size!=(1200,1600):raise ValueError('TEMPLATE_DIMENSIONS')
    return im,dims,str((360-angle)%360)

def tess_predict(image,config):
    payload=io.BytesIO();image.save(payload,format='PPM')
    p=subprocess.run([config['tesseract'],'stdin','stdout','--tessdata-dir',config['tessdata'],'-l','chi_sim+eng','--oem','1','--psm','7','-c','tessedit_create_tsv=1'],input=payload.getvalue(),stdout=subprocess.PIPE,stderr=subprocess.PIPE,timeout=15,check=True)
    raw=p.stdout.decode('utf-8');rows=list(csv.DictReader(io.StringIO(raw),delimiter='\t'))
    words=[x for x in rows if x.get('level')=='5' and x.get('text')]
    # Spaces between separate word boxes remain explicit; never concatenate split numbers.
    return {'text':' '.join(x['text'] for x in words),'confidence':None if not words else str(min(float(x['conf']) for x in words)),'raw':{'format':'TESSERACT_TSV','tsv':raw},'word_count':str(len(words))}

def serve(engine,initialize,predict):
    if os.getpgrp()!=os.getpid():os.setpgid(0,0)
    config=json.loads(pathlib.Path(sys.argv[1]).read_text());started=time.monotonic()
    with diagnostics_only():state=initialize(config)
    write_frame(sys.stdout.buffer,{'event':'READY','engine':engine,'pid':str(os.getpid()),'startup_seconds':str(time.monotonic()-started),'identity':config['identity']})
    while True:
        req=read_frame(sys.stdin.buffer)
        if req is None:break
        started=time.monotonic();cpu=time.process_time();child_cpu=resource.getrusage(resource.RUSAGE_CHILDREN);response={'request_id':req.get('request_id',''),'engine':engine,'identity':config['identity']}
        try:
            im,dims,rotation=decode(req,config);cells=[]
            for rect in config['crops']:
                with diagnostics_only():cell=predict(im.crop(rect),state)
                cells.append({**cell,'engine_rect':[str(x) for x in rect]})
            response.update(status='CANDIDATE_ONLY',sha256=req['sha256'],dimensions=[str(x) for x in dims],rotation=rotation,cells=cells,diagnostics=['ALL_FIELDS_REQUIRE_REVIEW']+(['UNSUPPORTED_TIME'] if cells[6]['text'] else []))
        except (ValueError,KeyError,TypeError,subprocess.SubprocessError,OSError) as ex:
            # No input text or values in diagnostics. Raw candidates only travel in framed data.
            response.update(status='REJECTED',error=str(ex) if isinstance(ex,ValueError) else type(ex).__name__)
        child_after=resource.getrusage(resource.RUSAGE_CHILDREN)
        response['metrics']={'seconds':str(time.monotonic()-started),'cpu_seconds':str(time.process_time()-cpu+child_after.ru_utime+child_after.ru_stime-child_cpu.ru_utime-child_cpu.ru_stime),'peak_rss_self_bytes':str(resource.getrusage(resource.RUSAGE_SELF).ru_maxrss),'peak_child_rss_bytes':str(child_after.ru_maxrss),'peak_rss_upper_bound_bytes':str(resource.getrusage(resource.RUSAGE_SELF).ru_maxrss+child_after.ru_maxrss)}
        write_frame(sys.stdout.buffer,response)

if __name__=='__main__':serve('TESSERACT',lambda c:c,tess_predict)
