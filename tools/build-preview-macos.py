"""Build an internal Apple Silicon preview from a clean candidate checkout."""
import argparse
import ctypes
import errno
import hashlib
import json
import os
from pathlib import Path
import platform
import plistlib
import shutil
import signal
import stat
import subprocess
import sys
import tempfile
import time

GIB = 1024**3
FLOOR = 10 * GIB
SWAP_RESERVE = 3 * GIB
START_BUFFER = 20 * GIB
APP = "PTDS Preview.app"
SAMPLE = Path("Contents/Helpers/PTDS Sample.app")
SAMPLE_PDF = SAMPLE / "Contents/Resources/Synthetic clinical panel.pdf"


class BuildError(Exception):
    pass


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def space(path):
    st = os.statvfs(path)
    return st.f_bavail * st.f_frsize


import re


def production_manifest_bytes(raw):
    # Only a complete, simple Cargo integration-test declaration can be omitted.
    # All other manifest bytes, including normal build targets, participate in the comparison.
    if bytes([34]) * 3 in raw or bytes([39]) * 3 in raw:
        raise BuildError("WARM_COMPLEX_MANIFEST")
    test_target = rb'(?m)^\[\[test\]\]\r?\nname\s*=\s*"[A-Za-z0-9_-]+"\r?\npath\s*=\s*"tests/[A-Za-z0-9_./-]+\.rs"\r?\n(?=[ \t]*(?:\r?\n|\[|\Z))'
    return b"\n".join(line for line in re.sub(test_target, b"", raw).splitlines() if line.strip())


def copy_resource(source, destination, clone, clone_only=False):
    if clone(os.fsencode(source), os.fsencode(destination), 0) == 0:
        return
    error = ctypes.get_errno()
    if clone_only:
        raise BuildError("WARM_RESOURCE_CLONE_REQUIRED")
    if error not in (errno.EXDEV, errno.ENOTSUP, errno.ENOSYS):
        raise OSError(error, os.strerror(error))
    with source.open('rb') as original, destination.open('xb') as copied:
        shutil.copyfileobj(original, copied, 1024**2)


def warm_inputs_digest(members):
    encoded = json.dumps(sorted(members.items()), separators=(",", ":")).encode("utf-8")
    return hashlib.sha256(encoded).hexdigest()


def mac_vision_linkage(libraries, undefined_symbols):
    system_vision = "/System/Library/Frameworks/Vision.framework/"
    allowed = {system_vision + "Vision", system_vision + "Versions/A/Vision"}
    linked = {line.strip().split(" (compatibility version", 1)[0] for line in libraries.splitlines()[1:]}
    if not linked.intersection(allowed):
        raise BuildError("SYSTEM_VISION_FRAMEWORK_MISSING")
    required = {"_OBJC_CLASS_$_VNRecognizeTextRequest", "_OBJC_CLASS_$_VNImageRequestHandler"}
    imported = {line.split()[-1] for line in undefined_symbols.splitlines() if line.split()}
    if not required <= imported:
        raise BuildError("SYSTEM_VISION_OCR_SYMBOLS_MISSING")
    return {"framework": sorted(linked.intersection(allowed)), "objc_imports": sorted(required)}


class Build:
    def __init__(self, args):
        self.args = args
        self.source = Path(__file__).resolve().parent.parent
        self.output = args.output.resolve()
        volume_path = self.output
        while not volume_path.exists():
            volume_path = volume_path.parent
        self.free_at_start = space(volume_path)
        if self.free_at_start < START_BUFFER:
            raise BuildError("CAPACITY_HOLD")
        self.output.mkdir(parents=True, exist_ok=False)
        self.app = self.output / APP
        self.target = Path(os.environ.get("CARGO_TARGET_DIR", self.source / "target")).resolve()
        self.environment = dict(os.environ)
        self.environment["CARGO_TARGET_DIR"] = str(self.target)
        self.record = {"state": "BUILDING", "free_start_B": self.free_at_start,
                       "minimum_available_B": self.free_at_start, "steps": []}
        self.receipt = self.output / "build-receipt.json"
        self.save()
        self.sample_count = 0
        self.warm_budget = None

    def save(self):
        temp = self.receipt.with_suffix(".new")
        temp.write_text(json.dumps(self.record, indent=2) + "\n")
        temp.replace(self.receipt)

    def budget_for_warm_build(self, receipt_path):
        receipt_path = receipt_path.resolve()
        receipt_bytes = receipt_path.read_bytes()
        receipt_sha256 = hashlib.sha256(receipt_bytes).hexdigest()
        prior = json.loads(receipt_bytes)
        if (prior.get("state") != "PACKAGED" or prior.get("seed_members_sha256") != self.args.seed_members_sha256
                or prior.get("version") != "0.3.0-preview.1" or receipt_path.parent == self.output):
            raise BuildError("WARM_REFERENCE_MISMATCH")
        archive = Path(prior["archive"])
        if not archive.is_absolute():
            archive = receipt_path.parent / archive
        if (archive.resolve().parent != receipt_path.parent or not archive.is_file()
                or archive.stat().st_size != prior["archive_bytes"] or digest(archive) != prior["archive_sha256"]):
            raise BuildError("WARM_ARCHIVE_MISMATCH")
        manifests = ["Cargo.lock", "Cargo.toml", ":(glob)**/Cargo.toml"]
        changed = subprocess.run(
            ["git", "diff", "--name-only", "-z", prior["source_commit"], "HEAD", "--", *manifests],
            cwd=self.source, capture_output=True, check=True,
        ).stdout
        for encoded in filter(None, changed.split(bytes([0]))):
            name = os.fsdecode(encoded)
            if Path(name).name != "Cargo.toml":
                raise BuildError("WARM_DEPENDENCY_CHANGE")
            original = subprocess.run(["git", "show", prior["source_commit"] + ":" + name],
                                      cwd=self.source, capture_output=True, check=True).stdout
            current = (self.source / name).read_bytes()
            if production_manifest_bytes(original) != production_manifest_bytes(current):
                raise BuildError("WARM_DEPENDENCY_CHANGE")
        checksums = {receipt_path.name: receipt_sha256, archive.name: prior["archive_sha256"]}
        counts = {}
        for edition in ("desktop", "sample", "cli"):
            count = 0
            relative_index = ".build/" + edition + "-artifacts.jsonl"
            index_digest = hashlib.sha256()
            with (receipt_path.parent / relative_index).open("rb") as index:
                for line in index:
                    index_digest.update(line)
                    row = json.loads(line)
                    if row.get("reason") != "compiler-artifact":
                        continue
                    for name in row["filenames"]:
                        path = Path(name)
                        if not path.is_relative_to(self.target) or not path.is_file():
                            raise BuildError("WARM_ARTIFACT_MISSING")
                        count += 1
            if not count:
                raise BuildError("WARM_ARTIFACT_MISSING")
            counts[edition] = count
            checksums[relative_index] = index_digest.hexdigest()
        input_digest = warm_inputs_digest(checksums)
        expected = getattr(self.args, "warm_inputs_sha256", None)
        if expected is not None and input_digest != expected:
            raise BuildError("WARM_INPUT_SET_MISMATCH")
        observed = prior["free_start_B"] - prior["minimum_available_B"]
        if observed < 0:
            raise BuildError("WARM_REFERENCE_MISMATCH")
        budget = max(3 * GIB // 2, 2 * observed, 3 * prior["archive_bytes"])
        self.record["warm_build"] = {
            "reference_sha256": receipt_sha256, "input_set_sha256": input_digest, "prior_window_drop_B": observed,
            "projected_allowance_B": budget, "cache_files": counts,
            "resource_policy": "APFS_CLONE_OR_STOP", "volume_floor_with_swap_B": FLOOR + SWAP_RESERVE,
        }
        return budget

    def guard(self, reserve=0):
        available = space(self.output)
        self.record["minimum_available_B"] = min(available, self.record["minimum_available_B"])
        if available < FLOOR + SWAP_RESERVE + reserve:
            raise BuildError("CAPACITY_HOLD")
        if self.warm_budget is not None and self.free_at_start - available > self.warm_budget:
            raise BuildError("WARM_BUILD_BUDGET_EXCEEDED")
        return available

    def run(self, step, args, seconds=600, signing=False, artifact_log=None, accepted_codes=(0,)):
        before = self.guard()
        start = time.monotonic()
        environment = self.environment
        if signing and self.args.use_seed_identity:
            # The build can use a disposable HOME. codesign uses the existing login identity.
            environment = dict(environment)
            environment.pop("HOME", None)
        with tempfile.TemporaryFile(dir=self.output) as stream:
            child = subprocess.Popen(args, cwd=self.source, env=environment,
                                     stdin=subprocess.DEVNULL, stdout=stream, stderr=stream,
                                     start_new_session=True)
            try:
                while child.poll() is None:
                    self.guard()
                    self.sample_count += 1
                    if time.monotonic() - start > seconds:
                        raise BuildError("TIME_LIMIT")
                    time.sleep(0.5)
            except BaseException:
                if child.poll() is None:
                    os.killpg(child.pid, signal.SIGTERM)
                    try:
                        child.wait(timeout=5)
                    except subprocess.TimeoutExpired:
                        os.killpg(child.pid, signal.SIGKILL)
                        child.wait()
                raise
            stream.seek(0)
            raw_digest = hashlib.file_digest(stream, "sha256").hexdigest()
            if artifact_log is not None and child.returncode == 0:
                stream.seek(0)
                with artifact_log.open("xb") as artifacts:
                    for line in stream:
                        if line.startswith(b"{"):
                            message = json.loads(line)
                            if message.get("reason") in ("compiler-artifact", "build-finished"):
                                artifacts.write(line)
        self.record["steps"].append({"step": step, "exit": child.returncode,
                                     "output_sha256": raw_digest, "before_B": before,
                                     "after_B": space(self.output)})
        self.record["guard_samples"] = self.sample_count
        self.save()
        if child.returncode not in accepted_codes:
            raise BuildError(step + "_FAILED")
        return child.returncode

    def install_resources(self):
        seed = self.args.seed_app.resolve()
        manifest = self.args.seed_members
        if digest(manifest) != self.args.seed_members_sha256:
            raise BuildError("SEED_MANIFEST_DRIFT")
        self.run("VERIFY_RESOURCE_SEED", ["/usr/bin/codesign", "--verify", "--deep", "--strict", str(seed)])
        required = {SAMPLE_PDF, Path("Contents/Resources/connector-release.json")}
        selected = []
        for name, metadata in json.loads(manifest.read_bytes()).items():
            relative = Path(name)
            if relative.is_absolute() or ".." in relative.parts:
                raise BuildError("RESOURCE_PATH")
            if relative in required:
                selected.append((relative, metadata))
        if {path for path, _ in selected} != required:
            raise BuildError("SEED_INCOMPLETE")
        if self.warm_budget is not None:
            self.guard(256 * 1024**2 + 8192 * len(selected))
        else:
            self.guard(sum(m["bytes"] for _, m in selected) * 2 + 256 * 1024**2)
        clone = ctypes.CDLL(None, use_errno=True).clonefile
        clone.argtypes = [ctypes.c_char_p, ctypes.c_char_p, ctypes.c_uint32]
        clone.restype = ctypes.c_int
        for index, (relative, metadata) in enumerate(selected):
            if index % 64 == 0:
                self.guard()
            source = seed / relative
            dest = self.app / relative
            info = source.lstat()
            if (not stat.S_ISREG(info.st_mode) or source.resolve() != source
                    or info.st_size != metadata["bytes"] or stat.S_IMODE(info.st_mode) != metadata["mode"]):
                raise BuildError("RESOURCE_IDENTITY")
            dest.parent.mkdir(parents=True, exist_ok=True)
            copy_resource(source, dest, clone, clone_only=self.warm_budget is not None)
            if digest(dest) != metadata["sha256"]:
                raise BuildError("RESOURCE_DIGEST")
            dest.chmod(metadata["mode"])
        self.record["seed_members_sha256"] = digest(manifest)
        self.record["seed_resources_copied"] = len(selected)
        self.record["runtime_members"] = 0
        # Experimental pixel recognition is linked in-process against macOS Vision.
        # Historical Python/Paddle resources are retained by their original custodian.
        if (self.app / "Contents/Resources/report-runtime").exists():
            raise BuildError("UNEXPECTED_BUNDLED_REPORT_RUNTIME")
        self.record["report_runtime"] = "MACOS_SYSTEM_VISION"
        self.record["workers_from_candidate"] = 0
        self.save()

    def configure_edition(self, edition):
        # Edition switches are compile-time inputs to the desktop and its fixture vault.
        sample_flags = ("PTDS_DEVICE_EXERCISE", "PTDS_WHOOP5_DEMO", "PTDS_CATALOG_SAMPLE")
        for name in (*sample_flags, "PTDS_JOINT_QA_ROOT", "PTDS_JOINT_AUDIT_ROOT",
                     "PTDS_PRODUCTION_VERIFY_KEY"):
            self.environment.pop(name, None)
        if edition == "sample":
            self.environment.update(dict.fromkeys(sample_flags, "1"))
        elif edition == "owner":
            # Public Ed25519 verifier from the signed C03 product and its release recipe.
            self.environment["PTDS_PRODUCTION_VERIFY_KEY"] = "74f65b99d272c0238bf6378c02b3c33edbf8d81516a20294dbc7b5207299f8e8"

    def executable(self, name, package, binary, features, destination):
        graph = self.output / ".build" / (name.lower() + "-artifacts.jsonl")
        self.run(name, [self.args.cargo, "build", "--offline", "--locked", "-j", "2",
                        "--message-format=json", "-p", package, "--features", features, "--bin", binary],
                 1200, artifact_log=graph)
        native = self.target / "debug" / binary
        self.run(name + "_ARM64", ["/usr/bin/lipo", "-verify_arch", "arm64", str(native)])
        destination.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(native, destination)
        destination.chmod(0o755)
        self.install_cargo_notices(name, binary, graph)

    def install_cargo_notices(self, name, binary, graph):
        cargo_home = Path(self.environment.get("CARGO_HOME", Path.home() / ".cargo"))
        registries = [p for p in (cargo_home / "registry/cache").glob("index.crates.io-*") if p.is_dir()]
        if len(registries) != 1:
            raise BuildError("REGISTRY_ARCHIVE_LOCATION")
        output = self.app / "Contents/Resources/Notices/Cargo" / name.lower()
        output.parent.mkdir(parents=True, exist_ok=True)
        result = self.run(name + "_CARGO_NOTICES", [
            sys.executable, str(self.source / "tools/collect-cargo-notices.py"),
            str(graph), "--binary", binary, "--cache", str(registries[0]), "--output", str(output)
        ], accepted_codes=(0, 1))
        index = output / "index.json"
        if not index.is_file():
            raise BuildError("CARGO_NOTICE_INDEX_MISSING")
        record = json.loads(index.read_bytes())
        packages = record["packages"]
        if not packages or record["binary"] != binary or record["lock_sha256"] != digest(self.source / "Cargo.lock"):
            raise BuildError("CARGO_NOTICE_SCOPE")
        pending = [pkg for pkg in packages if pkg["review_required"]]
        if bool(pending) != (result == 1):
            raise BuildError("CARGO_NOTICE_STATUS")
        if pending:
            self.add_upstream_notices(output, pending)
        self.record.setdefault("cargo_notices", {})[name] = {
            "packages": len(packages), "archive_notices": len(packages) - len(pending),
            "upstream_notices": len(pending), "index_sha256": digest(index)
        }

    def add_upstream_notices(self, output, pending):
        directory = self.source / "licenses/preview-mac"
        sources = json.loads((directory / "sources.json").read_bytes())
        registered = {(row["name"], row["version"]): row for row in sources["packages"]}
        resolved = []
        for pkg in pending:
            proof = registered.get((pkg["name"], pkg["version"]))
            if not proof or proof["archive_sha256"] != pkg["archive_sha256"] or proof["license"] != pkg["license"]:
                raise BuildError("UNREVIEWED_CARGO_PACKAGE")
            for filename in proof["license_files"]:
                if Path(filename).name != filename or digest(directory / filename) != sources["files"][filename]["sha256"]:
                    raise BuildError("UPSTREAM_NOTICE_IDENTITY")
                destination = output / filename
                if not destination.exists():
                    shutil.copyfile(directory / filename, destination)
            resolved.append(proof)
        files = {name: sources["files"][name] for p in resolved for name in p["license_files"]}
        (output / "upstream-notices.json").write_text(
            json.dumps({"packages": resolved, "files": files}, ensure_ascii=False, indent=2) + "\n"
        )

    def verify_vision_executable(self, executable):
        outputs = []
        for tool, flag in (("/usr/bin/otool", "-L"), ("/usr/bin/nm", "-u")):
            self.guard()
            result = subprocess.run([tool, flag, str(executable)], cwd=self.source,
                                    stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=30)
            if result.returncode:
                raise BuildError("SYSTEM_VISION_MACHO_INSPECTION_FAILED")
            outputs.append(result.stdout.decode("utf-8", "replace"))
        return mac_vision_linkage(*outputs)

    def plist(self, bundle, identifier, title):
        info = {"CFBundleIdentifier": identifier, "CFBundleExecutable": "ptds-desktop",
                "CFBundleName": title, "CFBundleDisplayName": title,
                "CFBundlePackageType": "APPL", "CFBundleShortVersionString": self.version.split("-")[0],
                "CFBundleVersion": str(self.args.build_number), "NSHighResolutionCapable": True,
                "PTDSReleaseVersion": self.version, "PTDSSourceCommit": self.record["source_commit"]}
        with (bundle / "Contents/Info.plist").open("wb") as out:
            plistlib.dump(info, out)

    def finish(self):
        if self.free_at_start < START_BUFFER:
            raise BuildError("CAPACITY_HOLD")
        if self.args.warm_inputs_sha256 and not self.args.warm_reference:
            raise BuildError("WARM_REFERENCE_REQUIRED")
        if self.args.warm_reference is not None:
            self.warm_budget = self.budget_for_warm_build(self.args.warm_reference)
        reserve = self.warm_budget if self.warm_budget is not None else 4 * GIB
        if self.guard(reserve) < START_BUFFER:
            raise BuildError("CAPACITY_HOLD")
        self.run("CLEAN_TRACKED_SOURCE", ["git", "diff", "--quiet", "HEAD", "--"])
        self.record["source_commit"] = subprocess.check_output(
            ["git", "rev-parse", "HEAD"], cwd=self.source, text=True).strip()
        production = json.loads((self.source / "crates/ptds-desktop/tauri.production.conf.json").read_bytes())
        self.version = production["version"]
        if self.version != "0.3.0-preview.1" or platform.machine() != "arm64" or sys.platform != "darwin":
            raise BuildError("VERSION_OR_PLATFORM")
        self.record["version"] = self.version
        self.record["build_number"] = self.args.build_number
        front = self.output / ".build" / "frontend"
        front.mkdir(parents=True)
        self.run("TYPESCRIPT", ["node", str(self.args.tsc), "-p", "desktop/tsconfig.json",
                                "--outDir", str(front)])
        shutil.copyfile(self.source / "desktop/index.html", front / "index.html")
        shutil.copyfile(self.source / "desktop/src/styles.css", front / "styles.css")
        assets = sorted((path.relative_to(front).as_posix(), digest(path))
                        for path in front.rglob("*") if path.is_file())
        self.record["frontend"] = {"files": len(assets), "css_sha256": digest(front / "styles.css"),
                                   "manifest_sha256": hashlib.sha256(json.dumps(assets).encode()).hexdigest()}
        self.environment["PTDS_FRONTEND_DIST"] = str(front)
        self.environment.pop("PTDS_DESKTOP_BUILD_VERSION", None)
        self.environment.update(CARGO_NET_OFFLINE="true", CARGO_INCREMENTAL="0", CARGO_PROFILE_DEV_DEBUG="0")
        owner = self.app / "Contents/MacOS/ptds-desktop"
        helper = self.app / SAMPLE
        cli = self.app / "Contents/Helpers/ptds"
        self.configure_edition("owner")
        self.executable("DESKTOP", "ptds-desktop", "ptds-desktop", "owner-acceptance", owner)
        self.configure_edition("sample")
        self.executable("SAMPLE", "ptds-desktop", "ptds-desktop", "owner-acceptance,engineering",
                        helper / "Contents/MacOS/ptds-desktop")
        self.configure_edition("cli")
        self.executable("CLI", "ptds-cli", "ptds", "storage", cli)
        self.plist(self.app, production["identifier"], "PTDS " + self.version)
        self.plist(helper, "local.ptds.jointsample.v272", "PTDS Sample")
        self.install_resources()
        guide = self.app / "Contents/Resources/Preview-Guide.md"
        shutil.copyfile(self.source / "docs/preview-quickstart.md", guide)
        self.record["guide_sha256"] = digest(guide)
        shutil.copyfile(self.source / "examples/preview-steps.csv",
                        helper / "Contents/Resources/preview-steps.csv")
        examples = self.app / "Contents/Resources/Examples"
        examples.mkdir()
        for example in ("valid-duration.csv", "valid-length.csv"):
            shutil.copyfile(self.source / "tests/fixtures/r01" / example, examples / example)
        shutil.copyfile(self.source / "examples/preview-steps.csv", examples / "preview-steps.csv")
        for filename in (
            "LICENSE",
            "NOTICE",
            "THIRD_PARTY_NOTICES.md",
            "README.md",
            "crates/ptds-medical-normalization/resources/licenses/LOINC_short_license.txt",
            "crates/ptds-medical-normalization/resources/licenses/license.txt",
            "crates/ptds-medical-normalization/resources/licenses/UCUM-2.2-LICENSE.md",
            "reference/licenses/Python-PSF-LICENSE.txt",
            "licenses/OURA_ADAPTER_NOTICES.md",
        ):
            destination = self.app / "Contents/Resources" / filename
            destination.parent.mkdir(parents=True, exist_ok=True)
            if filename == "README.md":
                readme = (self.source / filename).read_text(encoding="utf-8")
                readme = readme.replace("](docs/preview-quickstart.md)", "](Preview-Guide.md)")
                destination.write_text(readme, encoding="utf-8")
            else:
                shutil.copyfile(self.source / filename, destination)
        with tempfile.TemporaryDirectory(dir=self.output) as cert_dir:
            identity = "-"
            if self.args.use_seed_identity:
                prefix = Path(cert_dir) / "certificate"
                self.run("PUBLIC_SIGNER_CERT", ["/usr/bin/codesign", "-d",
                                                "--extract-certificates=" + str(prefix), str(self.args.seed_app)])
                identity = hashlib.sha1(Path(str(prefix) + "0").read_bytes()).hexdigest()
            self.record["signer"] = "same certificate as verified seed" if identity != "-" else "ad hoc"
            for step, item in [("SIGN_CLI", cli), ("SIGN_SAMPLE", helper), ("SIGN_APP", self.app)]:
                self.run(step, ["/usr/bin/codesign", "--force", "--timestamp=none", "--sign", identity, str(item)],
                         signing=True)
        self.run("VERIFY_PACKAGE", ["/usr/bin/codesign", "--verify", "--deep", "--strict", str(self.app)])
        self.record["experimental_ocr"] = {
            "backend": "macOS Vision in the signed process",
            "compiled_linkage": {
                "desktop": self.verify_vision_executable(owner),
                "sample": self.verify_vision_executable(helper / "Contents/MacOS/ptds-desktop"),
            },
            "pixel_recognition_gui": "REQUIRES_SEPARATE_SIGNED_SAMPLE_RUN",
        }
        self.record["main_sha256"] = digest(owner)
        self.record["sample_sha256"] = digest(helper / "Contents/MacOS/ptds-desktop")
        self.record["cli_sha256"] = digest(cli)
        archive = self.output / ("PTDS-" + self.version + "-macOS-arm64.zip")
        self.run("ZIP", ["/usr/bin/ditto", "-c", "-k", "--keepParent", str(self.app), str(archive)])
        self.record.update(state="PACKAGED", archive=archive.name, archive_bytes=archive.stat().st_size,
                           archive_sha256=digest(archive), free_end_B=space(self.output))
        self.save()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, required=True, help="new directory for this build")
    parser.add_argument("--cargo", default="cargo")
    parser.add_argument("--tsc", type=Path, required=True, help="pinned TypeScript tsc entry")
    parser.add_argument("--seed-app", type=Path, required=True)
    parser.add_argument("--seed-members", type=Path, required=True)
    parser.add_argument("--seed-members-sha256", required=True)
    parser.add_argument("--build-number", type=int, required=True)
    parser.add_argument("--use-seed-identity", action="store_true")
    parser.add_argument("--warm-reference", type=Path, help="Verified sibling build receipt for clone-only packaging with a monitored disk allowance")
    parser.add_argument("--warm-inputs-sha256",
                        help="SHA-256 of the sorted five (relative path, SHA-256) pairs in the managed reference")
    args = parser.parse_args()
    job = None
    try:
        job = Build(args)
        job.finish()
    except (BuildError, OSError, ValueError, KeyError, subprocess.SubprocessError) as exc:
        code = str(exc) if isinstance(exc, BuildError) else type(exc).__name__
        if job is not None:
            job.record.update(state="HOLD", failure=code, guard_samples=job.sample_count)
            try:
                job.save()
            except OSError:
                print("BUILD_RECEIPT_WRITE_FAILED", file=sys.stderr)
        print(code, file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
