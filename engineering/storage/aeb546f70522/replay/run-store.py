"""Execute each half of the encrypted synthetic Store scenario in a separate offline process."""
import csv
import datetime
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys

EV = Path(__file__).resolve().parent
ROOT = EV.parents[1]
LAB = ROOT / "isolated-output/12H-storage-cli/run-01"


def digest(data):
    return hashlib.sha256(data).hexdigest()


def clock():
    return datetime.datetime.now(datetime.timezone(datetime.timedelta(hours=7))).isoformat(timespec="milliseconds")


def main(label):
    if not re.fullmatch(r"store-[0-9]{2}", label):
        raise ValueError("fresh test-run label required")
    evidence = EV / label
    evidence.mkdir(mode=0o700)
    root = LAB / label
    for part in ("spaces", "exports", "backups", "fixtures"):
        (root / part).mkdir(mode=0o700, parents=True)
    old = ROOT / "evidence/11H-export-readme/run-01"
    prior = json.loads((old / "result.json").read_bytes())
    source = Path(prior["source_root_host"])
    sample = source / "examples/preview-steps.csv"
    helper = LAB / "helper/roundtrip"
    assert digest(helper.read_bytes()) == json.loads((EV / "observer-build.json").read_bytes())["observer_sha256"]
    assert digest(sample.read_bytes()) == prior["sample"]["sha256"]
    recipe = json.loads((old / "sandbox-argv.json").read_bytes())
    prefix = recipe[:recipe.index("/toolchain")-2] + ["--dir","/tool","--ro-bind",str(helper),"/tool/roundtrip",
        "--bind",str(root),"/trial","--setenv","HOME","/tmp","--setenv","PATH","/usr/bin:/bin","--setenv","LANG","C.UTF-8"]
    assert "--clearenv" in prefix and "--unshare-all" in prefix
    key = os.urandom(32)
    processes = []

    def run(stage, *args):
        mounts = []
        if stage == "save":
            for directory in ("/input", "/input/examples", "/input/resources", "/input/resources/connect"):
                mounts += ["--dir",directory]
            for path in ("examples/preview-steps.csv", "resources/connect/release-profile-v1.json"):
                mounts += ["--ro-bind",str(source/path),"/input/"+path]
        start = clock()
        cmd = prefix + mounts + ["--chdir","/trial","--","/tool/roundtrip",stage,*args]
        proc = subprocess.Popen(cmd, stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE)
        stdout, stderr = proc.communicate(key, timeout=90)
        (evidence / (stage+".stdout")).write_bytes(stdout)
        (evidence / (stage+".stderr")).write_bytes(stderr)
        record = {"stage": stage, "host_launcher_pid": proc.pid, "started_bangkok": start, "finished_bangkok": clock(),
                  "exit": proc.returncode,"stdout_sha256":digest(stdout),"stderr_sha256":digest(stderr)}
        processes.append(record)
        (evidence/"processes.json").write_text(json.dumps(processes,indent=2)+"\n")
        if proc.returncode:
            raise RuntimeError(f"{stage} exited {proc.returncode}: {stderr.decode(errors='replace')[:650]}")
        return json.loads(stdout)

    saved = run("save")
    reopened = run("reopen",saved["receipt"]["request_id"])
    del key
    assert saved["store_closed"] and reopened["store_closed"]
    assert saved["receipt"] == reopened["receipt"]
    assert saved["session"] != reopened["session"] and processes[0]["host_launcher_pid"] != processes[1]["host_launcher_pid"]
    assert saved["pid_namespace"] != reopened["pid_namespace"] and not reopened["original_input_mounted"]
    assert saved["receipt"]["source_id"] and reopened["source_sha256"] == digest(sample.read_bytes())
    assert reopened["source_bytes"] == len(sample.read_bytes()) == 104
    export_root = root/"exports/steps12"
    export = export_root/"observations.csv"
    manifest_path = export_root/"manifest.json"
    manifest = json.loads(manifest_path.read_bytes())
    expected, = manifest["files"]
    assert expected["path"] == export.name and expected["sha256"] == digest(export.read_bytes())
    assert int(expected["bytes"]) == export.stat().st_size and manifest["integrity"]=="LIMITED_PROJECTION_NOT_BACKUP"
    assert manifest["space_id"]==saved["receipt"]["space"] and manifest["package_id"]==reopened["export"]["request"]
    assert reopened["export"]["status"]=="PUBLISHED"
    with export.open(newline="",encoding="utf-8") as f:
        rows = list(csv.DictReader(f))
    with sample.open(newline="",encoding="utf-8") as f:
        input_rows = list(csv.DictReader(f))
    assert len(rows) == len(reopened["rows"]) == len(input_rows) == 2
    observations = {r["observation_id"]:r for r in reopened["rows"]}
    assert {r["observation_id"] for r in rows} == set(observations)
    assert {r["observation_id"] for r in saved["receipt"]["observations"]} == set(observations)
    sample_raw = sample.read_bytes()
    row_checks = []
    for row in sorted(rows,key=lambda x:x["observed_date"]):
        point = observations[row["observation_id"]]
        assert row["source_id"]==point["source_id"]==saved["receipt"]["source_id"]
        assert row["space_id"]==saved["receipt"]["space"] and row["revision"]==point["revision"]
        assert (row["observed_date"],row["raw_value"],row["unit"],row["nature"]) == (point["date"],point["value"],point["unit"],"SYNTHETIC")
        locator = json.loads(row["locator"])
        assert locator == point["location"] and locator["type"]=="CSV_RECORD"
        span = locator["span"]
        line = int(span["line_start"])
        assert line == int(span["line_end"]) and line in (2,3)
        original = sample_raw[int(span["byte_start"]):int(span["byte_end"])].decode().rstrip("\r\n")
        assert original==point["original_line"]==sample_raw.splitlines()[line-1].decode()
        inp = input_rows[line-2]
        assert (row["observed_date"],row["raw_value"],row["unit"],row["utc_offset"]) == (inp["date"],inp["value"],inp["unit"],inp["utc_offset"])
        row_checks.append({"input_line":line,"input_byte_span":[int(span["byte_start"]),int(span["byte_end"])],
                           "date":row["observed_date"],"value":row["raw_value"],"unit":row["unit"],
                           "observation_id":row["observation_id"],"source_id":row["source_id"]})
    assert [r["input_line"] for r in row_checks]==[2,3]
    db_file = root/"spaces/steps12/space.sqlite3"
    with db_file.open("rb") as f: assert f.read(16)!=b"SQLite format 3\0"
    receipt = {"status":"PASS","test_scope":"separate two-process author harness over the exact 11H product libraries",
               "processes":processes,"new_exec_after_clean_close":True,"guest_pid_namespaces":[saved["pid_namespace"],reopened["pid_namespace"]],
               "distinct_product_sessions":True,"sample_visible_to_reopening_process":False,
               "scope":"SYNTHETIC_TEST","key_handling":"Random 32-byte synthetic key held only in the runner and handed through private stdin to both observer processes.",
               "confirmation":"The one-use ENGINEERING Review accepted CREATE_SPACE, SAVE and EXPORT_CSV, each for its own request.",
               "human_confirmations":0,"sqlite_version":saved["sqlite_version"],"initial_records":saved["before_save"]["records"],
               "before_save_request_state":saved["before_save"]["request_state"],"before_save":saved["before_save"],"receipt":saved["receipt"],
               "reopened_request_state":reopened["saved_request_state"],"reopened_receipt_matches_exactly":True,
               "source_kind":reopened["source_kind"],"source_bytes":reopened["source_bytes"],"source_sha256":reopened["source_sha256"],
               "row_checks":row_checks,"export":{"state":reopened["export"]["status"],"request":manifest["package_id"],
               "format":manifest["format"],"entries":len(rows),"file":str(export),"bytes":export.stat().st_size,
               "sha256":expected["sha256"],"manifest_bytes_sha256":digest(manifest_path.read_bytes()),
               "manifest_product_digest":reopened["export"]["digest"],"integrity":manifest["integrity"]},
               "synthetic_space_path":str(db_file.parent),"database_header_plain_sqlite":False}
    (evidence/"checks.json").write_text(json.dumps(receipt,indent=2)+"\n")
    print(json.dumps({"status":receipt["status"],"processes":[r["exit"] for r in processes],"before":receipt["before_save_request_state"],
                      "after":receipt["reopened_request_state"],"original":receipt["source_sha256"],"csv":receipt["export"]}))


if __name__ == "__main__":
    os.umask(0o077)
    main(sys.argv[1])
