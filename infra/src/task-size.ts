// APP-216 part 2 (POST-CLASS-FOLLOW-UPS A16): the main service task's cpu and
// memory are stack parameters, not constants chosen for one scenario (A13's
// rule). The defaults are today's deployed 2 vCPU / 8 GiB, so a stack update
// that passes neither changes nothing. The settings live in task-size.json,
// which preflight.py reads too, so the window receipt and the template agree.
//
// The bounds are derived, never typed twice:
// - memory floor = parser slots x the parser host's RSS kill line + the
//   service's own margin (APP-215: two `parser-host --job` children may each
//   reach 2.5 GiB before the supervisor kills them, about 6 GiB in all);
// - only Fargate-valid cpu/memory pairs, at or under the ceiling;
// - a template whose default falls below the floor refuses to synthesize.
import { CfnParameter, CfnRule, Fn, Validations } from 'aws-cdk-lib';
import { readFileSync } from 'node:fs';
import type { Construct } from 'constructs';

export interface TaskSizeSettings {
  default: { cpu: number; memory_mib: number };
  parser: { slots: number; rss_line_mib: number };
  service_margin_mib: number;
  ceiling: { cpu: number; memory_mib: number };
  fargate_memory_mib_by_cpu: Record<string, number[]>;
}

export const TASK_SIZE_SETTINGS: TaskSizeSettings = JSON.parse(readFileSync(new URL('./task-size.json', import.meta.url), 'utf8'));
export const TASK_CPU_PARAMETER = 'TaskCpu';
export const TASK_MEMORY_PARAMETER = 'TaskMemoryMiB';
export const TASK_SIZE_RULE = 'TaskSizeIsFargateValid';

/** The least memory the task may have: every parser slot at its RSS line plus the service. */
export function memoryFloorMiB(settings: TaskSizeSettings = TASK_SIZE_SETTINGS): number {
  return settings.parser.slots * settings.parser.rss_line_mib + settings.service_margin_mib;
}

/** Each admitted cpu value with its admitted memory values (Fargate-valid, floor to ceiling), ascending. */
export function admittedSizes(settings: TaskSizeSettings = TASK_SIZE_SETTINGS): Array<[number, number[]]> {
  const floor = memoryFloorMiB(settings);
  return Object.entries(settings.fargate_memory_mib_by_cpu)
    .map(([cpu, memories]): [number, number[]] => [Number(cpu), memories.filter(memory => memory >= floor && memory <= settings.ceiling.memory_mib)])
    .filter(([cpu, memories]) => cpu <= settings.ceiling.cpu && memories.length > 0)
    .sort(([a], [b]) => a - b);
}

export function admitted(cpu: number, memoryMiB: number, settings: TaskSizeSettings = TASK_SIZE_SETTINGS): boolean {
  return admittedSizes(settings).some(([c, memories]) => c === cpu && memories.includes(memoryMiB));
}

/**
 * The TaskCpu and TaskMemoryMiB parameters and the rule that admits only the
 * derived pairs. CloudFormation checks the allowed values and the rule before
 * it changes anything, so a refused size leaves the stack as it was.
 */
export function taskSizeParameters(scope: Construct, settings: TaskSizeSettings = TASK_SIZE_SETTINGS): { cpu: string; memoryMiB: string } {
  const floor = memoryFloorMiB(settings);
  const sizes = admittedSizes(settings);
  if (!admitted(settings.default.cpu, settings.default.memory_mib, settings)) {
    throw new Error(`The default task size ${settings.default.cpu} cpu / ${settings.default.memory_mib} MiB is not an admitted Fargate size at or above the parser floor of ${floor} MiB (APP-216)`);
  }
  const memories = [...new Set(sizes.flatMap(([, values]) => values))].sort((a, b) => a - b);
  const cpu = new CfnParameter(scope, TASK_CPU_PARAMETER, {
    type: 'String', default: String(settings.default.cpu), allowedValues: sizes.map(([value]) => String(value)),
    description: `CPU units of the service task and its deny-all rollback revision (1024 = 1 vCPU). Default ${settings.default.cpu}, today's size. Changing it is a reviewed stack update (infra/README.md, "Task size").`,
  });
  const memory = new CfnParameter(scope, TASK_MEMORY_PARAMETER, {
    type: 'String', default: String(settings.default.memory_mib), allowedValues: memories.map(String),
    constraintDescription: `At least ${floor} MiB: ${settings.parser.slots} parser slots x ${settings.parser.rss_line_mib} MiB RSS line + ${settings.service_margin_mib} MiB for the service (APP-215, APP-216).`,
    description: `Memory (MiB) of the service task and its deny-all rollback revision. Default ${settings.default.memory_mib}, today's size; never below ${floor} MiB, the parser bound. Changing it is a reviewed stack update.`,
  });
  const branches = sizes.map(([value, values]) => Fn.conditionAnd(
    Fn.conditionEquals(cpu.valueAsString, String(value)),
    Fn.conditionContains(values.map(String), memory.valueAsString),
  ));
  new CfnRule(scope, TASK_SIZE_RULE, {
    assertions: [{
      assert: branches.length === 1 ? branches[0] : Fn.conditionOr(...branches),
      assertDescription: `TaskCpu and TaskMemoryMiB must be a Fargate-valid pair with at least ${floor} MiB (the parser bound) and at most ${settings.ceiling.cpu} cpu / ${settings.ceiling.memory_mib} MiB.`,
    }],
  });
  return { cpu: cpu.valueAsString, memoryMiB: memory.valueAsString };
}

/**
 * The template validator pairs every allowed cpu with every allowed memory and
 * warns on the pairs Fargate refuses; the rule refuses those pairs before
 * CloudFormation changes anything. Acknowledged on the sized task definitions
 * alone, so a literal invalid size anywhere else still warns.
 */
export function acknowledgeRuledTaskSize(...tasks: Construct[]): void {
  for (const task of tasks) Validations.of(task).acknowledge({ id: 'CloudFormation-Validate::E3047', reason: `${TASK_SIZE_RULE} admits only Fargate-valid TaskCpu/TaskMemoryMiB pairs; the validator does not read template rules.` });
}
