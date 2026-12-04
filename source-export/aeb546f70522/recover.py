"""Restore or verify the private R02 source tar using a local authorized Git object store."""
import argparse
import hashlib
import io
import json
import os
from pathlib import Path, PurePosixPath
import subprocess
import tarfile
import tempfile


COMMIT = "aeb546f7052262a96066c65ddcb728e0a9063718"
TREE = "11f41803a27b882119c1e7e85a7808f71b5adb8e"
MANIFEST_SHA256 = "8f6ae2d3f71be1f5cc710f75e7f16fdc21778fa78745e8f41b98250aae943e3f"
TAR_SHA256 = "82cb1253864c3bcdb861b14abff753876fce2881f4110d99cfd56cfa15a4fb85"
TAR_BYTES = 5877760
PREFIX = "ptds-" + COMMIT[:12] + "/"


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


def sha(data):
    return hashlib.sha256(data).hexdigest()


def git(repo, *args, data=None):
    env = dict(os.environ, GIT_NO_LAZY_FETCH="1", GIT_TERMINAL_PROMPT="0")
    return subprocess.check_output(["git", "--no-replace-objects", "-C", str(repo), *args],
                                   input=data, env=env)


def load_inputs(repo, manifest_path):
    manifest = manifest_path.read_bytes()
    require(sha(manifest) == MANIFEST_SHA256, "manifest digest mismatch")
    rows = json.loads(manifest)
    paths = [row["path"] for row in rows]
    require(len(rows) == len(set(p.casefold() for p in paths)) == 457, "duplicate or missing paths")
    tree = git(repo, "rev-parse", COMMIT + "^{tree}").decode().strip()
    require(tree == TREE, "wrong source tree")
    epoch = int(git(repo, "show", "-s", "--format=%ct", COMMIT))
    entries = {}
    for record in git(repo, "ls-tree", "-rz", COMMIT).split(b"\0"):
        if record:
            header, name = record.split(b"\t", 1)
            entries[name.decode("utf-8")] = header.decode("ascii").split()
    objects = {}
    for row in rows:
        path = row["path"]
        rel = PurePosixPath(path)
        require(str(rel) == path and rel.parts and not rel.is_absolute()
                and not {".", "..", ".git"}.intersection(part.casefold() for part in rel.parts)
                and "\\" not in path and not any(ord(c) < 32 for c in path), "unsafe path")
        oid = row["git_blob"]
        require(row["mode"] in ("100644", "100755")
                and entries.get(path) == [row["mode"], "blob", oid], "tree mismatch for " + path)
        objects[oid] = None
    request = "".join(oid + "\n" for oid in objects).encode("ascii")
    stream = io.BytesIO(git(repo, "cat-file", "--batch", data=request))
    for oid in objects:
        found, kind, size = stream.readline().split()
        require(found.decode() == oid and kind == b"blob", "missing Git object")
        blob = stream.read(int(size))
        require(len(blob) == int(size) and stream.read(1) == b"\n", "truncated Git object")
        require(hashlib.sha1(b"blob " + size + b"\0" + blob).hexdigest() == oid, "Git blob digest mismatch")
        objects[oid] = blob
    require(stream.read() == b"", "unconsumed object data")
    return rows, objects, epoch


def write_tar(out, rows, objects, epoch):
    with tarfile.open(fileobj=out, mode="w", format=tarfile.PAX_FORMAT) as archive:
        for row in rows:
            item = tarfile.TarInfo(PREFIX + row["path"])
            item.mode = int(row["mode"][-3:], 8)
            item.size = row["bytes"]
            item.mtime = epoch
            archive.addfile(item, io.BytesIO(objects[row["git_blob"]]))


def verify(path, rows, objects, epoch):
    raw = path.read_bytes()
    require(len(raw) == TAR_BYTES and sha(raw) == TAR_SHA256, "whole-tar length or digest mismatch")
    with tarfile.open(fileobj=io.BytesIO(raw), mode="r:") as archive:
        members = archive.getmembers()
        require(not archive.pax_headers and len(members) == len(rows), "wrong archive member count or headers")
        for item, row in zip(members, rows):
            name = PREFIX + row["path"]
            require(item.name == name and item.type == tarfile.REGTYPE and not item.linkname, "wrong member " + name)
            require((item.uid, item.gid, item.uname, item.gname) == (0, 0, "", ""), "unexpected ownership")
            require(set(item.pax_headers) <= {"path"} and item.pax_headers.get("path", name) == name,
                    "unexpected extended header")
            require((item.size, item.mode, item.mtime) == (row["bytes"], int(row["mode"][-3:], 8), epoch),
                    "wrong member metadata for " + name)
            data = archive.extractfile(item).read()
            require(len(data) == row["bytes"] and sha(data) == row["sha256"]
                    and data == objects[row["git_blob"]], "content mismatch for " + name)
        tail = raw[archive.offset:]
        require(len(tail) >= 1024 and not any(tail), "noncanonical trailing tar data")
    return {"commit": COMMIT, "tree": TREE, "members": len(rows), "member_bytes": sum(r["bytes"] for r in rows),
            "tar_bytes": len(raw), "tar_sha256": sha(raw), "manifest_sha256": MANIFEST_SHA256}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repo", type=Path, default=Path("."), help="local checkout or bare Git repository")
    parser.add_argument("--manifest", type=Path, default=Path(__file__).with_name("manifest.json"))
    parser.add_argument("--restore", action="store_true", help="create a missing tar in an existing private directory")
    parser.add_argument("archive", type=Path)
    args = parser.parse_args()
    inputs = load_inputs(args.repo, args.manifest)
    if args.restore and not args.archive.exists():
        with tempfile.NamedTemporaryFile(dir=args.archive.parent, prefix=".ptds-r02-") as tmp:
            write_tar(tmp, *inputs)
            tmp.flush()
            os.fsync(tmp.fileno())
            verify(Path(tmp.name), *inputs)
            try:
                os.link(tmp.name, args.archive)
            except FileExistsError:
                pass  # A concurrent writer's file must also pass the verification below.
    print(json.dumps(verify(args.archive, *inputs)))


if __name__ == "__main__":
    main()
