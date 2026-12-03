import assert from 'node:assert/strict';
import { test } from 'node:test';
import { App, Stack } from 'aws-cdk-lib';
import { Template } from 'aws-cdk-lib/assertions';
import { readFileSync } from 'node:fs';
import { GenuiFoundation } from '../src/stack.js';
import { admitted, admittedSizes, memoryFloorMiB, TASK_CPU_PARAMETER, TASK_MEMORY_PARAMETER, TASK_SIZE_RULE, TASK_SIZE_SETTINGS, taskSizeParameters, type TaskSizeSettings } from '../src/task-size.js';

// APP-216 part 2: the main task's size as stack parameters.
const document = Template.fromStack(new GenuiFoundation(new App(), 'TaskSize')).toJSON();
const tasks = Object.entries<any>(document.Resources).filter(([, resource]) => resource.Type === 'AWS::ECS::TaskDefinition');
const repository = (path: string) => readFileSync(new URL(`../../${path}`, import.meta.url), 'utf8');
const settings = (change: (value: TaskSizeSettings) => void): TaskSizeSettings => {
  const value: TaskSizeSettings = JSON.parse(JSON.stringify(TASK_SIZE_SETTINGS));
  change(value);
  return value;
};

// CloudFormation's rule semantics for the functions the size rule uses.
function evaluate(value: any, parameters: Record<string, string>): any {
  if (Array.isArray(value)) return value.map(item => evaluate(item, parameters));
  if (value === null || typeof value !== 'object') return value;
  if (value.Ref) return parameters[value.Ref];
  if (value['Fn::Or']) return value['Fn::Or'].some((item: any) => evaluate(item, parameters));
  if (value['Fn::And']) return value['Fn::And'].every((item: any) => evaluate(item, parameters));
  if (value['Fn::Equals']) return evaluate(value['Fn::Equals'][0], parameters) === evaluate(value['Fn::Equals'][1], parameters);
  if (value['Fn::Contains']) return evaluate(value['Fn::Contains'][0], parameters).includes(evaluate(value['Fn::Contains'][1], parameters));
  throw new Error(`unexpected rule function ${JSON.stringify(value)}`);
}
const rule = document.Rules[TASK_SIZE_RULE];
const passes = (cpu: number, memory: number) => {
  const parameters = { [TASK_CPU_PARAMETER]: String(cpu), [TASK_MEMORY_PARAMETER]: String(memory) };
  const allowed = document.Parameters[TASK_CPU_PARAMETER].AllowedValues.includes(parameters.TaskCpu)
    && document.Parameters[TASK_MEMORY_PARAMETER].AllowedValues.includes(parameters.TaskMemoryMiB);
  return allowed && rule.Assertions.every((assertion: any) => evaluate(assertion.Assert, parameters) === true);
};

test('the defaults are today\'s deployed size, so a stack update that passes neither changes nothing', () => {
  assert.equal(document.Parameters.TaskCpu.Default, '2048');
  assert.equal(document.Parameters.TaskMemoryMiB.Default, '8192');
  assert.equal(document.Parameters.TaskCpu.Type, 'String');
  assert.equal(document.Parameters.TaskMemoryMiB.Type, 'String');
  // The service task and its deny-all rollback revision take the parameters; the
  // migration, qualification and operator tasks keep their fixed sizes.
  const sized = tasks.filter(([id]) => id.startsWith('Task') || id.startsWith('RollbackTask'));
  assert.equal(sized.length, 2);
  for (const [, task] of sized) {
    assert.deepEqual(task.Properties.Cpu, { Ref: 'TaskCpu' });
    assert.deepEqual(task.Properties.Memory, { Ref: 'TaskMemoryMiB' });
  }
  const fixed = Object.fromEntries(tasks.filter(([id]) => !sized.some(([s]) => s === id)).map(([id, task]) => [id.replace(/[0-9A-F]{8}$/, ''), [task.Properties.Cpu, task.Properties.Memory]]));
  assert.deepEqual(fixed, { MigrationTask: ['2048', '8192'], QualificationTask: ['1024', '2048'], OperatorTask: ['1024', '2048'] });
});

test('the memory floor is the parser bound: parser slots x RSS line + the service margin, about 6 GiB today', () => {
  assert.equal(memoryFloorMiB(), 2 * 2560 + 1024);
  assert.equal(Math.min(...document.Parameters.TaskMemoryMiB.AllowedValues.map(Number)), memoryFloorMiB());
  assert.match(document.Parameters.TaskMemoryMiB.ConstraintDescription, /At least 6144 MiB/);
});

test('the parser constants in task-size.json are the ones the service compiles (drift fails here)', () => {
  const slots = repository('app/src/boxes/inspect.rs').match(/^pub const PARSER_SLOTS: usize = (\d+);$/m);
  assert.ok(slots, 'PARSER_SLOTS not found in app/src/boxes/inspect.rs');
  assert.equal(Number(slots[1]), TASK_SIZE_SETTINGS.parser.slots);
  const rss = repository('app/src/imports/sandbox.rs').match(/^pub const SLOT_RSS_LIMIT_BYTES: u64 = (\d+) \* 1024 \* 1024;$/m);
  assert.ok(rss, 'SLOT_RSS_LIMIT_BYTES not found in app/src/imports/sandbox.rs');
  assert.equal(Number(rss[1]), TASK_SIZE_SETTINGS.parser.rss_line_mib);
});

test('only Fargate-valid pairs at or above the floor and within the ceiling pass the template', () => {
  const table = TASK_SIZE_SETTINGS.fargate_memory_mib_by_cpu;
  const memories = [...new Set(Object.values(table).flat())].sort((a, b) => a - b);
  let admittedCount = 0;
  for (const cpu of [128, ...Object.keys(table).map(Number)]) for (const memory of [3584, 4095, ...memories]) {
    const expected = (table[String(cpu)] ?? []).includes(memory) && memory >= memoryFloorMiB() && cpu <= 4096 && memory <= 16384;
    assert.equal(passes(cpu, memory), expected, `${cpu} cpu / ${memory} MiB`);
    assert.equal(admitted(cpu, memory), expected, `${cpu} cpu / ${memory} MiB`);
    if (expected) admittedCount += 1;
  }
  assert.equal(admittedCount, 3 + 11 + 9);
  // The sizes the ticket asks to measure, and the ones it rules out.
  for (const [cpu, memory] of [[2048, 8192], [2048, 6144], [1024, 6144], [4096, 8192]]) assert.equal(passes(cpu, memory), true, `${cpu}/${memory}`);
  for (const [cpu, memory] of [[1024, 2048], [2048, 4096], [512, 4096], [4096, 6144], [1024, 9216], [2048, 17408], [8192, 16384]]) assert.equal(passes(cpu, memory), false, `${cpu}/${memory}`);
});

test('a size below the parser floor refuses to synthesize, and one parser slot admits 4 GiB', () => {
  // A third parser slot raises the floor to 8704 MiB: today's 8 GiB default no longer holds it.
  const three = settings(value => { value.parser.slots = 3; });
  assert.throws(() => taskSizeParameters(new Stack(new App(), 'ThreeSlots'), three), /not an admitted Fargate size at or above the parser floor of 8704 MiB/);
  const lower = settings(value => { value.default.memory_mib = 4096; });
  assert.throws(() => taskSizeParameters(new Stack(new App(), 'LowDefault'), lower), /parser floor of 6144 MiB/);
  const invalid = settings(value => { value.default.cpu = 4096; value.default.memory_mib = 6144; });
  assert.throws(() => taskSizeParameters(new Stack(new App(), 'InvalidPair'), invalid), /not an admitted Fargate size/);
  // The ticket's other option: one parser at a time and 4 GiB (floor 3584 MiB).
  const one = settings(value => { value.parser.slots = 1; value.default.cpu = 2048; value.default.memory_mib = 4096; });
  assert.equal(memoryFloorMiB(one), 3584);
  assert.deepEqual(admittedSizes(one).map(([cpu, values]) => [cpu, values[0]]), [[512, 4096], [1024, 4096], [2048, 4096], [4096, 8192]]);
  const stack = new Stack(new App(), 'OneSlot');
  taskSizeParameters(stack, one);
  assert.equal(Template.fromStack(stack).toJSON().Parameters.TaskMemoryMiB.Default, '4096');
});
