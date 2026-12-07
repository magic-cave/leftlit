import type { HostChangeFailure } from './host/HostChangeFailure';
import type { HostChangeReason } from './host/HostChangeReason';
import type { Translate } from './i18n';
import type { MessageKey } from './i18n/en';

const reasonKeys: Record<HostChangeReason, MessageKey> = {
  alias_invalid: 'hostAliasInvalid',
  alias_taken: 'hostAliasTaken',
  host_not_found: 'hostNotFound',
  config_unwritable: 'hostConfigUnwritable',
};

const isHostChangeFailure = (error: unknown): error is HostChangeFailure =>
  typeof error === 'object' && error !== null && 'reason' in error && 'detail' in error;

/** Logs the technical detail and returns the reason, or `null` when the failure came from elsewhere. */
export const readHostChangeFailure = (context: string, error: unknown): HostChangeReason | null => {
  console.error(`${context} failed:`, error);
  return isHostChangeFailure(error) ? error.reason : null;
};

export const hostChangeReasonMessage = (t: Translate, reason: HostChangeReason): string => t(reasonKeys[reason]);
