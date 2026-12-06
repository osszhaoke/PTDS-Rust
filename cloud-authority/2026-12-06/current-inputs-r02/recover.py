"""Recover the fixed engineering inputs for the Linux Store and frontend journey."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("destination", type=Path, help="a new working directory")
    dest = parser.parse_args().destination.resolve()
    manifest = json.loads(Path(__file__).with_name("inputs.json").read_text())
    dest.mkdir(mode=0o700, parents=False, exist_ok=False)
    env = {**os.environ, "GIT_CONFIG_NOSYSTEM": "1", "GIT_CONFIG_GLOBAL": os.devnull,
           "GIT_TERMINAL_PROMPT": "0"}

    def git(*args, stdin=None):
        return subprocess.run(["git", "-c", "credential.helper=", "-C", str(dest), *args],
                              env=env, input=stdin, text=True, stdout=subprocess.PIPE,
                              check=True).stdout.strip()

    git("init", "--quiet")
    git("remote", "add", "origin", manifest["repository"])
    git("config", "remote.origin.promisor", "true")
    git("config", "remote.origin.partialclonefilter", "blob:none")
    rows = manifest["source_inputs"]
    patterns = ["/" + row["path"] + ("/" if row["kind"] == "tree" else "") for row in rows]
    git("sparse-checkout", "set", "--no-cone", "--stdin", stdin="\n".join(patterns) + "\n")
    git("fetch", "--no-tags", "--depth=1", "--filter=blob:none", "origin", manifest["commit"])
    if (git("rev-parse", "FETCH_HEAD"), git("rev-parse", "FETCH_HEAD^{tree}")) != (manifest["commit"], manifest["tree"]):
        raise SystemExit("candidate commit or tree differs")
    git("checkout", "--quiet", "--detach", "FETCH_HEAD")
    for row in rows:
        path = row["path"]
        if git("rev-parse", "HEAD:" + path) != row["git_oid"]:
            raise SystemExit("Git object differs: " + path)
        obj = dest / path
        if row["kind"] == "blob":
            content = obj.read_bytes()
            if len(content) != row["bytes"] or hashlib.sha256(content).hexdigest() != row["sha256"]:
                raise SystemExit("input bytes differ: " + path)
        elif not obj.is_dir():
            raise SystemExit("missing input directory: " + path)
    present = [line[2:] for line in git("ls-files", "-t").splitlines() if line.startswith("H ")]
    wanted = set()
    for row in rows:
        if row["kind"] == "tree":
            wanted.update(git("ls-tree", "-r", "--name-only", "HEAD", "--", row["path"]).splitlines())
        else:
            wanted.add(row["path"])
    if set(present) != wanted or git("status", "--porcelain"):
        raise SystemExit("checkout differs from the input list")
    size = sum((dest / path).stat().st_size for path in present)
    if (len(present), size) != (manifest["source_projection_files"], manifest["source_projection_bytes"]):
        raise SystemExit("source projection count or size differs")
    print(f'{manifest["commit"]} {manifest["tree"]} {len(present)} source files, {size} bytes')

if __name__ == "__main__":
    main()
