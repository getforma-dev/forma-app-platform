import os
from pathlib import Path
# APP-237: these fixtures are written for the deployment pins in infra/test/fixtures/pins.json.
os.environ.update(GENUI_PINS_FILE=str(Path(__file__).resolve().parents[2] / "infra/test/fixtures/pins.json"),
                  GENUI_AWS_ACCOUNT="", GENUI_RDS_HOST="", GENUI_RDS_RESOURCE_ID="")
import copy
from datetime import datetime, timedelta, timezone
import importlib.util
import json
import os
import re
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

PATH = Path(__file__).parents[1] / 'scripts/preflight.py'
spec = importlib.util.spec_from_file_location('preflight', PATH)
preflight = importlib.util.module_from_spec(spec)
spec.loader.exec_module(preflight)
NOW = datetime(2026, 10, 28, 12, tzinfo=timezone.utc)
# ADR-003 amendment 2026-10-30: the stack's provider capability secret (an output).
CAPABILITY_SECRET = 'arn:aws:secretsmanager:us-east-1:877573132739:secret:ProviderCapabilities-AbCdEf'
# APP-078 B1: the stack's hosted sign-in configuration secret (an output).
AUTH_SECRET = 'arn:aws:secretsmanager:us-east-1:877573132739:secret:AuthConfiguration-GhIjKl'
# ADR-011 pitch (APP-093, APP-100): the composer's model key and the Slack app's fields.
COMPOSER_SECRET = 'arn:aws:secretsmanager:us-east-1:877573132739:secret:ComposerModel-MnOpQr'
SLACK_SECRET = 'arn:aws:secretsmanager:us-east-1:877573132739:secret:SlackApp-StUvWx'
INJECTED = [{'name': 'GENUI_PROVIDER_CAPABILITIES_JSON', 'valueFrom': CAPABILITY_SECRET},
            {'name': 'GENUI_AUTH_CONFIGURATION_JSON', 'valueFrom': AUTH_SECRET},
            {'name': 'ANTHROPIC_API_KEY', 'valueFrom': COMPOSER_SECRET},
            {'name': 'SLACK_BOT_TOKEN', 'valueFrom': SLACK_SECRET + ':bot_token::'},
            {'name': 'SLACK_SIGNING_SECRET', 'valueFrom': SLACK_SECRET + ':signing_secret::'}]
RETIRED = 'arn:aws:secretsmanager:us-east-1:877573132739:secret:genui-qualification-fixture-Abc123'


def rollback_definition(outputs, config):
    """APP-076 G11: the deny-all revision, the live container without its secrets."""
    return {'taskDefinitionArn': outputs['RollbackTaskDefinition'], 'runtimePlatform': {'cpuArchitecture': config['image_architecture']},
            'cpu': '2048', 'memory': '8192',
            'containerDefinitions': [{'name': 'workspace', 'image': config['image_digest'], 'secrets': [],
                                      'environment': [{'name': 'GENUI_RUNTIME_CONFIG_FILE', 'value': '/run/genui/credentials.json'}]}]}


def inputs(now=NOW):
    config = {'window_id': '00000000-0000-4000-8000-000000000001', 'account': '877573132739', 'region': 'us-east-1',
              'hostname': 'beta.getforma.dev', 'operator': 'Synthetic test operator', 'ingress_mode': 'operator',
              'operator_ipv4_cidr': '8.8.8.8/32', 'deployment_expires_at_utc': (now + timedelta(hours=48)).strftime('%Y-%m-%dT%H:%M:%SZ'),
              'tls_certificate_arn': 'arn:aws:acm:us-east-1:877573132739:certificate/00000000-0000-4000-8000-000000000001',
              'image_digest': '877573132739.dkr.ecr.us-east-1.amazonaws.com/genui@sha256:' + 'a' * 64,
              'image_architecture': 'ARM64', 'service_desired_count': 0, 'extra_task_hours': 2}
    ledger = {'schema_version': 1, 'scope': 'genui-beta-incremental', 'months': {}, 'windows': {}}
    for month in preflight.months_between(now, now + timedelta(hours=49)):
        ledger['months'][month] = {'reconciled_at_utc': now.strftime('%Y-%m-%dT%H:%M:%SZ'), 'basis': 'Synthetic fixture, not AWS billing evidence',
                                   'prior_extra_spend_cents': 0, 'variable_reserve_cents': 1000,
                                   'auth_spent_or_reserved_cents': 500, 'unallocated_cents': 2500}
    return config, ledger


class Preflight(unittest.TestCase):
    def activation_fixture(self):
        config, ledger = inputs(); config['service_desired_count'] = 1
        _, report = preflight.reserve(config, ledger, NOW)
        outputs = {'DeploymentExpiryScheduleArn': 'arn:aws:scheduler:us-east-1:877573132739:schedule/owned-group/expiry',
                   'DeploymentExpiryGroup': 'owned-group', 'DeploymentExpiryRoleArn': 'arn:aws:iam::877573132739:role/owned-expiry',
                   'ClusterName': 'owned-cluster', 'ServiceName': 'owned-service', 'TaskDefinition': 'arn:aws:ecs:us-east-1:877573132739:task-definition/owned-task:1',
                   'RollbackTaskDefinition': 'arn:aws:ecs:us-east-1:877573132739:task-definition/owned-rollback:1',
                   'ProviderCapabilitySecretArn': CAPABILITY_SECRET, 'AuthConfigurationSecretArn': AUTH_SECRET,
                   'ComposerModelSecretArn': COMPOSER_SECRET, 'SlackAppSecretArn': SLACK_SECRET}
        cluster = 'arn:aws:ecs:us-east-1:877573132739:cluster/owned-cluster'
        service = 'arn:aws:ecs:us-east-1:877573132739:service/owned-cluster/owned-service'
        stack = {'StackStatus': 'CREATE_COMPLETE', 'Parameters': [{'ParameterKey': k, 'ParameterValue': str(v)} for k, v in report['cloudformation_parameters'].items()],
                 'Outputs': [{'OutputKey': k, 'OutputValue': v} for k, v in outputs.items()]}
        schedule = {'Arn': outputs['DeploymentExpiryScheduleArn'], 'State': 'ENABLED', 'ScheduleExpressionTimezone': 'UTC',
                    'ScheduleExpression': 'at(' + config['deployment_expires_at_utc'][:-1] + ')', 'FlexibleTimeWindow': {'Mode': 'OFF'},
                    'Target': {'Arn': 'arn:aws:scheduler:::aws-sdk:ecs:updateService', 'RoleArn': outputs['DeploymentExpiryRoleArn'],
                               'Input': json.dumps({'Cluster': cluster, 'Service': service, 'DesiredCount': 0}),
                               'RetryPolicy': {'MaximumEventAgeInSeconds': 900, 'MaximumRetryAttempts': 3}}}
        current = {'serviceArn': service, 'clusterArn': cluster, 'taskDefinition': outputs['TaskDefinition'], 'status': 'ACTIVE', 'desiredCount': 0}
        definition = {'taskDefinitionArn': outputs['TaskDefinition'], 'runtimePlatform': {'cpuArchitecture': config['image_architecture']},
                      'cpu': '2048', 'memory': '8192',
                      'containerDefinitions': [{'name': 'workspace', 'image': config['image_digest'],
                                                'secrets': list(INJECTED)}]}
        rollback = rollback_definition(outputs, config)
        calls = []
        def call(*args):
            calls.append(args)
            if args[:2] == ('sts', 'get-caller-identity'): return {'Account': '877573132739'}
            if args[:2] == ('cloudformation', 'describe-stacks'): return {'Stacks': [stack]}
            if args[:2] == ('scheduler', 'get-schedule'): return schedule
            if args[:2] == ('ecs', 'describe-task-definition'):
                return {'taskDefinition': copy.deepcopy(rollback if args[-1] == outputs['RollbackTaskDefinition'] else definition)}
            if args[:2] == ('ecs', 'describe-services'): return {'services': [dict(current)], 'failures': []}
            if args[:2] == ('ecs', 'update-service'):
                current['desiredCount'] = int(args[-1]); return {'service': dict(current)}
            raise AssertionError(args)
        return config, report, stack, schedule, current, calls, call

    def test_activation_checks_live_stop_and_service_before_count_one(self):
        config, report, _, _, _, calls, call = self.activation_fixture()
        self.assertEqual(report['cloudformation_parameters']['ServiceDesiredCount'], '0')
        outcome = preflight.activate(config, report, call, lambda: NOW)
        self.assertEqual(outcome['status'], 'activation_requested_not_healthy')
        self.assertEqual([x[:2] for x in calls], [('sts', 'get-caller-identity'), ('cloudformation', 'describe-stacks'), ('scheduler', 'get-schedule'), ('ecs', 'describe-task-definition'), ('ecs', 'describe-task-definition'), ('ecs', 'describe-services'), ('ecs', 'update-service'), ('ecs', 'describe-services')])
        self.assertEqual(outcome['rollback_task_definition'], 'arn:aws:ecs:us-east-1:877573132739:task-definition/owned-rollback:1')
        self.assertEqual(calls[2], ('scheduler', 'get-schedule', '--group-name', 'owned-group', '--name', 'expiry'))

    def test_retired_qualification_secret_is_accepted_only_empty_and_keeps_disabled_bindings(self):
        """APP-074 review m11: the stack no longer offers the qualification secret parameter."""
        config, ledger = inputs()
        existing, report = preflight.reserve(config, ledger, NOW)
        self.assertNotIn('QualificationConfigSecretArn', report['cloudformation_parameters'])
        explicit_empty, same = preflight.reserve(dict(config, qualification_config_secret_arn=''), existing, NOW)
        self.assertEqual(explicit_empty, existing)
        self.assertEqual(same['input_sha256'], report['input_sha256'])
        for bad in (RETIRED, None, False, 1, {}, 'synthetic-not-an-arn', RETIRED + '\n'):
            with self.assertRaisesRegex(ValueError, 'retired'):
                preflight.reserve(dict(config, qualification_config_secret_arn=bad), ledger, NOW)
        with self.assertRaisesRegex(ValueError, 'closed contract'):
            preflight.reserve(dict(config, qualification_config_json='synthetic'), ledger, NOW)

    def test_an_older_stack_may_carry_the_retired_parameter_only_empty(self):
        for value, accepted in (('', True), (RETIRED, False)):
            config, report, stack, _, _, calls, call = self.activation_fixture()
            stack['Parameters'].append({'ParameterKey': 'QualificationConfigSecretArn', 'ParameterValue': value})
            if accepted:
                self.assertEqual(preflight.activate(config, report, call, lambda: NOW)['desired_count'], 1)
            else:
                with self.assertRaisesRegex(ValueError, 'qualification secret parameter'):
                    preflight.activate(config, report, call, lambda: NOW)
                self.assertFalse(any(c[:2] == ('ecs', 'update-service') for c in calls))

    def test_live_task_image_architecture_and_secret_injection_must_match(self):
        for mutation in ('definition', 'image', 'architecture', 'extra_container', 'unexpected_secret', 'cpu', 'memory'):
            config, report, _, _, _, calls, call = self.activation_fixture()
            def changed(*args):
                value = call(*args)
                if args[:2] == ('ecs', 'describe-task-definition') and 'owned-rollback' not in args[-1]:
                    definition = value['taskDefinition']; container = definition['containerDefinitions'][0]
                    if mutation == 'definition': definition['taskDefinitionArn'] += '9'
                    if mutation == 'image': container['image'] = config['image_digest'][:-1] + 'b'
                    if mutation == 'architecture': definition['runtimePlatform']['cpuArchitecture'] = 'X86_64'
                    if mutation == 'extra_container': definition['containerDefinitions'].append(dict(container))
                    if mutation == 'unexpected_secret': container['secrets'] = [{'name': 'PGPASSWORD', 'valueFrom': 'synthetic'}]
                    if mutation == 'cpu': definition['cpu'] = '1024'  # APP-216: the live size is the reserved one
                    if mutation == 'memory': definition['memory'] = '6144'
                return value
            with self.assertRaises(ValueError): preflight.activate(config, report, changed, lambda: NOW)
            self.assertFalse(any(c[:2] == ('ecs', 'update-service') for c in calls), mutation)

    def test_the_capability_secret_is_the_one_exact_live_injection(self):
        """ADR-003 amendment 2026-10-30 and APP-078 B1: exactly the stack's capability secret and its auth
        configuration secret, under runtime.py's names, in either order."""
        for mutation in ('correct', 'reordered', 'missing', 'missing_auth', 'missing_capabilities', 'wrong_arn', 'wrong_auth_arn',
                         'swapped', 'wrong_name', 'extra', 'qualification'):
            config, report, _, _, _, calls, call = self.activation_fixture()
            def changed(*args):
                value = call(*args)
                if args[:2] == ('ecs', 'describe-task-definition') and 'owned-rollback' not in args[-1]:
                    secrets = copy.deepcopy(INJECTED)
                    if mutation == 'reordered': secrets.reverse()
                    if mutation == 'missing': secrets = []
                    if mutation == 'missing_auth': secrets = secrets[:1]
                    if mutation == 'missing_capabilities': secrets = secrets[1:]
                    if mutation == 'wrong_arn': secrets[0]['valueFrom'] = CAPABILITY_SECRET.replace('AbCdEf', 'GhIjKl')
                    if mutation == 'wrong_auth_arn': secrets[1]['valueFrom'] = AUTH_SECRET.replace('GhIjKl', 'MnOpQr')
                    if mutation == 'swapped': secrets[0]['valueFrom'], secrets[1]['valueFrom'] = secrets[1]['valueFrom'], secrets[0]['valueFrom']
                    if mutation == 'wrong_name': secrets[0]['name'] = 'GENUI_PROVIDER_CAPABILITY_DIR'
                    if mutation == 'extra': secrets.append({'name': 'PGPASSWORD', 'valueFrom': 'synthetic'})
                    if mutation == 'qualification': secrets.append({'name': 'GENUI_AUTH_QUALIFICATION_CONFIG_JSON', 'valueFrom': RETIRED})
                    value['taskDefinition']['containerDefinitions'][0]['secrets'] = secrets
                return value
            if mutation in ('correct', 'reordered'):
                self.assertEqual(preflight.activate(config, report, changed, lambda: NOW)['desired_count'], 1)
            else:
                with self.assertRaisesRegex(ValueError, 'secret injection differs'):
                    preflight.activate(config, report, changed, lambda: NOW)
                self.assertFalse(any(c[:2] == ('ecs', 'update-service') for c in calls), mutation)

    def test_plain_environment_files_and_startup_cannot_bypass_the_secret_channel(self):
        for mutation in ('raw_json', 'config_file', 'future_qualification_field', 'capabilities_json', 'capability_dir',
                         'auth_configuration_json', 'auth_config_file', 'identity_registry_file', 'environment_file', 'entrypoint', 'command'):
            config, report, _, _, _, calls, call = self.activation_fixture()
            def changed(*args):
                value = call(*args)
                if args[:2] == ('ecs', 'describe-task-definition') and 'owned-rollback' not in args[-1]:
                    container = value['taskDefinition']['containerDefinitions'][0]
                    names = {'raw_json': 'GENUI_AUTH_QUALIFICATION_CONFIG_JSON', 'config_file': 'GENUI_AUTH_QUALIFICATION_CONFIG_FILE',
                             'future_qualification_field': 'GENUI_AUTH_QUALIFICATION_UNREVIEWED',
                             'capabilities_json': 'GENUI_PROVIDER_CAPABILITIES_JSON', 'capability_dir': 'GENUI_PROVIDER_CAPABILITY_DIR',
                             'auth_configuration_json': 'GENUI_AUTH_CONFIGURATION_JSON', 'auth_config_file': 'GENUI_AUTH_CONFIG_FILE',
                             'identity_registry_file': 'GENUI_IDENTITY_REGISTRY_FILE'}
                    if mutation in names: container['environment'] = [{'name': names[mutation], 'value': 'synthetic'}]
                    if mutation == 'environment_file': container['environmentFiles'] = [{'type': 's3', 'value': 'arn:aws:s3:::synthetic/config.env'}]
                    if mutation == 'entrypoint': container['entryPoint'] = ['sh', '-c']
                    if mutation == 'command': container['command'] = ['qualify']
                return value
            with self.assertRaises(ValueError): preflight.activate(config, report, changed, lambda: NOW)
            self.assertFalse(any(c[:2] == ('ecs', 'update-service') for c in calls), mutation)

    def test_model_key_and_slack_credentials_never_arrive_as_plain_environment(self):
        """APP-113 review: the three pitch secrets reach the service only through the stack's secrets."""
        for name in ('ANTHROPIC_API_KEY', 'SLACK_BOT_TOKEN', 'SLACK_SIGNING_SECRET'):
            for target in ('live', 'rollback'):
                config, report, _, _, _, calls, call = self.activation_fixture()
                def changed(*args, name=name, target=target):
                    value = call(*args)
                    if args[:2] == ('ecs', 'describe-task-definition') and ('owned-rollback' in args[-1]) == (target == 'rollback'):
                        value['taskDefinition']['containerDefinitions'][0].setdefault('environment', []).append({'name': name, 'value': 'synthetic'})
                    return value
                with self.assertRaises(ValueError, msg=(name, target)): preflight.activate(config, report, changed, lambda: NOW)
                self.assertFalse(any(c[:2] == ('ecs', 'update-service') for c in calls), (name, target))
        # A similar but different name is not refused by this rule.
        self.assertFalse(preflight.bypasses_secret_channel('ANTHROPIC_API_KEY_HINT'))
        self.assertTrue(preflight.bypasses_secret_channel('GENUI_AUTH_CONFIG_FILE'))

    def test_the_rollback_revision_must_exist_on_the_same_image_with_no_secret(self):
        """APP-076 item 8 / G11: activation requires the deny-all rollback task definition (PREVIOUS_TD)."""
        for mutation in ('correct', 'absent_output', 'same_as_live', 'image', 'architecture', 'secret', 'auth_env', 'registry_env',
                         'capability_env', 'environment_file', 'entrypoint', 'two_containers', 'wrong_name', 'cpu', 'memory'):
            config, report, stack, _, _, calls, call = self.activation_fixture()
            if mutation == 'absent_output':
                stack['Outputs'] = [o for o in stack['Outputs'] if o['OutputKey'] != 'RollbackTaskDefinition']
            if mutation == 'same_as_live':
                for output in stack['Outputs']:
                    if output['OutputKey'] == 'RollbackTaskDefinition': output['OutputValue'] = 'arn:aws:ecs:us-east-1:877573132739:task-definition/owned-task:1'
            def changed(*args):
                value = call(*args)
                if args[:2] == ('ecs', 'describe-task-definition') and 'owned-rollback' in args[-1]:
                    definition = value['taskDefinition']; container = definition['containerDefinitions'][0]
                    if mutation == 'image': container['image'] = config['image_digest'][:-1] + 'b'
                    if mutation == 'architecture': definition['runtimePlatform']['cpuArchitecture'] = 'X86_64'
                    if mutation == 'secret': container['secrets'] = [INJECTED[1]]
                    if mutation == 'auth_env': container['environment'].append({'name': 'GENUI_AUTH_CONFIG_FILE', 'value': '/run/genui/auth.json'})
                    if mutation == 'registry_env': container['environment'].append({'name': 'GENUI_IDENTITY_REGISTRY_FILE', 'value': '/run/genui/registry.json'})
                    if mutation == 'capability_env': container['environment'].append({'name': 'GENUI_PROVIDER_CAPABILITY_DIR', 'value': '/run/genui/caps'})
                    if mutation == 'environment_file': container['environmentFiles'] = [{'type': 's3', 'value': 'arn:aws:s3:::synthetic/config.env'}]
                    if mutation == 'entrypoint': container['entryPoint'] = ['sh', '-c']
                    if mutation == 'two_containers': definition['containerDefinitions'].append(dict(container))
                    if mutation == 'wrong_name': container['name'] = 'rollback'
                    if mutation == 'cpu': definition['cpu'] = '1024'  # APP-216: the rollback revision keeps the service's size
                    if mutation == 'memory': definition['memory'] = '6144'
                return value
            if mutation == 'correct':
                outcome = preflight.activate(config, report, changed, lambda: NOW)
                self.assertEqual((outcome['desired_count'], outcome['rollback_task_definition']), (1, 'arn:aws:ecs:us-east-1:877573132739:task-definition/owned-rollback:1'))
            else:
                with self.assertRaises(ValueError): preflight.activate(config, report, changed, lambda: NOW)
                self.assertFalse(any(c[:2] == ('ecs', 'update-service') for c in calls), mutation)

    def test_activation_refuses_stale_stack_schedule_wrong_service_and_near_expiry(self):
        for mutation in ('stack', 'disabled', 'schedule_arn', 'group', 'target', 'role', 'task', 'near_expiry'):
            config, report, stack, schedule, current, calls, call = self.activation_fixture()
            clock = lambda: NOW
            if mutation == 'stack': stack['StackStatus'] = 'CREATE_IN_PROGRESS'
            if mutation == 'disabled': schedule['State'] = 'DISABLED'
            if mutation == 'schedule_arn': schedule['Arn'] += '-another-schedule'
            if mutation == 'group':
                next(item for item in stack['Outputs'] if item['OutputKey'] == 'DeploymentExpiryGroup')['OutputValue'] = 'default'
            if mutation == 'target': schedule['Target']['Input'] = json.dumps({'Cluster': current['clusterArn'], 'Service': 'another-service', 'DesiredCount': 0})
            if mutation == 'role': schedule['Target']['RoleArn'] = 'arn:aws:iam::877573132739:role/another-role'
            if mutation == 'task': current['taskDefinition'] += '9'
            if mutation == 'near_expiry': clock = lambda: NOW + timedelta(hours=48) - timedelta(minutes=9)
            with self.assertRaises(ValueError): preflight.activate(config, report, call, clock)
            self.assertFalse(any(x[:2] == ('ecs', 'update-service') for x in calls), mutation)

    def test_stop_count_requires_integer_zero_not_boolean_float_or_string(self):
        for value in [False, 0.0, '0', None, True, 1]:
            config, report, _, schedule, _, calls, call = self.activation_fixture()
            payload = json.loads(schedule['Target']['Input']); payload['DesiredCount'] = value
            schedule['Target']['Input'] = json.dumps(payload)
            with self.assertRaisesRegex(ValueError, 'integer zero'):
                preflight.activate(config, report, call, lambda: NOW)
            self.assertFalse(any(x[:2] == ('ecs', 'update-service') for x in calls), repr(value))

    def test_live_service_count_must_be_an_integer_within_the_plan(self):
        for value in [False, 0.0, True, 1.0, 2, -1]:
            config, report, _, _, current, calls, call = self.activation_fixture()
            current['desiredCount'] = value
            with self.assertRaisesRegex(ValueError, 'outside the bounded plan'):
                preflight.activate(config, report, call, lambda: NOW)
            self.assertFalse(any(x[:2] == ('ecs', 'update-service') for x in calls), repr(value))

    def test_activation_late_response_requests_stop_instead_of_reporting_success(self):
        config, report, _, _, current, calls, call = self.activation_fixture()
        clock_values = iter([NOW, NOW + timedelta(hours=49)])
        with self.assertRaisesRegex(ValueError, 'stop requested'):
            preflight.activate(config, report, call, lambda: next(clock_values))
        self.assertEqual([x[-1] for x in calls if x[:2] == ('ecs', 'update-service')], ['1', '0'])
        self.assertEqual(current['desiredCount'], 0)

    def test_public_transition_reuses_window_without_resetting_expiry_or_reservation(self):
        config, ledger = inputs()
        updated, report = preflight.reserve(config, ledger, NOW)
        self.assertEqual(report['cost_by_month']['2026-10']['retained_core_full_month_cents'], 5229)
        self.assertEqual(report['cost_by_month']['2026-10']['all_window_compute_reservations_cents'], 620)
        self.assertEqual(report['cost_by_month']['2026-10']['genui_total_cents'], 6849)
        config.update(ingress_mode='public', service_desired_count=1)
        second, public = preflight.reserve(config, updated, NOW + timedelta(minutes=5))
        self.assertEqual(updated, second)
        self.assertTrue(public['reused_reservation'])
        self.assertEqual(public['cloudformation_parameters']['DeploymentExpiresAtUtc'], config['deployment_expires_at_utc'])
        self.assertEqual(public['cloudformation_parameters']['IngressMode'], 'public')

    def test_window_identity_rejects_extended_time_or_changed_artifact(self):
        config, ledger = inputs()
        updated, _ = preflight.reserve(config, ledger, NOW)
        for field, value in [('deployment_expires_at_utc', '2026-10-30T11:00:00Z'), ('image_architecture', 'X86_64')]:
            changed = dict(config, **{field: value})
            with self.assertRaisesRegex(ValueError, 'already has different'):
                preflight.reserve(changed, updated, NOW)

    def test_new_window_cannot_reset_prior_reservations(self):
        config, ledger = inputs()
        updated, _ = preflight.reserve(config, ledger, NOW)
        config['window_id'] = '00000000-0000-4000-8000-000000000002'
        with self.assertRaisesRegex(ValueError, 'budget exceeded'):
            preflight.reserve(config, updated, NOW)
        self.assertEqual(len(updated['windows']), 1)

    def test_known_spending_and_auth_overrun_reduce_remaining_budget(self):
        for changes in [{'prior_extra_spend_cents': 152}, {'auth_spent_or_reserved_cents': 652}]:
            config, ledger = inputs()
            ledger['months']['2026-10'].update(changes)
            with self.assertRaisesRegex(ValueError, 'budget exceeded'):
                preflight.reserve(config, ledger, NOW)

    def test_calendar_expiry_and_future_boundaries(self):
        for expiry in ['2026-02-30T12:00:00Z', '2026-10-28T12:00:00Z', '2026-10-30T12:00:01Z', '2026-10-29T12:00:00+00:00', '2026-10-29T12:00:00Z\n']:
            config, ledger = inputs(); config['deployment_expires_at_utc'] = expiry
            with self.assertRaises(ValueError): preflight.reserve(config, ledger, NOW)

    def test_month_rollover_reserves_retained_resources_in_both_months(self):
        now = datetime(2026, 12, 31, 12, tzinfo=timezone.utc)
        config, ledger = inputs(now)
        _, report = preflight.reserve(config, ledger, now)
        self.assertEqual(set(report['cost_by_month']), {'2026-12', '2027-01'})
        self.assertEqual(report['cost_by_month']['2027-01']['retained_core_full_month_cents'], 5229)
        self.assertEqual(report['cost_by_month']['2027-01']['all_window_compute_reservations_cents'], 474)
        # Reserving its two extra task-hours only in December would incorrectly
        # admit this January ledger within $70.
        ledger['months']['2027-01']['prior_extra_spend_cents'] = 320
        with self.assertRaisesRegex(ValueError, 'budget exceeded for 2027-01'):
            preflight.reserve(config, ledger, now)
        ledger['months']['2027-01']['prior_extra_spend_cents'] = 0
        del ledger['months']['2027-01']
        with self.assertRaisesRegex(ValueError, 'missing reconciled ledger month'):
            preflight.reserve(config, ledger, now)

    def test_refuses_stale_ledger_missing_allowances_and_invalid_cidr(self):
        config, ledger = inputs()
        for field, value in [('reconciled_at_utc', '2026-10-27T11:59:59Z'), ('variable_reserve_cents', 999), ('auth_spent_or_reserved_cents', 499), ('unallocated_cents', 0), ('prior_extra_spend_cents', True)]:
            bad = copy.deepcopy(ledger); bad['months']['2026-10'][field] = value
            with self.assertRaises(ValueError): preflight.reserve(config, bad, NOW)
        for network in ['0.0.0.0/0', '8.8.8.0/24', '127.0.0.1/32', '10.0.0.1/32', '203.0.113.1/32', '::/0']:
            with self.assertRaises(ValueError): preflight.reserve(dict(config, operator_ipv4_cidr=network), ledger, NOW)

    def test_cli_persists_private_reservation_and_retry_does_not_charge_twice(self):
        now = datetime.now(timezone.utc).replace(microsecond=0)
        config, ledger = inputs(now)
        # A whole-second deadline is slightly less than 48 hours at process start.
        with tempfile.TemporaryDirectory() as directory:
            source = Path(directory) / 'input.json'; book = Path(directory) / 'ledger.json'
            source.write_text(json.dumps(config)); book.write_text(json.dumps(ledger)); book.chmod(0o600)
            command = [sys.executable, str(PATH), '--input', str(source), '--ledger', str(book)]
            first = subprocess.run(command, capture_output=True, text=True)
            self.assertEqual(first.returncode, 0, first.stderr)
            self.assertEqual(book.stat().st_mode & 0o777, 0o600)
            saved = book.read_bytes()
            second = subprocess.run(command, capture_output=True, text=True)
            self.assertEqual(second.returncode, 0, second.stderr)
            self.assertTrue(json.loads(second.stdout)['reused_reservation'])
            self.assertEqual(saved, book.read_bytes())
            book.chmod(0o644)
            failure = subprocess.run(command, capture_output=True, text=True)
            self.assertNotEqual(failure.returncode, 0)
            self.assertIn('private regular file', failure.stderr)

    def test_cli_will_not_initialize_a_missing_ledger(self):
        config, _ = inputs(datetime.now(timezone.utc).replace(microsecond=0))
        with tempfile.TemporaryDirectory() as directory:
            source = Path(directory) / 'input.json'; source.write_text(json.dumps(config))
            book = Path(directory) / 'missing.json'
            result = subprocess.run([sys.executable, str(PATH), '--input', str(source), '--ledger', str(book)], capture_output=True)
            self.assertNotEqual(result.returncode, 0)
            self.assertFalse(book.exists())

    def test_concurrent_preflights_cannot_spend_the_same_remaining_allowance(self):
        now = datetime.now(timezone.utc).replace(microsecond=0)
        config, ledger = inputs(now)
        _, report = preflight.reserve(config, ledger, now)
        month = next(iter(report['cost_by_month']))
        ledger['months'][month]['prior_extra_spend_cents'] = 7000 - report['cost_by_month'][month]['genui_total_cents']
        with tempfile.TemporaryDirectory() as directory:
            book = Path(directory) / 'ledger.json'; book.write_text(json.dumps(ledger)); book.chmod(0o600)
            running = []
            for index in [1, 2]:
                candidate = dict(config, window_id=f'00000000-0000-4000-8000-00000000000{index}')
                source = Path(directory) / f'input-{index}.json'; source.write_text(json.dumps(candidate))
                running.append(subprocess.Popen([sys.executable, str(PATH), '--input', str(source), '--ledger', str(book)], stdout=subprocess.PIPE, stderr=subprocess.PIPE))
            results = [process.communicate() for process in running]
            self.assertEqual(sorted(p.returncode for p in running), [0, 1], results)
            self.assertEqual(len(json.loads(book.read_text())['windows']), 1)


WINDOW = datetime(2026, 11, 1, 17, tzinfo=timezone.utc)
QUALIFICATION = '877573132739.dkr.ecr.us-east-1.amazonaws.com/genui-qualification@sha256:' + 'b' * 64
OPERATOR = '877573132739.dkr.ecr.us-east-1.amazonaws.com/genui-operator@sha256:' + 'c' * 64


def always_on(now=WINDOW):
    """The APP-078 shape: always-on plan, backstop at the end of November."""
    config, _ = inputs(now)
    config.update(operating_plan='always-on-beta', ingress_mode='public', deployment_expires_at_utc='2026-11-30T23:00:00Z',
                  extra_task_hours=3, qualification_image_digest=QUALIFICATION, operator_image_digest=OPERATOR)
    ledger = {'schema_version': 2, 'scope': 'genui-beta-incremental', 'operating_plan': 'always-on-beta', 'windows': {},
              'months': {'2026-11': {'reconciled_at_utc': now.strftime('%Y-%m-%dT%H:%M:%SZ'), 'basis': 'Synthetic fixture, not AWS billing evidence',
                                     'prior_extra_spend_cents': 0, 'variable_reserve_cents': 1500,
                                     'auth_spent_or_reserved_cents': 3800, 'unallocated_cents': 0}}}
    return config, ledger


class AlwaysOnPlan(unittest.TestCase):
    def test_always_on_reserves_the_whole_month_within_the_approved_figure(self):
        config, ledger = always_on()
        updated, report = preflight.reserve(config, ledger, WINDOW)
        month = report['cost_by_month']['2026-11']
        self.assertEqual(set(report['cost_by_month']), {'2026-11'})
        self.assertEqual(month['retained_core_full_month_cents'], 5074)
        # 17:00 Nov 1 to 23:00 Nov 30 plus the one-hour margin is 703 hours, plus three extra task-hours.
        self.assertEqual(month['all_window_compute_reservations_cents'], 8580)
        self.assertEqual(month['genui_total_cents'], 15154)
        self.assertEqual(month['project_total_cents'], 18954)
        self.assertEqual((report['operating_plan'], report['genui_allocation_cents'], report['monthly_budget_cents']), ('always-on-beta', 21000, 24800))
        parameters = report['cloudformation_parameters']
        self.assertEqual(parameters['MonthlyBudgetUsd'], '170')
        self.assertEqual((parameters['QualificationImageDigest'], parameters['OperatorImageDigest']), (QUALIFICATION, OPERATOR))
        self.assertEqual(parameters['ServiceDesiredCount'], '0')
        self.assertIn('backstop', report['limits'][1])
        self.assertEqual(updated['operating_plan'], 'always-on-beta')

    def test_plan_and_ledger_schema_must_agree(self):
        config, ledger = always_on()
        legacy = dict(ledger, schema_version=1); del legacy['operating_plan']
        with self.assertRaises(ValueError): preflight.reserve(config, legacy, WINDOW)
        with self.assertRaisesRegex(ValueError, 'operating plan differs'):
            preflight.reserve(config, dict(ledger, operating_plan='bounded-window'), WINDOW)
        bounded, _ = inputs(WINDOW)
        with self.assertRaises(ValueError): preflight.reserve(bounded, ledger, WINDOW)
        for plan in ['always-on', 'ALWAYS-ON-BETA', '', None, 1]:
            with self.assertRaisesRegex(ValueError, 'unknown operating plan'):
                preflight.reserve(dict(config, operating_plan=plan), ledger, WINDOW)

    def test_always_on_expiry_is_a_bounded_backstop(self):
        """ADR-019 amendment 2 (2026-11-15): 45 days, so Dec 16 17:00 from the Nov 1 17:00 window (it was 32)."""
        config, ledger = always_on()
        both = copy.deepcopy(ledger) | {'months': ledger['months'] | {'2026-12': ledger['months']['2026-11']}}
        for expiry in ['2026-12-16T16:59:59Z', '2026-12-16T17:00:00Z']:
            preflight.reserve(dict(config, deployment_expires_at_utc=expiry), both, WINDOW)
        for expiry in ['2026-12-16T17:00:01Z', '2026-12-17T17:00:00Z', '2026-11-01T17:09:59Z']:
            with self.assertRaisesRegex(ValueError, '45 days'):
                preflight.reserve(dict(config, deployment_expires_at_utc=expiry), both, WINDOW)
        bounded, book = inputs(WINDOW)
        with self.assertRaisesRegex(ValueError, '48 hours'):
            preflight.reserve(dict(bounded, deployment_expires_at_utc='2026-11-03T17:00:01Z'), book, WINDOW)

    def test_the_45_day_backstop_reaches_jan_15_from_the_release_h_window(self):
        """ADR-019 amendment 2: one renewal release executed from Dec 1 14:00 UTC reaches the 2027-01-15 14:00 UTC
        stop (45 days; Dec 2 is the earliest planned release-H date), reserving December and January within the
        unchanged caps; a second earlier it is beyond the bound and a day earlier is 46 days, refused, as every
        stop after Jan 11 was under the 32-day bound."""
        stop = '2027-01-15T14:00:00Z'
        for now, admitted in [(datetime(2026, 12, 2, tzinfo=timezone.utc), True), (datetime(2026, 12, 1, 14, tzinfo=timezone.utc), True),
                              (datetime(2026, 12, 1, 13, 59, 59, tzinfo=timezone.utc), False), (datetime(2026, 11, 30, 14, tzinfo=timezone.utc), False)]:
            with self.subTest(now=now.strftime('%Y-%m-%dT%H:%M:%SZ'), admitted=admitted):
                config, ledger = always_on(now)
                config['deployment_expires_at_utc'] = stop
                for month in ('2026-12', '2027-01'):
                    ledger['months'][month] = dict(ledger['months']['2026-11'])
                if admitted:
                    _, report = preflight.reserve(config, ledger, now)
                    self.assertEqual(set(report['cost_by_month']), {'2026-12', '2027-01'})
                    self.assertTrue(all(c['genui_total_cents'] <= 21000 and c['project_total_cents'] <= 24800 for c in report['cost_by_month'].values()))
                    self.assertEqual(report['cloudformation_parameters']['DeploymentExpiresAtUtc'], stop)
                else:
                    with self.assertRaisesRegex(ValueError, '45 days'):
                        preflight.reserve(config, ledger, now)

    def test_a_refresh_accepts_stale_spanned_months_but_a_reservation_refuses_them(self):
        """APP-228 review (ADR-019 amendment 2): a ledger refresh (reconcile apply, month_renewal) validates the live
        window with `refresh=True`, which requires the spanned months to exist and be well-formed, not fresh, and
        changes nothing else; a reservation keeps the 24-hour rule for every month it touches. Without this, two
        months more than a day stale could never be refreshed one at a time."""
        reserved_at = datetime(2026, 11, 15, 20, tzinfo=timezone.utc)
        now = datetime(2026, 11, 20, 12, tzinfo=timezone.utc)
        config, ledger = always_on(reserved_at)
        config['deployment_expires_at_utc'] = '2026-12-11T20:00:00Z'
        ledger['months']['2026-12'] = dict(ledger['months']['2026-11'])
        ledger, _ = preflight.reserve(config, ledger, reserved_at, activating=True)
        for stale in ('2026-11', '2026-12', 'both'):
            with self.subTest(stale=stale):
                book = copy.deepcopy(ledger)
                for month in ('2026-11', '2026-12'):
                    book['months'][month]['reconciled_at_utc'] = '2026-11-15T13:14:00Z' if stale in (month, 'both') else '2026-11-20T11:00:00Z'
                with self.assertRaisesRegex(ValueError, 'reconciled within the last 24 hours'):
                    preflight.reserve(config, book, now)
                checked, report = preflight.reserve(config, book, now, refresh=True)
                self.assertEqual(checked, book)  # the live window and every month unchanged
                self.assertEqual(set(report['cost_by_month']), {'2026-11', '2026-12'})
        future = copy.deepcopy(ledger); future['months']['2026-12']['reconciled_at_utc'] = '2026-11-20T12:00:01Z'
        with self.assertRaisesRegex(ValueError, 'reconciled in the future'):
            preflight.reserve(config, future, now, refresh=True)
        with self.assertRaisesRegex(ValueError, 'never activates'):
            preflight.reserve(config, ledger, now, refresh=True, activating=True)
        missing = copy.deepcopy(ledger); del missing['months']['2026-12']
        with self.assertRaisesRegex(ValueError, 'missing reconciled ledger month 2026-12'):
            preflight.reserve(config, missing, now, refresh=True)
        broken = copy.deepcopy(ledger); broken['months']['2026-12']['variable_reserve_cents'] = 999
        with self.assertRaisesRegex(ValueError, 'retain at least'):
            preflight.reserve(config, broken, now, refresh=True)

    def test_always_on_auth_reservation_and_genui_cap(self):
        for auth in [3299, 3801]:
            config, ledger = always_on(); ledger['months']['2026-11']['auth_spent_or_reserved_cents'] = auth
            with self.assertRaisesRegex(ValueError, 'fAuth'): preflight.reserve(config, ledger, WINDOW)
        config, ledger = always_on(); ledger['months']['2026-11']['prior_extra_spend_cents'] = 21000 - 15154
        preflight.reserve(config, ledger, WINDOW)
        ledger['months']['2026-11']['prior_extra_spend_cents'] += 1
        with self.assertRaisesRegex(ValueError, 'budget exceeded for 2026-11'): preflight.reserve(config, ledger, WINDOW)
        config, ledger = always_on(); ledger['months']['2026-11']['unallocated_cents'] = 24800 - 18954 + 1
        with self.assertRaisesRegex(ValueError, 'budget exceeded'): preflight.reserve(config, ledger, WINDOW)
        config, ledger = always_on(); ledger['months']['2026-11']['variable_reserve_cents'] = 999
        with self.assertRaises(ValueError): preflight.reserve(config, ledger, WINDOW)

    def test_task_image_digests_are_validated_and_bound(self):
        config, ledger = always_on()
        for key in ['qualification_image_digest', 'operator_image_digest']:
            for value in ['123456789012.dkr.ecr.us-east-1.amazonaws.com/genui-operator@sha256:' + 'c' * 64,
                          '877573132739.dkr.ecr.us-east-1.amazonaws.com/genui-operator:latest', config['image_digest'], OPERATOR + '\n', None]:
                with self.assertRaises(ValueError, msg=(key, value)): preflight.reserve(dict(config, **{key: value}), ledger, WINDOW)
        with self.assertRaisesRegex(ValueError, 'distinct'):
            preflight.reserve(dict(config, qualification_image_digest=OPERATOR), ledger, WINDOW)
        updated, report = preflight.reserve(config, ledger, WINDOW)
        with self.assertRaisesRegex(ValueError, 'already has different'):
            preflight.reserve(dict(config, operator_image_digest=OPERATOR[:-1] + 'd'), updated, WINDOW)
        # Ingress mode and desired count may change within the reserved window.
        again, same = preflight.reserve(dict(config, service_desired_count=1), updated, WINDOW + timedelta(hours=2))
        self.assertEqual((again, same['input_sha256']), (updated, report['input_sha256']))

    def test_empty_task_images_and_default_plan_keep_earlier_bindings(self):
        config, ledger = inputs()
        _, report = preflight.reserve(config, ledger, NOW)
        explicit = dict(config, qualification_image_digest='', operator_image_digest='', operating_plan='bounded-window')
        _, same = preflight.reserve(explicit, ledger, NOW)
        self.assertEqual(same['input_sha256'], report['input_sha256'])
        self.assertEqual((same['cloudformation_parameters']['QualificationImageDigest'], same['cloudformation_parameters']['OperatorImageDigest']), ('', ''))
        self.assertEqual(same['cloudformation_parameters']['MonthlyBudgetUsd'], '100')

    def activation(self):
        config, ledger = always_on(); config['service_desired_count'] = 1
        _, report = preflight.reserve(config, ledger, WINDOW)
        outputs = {'DeploymentExpiryScheduleArn': 'arn:aws:scheduler:us-east-1:877573132739:schedule/owned-group/expiry',
                   'DeploymentExpiryGroup': 'owned-group', 'DeploymentExpiryRoleArn': 'arn:aws:iam::877573132739:role/owned-expiry',
                   'ClusterName': 'owned-cluster', 'ServiceName': 'owned-service', 'TaskDefinition': 'arn:aws:ecs:us-east-1:877573132739:task-definition/owned-task:3',
                   'RollbackTaskDefinition': 'arn:aws:ecs:us-east-1:877573132739:task-definition/owned-rollback:3',
                   'ProviderCapabilitySecretArn': CAPABILITY_SECRET, 'AuthConfigurationSecretArn': AUTH_SECRET,
                   'ComposerModelSecretArn': COMPOSER_SECRET, 'SlackAppSecretArn': SLACK_SECRET}
        cluster = 'arn:aws:ecs:us-east-1:877573132739:cluster/owned-cluster'
        service = 'arn:aws:ecs:us-east-1:877573132739:service/owned-cluster/owned-service'
        stack = {'StackStatus': 'UPDATE_COMPLETE', 'Parameters': [{'ParameterKey': k, 'ParameterValue': str(v)} for k, v in report['cloudformation_parameters'].items()],
                 'Outputs': [{'OutputKey': k, 'OutputValue': v} for k, v in outputs.items()]}
        schedule = {'Arn': outputs['DeploymentExpiryScheduleArn'], 'State': 'ENABLED', 'ScheduleExpressionTimezone': 'UTC',
                    'ScheduleExpression': 'at(2026-11-30T23:00:00)', 'FlexibleTimeWindow': {'Mode': 'OFF'},
                    'Target': {'Arn': 'arn:aws:scheduler:::aws-sdk:ecs:updateService', 'RoleArn': outputs['DeploymentExpiryRoleArn'],
                               'Input': json.dumps({'Cluster': cluster, 'Service': service, 'DesiredCount': 0}),
                               'RetryPolicy': {'MaximumEventAgeInSeconds': 900, 'MaximumRetryAttempts': 3}}}
        current = {'serviceArn': service, 'clusterArn': cluster, 'taskDefinition': outputs['TaskDefinition'], 'status': 'ACTIVE', 'desiredCount': 0}
        definition = {'taskDefinitionArn': outputs['TaskDefinition'], 'runtimePlatform': {'cpuArchitecture': 'ARM64'}, 'cpu': '2048', 'memory': '8192',
                      'containerDefinitions': [{'name': 'workspace', 'image': config['image_digest'],
                                                'secrets': list(INJECTED)}]}
        rollback = rollback_definition(outputs, config)
        calls = []
        def call(*args):
            calls.append(args)
            if args[:2] == ('sts', 'get-caller-identity'): return {'Account': '877573132739'}
            if args[:2] == ('cloudformation', 'describe-stacks'): return {'Stacks': [stack]}
            if args[:2] == ('scheduler', 'get-schedule'): return schedule
            if args[:2] == ('ecs', 'describe-task-definition'):
                return {'taskDefinition': copy.deepcopy(rollback if args[-1] == outputs['RollbackTaskDefinition'] else definition)}
            if args[:2] == ('ecs', 'describe-services'): return {'services': [dict(current)], 'failures': []}
            if args[:2] == ('ecs', 'update-service'):
                current['desiredCount'] = int(args[-1]); return {'service': dict(current)}
            raise AssertionError(args)
        return config, report, stack, calls, call

    def test_always_on_activation_accepts_the_month_backstop_and_checks_task_images(self):
        config, report, _, calls, call = self.activation()
        self.assertEqual(preflight.activate(config, report, call, lambda: WINDOW + timedelta(hours=1))['desired_count'], 1)
        for key in ['QualificationImageDigest', 'OperatorImageDigest', 'MonthlyBudgetUsd']:
            config, report, stack, calls, call = self.activation()
            parameter = next(p for p in stack['Parameters'] if p['ParameterKey'] == key)
            parameter['ParameterValue'] = '100' if key == 'MonthlyBudgetUsd' else ''
            with self.assertRaisesRegex(ValueError, 'deployed parameters differ'):
                preflight.activate(config, report, call, lambda: WINDOW + timedelta(hours=1))
            self.assertFalse(any(c[:2] == ('ecs', 'update-service') for c in calls), key)
        # Too close to the backstop: never start compute that would stop within ten minutes.
        config, report, _, calls, call = self.activation()
        with self.assertRaises(ValueError):
            preflight.activate(config, report, call, lambda: datetime(2026, 11, 30, 22, 51, tzinfo=timezone.utc))
        self.assertFalse(any(c[:2] == ('ecs', 'update-service') for c in calls))

    def test_legacy_stack_without_task_image_parameters_is_disabled_only(self):
        config, ledger = inputs(); config['service_desired_count'] = 1
        _, report = preflight.reserve(config, ledger, NOW)
        fixture = Preflight('test_activation_checks_live_stop_and_service_before_count_one').activation_fixture()
        _, _, stack, _, _, _, call = fixture
        stack['Parameters'] = [p for p in stack['Parameters'] if p['ParameterKey'] not in ('QualificationImageDigest', 'OperatorImageDigest')]
        self.assertEqual(preflight.activate(fixture[0], fixture[1], call, lambda: NOW)['desired_count'], 1)


MANAGEMENT_SECRET = 'arn:aws:secretsmanager:us-east-1:877573132739:secret:fauth-beta/management/northstar-jAkFuz'
MANAGEMENT_URL = 'https://auth-staging.getforma.dev'


class AttachedManagementSecret(unittest.TestCase):
    """ADR-003 amendment 2026-10-30 (managed invitations, revised after FormaStack's answers; A12)."""

    def attached(self):
        config, ledger = always_on()
        return dict(config, provider_management_secret_arn=MANAGEMENT_SECRET, provider_management_url=MANAGEMENT_URL), ledger

    def test_the_parameters_are_empty_by_default_and_passed_through_when_attached(self):
        config, ledger = always_on()
        _, report = preflight.reserve(config, ledger, WINDOW)
        self.assertEqual((report['cloudformation_parameters']['ProviderManagementSecretArn'], report['cloudformation_parameters']['ProviderManagementUrl']), ('', ''))
        config, ledger = self.attached()
        _, report = preflight.reserve(config, ledger, WINDOW)
        self.assertEqual((report['cloudformation_parameters']['ProviderManagementSecretArn'], report['cloudformation_parameters']['ProviderManagementUrl']),
                         (MANAGEMENT_SECRET, MANAGEMENT_URL))

    def test_shape_account_region_and_both_or_neither(self):
        config, ledger = self.attached()
        for changes in ({'provider_management_url': ''}, {'provider_management_secret_arn': ''},
                        {'provider_management_secret_arn': MANAGEMENT_SECRET.replace('877573132739', '123456789012')},
                        {'provider_management_secret_arn': MANAGEMENT_SECRET.replace('us-east-1', 'eu-west-2')},
                        {'provider_management_secret_arn': MANAGEMENT_SECRET[:-7]}, {'provider_management_secret_arn': 'fauth-beta/management/northstar'},
                        {'provider_management_secret_arn': MANAGEMENT_SECRET + ':management_key::'}, {'provider_management_secret_arn': None},
                        {'provider_management_url': 'http://auth-staging.getforma.dev'}, {'provider_management_url': MANAGEMENT_URL + '/manage'},
                        {'provider_management_url': MANAGEMENT_URL + '\n'}, {'operator_image_digest': ''},
                        {'provider_management_url': 'https://auth.example.org'},
                        {'provider_management_url': 'https://auth-staging.getforma.dev.example.org'}):
            with self.subTest(changes=changes), self.assertRaises(ValueError):
                preflight.reserve(dict(config, **changes), ledger, WINDOW)

    def test_the_provider_host_pin_matches_the_operator_runtime(self):
        # APP-084 review: a URL outside the operator's pin must be refused at preflight,
        # not only when the task starts, so both lists must be the same set.
        source = (Path(__file__).resolve().parents[2] / 'app/runtime/provider_management.py').read_text()
        pinned = re.search(r'^PROVIDER_HOSTS = frozenset\(\{([^}]*)\}\)$', source, re.M).group(1)
        self.assertEqual(preflight.PROVIDER_HOSTS, frozenset(h.strip().strip('"\'') for h in pinned.split(',') if h.strip()))

    def test_attaching_and_clearing_stay_within_the_reserved_window(self):
        config, ledger = always_on()
        updated, report = preflight.reserve(config, ledger, WINDOW)
        attached, _ = self.attached()
        again, same = preflight.reserve(attached, updated, WINDOW + timedelta(hours=1))
        self.assertEqual((again, same['input_sha256'], same['reused_reservation']), (updated, report['input_sha256'], True))
        cleared, cleared_report = preflight.reserve(dict(attached, provider_management_secret_arn='', provider_management_url=''), again, WINDOW + timedelta(hours=2))
        self.assertEqual((cleared, cleared_report['input_sha256']), (updated, report['input_sha256']))
        self.assertEqual(cleared_report['cloudformation_parameters']['ProviderManagementSecretArn'], '')

    def activation(self, described):
        config, ledger = self.attached(); config['service_desired_count'] = 1
        _, report = preflight.reserve(config, ledger, WINDOW)
        _, _, stack, calls, call = AlwaysOnPlan('test_legacy_stack_without_task_image_parameters_is_disabled_only').activation()
        stack['Parameters'] = [{'ParameterKey': k, 'ParameterValue': str(v)} for k, v in report['cloudformation_parameters'].items()]

        def live(*args):
            if args[:2] == ('secretsmanager', 'describe-secret'):
                calls.append(args)
                return dict(described)
            return call(*args)
        return config, report, calls, live

    def test_activation_requires_the_named_live_secret_under_the_aws_managed_key(self):
        config, report, calls, live = self.activation({'ARN': MANAGEMENT_SECRET, 'Name': 'fauth-beta/management/northstar'})
        self.assertEqual(preflight.activate(config, report, live, lambda: WINDOW + timedelta(hours=1))['desired_count'], 1)
        self.assertIn(('secretsmanager', 'describe-secret', '--secret-id', MANAGEMENT_SECRET), calls)
        for described in ({'ARN': MANAGEMENT_SECRET, 'KmsKeyId': 'arn:aws:kms:us-east-1:877573132739:key/00000000-0000-4000-8000-0000000000aa'},
                          {'ARN': MANAGEMENT_SECRET, 'DeletedDate': '2026-11-01T00:00:00Z'},
                          {'ARN': MANAGEMENT_SECRET.replace('jAkFuz', 'zzzzzz')}):
            config, report, calls, live = self.activation(described)
            with self.subTest(described=sorted(described)), self.assertRaises(ValueError):
                preflight.activate(config, report, live, lambda: WINDOW + timedelta(hours=1))
            self.assertFalse(any(c[:2] == ('ecs', 'update-service') for c in calls))
        # Not attached: no Secrets Manager call at all.
        config, report, _, calls, call = AlwaysOnPlan('test_legacy_stack_without_task_image_parameters_is_disabled_only').activation()
        self.assertEqual(preflight.activate(config, report, call, lambda: WINDOW + timedelta(hours=1))['desired_count'], 1)
        self.assertFalse(any(c[0] == 'secretsmanager' for c in calls))


EARLIER = '88d1b19d-db20-4593-993c-de275d4e7318'
LATER = '00000000-0000-4000-8000-0000000000b2'
REDEPLOY = datetime(2026, 11, 1, 17, tzinfo=timezone.utc)
SERVICE_V2 = '877573132739.dkr.ecr.us-east-1.amazonaws.com/genui@sha256:' + 'e' * 64


class Supersede(unittest.TestCase):
    """A redeploy of the same always-on service supersedes its earlier window instead of double-counting it."""

    def earlier(self, legacy=False):
        """The APP-078 shape: a window reserved on Oct 30 that runs to the end-of-November backstop."""
        reserved_at = datetime(2026, 10, 30, 20, tzinfo=timezone.utc)
        config, ledger = always_on(reserved_at)
        config['window_id'] = EARLIER
        ledger['months']['2026-10'] = dict(ledger['months']['2026-11'])
        updated, report = preflight.reserve(config, ledger, reserved_at)
        if legacy:  # a record written before service identities existed, like the live 88d1b19d
            del updated['windows'][EARLIER]['service_identity']
        # Re-reconciled at the redeploy, as runbook step 4.1 requires.
        for entry in updated['months'].values():
            entry['reconciled_at_utc'] = REDEPLOY.strftime('%Y-%m-%dT%H:%M:%SZ')
        return config, updated, report

    def redeploy(self, config, **changes):
        return {**config, 'window_id': LATER, 'image_digest': SERVICE_V2, **changes}

    def test_a_supersede_fits_under_the_caps_where_a_second_plain_window_refuses(self):
        config, ledger, first = self.earlier()
        self.assertEqual(first['cost_by_month']['2026-11']['all_window_compute_reservations_cents'], 8787)
        with self.assertRaisesRegex(ValueError, 'budget exceeded for 2026-11'):
            preflight.reserve(self.redeploy(config), ledger, REDEPLOY)
        updated, report = preflight.reserve(self.redeploy(config, supersedes_window_id=EARLIER), ledger, REDEPLOY)
        self.assertEqual(report['superseded_window_id'], EARLIER)
        self.assertFalse(report['reused_reservation'])
        month = report['cost_by_month']['2026-11']
        # Earlier: Nov 1 00:00-17:00 elapsed plus its three task-hours stay counted (8787 - floor(703 h) = 244);
        # later: 703 h plus three task-hours (8580), exactly the APP-078 figure.
        self.assertEqual(updated['windows'][EARLIER]['counted_compute_cents_by_month'], {'2026-10': first['cost_by_month']['2026-10']['all_window_compute_reservations_cents'], '2026-11': 244})
        self.assertEqual(updated['windows'][LATER]['reserved_compute_cents_by_month'], {'2026-11': 8580})
        self.assertEqual((month['all_window_compute_reservations_cents'], month['superseded_compute_released_cents']), (8580 + 244, 8787 - 244))
        self.assertEqual((month['genui_total_cents'], month['project_total_cents']), (5074 + 8824 + 1500, 5074 + 8824 + 1500 + 3800))
        self.assertLessEqual(month['genui_total_cents'], 21000)
        self.assertLessEqual(month['project_total_cents'], 24800)
        # The caps are unchanged: a supersede that would still exceed them refuses.
        tight = copy.deepcopy(ledger); tight['months']['2026-11']['prior_extra_spend_cents'] = 21000 - 15398 + 1
        with self.assertRaisesRegex(ValueError, 'budget exceeded for 2026-11'):
            preflight.reserve(self.redeploy(config, supersedes_window_id=EARLIER), tight, REDEPLOY)

    def test_the_earlier_record_remains_and_cannot_be_reused(self):
        config, ledger, first = self.earlier()
        before = copy.deepcopy(ledger['windows'][EARLIER])
        later = self.redeploy(config, supersedes_window_id=EARLIER)
        updated, report = preflight.reserve(later, ledger, REDEPLOY)
        self.assertEqual(set(updated['windows']), {EARLIER, LATER})
        kept = updated['windows'][EARLIER]
        self.assertEqual({k: kept[k] for k in before}, before)  # original figures, identity and binding untouched
        self.assertEqual((kept['superseded_by_window_id'], kept['superseded_at_utc']), (LATER, '2026-11-01T17:00:00Z'))
        self.assertEqual(updated['windows'][LATER]['supersedes_window_id'], EARLIER)
        self.assertNotEqual(report['input_sha256'], first['input_sha256'])
        # The superseding window's retry reuses its reservation and changes nothing.
        again, retry = preflight.reserve(dict(later, service_desired_count=1), updated, REDEPLOY + timedelta(minutes=5))
        self.assertEqual((again, retry['reused_reservation'], retry['superseded_window_id']), (updated, True, EARLIER))
        # The superseded window can no longer be retried or activated.
        with self.assertRaisesRegex(ValueError, 'superseded by ' + LATER):
            preflight.reserve(dict(config, service_desired_count=1), updated, REDEPLOY + timedelta(minutes=5))
        # A plain window without supersede is unchanged: no superseded_window_id.
        self.assertIsNone(first['superseded_window_id'])
        self.assertEqual(first['cost_by_month']['2026-11']['superseded_compute_released_cents'], 0)

    def test_a_legacy_record_without_identity_can_be_superseded(self):
        config, ledger, _ = self.earlier(legacy=True)
        updated, report = preflight.reserve(self.redeploy(config, supersedes_window_id=EARLIER), ledger, REDEPLOY)
        self.assertEqual((report['superseded_window_id'], report['cost_by_month']['2026-11']['all_window_compute_reservations_cents']), (EARLIER, 8824))
        self.assertNotIn('service_identity', updated['windows'][EARLIER])

    def test_unknown_already_superseded_or_foreign_windows_refuse(self):
        config, ledger, _ = self.earlier()
        with self.assertRaisesRegex(ValueError, 'not in the ledger'):
            preflight.reserve(self.redeploy(config, supersedes_window_id='00000000-0000-4000-8000-0000000000ff'), ledger, REDEPLOY)
        for bad in (None, 1, EARLIER.upper(), EARLIER + '\n', 'not-a-window'):
            with self.assertRaisesRegex(ValueError, 'canonical UUID'):
                preflight.reserve(self.redeploy(config, supersedes_window_id=bad), ledger, REDEPLOY)
        updated, _ = preflight.reserve(self.redeploy(config, supersedes_window_id=EARLIER), ledger, REDEPLOY)
        third = self.redeploy(config, supersedes_window_id=EARLIER, window_id='00000000-0000-4000-8000-0000000000b3')
        with self.assertRaisesRegex(ValueError, 'already superseded by ' + LATER):
            preflight.reserve(third, updated, REDEPLOY + timedelta(hours=1))
        # Another service (hostname) or plan recorded on the earlier window refuses.
        for field, value in (('hostname', 'other.getforma.dev'), ('account', '123456789012')):
            foreign = copy.deepcopy(ledger); foreign['windows'][EARLIER]['service_identity'][field] = value
            with self.assertRaisesRegex(ValueError, 'another operating plan, service or account'):
                preflight.reserve(self.redeploy(config, supersedes_window_id=EARLIER), foreign, REDEPLOY)
        foreign = copy.deepcopy(ledger); foreign['windows'][EARLIER]['service_identity']['operating_plan'] = 'bounded-window'
        with self.assertRaisesRegex(ValueError, 'another operating plan'):
            preflight.reserve(self.redeploy(config, supersedes_window_id=EARLIER), foreign, REDEPLOY)

    def test_the_live_head_may_be_superseded_again_but_never_into_a_cycle(self):
        config, ledger, _ = self.earlier()
        updated, _ = preflight.reserve(self.redeploy(config, supersedes_window_id=EARLIER), ledger, REDEPLOY)
        # A window cannot supersede itself.
        with self.assertRaisesRegex(ValueError, 'cycle'):
            preflight.reserve(self.redeploy(config, supersedes_window_id=LATER), updated, REDEPLOY)
        # A ledger whose records form a cycle (hand-edited) is refused before anything is reserved.
        # (Times made equal so that only the cycle itself is wrong.)
        cyclic = copy.deepcopy(updated); same = cyclic['windows'][LATER]['created_at_utc']
        cyclic['windows'][EARLIER].update(supersedes_window_id=LATER, created_at_utc=same)
        cyclic['windows'][LATER].update(superseded_by_window_id=EARLIER, superseded_at_utc=same,
                                        counted_compute_cents_by_month=cyclic['windows'][LATER]['reserved_compute_cents_by_month'])
        with self.assertRaisesRegex(ValueError, 'supersession cycle in the ledger'):
            preflight.reserve(self.redeploy(config, window_id='00000000-0000-4000-8000-0000000000b3'), cyclic, REDEPLOY)
        # One-sided or inconsistent supersession records are refused too.
        for mutate in (lambda w: w[LATER].pop('supersedes_window_id'),
                       lambda w: w[EARLIER].pop('counted_compute_cents_by_month'),
                       lambda w: w[EARLIER].update(superseded_at_utc='2026-11-01T18:00:00Z'),
                       lambda w: w[EARLIER]['counted_compute_cents_by_month'].update({'2026-11': 8788})):
            broken = copy.deepcopy(updated); mutate(broken['windows'])
            with self.assertRaises(ValueError):
                preflight.reserve(self.redeploy(config, window_id='00000000-0000-4000-8000-0000000000b3'), broken, REDEPLOY)
        # Superseding the current head (the second redeploy) is a fresh, single-successor link.
        third = self.redeploy(config, window_id='00000000-0000-4000-8000-0000000000b3', supersedes_window_id=LATER,
                              image_digest=SERVICE_V2[:-1] + 'f')
        final, report = preflight.reserve(third, updated, REDEPLOY + timedelta(hours=1))
        self.assertEqual(report['superseded_window_id'], LATER)
        self.assertEqual(len(final['windows']), 3)
        self.assertLessEqual(report['cost_by_month']['2026-11']['genui_total_cents'], 21000)

    def test_future_months_of_the_earlier_window_are_released_entirely(self):
        # Earlier window Nov 20 -> Dec 20; superseded Nov 25: December's reservation (window time and
        # task-hours) is released, November keeps elapsed hours plus the task-hour allowance.
        start = datetime(2026, 11, 20, 12, tzinfo=timezone.utc)
        config, ledger = always_on(start)
        config.update(window_id=EARLIER, deployment_expires_at_utc='2026-12-20T12:00:00Z')
        ledger['months']['2026-12'] = dict(ledger['months']['2026-11'])
        updated, first = preflight.reserve(config, ledger, start)
        later_at = datetime(2026, 11, 25, 12, tzinfo=timezone.utc)
        for entry in updated['months'].values(): entry['reconciled_at_utc'] = later_at.strftime('%Y-%m-%dT%H:%M:%SZ')
        final, report = preflight.reserve(self.redeploy(config, supersedes_window_id=EARLIER), updated, later_at)
        counted = final['windows'][EARLIER]['counted_compute_cents_by_month']
        self.assertEqual(counted['2026-12'], 0)
        rate = preflight.TASK_HOURLY * 100
        # Nov 20 12:00 -> Nov 25 12:00 is 120 h; plus three task-hours: about $14.95.
        self.assertGreaterEqual(counted['2026-11'], int(123 * rate))
        self.assertLessEqual(counted['2026-11'], int(123 * rate) + 2)
        self.assertEqual(report['cost_by_month']['2026-12']['superseded_compute_released_cents'], first['cost_by_month']['2026-12']['all_window_compute_reservations_cents'])


class Abandon(unittest.TestCase):
    """APP-113 review: a redeploy given up before activation must not release the earlier window's compute."""

    def setUp(self):
        self.helper = Supersede()
        self.config, self.ledger, self.first = self.helper.earlier()
        self.later = self.helper.redeploy(self.config, supersedes_window_id=EARLIER)
        self.reserved, self.report = preflight.reserve(self.later, self.ledger, REDEPLOY)

    def test_a_new_window_records_no_activation_until_activate_and_keeps_the_first_request_time(self):
        self.assertEqual(self.reserved['windows'][LATER][preflight.ACTIVATION], '')
        retry, _ = preflight.reserve(dict(self.later, service_desired_count=1), self.reserved, REDEPLOY + timedelta(minutes=5))
        self.assertEqual(retry, self.reserved)  # a plain retry changes nothing
        activated, _ = preflight.reserve(dict(self.later, service_desired_count=1), self.reserved, REDEPLOY + timedelta(minutes=5), activating=True)
        self.assertEqual(activated['windows'][LATER][preflight.ACTIVATION], '2026-11-01T17:05:00Z')
        again, _ = preflight.reserve(dict(self.later, service_desired_count=1), activated, REDEPLOY + timedelta(minutes=9), activating=True)
        self.assertEqual(again['windows'][LATER][preflight.ACTIVATION], '2026-11-01T17:05:00Z')
        # A legacy record without the field gains it at its next activation.
        legacy = copy.deepcopy(self.ledger); del legacy['windows'][EARLIER][preflight.ACTIVATION]
        marked, _ = preflight.reserve(dict(self.config, service_desired_count=1), legacy, REDEPLOY, activating=True)
        self.assertEqual(marked['windows'][EARLIER][preflight.ACTIVATION], '2026-11-01T17:00:00Z')

    def test_abandoning_an_unactivated_successor_restores_the_earlier_window(self):
        before = copy.deepcopy(self.ledger['windows'][EARLIER])
        at = REDEPLOY + timedelta(minutes=30)
        restored, receipt = preflight.abandon(self.reserved, LATER, at)
        self.assertEqual(restored['windows'][EARLIER], before)  # whole reservation counted again, every mark gone
        kept = restored['windows'][LATER]
        self.assertNotIn('supersedes_window_id', kept)
        self.assertEqual((kept['abandoned_at_utc'], kept['abandoned_supersession_of_window_id']), ('2026-11-01T17:30:00Z', EARLIER))
        self.assertEqual(kept['counted_compute_cents_by_month'], preflight.supersede(self.reserved['windows'][LATER], at))
        self.assertLess(kept['counted_compute_cents_by_month']['2026-11'], kept['reserved_compute_cents_by_month']['2026-11'])
        self.assertEqual((receipt['status'], receipt['restored_window_id']), ('abandoned_local_plan_only', EARLIER))
        # The earlier window's own input is live again: retry and activation reserve fit under the caps.
        for entry in restored['months'].values(): entry['reconciled_at_utc'] = '2026-11-01T17:30:00Z'
        again, report = preflight.reserve(dict(self.config, service_desired_count=1), restored, at, activating=True)
        self.assertTrue(report['reused_reservation'])
        self.assertLessEqual(report['cost_by_month']['2026-11']['genui_total_cents'], 21000)
        self.assertEqual(again['windows'][EARLIER][preflight.ACTIVATION], '2026-11-01T17:30:00Z')
        # Nothing was under-counted: the earlier window counts all of it, the abandoned one what it used.
        month = report['cost_by_month']['2026-11']
        self.assertEqual(month['all_window_compute_reservations_cents'], before['reserved_compute_cents_by_month']['2026-11'] + kept['counted_compute_cents_by_month']['2026-11'])
        # The abandoned window can never be retried, activated, abandoned again or superseded.
        with self.assertRaisesRegex(ValueError, 'abandoned'):
            preflight.reserve(self.later, restored, at)
        with self.assertRaisesRegex(ValueError, 'abandoned'):
            preflight.reserve(dict(self.later, service_desired_count=1), restored, at, activating=True)
        with self.assertRaisesRegex(ValueError, 'already abandoned'):
            preflight.abandon(restored, LATER, at)
        third = self.helper.redeploy(self.config, window_id='00000000-0000-4000-8000-0000000000b3', supersedes_window_id=LATER, image_digest=SERVICE_V2[:-1] + 'f')
        with self.assertRaisesRegex(ValueError, 'abandoned'):
            preflight.reserve(third, restored, at)
        # The restored window can be superseded afresh by a new redeploy.
        fresh = self.helper.redeploy(self.config, window_id='00000000-0000-4000-8000-0000000000b3', image_digest=SERVICE_V2[:-1] + 'f', supersedes_window_id=EARLIER)
        final, report = preflight.reserve(fresh, restored, at)
        self.assertEqual(report['superseded_window_id'], EARLIER)
        self.assertEqual(final['windows'][EARLIER]['superseded_by_window_id'], '00000000-0000-4000-8000-0000000000b3')

    def test_activated_unknown_plain_or_superseded_windows_cannot_be_abandoned(self):
        activated, _ = preflight.reserve(dict(self.later, service_desired_count=1), self.reserved, REDEPLOY, activating=True)
        with self.assertRaisesRegex(ValueError, 'requested activation at 2026-11-01T17:00:00Z'):
            preflight.abandon(activated, LATER, REDEPLOY + timedelta(hours=1))
        legacy = copy.deepcopy(self.reserved); del legacy['windows'][LATER][preflight.ACTIVATION]
        with self.assertRaisesRegex(ValueError, 'activation state is unknown'):
            preflight.abandon(legacy, LATER, REDEPLOY + timedelta(hours=1))
        with self.assertRaisesRegex(ValueError, 'only a window that supersedes another'):
            preflight.abandon(self.reserved, EARLIER, REDEPLOY + timedelta(hours=1))
        with self.assertRaisesRegex(ValueError, 'not in the ledger'):
            preflight.abandon(self.reserved, '00000000-0000-4000-8000-0000000000ff', REDEPLOY)
        with self.assertRaisesRegex(ValueError, 'canonical UUID'):
            preflight.abandon(self.reserved, LATER.upper(), REDEPLOY)
        third = self.helper.redeploy(self.config, window_id='00000000-0000-4000-8000-0000000000b3', supersedes_window_id=LATER, image_digest=SERVICE_V2[:-1] + 'f')
        chained, _ = preflight.reserve(third, self.reserved, REDEPLOY + timedelta(hours=1))
        with self.assertRaisesRegex(ValueError, 'itself superseded'):
            preflight.abandon(chained, LATER, REDEPLOY + timedelta(hours=2))
        # The head of the chain is abandonable; LATER is restored as the live head.
        restored, receipt = preflight.abandon(chained, '00000000-0000-4000-8000-0000000000b3', REDEPLOY + timedelta(hours=2))
        self.assertEqual(receipt['restored_window_id'], LATER)
        self.assertNotIn('superseded_by_window_id', restored['windows'][LATER])
        self.assertEqual(restored['windows'][EARLIER]['superseded_by_window_id'], LATER)

    def test_inconsistent_abandoned_records_are_refused(self):
        restored, _ = preflight.abandon(self.reserved, LATER, REDEPLOY + timedelta(minutes=30))
        preflight.validate_windows(restored['windows'], 'always-on-beta')  # the unmutated record is valid
        for mutate in (lambda w: w[LATER].pop('abandoned_supersession_of_window_id'),
                       lambda w: w[LATER].pop('counted_compute_cents_by_month'),
                       lambda w: w[LATER].update(abandoned_supersession_of_window_id='00000000-0000-4000-8000-0000000000ff'),
                       lambda w: w[LATER].update(abandoned_at_utc='2026-10-01T00:00:00Z'),
                       lambda w: w[LATER].update(activation_requested_at_utc='2026-11-01T17:10:00Z'),
                       lambda w: w[LATER].update(supersedes_window_id=EARLIER),
                       lambda w: w[LATER]['counted_compute_cents_by_month'].update({'2026-11': 10 ** 6}),
                       lambda w: w[EARLIER].update(counted_compute_cents_by_month=w[EARLIER]['reserved_compute_cents_by_month']),
                       lambda w: w[EARLIER].update(activation_requested_at_utc='not-a-time')):
            broken = copy.deepcopy(restored); mutate(broken['windows'])
            with self.assertRaises(ValueError):
                preflight.validate_windows(broken['windows'], 'always-on-beta')

    def test_cli_abandon_rewrites_the_private_ledger_and_refuses_bad_arguments(self):
        # The CLI uses the real clock: move the two reservations into the recent past.
        ledger = copy.deepcopy(self.reserved); now = datetime.now(timezone.utc).replace(microsecond=0)
        ledger['windows'][EARLIER]['created_at_utc'] = (now - timedelta(hours=2)).strftime('%Y-%m-%dT%H:%M:%SZ')
        ledger['windows'][LATER]['created_at_utc'] = ledger['windows'][EARLIER]['superseded_at_utc'] = (now - timedelta(hours=1)).strftime('%Y-%m-%dT%H:%M:%SZ')
        with tempfile.TemporaryDirectory() as directory:
            book = Path(directory) / 'ledger.json'
            book.write_text(json.dumps(ledger)); book.chmod(0o600)
            done = subprocess.run([sys.executable, str(PATH), '--ledger', str(book), '--abandon', LATER], capture_output=True, text=True)
            self.assertEqual(done.returncode, 0, done.stderr)
            self.assertEqual(json.loads(done.stdout)['restored_window_id'], EARLIER)
            saved = json.loads(book.read_text())
            self.assertIn('abandoned_at_utc', saved['windows'][LATER])
            self.assertNotIn('superseded_by_window_id', saved['windows'][EARLIER])
            self.assertEqual(book.stat().st_mode & 0o777, 0o600)
            again = subprocess.run([sys.executable, str(PATH), '--ledger', str(book), '--abandon', LATER], capture_output=True, text=True)
            self.assertNotEqual(again.returncode, 0)
            self.assertIn('already abandoned', again.stderr)
            source = Path(directory) / 'input.json'; source.write_text(json.dumps(self.later))
            for extra in (['--abandon', LATER, '--input', str(source)], ['--abandon', LATER, '--activate'], []):
                bad = subprocess.run([sys.executable, str(PATH), '--ledger', str(book), *extra], capture_output=True, text=True)
                self.assertEqual(bad.returncode, 2, extra)


class TaskSize(unittest.TestCase):
    """APP-216 part 2: the TaskCpu/TaskMemoryMiB stack parameters in the window receipt."""

    def reserve(self, **size):
        config, ledger = inputs(); config.update(size)
        return preflight.reserve(config, ledger, NOW)[1]

    def test_the_default_is_todays_size_and_keeps_the_binding(self):
        absent = self.reserve()
        self.assertEqual((absent['cloudformation_parameters']['TaskCpu'], absent['cloudformation_parameters']['TaskMemoryMiB']), ('2048', '8192'))
        explicit = self.reserve(task_cpu=2048, task_memory_mib=8192)
        self.assertEqual(explicit['input_sha256'], absent['input_sha256'])
        self.assertEqual(explicit['cloudformation_parameters'], absent['cloudformation_parameters'])
        self.assertEqual(preflight.task_hourly(2048, 8192), preflight.TASK_HOURLY)

    def test_only_the_historical_size_stays_out_of_the_binding_if_the_default_moves(self):
        # APP-216 review: the exclusion is pinned to the fixed 2048 / 8192 every earlier
        # template ran, not to whatever task-size.json's default says later.
        absent = self.reserve()['input_sha256']
        with mock.patch.dict(preflight.TASK_SIZE_DEFAULT, task_memory_mib=6144):
            self.assertEqual(self.reserve(task_cpu=2048, task_memory_mib=8192)['input_sha256'], absent)
            self.assertNotEqual(self.reserve(task_cpu=2048, task_memory_mib=6144)['input_sha256'], absent)

    def test_a_smaller_admitted_size_is_its_own_window_at_the_reserved_rate(self):
        default, smaller = self.reserve(), self.reserve(task_cpu=2048, task_memory_mib=6144)
        self.assertEqual((smaller['cloudformation_parameters']['TaskCpu'], smaller['cloudformation_parameters']['TaskMemoryMiB']), ('2048', '6144'))
        self.assertNotEqual(smaller['input_sha256'], default['input_sha256'])
        self.assertEqual(smaller['cost_by_month'], default['cost_by_month'])
        for cpu, memory in [(1024, 6144), (1024, 8192), (2048, 7168)]:
            self.assertEqual(self.reserve(task_cpu=cpu, task_memory_mib=memory)['cloudformation_parameters']['TaskMemoryMiB'], str(memory))

    def test_the_floor_the_fargate_pairs_and_the_rate_are_refused_in_preflight(self):
        self.assertEqual(preflight.task_memory_floor_mib(), 6144)
        cases = [({'task_cpu': 2048}, 'set together'), ({'task_memory_mib': 6144}, 'set together'),
                 ({'task_cpu': 2048, 'task_memory_mib': 4096}, 'parser bound'), ({'task_cpu': 2048, 'task_memory_mib': 5120}, 'parser bound'),
                 ({'task_cpu': 4096, 'task_memory_mib': 6144}, 'Fargate-valid'), ({'task_cpu': 1024, 'task_memory_mib': 9216}, 'Fargate-valid'),
                 ({'task_cpu': '2048', 'task_memory_mib': 8192}, 'integer'), ({'task_cpu': 2048, 'task_memory_mib': True}, 'integer'),
                 ({'task_cpu': 2048, 'task_memory_mib': 17408}, 'at most'), ({'task_cpu': 8192, 'task_memory_mib': 16384}, 'at most'),
                 ({'task_cpu': 4096, 'task_memory_mib': 8192}, 'priced above'), ({'task_cpu': 2048, 'task_memory_mib': 9216}, 'priced above')]
        for size, message in cases:
            with self.subTest(size=size), self.assertRaisesRegex(ValueError, message):
                self.reserve(**size)

    def test_activation_reads_the_live_size_even_on_a_stack_from_before_the_parameters(self):
        fixture = Preflight('test_activation_checks_live_stop_and_service_before_count_one')
        config, report, stack, _, _, calls, call = fixture.activation_fixture()
        stack['Parameters'][:] = [p for p in stack['Parameters'] if p['ParameterKey'] not in ('TaskCpu', 'TaskMemoryMiB')]
        self.assertEqual(preflight.activate(config, report, call, lambda: NOW)['status'], 'activation_requested_not_healthy')
        # A receipt naming another size never activates such a stack: it ran the fixed 2 vCPU / 8 GiB.
        config, report, stack, _, _, calls, call = fixture.activation_fixture()
        stack['Parameters'][:] = [p for p in stack['Parameters'] if p['ParameterKey'] not in ('TaskCpu', 'TaskMemoryMiB')]
        report['cloudformation_parameters'].update(TaskMemoryMiB='6144')
        with self.assertRaisesRegex(ValueError, 'deployed parameters differ'):
            preflight.activate(config, report, call, lambda: NOW)
        self.assertFalse(any(c[:2] == ('ecs', 'update-service') for c in calls))


if __name__ == '__main__':
    unittest.main()
