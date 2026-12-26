import { Icon } from '@astryxdesign/core/Icon';
import { IconButton } from '@astryxdesign/core/IconButton';
import { useToast } from '@astryxdesign/core/Toast';
import { useState } from 'react';
import { openPresetForm, stopServer } from './agent';
import { connectionText } from './connections.ts';
import { formatBytes, formatUptime, serverLabel, shortenPath, uptimeSeconds } from './format';
import { useScopedHost } from './hostScope';
import { useLocale, useTranslate } from './i18n';
import { AllPorts, Line, LineDetail, Ports, SmallButton } from './PopoverLine';
import { draftFromServer } from './presetDraft.ts';
import type { Server } from './protocol/Server';
import type { Snapshot } from './protocol/Snapshot';
import { describeFailure } from './requestFailure';
import { ServerName } from './ServerName';
import { StatusDot } from './StatusDot';
import { LocalhostButtons, TunnelLines } from './TunnelLine';

/** Inside a Duplicate group a member is named by its uptime, and the newest is the one a Sweep keeps. */
export type GroupMember = 'newest' | 'older';

export const ServerLine = ({ server, snapshot, groupMember }: { server: Server; snapshot: Snapshot; groupMember?: GroupMember }) => {
  const t = useTranslate();
  const locale = useLocale();
  const showToast = useToast();
  const host = useScopedHost();
  const [isOpen, setIsOpen] = useState(false);
  const label = serverLabel(server);
  const uptime = formatUptime(t, uptimeSeconds(server, snapshot.sampled_at_ms));
  const isStoppable = server.role === 'leftover' && server.is_stoppable;
  const facts = [
    server.cwd && shortenPath(server.cwd, snapshot.home),
    server.project?.branch,
    t('detailPid', { pid: server.pid }),
    t('detailCpu', { cpu: server.cpu_percent.toFixed(1) }),
    uptime,
    connectionText(t, locale, server, snapshot.sampled_at_ms),
  ]
    .filter(Boolean)
    .join(' · ');

  const copy = () => {
    const details = t('copiedDetails', { pid: server.pid, ports: server.ports.map((port) => `:${port}`).join(' '), command: server.command_line });
    // The clipboard API is missing outside a secure context (the review server on a LAN address), so its absence fails the same way.
    Promise.resolve()
      .then(() => navigator.clipboard.writeText(details))
      .catch((error: unknown) => console.error(t('copyFailed'), error));
  };

  const saveAsPreset = () =>
    void openPresetForm(draftFromServer(host.id, server, snapshot)).catch((error: unknown) => console.error('Opening the Preset form failed:', error));

  const stop = async () => {
    const params = { project: label, pid: server.pid };
    try {
      const stopped = await stopServer(host.id, server.pid, server.started_at);
      showToast({ body: t(stopped.outcome === 'killed' ? 'stopKilled' : 'stopTerminated', params), uniqueID: `stop-${server.pid}` });
    } catch (error: unknown) {
      const reason = describeFailure(t, `Stopping PID ${server.pid}`, error);
      showToast({ type: 'error', body: t('stopFailed', { ...params, reason }), uniqueID: `stop-${server.pid}` });
    }
  };

  return (
    <Line
      isOpen={isOpen}
      onToggle={() => setIsOpen((current) => !current)}
      title={
        groupMember ? (
          <>
            <span className="ll-row-name ll-truncate">{uptime}</span>
            {groupMember === 'newest' && <span className="ll-tag">{t('duplicateKept')}</span>}
          </>
        ) : (
          <>
            <StatusDot tone={server.role === 'hidden' ? 'hidden' : 'leftover'} />
            <ServerName server={server} className="ll-row-name" tooltip={label} />
          </>
        )
      }
      ports={<Ports ports={server.ports} loopbackPorts={server.loopback_only_ports} />}
      notice={<TunnelLines ports={server.ports} />}
      memory={formatBytes(locale, server.memory_bytes)}
      tail={
        <span className="ll-tail-actions">
          <IconButton variant="ghost" size="sm" icon={<Icon icon="copy" />} label={t('copy')} tooltip={t('copy')} onClick={copy} />
          {isStoppable && <IconButton variant="ghost" size="sm" icon={<Icon icon="stop" />} label={t('stop')} tooltip={t('stop')} clickAction={stop} />}
        </span>
      }
      opened={
        <LineDetail
          command={server.command_line}
          facts={facts}
          ports={<AllPorts ports={server.ports} loopbackPorts={server.loopback_only_ports} />}
          actions={
            <>
              <LocalhostButtons ports={server.ports} loopbackPorts={server.loopback_only_ports} />
              <SmallButton label={t('copy')} onClick={copy} />
              {server.role === 'leftover' && <SmallButton label={t('presetSaveServer')} onClick={saveAsPreset} />}
              {isStoppable && <SmallButton label={t('stop')} onClick={() => void stop()} />}
            </>
          }
        />
      }
    />
  );
};
