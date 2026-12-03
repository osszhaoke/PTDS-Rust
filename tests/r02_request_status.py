"""B1-IR-001 same assertions for frozen and repaired hosts, synthetic spaces only."""
import base64
import copy
import hashlib
import json
from pathlib import Path
import sqlite3
import sys
import traceback

from r02_ocr_journey import B, Host, SELECTED, edit, image_dimensions


def main():
    cfg = json.loads(Path(sys.argv[1]).read_text())
    out, binary = Path(cfg['output']), Path(cfg['binary'])
    assert out.parent == B / 'journeys'
    assert hashlib.sha256(binary.read_bytes()).hexdigest() == cfg['binary_sha256']
    out.mkdir()
    space = B / 'spaces' / out.name
    assert not space.exists()
    raw = json.loads(Path(cfg['ocr_response']).read_text())
    clients, checks, observed = [], [], {}
    report = {'classification': 'AUTHOR_ENGINEERING', 'human': 'NOT_RUN',
              'space': str(space), 'checks': checks, 'observed': observed}

    def check(name, ok):
        checks.append({'case': name, 'passed': bool(ok)})

    def start(mode, label):
        folder = out / label
        folder.mkdir()
        h = Host(binary, mode, space, folder)
        clients.append(h)
        return h

    def sql(statement, params=()):
        with sqlite3.connect(space / 'space.sqlite3') as c:
            return c.execute(statement, params).fetchall()

    def audit_count(rid):
        return sql("SELECT count(*) FROM access_event WHERE operation='REQUEST_STATUS' AND scope=?", (rid,))[0][0]

    def lookup(h, rid, label, expected, receipt=None):
        before = audit_count(rid)
        result = h.call({'op': 'request', 'request_id': rid})['request']
        observed[label] = result
        check(label, result['state'] == expected and result['request_id'] == rid
              and (receipt is None or result.get('receipt') == receipt))
        check(label + '_audited', audit_count(rid) == before + 1)
        return result

    def begin(h):
        image = SELECTED['images'][0]
        return h.call({'op': 'begin', 'image_id': image['id'],
                       'decoded_dimensions': image_dimensions(image)})

    def result(h, job):
        candidate = copy.deepcopy(raw)
        candidate['request_id'] = job['job_id']
        return h.call({'op': 'result', 'job_id': job['job_id'], 'worker_result': candidate})

    def audit_denied(h, rid, label):
        sql("CREATE TRIGGER fix_query_denied BEFORE INSERT ON access_event WHEN new.operation='REQUEST_STATUS' BEGIN SELECT RAISE(ABORT,'synthetic'); END")
        try:
            h.send({'op': 'request', 'request_id': rid})
            response = h.read()
            observed[label] = response
            check(label, response == {'event': 'ERROR', 'code': 'AUDIT_UNAVAILABLE',
                                      'request_action': 'QUERY_ORIGINAL_REQUEST_IF_OUTCOME_UNKNOWN'})
        finally:
            sql('DROP TRIGGER fix_query_denied')

    try:
        h = start('create', 'first')
        job = begin(h)
        lookup(h, job['job_id'], 'worker_pending', 'PENDING')
        audit_denied(h, job['job_id'], 'worker_pending_audit_failure')
        preview = result(h, job)
        rid = preview['request_id']
        p = lookup(h, rid, 'preview_pending', 'PENDING')
        check('preview_is_volatile', p.get('durability') == 'VOLATILE')
        audit_denied(h, rid, 'preview_audit_failure')
        edit(h, 1, '1500')
        edit(h, 2, '101.25')
        dto = h.call({'op': 'review'})['dto']
        saved = h.call({'op': 'confirm', 'response': dto['response']})
        receipt = saved['receipt']
        observed['saved'] = saved
        check('committed', saved['event'] == 'COMMITTED' and receipt['request_id'] == rid)
        lookup(h, rid, 'immediate_same_session', 'COMMITTED', receipt)
        audit_denied(h, rid, 'committed_same_session_audit_failure')
        lookup(h, rid, 'audit_recovered_original_request', 'COMMITTED', receipt)
        rows = h.call({'op': 'page', 'offset': '0'})['rows']
        check('two_saved_rows', len(rows) == 2)
        lookup(h, rid, 'after_page', 'COMMITTED', receipt)
        source = h.call({'op': 'source', 'source_id': receipt['source_id']})
        commit = source['metadata']['commits'][0]
        check('original_edits_receipt_preserved', commit['receipt'] == receipt
              and commit['confirmation']['candidate']['rows'][0]['value'] == '1500'
              and bool(commit['confirmation']['candidate']['edits'])
              and base64.b64decode(source['original_base64']) == Path(SELECTED['images'][0]['path']).read_bytes())
        lookup(h, rid, 'after_source', 'COMMITTED', receipt)
        h.call({'op': 'confirm', 'response': dto['response']}, 'REVIEW_UNKNOWN')
        lookup(h, rid, 'after_duplicate_confirmation', 'COMMITTED', receipt)
        check('duplicate_confirmation_no_new_save', len(h.call({'op': 'page', 'offset': '0'})['rows']) == 2)
        check('cancel_too_late', h.call({'op': 'cancel'})['state'] == 'TOO_LATE_COMMITTED')
        lookup(h, rid, 'after_cancel', 'COMMITTED', receipt)
        cancelled = result(h, begin(h))['request_id']
        h.call({'op': 'cancel'})
        lookup(h, cancelled, 'cancelled_unsubmitted', 'ABSENT_CONFIRMED')
        failed = result(h, begin(h))['request_id']
        edit(h, 1, '1025')
        edit(h, 2, '101.25')
        failure_dto = h.call({'op': 'review'})['dto']
        sql("CREATE TRIGGER fix_save_denied BEFORE INSERT ON access_event WHEN new.operation='SAVE' BEGIN SELECT RAISE(ABORT,'synthetic'); END")
        try:
            h.call({'op': 'confirm', 'response': failure_dto['response']}, 'AUDIT_UNAVAILABLE')
        finally:
            sql('DROP TRIGGER fix_save_denied')
        pending = lookup(h, failed, 'precommit_failure', 'PENDING')
        check('failed_save_only_uncommitted_candidate', pending.get('stage') == 'PREVIEW_UNCOMMITTED'
              and pending.get('receipt') is None and pending.get('durability') == 'VOLATILE')
        check('failed_save_no_half_package', all(sql('SELECT count(*) FROM ' + table)[0][0] == count
              for table, count in [('source', 1), ('observation', 2), ('receipt', 1), ('confirmation', 1)]))
        h.call({'op': 'confirm', 'response': failure_dto['response']}, 'REVIEW_UNKNOWN')
        h.call({'op': 'cancel'})
        lookup(h, failed, 'failed_then_cancelled', 'ABSENT_CONFIRMED')
        first_exit = h.quit()
        q = start('open-existing', 'reopen')
        check('new_process_after_normal_exit', first_exit['normal'] and q.p.pid != h.p.pid)
        lookup(q, rid, 'after_reopen', 'COMMITTED', receipt)
        lookup(q, failed, 'failed_after_reopen', 'ABSENT_CONFIRMED')
        q.call({'op': 'confirm', 'response': dto['response']}, 'REVIEW_UNKNOWN')
        check('reopened_two_rows', len(q.call({'op': 'page', 'offset': '0'})['rows']) == 2)
        q.quit()
    except Exception:
        report['harness_error'] = traceback.format_exc()
    finally:
        report['terminals'] = [h.close() for h in clients]
    report['status'] = 'PASS' if checks and all(x['passed'] for x in checks) and 'harness_error' not in report else 'FAIL'
    (out / 'results.json').write_text(json.dumps(report, ensure_ascii=False, indent=2) + '\n')
    print(json.dumps({'status': report['status'], 'checks': len(checks),
                      'failed': [x['case'] for x in checks if not x['passed']],
                      'harness_error': report.get('harness_error'), 'output': str(out)}))
    return int(report['status'] != 'PASS')


if __name__ == '__main__':
    sys.exit(main())
