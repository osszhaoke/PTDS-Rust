"""Run the repository's existing Linux verification against only admitted cloud inputs."""
import argparse
import datetime
import hashlib
import json
import os
from pathlib import Path
import subprocess
from zoneinfo import ZoneInfo

parser = argparse.ArgumentParser()
parser.add_argument("source", type=Path)
parser.add_argument("registry", type=Path)
parser.add_argument("toolchain", type=Path)
parser.add_argument("output", type=Path)
parser.add_argument("evidence", type=Path)
args = parser.parse_args()
source, registry, toolchain, output, evidence = [p.resolve() for p in (args.source, args.registry, args.toolchain, args.output, args.evidence)]
output.mkdir(mode=0o700)
evidence.mkdir(mode=0o700)
root = output / "synthetic/PTDS-Rust-R02-Oura-O3-Synthetic-Run-01/restore"
for p in [root / n for n in ("spaces","fixtures","exports","backups")]:
    p.mkdir(parents=True, mode=0o700)
(output/"home").mkdir(mode=0o700)
config=registry/"config.toml"
settings="[build]\njobs = 2\n[profile.dev]\ndebug = 0\nincremental = false\n[profile.test]\ndebug = 0\nincremental = false\n"
if config.exists():
    assert config.read_text()==settings
else:
    config.write_text(settings)
commit=subprocess.check_output(["git","-C",str(source),"rev-parse","HEAD"],text=True).strip()
tree=subprocess.check_output(["git","-C",str(source),"rev-parse","HEAD^{tree}"],text=True).strip()
now=lambda:datetime.datetime.now(ZoneInfo("Asia/Bangkok")).isoformat()
run={"commit":commit,"tree":tree,"start":now(),"empty_target":not (output/"accept/target").exists(),"commands":[]}
base=["bwrap","--die-with-parent","--new-session","--unshare-all","--cap-drop","ALL","--clearenv","--ro-bind","/usr","/usr","--symlink","usr/bin","/bin","--symlink","usr/sbin","/sbin","--symlink","usr/lib","/lib","--symlink","usr/lib64","/lib64","--dir","/etc"]
for n in ["alternatives","ld.so.cache","os-release"]:
    base.extend(["--ro-bind","/etc/"+n,"/etc/"+n])
base.extend(["--proc","/proc","--dev","/dev","--tmpfs","/tmp","--ro-bind",str(toolchain),"/toolchain","--ro-bind",str(source),"/input","--bind",str(output),"/out","--bind",str(registry),"/cargo","--chdir","/input"])
env={"PATH":"/toolchain/bin:/usr/bin:/bin","HOME":"/out/home","TMPDIR":"/tmp","LANG":"C.UTF-8","RUSTC":"/toolchain/bin/rustc","RUSTDOC":"/toolchain/bin/rustdoc","CARGO_HOME":"/cargo","CARGO_NET_OFFLINE":"true","CARGO_INCREMENTAL":"0","CARGO_TARGET_DIR":"/out/accept/target","PTDS_R02_SYNTHETIC_PARENT":"/out/synthetic","PTDS_O3_TEST_ROOT":"/out/synthetic/PTDS-Rust-R02-Oura-O3-Synthetic-Run-01/restore"}
for k,v in env.items():
    base.extend(["--setenv",k,v])
def execute(name,argv):
    path=evidence/(name+".log")
    start=now()
    with path.open("xb") as f:
        res=subprocess.run(base+["--"]+argv,stdout=f,stderr=subprocess.STDOUT)
    item=dict(name=name,argv=argv,exit=res.returncode,start=start,end=now(),sha256=hashlib.file_digest(path.open("rb"),"sha256").hexdigest())
    run["commands"].append(item)
    run["end"]=now()
    (evidence/"checks.json").write_text(json.dumps(run,indent=2)+"\n")
    if res.returncode:
        print(name,res.returncode,path.read_text(errors="replace")[-600:]);raise SystemExit(res.returncode)

(evidence/"isolation-argv.json").write_text(json.dumps(base,indent=2)+"\n")
execute("scope",["python3","-IB","-c","from pathlib import Path; assert not any(Path(p).exists() for p in ('/Users','/Volumes/TSF','/workspace','/root/.cargo')); print('No Mac home, TSF, workspace or inherited Cargo home mounted.')"])
execute("core-accept",["python3","-B","/input/tools/accept_linux.py","CW01","/out/accept","--cargo-home","/cargo"])
execute("isolated-restore",["cargo","test","--locked","--offline","-p","ptds-sqlite","--test","r02_oura_security","portable_backup_different_key_identity_and_restore_isolation","--","--exact","--test-threads=1"])
assert "1 passed" in (evidence/"isolated-restore.log").read_text()
print(json.dumps(run))
