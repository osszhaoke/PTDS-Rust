"""Check current navigation in the supplied checkout, retaining the historical references as archives."""
from collections import deque
from hashlib import sha256
from pathlib import Path
from urllib.parse import unquote, urlsplit
import argparse
import json
import re
import subprocess
import unicodedata

parser = argparse.ArgumentParser()
parser.add_argument("checkout", type=Path)
parser.add_argument("receipt", type=Path)
args = parser.parse_args()
root = args.checkout.resolve()
queue = deque(["README.md", "AGENTS.md", "CLAUDE.md"])
seen = set()
entries, archived, errors, web = [], [], [], set()
archived_targets=[]
pattern = re.compile(r'(?<!!)\[[^\]\n]+\]\(([^)\n]+)\)')
def anchor(path, part):
    if not part:
        return True
    lines = path.read_text().splitlines()
    if re.fullmatch(r'L\d+',part):
        return 0 < int(part[1:]) <= len(lines)
    if any(f'id="{part}"' in s or f"name=\"{part}\"" in s for s in lines):
        return True
    for s in lines:
        if not s.startswith("#"): continue
        s=s.lstrip("#").strip().lower()
        slug="".join(c for c in s if c in "-_ " or (c.isalnum() or unicodedata.category(c).startswith("M"))).replace(" ","-")
        if slug==part: return True
    return False
while queue:
    name=queue.popleft()
    if name in seen: continue
    seen.add(name)
    md=root/name
    for target in pattern.findall(md.read_text()):
        u=urlsplit(target)
        if u.scheme:
            web.add(target)
            continue
        part=unquote(u.path)
        if name.startswith('reference/local/') and part.startswith('/Users/') and '/PTDS-Rust-Auditor/' in part:
            archived_targets.append([name,target,'Original Auditor / '+part.split('/PTDS-Rust-Auditor/',1)[1]]);continue
        path=(md.parent/part).resolve() if part else md
        if not path.is_relative_to(root) or not path.exists():
            if name.startswith('reference/local/') and path.is_relative_to(root/'reference/local'):
                relative=path.relative_to(root/'reference/local').as_posix()
                if relative in {'docs/governance/LEGACY_INHERITANCE.md','docs/governance/QUALITY_TOOLS.md'} and (root/relative).is_file():
                    archived_targets.append([name,target,'Original Local relative path; current Git copy: '+relative]);continue
                allowed=relative.startswith(('delivery/r02-m1-oura-end-to-end-20261115-r01/','.ai-context/')) or relative in {'ACCEPTANCE_MATRIX.md','tests/acceptance-cases.json','docs/decisions/R01_IMPLEMENTATION_PROPOSAL.md','docs/contracts/R02_OURA_CONTRACT.md'}
                if allowed:
                    archived_targets.append([name,target,'Local / 000-PTDS-Rust.04 / '+relative]);continue
            errors.append([name,target,"unresolved"]);continue
        rel=path.relative_to(root).as_posix()
        if u.fragment and not anchor(path,unquote(u.fragment)):errors.append([name,target,"missing fragment"])
        entries.append([name,target])
        if rel in {"reference/local/CORE_CONTRACT.md","reference/local/docs/handoff/WRITER_GOVERNANCE_PROMPT.md"}:
            archived.append(rel)
        if path.is_file() and path.suffix==".md":
            queue.append(rel)
def git(*argv):
    return subprocess.check_output(["git","-C",str(root),*argv],text=True).strip()
private_blobs=[]
for target in sorted(web):
    m=re.match(r'https://github.com/osszhaoke/PTDS-Rust/blob/([0-9a-f]{40})/([^#]+)',target)
    if m:
        key=m[1]+":"+unquote(m[2])
        if subprocess.run(["git","-C",str(root),"cat-file","-e",key],capture_output=True).returncode:errors.append(["private Git",key,"missing object"])
        else:private_blobs.append(key)
old=git("show","c1df2baf9dbbe8dba489c3c95b4b45f103b75474:AGENTS.md")
old_links=pattern.findall(old);old_missing=[]
for t in old_links:
    path=unquote(urlsplit(t).path)
    if subprocess.run(["git","-C",str(root),"cat-file","-e","c1df2baf9dbbe8dba489c3c95b4b45f103b75474:"+path],capture_output=True).returncode: old_missing.append(t)
decision=root/"docs/governance/OWNER_CLOUD_AUTHORITY_22H_ADDENDUM_20261205.md"
if sha256(decision.read_bytes()).hexdigest()!="ec6336e257660f5b28f270f5c5b9b3c8c9d3029d98e4f20cce6410f3d2dec00a":errors.append(["decision","sha256","incorrect"])
d=dict(head=git("rev-parse","HEAD"),working_index_tree=git("write-tree"),original_agents_links=len(old_links),original_missing=old_missing,current_agents_links=len(pattern.findall((root/"AGENTS.md").read_text())),markdown_files=sorted(seen),relative_links_checked=len(entries),private_blob_targets=private_blobs,external_urls=sorted(web),archive_mirrors=sorted(set(archived)),historical_targets=archived_targets,errors=errors)
args.receipt.write_text(json.dumps(d,indent=2,ensure_ascii=False)+"\n")
print('located historical references',len(archived_targets));print(json.dumps({k:d[k] for k in ("current_agents_links","relative_links_checked","archive_mirrors","errors")},ensure_ascii=False))
raise SystemExit(bool(errors))
