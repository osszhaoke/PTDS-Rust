"""Copy the official sparse index and the verified journey archives to a new Cargo home."""
import argparse
import hashlib
import json
from pathlib import Path
import shutil
import tomllib

def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()

def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("source", type=Path)
    cli.add_argument("seeded_cargo_home", type=Path)
    cli.add_argument("new_cargo_home", type=Path)
    args = cli.parse_args()
    registry = json.loads(Path(__file__).with_name("registry-live-oura.json").read_bytes())
    lock = args.source / "Cargo.lock"
    if digest(lock) != registry["cargo_lock_sha256"]:
        raise SystemExit("wrong Cargo.lock")
    checksums = {(p["name"], p["version"]): p["checksum"]
                 for p in tomllib.loads(lock.read_text())["package"] if "checksum" in p}
    registry_name = "index.crates.io-1949cf8c6b5b557f"
    origin = args.seeded_cargo_home / "registry"
    index = origin / "index" / registry_name
    if json.loads((index / "config.json").read_bytes())["dl"] != "https://static.crates.io/crates":
        raise SystemExit("expected the official crates.io sparse index")
    archives = []
    supplement = json.loads(Path(__file__).with_name("cargo-prefetch.json").read_bytes())
    if supplement["cargo_lock_sha256"] != registry["cargo_lock_sha256"]:
        raise SystemExit("supplement lock differs")
    for row in registry["packages"] + supplement["packages"]:
        name, version, sha = row["name"], row["version"], row["sha256"]
        archive = origin / "cache" / registry_name / f"{name}-{version}.crate"
        if (checksums.get((name, version)) != sha or archive.stat().st_size != row["bytes"]
                or digest(archive) != sha):
            raise SystemExit(f"archive or lock checksum differs: {name} {version}")
        record_file = index / ".cache" / row["index_url"].removeprefix("https://index.crates.io/")
        records = (json.loads(part) for part in record_file.read_bytes().split(b"\0") if part.startswith(b"{"))
        if not any(rec["name"] == name and rec["vers"] == version and rec["cksum"] == sha for rec in records):
            raise SystemExit(f"missing exact sparse record: {name} {version}")
        archives.append(archive)
    args.new_cargo_home.mkdir(mode=0o700, exist_ok=False)
    target = args.new_cargo_home / "registry"
    dest = target / "index" / registry_name
    dest.mkdir(parents=True)
    shutil.copy2(index / "config.json", dest / "config.json")
    # Resolution of the workspace lock also consults sparse records for other targets.
    shutil.copytree(index / ".cache", dest / ".cache")
    cache = target / "cache" / registry_name
    cache.mkdir(parents=True)
    for archive in archives:
        shutil.copy2(archive, cache / archive.name)
    print(f"{len(archives)} verified archives and the official sparse index copied to {args.new_cargo_home}")

if __name__ == "__main__":
    main()
