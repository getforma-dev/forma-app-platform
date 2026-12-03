// APP-045: the agent panel's "Waiting for you" list (the pure parts, no
// browser). Nothing an agent drafts is written until the member submits it;
// the list keeps only well-formed drafts and says what each would do.
import assert from 'node:assert/strict';
import { test } from 'node:test';

const ID = '0123456789abcdef0123456789abcdef';

test('waiting drafts keep only well-formed entries', async () => {
  const { waitingDrafts } = await import('../src/canvas/agents.ts');
  assert.deepEqual(waitingDrafts(null), []);
  assert.deepEqual(waitingDrafts({ drafts: 'no' }), []);
  const drafts = waitingDrafts({
    drafts: [
      { draft_id: ID, agent: 'Claude', title: 'Expense claims', action: 'create', values: [{ label: 'Amount', display: '$86.00' }, { label: 7 }], target: null, approvers: [{ label: 'Sarah Chen' }] },
      { draft_id: 'NOT-AN-ID', title: 'Forged' },
      { draft_id: ID.toUpperCase(), title: 'Upper' },
      { draft_id: ID, values: [] },
    ],
  });
  assert.equal(drafts.length, 1);
  assert.deepEqual(drafts[0], {
    draft_id: ID, agent: 'Claude', title: 'Expense claims', action: 'create',
    values: [{ label: 'Amount', display: '$86.00' }], target: null, approvers: [{ label: 'Sarah Chen', standing: '' }],
  });
});

test('a draft line says what the draft would do', async () => {
  const { draftLine, waitingDrafts } = await import('../src/canvas/agents.ts');
  const [create] = waitingDrafts({ drafts: [{ draft_id: ID, agent: 'Claude', title: 'Expense claims', action: 'create', values: [{ label: 'Amount', display: '$86.00' }, { label: 'Merchant', display: 'Nobu' }], approvers: [{ label: 'Sarah Chen' }] }] });
  assert.equal(draftLine(create!), 'Expense claims: Amount $86.00 · Merchant Nobu Approver: Sarah Chen');
  const [decide] = waitingDrafts({ drafts: [{ draft_id: ID, title: 'Expense claims', action: 'decide', values: [{ label: 'Status', display: 'approved' }], target: { summary: 'Nobu dinner $86.00' } }] });
  assert.equal(decide!.agent, 'An agent');
  assert.equal(draftLine(decide!), 'Expense claims: Decide Nobu dinner $86.00 · Status approved');
});

// APP-045 review: submitting a draft that names a shareable approver gives
// that teammate access to the work, so the line says so before Submit.
test('a draft line says what submitting gives each approver', async () => {
  const { draftLine, waitingDrafts } = await import('../src/canvas/agents.ts');
  const [draft] = waitingDrafts({ drafts: [{ draft_id: ID, agent: 'Claude', title: 'Expense claims', action: 'create', values: [{ label: 'Amount', display: '$86.00' }], approvers: [
    { label: 'Sarah Chen', standing: 'shareable' },
    { label: 'Hal Ito', standing: 'reviewer' },
    { label: 'Rita Moss', standing: 'unreachable' },
    { label: 'Sam Lee', standing: 'forged' },
  ] }] });
  assert.equal(
    draftLine(draft!),
    'Expense claims: Amount $86.00 Approver: Sarah Chen (gets access to this work), Hal Ito (already reviews this app), Rita Moss (not a reviewer of this app), Sam Lee',
  );
});
