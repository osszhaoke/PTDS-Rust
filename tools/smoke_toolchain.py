#!/usr/bin/env python3
"""Compile and run a non-product Rust smoke sample in a fresh evidence attempt."""
from pathlib import Path
import datetime
import json
import subprocess

ROOT = Path(__file__).resolve().parents[1]

def main() -> int:
    stamp = datetime.datetime.now(datetime.timezone.utc).strftime("%Y%m%dT%H%M%S%fZ")
    out = ROOT / "delivery/bootstrap-20261110-r01" / ("toolchain-smoke-" + stamp)
    out.mkdir(exist_ok=False)
    src = out / "smoke.rs"
    src.write_text('fn main() {\n    let value = 2_u64.checked_add(3).expect("bounded arithmetic");\n    assert_eq!(value, 5);\n    println!("PTDS_TOOLCHAIN_SMOKE_OK");\n}\n', encoding="utf-8")
    binary = out / "smoke-bin"
    commands = [
        [str(ROOT / "tools/dev.sh"), "rustfmt", "--check", str(src)],
        [str(ROOT / "tools/dev.sh"), "rustc", "--edition=2024", "-D", "warnings", str(src), "-o", str(binary)],
        [str(binary)],
    ]
    results = []
    for argv in commands:
        try:
            run = subprocess.run(argv, cwd=ROOT, capture_output=True, text=True, timeout=60)
            row = {"argv": argv, "exit_code": run.returncode, "stdout": run.stdout, "stderr": run.stderr}
        except (OSError, subprocess.TimeoutExpired) as exc:
            row = {"argv": argv, "exit_code": None, "error_type": type(exc).__name__}
        results.append(row)
        if row["exit_code"] != 0:
            break
    passed = len(results) == 3 and all(row["exit_code"] == 0 for row in results) and results[-1]["stdout"].strip() == "PTDS_TOOLCHAIN_SMOKE_OK"
    report = {"status": "PASS" if passed else "FAIL", "scope": "NON_PRODUCT_TOOLCHAIN_SMOKE", "evidence_dir": str(out.relative_to(ROOT)), "product_executed": False, "commands": results}
    (out / "result.json").write_text(json.dumps(report, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(report, ensure_ascii=False, indent=2))
    return 0 if passed else 1

if __name__ == "__main__":
    raise SystemExit(main())
