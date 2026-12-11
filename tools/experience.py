#!/usr/bin/env python3
"""Read-only PTDS planning and evidence checks. Python 3.9+, git, no network."""
import argparse
import hashlib
import json
from pathlib import Path, PurePosixPath
import re
import subprocess
import sys
from zipfile import ZipFile, BadZipFile
from io import BytesIO

ROOT = Path(__file__).resolve().parents[1]
INDEX = 'tools/experience-index.json'
MATRIX = 'tests/acceptance-cases.json'
POLICY = {'AGENTS.md', 'CLAUDE.md', INDEX, 'tools/experience.py',
          'tests/test_experience.py', 'docs/governance/EXPERIENCE.md', 'tools/governance.py',
          'docs/governance/ENGINEERING.md', '.github/workflows/experience.yml'}
INDEX_PIN = '30f6de7ebf4220c19528a9fb0e77c0b43e4a90fda5055ed8911e49b21d5e40fb'
ARCHIVE = 'c878d0750b70721da2c9b703714cdcc4f350d912ef288abe72d8631be3ecd955'
# Explicit risk codes. Include selected consumer risks, do not infer intent from prose.
TOPICS = {
    'connector': '04.01 04.02 04.03 05.01 05.02 05.03 05.04 06.05 07.01 07.02 07.03 07.04',
    'ingest': '04.01 04.02 04.03 05.01 05.02 06.01 06.05',
    'retry': '04.01 04.02 04.03 10.02',
    'access': '02.02 07.01 07.02 07.03 07.04 09.01',
    'ocr': '06.01 06.02 06.03 06.04 07.04',
    'compute': '03.01 03.02 06.01 06.02 06.03 06.05',
    'terminology': '06.01 06.02 06.03 06.04',
    'database': '01.01 03.02 04.01 04.04 06.01 07.03 08.01',
    'archive': '01.01 01.02 02.01 02.02 07.03 08.01 08.02',
    'erase': '02.01 02.03 04.02 04.04 07.01 07.03',
    'delivery': '03.02 04.02 05.04 09.01 10.01 10.02 10.03',
    'ui': '06.03 07.04 09.03 10.03',
    'performance': '03.01 03.02 09.03',
    'build': '01.01 01.02 09.04 09.05',
    'control': '04.04 09.01 09.04 09.05 09.07',
    'test': '09.02 09.03 09.04 09.06',
}
ROUTES = {
    'connector': r'connector|connect|oura|whoop|garmin|eight.sleep|provider|standing|sync|device',
    'ingest': r'imports?|ingest|csv|mapped.table|workbook|source|batches|manual',
    'retry': r'retry|replay|receipt|idempoten|request',
    'access': r'auth|grant|access|consent|vault|credential|token|login|scope|permission|session|revok',
    'ocr': r'ocr|medical.preview|report|extraction',
    'compute': r'compute|numeric|calculator|formula|rules|metric|comparison|analysis|trend|selection',
    'terminology': r'terminology|normaliz|loinc|ucum|mapping|medical|unit',
    'database': r'sqlite|schema|migration|transaction|commit|persist|\.sql$|storage',
    'archive': r'backup|restore|export|archive|reconstruct|portab',
    'erase': r'delet|erasure|erase|retire|purge|cleanup|maintenance',
    'delivery': r'publish|withdraw|deliver|release|dispatch|confirm',
    'ui': r'^desktop/src/|ptds.desktop/|/ui[_.-]|locale|i18n|display|render',
    'performance': r'bench|performance|latency|profiling',
    'build': r'cargo\.|toolchain|build|package|\.lock$|dependency|\.github/workflows/',
    'control': r'governance|handoff|lifecycle|workflow|scheduler|observer|controller|admission',
    'test': r'(^|/)(tests?|fixtures?)/|[._-]tests?\.|acceptance|quality|probe',
}
# Known direct consumers of shared fields. Extra tags can only widen a plan.
CONSUMERS = {
    'crates/ptds-app/src/canonical.rs': ('ingest','retry'),
    'crates/ptds-app/src/definitions.rs': ('terminology','compute'),
    'crates/ptds-app/src/host_contract.rs': ('access','delivery'),
    'crates/ptds-app/src/lib.rs': ('build','access'),
    'crates/ptds-app/src/synthetic_events.rs': ('ingest',),
    'crates/ptds-app/src/table_encoding.rs': ('ingest',),
    'crates/ptds-cli/src/files.rs': ('ingest','archive'),
    'crates/ptds-cli/src/framing.rs': ('control','retry'),
    'crates/ptds-cli/src/terminal.rs': ('control','delivery'),
    'crates/ptds-cli/src/host.rs': ('access','database'),
    'crates/ptds-cli/src/lease.rs': ('access','control'),
    'crates/ptds-cli/src/lib.rs': ('build','connector'),
    'crates/ptds-cli/src/main.rs': ('build','access'),
    'crates/ptds-app/src/ports.rs': ('connector', 'database'),
    'crates/ptds-app/src/commands.rs': ('access', 'database', 'retry'),
    'crates/ptds-app/src/time_profile.rs': ('compute', 'ingest'),
    'desktop/src/contract.ts': ('connector', 'ui', 'ingest'),
    'crates/ptds-core/src/model.rs': ('compute', 'terminology', 'ingest'),
    'crates/ptds-sqlite/src/provider_ingest/commit.rs': ('connector', 'access'),
}
SYMBOLS = {
    'access': r'grant|revoke|oauth|token|permission|consent|authorize',
    'connector': r'connector|synchroniz|sync_|fetch_page|provider_id',
    'retry': r'request_id|idempoten|retry|replay',
    'database': r'begin transaction|alter table|create table|sqlx|rusqlite',
    'erase': r'delete from|erase_|purge_',
    'terminology': r'loinc|ucum|normalize_unit',
    'ocr': r'ocr_|recognize_text',
}

def require(v, why):
    if not v:
        raise ValueError(why)

def sha(b):
    return hashlib.sha256(b).hexdigest()

def canonical(d):
    return json.dumps(d, sort_keys=True, separators=(',', ':'), ensure_ascii=False,
                      allow_nan=False).encode()

def unique(pairs):
    out = {}
    for k, v in pairs:
        require(k not in out, 'duplicate JSON key')
        out[k] = v
    return out

def parse(data):
    return json.loads(data, object_pairs_hook=unique, parse_constant=lambda _: require(False, 'nonfinite'))

def file_bytes(p, limit=4_000_000):
    require(p.is_file() and not p.is_symlink() and p.stat().st_size <= limit, 'missing or unsafe file')
    return p.read_bytes()

def git(*args):
    return subprocess.check_output(['git', '--no-pager', '-c', 'core.fsmonitor=false', *args],
                                   cwd=ROOT, stderr=subprocess.PIPE)

def revision(name):
    require(re.fullmatch(r'[0-9a-f]{40}|HEAD', name), 'use full commit SHA or HEAD')
    return git('rev-parse', '--verify', name + '^{commit}').strip().decode('ascii')

def names(buf):
    return set(v.decode('utf-8') for v in buf.split(b'\0') if v)

def paths_for(base, head):
    opts = ('--name-only', '--no-renames', '--no-ext-diff', '--no-textconv', '-z')
    if head:
        require(git('merge-base', base, head).strip().decode() == base, 'base must be a common ancestor')
        return names(git('diff', *opts, base, head, '--'))
    return (names(git('diff', *opts, base, '--')) |
            names(git('diff', *opts, '--cached', base, '--')) |
            names(git('ls-files', '--others', '--exclude-standard', '-z')))

def changed_symbols(base, head):
    # Read only changed lines of tracked code. Never emit source lines or command arguments.
    args = [base] + ([head] if head else [])
    raw = git('diff', '-U0', '--no-ext-diff', '--no-textconv', '--no-renames', *args,
              '--', '*.rs', '*.sql', '*.ts', '*.tsx', '*.js', '*.swift')
    edited = '\n'.join(v[1:].lower() for v in raw.decode('utf-8', 'replace').splitlines()
                       if v[:1] in ('+', '-') and not v.startswith(('+++', '---')))
    return sorted(k for k, expr in SYMBOLS.items() if re.search(expr, edited))

def match(path):
    require(path and '..' not in PurePosixPath(path).parts and not path.startswith(('/', '-'))
            and '\\' not in path and all(ord(c) >= 32 for c in path), 'unsafe path')
    if path in POLICY:
        return {'control', 'test'}, False
    low = path.lower()
    if low.endswith(('.md', '.rst')) and (low.startswith('docs/') or '/' not in low):
        return set(), False
    hits = {tag for tag, expr in ROUTES.items() if re.search(expr, low)}
    hits.update(CONSUMERS.get(path, ()))
    if low.startswith('crates/ptds-core/'):
        hits.add('compute')
    if low.startswith('tools/') and low.endswith('.py'):
        hits.add('control')
    return hits, not hits

def catalog(matrix, kb=None):
    encoded = file_bytes(ROOT / INDEX)
    require(sha(encoded)==INDEX_PIN, 'projection drift')
    index = parse(encoded)
    require(index['archive_sha256'] == ARCHIVE and index['version']=='2.0.0', 'pin drift')
    require(len(index['groups'])==11 and len(index['rules'])==36, 'catalog coverage')
    cases = parse(matrix)['cases']
    lookup = {c['id']: c for c in cases}
    require(len(lookup)==len(cases), 'duplicate matrix ID')
    routed = {'K'+r.replace('.', '.R') for codes in TOPICS.values() for r in codes.split()}
    require(routed == set(index['rules']), 'orphan or missing rule')
    for r, v in index['rules'].items():
        require(v['cases'] and all(i in lookup for i in v['cases']), 'missing acceptance case for '+r)
        require(v['group'] in index['groups'] and v['level'] in ('mandatory','conditional','advisory')
                and v['goal'] and v['check'].startswith(r[:3]+'.T'), 'invalid mapping')
    book = None
    if kb:
        raw = file_bytes(Path(kb))
        require(sha(raw)==ARCHIVE,'wrong KB package')
        with ZipFile(BytesIO(raw)) as z:
            data = z.read('knowledge.json')
        require(sha(data)==index['knowledge_sha256'], 'wrong KB source')
        book = parse(data)
        require(book['release_id']==index['version'] and book['library_id']==index['library']
                and set(book['branches'])==routed, 'wrong KB binding')
        for r, v in index['rules'].items():
            require(index['groups'][v['group']].endswith(book['groups'][v['group']]['question']+'？')
                    and r in book['groups'][v['group']]['conditions'] and
                    v['check'] in book['branches'][r]['check_ids'] and
                    v['check'] in book['checks'], 'incompatible KB mapping')
    return index, lookup, book

def route(paths, topics=(), symbols=()):
    reasons, unknown = {}, []
    for path in sorted(paths):
        hits, unclassified = match(path)
        if unclassified:
            unknown.append(path)
        for t in hits:
            reasons.setdefault(t, []).append(path)
    for source, tags in [('declared', topics), ('changed_symbol', symbols)]:
        for t in set(tags):
            require(t in TOPICS, 'unknown topic')
            reasons.setdefault(t, []).append(source)
    ids = {'K'+r.replace('.', '.R') for t in reasons for r in TOPICS[t].split()}
    if reasons or unknown:
        ids.add('K09.R02')
    return sorted(ids), reasons, unknown

def plan(base, head, paths, topics, symbols, idx, cases, matrix):
    ids, reasons, unknown = route(paths, topics, symbols)
    rules = {i:idx['rules'][i] for i in ids}
    needed = {i:v for i,v in rules.items() if v['level']!='advisory'}
    payload = dict(version=idx['version'], archive_sha256=ARCHIVE, base=base, head=head,
                   index_sha256=sha(canonical(idx)), matrix_sha256=sha(matrix),
                   tool_sha256=sha(file_bytes(Path(__file__))), paths=sorted(paths),
                   reasons=reasons, unmapped=unknown, rules=rules)
    return dict(payload, plan_sha256=sha(canonical(payload)), required=sorted(needed),
                cases={x:cases[x]['title'] for x in sorted({c for v in rules.values() for c in v['cases']})},
                directory=idx['groups'], available_topics=sorted(TOPICS),
                next_step='CLASSIFY' if unknown else 'VERIFY' if needed else 'READ',
                authorization=False, product_accepted=False)

def assess(p, data, pin):
    require(p['head'] and not p['unmapped'], 'new path needs an explicit mapping')
    require(sha(data)==pin, 'evidence digest mismatch')
    r = parse(data)
    for key in ['base','head','plan_sha256']:
        require(r[key]==p[key], 'stale evidence '+key)
    exceptions = observations(p,r['observations'])
    return dict(status='COVERAGE_VALID', head=p['head'], rules=len(p['required']),
                exceptions=exceptions, trust='external_digest_required',
                product_accepted=False, authorization=False)

def observations(p, rows):
    """Recompute coverage from independent assertion observations, never a writer's list of passes."""
    require(isinstance(rows,dict) and set(rows)==set(p['required']), 'missing or extra rule')
    for rid,row in rows.items():
        rule = p['rules'][rid]
        require(row['check']==rule['check'] and row['case'] in rule['cases'], 'wrong check or case '+rid)
        if row.get('disposition')=='not_applicable':
            require(rule['level']=='conditional' and isinstance(row['reason'],str)
                    and len(row['reason'].strip())>=12, 'invalid exception '+rid)
            continue
        require(row['disposition']=='tested', 'unknown disposition')
        observations_set = []
        for role in ('baseline','fault'):
            run = row[role]
            require(run['completed'] is True and run['head']==p['head'] and
                    isinstance(run['assertions'], list) and run['assertions'], 'no completed cases '+rid)
            outcomes = {}
            for a in run['assertions']:
                k = a['id']
                require(isinstance(k,str) and k and k not in outcomes and
                        a['result'] in ['pass','fail'], 'bad observation '+rid)
                outcomes[k] = a['result']
            require(rule['check'] in outcomes, 'missing assertion '+rid)
            observations_set.append(set(outcomes))
            failures = {k for k,v in outcomes.items() if v=='fail'}
            require(failures==({rule['check']} if role=='fault' else set()), 'wrong assertion '+rid)
        require(observations_set[0]==observations_set[1], 'different control assertions '+rid)
        require(row['fault']['injected_for']==rule['check'], 'wrong injected control '+rid)
    return sorted(rid for rid,x in rows.items() if x['disposition']=='not_applicable')

def inspect_entrypoints():
    for n in ('AGENTS.md','CLAUDE.md','docs/governance/ENGINEERING.md'):
        body = file_bytes(ROOT / n).decode('utf-8')
        require('tools/experience.py plan' in body, 'discovery entry missing '+n)

def run(args):
    inspect_entrypoints()
    matrix = file_bytes(ROOT / MATRIX)
    idx,cases,book = catalog(matrix, args.kb)
    require(not args.require_full or book, 'full KB required but unavailable')
    if args.action=='get':
        key = args.id or ''
        require(key in idx['rules'] or key in idx['groups'], 'use qualified rule or G01-G11')
        rules = {r:v for r,v in idx['rules'].items() if r==key or v['group']==key}
        out = dict(version=idx['version'], rules=rules, authorization=False,
                   checks={i:{k:cases[i][k] for k in ('title','positive','negative')}
                           for i in sorted({i for v in rules.values() for i in v['cases']})})
    else:
        require(not args.id, 'unexpected positional ID')
        if args.action=='verify':
            require(args.base and args.head and not args.path,
                    'verify needs exact base/head, no path override')
            require(args.base!='HEAD' and args.head!='HEAD', 'use commit IDs')
        base = revision(args.base or 'HEAD')
        head = revision(args.head) if args.head else None
        if head:
            require(not args.path,'--path only for planning before a commit')
            require(head != base,'empty review range')
            require(head == revision('HEAD'), 'checkout does not match target head')
            require(not paths_for(head,None), 'review requires a clean checkout')
            for n in POLICY:
                if n.startswith('.github/'):
                    continue
                require(file_bytes(ROOT / n)==git('show',head+':'+n),'policy file drift')
            require(git('show',head+':'+MATRIX)==matrix, 'matrix differs from inspected head')
        changed = paths_for(base,head)
        paths = set(args.path) | changed
        out = plan(base,head,paths,args.topic,changed_symbols(base,head),idx,cases,matrix)
        if args.action=='verify':
            require(changed and out['required'], 'no verifiable scope')
            require(args.evidence and args.trusted_sha256, 'independent evidence and digest required')
            out = assess(out,file_bytes(Path(args.evidence)),args.trusted_sha256)
    out['mode'] = 'REPO_ENTRY'
    out['source'] = 'VERIFIED_PACKAGE' if book else 'OFFLINE_INDEX_ONLY'
    if book and 'rules' in out and isinstance(out['rules'],dict):
        out['detail'] = {k:{'statement':book['branches'][k]['statement'],
                            'when':book['branches'][k]['applies_when'],
                            'limits':book['branches'][k]['exceptions_and_limits'],
                            'check':book['checks'][v['check']],
                            'examples':[i for i,c in book['examples'].items() if c['rule']==k]}
                         for k,v in out['rules'].items()}
    if args.head and args.action=='verify':
        require(revision('HEAD')==head and not paths_for(head,None),'checkout changed during review')
    return out

def main():
    cli=argparse.ArgumentParser(description=__doc__)
    cli.add_argument('action',choices=['plan','get','verify'])
    cli.add_argument('id',nargs='?')
    cli.add_argument('--path',action='append',default=[])
    cli.add_argument('--topic',action='append',default=[],choices=sorted(TOPICS))
    for opt in ('base','head','kb','evidence','trusted-sha256'):
        cli.add_argument('--'+opt)
    cli.add_argument('--require-full',action='store_true')
    try:
        out=run(cli.parse_args())
        print(canonical(out).decode())
        return 3 if out.get('unmapped') else 0
    except (ValueError,TypeError,KeyError,IndexError,AttributeError,OSError,RecursionError,
            subprocess.CalledProcessError,BadZipFile) as exc:
        print(json.dumps({'status':'REFUSED','reason':str(exc) if type(exc)==ValueError
                          else type(exc).__name__,'product_accepted':False}))
        return 2

if __name__=='__main__':
    sys.exit(main())
