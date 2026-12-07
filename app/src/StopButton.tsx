import { Button } from '@astryxdesign/core/Button';
import { useToast } from '@astryxdesign/core/Toast';
import { stopServer } from './agent';
import type { StopFailure } from './host/StopFailure';
import { useTranslate } from './i18n';
import type { MessageKey } from './i18n/en';
import type { ProtocolErrorCode } from './protocol/ProtocolErrorCode';
import type { Server } from './protocol/Server';

const reasonKeys: Record<ProtocolErrorCode, MessageKey> = {
  agent_process: 'stopReasonAgent',
  invalid_message: 'stopReasonUnavailable',
  not_a_leftover: 'stopReasonNotLeftover',
  not_your_process: 'stopReasonOtherUser',
  process_changed: 'stopReasonChanged',
  process_not_found: 'stopReasonGone',
  process_table_unreadable: 'stopReasonUnreadable',
  signal_failed: 'stopReasonSignal',
  still_running: 'stopReasonStillRunning',
};

const toStopFailure = (error: unknown): StopFailure =>
  typeof error === 'object' && error !== null && 'detail' in error ? (error as StopFailure) : { code: null, detail: String(error) };

export const StopButton = ({ server, title }: { server: Server; title: string }) => {
  const t = useTranslate();
  const showToast = useToast();
  const params = { project: title, pid: server.pid };

  const stop = async () => {
    try {
      const stopped = await stopServer(server.pid, server.started_at);
      showToast({ body: t(stopped.outcome === 'killed' ? 'stopKilled' : 'stopTerminated', params), uniqueID: `stop-${server.pid}` });
    } catch (error: unknown) {
      const failure = toStopFailure(error);
      console.error(`Stopping PID ${server.pid} failed:`, failure);
      const reason = t(failure.code ? reasonKeys[failure.code] : 'stopReasonUnavailable');
      showToast({ type: 'error', body: t('stopFailed', { ...params, reason }), uniqueID: `stop-${server.pid}` });
    }
  };

  return <Button variant="ghost" size="sm" label={t('stop')} clickAction={stop} />;
};
