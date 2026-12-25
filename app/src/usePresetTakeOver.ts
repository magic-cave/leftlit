import { useToast } from '@astryxdesign/core/Toast';
import { startPreset, stopServer } from './agent';
import { useTranslate } from './i18n';
import { formatPorts } from './presetPorts.ts';
import type { StopRequest } from './protocol/StopRequest';
import { describeFailure, logFailure, reasonFor } from './requestFailure';

/** Stops the server a saved Preset was read from, then starts the Preset in its place. */
export const usePresetTakeOver = (hostId: string) => {
  const t = useTranslate();
  const showToast = useToast();

  /** False when the server may still run; the reason is then already on screen. */
  const stopLeftover = async (name: string, { pid, started_at: startedAt }: StopRequest): Promise<boolean> => {
    try {
      await stopServer(hostId, pid, startedAt);
      return true;
    } catch (error: unknown) {
      const { code } = logFailure(`Stopping PID ${pid}`, error);
      // It ended on its own meanwhile, so its ports are free.
      if (code === 'process_not_found') return true;
      showToast({ type: 'error', body: t('stopFailed', { project: name, reason: reasonFor(t, code) }), uniqueID: `preset-save-${name}` });
      return false;
    }
  };

  return async (name: string, leftover: StopRequest) => {
    if (!(await stopLeftover(name, leftover))) return;
    try {
      const { is_started: isStarted, port_conflicts: conflicts } = await startPreset(hostId, name, false);
      const ports = formatPorts([...new Set(conflicts.map((conflict) => conflict.port))]);
      showToast(
        isStarted
          ? { body: t('presetTakenOver', { name }), uniqueID: `preset-save-${name}` }
          : { type: 'error', body: t('presetTakeOverBlocked', { name, ports }), uniqueID: `preset-save-${name}` },
      );
    } catch (error: unknown) {
      const reason = describeFailure(t, `Starting Preset ${name}`, error);
      showToast({ type: 'error', body: t('presetFailed', { name, reason }), uniqueID: `preset-save-${name}` });
    }
  };
};
