import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { beginStart, finishStart, isFailureShown, observePresets } from './presetRows.ts';

const HOST_ID = 'ssh:n97';
const RUNNING = { state: 'running' };
const STARTING = { state: 'starting' };
const STOPPED = { state: 'stopped' };
const exited = (code) => ({ state: 'exited', code });

const connected = (state, sampledAtMs) => ({
  id: HOST_ID,
  view: { status: 'connected', snapshot: { sampled_at_ms: sampledAtMs, presets: [{ definition: { name: 'web' }, state }] } },
});
const unreachable = { id: HOST_ID, view: { status: 'unreachable', detail: 'timed out' } };

/** The row after the popover saw these Host views in turn. */
const observe = (views, rows = {}) => views.reduce((current, view) => observePresets(current, [view]), rows);
const rowOf = (rows) => rows[HOST_ID].web;
const change = (rows, update) => ({ [HOST_ID]: { web: update(rowOf(rows)) } });
const close = (row) => ({ ...row, isOpen: false });

describe('presetRows', () => {
  describe('observePresets', () => {
    for (const [title, state] of [
      ['a code other than 0', exited(1)],
      ['no known code', exited(null)],
    ]) {
      it(`opens the row of a Preset that ends with ${title}`, () => {
        const row = rowOf(observe([connected(RUNNING, 1), connected(state, 2)]));
        assert.equal(row.isOpen, true);
        assert.equal(isFailureShown(row), true);
      });
    }

    for (const [title, state] of [
      ['ends with code 0', exited(0)],
      ['is stopped by the user', STOPPED],
    ]) {
      it(`leaves the row of a Preset that ${title} closed`, () => {
        const row = rowOf(observe([connected(RUNNING, 1), connected(state, 2)]));
        assert.equal(row.isOpen, false);
        assert.equal(isFailureShown(row), false);
      });
    }

    it('keeps a failure from before the first sample closed, with its log ready to open', () => {
      const row = rowOf(observe([connected(exited(1), 1), connected(exited(1), 2)]));
      assert.equal(row.isOpen, false);
      assert.equal(isFailureShown(row), true);
    });

    it('does not open a row again that the user closed', () => {
      const failed = observe([connected(RUNNING, 1), connected(exited(1), 2)]);
      assert.equal(rowOf(observe([connected(exited(1), 3)], change(failed, close))).isOpen, false);
    });

    it('notices a failure that happened while the Host was not connected', () => {
      assert.equal(rowOf(observe([connected(RUNNING, 1), unreachable, connected(exited(1), 2)])).isOpen, true);
    });

    it('forgets a Host that left the list', () => {
      assert.deepEqual(observePresets(observe([connected(RUNNING, 1)]), []), {});
    });
  });

  describe('starting a failed Preset again', () => {
    const failed = observe([connected(RUNNING, 1), connected(exited(1), 2)]);
    const started = (rows) => change(rows, (row) => finishStart(row, true));

    it('hides the failure at once and shows the new run in the open row', () => {
      const starting = change(failed, beginStart);
      assert.equal(isFailureShown(rowOf(starting)), false);
      const row = rowOf(observe([connected(STARTING, 3)], started(starting)));
      assert.equal(row.isOpen, true);
      assert.equal(isFailureShown(row), false);
    });

    it('does not take the sample from before the start for a new failure', () => {
      const rows = observe([connected(exited(1), 2)], started(change(change(failed, close), beginStart)));
      assert.equal(rowOf(rows).isOpen, false);
      assert.equal(isFailureShown(rowOf(rows)), false);
    });

    it('opens the row when the new run fails before any sample shows it running', () => {
      const row = rowOf(observe([connected(exited(1), 3)], started(change(change(failed, close), beginStart))));
      assert.equal(row.isOpen, true);
      assert.equal(isFailureShown(row), true);
    });

    describe('when a sample with a failure comes before the answer to the start', () => {
      const answered = started(observe([connected(exited(1), 3)], change(change(failed, close), beginStart)));

      it('does not show it, since it may still be the run before', () => {
        for (const rows of [answered, observe([connected(STARTING, 4)], answered)]) {
          assert.equal(rowOf(rows).isOpen, false);
          assert.equal(isFailureShown(rowOf(rows)), false);
        }
      });

      it('opens the row once the next sample says that the new run failed', () => {
        const row = rowOf(observe([connected(exited(1), 4)], answered));
        assert.equal(row.isOpen, true);
        assert.equal(isFailureShown(row), true);
      });
    });

    it('counts the runs that started, so each one has its log read', () => {
      const starting = beginStart(rowOf(failed));
      assert.equal(finishStart(starting, true).startCount, 1);
      assert.equal(finishStart(starting, false).startCount, 0);
    });

    it('brings the failure back when the start is refused', () => {
      const row = finishStart(beginStart(rowOf(failed)), false);
      assert.equal(isFailureShown(row), true);
    });
  });
});
