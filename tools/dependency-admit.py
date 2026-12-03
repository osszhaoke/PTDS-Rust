#!/usr/bin/env python3
"""Bounded public package inspection. No build scripts are executed here."""
from pathlib import Path
from urllib.request import Request,urlopen
import concurrent.futures,datetime,hashlib,io,json,re,sys,tarfile,subprocess,tomllib
ROOT=Path(__file__).resolve().parents[1]
PINS={'serde':'1.0.228','serde_json':'1.0.145','csv':'1.4.0','sha2':'0.10.9','time':'0.3.47','getrandom':'0.3.4','rusqlite':'0.41.1','libsqlite3-sys':'0.39.1'}
OUT=ROOT/'delivery/r01-implementation-20261111-r01/dependencies'
CACHE=ROOT/'.tooling/tmp/r01/direct-packages'
def get(url,limit):
 if not url.startswith(('https://crates.io/','https://static.crates.io/')):raise ValueError('SOURCE_NOT_ALLOWED')
 with urlopen(Request(url,headers={'User-Agent':'PTDS-R01-public-dependency-admission/1'}),timeout=40) as r:
  if not r.url.startswith(('https://crates.io/','https://static.crates.io/')):raise ValueError('REDIRECT_NOT_ALLOWED')
  data=r.read(limit+1)
 if len(data)>limit:raise ValueError('DOWNLOAD_LIMIT')
 return data

def inspect(item):
 name,version=item;result={'name':name,'version':version,'status':'FAILED'}
 try:
  meta=json.loads(get(f'https://crates.io/api/v1/crates/{name}/{version}',1_000_000));v=meta['version']
  folder=OUT/(name+'-'+version);folder.mkdir(exist_ok=True)
  (folder/'registry-metadata.json').write_text(json.dumps(meta,indent=2)+'\n')
  if v['yanked']:raise ValueError('YANKED')
  body=get(f'https://static.crates.io/crates/{name}/{name}-{version}.crate',32*1024*1024)
  digest=hashlib.sha256(body).hexdigest()
  if digest!=v['checksum']:raise ValueError('CHECKSUM_MISMATCH')
  (CACHE/(name+'-'+version+'.crate')).write_bytes(body)
  files=[];licenses=[];notices=[];scripts=[];sqlite=None
  with tarfile.open(fileobj=io.BytesIO(body),mode='r:gz') as archive:
   for member in archive.getmembers():
    if not member.isfile():continue
    parts=Path(member.name).parts
    if '..' in parts or member.name.startswith('/') or len(parts)<2:raise ValueError('UNSAFE_ARCHIVE_PATH')
    relative='/'.join(parts[1:]);base=Path(relative).name
    if member.size>16*1024*1024:raise ValueError('MEMBER_LIMIT')
    chosen=base in ['Cargo.toml','Cargo.toml.orig','build.rs'] or base.upper().startswith(('LICENSE','COPYING','NOTICE')) or relative=='sqlite3/sqlite3.h'
    if chosen:
     stream=archive.extractfile(member);data=stream.read() if stream else b''
     dest=folder/'inspected'/relative;dest.parent.mkdir(parents=True,exist_ok=True);dest.write_bytes(data)
     files.append({'path':relative,'sha256':hashlib.sha256(data).hexdigest(),'bytes':len(data)})
     if base.upper().startswith(('LICENSE','COPYING')):licenses.append(relative)
     if base.upper().startswith('NOTICE'):notices.append(relative)
     if base=='build.rs':scripts.append(relative)
     if relative=='sqlite3/sqlite3.h':
      match=re.search(rb'#define SQLITE_VERSION\s+"([0-9.]+)"',data);sqlite=match.group(1).decode() if match else None
  result.update(status='PACKAGE_INSPECTED_NOT_ADMITTED',checksum=digest,license=v.get('license'),yanked=False,license_files=licenses,notice_files=notices,build_scripts=scripts,files=files,sqlite_version=sqlite)
  if name=='libsqlite3-sys':result['sqlite_gate']=bool(sqlite and tuple(map(int,sqlite.split('.'))) >= (3,54,1))
 except Exception as e:result['error']=str(e)
 return result

def resolve():
 stamp=datetime.datetime.now(datetime.timezone.utc).strftime('%Y%m%dT%H%M%S%fZ')
 dest=OUT/('resolve-'+stamp);dest.mkdir(parents=True)
 version=re.search(r'channel = "([0-9.]+)"',(ROOT/'rust-toolchain.toml').read_text()).group(1)
 env={'PATH':str(ROOT/'.tooling/cargo/bin')+':/usr/bin:/bin:/usr/sbin:/sbin','CARGO_HOME':str(ROOT/'.tooling/cargo'),'RUSTUP_HOME':str(ROOT/'.tooling/rustup'),'CARGO_TARGET_DIR':str(ROOT/'target'),'TMPDIR':str(ROOT/'.tooling/tmp/r01'),'RUSTUP_AUTO_INSTALL':'0','CARGO_NET_OFFLINE':'false','CARGO_REGISTRIES_CRATES_IO_PROTOCOL':'sparse'}
 prefix=[str(ROOT/'.tooling/cargo/bin/rustup'),'run',version,'cargo']
 commands=[['generate-lockfile'],['fetch','--locked','--target','aarch64-apple-darwin'],['metadata','--format-version','1','--locked','--offline','--filter-platform','aarch64-apple-darwin']]
 for i,args in enumerate(commands):
  run=subprocess.run(prefix+args,cwd=ROOT,env=env,capture_output=True,timeout=120)
  (dest/(str(i)+'.stdout')).write_bytes(run.stdout);(dest/(str(i)+'.stderr')).write_bytes(run.stderr)
  (dest/(str(i)+'.run.json')).write_text(json.dumps({'argv':prefix+args,'exit_code':run.returncode,'scope':'resolution/fetch/metadata only, no compilation'},indent=2)+'\n')
  if run.returncode:print(run.stderr.decode()[-6000:]);return run.returncode
 metadata=json.loads(run.stdout); packages=[]
 for item in metadata['packages']:
  if item['source'] is None:continue
  root=Path(item['manifest_path']).parent
  licenses=[];notices=[];scripts=[]
  for f in root.rglob('*'):
   if not f.is_file():continue
   n=f.name.upper()
   kind='license' if n.startswith(('LICENSE','COPYING')) else 'notice' if n.startswith('NOTICE') else 'build' if f.name=='build.rs' else None
   if not kind:continue
   rel=f.relative_to(root);target=dest/'inspected'/(item['name']+'-'+item['version'])/rel;target.parent.mkdir(parents=True,exist_ok=True);target.write_bytes(f.read_bytes())
   row={'path':str(rel),'sha256':hashlib.sha256(f.read_bytes()).hexdigest()}
   {'license':licenses,'notice':notices,'build':scripts}[kind].append(row)
  packages.append({'name':item['name'],'version':item['version'],'license':item['license'],'source':item['source'],'manifest':item['manifest_path'],'license_files':licenses,'notice_files':notices,'build_scripts':scripts})
 (dest/'packages.json').write_text(json.dumps(packages,indent=2)+'\n')
 (dest/'Cargo.lock').write_bytes((ROOT/'Cargo.lock').read_bytes())
 print(json.dumps({'status':'RESOLVED_NOT_YET_ADMITTED','evidence':str(dest.relative_to(ROOT)),'packages':len(packages)}))
 return 0

def verify_lock():
 packages=json.loads((OUT/'resolve-20261110T163248446069Z/packages.json').read_text());lock=tomllib.loads((ROOT/'Cargo.lock').read_text());checks={(x['name'],x['version']):x['checksum'] for x in lock['package'] if 'checksum' in x}
 def one(p):
  name,version=p['name'],p['version'];result={'name':name,'version':version}
  try:
   v=json.loads(get(f'https://crates.io/api/v1/crates/{name}/{version}',1_000_000))['version'];cached=next((ROOT/'.tooling/cargo/registry/cache').glob(f'*/{name}-{version}.crate'));checksum=hashlib.sha256(cached.read_bytes()).hexdigest();result.update(yanked=v['yanked'],checksum=checksum,registry_checksum=v['checksum'],lock_checksum=checks[(name,version)],status='PASS' if not v['yanked'] and checksum==v['checksum']==checks[(name,version)] else 'FAIL')
  except Exception as e:result.update(status='FAIL',error=str(e))
  return result
 with concurrent.futures.ThreadPoolExecutor(max_workers=3) as pool:results=list(pool.map(one,packages))
 path=OUT/('lock-verification-'+datetime.datetime.now(datetime.timezone.utc).strftime('%Y%m%dT%H%M%S%fZ')+'.json');path.write_text(json.dumps({'lock_sha256':hashlib.sha256((ROOT/'Cargo.lock').read_bytes()).hexdigest(),'packages':results},indent=2)+'\n');print(json.dumps({'status':'PASS' if all(x['status']=='PASS' for x in results) else 'FAIL','packages':len(results),'evidence':str(path.relative_to(ROOT))}));return int(any(x['status']!='PASS' for x in results))

def main():
 active=json.loads((ROOT/'.ai-context/ACTIVE_TASK.json').read_text())
 if active.get('authorization_decision')!='D-005' or not active.get('product_writes_authorized'):raise SystemExit('NOT_AUTHORIZED')
 OUT.mkdir(exist_ok=True);CACHE.mkdir(parents=True,exist_ok=True)
 if len(sys.argv)>1 and sys.argv[1]=='resolve':return resolve()
 if len(sys.argv)>1 and sys.argv[1]=='verify-lock':return verify_lock()
 with concurrent.futures.ThreadPoolExecutor(max_workers=3) as pool:results=list(pool.map(inspect,PINS.items()))
 dest=OUT/('direct-'+datetime.datetime.now(datetime.timezone.utc).strftime('%Y%m%dT%H%M%S%fZ')+'.json');dest.write_text(json.dumps(results,indent=2)+'\n')
 for r in results:print(json.dumps({k:v for k,v in r.items() if k not in ['files']}))
 return int(any(r['status']=='FAILED' or r.get('sqlite_gate') is False for r in results))
if __name__=='__main__':raise SystemExit(main())
