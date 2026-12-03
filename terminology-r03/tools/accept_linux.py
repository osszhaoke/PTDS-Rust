"""After approved private intake, test the restored core on Linux in an isolated synthetic work directory."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import shutil
import subprocess
import sys

def main():
    parser=argparse.ArgumentParser()
    parser.add_argument("role",choices=["CW01","TW02"])
    parser.add_argument("output",type=Path)
    parser.add_argument("--cargo-home",type=Path,required=True)
    args=parser.parse_args()
    if platform.system()!="Linux" or platform.machine()!="x86_64":
        parser.error("The receiver acceptance requires real x86_64 Linux.")
    checkout=Path(__file__).resolve().parents[1]
    root=checkout/"workspace" if args.role=="TW02" else checkout
    output=args.output.resolve()
    if output.exists() or output.is_relative_to(checkout):
        parser.error("Provide a new empty work directory outside the checkout.")
    if not args.cargo_home.is_dir():parser.error("An authorized seeded Cargo registry is required.")
    output.mkdir(mode=0o700,parents=True)
    source=output/"work"
    source.mkdir()
    for name in ("Cargo.toml","Cargo.lock","rust-toolchain.toml","crates","desktop","resources","tests","adapters","report-worker"):
        src=root/name
        if src.is_dir():shutil.copytree(src,source/name)
        elif src.is_file():shutil.copyfile(src,source/name)
    records=[]
    env={k:os.environ[k] for k in ("PATH","LANG","RUSTC","RUSTDOC","RUSTUP_HOME","RUSTUP_TOOLCHAIN","CC","CXX","AR") if k in os.environ}
    for name in ("home","tmp","target","evidence","node"):(output/name).mkdir(mode=0o700)
    env.update(HOME=str(output/"home"),TMPDIR=str(output/"tmp"),CARGO_TARGET_DIR=str(output/"target"),
        CARGO_HOME=str(args.cargo_home.resolve()),CARGO_NET_OFFLINE="true",CARGO_INCREMENTAL="0",RUSTUP_AUTO_INSTALL="0")
    def run(name,argv,expected=0,extra=None):
        log=output/(name+".log")
        with log.open("xb") as dst:
            result=subprocess.run(argv,cwd=source,env={**env,**(extra or {})},stdout=dst,stderr=subprocess.STDOUT)
        record={"name":name,"argv":list(map(str,argv)),"exit":result.returncode,"expected":expected,"log_sha256":hashlib.sha256(log.read_bytes()).hexdigest()}
        records.append(record);(output/"commands.json").write_text(json.dumps(records,indent=2)+"\n")
        if result.returncode!=expected:raise RuntimeError(name+" failed; inspect the retained log.")
        return log.read_text(errors="replace")
    for binary in ("rustc","cargo"):
        if not run(binary,[binary,"--version"]).startswith(binary+" 1.99.1 "):
            raise RuntimeError("Incorrect pinned toolchain.")
    run("term-tests",["cargo","test","--locked","--offline","-p","ptds-medical-contract","-p","ptds-medical-normalization"])
    if args.role=="TW02":return
    run("core-build",["cargo","build","--locked","--offline","-p","ptds-core","-p","ptds-app","-p","ptds-sqlite","-p","ptds-medical-rules","-p","ptds-cli","--features","ptds-cli/storage"])
    cipher=run("cipher-transaction",["cargo","test","--locked","--offline","-p","ptds-sqlite","--test","medical_p0_adoption","deferred_failure_is_atomic_and_original_evidence_reopens_by_request","--","--exact"])
    if "1 passed" not in cipher:raise RuntimeError("SQLCipher transaction test did not execute.")
    # Instrument only the isolated build copy. The formally received file hashes stay intact.
    sqlite=source/"crates/ptds-sqlite"
    shutil.copyfile(root/"verification/w1_test.rs",sqlite/"w1_test.rs")
    with (sqlite/"src/eight_sleep.rs").open("ab") as dst:dst.write(b'\n#[cfg(feature="w1-author-observer")]\npub mod w1_dec01 { include!(concat!(env!("CARGO_MANIFEST_DIR"),"/w1_test.rs")); }\n')
    manifest=sqlite/"Cargo.toml"
    text=manifest.read_text()
    if text.count("[features]")!=1:raise ValueError("Unexpected SQLite manifest.")
    manifest.write_text(text.replace("[features]",'[features]\nw1-author-observer = ["rusqlite/functions"]')+'\n[[test]]\nname="w1_observer"\npath="tests/w1_observer.rs"\n')
    (sqlite/"tests/w1_observer.rs").write_text("#[test]\nfn scenario(){ptds_sqlite::eight_sleep::w1_dec01::run_stage();}\n")
    node=output/"node"
    for name in ("spaces","exports","backups","fixtures"):(node/name).mkdir(mode=0o700)
    signed=json.loads((source/"tests/fixtures/connect/oura-health-7d-v1.json").read_bytes())["signed"]
    (node/"fixtures/release.json").write_text(signed["base_file"])
    (node/"fixtures/public-key.txt").write_text(signed["public_key"])
    env.update(PTDS_TEST_ROOT=str(node),PTDS_CONNECT_TEST_ROOT=str(node),PTDS_W1_EVIDENCE=str(output/"evidence"))
    compile_log=run("observer-build",["cargo","test","--offline","--locked","-p","ptds-sqlite","--features","w1-author-observer","--test","w1_observer","--no-run","--message-format=json"])
    bins=[]
    for line in compile_log.splitlines():
        if not line.startswith("{"):continue
        item=json.loads(line)
        if item.get("reason")=="compiler-artifact" and item.get("executable") and item["target"]["name"]=="w1_observer":bins.append(item["executable"])
    if len(bins)!=1:raise RuntimeError("Missing exact compiled W1 observer.")
    for name in ("six","interrupt","recover","replay","last-open","bare-write","bare-later","bare-read","alias-write","alias-reopen","scope-write","scope-reopen"):
        expected=73 if name=="interrupt" else 0
        result=run("w1-"+name,[bins[0],"--exact","scenario","--nocapture","--test-threads=1"],expected,{"PTDS_W1_STAGE":name})
        if expected==0 and "1 passed" not in result:raise RuntimeError("Named test did not run: "+name)
        if json.loads((output/"evidence"/(name+".json")).read_bytes())["stage"]!=name:raise RuntimeError("Stage receipt mismatch.")
if __name__=="__main__":
    main()
