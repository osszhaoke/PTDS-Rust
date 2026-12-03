"""Shared, bounded execution evidence. Not an OS sandbox or daemon supervisor.

Paths assume a trusted same-user workspace without concurrent path replacement.
Only the newly created session/process group is signalled. Escaped daemons are
outside the supported domain. Permissions and snapshots are frozen before spawn.
"""
from pathlib import Path
import copy
import datetime
import json
import os
import signal
import subprocess
import sys
import tempfile
import time

from governance import covered, require, sha


def checked_path(root, name):
    """Data/output paths: inspect every existing ancestor, including final leaf."""
    p = Path(name)
    require('..' not in p.parts, 'PATH_TRAVERSAL')
    p = p if p.is_absolute() else root / p
    for q in [p, *p.parents]:
        require(not q.is_symlink(), 'SYMLINK_NOT_ADMITTED:' + str(q))
    require(p == p.resolve(), 'NONCANONICAL_DATA_PATH')
    return p


def path_key(root, p):
    return str(p.relative_to(root)) if p.is_relative_to(root) else str(p)


def identity(p):
    if p.is_symlink():
        return 'SYMLINK:' + os.readlink(p)
    if not p.exists():
        return None
    return sha(p) if p.is_file() else 'DIRECTORY'


def walk(p):
    """No symlink recursion, no suffix filter, only explicitly bounded roots."""
    yield p
    if p.is_dir() and not p.is_symlink():
        for child in sorted(p.iterdir()):
            if child.name != '__pycache__':
                yield from walk(child)


def resolve_argv(root, argv):
    actual = list(argv)
    exe = Path(sys.executable) if argv[0] == 'python3' else Path(argv[0])
    require(exe.is_absolute() or '/' in argv[0], 'EXECUTABLE_PATH_REQUIRED')
    actual[0] = str((exe if exe.is_absolute() else root / exe).resolve())
    return actual


def fixed_entry(entry, expected):
    require(entry['argv'] == expected, 'FIXED_ENTRY_ARGV_MISMATCH')


class Execution:
    """One admitted command, one immutable permission/input basis, unique outputs."""
    def __init__(self, root, task, entry, runner='tools/r01-check.py'):
        self.root = Path(root).resolve()
        self.task, self.entry = copy.deepcopy(task), copy.deepcopy(entry)
        self.spec = self.entry.get('execution', {})
        require(self.spec.get('version') == 1, 'EXECUTION_BINDINGS_REQUIRED')
        self.argv = resolve_argv(self.root, entry['argv'])
        require(self.argv == self.spec.get('resolved_argv'), 'RESOLVED_ARGV_MISMATCH')
        require(isinstance(self.spec.get('bindings'), list) and self.spec['bindings'], 'INPUT_BINDINGS_REQUIRED')
        self.inputs = {}
        self.executables = set()
        for b in self.spec['bindings']:
            p = Path(b['path'])
            p = p if p.is_absolute() else self.root / p
            # Only explicitly pinned executables may use canonical toolchain links.
            if b['kind'] == 'executable':
                require(str(p.resolve()) == b.get('resolved_path'), 'TOOL_RESOLUTION_MISMATCH')
                p = p.resolve()
                self.executables.add(str(p))
            else:
                p = checked_path(self.root, p)
            require(str(p) not in self.inputs, 'DUPLICATE_INPUT_BINDING')
            require(identity(p) == b['sha256'], 'INPUT_IDENTITY_MISMATCH:' + str(p))
            require(b['sha256'] is not None or b['kind'] == 'executable', 'MISSING_INPUT')
            self.inputs[str(p)] = b['sha256']
        require(self.argv[0] in self.executables, 'EXECUTABLE_NOT_BOUND')
        # The Python/script entry itself is never inferred from a directory scan.
        for arg in entry['argv'][1:]:
            if arg.endswith(('.py', '.sh')):
                require(str(checked_path(self.root, arg)) in self.inputs, 'ENTRY_NOT_BOUND:' + arg)
        for rel in ['tools/governance.py', 'tools/execution_support.py']:
            require(str(self.root / rel) in self.inputs, 'RUNNER_DEPENDENCY_NOT_BOUND:' + rel)
        require(str(self.root / runner) in self.inputs, 'RUNNER_NOT_BOUND')
        self.outputs = self.spec.get('outputs')
        require(isinstance(self.outputs, list) and self.outputs, 'COMMAND_OUTPUTS_REQUIRED')
        for out in self.outputs:
            pat = out['path']
            require(isinstance(pat, str) and not any(c in pat.removesuffix('/**') for c in '*?['), 'EXACT_OUTPUT_ROOT_REQUIRED')
            p = checked_path(self.root, pat.removesuffix('/**'))
            require(self.can_write(p), 'OUTPUT_NOT_AUTHORIZED:' + pat)
            # Check pre-existing descendants BEFORE allocating a directory or spawning.
            for q in walk(p):
                checked_path(self.root, q)
            require(not any(covered(path_key(self.root, Path(n)), [pat]) or covered(n, [pat]) for n in self.inputs), 'INPUT_OUTPUT_OVERLAP')
        self.bound = [self.root / p for p in ['.ai-context/ACTIVE_TASK.json', '.ai-context/DECISIONS.md', 'tests/test-plan.json', task['authorization_manifest']]]
        self.before = self.snapshot()
        self.dest = None
        self.runs = []
        self.artifacts = self.spec.get('artifacts', [])
        for name in self.artifacts:
            self.output(name)

    def require_inputs(self, paths):
        for name in paths:
            p = checked_path(self.root, name)
            require(str(p) in self.inputs, 'REQUIRED_INPUT_NOT_BOUND:' + str(p))

    def can_write(self, p):
        name = path_key(self.root, p)
        absolute = str(p)
        if not (covered(name, self.task['writeset']) or covered(absolute, self.task['writeset'])):
            return False
        needed = 'evidence_write'
        if name.startswith(('crates/', 'resources/')) or name in ['Cargo.toml', 'Cargo.lock']:
            needed = 'product_write'
        elif name.startswith(('tools/', 'tests/', '.ai-context/', 'docs/')) or (p.parent == self.root):
            # A root-level sentinel output still requires explicit evidence scope;
            # known shared configuration always requires governance write.
            needed = 'governance_write' if name.endswith(('.toml', '.md')) or name.startswith(('tools/', 'tests/', '.ai-context/', 'docs/')) else 'evidence_write'
        return any((covered(name, [o['path']]) or covered(absolute, [o['path']]))
                   and o['capability'] == needed and self.task['capabilities'].get(needed, False)
                   for o in self.outputs)

    def output(self, p):
        p = checked_path(self.root, p)
        require(self.can_write(p), 'OUTPUT_NOT_AUTHORIZED:' + str(p))
        return p

    def allocate(self, category):
        parent = self.output(self.root / self.task['evidence_root'] / category)
        tmp = self.output(Path(self.task['run_root']) / 'tmp')
        # Preflight both before either mkdir. Atomic uniqueness is not concurrency permission.
        parent.mkdir(parents=True, exist_ok=True)
        tmp.mkdir(parents=True, exist_ok=True)
        tag = datetime.datetime.now(datetime.timezone.utc).strftime('%Y%m%dT%H%M%S%fZ')
        self.dest = Path(tempfile.mkdtemp(prefix=tag + '-', dir=parent))
        return self.dest, tmp

    def write_json(self, p, value):
        with self.output(p).open('x', encoding='utf-8') as f:
            json.dump(value, f, ensure_ascii=False, indent=2)
            f.write('\n')

    def snapshot(self):
        paths = set(self.bound) | {Path(n) for n in self.inputs}
        for rel in ['crates', 'resources', 'tools', 'tests', '.ai-context', 'docs/governance']:
            paths.update(walk(self.root / rel))
        paths.update(p for p in self.root.iterdir() if not p.is_dir() or p.is_symlink())
        for rel in self.spec.get('protected_paths', []):
            paths.update(walk(checked_path(self.root, rel)))
        return {path_key(self.root, p): identity(p) for p in sorted(paths)}

    def settle(self, code):
        after = self.snapshot()
        changed = sorted(n for n in self.before.keys() | after.keys() if self.before.get(n) != after.get(n))
        immutable = set(self.inputs) | {str(p) for p in self.bound}
        violations = [n for n in changed if str(self.root / n) in immutable or n in immutable or not self.can_write(Path(n) if Path(n).is_absolute() else self.root / n)]
        artifacts = {name: identity(self.output(name)) for name in self.artifacts}
        if code == 0 and any(not isinstance(v, str) or len(v) != 64 for v in artifacts.values()):
            code = 96
        return {'exit_code': 97 if violations else code, 'before_bindings': self.before,
                'after_bindings': after, 'changed_bindings': changed, 'unauthorized_changes': violations,
                'logical_argv': self.entry['argv'], 'executed_argv': self.argv,
                'frozen_capabilities': self.task['capabilities'], 'frozen_writeset': self.task['writeset'],
                'command_outputs': self.outputs, 'execution_spec': self.spec,
                'authorization_sha256': self.task['authorization_sha256'], 'produced_artifacts': artifacts}

    def run(self, argv, dest, label, env, timeout):
        # Direct subcalls (tool version, git identity) have the same binding/lifecycle.
        argv = resolve_argv(self.root, argv)
        require(argv[0] in self.executables, 'SUBPROCESS_EXECUTABLE_NOT_BOUND')
        require(all(identity(Path(n)) == h for n, h in self.inputs.items()), 'INPUT_CHANGED_BEFORE_SUBPROCESS')
        names = [label + suffix for suffix in ['.stdout', '.stderr', '.json']] if label else ['stdout.log', 'stderr.log', 'process.json']
        paths = [self.output(dest / name) for name in names]
        require(all(not p.exists() for p in paths), 'OUTPUT_ALREADY_EXISTS')
        with paths[0].open('xb') as out, paths[1].open('xb') as err:
            result = run_owned(argv, self.root, env, out, err, timeout)
        if result['pid'] is not None and result['owned_process_group_terminated'] is not True:
            result.update(exit_code=98, after_bindings=None, unauthorized_changes=[], evidence_settled=False)
        else:
            result.update(self.settle(result['exit_code']))
            result['evidence_settled'] = True
        self.write_json(paths[2], result)
        self.runs.append(result)
        return result


def run_owned(argv, cwd, env, out, err, timeout):
    """Wait for parent AND group; actions are never reported as normal exit."""
    start = time.monotonic()
    p = None
    timed_out = False
    actions = []
    error = None
    residual = False
    terminal = None
    raw = None
    code = 126
    probe_errors = []
    signal_errors = []
    def alive():
        # Reap first, but exit can still race the following group probe. Only ESRCH
        # proves absence. Other errors mean unverified, retried within the bound.
        p.poll()
        try:
            os.killpg(p.pid, 0)
            return True
        except ProcessLookupError:
            return False
        except OSError as exc:
            probe_errors.append({'errno': exc.errno, 'elapsed': time.monotonic() - start})
            return True
    def wait_group(seconds):
        deadline = time.monotonic() + seconds
        while alive() and time.monotonic() < deadline:
            p.poll()  # reap our parent separately; never equate this with group end
            time.sleep(.02)
        return not alive()
    def send(sig):
        if not alive():
            return
        try:
            os.killpg(p.pid, sig)
            actions.append(signal.Signals(sig).name)
        except ProcessLookupError:
            pass
        except OSError as exc:
            signal_errors.append({'signal': signal.Signals(sig).name, 'errno': exc.errno})
    try:
        p = subprocess.Popen(argv, cwd=cwd, env=env, stdout=out, stderr=err, start_new_session=True)
        try:
            raw = p.wait(timeout=timeout)
        except subprocess.TimeoutExpired:
            timed_out = True
        residual = alive()
        if residual:
            send(signal.SIGTERM)
            if not wait_group(.25):
                send(signal.SIGKILL)
            terminal = wait_group(3)
        else:
            terminal = True
        raw = p.poll()
        code = 124 if timed_out else 98 if residual or not terminal else raw
    except OSError as exc:
        error = type(exc).__name__ + ': ' + str(exc)
        err.write(error.encode())
    finally:
        if p is not None and terminal is not True:
            # Includes exceptional paths after spawn; only our known group.
            send(signal.SIGKILL)
            terminal = wait_group(3)
            raw = p.poll()
            if code == 0 or not terminal:
                code = 98
    return {'argv': argv, 'raw_returncode': raw, 'exit_code': code,
            'runner_verdict': 'GROUP_UNVERIFIED' if p is not None and terminal is not True else 'TIMEOUT' if timed_out else 'RESIDUAL_GROUP' if residual else 'START_FAILED' if error else 'EXITED',
            'timed_out': timed_out, 'timeout': timed_out, 'actions': actions,
            'pid': p.pid if p else None, 'pgid': p.pid if p else None,
            'owned_process_group_terminated': terminal, 'normal_exit': raw == 0 and not actions and terminal is True,
            'start_error': error, 'group_probe_errors': probe_errors, 'signal_errors': signal_errors, 'duration_seconds': time.monotonic() - start}
