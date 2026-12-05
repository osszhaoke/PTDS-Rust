"""Read the exact GitHub contents of both landing paths with the ordinary private connection."""
import argparse
import base64
import datetime
import hashlib
import json
from pathlib import Path
import re
import subprocess
from urllib.parse import quote
from zoneinfo import ZoneInfo

ap=argparse.ArgumentParser()
ap.add_argument('repo',type=Path)
ap.add_argument('receipt',type=Path)
ap.add_argument('--proposal',action='store_true')
args=ap.parse_args()
name='osszhaoke/PTDS-Rust'
def api(path):
    return json.loads(subprocess.check_output(['gh','api','repos/'+name+path]))
def ref(branch):
    return api('/git/ref/heads/'+branch)['object']['sha']
repository=api('')
assert repository['private'] and repository['full_name']==name
default=repository['default_branch']
candidate='candidate/0.3.0-preview.1'
before=[ref(default),ref(candidate)]
if args.proposal:
    heads=[api('/pulls/11')['head']['sha'],api('/pulls/10')['head']['sha']]
else:
    heads=before
fetched={}
def read(sha,path):
    key=(sha,path)
    if key in fetched:return fetched[key][0]
    doc=api('/contents/'+quote(path,safe='/')+'?ref='+sha)
    content=base64.b64decode(doc['content'])
    local=subprocess.check_output(['git','-C',str(args.repo),'show',sha+':'+path])
    assert content==local and len(content)==doc['size'],path
    rawhash=hashlib.sha1(b'blob '+str(len(content)).encode()+b'\0'+content).hexdigest()
    assert rawhash==doc['sha'],path
    fetched[key]=(content,dict(commit=sha,path=path,bytes=len(content),git_blob=rawhash,sha256=hashlib.sha256(content).hexdigest()))
    return content
landing=read(heads[0],'README.md').decode()
links=re.findall(r'\]\((https://github\.com/osszhaoke/PTDS-Rust/[^)]+)\)',landing)
reached=set()
for link in links:
    rest=link.split('/PTDS-Rust/',1)[1]
    if rest=='tree/'+candidate:
        reached.add('source')
        continue
    assert rest.startswith('blob/'),rest
    rest=rest[5:]
    if rest.startswith(candidate+'/'):
        path=rest[len(candidate)+1:]
        sha=heads[1]
    else:
        sha,path=rest.split('/',1)
        assert re.fullmatch(r'[0-9a-f]{40}',sha)
    read(sha,path)
    reached.add(path)
assert {'source','README.md','AGENTS.md','docs/handoff/CW01-STOCK-ARCHITECTURE.md','docs/handoff/cloud-recovery.md'}<=reached
for path in ['docs/governance/OWNER_CLOUD_AUTHORITY_22H_ADDENDUM_20261205.md','docs/handoff/mac-seed-30017-members.json','tools/build-preview-macos-30017.py']:
    read(heads[1],path)
proof='b76f42909f827bdb1026bec331890e9796bb177d';directory='cloud-authority/2026-12-05/'
idx=json.loads(read(proof,directory+'index.json'))
for f in idx['files']:
    b=read(proof,directory+f['name'])
    assert len(b)==f['bytes'] and hashlib.sha256(b).hexdigest()==f['sha256'],f['name']
after=[ref(default),ref(candidate)]
assert before==after,('remote refs changed during read',before,after)
result=dict(time=datetime.datetime.now(ZoneInfo('Asia/Bangkok')).isoformat(),status='PASS',stage='FROZEN_PR_HEADS' if args.proposal else 'MERGED_SERVER_REFS',repo=name,default_branch=default,candidate_branch=candidate,observed_live_refs=after,checked_default=heads[0],checked_candidate=heads[1],reachable_default_links=len(links),evidence_files_including_index=1+len(idx['files']),fetched=[v[1] for v in fetched.values()])
args.receipt.write_text(json.dumps(result,indent=2)+'\n')
print(result['stage'],heads,len(links),'landing links',len(fetched),'actual files')
