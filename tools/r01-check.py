#!/usr/bin/env python3
"""Exact command execution and bounded evidence; not an OS sandbox."""
from pathlib import Path
import datetime,json,sys,os,re
from governance import admit_command, require
from execution_support import Execution, fixed_entry
ROOT=Path(__file__).resolve().parents[1]
CONTEXT=None
ENV=None
def boundaries():
 assert CONTEXT is not None
 result=CONTEXT.run(['./tools/dev.sh','cargo','metadata','--locked','--offline','--no-deps','--all-features','--format-version','1'],CONTEXT.dest,'metadata',ENV,30)
 assert result['exit_code']==0
 raw=(CONTEXT.dest/'metadata.stdout').read_text()
 manifests={p['name']:p for p in json.loads(raw)['packages']}
 assert set(manifests)=={'ptds-core','ptds-app','ptds-sqlite','ptds-cli'}
 assert not manifests['ptds-core']['dependencies']
 expected={'ptds-app':{'ptds-core'},'ptds-sqlite':{'ptds-app','ptds-core'},'ptds-cli':{'ptds-app','ptds-core','ptds-sqlite'}}
 for name,allowed in expected.items():assert {v['name'] for v in manifests[name]['dependencies'] if v.get('path')}==allowed
 banned=re.compile(r'(?i)\b(sleep|disease|health|oura|garmin|llm|rusqlite|reqwest)\b|std::(?:fs|io|net)')
 core='\n'.join(p.read_text() for p in (ROOT/'crates/ptds-core/src').glob('*.rs'));assert not banned.search(core)
 mutations={word:bool(banned.search(core+'\n'+word)) for word in ['use rusqlite::Connection;','std::net::TcpStream','health']};assert all(mutations.values())
 policy=json.loads((ROOT/'resources/r01-policy-v1.json').read_text());assert int(policy['business_events'])-int(policy['queue'])==int(policy['business_warning']);assert policy['maintenance_events_per_complete_operation']=='1'
 for manifest in manifests.values():
  for info in manifest['dependencies']:
   if not info.get('path'):assert info['req'].startswith('=') and info['uses_default_features'] is False
 print(json.dumps({'status':'PASS','scope':'STATIC_BOUNDARY_AND_IN_MEMORY_NEGATIVE_CONTROLS','core_dependencies':'std only','mutations_detected':mutations,'human':'NOT_RUN'}));return 0

def main():
 global CONTEXT, ENV
 if len(sys.argv)!=2:
  print('Usage: python3 -B tools/r01-check.py <granted-command-id>',file=sys.stderr);return 2
 alias=sys.argv[1] in ['--boundaries','--boundaries-impl']
 command_id='C-BOUNDARIES' if alias else sys.argv[1]
 try:
  task,entry=admit_command(ROOT,command_id)
  if alias:
   fixed_entry(entry,['python3','-B','tools/r01-check.py','--boundaries'])
   require(task['capabilities']['product_execution'], 'BOUNDARIES_REQUIRES_PRODUCT_EXECUTION')
  CONTEXT=Execution(ROOT,task,entry)
  dest,tmp=CONTEXT.allocate('attempts')
  ENV={'PATH':'/usr/bin:/bin:/usr/sbin:/sbin','LANG':'en_US.UTF-8','TMPDIR':str(tmp),'PYTHONDONTWRITEBYTECODE':'1'}
  if alias:
   code=boundaries()
   process={'exit_code':code,'timed_out':False,'builtin':'boundaries','subprocesses':CONTEXT.runs}
  else:
   process=CONTEXT.run(CONTEXT.argv,dest,'',ENV,entry['timeout_seconds'])
  settled=process.get('evidence_settled',all(r.get('evidence_settled') for r in CONTEXT.runs))
  final=CONTEXT.settle(process['exit_code']) if settled else {'exit_code':98,'evidence_settled':False,'after_bindings':None}
  meta={**process,**final,'id':entry['id'],'task_id':task['task_id'],'role':task['role'],
        'classification':'INDEPENDENT_ENGINEERING' if task['role']=='auditor' else 'AUTHOR_GOVERNANCE' if task['role']=='governance_writer' else 'AUTHOR_ENGINEERING',
        'human_acceptance':'NOT_RUN','scope':'declared paths and owned groups; not OS sandbox or adversarial same-user protection'}
  CONTEXT.write_json(dest/'result.json',meta)
  print(json.dumps({'status':'PASS' if meta['exit_code']==0 else 'FAIL','exit_code':meta['exit_code'],'evidence':str(dest.relative_to(ROOT))}))
  return meta['exit_code']
 except (ValueError,KeyError,TypeError,OSError) as exc:
  print(json.dumps({'status':'DENIED','error':str(exc)}));return 2
 finally:
  CONTEXT=None

if __name__=='__main__':raise SystemExit(main())
