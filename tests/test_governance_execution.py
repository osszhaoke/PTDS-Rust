#!/usr/bin/env python3
"""D-011 serial stdlib regressions; synthetic fixture sources and own groups only."""
from pathlib import Path
import copy, hashlib, importlib.util, json, os, signal, subprocess, sys, tempfile, time, unittest
ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'tools'))
from execution_support import Execution, checked_path, resolve_argv, run_owned
from governance import admit_command

def sha(p): return hashlib.sha256(p.read_bytes()).hexdigest()
def dump(p, v):
    p.parent.mkdir(parents=True, exist_ok=True)
    p.write_text(json.dumps(v, indent=2)+'\n')

def execution_spec(root, argv):
    """Explicit SYNTHETIC fixture bindings, never a production admission generator."""
    executable = Path(resolve_argv(root, argv)[0])
    bindings = [dict(path=str(executable), resolved_path=str(executable.resolve()), kind='executable', sha256=sha(executable) if executable.is_file() else None)]
    names = ['tools/governance.py','tools/execution_support.py','tools/r01-check.py','tools/quality.py',
             'tests/sentinel.py','child.py','delivery/helper.py','inputs/value.bin',
             'Cargo.lock','deny.toml','rust-toolchain.toml','fixed.py',
             '.tooling/quality/toolchain.json','.tooling/quality/advisory-refresh.json']
    names += [s for s in argv[1:] if s.endswith(('.py','.sh'))]
    for n in dict.fromkeys(names):
        p = root/n
        if p.is_file() and str(p.resolve()) != str(executable):
            bindings.append(dict(path=str(p), kind='input', sha256=sha(p)))
    outputs = ['delivery/evidence/attempts/**','delivery/evidence/quality/**','delivery/evidence/sentinel/**',
               'runtime/tmp/**','ran.json','child-ready.json','parent.json','late-effect.txt',
               '.tooling/quality/tmp/**','.tooling/quality/home/**','.tooling/quality/target/**',
               '.tooling/cargo/.package-cache','.tooling/cargo/.package-cache-mutate']
    return dict(version=1,resolved_argv=resolve_argv(root,argv),bindings=bindings,
                outputs=[dict(path=n,capability='evidence_write') for n in outputs],protected_paths=['inputs'])

class Fixture:
    def __init__(self, base, body='print("OK")\n', timeout=3):
        self.root=Path(tempfile.mkdtemp(prefix='execution-',dir=base))
        for n in ['governance.py','execution_support.py','r01-check.py','quality.py']:
            p=self.root/'tools'/n;p.parent.mkdir(exist_ok=True);p.write_bytes((ROOT/'tools'/n).read_bytes())
        self.script=self.root/'tests/sentinel.py';self.script.parent.mkdir();self.script.write_text(body)
        for name,content in [('Cargo.lock','SYNTHETIC'),('deny.toml','deny = []\n'),('rust-toolchain.toml','channel = "1.99.1"\n')]: (self.root/name).write_text(content)
        self.entry=dict(id='SENTINEL',argv=['python3','-B','tests/sentinel.py'],requires=['test_execution','evidence_write'],scope='governance',timeout_seconds=timeout)
        cap=dict(product_write=False,product_execution=False,governance_write=False,test_execution=True,evidence_write=True,network=False)
        self.task=dict(schema_version=2,task_id='SYNTHETIC-FIX',role='auditor',actor='SYNTHETIC',capabilities=cap,writeset=[],evidence_root='delivery/evidence',run_root=str(self.root/'runtime'),authorization_decision='D-991',authorization_manifest='delivery/grant.json',status='IN_PROGRESS',risk='CRITICAL',maintenance_writer=None,product_writer=None,product_writes_authorized=False,product_execution_authorized=False,real_data_authorized=False,legacy_writes_authorized=False,change_impact=dict(affected_contracts=['fixture'],selected_tests=['SENTINEL'],omitted_tests_reason='No product',stop_conditions=['bounded test']))
        self.bind()
    def bind(self):
        self.entry['execution']=execution_spec(self.root,self.entry['argv'])
        self.task['writeset']=['delivery/evidence/**']+[o['path'] for o in self.entry['execution']['outputs']]
        grant={k:copy.deepcopy(self.task[k]) for k in ['schema_version','task_id','role','actor','capabilities','writeset','evidence_root','run_root']}
        grant.update(decision_id='D-991',commands=[self.entry]);dump(self.root/'delivery/grant.json',grant)
        self.task['authorization_sha256']=sha(self.root/'delivery/grant.json')
        p=self.root/'.ai-context/DECISIONS.md';p.parent.mkdir(exist_ok=True);p.write_text('## D-991｜Synthetic\nAuthorization-Manifest: delivery/grant.json\nAuthorization-SHA256: '+self.task['authorization_sha256']+'\n')
        dump(self.root/'.ai-context/ACTIVE_TASK.json',self.task)
        dump(self.root/'tests/test-plan.json',dict(version=4,task_id=self.task['task_id'],authorization_decision='D-991',execution_authorized=True,product_execution_authorized=False,evidence_root=self.task['evidence_root'],run_root=self.task['run_root'],commands=[self.entry]))
    def context(self):
        task,entry=admit_command(self.root,'SENTINEL');return Execution(self.root,task,entry)
    def run(self):
        x=self.context();dest,tmp=x.allocate('attempts');self.dest=dest
        return x.run(x.argv,dest,'',{'PATH':'/usr/bin:/bin','TMPDIR':str(tmp),'PYTHONDONTWRITEBYTECODE':'1'},self.entry['timeout_seconds'])

class ExecutionTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        task=json.loads((ROOT/'.ai-context/ACTIVE_TASK.json').read_text())
        assert task['task_id']=='D007-GOV-FIX-01' and task['status']=='IN_PROGRESS'
        cls.base=Path(task['run_root'])/'additional';cls.base.mkdir(exist_ok=True)
    def fixture(self,*a,**kw):return Fixture(self.base,*a,**kw)
    def test_normal_nonzero_start_timeout(self):
        for body,timeout,code in [('print("OK")',3,0),('raise SystemExit(7)',3,7),('import time;time.sleep(30)',1,124)]:
            f=self.fixture(body,timeout);r=f.run();self.assertEqual(r['exit_code'],code);self.assertTrue(r['owned_process_group_terminated'])
        f=self.fixture();f.entry['argv']=[str(f.root/'missing-executable')];f.bind();r=f.run();self.assertEqual(r['exit_code'],126);self.assertIsNone(r['owned_process_group_terminated']);self.assertEqual(r['runner_verdict'],'START_FAILED')
    def test_preexisting_quality_output_symlink_and_ungranted_tmp(self):
        for mode in ['quality','tmp','ungranted']:
            f=self.fixture();x=f.context();outside=f.root/'fixture-outside';outside.mkdir()
            p=f.root/('delivery/evidence/quality' if mode=='quality' else 'runtime/tmp');p.parent.mkdir(exist_ok=True,parents=True)
            if mode!='ungranted':p.symlink_to(outside,target_is_directory=True)
            else:x.outputs=[o for o in x.outputs if o['path']!='runtime/tmp/**']
            with self.assertRaises(ValueError):x.allocate('quality')
            self.assertEqual(list(outside.iterdir()),[])
            self.assertFalse((f.root/'delivery/evidence/quality').exists() and not (f.root/'delivery/evidence/quality').is_symlink())
    def test_running_input_change_and_stale_preflight(self):
        f=self.fixture('from pathlib import Path\nPath("inputs/value.bin").write_text("TWO")')
        p=f.root/'inputs/value.bin';p.parent.mkdir();p.write_text('ONE');f.bind();r=f.run();self.assertEqual(r['exit_code'],97);self.assertIn('inputs/value.bin',r['unauthorized_changes'])
        with self.assertRaisesRegex(ValueError,'INPUT_IDENTITY_MISMATCH'):f.context()
    def test_add_modify_delete_protected_and_self_authorization(self):
        for target,operation in [('tools/new.py','write'),('crates/existing.rs','write'),('settings.json','write'),('tests/existing.bin','delete'),('.ai-context/ACTIVE_TASK.json','grant')]:
            f=self.fixture();p=f.root/target;p.parent.mkdir(parents=True,exist_ok=True)
            if operation!='grant' and target!='tools/new.py':p.write_text('ORIGINAL')
            body='from pathlib import Path\n'
            if operation=='grant':
                body+='import json\np=Path(".ai-context/ACTIVE_TASK.json");a=json.loads(p.read_text());a["capabilities"]["governance_write"]=True;a["writeset"].append("tools/**");p.write_text(json.dumps(a));Path("tools/new.py").write_text("NEW")\n'
            else:body+=f'Path({target!r}).'+('unlink()' if operation=='delete' else 'write_text("NEW")')+'\n'
            f.script.write_text(body);f.bind();r=f.run();self.assertEqual(r['exit_code'],97);self.assertIn(target,r['unauthorized_changes'])
    def test_governance_writer_not_arbitrary_subtest_writer(self):
        f=self.fixture('from pathlib import Path\nPath("tools/new.py").write_text("NEW")');f.task.update(role='governance_writer',maintenance_writer='SYNTHETIC');f.task['capabilities']['governance_write']=True;f.bind()
        # Source editing permission in task does not become a command output grant.
        x=f.context();x.task['writeset'].append('tools/**');d,t=x.allocate('attempts');r=x.run(x.argv,d,'',{},3);self.assertEqual(r['exit_code'],97)
    def test_fixed_clock_unique_preserves_logs(self):
        import execution_support as support
        class Fixed:
            @classmethod
            def now(cls,*a):return cls()
            def strftime(self,*a):return 'SAME'
        from unittest.mock import patch
        f=self.fixture()
        with patch.object(support.datetime,'datetime',Fixed):
            one=f.run();first=f.dest;before={p.name:sha(p) for p in first.iterdir()};two=f.run()
        self.assertEqual(one['exit_code'],0);self.assertEqual(two['exit_code'],0);self.assertNotEqual(first,f.dest);self.assertEqual(before,{p.name:sha(p) for p in first.iterdir()})
    def test_build_artifact_then_consumer_identity(self):
        f=self.fixture('from pathlib import Path\np=Path("target/r02/synthetic.bin");p.parent.mkdir(parents=True);p.write_bytes(b"BUILT")')
        x=f.context();out=dict(path='target/r02/**',capability='evidence_write');x.outputs.append(out);x.task['writeset'].append('target/r02/**');x.artifacts=['target/r02/synthetic.bin']
        d,_=x.allocate('attempts');r=x.run(x.argv,d,'',{},3);self.assertEqual(r['exit_code'],0)
        artifact=f.root/'target/r02/synthetic.bin';self.assertEqual(r['produced_artifacts']['target/r02/synthetic.bin'],sha(artifact))
        f.script.write_text('from pathlib import Path\nassert Path("target/r02/synthetic.bin").read_bytes()==b"BUILT"');f.bind()
        entry=copy.deepcopy(f.entry);entry['execution']['bindings'].append(dict(path=str(artifact),kind='artifact',sha256=r['produced_artifacts']['target/r02/synthetic.bin']))
        consumer=Execution(f.root,f.task,entry);d,_=consumer.allocate('attempts');self.assertEqual(consumer.run(consumer.argv,d,'',{},3)['exit_code'],0)
        artifact.write_bytes(b'REPLACED')
        with self.assertRaisesRegex(ValueError,'INPUT_IDENTITY_MISMATCH'):Execution(f.root,f.task,entry)
    def test_unverified_group_never_settled(self):
        # No real process: inject persistent permission errors at the common boundary.
        from unittest.mock import patch
        import io
        import execution_support as support
        class P:
            pid=999999999
            def wait(self,timeout=None):return 0
            def poll(self):return 0
        clock=iter(i*.5 for i in range(200))
        with patch.object(support.subprocess,'Popen',return_value=P()), patch.object(support.os,'killpg',side_effect=PermissionError(1,'synthetic')), patch.object(support.time,'sleep'), patch.object(support.time,'monotonic',side_effect=lambda:next(clock)):
            r=run_owned(['synthetic'],f'.',{},io.BytesIO(),io.BytesIO(),1)
        self.assertEqual(r['exit_code'],98);self.assertFalse(r['owned_process_group_terminated']);self.assertFalse(r['normal_exit']);self.assertEqual(r['runner_verdict'],'GROUP_UNVERIFIED')
    def test_parent_success_child_late_both_consumers(self):
        for quality in [False,True]:
            f=self.fixture(timeout=3)
            child=f.root/'child.py';child.write_text('import signal,time\nfrom pathlib import Path\nsignal.signal(signal.SIGTERM,signal.SIG_IGN)\nPath("child-ready.json").write_text("READY")\ntime.sleep(2)\nPath("late-effect.txt").write_text("LATE")\nprint("LATE",flush=True)\n')
            f.script.write_text('import subprocess,sys,time\nfrom pathlib import Path\nsubprocess.Popen([sys.executable,"-B","child.py"])\nwhile not Path("child-ready.json").exists():time.sleep(.01)\n')
            f.bind()
            if quality:
                spec=importlib.util.spec_from_file_location('quality_extra',ROOT/'tools/quality.py');m=importlib.util.module_from_spec(spec);spec.loader.exec_module(m);m.ROOT=f.root;m.QUALITY=f.root/'.tooling/quality';m.CONTEXT=f.context();d,_=m.CONTEXT.allocate('quality')
                with self.assertRaisesRegex(ValueError,'SUBPROCESS_ABNORMAL'):m.run(m.CONTEXT.argv,d,'owned',timeout=3)
                r=json.loads((d/'owned.json').read_text());log=d/'owned.stdout'
            else:r=f.run();log=f.dest/'stdout.log'
            h=sha(log);time.sleep(2.3);self.assertFalse((f.root/'late-effect.txt').exists());self.assertEqual(h,sha(log));self.assertEqual(r['exit_code'],98);self.assertFalse(r['normal_exit']);self.assertTrue(r['owned_process_group_terminated']);self.assertIn('SIGKILL',r['actions'])

if __name__=='__main__':unittest.main(verbosity=2)
