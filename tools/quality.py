#!/usr/bin/env python3
"""Pinned project-local cargo-deny. Explicit refresh, fail-closed offline checks."""
from pathlib import Path
import datetime
import hashlib
import json
import re
import os
import signal
import subprocess
import sys
import time
import tomllib
from governance import admit_command, load, require, sha
from execution_support import Execution, fixed_entry, checked_path, walk
CONTEXT = None
IDENTITY_CALL = 0

ROOT = Path(__file__).resolve().parents[1]
QUALITY = ROOT / ".tooling/quality"
BIN = QUALITY / "cargo-deny-0.20.2/cargo-deny"
MAX_AGE_SECONDS = 7 * 86400


def environment(online=False):
    text = (ROOT / "rust-toolchain.toml").read_text()
    version = re.search(r'^channel\s*=\s*"([0-9.]+)"', text, re.M).group(1)
    return {"PATH": str(ROOT / ".tooling/cargo/bin") + ":/usr/bin:/bin:/usr/sbin:/sbin",
            "HOME": str(QUALITY / "home"), "TMPDIR": str(QUALITY / "tmp"),
            "LANG": "en_US.UTF-8", "CARGO_HOME": str(ROOT / ".tooling/cargo"),
            "RUSTUP_HOME": str(ROOT / ".tooling/rustup"), "RUSTUP_TOOLCHAIN": version,
            "RUSTUP_AUTO_INSTALL": "0", "CARGO_NET_OFFLINE": "false" if online else "true",
            "CARGO_TARGET_DIR": str(QUALITY / "target"), "CARGO_TERM_COLOR": "never",
            "GIT_CONFIG_NOSYSTEM": "1", "GIT_CONFIG_GLOBAL": "/dev/null", "GIT_TERMINAL_PROMPT": "0"}


def verify_tool():
    record = load(QUALITY / "toolchain.json")
    row = next(x for x in record["binary_files"] if x["path"].endswith("/cargo-deny"))
    require(sha(BIN) == row["sha256"], "TOOL_IDENTITY_MISMATCH")
    require(CONTEXT is not None, "EXECUTION_CONTEXT_REQUIRED")
    code = run([str(BIN), "--version"], CONTEXT.dest, "tool-version", timeout=10)
    require(code == 0 and (CONTEXT.dest / "tool-version.stdout").read_text().strip() == "cargo-deny 0.20.2", "TOOL_VERSION_MISMATCH")
    return row["sha256"]


def run(argv, dest, label, online=False, timeout=90):
    require(CONTEXT is not None, "EXECUTION_CONTEXT_REQUIRED")
    require(not online or CONTEXT.task['capabilities']['network'], 'NETWORK_CAPABILITY_REQUIRED')
    result = CONTEXT.run(argv, dest, label, environment(online), timeout)
    if result['timed_out']:
        raise subprocess.TimeoutExpired(argv, timeout)
    require(result['runner_verdict'] == 'EXITED' and result['owned_process_group_terminated'] is True
            and not result['unauthorized_changes'], 'SUBPROCESS_ABNORMAL_OR_MUTATED')
    return result['exit_code']


def graph_scope():
    """One exact scope from deny.toml for metadata, deny and the report."""
    graph = tomllib.loads((ROOT / "deny.toml").read_text())["graph"]
    targets, features = graph["targets"], graph["features"]
    require(targets == ["aarch64-apple-darwin"], "GRAPH_TARGET_NOT_ADMITTED")
    require(graph.get("all-features") is False and graph.get("no-default-features") is False,
            "GRAPH_DEFAULTS_NOT_ADMITTED")
    require(isinstance(features, list) and features and len(set(features)) == len(features)
            and all(isinstance(f, str) and re.fullmatch(r"[a-z0-9-]+/[a-z0-9-]+", f) for f in features),
            "GRAPH_FEATURES_INVALID")
    return {"targets": targets, "features": features,
            "all_features": False, "no_default_features": False}


def scope_args(scope, metadata=False):
    return ["--filter-platform" if metadata else "--target", scope["targets"][0],
            "--features", ",".join(scope["features"])]


def verify_metadata_scope(path, scope):
    data = load(path)
    packages = {p["id"]: p for p in data["packages"]}
    active = {n["id"]: n for n in data["resolve"]["nodes"]}
    for requested in scope["features"]:
        package, feature = requested.split("/")
        matches = [p for p in packages.values() if p["name"] == package and p["id"] in data["workspace_members"]]
        require(len(matches) == 1 and feature in active[matches[0]["id"]]["features"],
                "METADATA_FEATURE_NOT_ACTIVE:" + requested)
    return {packages[n]["name"]: sorted(active[n]["features"])
            for n in data["workspace_members"] if n in active}


def metadata(dest, scope=None):
    scope = graph_scope() if scope is None else scope
    out = dest / "metadata.stdout"
    code = run([str(ROOT / ".tooling/rustup/toolchains/1.99.1-aarch64-apple-darwin/bin/cargo"), "metadata", "--locked", "--offline",
                "--format-version", "1", *scope_args(scope, metadata=True)], dest, "metadata")
    require(code == 0, "OFFLINE_METADATA_UNAVAILABLE")
    verify_metadata_scope(out, scope)
    return out


def advisory_identity():
    global IDENTITY_CALL
    require(CONTEXT is not None, 'EXECUTION_CONTEXT_REQUIRED')
    roots = sorted(checked_path(ROOT, QUALITY / 'advisory-dbs').glob('*'))
    records = []
    for root in roots:
        checked_path(ROOT, root)
        if not root.is_dir():
            continue
        for path in walk(root):
            checked_path(ROOT, path)
            if path.is_file() and CONTEXT.entry['argv'][-1] != 'refresh':
                CONTEXT.require_inputs([path])
        IDENTITY_CALL += 1
        label = 'advisory-identity-' + str(IDENTITY_CALL)
        code = run(['/usr/bin/git', '-C', str(root), 'rev-parse', 'HEAD'], CONTEXT.dest, label, timeout=10)
        if code == 0:
            records.append({'path': str(root.relative_to(ROOT)), 'commit': (CONTEXT.dest / (label + '.stdout')).read_text().strip()})
    return records


def main():
    global CONTEXT
    modes = {"check": "DEPENDENCY-CHECK", "refresh": "DEPENDENCY-REFRESH", "negative-control": "DEPENDENCY-NEGATIVE"}
    require(len(sys.argv) == 2 and sys.argv[1] in modes, "MODE_NOT_SUPPORTED")
    mode = sys.argv[1]
    task, entry = admit_command(ROOT, modes[mode])
    fixed_entry(entry, ['python3', '-B', 'tools/quality.py', mode])
    # Mandatory at the actual dispatch point, even if requires accidentally omits it.
    require(mode != 'refresh' or task['capabilities']['network'], 'NETWORK_CAPABILITY_REQUIRED')
    CONTEXT = Execution(ROOT, task, entry, runner="tools/quality.py")
    CONTEXT.require_inputs(['Cargo.lock', 'deny.toml', 'rust-toolchain.toml', '.tooling/quality/toolchain.json'])
    if mode == 'check' and (QUALITY / 'advisory-refresh.json').exists():
        CONTEXT.require_inputs([QUALITY / 'advisory-refresh.json'])
    cache_paths = [QUALITY / n for n in ['tmp', 'home', 'target']]
    cache_paths += [ROOT / '.tooling/cargo/.package-cache', ROOT / '.tooling/cargo/.package-cache-mutate']
    if mode == 'refresh':
        cache_paths += [QUALITY / 'advisory-dbs', QUALITY / 'advisory-refresh.json']
    for path in cache_paths:
        CONTEXT.output(path)
    dest, _ = CONTEXT.allocate('quality')
    before_lock = sha(ROOT / "Cargo.lock")
    report = {"mode": mode, "tool_version": "0.20.2", "tool_sha256": None,
              "config_sha256": sha(ROOT / "deny.toml"), "cargo_lock_sha256": before_lock,
              "product_executed": False, "scope": graph_scope(), "scope_limits": "current Mac graph only; not public release or full security proof"}
    code = 2
    try:
        report["tool_sha256"] = verify_tool()
        if mode == "refresh":
            code = run([str(BIN), "--config", str(ROOT / "deny.toml"), "fetch", "db"], dest, "fetch-advisories", online=True)
            require(code == 0, "ADVISORY_FETCH_FAILED")
            identities = advisory_identity()
            require(bool(identities), "ADVISORY_COMMIT_UNAVAILABLE")
            fresh = {"fetched_at_utc": datetime.datetime.now(datetime.timezone.utc).isoformat(), "repositories": identities, "source": "https://github.com/RustSec/advisory-db"}
            CONTEXT.output(QUALITY / "advisory-refresh.json").write_text(json.dumps(fresh, indent=2) + "\n")
            report["advisories"] = fresh
        else:
            mp = metadata(dest, report["scope"])
            report["activated_workspace_features"] = verify_metadata_scope(mp, report["scope"])
            config = ROOT / "deny.toml"
            checks = ["advisories", "bans", "licenses", "sources"]
            if mode == "check":
                fresh = load(QUALITY / "advisory-refresh.json")
                fetched = datetime.datetime.fromisoformat(fresh["fetched_at_utc"])
                age = (datetime.datetime.now(datetime.timezone.utc) - fetched).total_seconds()
                require(0 <= age <= MAX_AGE_SECONDS, "ADVISORY_REFRESH_STALE_OR_FUTURE")
                require(fresh["repositories"] == advisory_identity(), "ADVISORY_IDENTITY_DRIFT")
                report["advisories"] = fresh
            else:
                config = dest / "negative-deny.toml"
                text = (ROOT / "deny.toml").read_text()
                require("deny = []" in text, "NEGATIVE_CONTROL_CONFIGURATION_CHANGED")
                CONTEXT.output(config).write_text(text.replace('deny = []', 'deny = ["sha2"]', 1))
                checks = ["bans"]
            argv = [str(BIN), "--config", str(config), "--metadata-path", str(mp), "--locked", "--offline", *scope_args(report["scope"]), "check", *checks]
            actual = run(argv, dest, "cargo-deny")
            report["checker_exit_code"] = actual
            report["checks"] = checks
            report["metadata_sha256"] = sha(mp)
            if mode == "negative-control":
                error = (dest / "cargo-deny.stderr").read_text(errors="replace")
                require(actual != 0 and "sha2" in error and "banned" in error.lower(), "NEGATIVE_CONTROL_NOT_DETECTED")
                report["expected_rejection"] = True
                code = 0
            else:
                code = actual
        require(sha(ROOT / "Cargo.lock") == before_lock, "PRODUCT_LOCK_CHANGED")
        report["status"] = "PASS" if code == 0 else "FINDINGS_REQUIRE_REVIEW"
    except (ValueError, KeyError, OSError, subprocess.TimeoutExpired) as exc:
        report["status"] = "BLOCKED"
        report["reason"] = str(exc)
        code = 2
    finally:
        settled = all(r.get('evidence_settled') for r in CONTEXT.runs)
        report.update(CONTEXT.settle(code) if settled else {'exit_code':98,'evidence_settled':False,'after_bindings':None})
        code = report["exit_code"]
        if code and report.get("status") == "PASS": report["status"] = "FAIL"
        report["subprocesses"] = CONTEXT.runs
        report["cargo_lock_unchanged"] = sha(ROOT / "Cargo.lock") == before_lock
        CONTEXT.write_json(dest / "result.json", report)
        print(json.dumps({"status": report["status"], "exit_code": code, "evidence": str(dest.relative_to(ROOT))}, ensure_ascii=False))
        if code and (dest / "cargo-deny.stderr").exists():
            print((dest / "cargo-deny.stderr").read_text(errors="replace")[-10000:])
    CONTEXT = None
    return code


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except (ValueError, KeyError, OSError) as exc:
        print(json.dumps({"status": "DENIED", "error": str(exc)}))
        raise SystemExit(2)
