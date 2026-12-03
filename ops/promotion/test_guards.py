import unittest
from ops.promotion.guards import STACK, outputs, retained_outputs, service
from ops.promotion.state import Refused


class GuardOutputTests(unittest.TestCase):
    def test_completed_rollback_is_ready_and_in_progress_is_not(self):
        stack = {'StackName': STACK, 'StackStatus': 'UPDATE_ROLLBACK_COMPLETE', 'Outputs': [{'OutputKey': 'A', 'OutputValue': '1'}]}
        self.assertEqual(outputs(stack), {'A': '1'})
        stack['StackStatus'] = 'UPDATE_COMPLETE'
        self.assertEqual(outputs(stack), {'A': '1'})
        stack['StackStatus'] = 'UPDATE_ROLLBACK_IN_PROGRESS'
        with self.assertRaises(Refused):
            outputs(stack)

    def test_scheduled_expiry_may_change_only_to_the_approved_parameter(self):
        previous = {'RetainedIdentity': 'same', 'ScheduledExpiryUtc': '2026-11-30T14:00:00Z'}
        approved = {'DeploymentExpiresAtUtc': '2026-11-29T20:00:00Z'}
        retained_outputs(previous, {'RetainedIdentity': 'same', 'ScheduledExpiryUtc': approved['DeploymentExpiresAtUtc']}, approved)
        with self.assertRaises(Refused):
            retained_outputs(previous, {'RetainedIdentity': 'changed', 'ScheduledExpiryUtc': approved['DeploymentExpiresAtUtc']}, approved)
        with self.assertRaises(Refused):
            retained_outputs(previous, {'RetainedIdentity': 'same', 'ScheduledExpiryUtc': '2026-01-01T00:00:00Z'}, approved)

    def test_unsettled_predecessor_keeps_desired_count_and_task(self):
        value = {'serviceArn': 'svc', 'clusterArn': 'cluster', 'taskDefinition': 'task:1', 'status': 'ACTIVE',
                 'desiredCount': 1, 'runningCount': 0, 'pendingCount': 1,
                 'deployments': [{'rolloutState': 'IN_PROGRESS'}]}
        service(value, 'svc', 'cluster', 'task:1', 1, settled=False)
        with self.assertRaises(Refused):
            service(value, 'svc', 'cluster', 'task:1', 1)
        value['desiredCount'] = 0
        with self.assertRaises(Refused):
            service(value, 'svc', 'cluster', 'task:1', 1, settled=False)


class TaskSizeParameterTests(unittest.TestCase):
    """APP-216 part 2: TaskCpu/TaskMemoryMiB through an image-only promotion."""
    PREVIOUS = {'ImageDigest': 'old', 'DeploymentExpiresAtUtc': '2026-12-20T00:00:00Z', 'ServiceDesiredCount': '0', 'Operator': 'Victor'}

    def receipt(self, **values):
        return {'cloudformation_parameters': dict({'ImageDigest': 'new', 'DeploymentExpiresAtUtc': '2026-12-21T00:00:00Z',
                                                   'ServiceDesiredCount': '0', 'Operator': 'Victor'}, **values)}

    def test_an_older_stack_without_the_parameters_keeps_its_fixed_size(self):
        from ops.promotion.guards import runtime_parameters
        result = runtime_parameters(self.PREVIOUS, self.receipt(TaskCpu='2048', TaskMemoryMiB='8192'))
        self.assertEqual(result, dict(self.PREVIOUS, ImageDigest='new', DeploymentExpiresAtUtc='2026-12-21T00:00:00Z'))

    def test_a_size_never_changes_in_a_promotion(self):
        from ops.promotion.guards import runtime_parameters
        for previous, values in [(self.PREVIOUS, {'TaskCpu': '2048', 'TaskMemoryMiB': '6144'}),
                                 (self.PREVIOUS, {'TaskCpu': '1024', 'TaskMemoryMiB': '8192'}),
                                 (self.PREVIOUS, {'TaskCpu': '2048'}),
                                 (dict(self.PREVIOUS, TaskCpu='2048', TaskMemoryMiB='8192'), {'TaskCpu': '2048', 'TaskMemoryMiB': '6144'}),
                                 (dict(self.PREVIOUS, TaskCpu='2048', TaskMemoryMiB='6144'), {'TaskCpu': '2048', 'TaskMemoryMiB': '8192'})]:
            with self.subTest(previous=previous, values=values), self.assertRaisesRegex(Refused, 'non-runtime parameter changed'):
                runtime_parameters(previous, self.receipt(**values))

    def test_a_stack_with_the_parameters_keeps_them_unchanged(self):
        from ops.promotion.guards import runtime_parameters
        previous = dict(self.PREVIOUS, TaskCpu='2048', TaskMemoryMiB='6144')
        result = runtime_parameters(previous, self.receipt(TaskCpu='2048', TaskMemoryMiB='6144'))
        self.assertEqual((result['TaskCpu'], result['TaskMemoryMiB']), ('2048', '6144'))

    def test_the_fixed_size_matches_preflight(self):
        import os
        from pathlib import Path
        from unittest.mock import patch
        from ops.promotion.guards import FIXED_BEFORE_PARAMETERS
        from ops.promotion.runner import preflight
        pins = dict(GENUI_PINS_FILE=str(Path(__file__).resolve().parents[2] / 'infra/test/fixtures/pins.json'),
                    GENUI_AWS_ACCOUNT='', GENUI_RDS_HOST='', GENUI_RDS_RESOURCE_ID='')
        with patch.dict(os.environ, pins):
            self.assertEqual(FIXED_BEFORE_PARAMETERS, preflight().DEFAULTED_PARAMETERS)


class TaskSizeDeliveryRecordTests(unittest.TestCase):
    """APP-216 review BLOCKER: a CDK source change moves the infrastructure and contract digests.

    While HEAD's CDK digest differs from the one the source pin in schema_release.py names,
    infra/README.md must carry the delivery record: both digests, old and new, with the new
    ones equal to HEAD's. A later CDK edit without an updated record fails here. Once a
    reviewed release pins HEAD's CDK digest, the record is history and nothing is required.
    """

    def test_a_cdk_change_names_both_digests_and_the_held_delivery(self):
        import re
        from pathlib import Path
        from ops.promotion import schema_release
        from ops.promotion.candidate import deployment_contract_digest, infrastructure_digest
        root = Path(__file__).resolve().parents[2]
        infrastructure, contract = infrastructure_digest(root, 'HEAD'), deployment_contract_digest(root, 'HEAD')
        pinned = schema_release.REVIEWED_SCHEMA_RELEASE['infrastructure_sha256']
        if infrastructure == pinned:
            return
        text = (root / 'infra/README.md').read_text()
        self.assertIn('### Delivering the parameters (held until release H is live)', text)
        rows = {name: re.search(r'^- `' + name + r'`: `([0-9a-f]{64})` → `([0-9a-f]{64})`$', text, re.M)
                for name in ('infrastructure_sha256', 'deployment_contract_sha256')}
        self.assertTrue(all(rows.values()), 'infra/README.md names both digests, old and new')
        self.assertEqual(rows['infrastructure_sha256'].groups(), (pinned, infrastructure))
        self.assertEqual(rows['deployment_contract_sha256'][2], contract)
        self.assertNotEqual(rows['deployment_contract_sha256'][1], contract)
