#!/usr/bin/env python3
"""Bind the macOS preview builder to the reviewed Build30017 resource seed."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import stat
import subprocess
import sys
import zipfile

ROOT = Path(__file__).resolve().parents[1]
MANIFEST = ROOT / "docs/handoff/mac-seed-30017-members.json"
MANIFEST_SHA = "f9243751139a044bb40f235b4c670616bd8a626f7b994afd6c5c790ce8a44e40"
ZIP_SHA = "2c280746e88e6ccbebbd313157814bb275a7debd1ed9f7b0fd185e76bcf0ccfc"


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--seed-zip", type=Path, required=True)
    parser.add_argument("--seed-app", type=Path, required=True)
    parser.add_argument("--verify-only", action="store_true")
    parser.add_argument("builder_args", nargs=argparse.REMAINDER)
    args = parser.parse_args()
    extra = args.builder_args
    if extra[:1] == ["--"]:
        extra = extra[1:]
    if args.verify_only and extra:
        parser.error("verification takes no builder arguments")
    # The underlying argparse parser accepts abbreviated options.
    # Refuse every prefix of a managed option as well as its full spelling.
    managed = ("--seed-app", "--seed-members", "--seed-members-sha256", "--use-seed-identity")
    for value in extra:
        option = value.split("=", 1)[0]
        if option.startswith("--") and any(name.startswith(option) for name in managed):
            parser.error("seed arguments are managed")
    if digest(MANIFEST) != MANIFEST_SHA or digest(args.seed_zip) != ZIP_SHA:
        raise SystemExit("SEED_INPUT_DIGEST")
    seed = args.seed_app.resolve(strict=True)
    subprocess.run(["/usr/bin/codesign", "--verify", "--deep", "--strict", str(seed)], check=True)
    with zipfile.ZipFile(args.seed_zip) as archive:
        names = archive.namelist()
        for relative, row in json.loads(MANIFEST.read_bytes()).items():
            name = "PTDS Preview.app/" + relative
            source = seed / relative
            info = source.lstat()
            if (source.resolve() != source or not stat.S_ISREG(info.st_mode)
                    or stat.S_IMODE(info.st_mode) != row["mode"] or info.st_size != row["bytes"]
                    or names.count(name) != 1 or digest(source) != row["sha256"]
                    or hashlib.sha256(archive.read(name)).hexdigest() != row["sha256"]):
                raise SystemExit("SEED_RESOURCE_DRIFT")
        # Bind the extracted signing identity to this exact archived executable.
        executable = "Contents/MacOS/ptds-desktop"
        name = "PTDS Preview.app/" + executable
        if names.count(name) != 1 or hashlib.sha256(archive.read(name)).hexdigest() != digest(seed / executable):
            raise SystemExit("SEED_EXECUTABLE_DRIFT")
    binding = ["--seed-app", str(seed), "--seed-members", str(MANIFEST),
               "--seed-members-sha256", MANIFEST_SHA, "--use-seed-identity"]
    if args.verify_only:
        print(json.dumps({"seed_build": 30017, "verified_resources": 2, "builder_arguments": binding}))
        return
    builder = ROOT / "tools/build-preview-macos.py"
    os.execv(sys.executable, [sys.executable, str(builder), *binding, *extra])


if __name__ == "__main__":
    main()
