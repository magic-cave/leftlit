import { Button } from '@astryxdesign/core/Button';
import { useToast } from '@astryxdesign/core/Toast';
import { stopServer } from './agent';
import { useScopedHost } from './hostScope';
import { useTranslate } from './i18n';
import type { Server } from './protocol/Server';
import { describeFailure } from './requestFailure';

export const StopButton = ({ server, title }: { server: Server; title: string }) => {
  const t = useTranslate();
  const showToast = useToast();
  const host = useScopedHost();
  const params = { project: title, pid: server.pid };

  const stop = async () => {
    try {
      const stopped = await stopServer(host.id, server.pid, server.started_at);
      showToast({ body: t(stopped.outcome === 'killed' ? 'stopKilled' : 'stopTerminated', params), uniqueID: `stop-${server.pid}` });
    } catch (error: unknown) {
      const reason = describeFailure(t, `Stopping PID ${server.pid}`, error);
      showToast({ type: 'error', body: t('stopFailed', { ...params, reason }), uniqueID: `stop-${server.pid}` });
    }
  };

  return <Button variant="ghost" size="sm" label={t('stop')} clickAction={stop} />;
};
