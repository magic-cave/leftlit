import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { en } from './i18n/en.ts';
import { failureLogText, failureReport, toFailureLog } from './presetFailure.ts';

const t = (key, params = {}) => en[key].replace(/\{(\w+)\}/g, (_, name) => String(params[name]));

const definition = { name: 'worker', command: 'pnpm worker:dev', cwd: '~/dev/storefront', ports: [9229], env: { API_TOKEN: 'not-for-sharing' } };
const report = (values) =>
  failureReport(t, { definition, hostName: 'n97', exitCode: 1, log: toFailureLog(["\u001b[31mError: Cannot find module 'vite'\u001b[39m", '    at require']), ...values });

describe('presetFailure', () => {
  describe('failureReport', () => {
    it('holds the command, folder, Host, exit code and the lines on screen', () => {
      assert.equal(
        report(),
        [
          'The worker Preset failed.',
          '',
          'Command: pnpm worker:dev',
          'Working folder: ~/dev/storefront',
          'Host: n97',
          'Exit code: 1',
          '',
          'Last log lines:',
          "Error: Cannot find module 'vite'",
          '    at require',
        ].join('\n'),
      );
    });

    it('leaves the environment variables out', () => {
      assert.doesNotMatch(report(), /API_TOKEN|not-for-sharing/);
    });

    it('says so when the exit code is unknown', () => {
      assert.match(report({ exitCode: null }), /^Exit code: unknown$/m);
    });
  });

  describe('failureLogText', () => {
    it('says in one line that the log is empty, also when it holds only colour codes', () => {
      assert.equal(failureLogText(t, toFailureLog([])), 'The log is empty.');
      assert.equal(failureLogText(t, toFailureLog(['', '\u001b[0m'])), 'The log is empty.');
    });

    it('says in one line why the log could not be read', () => {
      assert.equal(failureLogText(t, { kind: 'unreadable', code: 'log_unreadable' }), 'Could not open the log: the log file could not be read');
    });
  });
});
