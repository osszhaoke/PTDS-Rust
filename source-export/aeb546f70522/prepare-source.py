"""Stage exact Git blobs in private storage and examine the actual export before release."""
import datetime
import hashlib
import io
import json
import os
from pathlib import Path, PurePosixPath
import re
import subprocess
import sys
import tarfile

base = Path(__file__).resolve().parents[1]
repo = base / "source"
commit = subprocess.check_output(["git","-C",str(repo),"rev-parse",sys.argv[1]+"^{commit}"],text=True).strip()
private = base/"exports"/commit
private.mkdir(parents=True,mode=0o700,exist_ok=False)
os.umask(0o077)
staging = private/"source"
staging.mkdir(mode=0o700)
roots = [".gitattributes","Cargo.toml","Cargo.lock","rust-toolchain.toml","rustfmt.toml","LICENSE","NOTICE","THIRD_PARTY_NOTICES.md","README.md","examples","crates","desktop","resources","adapters","report-worker","hosts","licenses","reference/licenses","inputs/public-dependencies.json","tools/accept_linux.py","tools/collect-cargo-notices.py","tools/generate_codec.py","tools/package-connect-mac.py","tests/fixtures","verification/w1_test.rs","verification/cipher_keys.rs","verification/report_host_gate.rs"]
for packaging_input in ("tools/build-preview-macos.py", "docs/preview-quickstart.md"):
    if subprocess.check_output(["git", "-C", str(repo), "ls-tree", "--name-only", commit, "--", packaging_input]):
        roots.append(packaging_input)
tree = subprocess.check_output(["git","-C",str(repo),"ls-tree","-r","-z",commit,"--",*roots])
# Inspect export-ignore as Git applies it for the exact commit. Retained
# members below must still have the unchanged content of the selected blobs.
git_archive = subprocess.check_output(["git","-C",str(repo),"archive","--format=tar",commit,"--",*roots])
with tarfile.open(fileobj=io.BytesIO(git_archive)) as selection:
    selected_paths = {member.name for member in selection if member.isfile()}
excluded_paths = []
entries = []
findings = {}
def add(name,path):
    findings.setdefault(name,set()).add(path)
patterns = {
    "absolute_user_path": rb"(?i)(?:/Users/|/home/|[A-Z]:[\\/]Users[\\/])[A-Za-z0-9._-]+",
    "private_key_armor": rb"-----BEGIN (?:[A-Z ]+ )?PRIVATE KEY-----",
    "provider_token_format": rb"\b(?:gh[pousr]_[A-Za-z0-9]{30,}|github_pat_[A-Za-z0-9_]{28,}|AKIA[A-Z0-9]{16}|xox[baprs]-[A-Za-z0-9-]{20,}|sk-(?:proj-)?[A-Za-z0-9_-]{32,})\b",
    "credential_url": rb"\bhttps?://[^\s/<>:\"']{2,100}:[^\s@/<>\"']{4,100}@",
    "jwt_shape": rb"\beyJ[A-Za-z0-9_-]{9,}\.[A-Za-z0-9_-]{12,}\.[A-Za-z0-9_-]{20,}",
    "literal_secret_field": rb'''(?i)["'](?:access_token|refresh_token|client_secret|password|api_key)["']\s*:\s*["'][^"'\r\n]{4,}["']''',
    "email_literal": rb"(?i)(?<![\w.])[A-Z0-9._%+-]+@[A-Z0-9.-]+\.[A-Z]{2,}(?![\w.])",
}
compiled = {k:re.compile(v) for k,v in patterns.items()}
for item in tree.split(b"\0"):
    if not item: continue
    header,raw = item.split(b"\t",1)
    mode,kind,obj = header.decode().split()
    path=raw.decode()
    rel=PurePosixPath(path)
    if kind!="blob" or mode not in ["100644","100755"] or rel.is_absolute() or ".." in rel.parts:
        raise ValueError("Unadmitted export item: "+path)
    if path not in selected_paths:
        excluded_paths.append(path)
        continue
    data = subprocess.check_output(["git","-C",str(repo),"cat-file","blob",obj])
    dst=staging/rel
    dst.parent.mkdir(parents=True,exist_ok=True)
    dst.write_bytes(data)
    dst.chmod(0o700 if mode=="100755" else 0o600)
    actual=dst.read_bytes()
    if hashlib.sha1(b"blob "+str(len(actual)).encode()+b"\0"+actual).hexdigest()!=obj:raise ValueError("Blob mismatch")
    entries.append({"path":path,"mode":mode,"git_blob":obj,"bytes":len(actual),"sha256":hashlib.sha256(actual).hexdigest()})
    if re.search(r"(?:^|/)(?:\.env(?:\..*)?|id_(?:rsa|ed25519)|credentials(?:\.json)?|\.netrc|\.git-credentials)$|\.(?:db|sqlite3?|keychain(?:-db)?|p12|pfx|jks|vault)(?:-(?:wal|shm))?$",path,re.I):add("restricted_filename",path)
    if actual.startswith(b"SQLite format 3\x00") or actual[:4] in [b'\x37\x7f\x06\x82',b'\x37\x7f\x06\x83']:add("database_signature",path)
    for k,pattern in compiled.items():
        if pattern.search(actual):add(k,path)
    if actual.startswith((b"%PDF",b"\x89PNG")):add("media_provenance",path)
assert {row["path"] for row in entries} == selected_paths
body=json.dumps(entries,separators=(",",":"),ensure_ascii=False).encode()
(private/"manifest.json").write_bytes(body+b"\n")
archive=private/"private-source.tar"
when=int(subprocess.check_output(["git","-C",str(repo),"show","-s","--format=%ct",commit]))
with tarfile.open(archive,"w",format=tarfile.PAX_FORMAT) as tf:
    for f in entries:
        p=f['path'];i=tarfile.TarInfo('ptds-'+commit[:12]+'/'+p);i.size=f['bytes'];i.mode=int(f['mode'][-3:],8);i.mtime=when
        with (staging/p).open("rb") as data:tf.addfile(i,data)
review={"source_commit":commit,"source_tree":subprocess.check_output(["git","-C",str(repo),"rev-parse",commit+"^{tree}"],text=True).strip(),"utc":datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="seconds"),"tracked_file_count":len(entries),"file_bytes":sum(f["bytes"] for f in entries),"manifest_sha256":hashlib.sha256((private/"manifest.json").read_bytes()).hexdigest(),"archive_sha256":hashlib.sha256(archive.read_bytes()).hexdigest(),"archive_bytes":archive.stat().st_size,"selection":roots,"export_exclusions":sorted(excluded_paths),"findings":{k:sorted(v) for k,v in sorted(findings.items())},"checked_classes":list(compiled)+["restricted_filename","database_signature","media_provenance"],"use":"PRIVATE_INTERNAL_ONLY_PENDING_RELEASE_REVIEW"}
(private/"preflight.json").write_text(json.dumps(review,indent=2)+"\n")
print(commit,len(entries),review["archive_sha256"],{k:len(v) for k,v in sorted(findings.items())})
