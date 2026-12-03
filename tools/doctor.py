#!/usr/bin/env python3
"""Read-only targeted environment probes; never install or discover personal files."""
from pathlib import Path
import datetime
import json
import os
import platform
import re
import shutil
import subprocess

ROOT = Path(__file__).resolve().parents[1]

def main() -> int:
    text = (ROOT / "rust-toolchain.toml").read_text(encoding="utf-8")
    match = re.search(r'^channel = "([0-9.]+)"', text, re.M)
    if match is None:
        raise SystemExit("Invalid toolchain pin")
    version = match.group(1)
    rustup = ROOT / ".tooling/cargo/bin/rustup"
    env = os.environ.copy()
    for key in ("RUSTUP_TOOLCHAIN", "RUSTC", "RUSTDOC", "RUSTC_WRAPPER", "RUSTC_WORKSPACE_WRAPPER", "RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS"):
        env.pop(key, None)
    env.update({"CARGO_HOME": str(ROOT / ".tooling/cargo"), "RUSTUP_HOME": str(ROOT / ".tooling/rustup"), "RUSTUP_AUTO_INSTALL": "0", "CARGO_NET_OFFLINE": "true", "TMPDIR": str(ROOT / ".tooling/tmp"), "CARGO_TARGET_DIR": str(ROOT / "target")})
    checks = []
    commands = [("rustup", [str(rustup), "--version"])]
    commands += [(name, [str(rustup), "run", version, name, "--version"]) for name in ("rustc", "cargo", "rustfmt", "clippy-driver")]
    commands += [("xcode-select", ["/usr/bin/xcode-select", "-p"]), ("git", ["/usr/bin/git", "--version"])]
    for name, argv in commands:
        try:
            run = subprocess.run(argv, cwd=ROOT, env=env, capture_output=True, text=True, timeout=20)
            checks.append({"name": name, "exit_code": run.returncode, "stdout": run.stdout.strip(), "stderr": run.stderr.strip(), "status": "PASS" if run.returncode == 0 else "FAIL"})
        except (OSError, subprocess.TimeoutExpired) as exc:
            checks.append({"name": name, "status": "FAIL", "error_type": type(exc).__name__})
    passed = all(row["status"] == "PASS" for row in checks)
    print(json.dumps({"status": "PASS" if passed else "FAIL", "scope": "ENVIRONMENT_ONLY_NOT_PRODUCT", "checked_at_utc": datetime.datetime.now(datetime.timezone.utc).isoformat(), "root": str(ROOT), "machine": platform.machine(), "pinned_rust": version, "free_bytes": shutil.disk_usage(ROOT).free, "checks": checks}, ensure_ascii=False, indent=2))
    return 0 if passed else 1

if __name__ == "__main__":
    raise SystemExit(main())
