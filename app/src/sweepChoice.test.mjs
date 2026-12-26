import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { chosenPlans, countConnectedTargets, initialChoice, withChoice } from './sweepChoice.ts';

const server = (pid, connectionCount = 0) => ({ pid, started_at: 1_700_000_000 + pid, memory_bytes: pid * 100, connection_count: connectionCount });

const hostPlan = (hostId, targets) => ({
  hostId,
  hostName: hostId,
  plan: { sampled_at_ms: 1, targets, freed_memory_bytes: targets.reduce((total, each) => total + each.memory_bytes, 0) },
});

// The same PID on both Hosts, in use on one of them.
const plans = [hostPlan('local', [server(10), server(11, 2)]), hostPlan('n97', [server(11), server(12, 1)])];

const chosenPids = (checkedKeys) => chosenPlans(plans, checkedKeys).map(({ hostId, plan }) => [hostId, plan.targets.map((each) => each.pid)]);

describe('sweepChoice', () => {
  it('starts with every target checked but the connected ones', () => {
    assert.deepEqual(chosenPids(initialChoice(plans)), [
      ['local', [10]],
      ['n97', [11]],
    ]);
    assert.equal(countConnectedTargets(plans), 2);
  });

  it('counts only the memory of the checked targets', () => {
    const [local] = chosenPlans(plans, initialChoice(plans));

    assert.equal(local.plan.freed_memory_bytes, 1000);
  });

  it('takes a connected target the user checks, on that Host alone', () => {
    const checkedKeys = withChoice(initialChoice(plans), 'local:11', true);

    assert.deepEqual(chosenPids(checkedKeys), [
      ['local', [10, 11]],
      ['n97', [11]],
    ]);
  });

  it('leaves out a Host once none of its targets is checked', () => {
    const checkedKeys = withChoice(initialChoice(plans), 'local:10', false);

    assert.deepEqual(chosenPids(checkedKeys), [['n97', [11]]]);
    assert.deepEqual(chosenPids(withChoice(checkedKeys, 'n97:11', false)), []);
  });
});
