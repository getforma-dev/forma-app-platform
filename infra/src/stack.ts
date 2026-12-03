import { Aws, CfnCondition, CfnOutput, CfnParameter, CfnRule, Duration, Fn, RemovalPolicy, SecretValue, Stack, StackProps, Tags, Token, Validations } from 'aws-cdk-lib';
import * as acm from 'aws-cdk-lib/aws-certificatemanager';
import * as ec2 from 'aws-cdk-lib/aws-ec2';
import * as ecs from 'aws-cdk-lib/aws-ecs';
import * as elbv2 from 'aws-cdk-lib/aws-elasticloadbalancingv2';
import * as iam from 'aws-cdk-lib/aws-iam';
import * as kms from 'aws-cdk-lib/aws-kms';
import * as logs from 'aws-cdk-lib/aws-logs';
import * as rds from 'aws-cdk-lib/aws-rds';
import * as s3 from 'aws-cdk-lib/aws-s3';
import { readFileSync } from 'node:fs';
import * as scheduler from 'aws-cdk-lib/aws-scheduler';
import * as secretsmanager from 'aws-cdk-lib/aws-secretsmanager';
import { Construct } from 'constructs';
import { CLEAN_TRIAL_CONTEXT, cleanTrialConfiguration, SharedBroker, SHARED_BROKER_JSON_ENV } from './shared-broker.js';
import { acknowledgeRuledTaskSize, taskSizeParameters } from './task-size.js';

// The temporary ingress trial is one real operator address; public mode uses /0.
// Keep the operator address separately so /0 can never masquerade as that trial.
const octet = '(?:25[0-5]|2[0-4][0-9]|1[0-9]{2}|[1-9]?[0-9])';
export const OPERATOR_CIDR_PATTERN = `^(?!(?:0|10|127)\\.)(?!100\\.(?:6[4-9]|[7-9][0-9]|1[01][0-9]|12[0-7])\\.)(?!169\\.254\\.)(?!172\\.(?:1[6-9]|2[0-9]|3[01])\\.)(?!192\\.168\\.)(?!192\\.0\\.[02]\\.)(?!192\\.88\\.99\\.)(?!198\\.(?:18|19)\\.)(?!198\\.51\\.100\\.)(?!203\\.0\\.113\\.)(?!2(?:2[4-9]|[3-5][0-9])\\.)${octet}(?:\\.${octet}){3}/32(?![\\s\\S])`;
const EXPIRY_UTC_PATTERN = '^20[0-9]{2}-(?:0[1-9]|1[0-2])-(?:0[1-9]|[12][0-9]|3[01])T(?:[01][0-9]|2[0-3]):[0-5][0-9]:[0-5][0-9]Z(?![\\s\\S])';
const IMAGE_DIGEST_BODY = '[0-9]{12}\\.dkr\\.ecr\\.[a-z0-9-]+\\.amazonaws\\.com/[a-z0-9]+(?:[._-][a-z0-9]+)*(?:/[a-z0-9]+(?:[._-][a-z0-9]+)*)*@sha256:[0-9a-f]{64}';
export const IMAGE_DIGEST_PATTERN = `^${IMAGE_DIGEST_BODY}(?![\\s\\S])`;
// Empty, or a reviewed digest of the separate APP-075 qualification image.
export const QUALIFICATION_IMAGE_PATTERN = `^(?:|${IMAGE_DIGEST_BODY})(?![\\s\\S])`;
// Empty, or a reviewed digest of the separate APP-077 operator image.
export const OPERATOR_IMAGE_PATTERN = `^(?:|${IMAGE_DIGEST_BODY})(?![\\s\\S])`;
// APP-074 review m11: the GENUI_AUTH_QUALIFICATION_CONFIG_JSON injection (its
// parameter, conditional read policy and secret entry) is retired: runtime.py
// refuses it in every mode, so offering it could only crash-loop the service.
// ADR-003 amendment 2026-10-30 (review M1): the one injected secret is the
// environment's provider capability map, read by runtime.py serve().
export const CAPABILITY_SECRET_ENV = 'GENUI_PROVIDER_CAPABILITIES_JSON';
export const CAPABILITY_SECRET_ID_ENV = 'GENUI_PROVIDER_CAPABILITY_SECRET_ID';
// APP-078 B1: the hosted sign-in configuration (ADR-006 provider routing and the
// closed identity registry) is one more secret injected into the service
// container only; runtime.py serve() writes it as the two private files the
// service reads (GENUI_AUTH_CONFIG_FILE, GENUI_IDENTITY_REGISTRY_FILE).
export const AUTH_CONFIGURATION_ENV = 'GENUI_AUTH_CONFIGURATION_JSON';
export const AUTH_CONFIGURATION_SECRET_ID_ENV = 'GENUI_AUTH_CONFIGURATION_SECRET_ID';
// APP-093 (ADR-011 §4): the composer's model key, one more secret injected into the
// service container only, as the plain environment variable the Rust service reads
// (composer/model.rs KEY_ENV; runtime.py serve() passes its environment through).
// Written by the operator (PutSecretValue from a pipe, never argv); the initial `{}`
// is "no key": the composer answers composer_unavailable and nothing else changes.
export const COMPOSER_KEY_ENV = 'ANTHROPIC_API_KEY';
// APP-100 (ADR-011 pitch): the Slack app's bot token and signing secret, from the
// SlackApp secret's two JSON keys, injected into the service container only as these
// two variables (slack/mod.rs reads them; runtime.py serve() passes its environment
// through). Victor writes the values (PutSecretValue from a pipe, never argv). The
// initial value names both keys empty, which the service treats as "no Slack app":
// every Slack route answers the uniform 404 and nothing posts. (A bare `{}` would
// stop the task from starting: ECS refuses a JSON-key secret whose key is absent.)
export const SLACK_BOT_TOKEN_ENV = 'SLACK_BOT_TOKEN';
export const SLACK_SIGNING_SECRET_ENV = 'SLACK_SIGNING_SECRET';
export const SLACK_APP_PLACEHOLDER = '{"bot_token":"","signing_secret":""}';
// ADR-011 pitch (APP-095): the same-origin path of the organization's event stream
// the canvas island subscribes to; set on the service task so live updates are on.
export const CANVAS_EVENTS_URL_ENV = 'GENUI_CANVAS_EVENTS_URL';
export const CANVAS_EVENTS_URL = '/v1/events';
// The composer route's deadline (app/src/composer/routes.rs COMPOSE_DEADLINE) plus
// ten seconds; the ALB must not close an idle connection before the route answers.
export const COMPOSE_DEADLINE_SECONDS = 120;
export const ALB_IDLE_TIMEOUT_SECONDS = COMPOSE_DEADLINE_SECONDS + 10;
// ADR-011 demo mode (APP-098 demo shortcuts register): the organizations whose
// members' rehearsed intents are answered without a model call (app/src/demo.rs).
// Victor, 2026-10-30, pitch deploy decision P1: Northstar, the synthetic fixture
// organization the pitch personas' accounts belong to (docs/pitch/DEPLOY-RUNBOOK.md).
// Superseded the earlier canary-only choice; a dedicated demo tenant is the proper
// fix (APP-098 DS-05, APP-097).
export const DEMO_ORGANIZATIONS_ENV = 'GENUI_DEMO_ORGANIZATIONS';
// The two synthetic tenants, in key order: Northstar (…0001) and Canary (…0002).
export const TENANT_IDS = ['00000000-0000-4000-8000-000000000001', '00000000-0000-4000-8000-000000000002'] as const;
export const DEMO_ORGANIZATION_ID = TENANT_IDS[0];
// app/src/demo.rs requires this switch as well as the organization list
// (the action path's rehearsed parser); both name the same demo scope.
export const DEMO_MODE_ENV = 'GENUI_DEMO_MODE';
// ADR-011 pitch (APP-096, APP-098 DS-44): member display names for the demo
// personas, read at synth from the private file named by the `displayNamesFile`
// context value (`{"members":[{"principal_id","display_name"}]}`), passed to
// the task inline as GENUI_DISPLAY_NAMES_JSON (app/src/directory.rs). Absent
// context: no variable, every member keeps the neutral label.
export const DISPLAY_NAMES_JSON_ENV = 'GENUI_DISPLAY_NAMES_JSON';
export const DISPLAY_NAMES_CONTEXT = 'displayNamesFile';
// Readable sign-in aliases (2026-10-31): `/signin/northstar` routes as the
// organization's random handle. Read at synth from the private file named by the
// `signinAliasesFile` context ({"aliases":[{"name","handle"}]}); passed inline as
// GENUI_SIGNIN_ALIASES_JSON (app/src/auth/aliases.rs). Absent: no aliases.
export const SIGNIN_ALIASES_JSON_ENV = 'GENUI_SIGNIN_ALIASES_JSON';
export const SIGNIN_ALIASES_CONTEXT = 'signinAliasesFile';
const HANDLE = /^[a-z2-7]{26}$/;
const ALIAS = /^[a-z0-9](?:[a-z0-9-]{0,38}[a-z0-9])?$/;
export function signinAliasesEnvironment(path: unknown): Record<string, string> {
  if (path === undefined) return {};
  if (typeof path !== 'string' || path === '') throw new Error('signinAliasesFile must name a file');
  const aliases = JSON.parse(readFileSync(path, 'utf8'))?.aliases;
  if (!Array.isArray(aliases) || aliases.length > 20) throw new Error('signinAliasesFile: aliases must be a list of at most 20');
  const seen = new Set<string>();
  const clean = aliases.map((alias: any) => {
    const keys = Object.keys(alias ?? {}).sort().join(',');
    if (keys !== 'handle,name' || typeof alias.name !== 'string' || typeof alias.handle !== 'string'
      || !ALIAS.test(alias.name) || alias.name.length < 2 || alias.name.length === 26 || !HANDLE.test(alias.handle) || seen.has(alias.name)) {
      throw new Error('signinAliasesFile: each alias is exactly {name, handle} with a unique readable name');
    }
    seen.add(alias.name);
    return { name: alias.name, handle: alias.handle };
  });
  return { [SIGNIN_ALIASES_JSON_ENV]: JSON.stringify({ aliases: clean }) };
}
const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[47][0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/;
// app/src/directory.rs MAX_NAME_CHARACTERS and usable_name: 1..=80 characters (Unicode scalar
// values, not UTF-16 units), not blank, no control character (Rust char::is_control is Cc: C0,
// DEL and C1). Stricter here, at synth: no format characters (Cf: bidi overrides and isolates,
// zero-width joiners, BOM) and no line or paragraph separators, so a name cannot reorder or hide
// text around it on the members list or the approver chip.
export const MAX_DISPLAY_NAME_CHARACTERS = 80;
export function usableDisplayName(value: unknown): value is string {
  if (typeof value !== 'string') return false;
  const count = [...value].length;
  return count >= 1 && count <= MAX_DISPLAY_NAME_CHARACTERS && value.trim() !== ''
    && !/[\p{Cc}\p{Cf}\p{Zl}\p{Zp}]/u.test(value);
}
export function displayNamesEnvironment(path: unknown): Record<string, string> {
  if (path === undefined) return {};
  if (typeof path !== 'string' || path === '') throw new Error('displayNamesFile must name a file');
  const parsed = JSON.parse(readFileSync(path, 'utf8'));
  const members = parsed?.members;
  if (!Array.isArray(members) || members.length > 50) throw new Error('displayNamesFile: members must be a list of at most 50');
  const seen = new Set<string>();
  const clean = members.map((member: any) => {
    const keys = Object.keys(member ?? {}).sort().join(',');
    if (keys !== 'display_name,principal_id' || typeof member.principal_id !== 'string' || !UUID.test(member.principal_id)
      || !usableDisplayName(member.display_name)) {
      throw new Error('displayNamesFile: each member is exactly {principal_id, display_name} with a usable name');
    }
    // The service keys names by principal: a repeat would silently keep only one of them.
    if (seen.has(member.principal_id)) throw new Error('displayNamesFile: each principal_id appears once');
    seen.add(member.principal_id);
    // The service trims the name it shows; the deployed value is that trimmed name.
    return { principal_id: member.principal_id, display_name: member.display_name.trim() };
  });
  return { [DISPLAY_NAMES_JSON_ENV]: JSON.stringify({ members: clean }) };
}
// ADR-003 amendment 2026-10-30 (managed invitations; APP-076 G2), as revised the same
// day after FormaStack's answers: two inputs reach the managed operator task only.
// FormaStack's existing tenant-scoped fAuth management secret (for Northstar
// `fauth-beta/management/northstar`, JSON `{tenant_id, management_key}`) is attached
// by ARN (parameter ProviderManagementSecretArn, approval A12), never copied: ECS
// injects its two JSON keys, beside the non-secret management URL (parameter
// ProviderManagementUrl), into the operator container alone
// (provider_management.management_configuration). The operator's invitation input
// (the invitees' addresses bound to minted code digests, written by the operator host
// immediately before an issue task and emptied right after;
// admission_operator.invitation_input) is GenUI's own short-lived secret. Neither
// value ever enters an override, argv, CloudTrail or a log; the service task reads
// neither.
export const PROVIDER_MANAGEMENT_URL_ENV = 'GENUI_PROVIDER_MANAGEMENT_URL';
export const PROVIDER_MANAGEMENT_KEY_ENV = 'GENUI_PROVIDER_MANAGEMENT_SECRET_KEY';
export const PROVIDER_MANAGEMENT_TENANT_ENV = 'GENUI_PROVIDER_MANAGEMENT_SECRET_TENANT_ID';
export const INVITATION_INPUT_ENV = 'GENUI_OPERATOR_INVITATION_INPUT_JSON';
// Empty (not attached), or one complete Secrets Manager secret ARN (with its six-character
// suffix, as the ECS JSON-key form requires); preflight also requires this account and region.
export const PROVIDER_MANAGEMENT_SECRET_ARN_PATTERN = '^(?:|arn:aws:secretsmanager:[a-z]{2}(?:-[a-z]+)+-[0-9]:[0-9]{12}:secret:[A-Za-z0-9/_+=.@-]{1,512}-[A-Za-z0-9]{6})(?![\\s\\S])';
// Empty, or an https origin with no path, query, credentials or fragment.
export const PROVIDER_MANAGEMENT_URL_PATTERN = '^(?:|https://[a-z0-9](?:[a-z0-9.-]{0,251}[a-z0-9])?(?::[0-9]{1,5})?)(?![\\s\\S])';

/** Reviewable deployment model. Synth/tests never create cloud resources. */
export class GenuiFoundation extends Stack {
  constructor(scope: Construct, id: string, props?: StackProps) {
    super(scope, id, props);
    const cleanTrial = cleanTrialConfiguration(this.node.tryGetContext(CLEAN_TRIAL_CONTEXT));
    if (cleanTrial && this.node.tryGetContext(DISPLAY_NAMES_CONTEXT) !== undefined) {
      throw new Error('A clean trial does not accept sandbox persona display names');
    }
    Tags.of(this).add('Application', 'forma-app-platform');
    Tags.of(this).add('Environment', 'synthetic');
    const operator = new CfnParameter(this, 'Operator', { type: 'String', minLength: 1, description: 'Named operator before provisioning' });
    // '100' is ADR-003's bounded 48-hour window; '170' is the always-on beta
    // figure Victor approved on 2026-10-29 (ADR-008). preflight.py selects it
    // from the reserved operating plan; neither is an AWS billing hard-stop.
    const budget = new CfnParameter(this, 'MonthlyBudgetUsd', { type: 'Number', default: 100, allowedValues: ['100', '170'], description: 'Approved monthly GenUI operating figure: 100 for the bounded qualification window, 170 for the approved always-on beta. Preflight accounts for retained resources and other spending. This is not an AWS billing hard-stop.' });
    const ingressMode = new CfnParameter(this, 'IngressMode', { type: 'String', default: 'public', allowedValues: ['operator', 'public'], description: 'operator only for the temporary /32 ingress trial; public HTTPS is the selected beta mode. Application access requires its separately tested signup/invite gate.' });
    const publicIngress = new CfnCondition(this, 'PublicIngress', { expression: Fn.conditionEquals(ingressMode.valueAsString, 'public') });
    const operatorCidr = new CfnParameter(this, 'OperatorIpv4Cidr', {
      type: 'String', allowedPattern: OPERATOR_CIDR_PATTERN,
      constraintDescription: 'Supply the real operator public IPv4 /32; broad/private/reserved placeholder ranges are not accepted.',
      description: 'Recorded operator address for the temporary ingress trial. Public mode uses 0.0.0.0/0 instead.',
    });
    const expiresAt = new CfnParameter(this, 'DeploymentExpiresAtUtc', { type: 'String', allowedPattern: EXPIRY_UTC_PATTERN, description: 'Required UTC timestamp YYYY-MM-DDTHH:MM:SSZ. Run scripts/preflight.py immediately before deployment; expiry must be real, future and at most 48 hours away.' });
    const certificateArn = new CfnParameter(this, 'TlsCertificateArn', {
      type: 'String', allowedPattern: '^arn:aws:acm:[a-z0-9-]+:[0-9]{12}:certificate/[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}(?![\\s\\S])',
      description: 'Existing issued ACM certificate ARN in this account/region for the operator-owned application hostname; no certificate or DNS name is invented.',
    });
    const desiredCount = new CfnParameter(this, 'ServiceDesiredCount', {
      type: 'Number', default: 0, allowedValues: ['0'],
      description: 'Template creates service at zero; later unrelated updates may preserve actual count drift. Observe service/tasks stopped before replacing image/window/schedule. Activate only through the live-checked preflight path.',
    });
    Tags.of(this).add('Operator', operator.valueAsString, { excludeResourceTypes: ['aws:cdk:stack'] });
    Tags.of(this).add('ApprovedMonthlyBudgetUsd', budget.valueAsString, { excludeResourceTypes: ['aws:cdk:stack'] });
    const vpc = new ec2.Vpc(this, 'Vpc', {
      ipAddresses: ec2.IpAddresses.cidr('10.72.0.0/16'), maxAzs: 2, natGateways: 0,
      subnetConfiguration: [
        { name: 'public', subnetType: ec2.SubnetType.PUBLIC, cidrMask: 24 },
        { name: 'database', subnetType: ec2.SubnetType.PRIVATE_ISOLATED, cidrMask: 24 },
      ],
    });
    const taskSecurity = new ec2.SecurityGroup(this, 'TaskSecurity', { vpc, allowAllOutbound: false });
    taskSecurity.addEgressRule(ec2.Peer.anyIpv4(), ec2.Port.tcp(443), 'AWS/provider HTTPS; application disclosure policy remains separate');
    const databaseSecurity = new ec2.SecurityGroup(this, 'DatabaseSecurity', { vpc, allowAllOutbound: false });
    databaseSecurity.addIngressRule(taskSecurity, ec2.Port.tcp(5432), 'Only app task identity reaches PostgreSQL');
    taskSecurity.addEgressRule(databaseSecurity, ec2.Port.tcp(5432), 'PostgreSQL');
    const migrationSecret = new rds.DatabaseSecret(this, 'MigrationSecret', { username: 'genui_migration' });
    migrationSecret.applyRemovalPolicy(RemovalPolicy.RETAIN);
    const database = new rds.DatabaseInstance(this, 'Database', {
      engine: rds.DatabaseInstanceEngine.postgres({ version: rds.PostgresEngineVersion.VER_16_13 }),
      instanceType: ec2.InstanceType.of(ec2.InstanceClass.T4G, ec2.InstanceSize.SMALL),
      vpc, vpcSubnets: { subnetType: ec2.SubnetType.PRIVATE_ISOLATED }, securityGroups: [databaseSecurity],
      credentials: rds.Credentials.fromSecret(migrationSecret), databaseName: 'genui',
      allocatedStorage: 20, storageEncrypted: true, storageType: rds.StorageType.GP3,
      publiclyAccessible: false, multiAz: false, iamAuthentication: true, backupRetention: Duration.days(7),
      autoMinorVersionUpgrade: false, deletionProtection: true, removalPolicy: RemovalPolicy.RETAIN,
      parameters: { 'rds.force_ssl': '1' },
    });
    const tenantIds = [...TENANT_IDS, ...(cleanTrial ? [cleanTrial.organization_id] : [])];
    const keys = ['northstar', 'canary', ...(cleanTrial ? ['cleanTrial'] : [])].map(name => new kms.Key(this, `${name}Key`, {
      description: `GenUI synthetic ${name} organization`, enableKeyRotation: true, removalPolicy: RemovalPolicy.RETAIN,
    }));
    const bucket = new s3.Bucket(this, 'Evidence', {
      versioned: true, encryption: s3.BucketEncryption.KMS, encryptionKey: keys[0], bucketKeyEnabled: false,
      blockPublicAccess: s3.BlockPublicAccess.BLOCK_ALL, enforceSSL: true, removalPolicy: RemovalPolicy.RETAIN,
      objectOwnership: s3.ObjectOwnership.BUCKET_OWNER_ENFORCED,
    });
    const taskRole = new iam.Role(this, 'TaskRole', { assumedBy: new iam.ServicePrincipal('ecs-tasks.amazonaws.com') });
    const databaseRoles: Record<string, string> = {};
    for (const role of ['workspace', 'control', 'data', 'worker']) {
      const access = new iam.Role(this, `DatabaseAccess${role}`, { assumedBy: new iam.ArnPrincipal(taskRole.roleArn), maxSessionDuration: Duration.hours(1) });
      database.grantConnect(access, `genui_${role}`);
      taskRole.addToPolicy(new iam.PolicyStatement({ actions: ['sts:AssumeRole'], resources: [access.roleArn] }));
      databaseRoles[role] = access.roleArn;
    }
    // In the demo's one process, task compromise reaches all logical roles.
    // Prefix and key policies bound configuration errors; separate deployments
    // and credentials are a later managed-pilot requirement.
    const tenants: Array<{ organization_id: string; role_arn: string; kms_key_arn: string; prefix: string }> = [];
    for (const [i, tenant] of tenantIds.entries()) {
      const prefix = `o/${tenant}/*`;
      const tenantRole = new iam.Role(this, `TenantAccess${i}`, { assumedBy: new iam.ArnPrincipal(taskRole.roleArn), maxSessionDuration: Duration.hours(1) });
      taskRole.addToPolicy(new iam.PolicyStatement({ actions: ['sts:AssumeRole'], resources: [tenantRole.roleArn] }));
      tenantRole.addToPolicy(new iam.PolicyStatement({ actions: ['s3:GetObject', 's3:GetObjectVersion', 's3:PutObject'], resources: [bucket.arnForObjects(prefix)] }));
      tenantRole.addToPolicy(new iam.PolicyStatement({ actions: ['s3:ListBucket'], resources: [bucket.bucketArn], conditions: { StringLike: { 's3:prefix': [`o/${tenant}`, `o/${tenant}/*`] } } }));
      keys[i].grantEncryptDecrypt(tenantRole);
      bucket.addToResourcePolicy(new iam.PolicyStatement({ effect: iam.Effect.DENY, principals: [new iam.AnyPrincipal()], actions: ['s3:PutObject'], resources: [bucket.arnForObjects(prefix)], conditions: { StringNotEquals: { 's3:x-amz-server-side-encryption-aws-kms-key-id': keys[i].keyArn } } }));
      bucket.addToResourcePolicy(new iam.PolicyStatement({ effect: iam.Effect.DENY, principals: [new iam.AnyPrincipal()], actions: ['s3:PutObject'], resources: [bucket.arnForObjects(prefix)], conditions: { StringNotEquals: { 's3:x-amz-server-side-encryption': 'aws:kms' } } }));
      tenants.push({ organization_id: tenant, role_arn: tenantRole.roleArn, kms_key_arn: keys[i].keyArn, prefix: `o/${tenant}/` });
    }
    const cluster = new ecs.Cluster(this, 'Cluster', { vpc });
    const image = new CfnParameter(this, 'ImageDigest', { type: 'String', allowedPattern: IMAGE_DIGEST_PATTERN, description: 'Reviewed ECR image digest, not a mutable tag' });
    const imageArchitecture = new CfnParameter(this, 'ImageArchitecture', {
      type: 'String', allowedValues: ['ARM64', 'X86_64'],
      description: 'Required architecture matching the supplied immutable image; ARM64 local and X86_64 CI images are distinct artifacts.',
    });
    const runtimePlatform = { cpuArchitecture: ecs.CpuArchitecture.of(imageArchitecture.valueAsString), operatingSystemFamily: ecs.OperatingSystemFamily.LINUX };
    // APP-216 part 2: the service task's size (and its rollback revision's, which must
    // match) as parameters defaulting to today's 2 vCPU / 8 GiB, admitted only as a
    // Fargate-valid pair at or above the parser bound (task-size.ts).
    const taskSize = taskSizeParameters(this);
    const serviceSize = { cpu: Token.asNumber(taskSize.cpu), memoryLimitMiB: Token.asNumber(taskSize.memoryMiB) };
    const repositoryOf = (digest: string) => {
      const imageUri = Fn.select(0, Fn.split('@sha256:', digest));
      const imageDomain = Fn.select(0, Fn.split('/', imageUri));
      return this.formatArn({ service: 'ecr', region: Fn.select(3, Fn.split('.', imageDomain)), account: Fn.select(0, Fn.split('.', imageDomain)), resource: 'repository', resourceName: Fn.select(1, Fn.split('.amazonaws.com/', imageUri)) });
    };
    const repositoryArn = repositoryOf(image.valueAsString);
    const makeExecutionRole = (name: string, repository = repositoryArn) => {
      const role = new iam.Role(this, name, { assumedBy: new iam.ServicePrincipal('ecs-tasks.amazonaws.com') });
      role.addToPolicy(new iam.PolicyStatement({ actions: ['ecr:GetAuthorizationToken'], resources: ['*'] }));
      role.addToPolicy(new iam.PolicyStatement({ actions: ['ecr:BatchCheckLayerAvailability', 'ecr:GetDownloadUrlForLayer', 'ecr:BatchGetImage'], resources: [repository] }));
      return role;
    };
    const executionRole = makeExecutionRole('ExecutionRole');
    // ADR-003 amendment 2026-10-30 (APP-074 review M1): the environment's provider
    // invitation capabilities, one secret holding a JSON map keyed by
    // `{organization}.{invitation}`, encrypted under its own retained KMS key. The
    // operator writes it with PutSecretValue (its own credentials; in the managed
    // operator task, OperatorRole below); ECS injects it into the service container
    // only, through the service's execution role, and runtime.py serve() writes the
    // entries as 0600 files for the service child. The initial value is the empty
    // map (not secret); CloudFormation never rewrites it while this resource's
    // properties are unchanged, so never edit them while capabilities are live.
    const capabilityKey = new kms.Key(this, 'ProviderCapabilityKey', {
      description: 'GenUI provider invitation capabilities (environment)', enableKeyRotation: true, removalPolicy: RemovalPolicy.RETAIN,
    });
    const capabilitySecret = new secretsmanager.Secret(this, 'ProviderCapabilities', {
      description: 'GenUI provider invitation capabilities: written by the operator, injected into the service task only (ADR-003 amendment 2026-10-30)',
      encryptionKey: capabilityKey, secretStringValue: SecretValue.unsafePlainText('{}'), removalPolicy: RemovalPolicy.RETAIN,
    });
    // APP-078 B1: the hosted sign-in configuration. One secret per environment
    // holding the auth configuration (auth origin, token issuer and audience, each
    // organization's fAuth tenant slug and public client id) and the closed identity
    // registry (`ten_` tenant -> organization bindings): nothing secret beyond what
    // ADR-006 allows in a client configuration, but private routing all the same.
    // The operator composes it locally (infra/scripts/window_requests.py
    // auth-configuration) and writes it with PutSecretValue; ECS injects it into the
    // service container only; runtime.py serve() validates it whole and writes the
    // two 0600 files for the service child. The initial `{}` means not configured
    // (deny-all sign-in, as before); a new value reaches the service at its next
    // task start. CloudFormation never rewrites it while this resource's
    // properties are unchanged, so never edit them while the beta is live.
    const authConfigurationKey = new kms.Key(this, 'AuthConfigurationKey', {
      description: 'GenUI hosted sign-in configuration (environment)', enableKeyRotation: true, removalPolicy: RemovalPolicy.RETAIN,
    });
    const authConfiguration = new secretsmanager.Secret(this, 'AuthConfiguration', {
      description: 'GenUI hosted sign-in configuration and identity registry: written by the operator, injected into the service task only (APP-078 B1)',
      encryptionKey: authConfigurationKey, secretStringValue: SecretValue.unsafePlainText('{}'), removalPolicy: RemovalPolicy.RETAIN,
    });
    // APP-093 (ADR-011 §4): the composer's model key. The operator writes it with
    // PutSecretValue (the value piped from its private file, never argv or a log);
    // ECS injects it into the service container only, under COMPOSER_KEY_ENV; the
    // service reads that variable alone and treats the initial `{}` as no key. Its
    // own retained KMS key, like the two secrets above; a new value reaches the
    // service at its next task start (force a new deployment after a write).
    const composerModelKey = new kms.Key(this, 'ComposerModelKey', {
      description: 'GenUI composer model key (environment)', enableKeyRotation: true, removalPolicy: RemovalPolicy.RETAIN,
    });
    const composerModel = new secretsmanager.Secret(this, 'ComposerModel', {
      description: 'GenUI composer model key: written by the operator, injected into the service task only (APP-093, ADR-011)',
      encryptionKey: composerModelKey, secretStringValue: SecretValue.unsafePlainText('{}'), removalPolicy: RemovalPolicy.RETAIN,
    });
    // APP-100 (ADR-011 pitch): the Slack app's bot token and signing secret, written
    // by Victor (PutSecretValue from a pipe, never argv); ECS injects the two JSON keys
    // into the service container only, as SLACK_BOT_TOKEN_ENV and SLACK_SIGNING_SECRET_ENV.
    // Its own retained KMS key, like the composer key; a new value reaches the service
    // at its next task start (force a new deployment after a write).
    const slackAppKey = new kms.Key(this, 'SlackAppKey', {
      description: 'GenUI Slack app credentials (environment)', enableKeyRotation: true, removalPolicy: RemovalPolicy.RETAIN,
    });
    const slackApp = new secretsmanager.Secret(this, 'SlackApp', {
      description: 'GenUI Slack app bot token and signing secret: written by the operator, injected into the service task only (APP-100, ADR-011)',
      encryptionKey: slackAppKey, secretStringValue: SecretValue.unsafePlainText(SLACK_APP_PLACEHOLDER), removalPolicy: RemovalPolicy.RETAIN,
    });
    const task = new ecs.FargateTaskDefinition(this, 'Task', { ...serviceSize, taskRole, executionRole, runtimePlatform });
    task.addVolume({ name: 'runtime-config' });
    const log = new logs.LogGroup(this, 'Logs', { retention: logs.RetentionDays.ONE_MONTH, removalPolicy: RemovalPolicy.RETAIN });
    const runtimeEnvironment = {
      GENUI_DATABASE_HOST: database.instanceEndpoint.hostname, GENUI_DATABASE_PORT: '5432', GENUI_DATABASE_NAME: 'genui',
      GENUI_EVIDENCE_BUCKET: bucket.bucketName, GENUI_DATABASE_ROLES_JSON: this.toJsonString(databaseRoles), GENUI_TENANTS_JSON: this.toJsonString(tenants),
      GENUI_RUNTIME_CONFIG_FILE: '/run/genui/credentials.json', GENUI_RDS_CA_FILE: '/etc/ssl/certs/rds-global-bundle.pem',
      FORMA_BIND_ADDRESS: '0.0.0.0', FORMA_PORT: '3000', AWS_REGION: this.region, PYTHONDONTWRITEBYTECODE: '1',
      // ADR-007 D7.14 (APP-074): only the ALB's subnets are trusted proxies, so the
      // rightmost X-Forwarded-For hop is believed from them alone.
      GENUI_TRUSTED_PROXY_CIDRS: vpc.publicSubnets.map(subnet => subnet.ipv4CidrBlock).join(','),
      // ADR-011 pitch (APP-095, APP-096): the canvas island subscribes to the
      // organization's live stream at this same-origin route (main.rs accepts
      // only a `/v1/` path). Live updates are on in every deployment.
      [CANVAS_EVENTS_URL_ENV]: CANVAS_EVENTS_URL,
      [DEMO_ORGANIZATIONS_ENV]: cleanTrial ? '' : DEMO_ORGANIZATION_ID,
      [DEMO_MODE_ENV]: cleanTrial ? '0' : '1',
      ...displayNamesEnvironment(this.node.tryGetContext(DISPLAY_NAMES_CONTEXT)),
      ...signinAliasesEnvironment(this.node.tryGetContext(SIGNIN_ALIASES_CONTEXT)),
    };
    const container = task.addContainer('workspace', {
      image: ecs.ContainerImage.fromRegistry(image.valueAsString), readonlyRootFilesystem: true,
      user: '65532:65532',
      logging: ecs.LogDrivers.awsLogs({ streamPrefix: 'genui', logGroup: log }),
      environment: runtimeEnvironment,
      // The whole map and the whole configuration, resolved by ECS at task start: a
      // new or removed capability, or a new configuration, reaches the service at its
      // next task start (APP-076's runbook; force a new deployment after a write).
      secrets: {
        [CAPABILITY_SECRET_ENV]: ecs.Secret.fromSecretsManager(capabilitySecret),
        [AUTH_CONFIGURATION_ENV]: ecs.Secret.fromSecretsManager(authConfiguration),
        [COMPOSER_KEY_ENV]: ecs.Secret.fromSecretsManager(composerModel),
        [SLACK_BOT_TOKEN_ENV]: ecs.Secret.fromSecretsManager(slackApp, 'bot_token'),
        [SLACK_SIGNING_SECRET_ENV]: ecs.Secret.fromSecretsManager(slackApp, 'signing_secret'),
      },
      healthCheck: { command: ['CMD', 'python3', '-c', "import urllib.request; urllib.request.urlopen('http://127.0.0.1:3000/health/live', timeout=2).read()"], interval: Duration.seconds(30), timeout: Duration.seconds(5), retries: 3, startPeriod: Duration.seconds(60) },
    });
    container.addMountPoints({ sourceVolume: 'runtime-config', containerPath: '/run/genui', readOnly: false });
    container.addPortMappings({ containerPort: 3000 });
    // APP-076 item 8 / gap G11: the deny-all rollback revision. The same image digest,
    // roles, environment, volume, port and health check as the service's task
    // definition, with no secret injected: runtime.py serve() then starts the child
    // with the private empty identity registry, no provider routing and no
    // invitation capability, so every sign-in fails neutrally, no code obtains a
    // handoff and every protected route answers the uniform 404 (no dispatch, no
    // admission) while the schema stays migrated. `aws ecs update-service
    // --task-definition <RollbackTaskDefinition>` is the rollback; the candidate
    // revision is the restore (APP-076 runbook §8). It is never the service's
    // configured task definition, so a stack update never deploys it by itself.
    const rollback = new ecs.FargateTaskDefinition(this, 'RollbackTask', { ...serviceSize, taskRole, executionRole, runtimePlatform });
    rollback.addVolume({ name: 'runtime-config' });
    const rollbackContainer = rollback.addContainer('workspace', {
      image: ecs.ContainerImage.fromRegistry(image.valueAsString), readonlyRootFilesystem: true,
      user: '65532:65532',
      logging: ecs.LogDrivers.awsLogs({ streamPrefix: 'genui-rollback', logGroup: log }),
      environment: runtimeEnvironment,
      healthCheck: { command: ['CMD', 'python3', '-c', "import urllib.request; urllib.request.urlopen('http://127.0.0.1:3000/health/live', timeout=2).read()"], interval: Duration.seconds(30), timeout: Duration.seconds(5), retries: 3, startPeriod: Duration.seconds(60) },
    });
    rollbackContainer.addMountPoints({ sourceVolume: 'runtime-config', containerPath: '/run/genui', readOnly: false });
    rollbackContainer.addPortMappings({ containerPort: 3000 });
    acknowledgeRuledTaskSize(task, rollback);

    const albSecurity = new ec2.SecurityGroup(this, 'AlbSecurity', { vpc, allowAllOutbound: false });
    albSecurity.addIngressRule(ec2.Peer.ipv4(Fn.conditionIf(publicIngress.logicalId, '0.0.0.0/0', operatorCidr.valueAsString).toString()), ec2.Port.tcp(443), 'Public beta HTTPS or the temporary operator-only trial');
    albSecurity.addEgressRule(taskSecurity, ec2.Port.tcp(3000), 'Application and readiness probes');
    taskSecurity.addIngressRule(albSecurity, ec2.Port.tcp(3000), 'Only the ALB reaches the application');
    // ADR-011 pitch (APP-093 debt 4, APP-096): `POST /v1/compose` waits on the
    // model for up to 120 s (composer/routes.rs COMPOSE_DEADLINE) and the event
    // stream (`GET /v1/events`) idles between 15 s heartbeats, so the ALB's idle
    // timeout must outlast the composer route; 130 s leaves 10 s for the answer.
    const alb = new elbv2.ApplicationLoadBalancer(this, 'LoadBalancer', { vpc, internetFacing: true, vpcSubnets: { subnetType: ec2.SubnetType.PUBLIC }, securityGroup: albSecurity, dropInvalidHeaderFields: true, idleTimeout: Duration.seconds(ALB_IDLE_TIMEOUT_SECONDS) });
    // APP-074 review m3: app/src/http/proxy.rs believes only the rightmost hop of the
    // last X-Forwarded-For line from these subnets, which holds only while the ALB
    // appends the client address (never `preserve`) without a client port.
    alb.setAttribute('routing.http.xff_header_processing.mode', 'append');
    alb.setAttribute('routing.http.xff_client_port.enabled', 'false');
    const service = new ecs.FargateService(this, 'Service', {
      cluster, taskDefinition: task, desiredCount: desiredCount.valueAsNumber,
      platformVersion: ecs.FargatePlatformVersion.VERSION1_4,
      assignPublicIp: true, vpcSubnets: { subnetType: ec2.SubnetType.PUBLIC }, securityGroups: [taskSecurity],
      enableExecuteCommand: false, circuitBreaker: { rollback: true }, healthCheckGracePeriod: Duration.seconds(90),
      // ADR-007 D7.18: stop-then-start, so exactly one task runs at any moment
      // (D7.5's in-process limits and D7.11's process-memory key stay defined);
      // a deployment or rollback is a brief outage that signs members out.
      minHealthyPercent: 0, maxHealthyPercent: 100,
    });
    // ECS enables Availability Zone rebalancing by default and refuses it with
    // maximumPercent <= 100 (APP-078 window 2026-10-30, change set rolled back).
    // One task, stop-then-start: there is nothing to rebalance.
    (service.node.defaultChild as ecs.CfnService).addPropertyOverride('AvailabilityZoneRebalancing', 'DISABLED');
    const certificate = acm.Certificate.fromCertificateArn(this, 'Certificate', certificateArn.valueAsString);
    const listener = alb.addListener('Https', { port: 443, protocol: elbv2.ApplicationProtocol.HTTPS, certificates: [certificate], sslPolicy: elbv2.SslPolicy.RECOMMENDED_TLS, open: false });
    listener.addTargets('Application', { port: 3000, protocol: elbv2.ApplicationProtocol.HTTP, targets: [service], healthCheck: { path: '/health/ready', healthyHttpCodes: '200', interval: Duration.seconds(30), timeout: Duration.seconds(5), healthyThresholdCount: 2, unhealthyThresholdCount: 3 }, deregistrationDelay: Duration.seconds(30) });

    // One-time safety only: this stops service compute, not the retained billable
    // database, ALB, storage or keys. There is no automatic resume or destroy.
    const expiryGroup = new scheduler.CfnScheduleGroup(this, 'ExpiryScheduleGroup');
    const expiryRole = new iam.Role(this, 'ExpiryRole', {
      assumedBy: new iam.ServicePrincipal('scheduler.amazonaws.com', { conditions: {
        StringEquals: { 'aws:SourceAccount': this.account },
        ArnEquals: { 'aws:SourceArn': expiryGroup.attrArn },
      } }),
    });
    expiryRole.addToPolicy(new iam.PolicyStatement({ actions: ['ecs:UpdateService'], resources: [service.serviceArn], conditions: { ArnEquals: { 'ecs:cluster': cluster.clusterArn } } }));
    const expiry = new scheduler.CfnSchedule(this, 'DeploymentExpiry', {
      groupName: expiryGroup.ref, state: 'ENABLED',
      scheduleExpression: Fn.join('', ['at(', Fn.select(0, Fn.split('Z', expiresAt.valueAsString)), ')']), scheduleExpressionTimezone: 'UTC',
      flexibleTimeWindow: { mode: 'OFF' },
      target: {
        arn: Fn.join('', ['arn:', this.partition, ':scheduler:::aws-sdk:ecs:updateService']),
        roleArn: expiryRole.roleArn,
        input: this.toJsonString({ Cluster: cluster.clusterArn, Service: service.serviceArn, DesiredCount: 0 }),
        retryPolicy: { maximumEventAgeInSeconds: 900, maximumRetryAttempts: 3 },
      },
    });

    const migrationRole = new iam.Role(this, 'MigrationRole', { assumedBy: new iam.ServicePrincipal('ecs-tasks.amazonaws.com') });
    const migrationExecutionRole = makeExecutionRole('MigrationExecutionRole');
    const migration = new ecs.FargateTaskDefinition(this, 'MigrationTask', { cpu: 2048, memoryLimitMiB: 8192, taskRole: migrationRole, executionRole: migrationExecutionRole, runtimePlatform });
    migration.addContainer('migration', {
      image: ecs.ContainerImage.fromRegistry(image.valueAsString), readonlyRootFilesystem: true, user: '65532:65532',
      entryPoint: ['python3', '/app/runtime.py'], command: ['migrate'],
      logging: ecs.LogDrivers.awsLogs({ streamPrefix: 'genui-migration', logGroup: log }),
      environment: { PGHOST: database.instanceEndpoint.hostname, PGPORT: '5432', PGDATABASE: 'genui', PGUSER: 'genui_migration', PGSSLROOTCERT: '/etc/ssl/certs/rds-global-bundle.pem', PGSSLMODE: 'verify-full', PYTHONDONTWRITEBYTECODE: '1' },
      secrets: { PGPASSWORD: ecs.Secret.fromSecretsManager(database.secret!, 'password') },
    });
    // APP-075: optional standalone qualification task. Count zero: no service,
    // schedule or target references it; an operator runs it once per reviewed
    // window with the arming value and run manifest as environment overrides.
    // It uses the runtime task role (the four DB identities and two tenant
    // roles only), never the migration secret, and has no port or listener.
    const qualificationImage = new CfnParameter(this, 'QualificationImageDigest', {
      type: 'String', default: '', allowedPattern: QUALIFICATION_IMAGE_PATTERN,
      description: 'Optional reviewed ECR digest of the separate APP-075 qualification image (never the service image). Empty creates no qualification task definition or execution role.',
    });
    const qualificationTaskEnabled = new CfnCondition(this, 'QualificationTaskEnabled', {
      expression: Fn.conditionNot(Fn.conditionEquals(qualificationImage.valueAsString, '')),
    });
    const qualificationExecutionRole = makeExecutionRole('QualificationExecutionRole', repositoryOf(qualificationImage.valueAsString));
    const qualification = new ecs.FargateTaskDefinition(this, 'QualificationTask', { cpu: 1024, memoryLimitMiB: 2048, taskRole, executionRole: qualificationExecutionRole, runtimePlatform });
    qualification.addVolume({ name: 'qualification-run' });
    const qualificationContainer = qualification.addContainer('qualification', {
      image: ecs.ContainerImage.fromRegistry(qualificationImage.valueAsString), readonlyRootFilesystem: true, user: '65532:65532',
      entryPoint: ['python3', '/app/qualification_supervisor.py'], command: ['run'],
      logging: ecs.LogDrivers.awsLogs({ streamPrefix: 'genui-qualification', logGroup: log }),
      environment: {
        GENUI_DATABASE_HOST: database.instanceEndpoint.hostname, GENUI_DATABASE_PORT: '5432', GENUI_DATABASE_NAME: 'genui',
        GENUI_EVIDENCE_BUCKET: bucket.bucketName, GENUI_DATABASE_ROLES_JSON: this.toJsonString(databaseRoles), GENUI_TENANTS_JSON: this.toJsonString(tenants),
        AWS_REGION: this.region, PYTHONDONTWRITEBYTECODE: '1',
      },
    });
    qualificationContainer.addMountPoints({ sourceVolume: 'qualification-run', containerPath: '/run/genui', readOnly: false });
    for (const construct of [qualification.node.defaultChild, qualificationExecutionRole.node.defaultChild, qualificationExecutionRole.node.tryFindChild('DefaultPolicy')?.node.defaultChild]) {
      if (construct) (construct as iam.CfnRole).cfnOptions.condition = qualificationTaskEnabled;
    }
    new CfnOutput(this, 'QualificationTaskDefinition', { value: qualification.taskDefinitionArn, condition: qualificationTaskEnabled });
    // APP-077: optional standalone operator task (ADR-007 D7.19). Count zero: no
    // service, schedule or target references it; an operator runs one documented
    // command override (app/operator/overrides.json) at a time. It uses the
    // migration execution role, which injects the existing secret as PGPASSWORD,
    // and its own task role, which holds no sts:AssumeRole (no application
    // database or tenant role) and reaches only the ADR-009 B1 source objects
    // o/<tenant>/s/* under each tenant's key, for upload-sources.
    const operatorImage = new CfnParameter(this, 'OperatorImageDigest', {
      type: 'String', default: '', allowedPattern: OPERATOR_IMAGE_PATTERN,
      description: 'Optional reviewed ECR digest of the separate APP-077 operator image (never the service image). Empty creates no operator task definition, task role or image pull grant.',
    });
    const operatorTaskEnabled = new CfnCondition(this, 'OperatorTaskEnabled', {
      expression: Fn.conditionNot(Fn.conditionEquals(operatorImage.valueAsString, '')),
    });
    const operatorImagePull = new iam.CfnPolicy(this, 'OperatorImagePull', {
      policyName: 'genui-operator-image-pull', roles: [migrationExecutionRole.roleName],
      policyDocument: { Version: '2012-10-17', Statement: [{ Effect: 'Allow', Action: ['ecr:BatchCheckLayerAvailability', 'ecr:GetDownloadUrlForLayer', 'ecr:BatchGetImage'], Resource: repositoryOf(operatorImage.valueAsString) }] },
    });
    operatorImagePull.cfnOptions.condition = operatorTaskEnabled;
    const operatorRole = new iam.Role(this, 'OperatorRole', { assumedBy: new iam.ServicePrincipal('ecs-tasks.amazonaws.com') });
    const operatorTenants: Array<{ organization_id: string; kms_key_arn: string; prefix: string }> = [];
    for (const [i, tenant] of tenantIds.entries()) {
      // PutObject only as a conditional create (If-None-Match: *); an existing
      // object is read back by a checksum-mode HeadObject (s3:GetObject), which
      // for an SSE-KMS object needs kms:Decrypt. No ListBucket, no delete. Both
      // KMS actions work only through S3 in this region and only for this
      // tenant's B1 source objects: bucket keys are off, so S3's encryption
      // context is the object ARN (APP-077 review M1, m3).
      const sourceObjects = bucket.arnForObjects(`o/${tenant}/s/*`);
      operatorRole.addToPolicy(new iam.PolicyStatement({ actions: ['s3:GetObject'], resources: [sourceObjects] }));
      operatorRole.addToPolicy(new iam.PolicyStatement({ actions: ['s3:PutObject'], resources: [sourceObjects], conditions: { StringEquals: { 's3:if-none-match': '*' } } }));
      operatorRole.addToPolicy(new iam.PolicyStatement({
        actions: ['kms:GenerateDataKey', 'kms:Decrypt'], resources: [keys[i].keyArn],
        conditions: { StringEquals: { 'kms:ViaService': `s3.${this.region}.amazonaws.com` }, StringLike: { 'kms:EncryptionContext:aws:s3:arn': sourceObjects } },
      }));
      operatorTenants.push({ organization_id: tenant, kms_key_arn: keys[i].keyArn, prefix: `o/${tenant}/` });
    }
    // ADR-003 amendment 2026-10-30: the managed operator's `revoke` removes a code's
    // capability from the secret (read, then PutSecretValue of the whole map). Only
    // these two actions on this one secret, and its key only through Secrets Manager.
    // APP-078 B1: the same two actions on the auth configuration secret, so the
    // operator channel can read and rewrite it; the operator's own credentials do
    // the window's PutSecretValue from the composed private file. APP-113: no operator
    // command reads or writes the composer model key or the Slack app secret (Victor
    // writes both with his own credentials), so the operator task holds neither.
    operatorRole.addToPolicy(new iam.PolicyStatement({ actions: ['secretsmanager:GetSecretValue', 'secretsmanager:PutSecretValue'], resources: [capabilitySecret.secretArn, authConfiguration.secretArn] }));
    operatorRole.addToPolicy(new iam.PolicyStatement({
      actions: ['kms:Decrypt', 'kms:GenerateDataKey'], resources: [capabilityKey.keyArn, authConfigurationKey.keyArn],
      conditions: { StringEquals: { 'kms:ViaService': `secretsmanager.${this.region}.amazonaws.com` } },
    }));
    // ADR-003 amendment 2026-10-30 (managed invitations, revised after FormaStack's
    // answers): FormaStack's existing management secret, attached by ARN for the window
    // and the trial (approval A12) and cleared by a stack update afterwards. No copy:
    // the stack creates no management secret or key. Empty means not attached: no
    // injection, no grant. Both parameters or neither (the rule below). The secret
    // uses the AWS-managed `aws/secretsmanager` key (FormaStack, 2026-10-30), so the
    // execution role needs no kms:Decrypt statement; preflight --activate refuses an
    // attached secret under a customer key, which would need a key-policy grant first.
    const managementSecretArn = new CfnParameter(this, 'ProviderManagementSecretArn', {
      type: 'String', default: '', allowedPattern: PROVIDER_MANAGEMENT_SECRET_ARN_PATTERN,
      constraintDescription: 'Empty, or one complete Secrets Manager secret ARN including its six-character suffix.',
      description: 'Optional: FormaStack\'s tenant-scoped fAuth management secret (JSON tenant_id, management_key), attached to the managed operator task only (ADR-003 amendment 2026-10-30, approval A12). Empty attaches nothing. Clear it after the trial.',
    });
    // An identifier, not a value: NoEcho would hide it from describe-stacks, which preflight compares with the reservation.
    Validations.of(this).acknowledge({ id: 'CloudFormation-Validate::W2509', reason: 'The parameter is a secret ARN (an identifier), never a secret value; preflight compares it in describe-stacks.' });
    const managementUrl = new CfnParameter(this, 'ProviderManagementUrl', {
      type: 'String', default: '', allowedPattern: PROVIDER_MANAGEMENT_URL_PATTERN,
      constraintDescription: 'Empty, or an https origin with no path.',
      description: 'Optional: the fAuth management origin for the attached secret (non-secret). Set exactly when ProviderManagementSecretArn is set.',
    });
    const managementAttached = new CfnCondition(this, 'ProviderManagementAttached', {
      expression: Fn.conditionNot(Fn.conditionEquals(managementSecretArn.valueAsString, '')),
    });
    if (cleanTrial) {
      const trialOrganization = new CfnParameter(this, 'CleanTrialOrganizationId', { type: 'String',
        allowedValues: [cleanTrial.organization_id], description: 'Fresh trial organization pinned by the reviewed identifiers and budget reservation.' });
      new CfnRule(this, 'CleanTrialBrokerInputs', { assertions: [{
        assert: Fn.conditionAnd(Fn.conditionNot(Fn.conditionEquals(managementSecretArn.valueAsString, '')),
          Fn.conditionNot(Fn.conditionEquals(operatorImage.valueAsString, ''))),
        assertDescription: 'A clean trial requires its provider management binding and the reviewed operator image for isolated signup.',
      }] });
      const broker = new SharedBroker(this, 'SharedBroker', { vpc, cluster, listener, albSecurity, log, runtimePlatform,
        operatorImage: operatorImage.valueAsString, repositoryArn: repositoryOf(operatorImage.valueAsString),
        managementSecretArn: managementSecretArn.valueAsString, managementUrl: managementUrl.valueAsString,
        expiry: Fn.join('', ['at(', Fn.select(0, Fn.split('Z', expiresAt.valueAsString)), ')']), expiryGroup });
      container.addSecret(SHARED_BROKER_JSON_ENV, ecs.Secret.fromSecretsManager(broker.clientConfiguration));
      new CfnOutput(this, 'CleanTrialOrganization', { value: cleanTrial.organization_id });
      new CfnOutput(this, 'CleanTrialProviderTenant', { value: cleanTrial.provider_tenant_id });
      new CfnOutput(this, 'CleanTrialProviderSlug', { value: cleanTrial.tenant_slug });
      void trialOrganization;
    }
    new CfnRule(this, 'ProviderManagementComplete', {
      assertions: [{
        assert: Fn.conditionOr(
          Fn.conditionAnd(Fn.conditionEquals(managementSecretArn.valueAsString, ''), Fn.conditionEquals(managementUrl.valueAsString, '')),
          Fn.conditionAnd(Fn.conditionNot(Fn.conditionEquals(managementSecretArn.valueAsString, '')), Fn.conditionNot(Fn.conditionEquals(managementUrl.valueAsString, '')))),
        assertDescription: 'ProviderManagementSecretArn and ProviderManagementUrl are set together or left empty together.',
      }],
    });
    // The operator host writes the invitation input before an issue task and empties it
    // after (APP-078 runbook 15.3), under its own retained rotating key, initial `{}`
    // (nothing to issue), injected whole into the operator container only, through the
    // operator task's execution role. No task role reads it; the service task never
    // names it. CloudFormation never rewrites it while these properties are unchanged.
    const invitationInputKey = new kms.Key(this, 'OperatorInvitationInputKey', {
      description: 'GenUI operator invitation input for the managed operator task (environment)', enableKeyRotation: true, removalPolicy: RemovalPolicy.RETAIN,
    });
    const invitationInput = new secretsmanager.Secret(this, 'OperatorInvitationInput', {
      description: 'GenUI operator invitation input (invitee addresses bound to minted code digests): written by the operator host immediately before an issue task and emptied right after, injected into the managed operator task only (ADR-003 amendment 2026-10-30, managed invitations)',
      encryptionKey: invitationInputKey, secretStringValue: SecretValue.unsafePlainText('{}'), removalPolicy: RemovalPolicy.RETAIN,
    });
    const operatorTask = new ecs.FargateTaskDefinition(this, 'OperatorTask', { cpu: 1024, memoryLimitMiB: 2048, taskRole: operatorRole, executionRole: migrationExecutionRole, runtimePlatform });
    operatorTask.addVolume({ name: 'operator-scratch' });
    const operatorContainer = operatorTask.addContainer('operator', {
      image: ecs.ContainerImage.fromRegistry(operatorImage.valueAsString), readonlyRootFilesystem: true, user: '65532:65532',
      entryPoint: ['python3', '-I', '-u', '/operator/app/operator/operator.py'], command: ['verify-catalog'],
      logging: ecs.LogDrivers.awsLogs({ streamPrefix: 'genui-operator', logGroup: log }),
      environment: {
        PGHOST: database.instanceEndpoint.hostname, PGPORT: '5432', PGDATABASE: 'genui', PGUSER: 'genui_migration', PGSSLROOTCERT: '/etc/ssl/certs/rds-global-bundle.pem', PGSSLMODE: 'verify-full',
        GENUI_EVIDENCE_BUCKET: bucket.bucketName, GENUI_OPERATOR_TENANTS_JSON: this.toJsonString(operatorTenants), AWS_REGION: this.region,
        [CAPABILITY_SECRET_ID_ENV]: capabilitySecret.secretArn,
        // B1 review m5: `bind-provider-tenant --from-auth-configuration` reads the routing secret the
        // operator role already holds, so no `ten_` id or issuer travels in an override (an identifier).
        [AUTH_CONFIGURATION_SECRET_ID_ENV]: authConfiguration.secretArn,
      },
      secrets: {
        PGPASSWORD: ecs.Secret.fromSecretsManager(database.secret!, 'password'),
        [INVITATION_INPUT_ENV]: ecs.Secret.fromSecretsManager(invitationInput),
      },
    });
    operatorContainer.addMountPoints({ sourceVolume: 'operator-scratch', containerPath: '/run/operator', readOnly: false });
    // The attached management secret: two JSON-key injections and the URL, appended to the
    // operator container's lists only when attached (AWS::NoValue removes each entry
    // otherwise), so an empty parameter leaves the task definition exactly as before.
    const attachedOnly = (entry: object) => Fn.conditionIf(managementAttached.logicalId, entry, Aws.NO_VALUE);
    const operatorDefinition = operatorTask.node.defaultChild as ecs.CfnTaskDefinition;
    const operatorEnvironmentCount = 11, operatorSecretCount = 2;  // asserted against the rendered lists in security.test.ts
    operatorDefinition.addPropertyOverride(`ContainerDefinitions.0.Environment.${operatorEnvironmentCount}`,
      attachedOnly({ Name: PROVIDER_MANAGEMENT_URL_ENV, Value: managementUrl.valueAsString }));
    operatorDefinition.addPropertyOverride(`ContainerDefinitions.0.Secrets.${operatorSecretCount}`,
      attachedOnly({ Name: PROVIDER_MANAGEMENT_KEY_ENV, ValueFrom: Fn.join('', [managementSecretArn.valueAsString, ':management_key::']) }));
    operatorDefinition.addPropertyOverride(`ContainerDefinitions.0.Secrets.${operatorSecretCount + 1}`,
      attachedOnly({ Name: PROVIDER_MANAGEMENT_TENANT_ENV, ValueFrom: Fn.join('', [managementSecretArn.valueAsString, ':tenant_id::']) }));
    // The operator task's execution role (the migration execution role, whose task
    // definition never names the secret) resolves exactly that one ARN, only when the
    // operator task exists and the secret is attached. No other role, no KMS statement.
    const operatorManagementRead = new iam.CfnPolicy(this, 'OperatorProviderManagementRead', {
      policyName: 'genui-operator-provider-management-read', roles: [migrationExecutionRole.roleName],
      policyDocument: { Version: '2012-10-17', Statement: [{ Effect: 'Allow', Action: 'secretsmanager:GetSecretValue', Resource: managementSecretArn.valueAsString }] },
    });
    operatorManagementRead.cfnOptions.condition = new CfnCondition(this, 'OperatorProviderManagementEnabled', {
      expression: Fn.conditionAnd(operatorTaskEnabled, managementAttached),
    });
    for (const construct of [operatorTask.node.defaultChild, operatorRole.node.defaultChild, operatorRole.node.tryFindChild('DefaultPolicy')?.node.defaultChild]) {
      if (construct) (construct as iam.CfnRole).cfnOptions.condition = operatorTaskEnabled;
    }
    new CfnOutput(this, 'OperatorTaskDefinition', { value: operatorTask.taskDefinitionArn, condition: operatorTaskEnabled });
    new CfnOutput(this, 'OperatorTaskRoleArn', { value: operatorRole.roleArn, condition: operatorTaskEnabled });
    // The operator's GENUI_PROVIDER_CAPABILITY_SECRET_ID (an identifier, not a value).
    new CfnOutput(this, 'ProviderCapabilitySecretArn', { value: capabilitySecret.secretArn });
    // The secret the window's PutSecretValue targets (an identifier, not a value).
    new CfnOutput(this, 'AuthConfigurationSecretArn', { value: authConfiguration.secretArn });
    // APP-093: the secret the operator's PutSecretValue of the composer model key targets (an identifier, not a value).
    new CfnOutput(this, 'ComposerModelSecretArn', { value: composerModel.secretArn });
    new CfnOutput(this, 'SlackAppSecretArn', { value: slackApp.secretArn });
    // The operator host's invitation-input target (an identifier, not a value; APP-078 runbook 15.3).
    new CfnOutput(this, 'OperatorInvitationInputSecretArn', { value: invitationInput.secretArn });
    // APP-076 G11: the deny-all rollback revision on the same image (`PREVIOUS_TD`).
    new CfnOutput(this, 'RollbackTaskDefinition', { value: rollback.taskDefinitionArn });
    new CfnOutput(this, 'DatabaseEndpoint', { value: database.instanceEndpoint.hostname });
    new CfnOutput(this, 'EvidenceBucket', { value: bucket.bucketName });
    new CfnOutput(this, 'ClusterName', { value: cluster.clusterName });
    new CfnOutput(this, 'TaskDefinition', { value: task.taskDefinitionArn });
    new CfnOutput(this, 'TaskSecurityGroup', { value: taskSecurity.securityGroupId });
    new CfnOutput(this, 'ServiceName', { value: service.serviceName });
    new CfnOutput(this, 'SelectedIngressMode', { value: ingressMode.valueAsString });
    new CfnOutput(this, 'ScheduledExpiryUtc', { value: expiresAt.valueAsString });
    // Ref returns each generated Name. Avoid the observed grouped-schedule
    // GetAtt Arn lookup failure; preflight still verifies this ARN live.
    new CfnOutput(this, 'DeploymentExpiryScheduleArn', { value: Fn.join('', ['arn:', this.partition, ':scheduler:', this.region, ':', this.account, ':schedule/', expiryGroup.ref, '/', expiry.ref]) });
    new CfnOutput(this, 'DeploymentExpiryGroup', { value: expiryGroup.ref });
    new CfnOutput(this, 'DeploymentExpiryRoleArn', { value: expiryRole.roleArn });
    new CfnOutput(this, 'LoadBalancerDnsName', { value: alb.loadBalancerDnsName });
    new CfnOutput(this, 'MigrationTaskDefinition', { value: migration.taskDefinitionArn });
    new CfnOutput(this, 'MigrationTaskRoleArn', { value: migrationRole.roleArn });
    new CfnOutput(this, 'MigrationExecutionRoleArn', { value: migrationExecutionRole.roleArn });
    new CfnOutput(this, 'PublicTaskSubnets', { value: Fn.join(',', vpc.publicSubnets.map(subnet => subnet.subnetId)) });
    new CfnOutput(this, 'DatabaseRoleConfiguration', { value: this.toJsonString(databaseRoles) });
    new CfnOutput(this, 'TenantConfiguration', { value: this.toJsonString(tenants) });
  }
}
