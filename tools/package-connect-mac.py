#!/usr/bin/env python3
"""Package exact new inputs. Signing is deliberately a separate authorized operation."""
import argparse, hashlib, json, plistlib, shutil
from pathlib import Path
p=argparse.ArgumentParser();p.add_argument('--executable',required=True);p.add_argument('--config',required=True);p.add_argument('--output',required=True);p.add_argument('--version',required=True);a=p.parse_args()
exe=Path(a.executable);cfg=Path(a.config);out=Path(a.output)
for path in [exe,cfg,out]:
 if not path.is_absolute() or '..' in path.parts or any(x.is_symlink() for x in [path,*path.parents]):raise SystemExit('PATH_REJECTED')
if out.exists() or not exe.is_file() or not cfg.is_file():raise SystemExit('INPUT_OR_EXISTING_OUTPUT')
c=json.loads(cfg.read_text());identifier=c['identifier']
if identifier not in ['local.ptds.connect.synthetic','org.ptds.connect']:raise SystemExit('IDENTITY_NOT_ADMITTED')
if not a.version or not all(x.isdecimal() for x in a.version.split('.')):raise SystemExit('VERSION_REJECTED')
(out/'Contents/MacOS').mkdir(parents=True);(out/'Contents/Resources').mkdir()
shutil.copy2(exe,out/'Contents/MacOS/ptds-desktop')
info={'CFBundleExecutable':'ptds-desktop','CFBundleIdentifier':identifier,'CFBundleName':c['productName'],'CFBundleDisplayName':c['productName'],'CFBundlePackageType':'APPL','CFBundleVersion':a.version,'CFBundleShortVersionString':a.version,'NSHighResolutionCapable':True,'LSMinimumSystemVersion':'12.0'}
with (out/'Contents/Info.plist').open('xb') as f:plistlib.dump(info,f)
# All resources/plist are final before separately approved whole-bundle signing.
report={'input_executable_sha256':hashlib.sha256(exe.read_bytes()).hexdigest(),'config_sha256':hashlib.sha256(cfg.read_bytes()).hexdigest(),'identifier':identifier,'version':a.version,'signature':'NOT_RUN','files':{str(f.relative_to(out)):hashlib.sha256(f.read_bytes()).hexdigest() for f in sorted(out.rglob('*')) if f.is_file()}}
with (out.parent/(out.name+'.packaging.json')).open('x') as f:json.dump(report,f,indent=2);f.write('\n')
print(json.dumps({'packaged':str(out),'identifier':identifier,'signing':'SEPARATE_AUTHORIZATION_REQUIRED'}))
