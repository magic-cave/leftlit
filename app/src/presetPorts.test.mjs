import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { blockerTitle, expectActualPorts, findPortHolders, findPortShift, groupByBlocker, isBlockerStoppable } from './presetPorts.ts';

const SAMPLED_AT_SECONDS = 1_800_000_000;

const server = ({ pid, ports, ageSeconds = 600, role = 'leftover', preset = null, isStoppable = role === 'leftover', cwd = '/Users/me/dev/docs-site', project = null }) => ({
  pid,
  ports,
  memory_bytes: 0,
  cpu_percent: 0,
  started_at: SAMPLED_AT_SECONDS - ageSeconds,
  cwd,
  project,
  command_line: 'vite',
  name: 'node',
  role,
  preset,
  is_stoppable: isStoppable,
});

const presetServer = (values) => server({ role: 'preset', preset: 'storefront', ...values });

const snapshot = (servers) => ({ sampled_at_ms: SAMPLED_AT_SECONDS * 1000, home: '/Users/me', servers });

const storefront = ({ expected, open, state = 'starting' }) => ({
  definition: { name: 'storefront', command: 'pnpm dev', cwd: '~/dev/storefront', ports: expected, env: { MODE: 'dev' } },
  is_defined: true,
  ports: open,
  state: { state },
  pid: 100,
  memory_bytes: 0,
});

describe('presetPorts', () => {
  describe('findPortShift', () => {
    it('names the port that opened in place of the expected one', () => {
      const shift = findPortShift(storefront({ expected: [5173], open: [5174] }), snapshot([presetServer({ pid: 101, ports: [5174] })]));
      assert.deepEqual(shift, { expected: [5173], actual: [5174] });
    });

    it('leaves out the expected ports that did open', () => {
      const shift = findPortShift(storefront({ expected: [4000, 5173], open: [4000, 5174] }), snapshot([presetServer({ pid: 101, ports: [4000, 5174] })]));
      assert.deepEqual(shift, { expected: [5173], actual: [5174] });
    });

    it('stays quiet while only some of the expected ports are open', () => {
      assert.equal(findPortShift(storefront({ expected: [4000, 4001], open: [4000] }), snapshot([presetServer({ pid: 101, ports: [4000] })])), null);
    });

    it('stays quiet until the server has run for more than five seconds', () => {
      const preset = storefront({ expected: [3000], open: [9229] });
      assert.equal(findPortShift(preset, snapshot([presetServer({ pid: 101, ports: [9229], ageSeconds: 5 })])), null);
      assert.notEqual(findPortShift(preset, snapshot([presetServer({ pid: 101, ports: [9229], ageSeconds: 6 })])), null);
    });

    it('takes the next higher port and leaves out debug and random ones', () => {
      const ports = [3001, 9229, 52344];
      const shift = findPortShift(storefront({ expected: [3000], open: ports }), snapshot([presetServer({ pid: 101, ports })]));
      assert.deepEqual(shift, { expected: [3000], actual: [3001] });
    });

    it('names one opened port for each closed one', () => {
      const ports = [3001, 5174, 9229];
      const shift = findPortShift(storefront({ expected: [5173, 3000], open: ports }), snapshot([presetServer({ pid: 101, ports })]));
      assert.deepEqual(shift, { expected: [5173, 3000], actual: [3001, 5174] });
    });

    it('ignores ports other servers opened', () => {
      assert.equal(findPortShift(storefront({ expected: [5173], open: [] }), snapshot([server({ pid: 7, ports: [5174] })])), null);
    });

    it('ignores an extra port once every expected port is open', () => {
      const preset = storefront({ expected: [5173], open: [5173, 24678], state: 'running' });
      assert.equal(findPortShift(preset, snapshot([presetServer({ pid: 101, ports: [5173, 24678] })])), null);
    });
  });

  describe('expectActualPorts', () => {
    it('swaps the port in place and keeps every other value', () => {
      const { definition } = storefront({ expected: [5173, 4000], open: [4000, 5174] });
      assert.deepEqual(expectActualPorts(definition, { expected: [5173], actual: [5174] }), { ...definition, ports: [5174, 4000] });
    });

    it('leaves only open ports, so the Preset counts as running', () => {
      const { definition } = storefront({ expected: [4000, 4001], open: [4002] });
      assert.deepEqual(expectActualPorts(definition, { expected: [4000, 4001], actual: [4002] }).ports, [4002]);
    });
  });

  describe('groupByBlocker', () => {
    it('finds the server behind each conflict and lists one server once', () => {
      const docs = server({ pid: 7, ports: [3000, 3001] });
      const notes = server({ pid: 8, ports: [8000] });
      const sample = snapshot([docs, notes]);
      assert.deepEqual(groupByBlocker(findPortHolders([3000, 3001, 8000], sample), sample), {
        blockers: [
          { server: docs, ports: [3000, 3001] },
          { server: notes, ports: [8000] },
        ],
        unlisted: [],
      });
    });

    it('counts the servers of one Preset as one blocker named after it', () => {
      const sample = snapshot([presetServer({ pid: 7, ports: [3000] }), presetServer({ pid: 8, ports: [3001] })]);
      const { blockers } = groupByBlocker(findPortHolders([3000, 3001], sample), sample);
      assert.deepEqual(blockers.map((blocker) => [blockerTitle(blocker), blocker.ports]), [['storefront', [3000, 3001]]]);
    });

    it('sets aside a conflict whose process is no longer listed', () => {
      const conflict = { port: 5173, pid: 70412, name: 'node' };
      assert.deepEqual(groupByBlocker([conflict], snapshot([])), { blockers: [], unlisted: [conflict] });
    });

    it('never offers to stop a process that no longer holds the port', () => {
      const conflict = { port: 5173, pid: 7, name: 'node' };
      assert.deepEqual(groupByBlocker([conflict], snapshot([server({ pid: 7, ports: [8080] })])), { blockers: [], unlisted: [conflict] });
    });
  });

  describe('isBlockerStoppable', () => {
    const isStoppable = (values) => isBlockerStoppable({ server: server({ pid: 7, ports: [5173], ...values }), ports: [5173] });

    it('accepts a Leftover and a Preset', () => {
      assert.equal(isStoppable({}), true);
      assert.equal(isStoppable({ role: 'preset', preset: 'api' }), true);
    });

    it('refuses what the Agent would refuse', () => {
      assert.equal(isStoppable({ isStoppable: false }), false);
      assert.equal(isStoppable({ role: 'hidden' }), false);
    });
  });
});
