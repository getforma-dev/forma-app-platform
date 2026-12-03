"""APP-237: the local harness reads the RDS pins at run time.

`harness.HOST` and `harness.RESOURCE_ID` keep their meaning for every caller
(window_requests.py, check_image.py); with no pin set, the harness and the
image check refuse before any Docker resource exists.
"""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

HERE = Path(__file__).resolve().parent
FIXTURE = HERE.parents[1] / "infra" / "test" / "fixtures" / "pins.json"
PINNED = json.loads(FIXTURE.read_text())
sys.path.insert(0, str(HERE))
import local_harness as harness  # noqa: E402


def unset(directory):
    """An environment with no pin: an empty pins file and blank variables."""
    empty = Path(directory) / "pins.json"
    empty.write_text("{}")
    return {"GENUI_PINS_FILE": str(empty), "GENUI_AWS_ACCOUNT": "", "GENUI_RDS_HOST": "", "GENUI_RDS_RESOURCE_ID": ""}


class HarnessPins(unittest.TestCase):
    def test_set_pins_are_the_harness_constants(self):
        with mock.patch.dict(os.environ, {"GENUI_PINS_FILE": str(FIXTURE), "GENUI_AWS_ACCOUNT": "", "GENUI_RDS_HOST": "",
                                          "GENUI_RDS_RESOURCE_ID": ""}):
            self.assertEqual((harness.HOST, harness.RESOURCE_ID), (PINNED["rds_host"], PINNED["rds_resource_id"]))
            manifest = json.loads(harness.manifest_bytes("00000000-0000-4000-8000-000000000009", "a" * 64, {}))
            self.assertEqual((manifest["database_host"], manifest["declared_rds_resource_id"]),
                             (PINNED["rds_host"], PINNED["rds_resource_id"]))
            roles = [tenant["role_arn"] for tenant in harness.synthetic_storage()["tenants"]]
            self.assertTrue(roles and all(arn.startswith("arn:aws:iam::%s:role/" % PINNED["aws_account"]) for arn in roles))

    def test_environment_values_are_used(self):
        host = "other-db.abcdefghijkl.us-east-1.rds.amazonaws.com"
        with tempfile.TemporaryDirectory() as directory, \
                mock.patch.dict(os.environ, dict(unset(directory), GENUI_RDS_HOST=host, GENUI_RDS_RESOURCE_ID="db-" + "B" * 26)):
            self.assertEqual((harness.HOST, harness.RESOURCE_ID), (host, "db-" + "B" * 26))

    def test_unset_or_mismatched_pins_are_refused(self):
        with tempfile.TemporaryDirectory() as directory, mock.patch.dict(os.environ, unset(directory)):
            for name in ("HOST", "RESOURCE_ID"):
                with self.assertRaisesRegex(harness._COMMON.PinError, "is not set"):
                    getattr(harness, name)
        with mock.patch.dict(os.environ, {"GENUI_PINS_FILE": str(FIXTURE), "GENUI_RDS_HOST": "x-db.abc.us-east-1.rds.amazonaws.com"}):
            with self.assertRaisesRegex(harness._COMMON.PinError, "disagree"):
                harness.HOST
        with self.assertRaises(AttributeError):
            harness.NOT_A_PIN

    def test_harness_and_image_check_refuse_before_docker_when_unset(self):
        with tempfile.TemporaryDirectory() as directory:
            env = dict(unset(directory), PATH="/nonexistent")  # no docker on PATH: refusal must come first
            for script in ("local_harness.py", "check_image.py"):
                result = subprocess.run([sys.executable, "-I", str(HERE / script), "--image", "none", "--output",
                                         str(Path(directory) / "report.json")], capture_output=True, text=True, env=env)
                self.assertEqual(result.returncode, 2, script + result.stderr)
                self.assertIn("refused: aws_account is not set", result.stderr, script)
                self.assertFalse((Path(directory) / "report.json").exists(), script)

    def test_harness_and_image_check_refuse_before_docker_when_only_resource_id_is_unset(self):
        with tempfile.TemporaryDirectory() as directory:
            env = dict(unset(directory), PATH="/nonexistent", GENUI_AWS_ACCOUNT=PINNED["aws_account"],
                       GENUI_RDS_HOST=PINNED["rds_host"])
            for script in ("local_harness.py", "check_image.py"):
                result = subprocess.run([sys.executable, "-I", str(HERE / script), "--image", "none", "--output",
                                         str(Path(directory) / "report.json")], capture_output=True, text=True, env=env)
                self.assertEqual(result.returncode, 2, script + result.stderr)
                self.assertIn("refused: rds_resource_id is not set", result.stderr, script)
                self.assertFalse((Path(directory) / "report.json").exists(), script)


if __name__ == "__main__":
    unittest.main()
