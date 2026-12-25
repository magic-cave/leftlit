import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { draftFromServer } from './presetDraft.ts';
import { validatePresetForm, toFormValues } from './presetForm.ts';

const HOME = '/Users/me';

const server = (values = {}) => ({
  pid: 46010,
  ports: [5174],
  started_at: 1_700_000_000,
  cwd: `${HOME}/dev/market/apps/web`,
  project: { repository: 'market', path: 'apps/web', branch: 'main', is_default_branch: true, is_worktree: false },
  command_line: 'node ./node_modules/.bin/vite --port 5174',
  name: 'node',
  role: 'leftover',
  is_stoppable: true,
  ...values,
});

const snapshot = (...presetNames) => ({ home: HOME, presets: presetNames.map((name) => ({ definition: { name } })) });

const suggestedName = (values, ...presetNames) => draftFromServer('local', server(values), snapshot(...presetNames)).definition.name;

describe('presetDraft', () => {
  describe('draftFromServer', () => {
    it('fills a form that can be saved as it is', () => {
      const draft = draftFromServer('n97', server(), snapshot());

      assert.equal(draft.host_id, 'n97');
      assert.deepEqual(validatePresetForm({ values: toFormValues(draft.definition), takenNames: new Set() }), {
        definition: { name: 'market-apps-web', command: 'node ./node_modules/.bin/vite --port 5174', cwd: '~/dev/market/apps/web', ports: [5174], env: {} },
      });
    });

    it('names the server to replace only when it can be stopped', () => {
      assert.deepEqual(draftFromServer('local', server(), snapshot()).leftover, { pid: 46010, started_at: 1_700_000_000 });
      assert.equal(draftFromServer('local', server({ is_stoppable: false }), snapshot()).leftover, null);
    });

    it('leaves the folder empty when it is unknown', () => {
      assert.equal(draftFromServer('local', server({ cwd: null, project: null }), snapshot()).definition.cwd, '');
    });
  });

  describe('suggested name', () => {
    it('keeps only what a Preset name allows', () => {
      assert.equal(suggestedName({ project: null, cwd: `${HOME}/dev/.my app (new)` }), 'my-app-new');
    });

    it('falls back to the program, then to a fixed name, when nothing of the folder is left', () => {
      assert.equal(suggestedName({ project: null, cwd: `${HOME}/dev/쇼핑몰`, name: 'python3' }), 'python3');
      assert.equal(suggestedName({ project: null, cwd: `${HOME}/dev/쇼핑몰`, name: '서버' }), 'server');
    });

    it('takes the next free number when Presets have the name already', () => {
      assert.equal(suggestedName({}, 'market-apps-web', 'market-apps-web-2'), 'market-apps-web-3');
    });
  });
});
