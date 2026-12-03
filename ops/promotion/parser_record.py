"""The parser release record in the activation preflight (ADR-009 D9.1; APP-087 m1, m5).

`prepare` is a promotion's activation preflight: it runs before the lease, the
reservation and the change set. There the exact service image's
`parser-manifest.json` (the bundle's `parser-manifest-service.json`, whose
bytes `build.json` binds and whose parser identity the operator image must
equal) is put to `scripts/check-parser-record.py`. That script admits it only
if a committed record names these guest, host and source digests and the
GitHub API confirms the record's `push` run of `parser-release.yml` and its
artifact. The call needs an authenticated `gh` (the job's `GH_TOKEN`). It never
passes `--github-api-fixture`, and an answer that was not verified through the
GitHub API never admits.

`ENFORCED` is the one switch. While it is False the verdict is written into the
prepared packet and to the job log, and the promotion continues. Set it True
in the reviewed change that follows the first promotion whose packet shows
`admitted: true`; from then on an image whose manifest has no verified record
is refused before anything is reserved. Arming it carries a duty: a record can
be verified only while its run's artifact exists (90 days), so a fresh record
must be committed before the last one expires, and after any change to
`parser/`, its toolchain or its base image.

`compiled_cold` is the m1 check. Cargo prints `Compiling parser-guest` and
`Compiling parser-host` only when it builds them; a parser stage that reused a
cached layer or a stale target directory prints neither. The release build
requires both lines in the service image's build log, so stale parser output
cannot reach a release image under a new sources digest.
"""
import json
from pathlib import Path
import re
import subprocess
import sys

from .state import require

ROOT = Path(__file__).resolve().parents[2]
CHECK = ROOT / 'scripts/check-parser-record.py'
ENFORCED = False
TIMEOUT_SECONDS = 900
HEX = re.compile(r'[0-9a-f]{64}')
REASON = re.compile(r'[a-z0-9_]{1,64}')
RUN_URL = re.compile(r'https://github\.com/getforma-dev/forma-app-platform/actions/runs/\d{1,20}/attempts/\d{1,6}')
COMPILED = tuple(re.compile(r'^(?:#\d+ [\d.]+)?\s+Compiling parser-%s v\S+ \(/source/parser/%s\)$' % (name, name), re.MULTILINE)
                 for name in ('guest', 'host'))


def compiled_cold(log):
    """True only if this build log shows cargo compiling both parser crates at the image's fixed paths."""
    return all(pattern.search(log) for pattern in COMPILED)


def verdict(manifest, records=None, run=subprocess.run):
    """What check-parser-record.py says about this manifest, reduced to public-safe fields."""
    command = [sys.executable, '-I', str(CHECK), '--manifest', str(manifest)]
    if records is not None:
        command += ['--records', str(records)]
    result = {'admitted': False, 'reasons': [], 'wasm_sha256': None, 'host_sha256': None, 'run_url': None}
    try:
        done = run(command, capture_output=True, timeout=TIMEOUT_SECONDS)
    except (OSError, subprocess.TimeoutExpired):
        return dict(result, reasons=['check_unavailable'])
    try:
        document = json.loads(done.stdout)
    except ValueError:
        document = None
    if not isinstance(document, dict) or not isinstance(document.get('reasons'), list):
        return dict(result, reasons=['check_output_unreadable'])
    reasons = sorted({reason if isinstance(reason, str) and REASON.fullmatch(reason) else 'check_reason_unreadable'
                      for reason in document['reasons']})[:16]
    for key in ('wasm_sha256', 'host_sha256'):
        value = document.get(key)
        result[key] = value if isinstance(value, str) and HEX.fullmatch(value) else None
    url = document.get('run_url')
    result['run_url'] = url if isinstance(url, str) and RUN_URL.fullmatch(url) else None
    claimed = done.returncode == 0 and document.get('admitted') is True and not reasons
    if claimed and document.get('origin_verification') != 'github-api':
        reasons.append('origin_not_github_api')
    if claimed and result['run_url'] is None:
        reasons.append('run_url_unreadable')
    admitted = claimed and not reasons
    if not admitted and not reasons:
        reasons = ['check_not_admitted']
    return dict(result, admitted=admitted, reasons=reasons)


def gate(manifest, records=None, run=subprocess.run, enforced=None):
    """The preflight step: the verdict, refused when the switch is on and the image has no verified record."""
    enforced = ENFORCED if enforced is None else enforced
    result = dict(verdict(manifest, records, run), enforced=enforced)
    require(result['admitted'] or not enforced, 'parser record refused: ' + ', '.join(result['reasons']))
    if not result['admitted']:
        print('PARSER_RECORD_NOT_ENFORCED: the service image has no verified parser record ('
              + ', '.join(result['reasons']) + '); the promotion continues.', file=sys.stderr)
    return result
