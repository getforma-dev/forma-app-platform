"""The beta deployment's fixed identity, shared by the infra operator scripts.

preflight.py, window_requests.py and readonly_snapshot.py load this file by
its path beside them (importlib), never through ``sys.path``, so they also
run under ``python3 -I``. No AWS call.

APP-237: the AWS account and the qualification database's identifiers are
not written in the repository. They are read at run time from environment
variables or from one private, gitignored JSON file (infra/pins.local.json by
default; copy infra/pins.example.json). The scripts still refuse any other
account or database: the pinned value is compared with what AWS reports
exactly as before. A missing, malformed or contradictory pin is refused with
a message that names where to set it.
"""
import json
import os
from pathlib import Path
import re

REGION = 'us-east-1'
HOSTNAME = 'beta.getforma.dev'
STACK = 'GenuiSyntheticFoundation'

PINS_FILE_ENV = 'GENUI_PINS_FILE'
DEFAULT_PINS_FILE = Path(__file__).resolve().parents[1] / 'pins.local.json'
EXAMPLE_PINS_FILE = Path(__file__).resolve().parents[1] / 'pins.example.json'
# name in the pins file -> (environment variable, exact shape)
PINS = {
    'aws_account': ('GENUI_AWS_ACCOUNT', r'[0-9]{12}'),
    'rds_host': ('GENUI_RDS_HOST', r'[a-z0-9-]{1,63}\.[a-z0-9]{1,63}\.' + re.escape(REGION) + r'\.rds\.amazonaws\.com'),
    'rds_resource_id': ('GENUI_RDS_RESOURCE_ID', r'db-[A-Z0-9]{26}'),
}


class PinError(ValueError):
    """A deployment pin is unset, malformed or set two different ways."""


def _pins_file(environ):
    named = environ.get(PINS_FILE_ENV)
    path = Path(named) if named else DEFAULT_PINS_FILE
    if not path.exists():
        if named:
            raise PinError('%s names %s, which does not exist' % (PINS_FILE_ENV, path))
        return {}
    try:
        document = json.loads(path.read_text())
    except ValueError as error:
        raise PinError('%s is not valid JSON: %s' % (path, error)) from None
    if not isinstance(document, dict) or not set(document) <= set(PINS):
        raise PinError('%s must be one JSON object with only the keys %s' % (path, ', '.join(sorted(PINS))))
    return {key: value for key, value in document.items() if value is not None}


def pin(name, environ=None):
    """The value of one pin, from its environment variable or the pins file.

    Set both ways, the two must agree. Unset, malformed or contradictory is
    refused (PinError), never guessed.
    """
    environ = os.environ if environ is None else environ
    variable, shape = PINS[name]
    from_env = environ.get(variable) or None
    from_file = _pins_file(environ).get(name)
    if from_env is not None and from_file is not None and from_env != from_file:
        raise PinError('%s and "%s" in the pins file disagree; set one value; stop' % (variable, name))
    value = from_env if from_env is not None else from_file
    if value is None:
        raise PinError('%s is not set: export %s or put "%s" in %s (copy %s; or name another file with %s)'
                       % (name, variable, name, DEFAULT_PINS_FILE, EXAMPLE_PINS_FILE.name, PINS_FILE_ENV))
    if not isinstance(value, str) or re.fullmatch(shape, value) is None:
        raise PinError('%s is not a valid %s; check %s or the pins file' % (name, name.replace('_', ' '), variable))
    return value


def __getattr__(name):
    # Read on first use, so loading this file for REGION or STACK never needs the pins.
    if name == 'ACCOUNT':
        return pin('aws_account')
    raise AttributeError(name)
