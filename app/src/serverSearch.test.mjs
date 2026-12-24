import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { matchesSearch } from './serverSearch.ts';

const row = (server = {}) => ({
  title: 'storefront',
  hostName: 'n97',
  server: {
    pid: 48211,
    ports: [5173],
    cwd: '/Users/me/worktrees/popover/app',
    command_line: 'vite',
    name: 'node',
    project: { repository: 'leftlit', path: 'app', branch: 'fix-popover', is_default_branch: false, is_worktree: true },
    ...server,
  },
});

describe('serverSearch', () => {
  describe('matchesSearch', () => {
    it('finds a server by its repository and by its branch, in any letter case', () => {
      assert.equal(matchesSearch(row(), 'leftlit'), true);
      assert.equal(matchesSearch(row(), 'leftlit / app'), true);
      assert.equal(matchesSearch(row(), 'Fix-Popover'), true);
      assert.equal(matchesSearch(row(), 'fix-cart'), false);
    });

    it('finds a server by a default branch the row does not show', () => {
      const project = { repository: 'leftlit', path: null, branch: 'main', is_default_branch: true, is_worktree: false };
      assert.equal(matchesSearch(row({ project }), 'main'), true);
    });

    it('still finds a server outside a repository by its row name, Host, port, PID, folder and command', () => {
      for (const query of ['', 'storefront', 'n97', '5173', '48211', 'worktrees', 'vite']) {
        assert.equal(matchesSearch(row({ project: null }), query), true, query);
      }
      assert.equal(matchesSearch(row({ project: null }), 'leftlit'), false);
    });
  });
});
