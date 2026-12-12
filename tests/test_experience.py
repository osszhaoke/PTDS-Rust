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
        self.assertGreaterEqual(len(idx['groups']),11)
        self.assertTrue({'CP11','A04','A15'} <= cases.keys())
        self.assertGreaterEqual(len(idx['rules']),36)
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

    def test_capability_targets(self):
        matrix = (ROOT/e.MATRIX).read_bytes()
        idx, cases, _ = e.catalog(matrix)
        for path, cap, rule, check, case in [
                ('crates/ptds-app/src/compute.rs','snapshot_publish','K03.R02','K03.T04','A17'),
                ('crates/ptds-sqlite/src/query.rs','snapshot_publish','K03.R02','K03.T04','A17'),
                ('crates/ptds-sqlite/src/day_receipts.rs','day_outcomes','K05.R03','K05.T05','PN271-C04-DAY'),
                ('desktop/src/day_receipts.ts','day_outcomes','K05.R01','K05.T01','O3A11'),
                ('desktop/src/human_runtime.ts','stop_access','K07.R01','K07.T02','CP11'),
                ('crates/ptds-cli/src/connect_service/standing.rs','stop_access','K07.R01','K07.T02','CP11')]:
            with self.subTest(path=path):
                p = e.plan(None,None,[path],[],[],idx,cases,matrix)
                self.assertEqual(p['next_step'],'VERIFY')
                self.assertEqual(p['capabilities'][cap],[path])
                self.assertEqual(p['rules'][rule]['check'],check)
                self.assertEqual(p['target_cases'][rule],case)
                self.assertIn(rule,p['required'])
                self.assertIn(case,p['cases'])
                self.assertFalse(p['product_accepted'])
        self.assertIn('K07.R01',e.route([],capabilities=['stop_access'])[0])
        self.assertTrue(e.route(['desktop/src/opaque.ts'],['access'])[2])
        self.assertTrue(e.route(['crates/ptds-sqlite/src/new_name.rs'])[2])
        self.assertRaises(ValueError,e.route,[],[],[],['missing_capability'])

    def test_broken_business_links(self):
        idx,cases,_ = e.catalog((ROOT/e.MATRIX).read_bytes())
        for key, value in [('topics',['undefined']),('rules',['K09.R02']),('cases',['CP08'])]:
            with self.subTest(key=key):
                sample = e.parse(e.canonical(idx))
                sample['capabilities']['stop_access'][key] = value
                self.assertRaises(ValueError,e.validate_mapping,sample,cases)
        missing = e.registered_paths(idx) - {'crates/ptds-app/src/compute.rs'}
        self.assertRaises(ValueError,e.audit_paths,idx,missing)

    def test_synthetic_snapshot_and_empty_day(self):
        # Exercise the *choice of assertion* with invented observations, never the Rust binary.
        def same_members(before, now):
            return set(before) == set(now)
        a, b = ('A',1), ('B',1)
        self.assertTrue(same_members([a],[a]))
        self.assertTrue(all(x in [a,b] for x in [a]))  # old references alone miss the extra member
        self.assertFalse(same_members([a],[a,b]))
        def empty(complete, count):
            return complete and count == 0
        self.assertTrue(empty(True,0))
        self.assertFalse(empty(False,0))
        self.assertFalse(empty(True,None))
        self.assertFalse(empty(True,1))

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

    def test_projection_upgrade_and_tamper(self):
        # A new explicit public entry is routable without editing the reader.
        origin=(self.repo/'tools/experience.py').read_bytes()
        ix,lk=self.repo/e.INDEX,self.repo/e.LOCK
        index,lock=e.parse(ix.read_bytes()),e.parse(lk.read_bytes())
        index['version']=lock['version']='2.99.0'
        index['rules']['K11.R01']=dict(index['rules']['K09.R02'],check='K11.T01')
        index['topics']['fixture']=['K11.R01']
        ix.write_bytes(e.canonical(index))
        self.call('plan',code=2)
        lock.update(rules=len(index['rules']),index_sha256=e.sha(ix.read_bytes()))
        lk.write_bytes(e.canonical(lock))
        self.assertIn('K11.R01',self.call('plan','--topic','fixture')['required'])
        self.assertIn('K11.R01',self.call('get','K11.R01')['rules'])
        self.assertEqual(origin,(self.repo/'tools/experience.py').read_bytes())
        ix.write_bytes(ix.read_bytes()+b' ')
        self.call('plan',code=2)
        for key,value in [('version','3.0.0'),('schema_version',2),('mapping_version','2.0.0')]:
            changed=dict(index,**{key:value})
            ix.write_bytes(e.canonical(changed))
            lk.write_bytes(e.canonical(dict(lock,index_sha256=e.sha(ix.read_bytes()),**{key:value})))
            self.call('plan',code=2)

    def test_inventory_and_registered_move(self):
        for path in e.registered_paths(e.read_index()):
            member=self.repo/path
            member.parent.mkdir(parents=True,exist_ok=True)
            member.write_text('fixture')
        base=self.save()
        self.assertEqual(self.call('audit')['status'],'REFERENCES_VALID')
        (self.repo/'crates/ptds-app/src/compute.rs').rename(self.repo/'new_compute.rs')
        head=self.save()
        self.call('audit',code=2)
        self.call('plan','--base',base,'--head',head,code=2)

    def test_symbol_and_partial_route(self):
        path=self.repo/'desktop/src/new_view.ts'
        path.parent.mkdir(parents=True,exist_ok=True)
        path.write_text("const state = 'VENDOR_EMPTY'")
        head=self.save()
        p=self.call('plan','--base',self.base,'--head',head,code=3)
        self.assertEqual(p['next_step'],'CLASSIFY')
        self.assertIn('K05.R03',p['required'])
        self.assertEqual(p['capabilities']['day_outcomes'],['changed_symbol'])
        self.assertEqual(p['unmapped'],['desktop/src/new_view.ts'])

    def test_document_only(self):
        doc=self.repo/'guide/notes.md'
        doc.parent.mkdir(exist_ok=True)
        doc.write_text('Review notes')
        head=self.save()
        p=self.call('plan','--base',self.base,'--head',head)
        self.assertEqual(p['next_step'],'READ')
        self.assertEqual(p['required'],[])
        self.assertFalse(p['authorization'])

    def test_receipts(self):
        (self.repo/'sync.rs').write_text('fn retry() { /* VENDOR_EMPTY */ }')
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
            rows[key]=dict(case=p['target_cases'].get(key,rule['cases'][0]),check=t,disposition='tested',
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
        day = rows['K05.R03']
        rows['K05.R03'] = dict(day, case='CP08')
        verify(r)
        rows['K05.R03'] = dict(day, disposition='not_applicable', reason='skip this conditional case')
        verify(r)
        rows['K05.R03'] = day
        (self.repo/'sync.rs').write_text('changed')
        verify(r)

if __name__=='__main__':
    unittest.main(verbosity=2)
