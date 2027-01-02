"""Clean-directory tests for the engineering experience gate. No product or live data."""
from pathlib import Path
import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest

ROOT=Path(__file__).resolve().parents[1]
sys.path.insert(0,str(ROOT/'tools'))
import experience as e

class Routes(unittest.TestCase):
    def test_cold(self):
        e.inspect_entrypoints()
        idx, cases, book=e.catalog((ROOT/e.MATRIX).read_bytes())
        self.assertIsNone(book)
        self.assertEqual(len(idx['groups']),11)
        self.assertTrue({'CP11','A04','A15'} <= cases.keys())
        self.assertEqual(len(idx['rules']),36)
        self.assertTrue(all(r in e.route([],e.TOPICS.keys())[0] for r in idx['rules']))

    def test_paths(self):
        examples=[
            ('crates/ptds-app/src/grants.rs','K07.R01 K07.R02 K07.R03'),
            ('crates/ptds-app/src/ocr_mapping.rs','K06.R04 K06.R03'),
            ('crates/ptds-sqlite/src/provider_ingest/commit.rs','K05.R01 K07.R01 K04.R03'),
            ('crates/ptds-sqlite/src/backup.rs','K08.R01 K07.R03'),
            ('crates/ptds-app/src/ingest.rs','K04.R01 K04.R02 K04.R03'),
            ('crates/ptds-medical-normalization/src/lib.rs','K06.R02 K06.R03'),
            ('crates/ptds-sqlite/src/provider_erasure.rs','K04.R04 K02.R01'),
            ('crates/ptds-app/src/device_delivery.rs','K10.R01 K05.R04'),
            ('desktop/src/contract.ts','K07.R01 K05.R01 K04.R03'),
            ('desktop/tests/connect-display.test.ts','K09.R06 K09.R02'),
            ('desktop/src/connect.ts','K05.R01 K07.R01')]
        for path, expected in examples:
            with self.subTest(path=path):
                ids,_,unknown=e.route([path])
                self.assertFalse(unknown)
                self.assertTrue(set(expected.split())<=set(ids))
        self.assertTrue(e.route(['src/unfamiliar.rs'])[2])
        self.assertFalse(e.route(['docs/notes.md'])[0])
        self.assertRaises(ValueError,e.match,'../outside')

    def test_wrong_package(self):
        self.assertRaises(ValueError,e.catalog,(ROOT/e.MATRIX).read_bytes(),ROOT/'AGENTS.md')

    def test_tamper(self):
        bad=json.loads((ROOT/e.MATRIX).read_bytes())
        bad['cases']=[c for c in bad['cases'] if c['id']!='CP11']
        self.assertRaises(ValueError,e.catalog,e.canonical(bad))
        self.assertRaises(ValueError,e.parse,b'{"head":1,"head":2}')

class Independent(unittest.TestCase):
    def setUp(self):
        tmp=tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.tmp=Path(tmp.name)
        self.repo=self.tmp/'fresh checkout'
        self.repo.mkdir()
        self.env={'PATH':os.environ['PATH'],'HOME':str(self.tmp),'GIT_CONFIG_NOSYSTEM':'1',
                  'GIT_CONFIG_GLOBAL':os.devnull,'GIT_ALLOW_PROTOCOL':'file'}
        for n in (*e.POLICY,e.MATRIX):
            if n.startswith('.github/'):
                continue
            p=self.repo/n
            p.parent.mkdir(parents=True,exist_ok=True)
            shutil.copyfile(ROOT/n,p)
        self.git('init','-q')
        self.base=self.save()
        self.query=['--base',self.base]
    def git(self,*args):
        return subprocess.check_output(['git',*args],cwd=self.repo,env=self.env).decode().strip()
    def save(self):
        self.git('add','-A')
        self.git('-c','user.name=Test','-c','user.email=test@invalid','commit','-qm','fixture')
        return self.git('rev-parse','HEAD')
    def call(self,*args,code=0):
        proc=subprocess.run([sys.executable,'-IB','tools/experience.py',*args],cwd=self.repo,
                            env=self.env,capture_output=True)
        self.assertEqual(proc.returncode,code,(args,proc.stderr[:100],proc.stdout[:180]))
        return json.loads(proc.stdout)
    def test_untracked_rename_delete_and_drift(self):
        first=self.call('plan')
        self.assertEqual(len(first['directory']),11)
        self.assertEqual(first['source'],'OFFLINE_INDEX_ONLY')
        self.call('plan','--require-full',code=2)
        self.assertIn('CP11',self.call('get','K07.R01')['checks'])
        p=self.repo/'provider.rs'
        p.write_text('fn grant_token() {}')
        self.assertIn('K07.R01',self.call('plan')['required'])
        self.save()
        p.rename(self.repo/'unknown.rs')
        self.git('add','-A')
        v=self.call('plan',code=3)
        self.assertEqual(v['unmapped'],['unknown.rs'])
        self.assertIn('K07.R01',v['required'])
        self.assertIn('changed_symbol',v['reasons']['access'])
        self.save()
        (self.repo/'CLAUDE.md').write_text('missing')
        self.call('plan',code=2)

    def test_receipts(self):
        (self.repo/'sync.rs').write_text('fn retry() {}')
        head=self.save()
        pair=['--base',self.base,'--head',head]
        p=self.call('plan',*pair)
        rows={}
        r=dict(base=self.base,head=head,plan_sha256=p['plan_sha256'],observations=rows)
        for key in p['required']:
            rule=p['rules'][key]
            t=rule['check']
            def record(result):
                return dict(completed=True,head=head,assertions=[dict(id=t,result=result)])
            rows[key]=dict(case=rule['cases'][0],check=t,disposition='tested',
                           baseline=record('pass'),fault=dict(record('fail'),injected_for=t))
        log=self.tmp/'observed.json'
        def verify(data,code=2,pin=None):
            b=e.canonical(data)
            log.write_bytes(b)
            return self.call('verify',*pair,'--evidence',str(log),'--trusted-sha256',
                             pin or e.sha(b),code=code)
        self.assertEqual(verify(r,0)['status'],'COVERAGE_VALID')
        verify(r,pin='a'*64)
        verify(dict(r,head=self.base))
        verify(dict(r,plan_sha256='b'*64))
        verify(dict(r,observations={}))
        verify(dict(r,verified_rules=p['required'],observations={}))
        old=rows['K07.R01']
        for update in [dict(case='A01'),dict(check='K09.T08'),dict(disposition='not_applicable',reason='unrelated conditions'),
                       dict(fault=dict(old['fault'],completed=False)),
                       dict(fault=dict(old['fault'],assertions=[{'id':'network_timeout','result':'fail'}])),
                       dict(baseline=dict(old['baseline'],assertions=[])),
                       dict(fault=dict(old['fault'],head=self.base)),
                       dict(fault=dict(old['fault'],assertions=[dict(id=old['check'],result='pass')]))]:
            rows['K07.R01']=dict(old,**update)
            verify(r)
        rows['K07.R01']=old
        (self.repo/'sync.rs').write_text('changed')
        verify(r)

if __name__=='__main__':
    unittest.main(verbosity=2)
