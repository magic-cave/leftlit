import type { RequestFailure } from './host/RequestFailure';
import type { Translate } from './i18n';
import type { MessageKey } from './i18n/en';
import type { ProtocolErrorCode } from './protocol/ProtocolErrorCode';

const reasonKeys: Record<ProtocolErrorCode, MessageKey> = {
  agent_failure: 'reasonUnavailable',
  agent_process: 'reasonAgent',
  invalid_message: 'reasonUnavailable',
  log_unreadable: 'reasonLogUnreadable',
  not_a_leftover: 'reasonNotLeftover',
  not_your_process: 'reasonOtherUser',
  preset_already_running: 'reasonPresetAlreadyRunning',
  preset_command_empty: 'reasonPresetCommandEmpty',
  preset_config_uneditable: 'reasonPresetConfigUneditable',
  preset_folder_missing: 'reasonPresetFolderMissing',
  preset_name_invalid: 'reasonPresetNameInvalid',
  preset_name_taken: 'reasonPresetNameTaken',
  preset_not_found: 'reasonPresetNotFound',
  preset_not_running: 'reasonPresetNotRunning',
  preset_start_failed: 'reasonPresetStartFailed',
  process_changed: 'reasonChanged',
  process_not_found: 'reasonGone',
  process_table_unreadable: 'reasonUnreadable',
  signal_failed: 'reasonSignal',
  still_running: 'reasonStillRunning',
};

export const reasonFor = (t: Translate, code: ProtocolErrorCode | null): string => t(code ? reasonKeys[code] : 'reasonUnavailable');

const toRequestFailure = (error: unknown): RequestFailure =>
  typeof error === 'object' && error !== null && 'detail' in error ? (error as RequestFailure) : { code: null, detail: String(error) };

/** Logs the technical detail and returns the failure, for callers that place the reason themselves. */
export const logFailure = (context: string, error: unknown): RequestFailure => {
  const failure = toRequestFailure(error);
  console.error(`${context} failed:`, failure);
  return failure;
};

/** Logs the technical detail and returns the translated reason the UI shows. */
export const describeFailure = (t: Translate, context: string, error: unknown): string => reasonFor(t, logFailure(context, error).code);
