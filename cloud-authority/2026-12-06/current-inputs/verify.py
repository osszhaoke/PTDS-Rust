"""Check the recovered Cargo archives and generated web assets against this receipt."""
import argparse
import hashlib
import json
from pathlib import Path
import tomllib

def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("source", "cargo_home", "registry_table", "dist"):
        parser.add_argument(name, type=Path)
    args = parser.parse_args()
    here = Path(__file__).resolve().parent
    inputs = json.loads((here / "inputs.json").read_bytes())
    checks = json.loads((here / "checks.json").read_bytes())
    lock_path = args.source / "Cargo.lock"
    expected_lock = next(row["sha256"] for row in inputs["source_inputs"] if row["path"] == "Cargo.lock")
    if digest(lock_path) != expected_lock:
        raise SystemExit("wrong source Cargo.lock")
    if digest(args.registry_table) != inputs["public_dependency_receipts"]["files"]["core-registry.json"]:
        raise SystemExit("wrong registry receipt")
    lock = tomllib.loads(lock_path.read_text())["package"]
    checksums = {(row["name"], row["version"]): row["checksum"] for row in lock if "checksum" in row}
    table = json.loads(args.registry_table.read_bytes())["archives"]
    packages = args.cargo_home / "registry/cache"
    for row in table:
        matches = list(packages.glob("*/" + row["path"]))
        if len(matches) != 1:
            raise SystemExit("missing or ambiguous crate: " + row["path"])
        archive = matches[0]
        if (archive.stat().st_size != row["bytes"] or digest(archive) != row["sha256"]
                or checksums.get((row["name"], row["version"])) != row["sha256"]):
            raise SystemExit("crate does not match lock and receipt: " + row["path"])
    files = sorted((path for path in args.dist.rglob("*") if path.is_file()),
                   key=lambda path: path.relative_to(args.dist).as_posix())
    lines = [f"{digest(path)}  {path.relative_to(args.dist).as_posix()}\n" for path in files]
    collection = hashlib.sha256("".join(lines).encode("utf-8")).hexdigest()
    expected = checks["frontend"]["dist"]
    if (len(files), sum(path.stat().st_size for path in files), collection) != (
            expected["files"], expected["bytes"], expected["sha256"]):
        raise SystemExit("generated web assets differ in paths, sizes or bytes")
    print(f"{len(table)} archives match Cargo.lock; {len(files)} generated files match {collection}")

if __name__ == "__main__":
    main()
