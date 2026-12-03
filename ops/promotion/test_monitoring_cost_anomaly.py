"""Pins the standalone cost anomaly template (ops/monitoring/cost-anomaly.json, APP-218 item 2): one AWS services monitor,
created only when the account has none, one daily email subscription with a dollar threshold, nothing of the beta's stack,
no IAM resource and no account literal."""
import json
from pathlib import Path
import re
import unittest

MONITORING = Path(__file__).resolve().parents[1] / 'monitoring'
ROOT = MONITORING.parents[1]
TEMPLATE = MONITORING / 'cost-anomaly.json'
RUNBOOK = ROOT / 'docs' / 'operations' / 'TRIAL-RUNBOOK.md'
ALARMS = MONITORING / 'alarms.json'


class CostAnomalyTemplate(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.template = json.loads(TEMPLATE.read_text())
        cls.resources = cls.template['Resources']
        cls.parameters = cls.template['Parameters']

    def test_resources_are_one_services_monitor_and_one_daily_email_subscription(self):
        self.assertEqual({name: r['Type'] for name, r in self.resources.items()},
                         {'ServicesMonitor': 'AWS::CE::AnomalyMonitor', 'DailyEmailSubscription': 'AWS::CE::AnomalySubscription'})
        monitor = self.resources['ServicesMonitor']
        self.assertEqual(monitor['Properties'], {'MonitorName': 'forma-beta-services', 'MonitorType': 'DIMENSIONAL', 'MonitorDimension': 'SERVICE'})

    def test_the_monitor_is_created_only_when_no_existing_one_is_passed(self):
        # An account holds only one AWS services monitor; a second create fails, so an existing one is reused by ARN.
        self.assertEqual(self.template['Conditions'], {'CreateMonitor': {'Fn::Equals': [{'Ref': 'ExistingMonitorArn'}, '']}})
        self.assertEqual(self.resources['ServicesMonitor']['Condition'], 'CreateMonitor')
        chosen = {'Fn::If': ['CreateMonitor', {'Ref': 'ServicesMonitor'}, {'Ref': 'ExistingMonitorArn'}]}
        self.assertEqual(self.resources['DailyEmailSubscription']['Properties']['MonitorArnList'], [chosen])
        self.assertEqual(self.template['Outputs']['MonitorArn']['Value'], chosen)
        pattern = re.compile(self.parameters['ExistingMonitorArn']['AllowedPattern'])
        self.assertEqual(self.parameters['ExistingMonitorArn']['Default'], '')
        self.assertTrue(pattern.match(''))
        self.assertTrue(pattern.match('arn:aws:ce::123456789012:anomalymonitor/0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0'))
        self.assertIsNone(pattern.match('arn:aws:sns:us-east-1:123456789012:topic'))

    def test_the_subscription_mails_daily_above_a_dollar_impact(self):
        properties = self.resources['DailyEmailSubscription']['Properties']
        self.assertEqual(properties['Frequency'], 'DAILY')  # email subscribers need DAILY or WEEKLY; IMMEDIATE is SNS-only
        self.assertEqual(properties['Subscribers'], [{'Type': 'EMAIL', 'Address': {'Ref': 'NotificationEmail'}}])
        self.assertNotIn('Threshold', properties)  # the deprecated numeric form
        expression = json.loads(properties['ThresholdExpression']['Fn::Sub'].replace('${ImpactThresholdDollars}', '5'))
        self.assertEqual(expression, {'Dimensions': {'Key': 'ANOMALY_TOTAL_IMPACT_ABSOLUTE',
                                                     'MatchOptions': ['GREATER_THAN_OR_EQUAL'], 'Values': ['5']}})
        threshold = self.parameters['ImpactThresholdDollars']
        self.assertEqual((threshold['Type'], threshold['Default'], threshold['MinValue'], threshold['MaxValue']), ('Number', 5, 1, 100))

    def test_the_email_parameter_matches_the_trial_alarms(self):
        alarms = json.loads(ALARMS.read_text())['Parameters']['NotificationEmail']
        email = self.parameters['NotificationEmail']
        self.assertEqual((email['Type'], email['AllowedPattern']), (alarms['Type'], alarms['AllowedPattern']))
        self.assertNotIn('Default', email)

    def test_no_iam_no_transform_and_validate_template_needs_no_capability(self):
        self.assertLessEqual(len(self.template['Description']), 1024)
        self.assertNotIn('Transform', self.template)
        for resource in self.resources.values():
            self.assertFalse(resource['Type'].startswith(('AWS::IAM::', 'AWS::Serverless::', 'AWS::CloudFormation::')), resource['Type'])

    def test_no_private_identifier_is_embedded(self):
        text = TEMPLATE.read_text()
        for private in ('877573132739', '@getforma.dev', '/Users/', 'Fn::ImportValue', 'AWS::AccountId'):
            self.assertNotIn(private, text)
        self.assertIsNone(re.search(r'(?<![0-9])[0-9]{12}(?![0-9])', text))

    def test_infra_src_owns_no_cost_anomaly_resource(self):
        for source in (ROOT / 'infra' / 'src').glob('*.ts'):
            text = source.read_text()
            for owned in ('AWS::CE::', 'CfnAnomalyMonitor', 'CfnAnomalySubscription', "aws-cdk-lib/aws-ce'"):
                self.assertFalse(owned in text, f'{source.name}: {owned}')

    def test_the_runbook_section_named_in_the_description_exists(self):
        self.assertIn('TRIAL-RUNBOOK.md 11.9', self.template['Description'])
        self.assertRegex(RUNBOOK.read_text(), r'(?m)^### 11\.9 Cost anomaly alerts')


if __name__ == '__main__':
    unittest.main()
