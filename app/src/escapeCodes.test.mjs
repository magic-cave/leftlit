import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { stripEscapeCodes } from './escapeCodes.ts';

const ESCAPE = '\u001b';

describe('stripEscapeCodes', () => {
  it('removes colours and keeps the text and its indentation', () => {
    assert.equal(stripEscapeCodes(`  ${ESCAPE}[31mError:${ESCAPE}[0m ${ESCAPE}[38;5;244mCannot find module 'vite'${ESCAPE}[m`), "  Error: Cannot find module 'vite'");
  });

  it('removes line erases, cursor moves and character set switches', () => {
    assert.equal(stripEscapeCodes(`${ESCAPE}[2K${ESCAPE}[1G${ESCAPE}[?25lbuilding${ESCAPE}(B${ESCAPE}7`), 'building');
  });

  it('keeps the text of a link and drops its address, whichever way the link ends', () => {
    assert.equal(stripEscapeCodes(`${ESCAPE}]8;;file:///a.ts${ESCAPE}\\a.ts:3${ESCAPE}]8;;${ESCAPE}\\ failed`), 'a.ts:3 failed');
    assert.equal(stripEscapeCodes(`${ESCAPE}]0;vite\u0007ready`), 'ready');
  });

  it('removes a code cut off at the end of the line', () => {
    assert.equal(stripEscapeCodes(`done${ESCAPE}[3`), 'done');
    assert.equal(stripEscapeCodes(`done${ESCAPE}`), 'done');
  });

  it('leaves brackets that are not codes alone', () => {
    assert.equal(stripEscapeCodes('[31m] 12:04 [vite] 종료됨 [1/3]'), '[31m] 12:04 [vite] 종료됨 [1/3]');
  });
});
