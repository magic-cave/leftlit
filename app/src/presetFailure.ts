import { stripEscapeCodes } from './escapeCodes.ts';
import type { Translate } from './i18n';
import type { PresetDefinition } from './protocol/PresetDefinition';
import type { ProtocolErrorCode } from './protocol/ProtocolErrorCode';
import { reasonFor } from './requestFailure.ts';

/** The end of a failed run's log. */
export type FailureLog =
  | { kind: 'loading' }
  | { kind: 'read'; lines: string[] }
  | { kind: 'unreadable'; code: ProtocolErrorCode | null };

export const toFailureLog = (lines: string[]): FailureLog => ({ kind: 'read', lines: lines.map(stripEscapeCodes) });

/** The one sentence shown instead of the lines, when there are none to show. */
export const failureLogNote = (t: Translate, log: FailureLog): string | null => {
  switch (log.kind) {
    case 'loading':
      return t('logLoading');
    case 'unreadable':
      return t('logFollowFailed', { reason: reasonFor(t, log.code) });
    case 'read':
      return log.lines.every((line) => line.trim() === '') ? t('logEmpty') : null;
  }
};

/** What the row shows under the command; the report carries exactly this, so nothing is copied unseen. */
export const failureLogText = (t: Translate, log: FailureLog): string =>
  failureLogNote(t, log) ?? (log.kind === 'read' ? log.lines.join('\n') : '');

/**
 * The failure as text to paste to whoever fixes it, such as a Coding agent.
 * Constraint: it never names the Preset's environment variables, which often hold secrets.
 */
export const failureReport = (
  t: Translate,
  { definition, hostName, exitCode, log }: { definition: Pick<PresetDefinition, 'name' | 'command' | 'cwd'>; hostName: string; exitCode: number | null; log: FailureLog },
): string =>
  [
    t('presetReportTitle', { name: definition.name }),
    '',
    `${t('presetFieldCommand')}: ${definition.command}`,
    `${t('presetFieldFolder')}: ${definition.cwd}`,
    `${t('columnHost')}: ${hostName}`,
    `${t('presetReportExitCode')}: ${exitCode ?? t('presetReportExitCodeUnknown')}`,
    '',
    `${t('presetReportLog')}:`,
    failureLogText(t, log),
  ].join('\n');
