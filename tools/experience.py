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
LOCK = 'tools/experience-lock.json'
TOOL = '1.1.0'
LIBRARY = 'urn:ptds:experience'
POLICY = {LOCK, 'AGENTS.md', 'CLAUDE.md', INDEX, 'tools/experience.py',
          'tests/test_experience.py', 'docs/governance/EXPERIENCE.md', 'tools/governance.py',
          'docs/governance/ENGINEERING.md', '.github/workflows/experience.yml'}
# Path heuristics are additive. Exact paths, consumers, capability targets and topics are data.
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

def changed_symbols(base, head, index):
    # Read only changed lines of tracked code. Never emit source lines or command arguments.
    args = [base] + ([head] if head else [])
    raw = git('diff', '-U0', '--no-ext-diff', '--no-textconv', '--no-renames', *args,
              '--', '*.rs', '*.sql', '*.ts', '*.tsx', '*.js', '*.swift')
    edited = '\n'.join(v[1:].lower() for v in raw.decode('utf-8', 'replace').splitlines()
                       if v[:1] in ('+', '-') and not v.startswith(('+++', '---')))
    tags = sorted(k for k, expr in SYMBOLS.items() if re.search(expr, edited))
    capabilities = sorted(k for k, cap in index['capabilities'].items()
                          if any(token.lower() in edited for token in cap['symbols']))
    return tags, capabilities

def check_path(path):
    require(path and path != '.' and str(PurePosixPath(path)) == path
            and '..' not in PurePosixPath(path).parts and not path.startswith(('/', '-'))
            and '\\' not in path and all(ord(c) >= 32 for c in path), 'unsafe path')


def references(values, allowed=None):
    require(isinstance(values, list) and values and len(values) == len(set(values))
            and all(isinstance(x, str) and x.strip() for x in values), 'invalid reference list')
    if allowed is not None:
        require(set(values) <= set(allowed), 'dangling reference')


def read_index():
    # These files are generated together. Trust in the pair comes from the reviewed
    # Git revision or externally authenticated adapter, never from a self-reported hash.
    lock = parse(file_bytes(ROOT / LOCK))
    encoded = file_bytes(ROOT / INDEX)
    require(sha(encoded) == lock['index_sha256'], 'projection drift')
    idx = parse(encoded)
    fields = {'library','version','schema_version','tool_version','mapping_version',
              'archive_sha256','knowledge_sha256'}
    require(set(lock) == fields | {'index_sha256','groups','rules'}
            and set(idx) == fields | {'groups','rules','topics','capabilities','consumers'}
            and all(idx[k] == lock[k] for k in fields), 'binding drift')
    require(idx['library'] == LIBRARY and idx['tool_version'] == TOOL
            and type(idx['schema_version']) is int and idx['schema_version'] == 1
            and re.fullmatch(r'2\.\d+\.\d+', idx['version'])
            and re.fullmatch(r'1\.\d+\.\d+', idx['mapping_version'])
            and all(re.fullmatch('[0-9a-f]{64}', idx[k]) for k in
                    ('archive_sha256','knowledge_sha256')), 'incompatible release')
    require(all(idx[k] and type(lock[k]) is int and len(idx[k]) == lock[k]
                for k in ('groups','rules')), 'catalog coverage')
    return idx


def __getattr__(key):
    if key == 'TOPICS':  # Existing adapters use this list to build their CLI.
        return read_index()['topics']
    raise AttributeError(key)


def validate_mapping(index, lookup):
    topics, rules = index['topics'], index['rules']
    require(index['capabilities'] and set(ROUTES) <= topics.keys()
            and rules['K09.R02']['level'] == 'mandatory', 'missing core coverage')
    for ids in topics.values():
        references(ids, rules)
    require({r for ids in topics.values() for r in ids} == set(rules), 'orphan rule')
    require(set(index['groups']) == {x['group'] for x in rules.values()}, 'orphan group')
    for r,v in rules.items():
        references(v['cases'], lookup)
        require(set(v) == {'group','level','goal','cases','check'}
                and re.fullmatch(r'K[0-9]{2,}\.R[0-9]{2,}', r)
                and v['level'] in ('mandatory','conditional','advisory')
                and isinstance(v['goal'], str) and v['goal'].strip()
                and re.fullmatch(r.split('.')[0]+r'\.T[0-9]{2,}', v['check']), 'invalid mapping')
    for path, labels in index['consumers'].items():
        check_path(path)
        references(labels, topics)
    controls = {}
    for name,cap in index['capabilities'].items():
        require(set(cap) == {'paths','aliases','topics','symbols','rules','cases'}, 'capability shape')
        references(cap['paths'] + cap['aliases'])
        for path in cap['paths'] + cap['aliases']:
            check_path(path)
        references(cap['topics'], topics)
        references(cap['symbols'])
        references(cap['rules'], {r for tag in cap['topics'] for r in topics[tag]})
        references(cap['cases'], lookup)
        require(len(cap['rules']) == len(cap['cases']), 'capability target count')
        for r,c in zip(cap['rules'], cap['cases']):
            require(c in rules[r]['cases'] and rules[r]['level'] != 'advisory'
                    and controls.setdefault(r,c) == c, 'incompatible capability target')


def catalog(matrix, kb=None):
    index = read_index()
    cases = parse(matrix)['cases']
    lookup = {c['id']: c for c in cases}
    require(len(lookup) == len(cases), 'duplicate matrix ID')
    validate_mapping(index, lookup)
    book = None
    if kb:
        raw = file_bytes(Path(kb))
        require(sha(raw) == index['archive_sha256'], 'wrong KB package')
        with ZipFile(BytesIO(raw)) as z:
            require(len(z.namelist()) == len(set(z.namelist())), 'duplicate member')
            data = z.read('knowledge.json')
        require(sha(data) == index['knowledge_sha256'], 'wrong KB source')
        book = parse(data)
        require(book['release_id'] == index['version'] and book['library_id'] == index['library']
                and type(book['schema_version']) is int and book['schema_version'] == index['schema_version']
                and set(index['rules']) <= set(book['branches']), 'wrong KB binding')
        for r, v in index['rules'].items():
            require(index['groups'][v['group']].endswith(book['groups'][v['group']]['question']+'？')
                    and r in book['groups'][v['group']]['conditions'] and
                    v['check'] in book['branches'][r]['check_ids'] and
                    v['check'] in book['checks'], 'incompatible KB mapping')
    return index, lookup, book


def path_capabilities(path, index):
    return {k for k,cap in index['capabilities'].items()
            if path in cap['paths'] or path in cap['aliases']}


def match(path, index=None):
    check_path(path)
    index = index or read_index()
    if path in POLICY:
        return {'control', 'test'}, False
    low = path.lower()
    hits = set(index['consumers'].get(path, ()))
    for cap in path_capabilities(path,index):
        hits.update(index['capabilities'][cap]['topics'])
    if not hits and (low.endswith(('.md', '.rst')) or low in ('license','notice')):
        return set(), False
    declared = bool(hits)
    hits.update(tag for tag, expr in ROUTES.items() if re.search(expr, low))
    if low.startswith('crates/ptds-core/'):
        hits.add('compute')
    if low.startswith('tools/') and low.endswith('.py'):
        hits.add('control')
    # A generic UI or storage directory is not a business classification for new files.
    generic = (not declared and low.endswith(('.ts','.tsx','.js','.rs','.sql'))
               and (low.startswith('desktop/src/') and hits == {'ui'}
                    or low.startswith('crates/ptds-sqlite/src/') and hits == {'database'}))
    return hits, not hits or generic


def classify(paths, topics, symbols, index, capabilities=(), symbol_caps=()):
    reasons, unknown, origins = {}, [], {}
    for path in sorted(set(paths)):
        hits, unclassified = match(path, index)
        if unclassified:
            unknown.append(path)
        for t in hits:
            reasons.setdefault(t, []).append(path)
        for cap in path_capabilities(path,index):
            origins.setdefault(cap, []).append(path)
    for source, labels in [('declared', capabilities), ('changed_symbol', symbol_caps)]:
        for name in sorted(set(labels)):
            require(name in index['capabilities'], 'unknown capability')
            origins.setdefault(name, []).append(source)
    for name in sorted(origins):
        for topic in index['capabilities'][name]['topics']:
            reasons.setdefault(topic, []).append('capability/' + name)
    for source, tags in [('declared', topics), ('changed_symbol', symbols)]:
        for t in sorted(set(tags)):
            require(t in index['topics'], 'unknown topic')
            reasons.setdefault(t, []).append(source)
    ids = {r for t in reasons for r in index['topics'][t]}
    if reasons or unknown:
        ids.add('K09.R02')
    return sorted(ids), reasons, unknown, origins


def route(paths, topics=(), symbols=(), capabilities=()):
    return classify(paths, topics, symbols, read_index(), capabilities)[:3]


def registered_paths(index):
    return set(index['consumers']) | {p for cap in index['capabilities'].values() for p in cap['paths']}


def audit_paths(index, tracked):
    missing = sorted(registered_paths(index) - set(tracked))
    require(not missing, 'missing registered path: ' + ', '.join(missing))
    return dict(status='REFERENCES_VALID', paths=len(registered_paths(index)),
                version=index['version'], authorization=False, product_accepted=False)


def plan(base, head, paths, topics, symbols, idx, cases, matrix, capabilities=(), symbol_caps=()):
    ids, reasons, unknown, origins = classify(paths, topics, symbols, idx, capabilities, symbol_caps)
    controls = {}
    for name in sorted(origins):
        cap = idx['capabilities'][name]
        controls.update(zip(cap['rules'],cap['cases']))
    rules = {i:idx['rules'][i] for i in ids}
    needed = {i:v for i,v in rules.items() if v['level']!='advisory'}
    payload = dict(version=idx['version'], archive_sha256=idx['archive_sha256'], base=base, head=head,
                   schema_version=idx['schema_version'], tool_version=TOOL,
                   mapping_version=idx['mapping_version'], knowledge_sha256=idx['knowledge_sha256'],
                   index_sha256=sha(file_bytes(ROOT / INDEX)), matrix_sha256=sha(matrix),
                   tool_sha256=sha(file_bytes(Path(__file__))), paths=sorted(set(paths)),
                   capabilities=origins, target_cases=controls, reasons=reasons, unmapped=unknown, rules=rules)
    return dict(payload, plan_sha256=sha(canonical(payload)), required=sorted(needed),
                cases={x:cases[x]['title'] for x in sorted({c for v in rules.values() for c in v['cases']})},
                directory=idx['groups'], available_topics=sorted(idx['topics']),
                available_capabilities=sorted(idx['capabilities']),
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
        if rid in p['target_cases']:
            require(row['case'] == p['target_cases'][rid] and row['disposition'] == 'tested',
                    'missing capability assertion '+rid)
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
    if args.action=='audit':
        require(not args.id and not args.path and not args.topic and not args.capability, 'audit scope is fixed')
        out = audit_paths(idx, names(git('ls-files','-z')))
    elif args.action=='get':
        key = args.id or ''
        require(key in idx['rules'] or key in idx['groups'], 'use a qualified rule or group')
        rules = {r:v for r,v in idx['rules'].items() if r==key or v['group']==key}
        out = dict(version=idx['version'], rules=rules, authorization=False, product_accepted=False,
                   mapping_version=idx['mapping_version'], tool_version=TOOL,
                   schema_version=idx['schema_version'], knowledge_sha256=idx['knowledge_sha256'],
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
                require(file_bytes(ROOT / n)==git('show',head+':'+n),'policy file drift')
            require(git('show',head+':'+MATRIX)==matrix, 'matrix differs from inspected head')
        changed = paths_for(base,head)
        paths = set(args.path) | changed
        if head:
            moved = (registered_paths(idx) & paths) - names(git('ls-tree','-r','--name-only','-z',head))
            require(not moved, 'registered path removed, update the mapping')
        symbols, symbol_caps = changed_symbols(base,head,idx)
        out = plan(base,head,paths,args.topic,symbols,idx,cases,matrix,args.capability,symbol_caps)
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
    if args.head and args.action in ('plan','verify'):
        require(revision('HEAD')==head and not paths_for(head,None),'checkout changed during review')
    return out

def main():
    cli=argparse.ArgumentParser(description=__doc__)
    cli.add_argument('action',choices=['plan','get','verify','audit'])
    cli.add_argument('id',nargs='?')
    cli.add_argument('--path',action='append',default=[])
    cli.add_argument('--topic',action='append',default=[])
    cli.add_argument('--capability',action='append',default=[])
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
