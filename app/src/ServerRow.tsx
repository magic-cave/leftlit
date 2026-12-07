import { Button } from '@astryxdesign/core/Button';
import { Item } from '@astryxdesign/core/Item';
import { Stack } from '@astryxdesign/core/Stack';
import { Text } from '@astryxdesign/core/Text';
import { Token } from '@astryxdesign/core/Token';
import { openPort } from './agent';
import { formatBytes, formatUptime, serverTitle, shortenPath } from './format';
import { browserAddress, useScopedHost } from './hostScope';
import { useLocale, useTranslate } from './i18n';
import type { Server } from './protocol/Server';
import { StopButton } from './StopButton';

const MILLISECONDS_PER_SECOND = 1000;

export const ServerRow = ({ server, home, sampledAtMs }: { server: Server; home: string; sampledAtMs: number }) => {
  const t = useTranslate();
  const locale = useLocale();
  const host = useScopedHost();
  const cwd = server.cwd ? shortenPath(server.cwd, home) : null;
  const title = serverTitle(server);
  const isStoppable = server.role === 'leftover' && server.is_stoppable;
  const uptimeSeconds = Math.max(0, sampledAtMs / MILLISECONDS_PER_SECOND - server.started_at);

  const copyDetails = () => {
    const details = t('copiedDetails', {
      pid: server.pid,
      ports: server.ports.map((port) => `:${port}`).join(' '),
      command: server.command_line,
    });
    navigator.clipboard.writeText(details).catch((error: unknown) => console.error(t('copyFailed'), error));
  };

  return (
    <Item
      label={
        <Stack direction="horizontal" gap={1} vAlign="center">
          <Text weight="semibold">{title}</Text>
          <Text type="code" color="secondary">
            {server.pid}
          </Text>
        </Stack>
      }
      description={
        <Stack gap={0.5}>
          <Text type="supporting" color="secondary">
            {t('serverMeta', {
              memory: formatBytes(locale, server.memory_bytes),
              cpu: server.cpu_percent.toFixed(1),
              uptime: formatUptime(t, uptimeSeconds),
            })}
          </Text>
          {cwd && (
            <Text type="supporting" color="secondary" maxLines={1} hasTruncateTooltip>
              {cwd}
            </Text>
          )}
          <Text type="code" color="secondary" maxLines={1} hasTruncateTooltip>
            {server.command_line}
          </Text>
        </Stack>
      }
      endContent={
        <Stack direction="horizontal" gap={1} vAlign="center" wrap="wrap" hAlign="end">
          {server.ports.map((port) => (
            <Token
              key={port}
              size="sm"
              color="blue"
              label={`:${port}`}
              description={t('openInBrowser', { address: browserAddress(host), port })}
              onClick={() => void openPort(host.id, port).catch((error: unknown) => console.error('Opening the port failed:', error))}
            />
          ))}
          <Button variant="ghost" size="sm" label={t('copy')} onClick={copyDetails} />
          {isStoppable && <StopButton server={server} title={title} />}
        </Stack>
      }
    />
  );
};
