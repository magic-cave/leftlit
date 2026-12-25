import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { serverBranch, serverLabel, serverShortTitle, serverTitle } from './format.ts';

const project = (values) => ({ repository: 'leftlit', path: null, branch: 'main', is_default_branch: true, is_worktree: false, ...values });

const server = (values) => ({ name: 'node', cwd: '/Users/me/dev/leftlit/app', project: null, ...values });

describe('format', () => {
  describe('serverTitle', () => {
    it('is the repository alone for a server at its root', () => {
      assert.equal(serverTitle(server({ cwd: '/Users/me/dev/leftlit', project: project() })), 'leftlit');
    });

    it('adds the folder inside the repository', () => {
      assert.equal(serverTitle(server({ project: project({ path: 'crates/agent' }) })), 'leftlit / crates/agent');
    });

    it('falls back to the working folder, then to the process', () => {
      assert.equal(serverTitle(server()), 'app');
      assert.equal(serverTitle(server({ cwd: '/' })), 'node');
      assert.equal(serverTitle(server({ cwd: null })), 'node');
    });
  });

  describe('serverShortTitle', () => {
    it('keeps the repository and only the last folder inside it', () => {
      assert.equal(serverShortTitle(server({ project: project({ path: 'apps/web' }) })), 'leftlit / web');
    });

    it('matches the full title at a repository root and outside a repository', () => {
      assert.equal(serverShortTitle(server({ project: project() })), 'leftlit');
      assert.equal(serverShortTitle(server()), 'app');
    });
  });

  describe('serverBranch', () => {
    it('stays quiet on the default branch of the main checkout', () => {
      assert.equal(serverBranch(server({ project: project() })), null);
      assert.equal(serverBranch(server()), null);
    });

    it('names another branch, and any branch of a worktree', () => {
      assert.equal(serverBranch(server({ project: project({ branch: 'fix-popover', is_default_branch: false }) })), 'fix-popover');
      assert.equal(serverBranch(server({ project: project({ is_worktree: true }) })), 'main');
    });

    it('stays quiet when the branch could not be read', () => {
      assert.equal(serverBranch(server({ project: project({ branch: null, is_default_branch: false, is_worktree: true }) })), null);
    });
  });

  describe('serverLabel', () => {
    it('tells the worktrees of one repository apart', () => {
      const labels = ['fix-popover', 'feat/sweep'].map((branch) =>
        serverLabel(server({ project: project({ path: 'app', branch, is_default_branch: false, is_worktree: true }) })),
      );
      assert.deepEqual(labels, ['leftlit / app · fix-popover', 'leftlit / app · feat/sweep']);
    });

    it('is the title alone without a branch to show', () => {
      assert.equal(serverLabel(server({ project: project({ path: 'app' }) })), 'leftlit / app');
    });
  });
});
