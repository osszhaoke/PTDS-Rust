"""Review private PR 7 on Linux without launching or signing either Mac application."""
import ast
import contextlib
from datetime import datetime, timezone
import hashlib
import io
import json
from pathlib import Path
import plistlib
import struct
import subprocess
import sys
import tempfile
import types
from unittest.mock import patch
import zipfile


BASE = 'ac436b4c07a129de4d40e4460b192517d3821709'
HEAD = '6d20cbbc4675251fa70a070558e437cf3d1b04c5'
PRIOR_MAC = '06e0807049f42c02659266eb74af4f75b0f1aa8b'
LEGACY = 'aab4e4d75cc4ed5fdf6c3332772120f204aab2e2'
ZIP_SHA = '2c280746e88e6ccbebbd313157814bb275a7debd1ed9f7b0fd185e76bcf0ccfc'
PACKAGER = 'tools/build-preview-macos.py'
NOTE = 'docs/handoff/experimental-ocr-mac-r02.json'
SYSTEM = '/System/Library/Frameworks/Vision.framework/'
REQUEST = '_OBJC_CLASS_$_VNRecognizeTextRequest'
HANDLER = '_OBJC_CLASS_$_VNImageRequestHandler'
SOURCE = Path(sys.argv[1]).resolve()
OUTPUT = Path(sys.argv[2]).resolve()


def git(*args):
    return subprocess.check_output(['git', '-C', str(SOURCE), *args])


def rev(ref):
    return git('rev-parse', ref).decode().strip()


def digest(raw):
    return hashlib.sha256(raw).hexdigest()


def read_change():
    assert rev(HEAD + '^') == PRIOR_MAC
    tree = git('merge-tree', '--write-tree', BASE, HEAD).decode().strip()
    assert git('diff', '--name-only', BASE, tree).decode().splitlines() == [NOTE, PACKAGER]
    git('diff', '--check', BASE, tree)
    files = {}
    for path in (NOTE, PACKAGER):
        data = git('show', HEAD + ':' + path)
        assert rev(HEAD + ':' + path) == rev(tree + ':' + path)
        files[path] = {'git_blob': rev(tree + ':' + path), 'bytes': len(data), 'sha256': digest(data)}
    handoff = json.loads(git('show', HEAD + ':' + NOTE))
    old_note = json.loads(git('show', BASE + ':' + NOTE))
    for field in ('candidate_source', 'seed_manifest_sha256', 'sealed_resource_paths', 'repo_inputs', 'next_acceptance'):
        assert handoff[field] == old_note[field], field
    for key, value in old_note['warm_input'].items():
        assert handoff['warm_input'][key] == value
    assert handoff['warm_input']['independent_input_set_sha256'] == 'd4ea766d7a4529470a26adb7fbed8c4ceb533dc2f756e019d1e51f3d5a5960ee'
    assert handoff['cloud_delivery_review']['source_sha256'] == files[PACKAGER]['sha256']
    route = handoff['current_macos_preview']
    assert rev(route['implementing_commit'] + '^{tree}') == route['implementing_tree']
    git('merge-base', '--is-ancestor', route['implementing_commit'], BASE)
    assert len(route['source_sha256']) == 3
    for name, sha in route['source_sha256'].items():
        assert digest(git('show', tree + ':' + name)) == sha
        assert digest(git('show', route['implementing_commit'] + ':' + name)) == sha
    assert 'ptds_vision_lines' in git('show', tree + ':crates/ptds-desktop/src/report_ocr.rs').decode()
    bridge = git('show', tree + ':crates/ptds-desktop/src/commands/report_page.m').decode()
    assert all(name in bridge for name in ('ptds_vision_lines', 'VNRecognizeTextRequest', 'VNImageRequestHandler'))
    assert b'cargo:rustc-link-lib=framework=Vision' in git('show', tree + ':crates/ptds-desktop/build.rs')
    script = git('show', tree + ':' + PACKAGER)
    mod = types.ModuleType('reviewed_mac_packager')
    mod.__file__ = str(SOURCE / PACKAGER)
    exec(compile(script, mod.__file__, 'exec'), mod.__dict__)
    return tree, files, route, script.decode(), mod


def inspect_recipe(script):
    build = next(n for n in ast.parse(script).body if isinstance(n, ast.ClassDef) and n.name == 'Build')
    finish = next(n for n in build.body if isinstance(n, ast.FunctionDef) and n.name == 'finish')
    calls = [x for x in ast.walk(finish) if isinstance(x, ast.Call) and isinstance(x.func, ast.Attribute)]
    steps = {c.args[0].value: c.lineno for c in calls if c.func.attr == 'run' and c.args and isinstance(c.args[0], ast.Constant)}
    linkage = sorted((c.lineno, ast.unparse(c.args[0])) for c in calls if c.func.attr == 'verify_vision_executable')
    assert [arg for _, arg in linkage] == ['owner', "helper / 'Contents/MacOS/ptds-desktop'"]
    assert steps['VERIFY_PACKAGE'] < linkage[0][0] < linkage[1][0] < steps['ZIP']
    state = [n.lineno for n in calls if any(k.arg == 'state' and isinstance(k.value, ast.Constant) and k.value.value == 'PACKAGED' for k in n.keywords)]
    assert len(state) == 1 and steps['ZIP'] < state[0]
    return {'signed_bundle_verification_line': steps['VERIFY_PACKAGE'], 'desktop_link_check_line': linkage[0][0],
            'sample_link_check_line': linkage[1][0], 'zip_line': steps['ZIP'], 'packaged_receipt_line': state[0]}


def refusal(mod, expected, run):
    try:
        run()
    except mod.BuildError as exc:
        assert str(exc) == expected, str(exc)
        return expected
    raise AssertionError('expected ' + expected)


def otool(libraries):
    return 'test-app:\n' + ''.join('\t' + lib + ' (compatibility version 1.0.0, current version 8.0.0)\n' for lib in libraries)


def check_guards(mod):
    cases = [
        ('system_unversioned', [SYSTEM + 'Vision'], [HANDLER, REQUEST], 'PASS'),
        ('system_versioned', [SYSTEM + 'Versions/A/Vision'], [REQUEST, HANDLER], 'PASS'),
        ('private_rpath_only', ['@rpath/Vision.framework/Vision'], [REQUEST, HANDLER], 'SYSTEM_VISION_FRAMEWORK_MISSING'),
        ('similar_framework_name', [SYSTEM + 'VisionKit'], [REQUEST, HANDLER], 'SYSTEM_VISION_FRAMEWORK_MISSING'),
        ('missing_request', [SYSTEM + 'Vision'], [HANDLER], 'SYSTEM_VISION_OCR_SYMBOLS_MISSING'),
        ('similar_handler_symbol', [SYSTEM + 'Vision'], [REQUEST, HANDLER + 'Extra'], 'SYSTEM_VISION_OCR_SYMBOLS_MISSING'),
    ]
    results = {}
    for name, libs, symbols, expected in cases:
        def check():
            return mod.mac_vision_linkage(otool(libs), '\n'.join(symbols))
        if expected == 'PASS':
            assert check()['objc_imports'] == sorted([HANDLER, REQUEST])
            results[name] = 'PASS'
        else:
            results[name] = refusal(mod, expected, check)
    local = types.SimpleNamespace(source=SOURCE, guard=lambda: None)
    same_path = Path('/synthetic/Contents/MacOS/ptds-desktop')
    ok = subprocess.CompletedProcess([], 0, otool([SYSTEM + 'Vision']).encode(), b'')
    failed = subprocess.CompletedProcess([], 1, b'', b'')
    for outputs, name in (([failed], 'otool_error'), ([ok, failed], 'nm_error')):
        with patch.object(mod.subprocess, 'run', side_effect=outputs) as call:
            results[name] = refusal(mod, 'SYSTEM_VISION_MACHO_INSPECTION_FAILED', lambda: mod.Build.verify_vision_executable(local, same_path))
        actual = [args.args[0] for args in call.call_args_list]
        assert actual == [['/usr/bin/otool', '-L', str(same_path)], ['/usr/bin/nm', '-u', str(same_path)]][:len(outputs)]
    with tempfile.TemporaryDirectory() as temp:
        out = Path(temp) / 'missing-parent' / 'build'
        args = ['build-preview-macos.py', '--output', str(out), '--tsc', 'unused', '--seed-app', 'unused',
                '--seed-members', 'unused', '--seed-members-sha256', '0' * 64, '--build-number', '1']
        stderr = io.StringIO()
        with patch.object(sys, 'argv', args), patch.object(mod, 'space', return_value=20 * mod.GIB - 1) as free, contextlib.redirect_stderr(stderr):
            assert mod.main() == 1
        assert stderr.getvalue().strip() == 'CAPACITY_HOLD' and not out.parent.exists()
        free.assert_called_once_with(Path(temp))
        results['one_byte_below_start_buffer'] = 'CAPACITY_HOLD, exit 1, no output directory or parent created'
    return results


def arm64_imports(raw):
    # Thin arm64 mach_header_64, dylib load commands, and external undefined nlist_64 records.
    magic, cpu, _, kind, count, total, _, _ = struct.unpack_from('<8I', raw)
    assert (magic, cpu, kind) == (0xfeedfacf, 0x0100000c, 2)
    pos, end = 32, 32 + total
    assert end <= len(raw)
    libraries, symbols, table, signature = [], [], None, False
    for _ in range(count):
        op, length = struct.unpack_from('<II', raw, pos)
        assert length >= 8 and pos + length <= end
        if (op & 0x7fffffff) in {0xc, 0x18, 0x1f, 0x20, 0x23}:
            offset, = struct.unpack_from('<I', raw, pos + 8)
            assert 24 <= offset < length
            libraries.append(raw[pos + offset:raw.index(b'\0', pos + offset, pos + length)].decode())
        elif op == 2:
            assert length == 24 and table is None
            table = struct.unpack_from('<4I', raw, pos + 8)
        elif op == 0x1d:
            signature = True
        pos += length
    assert pos == end and table and signature
    syms, n, strings, size = table
    assert syms + n * 16 <= len(raw) and strings + size <= len(raw)
    for i in range(n):
        offset, kind = struct.unpack_from('<IB', raw, syms + i * 16)
        if kind == 1 and offset:
            assert offset < size
            name = raw[strings + offset:raw.index(b'\0', strings + offset, strings + size)]
            symbols.append(name.decode('utf-8', errors='replace'))
    assert libraries and symbols
    return libraries, symbols, signature


def old_controls(mod):
    fetch = ['gh', 'api', '-H', 'Accept: application/octet-stream', 'repos/osszhaoke/PTDS-Rust/releases/assets/829136165']
    archive = subprocess.check_output(fetch)
    assert len(archive) == 43168878 and digest(archive) == ZIP_SHA
    result = {}
    with zipfile.ZipFile(io.BytesIO(archive)) as z:
        for label, bundle in [('desktop', 'PTDS Preview.app'), ('sample', 'PTDS Preview.app/Contents/Helpers/PTDS Sample.app')]:
            plist = plistlib.loads(z.read(bundle + '/Contents/Info.plist'))
            assert plist['PTDSSourceCommit'] == LEGACY and str(plist['CFBundleVersion']) == '30017'
            path = bundle + '/Contents/MacOS/' + plist['CFBundleExecutable']
            raw = z.read(path)
            libs, syms, has_signature = arm64_imports(raw)
            assert not set(libs).intersection((SYSTEM + 'Vision', SYSTEM + 'Versions/A/Vision'))
            assert not set(syms).intersection((REQUEST, HANDLER))
            code = refusal(mod, 'SYSTEM_VISION_FRAMEWORK_MISSING', lambda: mod.mac_vision_linkage(otool(libs), '\n'.join(syms)))
            result[label] = {'member': path, 'bytes': len(raw), 'sha256': digest(raw), 'cpu': 'arm64',
                             'source_commit': plist['PTDSSourceCommit'], 'build': str(plist['CFBundleVersion']),
                             'dylib_loads': len(libs), 'undefined_externals': len(syms), 'required_imports_present': 0,
                             'has_code_signature_load_command': has_signature, 'checker_result': code}
    return {'private_draft_asset_id': 829136165, 'bytes': len(archive), 'sha256': ZIP_SHA,
            'read_method': 'Pinned ZIP in RAM. Independent Linux decoding of Mach-O load commands and the symbol table, passed into the submitted checker. No executable launched or Darwin signature verified.',
            'executables': result}


if __name__ == '__main__':
    tree, files, route, script, module = read_change()
    result = {'task': 'PTDS-030-CONVERGENCE-R02-20261204 / 09H / PR 7', 'source_branch': 'candidate/0.3.0-preview.1',
              'base': BASE, 'head': HEAD, 'head_tree': rev(HEAD + '^{tree}'), 'predicted_merge_tree': tree,
              'reviewed_files': files, 'implementation_commit': route['implementing_commit'], 'implementation_tree': route['implementing_tree'],
              'three_implementation_sha256_recomputed': route['source_sha256'], 'recipe_order': inspect_recipe(script),
              'cloud_targeted_checks': check_guards(module), 'legacy_controls': old_controls(module),
              'new_signed_mac_package': 'NOT_RUN', 'signed_optical_gui': 'NOT_RUN', 'independent_auditor': 'PENDING',
              'checked_utc': datetime.now(timezone.utc).isoformat()}
    OUTPUT.write_text(json.dumps(result, indent=2) + '\n')
    print(json.dumps({'tree': tree, 'files': len(files), 'targeted_checks': len(result['cloud_targeted_checks']),
                      'legacy': {k: v['checker_result'] for k, v in result['legacy_controls']['executables'].items()}}))
