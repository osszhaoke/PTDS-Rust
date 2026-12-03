"""Collect original notice texts for the exact packages in a successful Cargo build."""
import argparse
import hashlib
import json
from pathlib import Path, PurePosixPath
import re
import tarfile
import tomllib


def digest(data):
    return hashlib.sha256(data).hexdigest()


def built_packages(log, binary):
    packages = set()
    artifact = False
    finished = False
    for line in log.read_text().splitlines():
        if not line.startswith("{"):
            continue
        msg = json.loads(line)
        if msg["reason"] == "build-finished":
            finished = msg["success"]
        if msg["reason"] != "compiler-artifact":
            continue
        package_id = msg["package_id"]
        if package_id.startswith("registry+https://github.com/rust-lang/crates.io-index#"):
            name, version = package_id.rsplit("#", 1)[1].split("@")
            packages.add((name, version))
        elif not package_id.startswith("path+file:"):
            raise ValueError("Unreviewed package source in build")
        elif msg.get("executable") and msg["target"]["name"] == binary:
            artifact = True
    if not finished or not artifact or not packages:
        raise ValueError("A successful build of the named executable is required")
    return packages


def collect(cache, output, name, version, checksum):
    label = f"{name}-{version}"
    archive = cache / (label + ".crate")
    if digest(archive.read_bytes()) != checksum:
        raise ValueError(f"Archive checksum mismatch for {label}")
    texts = {}
    with tarfile.open(archive, "r:gz") as crate:
        manifest = crate.extractfile(label + "/Cargo.toml")
        package = tomllib.loads(manifest.read().decode())["package"]
        if (package["name"], package["version"]) != (name, version):
            raise ValueError(f"Archive identity mismatch for {label}")
        declared = package.get("license-file")
        for member in crate:
            path = PurePosixPath(member.name)
            if path.is_absolute() or ".." in path.parts or path.parts[0] != label:
                raise ValueError(f"Invalid archive member in {label}")
            relative = path.relative_to(label)
            notice = re.match(r"^(?:licen[cs]es?|unlicense|copying|copyright|notices?|third[-_ ]party[-_ ]notices?)(?:$|[-_. ])", path.name, re.I)
            if not member.isfile() or not (notice or str(relative) == declared or any(p.lower() == "licenses" for p in relative.parts[:-1])):
                continue
            data = crate.extractfile(member).read()
            target = output / path
            target.parent.mkdir(parents=True, exist_ok=True)
            with target.open("xb") as dst:
                dst.write(data)
            texts[str(relative)] = digest(data)
    missing = not texts or bool(declared and str(PurePosixPath(declared)) not in texts)
    return {"name": name, "version": version, "archive_sha256": checksum,
            "license": package.get("license"), "license_file": declared,
            "texts": texts, "review_required": missing}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("build_log", type=Path)
    parser.add_argument("--binary", required=True)
    parser.add_argument("--cache", required=True, type=Path, help="Exact registry archive directory")
    parser.add_argument("--output", required=True, type=Path, help="New directory")
    args = parser.parse_args()
    lock = Path(__file__).resolve().parents[1] / "Cargo.lock"
    checksums = {(p["name"], p["version"]): p["checksum"]
                 for p in tomllib.loads(lock.read_text())["package"] if "checksum" in p}
    packages = built_packages(args.build_log, args.binary)
    args.output.mkdir(mode=0o700, parents=True, exist_ok=False)
    results = [collect(args.cache, args.output, n, v, checksums[n, v]) for n, v in sorted(packages)]
    index = {"binary": args.binary, "lock_sha256": digest(lock.read_bytes()),
             "log_sha256": digest(args.build_log.read_bytes()), "packages": results}
    (args.output / "index.json").write_text(json.dumps(index, indent=2) + "\n")
    review = sum(p["review_required"] for p in results)
    print(f"{len(results)} registry packages, {review} require manual notice review")
    return int(bool(review))


if __name__ == "__main__":
    raise SystemExit(main())
