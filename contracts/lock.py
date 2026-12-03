"""Verify edition artifacts without modifying frozen design evidence."""
import hashlib
import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
LOCK = ROOT / "contracts/implementation-lock.json"
SOURCE = "design/forma-generative-app-platform-v2/SHARED-CONTRACTS.md"
DEMO_LOCK = "design/forma-northstar-demo/platform-contract-lock.json"
SOURCE_SHA = "f209ccb05aa895080c6fd424fe979d65f276959536ee7d57b371428e1d049fd5"
EDITION = "impl-2026-12-03.2"
# Each prior edition's lock file and the fixture identities it locked. Its fixtures are retained
# byte-identically under contracts/fixtures/<edition>/ and must keep these identities (ADR-002).
RETAINED = {
    "impl-2026-12-03.1": {
        "lock_sha256": "b03676341d53e420c6eeb7ff47da593c1a415ed66d5eb414a4ec9ddb48ef9f25",
        "artifacts": {
            "contracts/fixtures/impl-2026-12-03.1/canonical-vectors.json": "eb9a4501813c8c90d8fbb756179a64074dd2df0a31883f39e995601afa9354f9",
            "contracts/fixtures/impl-2026-12-03.1/command-recovery.json": "b2539b15b32c7086576bd42aed824d823e5fa4c8ed2f40ed57637cdf79d14ecf",
            "contracts/fixtures/impl-2026-12-03.1/keyed-review.json": "2453c817289ea9e0d35627c94464ede2fe2a92c4f3db6189542c0da29e0c0b30",
            "contracts/fixtures/impl-2026-12-03.1/locked-entry.json": "19aafb2385f441e964ded0d8a9c1a5e86558b19a31d40c59cd6c5fe1a637820d",
            "contracts/fixtures/impl-2026-12-03.1/negative-vectors.json": "3398976d5451cbdac95b90bdf9af7241e51c4b583da9a12e4561dfa2161e4b4d",
            "contracts/fixtures/impl-2026-12-03.1/northstar.json": "d9acfd8f399d20ea6dbcabc72dca1437c802a1565ca7119c6dd53587b14e1480",
            "contracts/fixtures/impl-2026-12-03.1/participation.json": "6bae4550b4ddbbdc5ed092929040fe2420f7352b13de303b88fbe92c968bbe64",
            "contracts/fixtures/impl-2026-12-03.1/shared-v1/query-receipt.json": "ccca53f58e24f5ce26e63bf057b58aea9292a8bc8c01d4f77877ead39510bc69",
            "contracts/fixtures/impl-2026-12-03.1/spend-review.json": "186162da87532f368ed3c74faafc46c04780cc7331c095dc92f729bead0f0851",
            "contracts/fixtures/impl-2026-12-03.1/stored/expense-claims-d70710d3.json": "446e5485a97b1a261b4c5ca6ee6836aee99f43e14140e61f3b41a3dfc97bd059",
        },
    },
    "impl-2026-12-02.1": {
        "lock_sha256": "824cb7dfea9b43263756ca78b54db5fcf7b9b6801948db93a16297e091c55473",
        "artifacts": {
            "contracts/fixtures/impl-2026-12-02.1/canonical-vectors.json": "eb9a4501813c8c90d8fbb756179a64074dd2df0a31883f39e995601afa9354f9",
            "contracts/fixtures/impl-2026-12-02.1/command-recovery.json": "b2539b15b32c7086576bd42aed824d823e5fa4c8ed2f40ed57637cdf79d14ecf",
            "contracts/fixtures/impl-2026-12-02.1/locked-entry.json": "19aafb2385f441e964ded0d8a9c1a5e86558b19a31d40c59cd6c5fe1a637820d",
            "contracts/fixtures/impl-2026-12-02.1/negative-vectors.json": "dd1d86ae15522d8e9100aca2113c99d87842abb6f9a6361e5e474e2bfc607692",
            "contracts/fixtures/impl-2026-12-02.1/northstar.json": "d9acfd8f399d20ea6dbcabc72dca1437c802a1565ca7119c6dd53587b14e1480",
            "contracts/fixtures/impl-2026-12-02.1/participation.json": "6bae4550b4ddbbdc5ed092929040fe2420f7352b13de303b88fbe92c968bbe64",
            "contracts/fixtures/impl-2026-12-02.1/shared-v1/query-receipt.json": "ccca53f58e24f5ce26e63bf057b58aea9292a8bc8c01d4f77877ead39510bc69",
            "contracts/fixtures/impl-2026-12-02.1/spend-review.json": "186162da87532f368ed3c74faafc46c04780cc7331c095dc92f729bead0f0851",
            "contracts/fixtures/impl-2026-12-02.1/stored/expense-claims-d70710d3.json": "446e5485a97b1a261b4c5ca6ee6836aee99f43e14140e61f3b41a3dfc97bd059",
        },
    },
    "impl-2026-11-14.2": {
        "lock_sha256": "9742b1a0461f70f6c08ce2672faf375f97fc763045b0371a7329ee9bbfc83f3e",
        "artifacts": {
            "contracts/fixtures/impl-2026-11-14.2/canonical-vectors.json": "eb9a4501813c8c90d8fbb756179a64074dd2df0a31883f39e995601afa9354f9",
            "contracts/fixtures/impl-2026-11-14.2/command-recovery.json": "b2539b15b32c7086576bd42aed824d823e5fa4c8ed2f40ed57637cdf79d14ecf",
            "contracts/fixtures/impl-2026-11-14.2/negative-vectors.json": "b56e6e0995d7e25946ec2bbee3079d6f9fccc83098dee3125fa8cd8366328a52",
            "contracts/fixtures/impl-2026-11-14.2/northstar.json": "d9acfd8f399d20ea6dbcabc72dca1437c802a1565ca7119c6dd53587b14e1480",
            "contracts/fixtures/impl-2026-11-14.2/participation.json": "6bae4550b4ddbbdc5ed092929040fe2420f7352b13de303b88fbe92c968bbe64",
            "contracts/fixtures/impl-2026-11-14.2/shared-v1/query-receipt.json": "ccca53f58e24f5ce26e63bf057b58aea9292a8bc8c01d4f77877ead39510bc69",
            "contracts/fixtures/impl-2026-11-14.2/spend-review.json": "186162da87532f368ed3c74faafc46c04780cc7331c095dc92f729bead0f0851",
            "contracts/fixtures/impl-2026-11-14.2/stored/expense-claims-d70710d3.json": "446e5485a97b1a261b4c5ca6ee6836aee99f43e14140e61f3b41a3dfc97bd059",
        },
    },
    "impl-2026-11-14.1": {
        "lock_sha256": "a9f19dd15396b011711260b1f61067f5ea5d0210aa8e3599b5c1e6e84d2989f9",
        "artifacts": {
            "contracts/fixtures/impl-2026-11-14.1/canonical-vectors.json": "eb9a4501813c8c90d8fbb756179a64074dd2df0a31883f39e995601afa9354f9",
            "contracts/fixtures/impl-2026-11-14.1/command-recovery.json": "b2539b15b32c7086576bd42aed824d823e5fa4c8ed2f40ed57637cdf79d14ecf",
            "contracts/fixtures/impl-2026-11-14.1/negative-vectors.json": "941ab5880f5b09278f8a07a9db1ed5f64fad1911c95909573400590be4645d46",
            "contracts/fixtures/impl-2026-11-14.1/northstar.json": "d9acfd8f399d20ea6dbcabc72dca1437c802a1565ca7119c6dd53587b14e1480",
            "contracts/fixtures/impl-2026-11-14.1/shared-v1/query-receipt.json": "ccca53f58e24f5ce26e63bf057b58aea9292a8bc8c01d4f77877ead39510bc69",
            "contracts/fixtures/impl-2026-11-14.1/spend-review.json": "186162da87532f368ed3c74faafc46c04780cc7331c095dc92f729bead0f0851",
            "contracts/fixtures/impl-2026-11-14.1/stored/expense-claims-d70710d3.json": "446e5485a97b1a261b4c5ca6ee6836aee99f43e14140e61f3b41a3dfc97bd059",
        },
    },
    "impl-2026-11-01.2": {
        "lock_sha256": "8c237e12600e35fb9b48e555ee190942507419380574b1a82364e4841b7679cd",
        "artifacts": {
            "contracts/fixtures/impl-2026-11-01.2/canonical-vectors.json": "eb9a4501813c8c90d8fbb756179a64074dd2df0a31883f39e995601afa9354f9",
            "contracts/fixtures/impl-2026-11-01.2/command-recovery.json": "b2539b15b32c7086576bd42aed824d823e5fa4c8ed2f40ed57637cdf79d14ecf",
            "contracts/fixtures/impl-2026-11-01.2/negative-vectors.json": "315a9d32e91dbeaf21c0ad3ec6f8e882315e46ef23b7db4c3c47f4b161ae1cbc",
            "contracts/fixtures/impl-2026-11-01.2/northstar.json": "d9acfd8f399d20ea6dbcabc72dca1437c802a1565ca7119c6dd53587b14e1480",
            "contracts/fixtures/impl-2026-11-01.2/shared-v1/query-receipt.json": "ccca53f58e24f5ce26e63bf057b58aea9292a8bc8c01d4f77877ead39510bc69",
            "contracts/fixtures/impl-2026-11-01.2/spend-review.json": "186162da87532f368ed3c74faafc46c04780cc7331c095dc92f729bead0f0851",
            "contracts/fixtures/impl-2026-11-01.2/stored/expense-claims-d70710d3.json": "446e5485a97b1a261b4c5ca6ee6836aee99f43e14140e61f3b41a3dfc97bd059",
        },
    },
    "impl-2026-10-29.3": {
        "lock_sha256": "0e3024b1054b4e065e75e1308aa583f2ab6aec28ec95d536cc379061fc989a50",
        "artifacts": {
            "contracts/fixtures/impl-2026-10-29.3/canonical-vectors.json": "eb9a4501813c8c90d8fbb756179a64074dd2df0a31883f39e995601afa9354f9",
            "contracts/fixtures/impl-2026-10-29.3/command-recovery.json": "b2539b15b32c7086576bd42aed824d823e5fa4c8ed2f40ed57637cdf79d14ecf",
            "contracts/fixtures/impl-2026-10-29.3/negative-vectors.json": "315a9d32e91dbeaf21c0ad3ec6f8e882315e46ef23b7db4c3c47f4b161ae1cbc",
            "contracts/fixtures/impl-2026-10-29.3/northstar.json": "d9acfd8f399d20ea6dbcabc72dca1437c802a1565ca7119c6dd53587b14e1480",
            "contracts/fixtures/impl-2026-10-29.3/spend-review.json": "186162da87532f368ed3c74faafc46c04780cc7331c095dc92f729bead0f0851",
        },
    },
    "impl-2026-10-29.2": {
        "lock_sha256": "c1c1c80d7e327c53e2558da37befb97c9dbf6900bed56225e17518f79d952923",
        "artifacts": {
            "contracts/fixtures/impl-2026-10-29.2/canonical-vectors.json": "eb9a4501813c8c90d8fbb756179a64074dd2df0a31883f39e995601afa9354f9",
            "contracts/fixtures/impl-2026-10-29.2/negative-vectors.json": "315a9d32e91dbeaf21c0ad3ec6f8e882315e46ef23b7db4c3c47f4b161ae1cbc",
            "contracts/fixtures/impl-2026-10-29.2/northstar.json": "d9acfd8f399d20ea6dbcabc72dca1437c802a1565ca7119c6dd53587b14e1480",
            "contracts/fixtures/impl-2026-10-29.2/spend-review.json": "186162da87532f368ed3c74faafc46c04780cc7331c095dc92f729bead0f0851"
        },
    },
    "impl-2026-10-28.1": {
        "lock_sha256": "9bf0bc694bd75ea7a370c9b852809f53c4a312978fe31bb4ce61e5a4e6569a45",
        "artifacts": {
            "contracts/fixtures/impl-2026-10-28.1/canonical-vectors.json": "33b46ff5970bdcd5259f23bdb5e9a7fcda4c5eeffebe93e0fedfebf5f661203d",
            "contracts/fixtures/impl-2026-10-28.1/negative-vectors.json": "089e9a3017adda324a2a150fb68d5aa497889cd104d2f7096b9128d520764e75",
            "contracts/fixtures/impl-2026-10-28.1/northstar.json": "45639ea369193d60f45fbafbe6c3aad648881017df57615bdf89bd501dfdd592",
            "contracts/fixtures/impl-2026-10-28.1/spend-review.json": "4a4581f5a7fcfec867070584a00b0fbebdf33558fffe538eec35f97f72aa5650",
        },
    },
}


def sha(path):
    return hashlib.sha256((ROOT / path).read_bytes()).hexdigest()


def expected():
    assert sha(SOURCE) == SOURCE_SHA, "Frozen shared source changed"
    original = json.loads((ROOT / DEMO_LOCK).read_text())
    assert original["contract_edition"] == "prep-2026-10-22.1" and original["sha256"] == SOURCE_SHA, "Frozen companion lock changed"
    for edition in RETAINED.values():
        for path, identity in edition["artifacts"].items():
            assert sha(path) == identity, f"Retained edition artifact changed: {path}"
    files = sorted(str(p.relative_to(ROOT)) for p in (ROOT / "contracts").glob("*") if p.is_file() and p.name != LOCK.name)
    files += sorted(str(p.relative_to(ROOT)) for p in (ROOT / "contracts/fixtures").rglob("*.json"))
    files += ["docs/architecture/ADR-002-CONTRACT-EDITION.md", "docs/architecture/ADR-009-PHASE-2-DATA-PLANE.md",
              "evidence/APP-002/dependencies.json", ".github/workflows/contracts.yml"]
    return {"edition": EDITION, "source_edition": "prep-2026-10-22.1", "status": "synthetic contract qualification; not runtime authorization or persistence",
            "canonical_encoding": "forma-json-v1", "sources": {SOURCE: SOURCE_SHA, DEMO_LOCK: sha(DEMO_LOCK)},
            "retained_editions": RETAINED, "artifacts": {path: sha(path) for path in sorted(files)}}


if __name__ == "__main__":
    if len(sys.argv) != 2 or sys.argv[1] not in ("write", "check"):
        raise SystemExit("Usage: python contracts/lock.py write|check")
    value = expected()
    if sys.argv[1] == "write":
        LOCK.write_text(json.dumps(value, indent=2) + "\n")
        print("Wrote implementation edition lock")
    else:
        assert json.loads(LOCK.read_text()) == value, "Contract lock stale or artifact drifted; review changes before regenerating"
        print(f"Contract edition {EDITION} lock matches {len(value['artifacts'])} artifacts, "
              f"{sum(len(e['artifacts']) for e in RETAINED.values())} artifacts of {len(RETAINED)} retained editions and both frozen source identities")
